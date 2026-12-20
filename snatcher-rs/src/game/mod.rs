//! Translated game code. Each function names the 68k routine it replaces.

pub mod cycles;
pub mod main_boot;
pub mod main_boot_init;
pub mod main_irq;
pub mod main_overlay;
pub mod main_sound;
pub mod main_cpu;
pub mod main_effects;
pub mod main_game;
pub mod main_video;
pub mod sub_sp;
pub mod sub_a;
pub mod sub_b;
pub mod sub_c;
pub mod sub_d;
pub mod sub_e;
pub mod sub_f;
pub mod sub_g;
pub mod sub_h;
pub mod sub_i;
pub mod sub_o;

use crate::cpu::Regs;
use crate::hw::Machine;

pub type NativeFn = fn(&mut Machine, &mut Regs);

/// A translated routine, keyed by the entry address of its 68k original.
pub struct Native {
    pub pc: u32,
    pub name: &'static str,
    pub f: NativeFn,
    /// Condition codes the callers rely on, compared in check mode (bits: 0 C, 1 V, 2 Z, 3 N, 4 X).
    pub flags: u8,
    /// Waits on another CPU or on video timing, so it can't be replayed with everything else frozen.
    pub blocking: bool,
}

pub const C: u8 = 1;
pub const V: u8 = 2;
pub const Z: u8 = 4;
pub const N: u8 = 8;

/// Calls the routine at `pc` from translated main-CPU code.
pub fn call_main(m: &mut Machine, r: &mut Regs, pc: u32) {
    let pc = pc & 0xFF_FFFF;
    if let Some(n) = main_tables().flat_map(|t| t.iter()).find(|n| n.pc == pc) {
        (n.f)(m, r);
    } else if let Some(f) = m.call_orig {
        f(m, r, pc);
    } else {
        panic!("main routine ${:06x} isn't translated", pc);
    }
}

/// All tables of translated main-CPU routines.
pub fn main_tables() -> impl Iterator<Item = &'static [Native]> {
    [main_cpu::TABLE, main_video::TABLE, main_boot::TABLE, main_game::TABLE, main_effects::TABLE, main_irq::TABLE, main_sound::TABLE, main_overlay::TABLE].into_iter()
}

/// Main CPU bus access with the sizes the listings use.
pub trait B {
    fn rb(&mut self, a: u32) -> u8;
    fn rw(&mut self, a: u32) -> u16;
    fn rl(&mut self, a: u32) -> u32;
    fn wb(&mut self, a: u32, v: u8);
    fn ww(&mut self, a: u32, v: u16);
    fn wl(&mut self, a: u32, v: u32);
}

impl B for Machine {
    #[inline]
    fn rb(&mut self, a: u32) -> u8 {
        self.main_read8(a)
    }
    #[inline]
    fn rw(&mut self, a: u32) -> u16 {
        self.main_read16(a)
    }
    #[inline]
    fn rl(&mut self, a: u32) -> u32 {
        self.main_read32(a)
    }
    #[inline]
    fn wb(&mut self, a: u32, v: u8) {
        self.main_write8(a, v)
    }
    #[inline]
    fn ww(&mut self, a: u32, v: u16) {
        self.main_write16(a, v)
    }
    #[inline]
    fn wl(&mut self, a: u32, v: u32) {
        self.main_write32(a, v)
    }
}

/// `bset.b`; returns whether the bit was already set.
pub fn bset(m: &mut Machine, a: u32, bit: u8) -> bool {
    let v = m.rb(a);
    m.wb(a, v | (1 << bit));
    v & (1 << bit) != 0
}
/// `bclr.b`; returns whether the bit was set.
pub fn bclr(m: &mut Machine, a: u32, bit: u8) -> bool {
    let v = m.rb(a);
    m.wb(a, v & !(1 << bit));
    v & (1 << bit) != 0
}
/// `btst.b`.
pub fn btst(m: &mut Machine, a: u32, bit: u8) -> bool {
    m.rb(a) & (1 << bit) != 0
}

/// The sub-CPU translation for address `pc`. The code overlays all load at $28000 and name themselves at $2800C.
pub fn find_sub(m: &Machine, pc: u32) -> Option<&'static Native> {
    static MAP: std::sync::OnceLock<std::collections::HashMap<u32, &'static Native>> = std::sync::OnceLock::new();
    if (0x28000..0x50000).contains(&pc) {
        let name = &m.prg_ram[0x2800C..0x2801C];
        let (_, t) = sub_o::OVERLAYS.iter().find(|(n, _)| name.starts_with(n))?;
        return t.iter().find(|n| n.pc == pc);
    }
    MAP.get_or_init(|| sub_tables().flat_map(|t| t.iter()).map(|n| (n.pc, n)).collect()).get(&pc).copied()
}

/// Calls the routine at `pc` from translated sub-CPU code.
pub fn call_sub(m: &mut Machine, r: &mut Regs, pc: u32) {
    let pc = pc & 0xFF_FFFF;
    if let Some(n) = find_sub(m, pc) {
        (n.f)(m, r);
    } else if let Some(f) = m.sub_call_orig {
        f(m, r, pc);
    } else {
        panic!("sub routine ${:06x} isn't translated", pc);
    }
}

/// All tables of translated sub-CPU routines.
pub fn sub_tables() -> impl Iterator<Item = &'static [Native]> {
    [sub_sp::TABLE, sub_a::TABLE, sub_b::TABLE, sub_c::TABLE, sub_d::TABLE, sub_e::TABLE, sub_f::TABLE, sub_g::TABLE, sub_h::TABLE, sub_i::TABLE].into_iter()
}

/// Sub CPU bus access.
pub trait S {
    fn srb(&mut self, a: u32) -> u8;
    fn srw(&mut self, a: u32) -> u16;
    fn srl(&mut self, a: u32) -> u32;
    fn swb(&mut self, a: u32, v: u8);
    fn sww(&mut self, a: u32, v: u16);
    fn swl(&mut self, a: u32, v: u32);
    /// `btst.b`
    fn stst(&mut self, a: u32, bit: u8) -> bool;
    /// `bset.b`; returns whether the bit was already set.
    fn sset(&mut self, a: u32, bit: u8) -> bool;
    /// `bclr.b`; returns whether the bit was set.
    fn sclr(&mut self, a: u32, bit: u8) -> bool;
}

impl S for Machine {
    #[inline]
    fn srb(&mut self, a: u32) -> u8 {
        self.sub_read8(a)
    }
    #[inline]
    fn srw(&mut self, a: u32) -> u16 {
        self.sub_read16(a)
    }
    #[inline]
    fn srl(&mut self, a: u32) -> u32 {
        self.sub_read32(a)
    }
    #[inline]
    fn swb(&mut self, a: u32, v: u8) {
        self.sub_write8(a, v)
    }
    #[inline]
    fn sww(&mut self, a: u32, v: u16) {
        self.sub_write16(a, v)
    }
    #[inline]
    fn swl(&mut self, a: u32, v: u32) {
        self.sub_write32(a, v)
    }
    fn stst(&mut self, a: u32, bit: u8) -> bool {
        self.sub_read8(a) & (1 << bit) != 0
    }
    fn sset(&mut self, a: u32, bit: u8) -> bool {
        let v = self.sub_read8(a);
        self.sub_write8(a, v | (1 << bit));
        v & (1 << bit) != 0
    }
    fn sclr(&mut self, a: u32, bit: u8) -> bool {
        let v = self.sub_read8(a);
        self.sub_write8(a, v & !(1 << bit));
        v & (1 << bit) != 0
    }
}

/// `jsr $5F22`: the BIOS CD services, D0.w = function.
pub fn cdbios(m: &mut Machine, r: &mut Regs) {
    let mut b = crate::hw::cd::BiosRegs { d0: r.d[0], d1: r.d[1], a0: r.a[0], a1: r.a[1], carry: false };
    m.bios_cdbios(&mut b);
    r.d[0] = b.d0;
    r.d[1] = b.d1;
    r.a[0] = b.a0;
    r.c = b.carry;
}

/// `jsr $5F16`: the BIOS backup RAM services, D0.w = function.
pub fn bios_brm(m: &mut Machine, r: &mut Regs) {
    let mut b = crate::hw::cd::BiosRegs { d0: r.d[0], d1: r.d[1], a0: r.a[0], a1: r.a[1], carry: false };
    m.bios_brm_sub(&mut b);
    r.d[0] = b.d0;
    r.d[1] = b.d1;
    r.a[0] = b.a0;
    r.c = b.carry;
}

/// `jsr $5F10`: sleeps until the next level 2 interrupt has been taken.
pub fn bios_wait_int2(m: &mut Machine) {
    m.sub_waiting = true;
    while m.sub_waiting {
        m.sub_delay(40);
    }
}

/// `abcd.b`: returns the byte; carry goes to C and X.
pub fn abcd(r: &mut Regs, src: u8, dst: u8) -> u8 {
    let x = r.x as u16;
    let mut lo = (src & 0x0F) as u16 + (dst & 0x0F) as u16 + x;
    let mut res = (src & 0xF0) as u16 + (dst & 0xF0) as u16;
    if lo > 9 {
        lo += 6;
    }
    res += lo;
    let carry = res > 0x99;
    if carry {
        res += 0x60;
    }
    r.c = carry;
    r.x = carry;
    let v = res as u8;
    if v != 0 {
        r.z = false;
    }
    v
}

/// `divu.w`: D = remainder:quotient, or unchanged on overflow.
#[inline]
pub fn divu(d: u32, s: u16) -> u32 {
    let q = d / s as u32;
    if q > 0xFFFF {
        d
    } else {
        (d % s as u32) << 16 | q
    }
}

/// `cmpi.w #k,<v>` then `bmi`: the sign of `v - k`. Not a signed `v < k`, which differs when the subtraction overflows.
#[inline]
pub fn mi_w(v: u16, k: u16) -> bool {
    v.wrapping_sub(k) & 0x8000 != 0
}

/// `move.w #v,ccr`
pub fn set_ccr(r: &mut Regs, v: u8) {
    r.c = v & 1 != 0;
    r.v = v & 2 != 0;
    r.z = v & 4 != 0;
    r.n = v & 8 != 0;
    r.x = v & 16 != 0;
}
