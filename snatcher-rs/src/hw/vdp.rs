//! Mega Drive VDP (YM7101): ports, DMA, memories. Rendering lives in `vdp_render.rs`.
//!
//! This is a *native replacement* for the VDP hardware the original game programs through
//! $C00000/$C00004. The game code is translated function-by-function; this models only the chip.

pub const VRAM_SIZE: usize = 0x10000;

/// A change to what the sprites draw, not to the game's sprite table. Off unless the port's title menu asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpritePatch {
    /// sprites with exactly this attribute word aren't drawn
    pub hide: u16,
    /// attribute words drawn as others
    pub remap: [(u16, u16); 3],
}

#[derive(Clone)]
pub struct Vdp {
    pub sprite_patch: Option<SpritePatch>,
    /// planes A and B's horizontal scroll, used instead of the table in VRAM: for drawing in-between frames
    pub hscroll_override: Option<[u16; 2]>,
    /// the colours to show, by palette index, for normal, shadow and highlight, instead of CRAM's: for drawing
    /// in-between frames of a fade
    pub palette_override: Option<Box<[[u32; 64]; 3]>>,
    /// diagnostics
    pub log_vsram: bool,
    pub vsram_log: Vec<(u16, u16, u16, u16)>,
    pub line_now: u16,
    pub reg: [u8; 32],
    pub vram: Vec<u8>,
    pub cram: [u16; 64],
    pub vsram: [u16; 64],
    /// access code (CD5..CD0) of the current address command
    pub code: u8,
    pub addr: u16,
    first_word: Option<u16>,
    read_buf: u16,
    /// last word written to the data port (the FIFO latch)
    data_latch: u16,
    dma_fill: bool,
    pub dma_busy_cycles: u32,
    pub in_vblank: bool,
    pub in_hblank: bool,
    pub odd_frame: bool,
    pub vint_pending: bool,
    pub sprite_overflow: bool,
    pub sprite_collision: bool,
    pub dma_log: Vec<String>,
    pub log_dma: bool,
}

/// Source for 68k->VDP DMA transfers.
pub trait DmaSource {
    fn dma_read16(&mut self, addr: u32) -> u16;
}

impl Default for Vdp {
    fn default() -> Self {
        Self::new()
    }
}

impl Vdp {
    pub fn new() -> Vdp {
        Vdp {
            sprite_patch: None,
            hscroll_override: None,
            palette_override: None,
            log_vsram: false,
            vsram_log: Vec::new(),
            line_now: 0,
            reg: [0; 32],
            vram: vec![0; VRAM_SIZE],
            cram: [0; 64],
            vsram: [0; 64],
            code: 0,
            addr: 0,
            first_word: None,
            read_buf: 0,
            data_latch: 0,
            dma_fill: false,
            dma_busy_cycles: 0,
            in_vblank: false,
            in_hblank: false,
            odd_frame: false,
            vint_pending: false,
            sprite_overflow: false,
            sprite_collision: false,
            dma_log: Vec::new(),
            log_dma: false,
        }
    }

    pub fn h40(&self) -> bool {
        self.reg[12] & 0x81 != 0
    }
    pub fn v30(&self) -> bool {
        self.reg[1] & 0x08 != 0
    }
    pub fn display_enabled(&self) -> bool {
        self.reg[1] & 0x40 != 0
    }
    pub fn vint_enabled(&self) -> bool {
        self.reg[1] & 0x20 != 0
    }
    pub fn hint_enabled(&self) -> bool {
        self.reg[0] & 0x10 != 0
    }
    pub fn dma_enabled(&self) -> bool {
        self.reg[1] & 0x10 != 0
    }
    fn auto_inc(&self) -> u16 {
        self.reg[15] as u16
    }

    /// Read of the control port ($C00004): status register.
    pub fn read_status(&mut self) -> u16 {
        // bit9 FIFO empty (the FIFO is drained instantly), bit8 FIFO full = 0
        let mut s: u16 = 0x3400;
        if self.vint_pending {
            s |= 0x80;
        }
        if self.sprite_overflow {
            s |= 0x40;
        }
        if self.sprite_collision {
            s |= 0x20;
        }
        if self.odd_frame {
            s |= 0x10;
        }
        if self.in_vblank {
            s |= 0x08;
        }
        if self.in_hblank {
            s |= 0x04;
        }
        if self.dma_busy_cycles > 0 {
            s |= 0x02;
            // polling takes time: the transfer finishes while the CPU spins on this bit
            self.dma_busy_cycles = self.dma_busy_cycles.saturating_sub(64);
        }
        self.first_word = None;
        self.sprite_overflow = false;
        self.sprite_collision = false;
        self.vint_pending = false;
        s
    }

    pub fn write_control(&mut self, w: u16, dma: &mut dyn DmaSource) {
        if let Some(first) = self.first_word.take() {
            self.addr = (first & 0x3FFF) | ((w & 3) << 14);
            self.code = (((first >> 14) & 3) | ((w >> 2) & 0x3C)) as u8;
            if self.code & 0x20 != 0 && self.dma_enabled() {
                self.start_dma(dma);
            }
        } else if w & 0xC000 == 0x8000 {
            let r = ((w >> 8) & 0x1F) as usize;
            self.reg[r] = w as u8;
            self.code = 0;
        } else {
            self.first_word = Some(w);
            self.addr = (self.addr & 0xC000) | (w & 0x3FFF);
            self.code = (self.code & 0x3C) | ((w >> 14) as u8 & 3);
        }
    }

    pub fn write_data(&mut self, w: u16) {
        self.first_word = None;
        self.data_latch = w;
        if self.dma_fill {
            self.dma_fill = false;
            self.do_fill(w);
            return;
        }
        self.store(w);
    }

    fn store(&mut self, w: u16) {
        match self.code & 0x0F {
            1 => {
                let a = self.addr as usize;
                if a & 1 == 0 {
                    self.vram[a] = (w >> 8) as u8;
                    self.vram[a + 1] = w as u8;
                } else {
                    // odd addresses swap the two bytes
                    self.vram[a] = (w >> 8) as u8;
                    self.vram[a ^ 1] = w as u8;
                }
            }
            3 => {
                self.cram[((self.addr >> 1) & 0x3F) as usize] = w & 0x0EEE;
            }
            5 => {
                let i = ((self.addr >> 1) & 0x3F) as usize;
                if i < 40 {
                    self.vsram[i] = w & 0x07FF;
                if self.log_vsram {
                    self.vsram_log.push((self.line_now, self.addr, self.vsram[0], self.vsram[1]));
                }
                }
            }
            _ => {}
        }
        self.addr = self.addr.wrapping_add(self.auto_inc());
    }

    pub fn read_data(&mut self) -> u16 {
        self.first_word = None;
        let v = self.read_buf;
        let a = self.addr as usize;
        self.read_buf = match self.code & 0x0F {
            0 => u16::from_be_bytes([self.vram[a & 0xFFFE], self.vram[(a & 0xFFFE) + 1]]),
            8 => self.cram[(a >> 1) & 0x3F],
            4 => self.vsram[((a >> 1) & 0x3F).min(39)],
            _ => 0,
        };
        self.addr = self.addr.wrapping_add(self.auto_inc());
        v
    }

    fn dma_len(&self) -> u32 {
        let l = self.reg[19] as u32 | ((self.reg[20] as u32) << 8);
        if l == 0 {
            0x10000
        } else {
            l
        }
    }
    fn dma_src(&self) -> u32 {
        self.reg[21] as u32 | ((self.reg[22] as u32) << 8) | (((self.reg[23] & 0x7F) as u32) << 16)
    }

    fn start_dma(&mut self, src: &mut dyn DmaSource) {
        match self.reg[23] >> 6 {
            0 | 1 => {
                let mut s = self.dma_src();
                let len = self.dma_len();
                if self.log_dma { self.dma_log.push(format!("DMA68k src={:06x} len={} dst={:04x} code={:02x}", s << 1, len, self.addr, self.code)); }
                // Word RAM DMA is delayed by one word on the Mega CD: the first word stored is the
                // stale FIFO latch and every following word is the previous source word. The game
                // compensates (source + 2, then rewrites the first word by hand), see $FF1750.
                let delayed = (0x200000..0x240000).contains(&((s << 1) & 0xFFFFFF));
                let mut prev = self.data_latch;
                for _ in 0..len {
                    let w = src.dma_read16(s << 1);
                    let out = if delayed { std::mem::replace(&mut prev, w) } else { w };
                    self.store(out);
                    self.data_latch = out;
                    s = (s & 0xFF0000) | ((s + 1) & 0xFFFF);
                }
                self.reg[21] = s as u8;
                self.reg[22] = (s >> 8) as u8;
                self.reg[19] = 0;
                self.reg[20] = 0;
                self.dma_busy_cycles = len.min(0x1000);
            }
            2 => {
                self.dma_fill = true;
            }
            _ => {
                let mut s = (self.reg[21] as u16) | ((self.reg[22] as u16) << 8);
                let len = self.dma_len();
                if self.log_dma { self.dma_log.push(format!("DMAcopy src={:04x} len={} dst={:04x}", s, len, self.addr)); }
                for _ in 0..len {
                    let b = self.vram[s as usize];
                    self.vram[self.addr as usize] = b;
                    s = s.wrapping_add(1);
                    self.addr = self.addr.wrapping_add(self.auto_inc());
                }
                self.reg[19] = 0;
                self.reg[20] = 0;
            }
        }
    }

    fn do_fill(&mut self, w: u16) {
        let len = self.dma_len();
        if self.log_dma { self.dma_log.push(format!("DMAfill val={:04x} len={} dst={:04x} code={:02x}", w, len, self.addr, self.code)); }
        self.store(w);
        let fill = (w >> 8) as u8;
        for _ in 0..len {
            let a = self.addr as usize;
            if self.code & 0x0F == 1 {
                self.vram[a ^ 1] = fill;
            }
            self.addr = self.addr.wrapping_add(self.auto_inc());
        }
        self.reg[19] = 0;
        self.reg[20] = 0;
        self.dma_busy_cycles = len.min(0x1000);
    }
}
