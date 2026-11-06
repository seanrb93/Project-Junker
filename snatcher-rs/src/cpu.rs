//! Register image shared by translated functions.
//!
//! The original routines pass arguments and results in registers and condition codes, so a translated
//! function keeps that interface: it takes the machine and the 68000 register file. This is what lets a
//! translation be swapped in for its 68k original and be compared with it on real inputs.

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Regs {
    pub d: [u32; 8],
    pub a: [u32; 8],
    pub x: bool,
    pub n: bool,
    pub z: bool,
    pub v: bool,
    pub c: bool,
}

impl Regs {
    /// `move.b`-style update of a data register's low byte.
    #[inline]
    pub fn db(&mut self, r: usize, v: u8) {
        self.d[r] = (self.d[r] & 0xFFFF_FF00) | v as u32;
    }
    /// `move.w`-style update of a data register's low word.
    #[inline]
    pub fn dw(&mut self, r: usize, v: u16) {
        self.d[r] = (self.d[r] & 0xFFFF_0000) | v as u32;
    }
    /// `dbf`: decrement the low word, true while the loop continues.
    #[inline]
    pub fn dbf(&mut self, r: usize) -> bool {
        let v = (self.d[r] as u16).wrapping_sub(1);
        self.dw(r, v);
        v != 0xFFFF
    }
}
