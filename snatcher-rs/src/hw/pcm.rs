//! Ricoh RF5C164 PCM chip (sub CPU $FF0000).
//!
//! Registers sit on odd bytes: reg n at $FF0001 + 2n. $FF0021/$FF0023 + 4ch read a channel's current
//! play address. Wave RAM (64 KiB) is seen through a 4 KiB window on odd bytes at $FF2001.

pub const SAMPLE_RATE: u32 = 32552; // 12.5 MHz / 384

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Channel {
    pub env: u8,
    pub pan: u8,
    pub fd: u16,
    pub ls: u16,
    pub st: u8,
    /// 16.11 fixed-point play position
    pub addr: u32,
}

#[derive(Clone)]
pub struct Pcm {
    pub ch: [Channel; 8],
    pub ctrl: u8,
    /// bit n set = channel n OFF
    pub onoff: u8,
    pub ram: Vec<u8>,
    /// stereo output, drained by the frontend
    pub out: Vec<(i16, i16)>,
    pub capture: bool,
    /// channels playing the music's drums, a bit each, and whether those are left out of the sound
    pub drums: u8,
    pub no_drums: bool,
}

impl Default for Pcm {
    fn default() -> Self {
        Self::new()
    }
}

impl Pcm {
    pub fn new() -> Pcm {
        Pcm { ch: [Channel::default(); 8], ctrl: 0, onoff: 0xFF, ram: vec![0; 0x10000], out: Vec::new(), capture: false, drums: 0, no_drums: false }
    }

    fn window(&self, a: u32) -> usize {
        (((self.ctrl & 0x0F) as usize) << 12) | (((a as usize & 0x1FFF) >> 1) & 0xFFF)
    }

    /// `o` is the offset from $FF0000.
    pub fn read8(&mut self, o: u32) -> u8 {
        if o & 1 == 0 {
            return 0;
        }
        match o {
            0x0021..=0x003F => {
                let i = ((o - 0x21) >> 2) as usize & 7;
                let a = self.ch[i].addr >> 11;
                if (o - 0x21) & 2 == 0 {
                    a as u8
                } else {
                    (a >> 8) as u8
                }
            }
            0x2000..=0x3FFF => self.ram[self.window(o)],
            _ => 0,
        }
    }

    pub fn write8(&mut self, o: u32, v: u8) {
        if o & 1 == 0 {
            return;
        }
        match o {
            0x0001..=0x001F => {
                let c = (self.ctrl & 7) as usize;
                match (o - 1) >> 1 {
                    0 => self.ch[c].env = v,
                    1 => self.ch[c].pan = v,
                    2 => self.ch[c].fd = (self.ch[c].fd & 0xFF00) | v as u16,
                    3 => self.ch[c].fd = (self.ch[c].fd & 0x00FF) | ((v as u16) << 8),
                    4 => self.ch[c].ls = (self.ch[c].ls & 0xFF00) | v as u16,
                    5 => self.ch[c].ls = (self.ch[c].ls & 0x00FF) | ((v as u16) << 8),
                    6 => {
                        self.ch[c].st = v;
                        self.drums &= !(1 << c);
                    }
                    7 => self.ctrl = v,
                    8 => self.onoff = v,
                    _ => {}
                }
            }
            0x2000..=0x3FFF => {
                let i = self.window(o);
                self.ram[i] = v;
            }
            _ => {}
        }
    }

    /// Advances the chip by `n` output samples.
    pub fn run(&mut self, n: u32) {
        for _ in 0..n {
            let (mut l, mut r) = (0i32, 0i32);
            if self.ctrl & 0x80 != 0 {
                for i in 0..8 {
                    if self.onoff & (1 << i) != 0 {
                        // an off channel holds its start address, ready for key-on
                        self.ch[i].addr = (self.ch[i].st as u32) << 19;
                        continue;
                    }
                    let c = &mut self.ch[i];
                    let s = self.ram[((c.addr >> 11) & 0xFFFF) as usize];
                    if s == 0xFF {
                        // An end marker: this step only reloads the address. The driver finds a finished sample by the
                        // position being exactly at its stop address, which is the loop start.
                        c.addr = (c.ls as u32) << 11;
                        continue;
                    }
                    c.addr = c.addr.wrapping_add(c.fd as u32) & 0x07FF_FFFF;
                    if self.no_drums && self.drums >> i & 1 != 0 {
                        continue;
                    }
                    // sign-magnitude: bit 7 set = positive
                    let mag = (s & 0x7F) as i32;
                    let val = (if s & 0x80 != 0 { mag } else { -mag }) * c.env as i32;
                    l += (val * (c.pan & 0x0F) as i32) >> 5;
                    r += (val * (c.pan >> 4) as i32) >> 5;
                }
            }
            if self.capture {
                self.out.push((l.clamp(-32768, 32767) as i16, r.clamp(-32768, 32767) as i16));
            }
        }
    }
}
