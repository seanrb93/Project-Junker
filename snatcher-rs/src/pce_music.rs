//! The PC Engine version's in-game music, played by its own sound driver from the player's PC Engine disc.
//!
//! The driver is a program for that console's processor (a HuC6280) and sound chip, so there's a small model of both
//! here: enough of the processor to run the driver, and the chip's six channels.

use crate::disc::Disc;

/// The chip's clock, and how many of its cycles go into each sample made here.
pub const CLOCK: u64 = 3_579_545;
pub const DIV: u64 = 20;
/// Samples between the driver's calls, one for each frame of the PC Engine's picture (263 lines of 455 cycles).
const FRAME: u32 = 263 * 455 / 2 / DIV as u32;
/// Samples between the timer's interrupts (2048 cycles of the processor), which play the drums.
const TIMER: u32 = 1024 / DIV as u32;

/// Where the sound code and songs are: sectors from the start of the data track, and the bank they're loaded at.
const SOUND: (u32, u32, usize) = (54, 24, 0x1A);
const MAIN: (u32, u32, usize) = (22, 4, 0);
/// The first of the banks that programs are loaded into.
const BASE: usize = 0x68;

const C: u8 = 1;
const Z: u8 = 2;
const I: u8 = 4;
const D: u8 = 8;
const B: u8 = 16;
const T: u8 = 32;
const V: u8 = 64;
const N: u8 = 128;

#[derive(Clone, Default)]
struct Channel {
    period: u32,
    control: u8,
    balance: u8,
    wave: [u8; 32],
    at: usize,
    /// the sample being put out
    out: u8,
    /// clocks left until the next one
    count: u32,
}

impl Channel {
    /// Clocks for each sample of the wave.
    fn steps(&self) -> u32 {
        if self.period == 0 { 4096 } else { self.period }
    }

    fn go_to(&mut self, at: usize) {
        self.at = at & 31;
        self.out = self.wave[self.at];
    }
}

#[derive(Clone)]
pub struct PceMusic {
    /// the work RAM, and the banks programs are loaded into
    ram: Vec<u8>,
    banks: Vec<u8>,
    map: [u8; 8],
    a: u8,
    x: u8,
    y: u8,
    s: u8,
    p: u8,
    pc: u16,
    select: usize,
    main: u8,
    channels: [Channel; 6],
    frame: u32,
    timer: u32,
    levels: [f32; 32],
}

/// The game's songs that the PC Engine version has too: their numbers here and there.
const SONGS: [(u8, u8); 21] = [
    (0x41, 0x8F), (0x42, 0xB8), (0x44, 0xB4), (0x4A, 0xB1), (0x4C, 0x80), (0x4D, 0xBA), (0x4F, 0xB7),
    (0x52, 0xBB), (0x55, 0xB9), (0x57, 0xA0), (0x58, 0x8C), (0x59, 0x8D), (0x5E, 0xA4), (0x62, 0x83),
    (0x63, 0x82), (0x64, 0x84), (0x6B, 0xA0), (0x6D, 0x85), (0x70, 0x84), (0x73, 0xA8), (0x75, 0x89),
];

pub fn same_song(id: u8) -> Option<u8> {
    SONGS.iter().find(|s| s.0 == id).map(|s| s.1)
}

impl PceMusic {
    /// The driver, from a PC Engine disc of the game; nothing if it's some other disc.
    pub fn load(disc: &Disc) -> Option<PceMusic> {
        let track = disc.tracks.iter().find(|t| !t.is_audio)?.start_lba;
        let mut banks = vec![0u8; 32 * 0x2000];
        for (sector, count, bank) in [SOUND, MAIN] {
            for i in 0..count {
                let at = bank * 0x2000 + i as usize * 2048;
                banks.get_mut(at..at + 2048)?.copy_from_slice(&disc.read_data_sector(track + sector + i)?);
            }
        }
        // the driver's entry points
        if banks[0x1E * 0x2000..][..12] != [0x4C, 0x0C, 0x80, 0x4C, 0xD9, 0x80, 0x4C, 0x5F, 0x80, 0x4C, 0x5E, 0x82] {
            return None;
        }
        let mut levels = [0.0; 32];
        for (i, l) in levels.iter_mut().enumerate().skip(1) {
            // 1.5 dB a step
            *l = 10f32.powf((i as f32 - 31.0) * 1.5 / 20.0);
        }
        let at = |b: usize| (BASE + b) as u8;
        let map = [0xFF, 0xF8, at(0), at(1), at(0x1E), at(0x1F), at(0x1C), 0];
        let mut m = PceMusic { ram: vec![0; 0x2000], banks, map, a: 0, x: 0, y: 0, s: 0xFF, p: I, pc: 0, select: 0, main: 0xFF, channels: Default::default(), frame: 0, timer: 0, levels };
        m.ram[0x1F80] = BASE as u8;
        m.call(0x8000, 0);
        Some(m)
    }

    /// Starts a song by its number in the driver ($80 to $BF).
    pub fn play(&mut self, song: u8) {
        self.call(0x8003, 0);
        self.wb(0x2631, song);
        self.wb(0x2630, song);
    }

    pub fn stop(&mut self) {
        self.call(0x8003, 0);
    }

    /// Runs the clock on by one sample.
    pub fn step(&mut self) -> (i32, i32) {
        if self.frame == 0 {
            self.frame = FRAME;
            self.call(0x8009, 0);
        }
        self.frame -= 1;
        if self.timer == 0 {
            self.timer = TIMER;
            self.run(0x493D, 0, true);
        }
        self.timer -= 1;
        self.mix()
    }

    fn mix(&mut self) -> (i32, i32) {
        let (mut l, mut r) = (0.0, 0.0);
        for c in self.channels.iter_mut() {
            if c.control & 0x80 == 0 {
                continue;
            }
            // the average over the clocks of this sample
            let (mut left, mut sum) = (DIV as u32, 0);
            if c.control & 0x40 != 0 {
                sum = c.out as u32 * left;
                left = 0;
            }
            while left > 0 {
                let n = left.min(c.count);
                sum += c.out as u32 * n;
                c.count -= n;
                left -= n;
                // the next one's length is settled as this one ends
                if c.count == 0 {
                    c.go_to(c.at + 1);
                    c.count = c.steps();
                }
            }
            let v = sum as f32 / DIV as f32;
            let v = (v - 15.5) * 340.0;
            // the balances go in steps of 3 dB, two of the volume's
            let level = |side: u8, main: u8| {
                let n = (c.control & 31) as i32 - 2 * (15 - side as i32) - 2 * (15 - main as i32);
                if n <= 0 || side == 0 || main == 0 { 0.0 } else { self.levels[n as usize] }
            };
            l += v * level(c.balance >> 4, self.main >> 4);
            r += v * level(c.balance & 15, self.main & 15);
        }
        (l as i32, r as i32)
    }

    fn chip(&mut self, a: u16, v: u8) {
        match a & 15 {
            0 => self.select = (v & 7) as usize,
            1 => self.main = v,
            _ => {
                let Some(c) = self.channels.get_mut(self.select) else { return };
                match a & 15 {
                    2 => c.period = c.period & 0xF00 | v as u32,
                    3 => c.period = c.period & 0xFF | ((v & 15) as u32) << 8,
                    4 => {
                        if c.control & 0x40 != 0 && v & 0x40 == 0 {
                            c.go_to(0);
                            c.count = c.steps();
                        }
                        if c.control & 0x80 == 0 && v & 0xC0 == 0x80 {
                            c.go_to(c.at + 1);
                        }
                        c.control = v;
                    }
                    5 => c.balance = v,
                    6 => {
                        if c.control & 0x40 == 0 {
                            c.wave[c.at] = v & 31;
                        }
                        if c.control & 0x80 != 0 {
                            c.out = v & 31;
                        } else if c.control & 0x40 == 0 {
                            c.at = (c.at + 1) & 31;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn rb(&self, a: u16) -> u8 {
        let at = (a & 0x1FFF) as usize;
        match self.map[(a >> 13) as usize] as usize {
            0xF8..=0xFB => self.ram[at],
            b if (BASE..BASE + 32).contains(&b) => self.banks[(b - BASE) * 0x2000 + at],
            _ => 0,
        }
    }

    fn wb(&mut self, a: u16, v: u8) {
        let at = (a & 0x1FFF) as usize;
        match self.map[(a >> 13) as usize] as usize {
            0xF8..=0xFB => self.ram[at] = v,
            0xFF if at & 0x1C00 == 0x800 => self.chip(a, v),
            b if (BASE..BASE + 32).contains(&b) => self.banks[(b - BASE) * 0x2000 + at] = v,
            _ => {}
        }
    }

    fn rw(&self, a: u16) -> u16 {
        self.rb(a) as u16 | (self.rb(a.wrapping_add(1)) as u16) << 8
    }

    /// A pointer in the zero page, which is at $2000.
    fn zw(&self, z: u8) -> u16 {
        self.ram[z as usize] as u16 | (self.ram[z.wrapping_add(1) as usize] as u16) << 8
    }

    fn push(&mut self, v: u8) {
        self.ram[0x100 + self.s as usize] = v;
        self.s = self.s.wrapping_sub(1);
    }

    fn pull(&mut self) -> u8 {
        self.s = self.s.wrapping_add(1);
        self.ram[0x100 + self.s as usize]
    }

    fn next(&mut self) -> u8 {
        let v = self.rb(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    fn next_word(&mut self) -> u16 {
        self.next() as u16 | (self.next() as u16) << 8
    }

    fn flag(&mut self, f: u8, on: bool) {
        self.p = if on { self.p | f } else { self.p & !f };
    }

    fn nz(&mut self, v: u8) -> u8 {
        self.flag(Z, v == 0);
        self.flag(N, v & 0x80 != 0);
        v
    }

    fn call(&mut self, pc: u16, a: u8) {
        self.run(pc, a, false);
    }

    /// Runs a routine to its end. It can't run away: the longest takes a small part of this many instructions.
    fn run(&mut self, pc: u16, a: u8, interrupt: bool) {
        let home = self.s;
        self.push(0xFF);
        self.push(0xFF);
        if interrupt {
            let p = self.p;
            self.push(p);
        }
        (self.pc, self.a) = (pc, a);
        // a return goes to the address after the one pushed; an interrupt's to the address itself
        let end = if interrupt { 0xFFFF } else { 0 };
        for _ in 0..100_000 {
            self.instruction();
            if self.s == home && self.pc == end {
                return;
            }
        }
        self.s = home;
    }

    fn branch(&mut self, go: bool) {
        let by = self.next() as i8;
        if go {
            self.pc = self.pc.wrapping_add(by as u16);
        }
    }

    /// The address an instruction works on, from the low five bits of its code (the 6502's regular columns).
    fn address(&mut self, op: u8) -> u16 {
        let zero = |z: u8| 0x2000 | z as u16;
        match op & 0x1F {
            0x01 => {
                let z = self.next().wrapping_add(self.x);
                self.zw(z)
            }
            0x04..=0x06 => zero(self.next()),
            0x09 | 0x00 | 0x02 => {
                self.pc = self.pc.wrapping_add(1);
                self.pc.wrapping_sub(1)
            }
            0x0C..=0x0E => self.next_word(),
            0x11 => {
                let z = self.next();
                self.zw(z).wrapping_add(self.y as u16)
            }
            0x12 => {
                let z = self.next();
                self.zw(z)
            }
            0x14..=0x16 => {
                let by = if matches!(op, 0x96 | 0xB6) { self.y } else { self.x };
                zero(self.next().wrapping_add(by))
            }
            0x19 => self.next_word().wrapping_add(self.y as u16),
            _ => {
                let by = if op == 0xBE { self.y } else { self.x };
                self.next_word().wrapping_add(by as u16)
            }
        }
    }

    fn add(&mut self, v: u8) {
        let sum = self.a as u32 + v as u32 + (self.p & C) as u32;
        let r = sum as u8;
        self.flag(V, (self.a ^ r) & (v ^ r) & 0x80 != 0);
        self.flag(C, sum > 255);
        self.a = self.nz(r);
    }

    fn compare(&mut self, r: u8, v: u8) {
        self.flag(C, r >= v);
        self.nz(r.wrapping_sub(v));
    }

    /// ASL, ROL, LSR, ROR by the top bits of the code.
    fn shift(&mut self, op: u8, v: u8) -> u8 {
        let carry = self.p & C;
        let (r, c) = match op >> 5 {
            0 => (v << 1, v & 0x80 != 0),
            1 => (v << 1 | carry, v & 0x80 != 0),
            2 => (v >> 1, v & 1 != 0),
            _ => (v >> 1 | carry << 7, v & 1 != 0),
        };
        self.flag(C, c);
        self.nz(r)
    }

    fn test(&mut self, mask: u8, v: u8) {
        self.flag(Z, mask & v == 0);
        self.flag(N, v & 0x80 != 0);
        self.flag(V, v & 0x40 != 0);
    }

    fn instruction(&mut self) {
        let op = self.next();
        // the driver never asks for decimal arithmetic or the T flag's memory arithmetic
        self.p &= !T;
        match op {
            // branches
            0x10 | 0x30 | 0x50 | 0x70 | 0x90 | 0xB0 | 0xD0 | 0xF0 => {
                let f = [N, V, C, Z][(op >> 6) as usize];
                self.branch((self.p & f != 0) == (op & 0x20 != 0));
            }
            0x80 => self.branch(true),
            // bit set, reset and branch on bit, in the zero page
            _ if op & 0x07 == 0x07 => {
                let bit = 1 << (op >> 4 & 7);
                let z = self.next() as usize;
                match (op & 0x08 != 0, op & 0x80 != 0) {
                    (false, set) => self.ram[z] = if set { self.ram[z] | bit } else { self.ram[z] & !bit },
                    (true, set) => self.branch((self.ram[z] & bit != 0) == set),
                }
            }
            0x20 => {
                let to = self.next_word();
                let back = self.pc.wrapping_sub(1);
                self.push((back >> 8) as u8);
                self.push(back as u8);
                self.pc = to;
            }
            0x44 => {
                let by = self.next() as i8;
                let back = self.pc.wrapping_sub(1);
                self.push((back >> 8) as u8);
                self.push(back as u8);
                self.pc = self.pc.wrapping_add(by as u16);
            }
            0x60 => {
                let to = self.pull() as u16 | (self.pull() as u16) << 8;
                self.pc = to.wrapping_add(1);
            }
            0x40 => {
                self.p = self.pull();
                self.pc = self.pull() as u16 | (self.pull() as u16) << 8;
            }
            0x4C => self.pc = self.next_word(),
            0x6C => {
                let a = self.next_word();
                self.pc = self.rw(a);
            }
            0x7C => {
                let a = self.next_word().wrapping_add(self.x as u16);
                self.pc = self.rw(a);
            }
            // flags
            0x18 => self.flag(C, false),
            0x38 => self.flag(C, true),
            0x58 => self.flag(I, false),
            0x78 => self.flag(I, true),
            0xB8 => self.flag(V, false),
            0xD8 => self.flag(D, false),
            0xF8 => self.flag(D, true),
            // the stack
            0x08 => self.push(self.p | B),
            0x28 => self.p = self.pull(),
            0x48 => self.push(self.a),
            0x5A => self.push(self.y),
            0xDA => self.push(self.x),
            0x68 => {
                let v = self.pull();
                self.a = self.nz(v);
            }
            0x7A => {
                let v = self.pull();
                self.y = self.nz(v);
            }
            0xFA => {
                let v = self.pull();
                self.x = self.nz(v);
            }
            // between registers
            0x02 => std::mem::swap(&mut self.x, &mut self.y),
            0x22 => std::mem::swap(&mut self.a, &mut self.x),
            0x42 => std::mem::swap(&mut self.a, &mut self.y),
            0x62 => self.a = 0,
            0x82 => self.x = 0,
            0xC2 => self.y = 0,
            0x8A => self.a = self.nz(self.x),
            0x98 => self.a = self.nz(self.y),
            0xAA => self.x = self.nz(self.a),
            0xA8 => self.y = self.nz(self.a),
            0xBA => self.x = self.nz(self.s),
            0x9A => self.s = self.x,
            0xE8 => self.x = self.nz(self.x.wrapping_add(1)),
            0xCA => self.x = self.nz(self.x.wrapping_sub(1)),
            0xC8 => self.y = self.nz(self.y.wrapping_add(1)),
            0x88 => self.y = self.nz(self.y.wrapping_sub(1)),
            0x1A => self.a = self.nz(self.a.wrapping_add(1)),
            0x3A => self.a = self.nz(self.a.wrapping_sub(1)),
            0x0A | 0x2A | 0x4A | 0x6A => self.a = self.shift(op, self.a),
            // banks
            0x43 => {
                let n = self.next();
                if n != 0 {
                    self.a = self.map[n.trailing_zeros() as usize];
                }
            }
            0x53 => {
                let n = self.next();
                for i in 0..8 {
                    if n >> i & 1 != 0 {
                        self.map[i] = self.a;
                    }
                }
            }
            // block moves
            0x73 | 0xC3 | 0xD3 | 0xE3 | 0xF3 => {
                let (mut from, mut to, n) = (self.next_word(), self.next_word(), self.next_word());
                for i in 0..if n == 0 { 0x10000 } else { n as u32 } {
                    let odd = (i & 1) as u16;
                    let (f, t) = match op {
                        0xE3 => (from, to.wrapping_add(odd)),
                        0xF3 => (from.wrapping_add(odd), to),
                        _ => (from, to),
                    };
                    let v = self.rb(f);
                    self.wb(t, v);
                    match op {
                        0x73 => (from, to) = (from.wrapping_add(1), to.wrapping_add(1)),
                        0xC3 => (from, to) = (from.wrapping_sub(1), to.wrapping_sub(1)),
                        0xD3 | 0xE3 => from = from.wrapping_add(1),
                        _ => to = to.wrapping_add(1),
                    }
                }
            }
            // to the picture chip, which isn't here
            0x03 | 0x13 | 0x23 => self.pc = self.pc.wrapping_add(1),
            0x83 | 0x93 | 0xA3 | 0xB3 => {
                let mask = self.next();
                let by = if op & 0x20 != 0 { self.x } else { 0 };
                let a = if op & 0x10 == 0 { 0x2000 | self.next().wrapping_add(by) as u16 } else { self.next_word().wrapping_add(by as u16) };
                let v = self.rb(a);
                self.test(mask, v);
            }
            0x24 | 0x2C | 0x34 | 0x3C | 0x89 => {
                let a = if op == 0x89 { self.address(0x09) } else { self.address(op) };
                let v = self.rb(a);
                self.test(self.a, v);
            }
            0x04 | 0x0C | 0x14 | 0x1C => {
                let a = self.address(if op & 8 != 0 { 0x0C } else { 0x04 });
                let v = self.rb(a);
                self.test(self.a, v);
                self.wb(a, if op & 0x10 == 0 { v | self.a } else { v & !self.a });
            }
            // stores
            0x64 | 0x74 => {
                let a = self.address(op);
                self.wb(a, 0);
            }
            0x9C => {
                let a = self.next_word();
                self.wb(a, 0);
            }
            0x9E => {
                let a = self.next_word().wrapping_add(self.x as u16);
                self.wb(a, 0);
            }
            0x84 | 0x8C | 0x94 => {
                let a = self.address(op);
                self.wb(a, self.y);
            }
            0x86 | 0x8E | 0x96 => {
                let a = self.address(op);
                self.wb(a, self.x);
            }
            0x81 | 0x85 | 0x8D | 0x91 | 0x92 | 0x95 | 0x99 | 0x9D => {
                let a = self.address(op);
                self.wb(a, self.a);
            }
            // loads and compares of X and Y
            0xA2 | 0xA6 | 0xAE | 0xB6 | 0xBE => {
                let a = self.address(op);
                let v = self.rb(a);
                self.x = self.nz(v);
            }
            0xA0 | 0xA4 | 0xAC | 0xB4 | 0xBC => {
                let a = self.address(op);
                let v = self.rb(a);
                self.y = self.nz(v);
            }
            0xE0 | 0xE4 | 0xEC => {
                let a = self.address(op);
                let v = self.rb(a);
                self.compare(self.x, v);
            }
            0xC0 | 0xC4 | 0xCC => {
                let a = self.address(op);
                let v = self.rb(a);
                self.compare(self.y, v);
            }
            // shifts, and adding or taking 1, in memory
            _ if op & 0x07 == 0x06 => {
                let a = self.address(op);
                let v = self.rb(a);
                let v = match op >> 5 {
                    6 => self.nz(v.wrapping_sub(1)),
                    7 => self.nz(v.wrapping_add(1)),
                    _ => self.shift(op, v),
                };
                self.wb(a, v);
            }
            // arithmetic with A
            _ if op & 3 == 1 || op & 0x1F == 0x12 => {
                let a = self.address(op);
                let v = self.rb(a);
                match op >> 5 {
                    0 => self.a = self.nz(self.a | v),
                    1 => self.a = self.nz(self.a & v),
                    2 => self.a = self.nz(self.a ^ v),
                    3 => self.add(v),
                    5 => self.a = self.nz(v),
                    6 => self.compare(self.a, v),
                    _ => self.add(!v),
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chip() -> PceMusic {
        PceMusic { ram: vec![], banks: vec![], map: [0; 8], a: 0, x: 0, y: 0, s: 0, p: 0, pc: 0, select: 0, main: 0, channels: Default::default(), frame: 0, timer: 0, levels: [0.0; 32] }
    }

    /// Random writes, against the state of Beetle PCE's model of the chip after each sample.
    #[test]
    fn the_channels_step_as_the_chip_does() {
        let mut p = chip();
        let mut seed = 1u32;
        let mut random = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 8) % n
        };
        let mut hash = 0u64;
        for c in 0..6 {
            for (r, v) in [(0, c), (4, 0x40), (4, 0)] {
                p.chip(r, v);
            }
            for _ in 0..32 {
                p.chip(6, random(32) as u8);
            }
        }
        for _ in 0..3000 {
            p.chip(0, random(6) as u8);
            match random(5) {
                0 => p.chip(2, random(256) as u8),
                1 => p.chip(3, random(3) as u8),
                2 | 3 => p.chip(4, [0x80, 0x80, 0x80, 0xC0, 0x40, 0][random(6) as usize] | random(32) as u8),
                _ => p.chip(6, random(32) as u8),
            }
            for _ in 0..random(40) {
                p.mix();
                for c in &p.channels {
                    for v in [c.count as u64, c.at as u64, c.out as u64] {
                        hash = (hash ^ v).wrapping_mul(0x100000001B3);
                    }
                }
            }
        }
        assert_eq!(hash, 0x77D816C4E26BDAB2);
    }

    #[test]
    fn a_sample_is_the_average_of_its_clocks() {
        for (wave, level) in [([31, 31], 5270), ([0, 31], 0), ([0, 0], -5270)] {
            let mut p = chip();
            p.levels[31] = 1.0;
            for (r, v) in [(1, 0xFF), (5, 0xFF), (4, 0x40), (4, 0)] {
                p.chip(r, v);
            }
            for i in 0..32 {
                p.chip(6, wave[i & 1]);
            }
            // half a sample for each step of the wave
            p.chip(2, DIV as u8 / 2);
            p.chip(4, 0x9F);
            for _ in 0..500 {
                p.mix();
            }
            assert_eq!(p.mix(), (level, level));
        }
    }
}
