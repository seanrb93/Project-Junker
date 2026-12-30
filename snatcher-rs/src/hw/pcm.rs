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
    /// the channel that registers 0 to 6 belong to, and the bank of wave RAM in the window: a write to the control
    /// register sets one or the other
    select: u8,
    bank: u8,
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
        Pcm { ch: [Channel::default(); 8], ctrl: 0, select: 0, bank: 0, onoff: 0xFF, ram: vec![0; 0x10000], out: Vec::new(), capture: false, drums: 0, no_drums: false }
    }

    fn window(&self, a: u32) -> usize {
        ((self.bank as usize) << 12) | (((a as usize & 0x1FFF) >> 1) & 0xFFF)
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
                let c = self.select as usize;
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
                        self.rewind();
                    }
                    7 => {
                        self.ctrl = v;
                        if v & 0x40 != 0 {
                            self.select = v & 7;
                        } else {
                            self.bank = v & 15;
                        }
                    }
                    8 => {
                        self.onoff = v;
                        self.rewind();
                    }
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

    /// A channel that's off holds its start address, ready for key-on.
    fn rewind(&mut self) {
        for (_, c) in self.ch.iter_mut().enumerate().filter(|(i, _)| self.onoff >> i & 1 != 0) {
            c.addr = (c.st as u32) << 19;
        }
    }

    /// Advances the chip by `n` output samples.
    pub fn run(&mut self, n: u32) {
        for _ in 0..n {
            let (mut l, mut r) = (0i32, 0i32);
            if self.ctrl & 0x80 != 0 {
                for i in 0..8 {
                    if self.onoff & (1 << i) != 0 {
                        continue;
                    }
                    let c = &mut self.ch[i];
                    let mut s = self.ram[((c.addr >> 11) & 0xFFFF) as usize];
                    if s == 0xFF {
                        // An end marker: the first sample of the loop is heard in its place, and the address stays there
                        // for this step. The driver finds a finished sample by the position being exactly at its stop
                        // address, which is the loop start and has another end marker: that's silence.
                        c.addr = (c.ls as u32) << 11;
                        s = self.ram[c.ls as usize];
                        if s == 0xFF {
                            continue;
                        }
                    } else {
                        c.addr = c.addr.wrapping_add(c.fd as u32) & 0x07FF_FFFF;
                    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Random sounds and writes, against what Genesis Plus GX's model of the chip puts out.
    #[test]
    fn sounds_as_the_chip_does() {
        let mut p = Pcm::new();
        p.capture = true;
        let mut seed = 1u32;
        let mut random = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 8) % n
        };
        for b in p.ram.iter_mut() {
            *b = if random(400) == 0 { 0xFF } else { random(255) as u8 };
        }
        let mut hash = 0u64;
        for c in 0..8 {
            p.write8(15, 0xC0 | c);
            p.write8(3, 0xFF);
        }
        for _ in 0..3000 {
            for _ in 0..random(4) {
                // a channel or a bank, and now and then the whole chip off
                p.write8(15, random(128) as u8 | if random(8) == 0 { 0 } else { 0x80 });
                p.write8(random(7) * 2 + 1, random(256) as u8);
                p.write8(0x2001 + random(0x1000) * 2, random(256) as u8);
                for o in [0x21 + random(16) * 2, 0x2001 + random(0x1000) * 2] {
                    hash = (hash ^ p.read8(o) as u64).wrapping_mul(0x100000001B3);
                }
            }
            // often off and on again between two samples
            for _ in 0..random(3) {
                p.write8(17, random(256) as u8);
            }
            p.run(random(40));
            for (l, r) in p.out.drain(..) {
                hash = (hash ^ l as u16 as u64 ^ (r as u16 as u64) << 16).wrapping_mul(0x100000001B3);
            }
        }
        assert_eq!(hash, 0xA130826BDBA76365);
    }

    #[test]
    fn muted_drums_play_on_unheard() {
        let mut p = Pcm::new();
        p.capture = true;
        p.ram.fill(0xC0);
        for (o, v) in [(15, 0xC0), (1, 0xFF), (3, 0xFF), (7, 0x08), (17, 0xFE)] {
            p.write8(o, v);
        }
        p.drums = 1;
        p.run(1);
        p.no_drums = true;
        p.run(1);
        assert!(p.out[0].0 > 0);
        assert_eq!((p.out[1], p.ch[0].addr), ((0, 0), 0x1000));
    }
}
