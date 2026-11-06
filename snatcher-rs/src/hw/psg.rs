//! SN76489 in the VDP (PSG): three tone channels and noise, run at the main clock / 16 * 15/7 = 3.58 MHz / 16.

#[derive(Clone)]
pub struct Psg {
    pub regs: [u16; 8],
    latch: usize,
    counter: [u16; 4],
    out: [bool; 4],
    lfsr: u16,
}

impl Default for Psg {
    fn default() -> Self {
        Self::new()
    }
}

/// 2 dB per step; full scale of one channel in 16-bit output units (level measured against the reference).
const VOLUME: [i32; 16] = [3956, 3142, 2496, 1982, 1575, 1252, 994, 790, 627, 499, 396, 314, 250, 198, 157, 0];

impl Psg {
    pub fn new() -> Psg {
        let mut regs = [0u16; 8];
        for i in 0..4 {
            regs[i * 2 + 1] = 0xF;
        }
        Psg { regs, latch: 0, counter: [0; 4], out: [false; 4], lfsr: 0x8000 }
    }

    pub fn write(&mut self, v: u8) {
        if v & 0x80 != 0 {
            self.latch = ((v >> 4) & 7) as usize;
            if self.latch & 1 != 0 || self.latch == 6 {
                self.regs[self.latch] = (v & 0xF) as u16;
            } else {
                self.regs[self.latch] = (self.regs[self.latch] & 0x3F0) | (v & 0xF) as u16;
            }
            if self.latch == 6 {
                self.lfsr = 0x8000;
            }
        } else if self.latch & 1 != 0 || self.latch == 6 {
            self.regs[self.latch] = (v & 0xF) as u16;
            if self.latch == 6 {
                self.lfsr = 0x8000;
            }
        } else {
            self.regs[self.latch] = (self.regs[self.latch] & 0xF) | (((v & 0x3F) as u16) << 4);
        }
    }

    /// One chip step (223722 Hz); mono output.
    pub fn step(&mut self) -> i32 {
        for i in 0..3 {
            // a period of N toggles every N steps
            if self.counter[i] <= 1 {
                self.counter[i] = self.regs[i * 2].max(1);
                self.out[i] = !self.out[i];
            } else {
                self.counter[i] -= 1;
            }
        }
        if self.counter[3] <= 1 {
            let n = self.regs[6];
            self.counter[3] = match n & 3 {
                0 => 0x10,
                1 => 0x20,
                2 => 0x40,
                _ => self.regs[4].max(1),
            };
            self.out[3] = !self.out[3];
            if self.out[3] {
                // white noise taps bits 0 and 3, periodic only bit 0
                let bit = if n & 4 != 0 { (self.lfsr ^ (self.lfsr >> 3)) & 1 } else { self.lfsr & 1 };
                self.lfsr = (self.lfsr >> 1) | (bit << 15);
            }
        } else {
            self.counter[3] -= 1;
        }
        let mut s = 0;
        for i in 0..3 {
            // periods 0 and 1 hold the output high: that's how samples are played on this chip
            let high = self.out[i] || self.regs[i * 2] <= 1;
            let v = VOLUME[self.regs[i * 2 + 1] as usize & 0xF];
            s += if high { v } else { -v };
        }
        let v = VOLUME[self.regs[7] as usize & 0xF];
        s += if self.lfsr & 1 != 0 { v } else { -v };
        s / 2
    }
}
