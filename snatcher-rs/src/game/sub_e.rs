//! Sub CPU code from $12030 up to $135A8. Code ends at $131D8; $131DA-$135A7 is data (read from elsewhere).

use super::{call_sub, divu, Native, S, Z};
use crate::cpu::Regs;
use crate::hw::Machine;

/// Sign-extended low word, as an index or `adda.w` operand.
#[inline]
fn sx(v: u32) -> u32 {
    v as u16 as i16 as i32 as u32
}

/// Address `n(a0)`.
#[inline]
fn o(r: &Regs, n: u32) -> u32 {
    r.a[0].wrapping_add(n)
}

/// Low word of a data register.
#[inline]
fn w(r: &Regs, n: usize) -> u16 {
    r.d[n] as u16
}

/// `addq.w` / `addi.w` on memory.
#[inline]
fn addw(m: &mut Machine, a: u32, n: u16) {
    let v = m.srw(a);
    m.sww(a, v.wrapping_add(n));
}

/// `subq.w` on memory; returns the result.
#[inline]
fn subw(m: &mut Machine, a: u32, n: u16) -> u16 {
    let v = m.srw(a).wrapping_sub(n);
    m.sww(a, v);
    v
}

/// `cmpi.w #k,a` / `bmi`
#[inline]
fn cmp_mi(m: &mut Machine, a: u32, k: u16) -> bool {
    (m.srw(a).wrapping_sub(k) as i16) < 0
}

/// `move.b (a3,dN.w),dst`: returns the byte and stores it in dst.
#[inline]
fn tb(m: &mut Machine, r: &mut Regs, dst: usize, base: u32, ix: usize) -> u8 {
    let v = m.srb(base.wrapping_add(sx(r.d[ix])));
    r.db(dst, v);
    v
}

/// `move.w var,d0` `lsl.w #2,d0` `movea.l table(pc,d0.w),a1`: returns a1, the target of the `jmp (a1)`.
fn slot(m: &mut Machine, r: &mut Regs, var: u32, table: u32) -> u32 {
    let v = m.srw(var);
    r.dw(0, v);
    r.dw(0, w(r, 0) << 2);
    r.a[1] = m.srl(table.wrapping_add(sx(r.d[0])));
    r.a[1]
}

/// `lea table,a3`, the second table when $7972 is not zero.
fn pick_a3(m: &mut Machine, r: &mut Regs, a: u32, b: u32) {
    r.a[3] = a;
    if m.srw(0x7972) != 0 {
        r.a[3] = b;
    }
}

/// For the oracle's whole-run comparisons only: when not 0, the random number $12030 and $FD8C (the scenery's
/// animations) draw from is set to this (plus the count of draws since it was set) first, since it's also stepped every
/// frame and so how many frames something took would otherwise change what they draw.
pub static RNG_PIN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Draws since the pin was set, counted apart for each kind of caller (see `rng_pin`).
pub static RNG_DRAWS: [std::sync::atomic::AtomicU32; 4] = [const { std::sync::atomic::AtomicU32::new(0) }; 4];
/// The kind of the next $FD8C draw, set by translated callers that are animations; `fd8c` takes it back to 2.
pub static RNG_SITE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(2);

/// Sets the pin: the n-th draw of each kind gives the same number from here on in either run.
pub fn rng_pin_set(pin: u64) {
    use std::sync::atomic::Ordering::Relaxed;
    RNG_PIN.store(pin | 1, Relaxed);
    for d in &RNG_DRAWS {
        d.store(0, Relaxed);
    }
}

/// Called on entering $12030 (site 0) or $FD8C (1 from $FD68, an object's animation delay; 3 from $F9C2, an object
/// script's repeat count; 2 otherwise), translated or not. Counting the kinds apart keeps an animation's draw landing
/// on the other side of a choice from shifting the script's draws.
pub fn rng_pin(m: &mut Machine, site: usize) {
    use std::sync::atomic::Ordering::Relaxed;
    let p = RNG_PIN.load(Relaxed);
    if p != 0 {
        let n = RNG_DRAWS[site].fetch_add(1, Relaxed);
        let salt = (site as u32).wrapping_mul(0x85EB_CA6B);
        m.swl(0x786A, (p as u32 ^ salt).wrapping_add(n.wrapping_add(1).wrapping_mul(0x9E37_79B9)));
    }
}

/// $12030: D2 = byte $12010[low 5 bits of the $FD96 result].
pub fn sub_12030(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12030", super::cycles::SUB_12030);
    sub_12030_own(m, r);
    m.sub_leave("sub_12030", caller);
}

fn sub_12030_own(m: &mut Machine, r: &mut Regs) {
    rng_pin(m, 0);
    call_sub(m, r, 0xFD96);
    r.dw(0, w(r, 0) & 0x1F);
    r.d[2] = 0;
    tb(m, r, 2, 0x12010, 0);
}

/// $12042: D5 = byte D7.w of the table at $32(a0).
pub fn sub_12042(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12042", super::cycles::SUB_12042);
    sub_12042_own(m, r);
    m.sub_leave("sub_12042", caller);
}

fn sub_12042_own(m: &mut Machine, r: &mut Regs) {
    r.d[5] = 0;
    r.a[1] = m.srl(o(r, 0x32));
    let v = m.srb(r.a[1].wrapping_add(sx(r.d[7])));
    r.db(5, v);
}

/// $1204E: $78E2 -= 2 unless below 2.
pub fn sub_1204e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1204e", super::cycles::SUB_1204E);
    sub_1204e_own(m, r);
    m.sub_leave("sub_1204e", caller);
}

fn sub_1204e_own(m: &mut Machine, _r: &mut Regs) {
    if m.srw(0x78E2) < 2 {
        return;
    }
    subw(m, 0x78E2, 2);
}

/// $1205C: $78E2 += 1 up to a limit of $20 or $30.
pub fn sub_1205c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1205c", super::cycles::SUB_1205C);
    sub_1205c_own(m, r);
    m.sub_leave("sub_1205c", caller);
}

fn sub_1205c_own(m: &mut Machine, r: &mut Regs) {
    r.dw(0, m.srw(0x78E0));
    let d0 = w(r, 0);
    let high = d0 != 0 && d0 != 0xB && m.srw(0x7972) != 0;
    let limit = if high { 0x30 } else { 0x20 };
    if m.srw(0x78E2) >= limit {
        return;
    }
    addw(m, 0x78E2, 1);
}

/// $1208E: dispatch on $78E8.
pub fn sub_1208e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1208e", super::cycles::SUB_1208E);
    sub_1208e_own(m, r);
    m.sub_leave("sub_1208e", caller);
}

fn sub_1208e_own(m: &mut Machine, r: &mut Regs) {
    match slot(m, r, 0x78E8, 0x1209A) {
        0x120B2 => sub_120b2(m, r),
        0x12322 => sub_12322(m, r),
        0x123B2 => sub_123b2(m, r),
        0x12FF6 => sub_12ff6(m, r),
        0x13052 => sub_13052(m, r),
        0x1312E => sub_1312e(m, r),
        a => panic!("$1208E: target ${:x}", a),
    }
}

/// $120B2: dispatch on $78EA.
pub fn sub_120b2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_120b2", super::cycles::SUB_120B2);
    sub_120b2_own(m, r);
    m.sub_leave("sub_120b2", caller);
}

fn sub_120b2_own(m: &mut Machine, r: &mut Regs) {
    match slot(m, r, 0x78EA, 0x120BE) {
        0x120CE => sub_120ce(m, r),
        0x120E8 => sub_120e8(m, r),
        0x12152 => sub_12152(m, r),
        0x12168 => sub_12168(m, r),
        a => panic!("$120B2: target ${:x}", a),
    }
}

/// $120CE
pub fn sub_120ce(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_120ce", super::cycles::SUB_120CE);
    sub_120ce_own(m, r);
    m.sub_leave("sub_120ce", caller);
}

fn sub_120ce_own(m: &mut Machine, r: &mut Regs) {
    addw(m, 0x78EA, 1);
    m.sset(0xFF800F, 5);
    m.sww(0x78E4, 0);
    r.a[1] = 0x11E7E;
    call_sub(m, r, 0xE41A);
}

/// $120E8
pub fn sub_120e8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_120e8", super::cycles::SUB_120E8);
    sub_120e8_own(m, r);
    m.sub_leave("sub_120e8", caller);
}

fn sub_120e8_own(m: &mut Machine, r: &mut Regs) {
    addw(m, 0x78E4, 1);
    if cmp_mi(m, 0x78E4, 2) {
        return;
    }
    if !m.stst(0xFF800E, 5) {
        return;
    }
    m.sclr(0xFF800F, 5);
    m.sww(0x78E4, 0);
    r.a[1] = 0x11E6A;
    call_sub(m, r, 0xE41A);
    r.dw(0, m.srw(0x78E0));
    let d0 = w(r, 0);
    if d0 == 0 || d0 == 0xB {
        addw(m, 0x78EA, 2);
        return;
    }
    r.a[1] = 0x11EE6;
    call_sub(m, r, 0xE81A);
    if m.srw(0x78E0) != 5 {
        r.a[1] = 0x11ED8;
        call_sub(m, r, 0xE81A);
        r.a[1] = 0x11EF4;
        call_sub(m, r, 0xE81A);
    }
    addw(m, 0x78EA, 1);
}

/// $12152
pub fn sub_12152(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12152", super::cycles::SUB_12152);
    sub_12152_own(m, r);
    m.sub_leave("sub_12152", caller);
}

fn sub_12152_own(m: &mut Machine, _r: &mut Regs) {
    let v = m.srw(0xFF802A);
    m.sww(0x7902, v);
    let v = m.srw(0xFF802C);
    m.sww(0x7904, v);
    addw(m, 0x78EA, 1);
}

/// $12168
pub fn sub_12168(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12168", super::cycles::SUB_12168);
    sub_12168_own(m, r);
    m.sub_leave("sub_12168", caller);
}

fn sub_12168_own(m: &mut Machine, r: &mut Regs) {
    r.a[1] = 0x8900;
    m.sww(r.a[1], 0);
    m.swb(r.a[1].wrapping_add(0x25), 3);
    m.sww(r.a[1].wrapping_add(0x2C), 6);
    r.d[0] = 0;
    r.dw(1, 0x11);
    r.a[0] = 0x78F8;
    loop {
        m.sww(r.a[0], w(r, 0));
        r.a[0] = r.a[0].wrapping_add(2);
        if !r.dbf(1) {
            break;
        }
    }
    m.sww(0x8090, 0);
    m.swb(0x80B5, 0);
    m.swb(0x80A7, 0xFF);
    m.sww(0x8180, 0);
    m.swb(0x81A5, 0);
    m.sww(0x80E0, 0);
    m.swb(0x8105, 0);
    m.sww(0x8130, 0);
    m.swb(0x8155, 0);
    m.sww(0x78E6, 0);
    m.sww(0x78F2, 0);
    sub_1220c(m, r);
    r.dw(0, m.srw(0x78E0));
    r.d[1] = 0;
    r.a[3] = 0x11F60;
    tb(m, r, 1, r.a[3], 0);
    m.sww(0x7944, w(r, 1));
    r.a[3] = 0x11F50;
    tb(m, r, 1, r.a[3], 0);
    m.sww(0x78E8, w(r, 1));
    m.sww(0x78EA, 0);
    if m.srw(0x78E2) != 0 {
        return;
    }
    r.a[3] = 0x11F70;
    tb(m, r, 1, r.a[3], 0);
    m.sww(0x78E2, w(r, 1));
}

/// $1220C
pub fn sub_1220c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1220c", super::cycles::SUB_1220C);
    sub_1220c_own(m, r);
    m.sub_leave("sub_1220c", caller);
}

fn sub_1220c_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x8400;
    r.d[0] = 2;
    r.d[1] = 0;
    r.d[2] = 8;
    loop {
        m.sww(o(r, 0x28), w(r, 0));
        m.sww(o(r, 0x2A), w(r, 1));
        m.swb(o(r, 0x24), r.d[1] as u8);
        r.a[0] = r.a[0].wrapping_add(0x50);
        if !r.dbf(2) {
            break;
        }
    }
    r.a[0] = 0x8400;
    r.dw(0, m.srw(0x78E0));
    r.d[1] = 0;
    r.a[3] = 0x11FD0;
    if tb(m, r, 1, r.a[3], 0) != 0 {
        r.d[1] = 0;
        r.d[2] = 8;
        // a0 doesn't advance in the original: nine writes to the same word
        loop {
            m.sww(r.a[0], w(r, 1));
            if !r.dbf(2) {
                break;
            }
        }
    }
    r.d[1] = 0x11;
    r.a[0] = 0x11FEC;
    r.a[1] = 0x7920;
    loop {
        let v = m.srw(r.a[0]);
        m.sww(r.a[1], v);
        r.a[0] = r.a[0].wrapping_add(2);
        r.a[1] = r.a[1].wrapping_add(2);
        if !r.dbf(1) {
            break;
        }
    }
    r.dw(0, m.srw(0x78E0));
    match w(r, 0) {
        2 => {
            m.sww(0x7922, 0x48);
            m.sww(0x7934, 0x8);
            m.sww(0x7928, 0x48);
            m.sww(0x793A, 0x23);
        }
        5 => {
            m.sww(0x7922, 0x5D);
            m.sww(0x7934, 0x36);
        }
        6 => {
            m.sww(0x792C, 0x26);
            m.sww(0x793E, 0x48);
        }
        7 => {
            m.sww(0x792A, 0x96);
            m.sww(0x793C, 0x30);
        }
        9 => {
            m.sww(0x7922, 0x60);
            m.sww(0x7934, 0);
        }
        0xA => {
            m.sww(0x7932, 0);
            m.sww(0x7936, 0);
            m.sww(0x793E, 0x58);
            m.sww(0x7942, 0x58);
        }
        0xD => {
            m.sww(0x7932, 0x18);
            m.sww(0x7936, 0x18);
            m.sww(0x7938, 0x28);
            m.sww(0x7928, 0x6E);
            m.sww(0x793A, 0x27);
            m.sww(0x793C, 0x28);
        }
        _ => {}
    }
}

/// $12322
pub fn sub_12322(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12322", super::cycles::SUB_12322);
    sub_12322_own(m, r);
    m.sub_leave("sub_12322", caller);
}

fn sub_12322_own(m: &mut Machine, r: &mut Regs) {
    sub_12400(m, r);
    match slot(m, r, 0x78FA, 0x12332) {
        0x1233E => {
            m.swb(0x8BA5, 1);
            m.swb(0x8BF5, 1);
            m.sww(0x8BA8, 1);
            m.sww(0x8BF8, 1);
            m.sww(0x7946, 0x80);
            m.sww(0x78FA, 1);
        }
        0x1236C => {
            r.dw(0, m.srw(0x7946));
            if w(r, 0) == 0 {
                m.sww(0x78FA, 2);
                return;
            }
            r.dw(0, w(r, 0) & 0x3F);
            if w(r, 0) == 0 {
                r.d[0] = 0x11;
                r.d[1] = 0;
                call_sub(m, r, 0x150FA);
            }
            subw(m, 0x7946, 1);
        }
        0x12390 => {
            m.sww(0x8B80, 0);
            m.sww(0x8BD0, 0);
            r.d[0] = 0x12;
            r.d[1] = 0;
            call_sub(m, r, 0x150FA);
            m.sww(0x78FA, 0);
            m.sww(0x78E8, 2);
        }
        a => panic!("$12322: target ${:x}", a),
    }
}

/// $123B2
pub fn sub_123b2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_123b2", super::cycles::SUB_123B2);
    sub_123b2_own(m, r);
    m.sub_leave("sub_123b2", caller);
}

fn sub_123b2_own(m: &mut Machine, r: &mut Regs) {
    sub_12400(m, r);
    sub_125f2(m, r);
    if m.srw(0x78E0) != 0xE {
        sub_12884(m, r);
        sub_12b2e(m, r);
        sub_12d9a(m, r);
        sub_12ec8(m, r);
        return;
    }
    if m.srw(0x78EE) != 0 {
        m.sww(0x80E6, 0x70);
        m.sww(0x80EA, 0x38);
    }
    addw(m, 0x78E6, 1);
    if cmp_mi(m, 0x78E6, 0x100) {
        return;
    }
    m.sww(0x78E8, 3);
    m.sww(0x78EA, 0);
}

/// $12400
pub fn sub_12400(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12400", super::cycles::SUB_12400);
    sub_12400_own(m, r);
    m.sub_leave("sub_12400", caller);
}

fn sub_12400_own(m: &mut Machine, r: &mut Regs) {
    r.dw(0, m.srw(0x78F8));
    if w(r, 0) >= 2 {
        sub_1254e(m, r);
        return;
    }
    m.sww(0x813A, 0);
    m.sww(0x8136, 0);
    if m.srw(0x78F2) != 0 {
        return;
    }
    if !cmp_mi(m, 0x78E8, 4) {
        return;
    }
    r.db(0, m.srb(0x7991));
    if m.srw(0x7972) != 0 {
        r.db(0, m.srb(0x7985));
    }
    if r.d[0] & (1 << 6) != 0 {
        r.d[7] = 0;
        m.sww(0x7970, w(r, 7));
        let v = m.srw(0x78F8) ^ 1;
        m.sww(0x78F8, v);
        let mut skip_12484 = false;
        if v != 0 {
            r.dw(6, m.srw(0x78E0));
            r.a[3] = 0x11F20;
            r.d[0] = 0;
            tb(m, r, 0, r.a[3], 6);
            r.dw(1, 0xFF);
            call_sub(m, r, 0x150EE);
            r.d[7] = 1;
            m.sww(0x7918, w(r, 7));
            if m.srw(0x7972) != 0 {
                m.sww(0x7970, w(r, 7));
                m.sww(0x80E0, 0);
                skip_12484 = true;
            }
        }
        if !skip_12484 {
            m.sww(0x80E0, w(r, 7));
            m.sww(0x7900, 4);
            m.sww(0x80E6, 0x70);
            m.sww(0x80EA, 0x38);
        }
        m.sww(0x8130, w(r, 7));
    }
    if m.srw(0x78F8) == 0 {
        return;
    }
    if m.srw(0x7972) != 0 {
        return;
    }
    if m.srw(0x78EE) != 0 {
        return;
    }
    r.d[7] = 0;
    r.db(7, m.srb(0x7990));
    r.d[5] = 0;
    r.d[4] = 4;
    if r.d[7] & (1 << 3) != 0 {
        r.dw(5, w(r, 5).wrapping_add(2));
        r.dw(4, w(r, 4).wrapping_add(1));
    }
    if r.d[7] & (1 << 2) != 0 {
        r.dw(4, w(r, 4).wrapping_add(0xFFFF));
    } else {
        r.dw(5, w(r, 5).wrapping_add(2));
    }
    r.a[3] = 0x11FE0;
    r.a[3] = r.a[3].wrapping_add(sx(r.d[5]));
    let v = m.srw(r.a[3]);
    m.sww(0x80E6, v);
    r.d[6] = 0;
    if r.d[7] & (1 << 1) != 0 {
        r.dw(6, w(r, 6).wrapping_add(2));
        r.dw(4, w(r, 4).wrapping_add(3));
    }
    if r.d[7] & 1 != 0 {
        r.dw(4, w(r, 4).wrapping_add(0xFFFD));
    } else {
        r.dw(6, w(r, 6).wrapping_add(2));
    }
    r.a[3] = 0x11FE6;
    r.a[3] = r.a[3].wrapping_add(sx(r.d[6]));
    let v = m.srw(r.a[3]);
    m.sww(0x80EA, v);
    m.sww(0x7900, w(r, 4));
}

/// $12516
pub fn sub_12516(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12516", super::cycles::SUB_12516);
    sub_12516_own(m, r);
    m.sub_leave("sub_12516", caller);
}

fn sub_12516_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    r.db(0, m.srb(0x798A));
    r.d[4] = 0;
    if w(r, 0) >= 0x60 {
        r.d[4] = 1;
        if w(r, 0) >= 0xA0 {
            r.d[4] = 2;
        }
    }
    r.d[1] = 0;
    r.db(1, m.srb(0x798B));
    r.d[5] = 0;
    if w(r, 1) >= 0x30 {
        r.d[5] = 3;
        if w(r, 1) >= 0x58 {
            r.d[5] = 6;
        }
    }
    r.dw(5, w(r, 5).wrapping_add(w(r, 4)));
    m.sww(0x7900, w(r, 5));
}

/// $1254E
pub fn sub_1254e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1254e", super::cycles::SUB_1254E);
    sub_1254e_own(m, r);
    m.sub_leave("sub_1254e", caller);
}

fn sub_1254e_own(m: &mut Machine, r: &mut Regs) {
    r.dw(0, m.srw(0x78F8));
    r.dw(0, w(r, 0) & 2);
    if w(r, 0) == 0 {
        l_125ec(m);
        return;
    }
    call_sub(m, r, 0xFD96);
    r.dw(7, w(r, 0));
    r.dw(7, w(r, 7) & 0xF);
    r.dw(6, w(r, 7));
    r.dw(6, w(r, 6).wrapping_add(0xFFF8));
    m.sww(0x8136, w(r, 6));
    r.dw(7, w(r, 7).wrapping_sub(8));
    addw(m, 0x80EA, w(r, 7));
    call_sub(m, r, 0xFD96);
    r.dw(7, w(r, 0));
    r.dw(7, w(r, 7) & 0xF);
    r.dw(6, w(r, 7));
    r.dw(6, w(r, 6).wrapping_add(0xFFF8));
    m.sww(0x813A, w(r, 6));
    r.dw(7, w(r, 7).wrapping_sub(8));
    addw(m, 0x80E6, w(r, 7));
    l_125de(m, r);
}

/// $1259C: nothing in the program reaches this code (the `bra` at $1259A jumps over it). Falls through to $125DE.
pub fn sub_1259c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1259c", super::cycles::SUB_1259C);
    sub_1259c_own(m, r);
    m.sub_leave("sub_1259c", caller);
}

fn sub_1259c_own(m: &mut Machine, r: &mut Regs) {
    r.dw(6, w(r, 7));
    r.dw(6, w(r, 6) ^ 0xFF);
    r.dw(0, w(r, 6));
    let v = m.srw(0x7902);
    r.dw(0, w(r, 0).wrapping_add(v));
    m.sww(0x8F28, w(r, 0));
    let v = m.srw(0x7904);
    m.sww(0x8F2C, v);
    r.d[0] = 1;
    call_sub(m, r, 0xF3F8);
    if w(r, 6) < 0x80 {
        l_125ec(m);
        return;
    }
    r.dw(0, 0xFFFF);
    let v = m.srw(0x7902);
    r.dw(0, w(r, 0).wrapping_add(v));
    m.sww(0x8F28, w(r, 0));
    let v = m.srw(0x7904);
    m.sww(0x8F2C, v);
    r.d[0] = 1;
    call_sub(m, r, 0xF3F8);
    l_125de(m, r);
}

fn l_125de(m: &mut Machine, r: &mut Regs) {
    r.dw(0, m.srw(0x78E2));
    r.dw(0, w(r, 0) >> 2);
    r.dw(0, w(r, 0).wrapping_add(0x18));
    m.sww(0x7946, w(r, 0));
    l_125ec(m);
}

fn l_125ec(m: &mut Machine) {
    subw(m, 0x78F8, 2);
}

/// $125F2
pub fn sub_125f2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_125f2", super::cycles::SUB_125F2);
    sub_125f2_own(m, r);
    m.sub_leave("sub_125f2", caller);
}

fn sub_125f2_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x8090;
    if m.srw(0x7972) != 0 && m.srw(o(r, 0x2C)) != 0 {
        addw(m, o(r, 0x2C), 1);
        if !cmp_mi(m, o(r, 0x2C), 2) {
            m.sww(o(r, 0x2C), 0);
            sub_12516(m, r);
        }
    }
    match slot(m, r, 0x78FA, 0x12624) {
        0x1263C => sub_1263c(m, r),
        0x126B8 => l_126b8(m, r),
        0x12712 => sub_12712(m, r),
        0x1274A => sub_1274a(m, r),
        0x12698 => sub_12698(m, r),
        0x126A8 => sub_126a8(m, r),
        a => panic!("$125F2: target ${:x}", a),
    }
}

/// $1263C
pub fn sub_1263c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1263c", super::cycles::SUB_1263C);
    sub_1263c_own(m, r);
    m.sub_leave("sub_1263c", caller);
}

fn sub_1263c_own(m: &mut Machine, r: &mut Regs) {
    if m.srw(r.a[0]) != 0 {
        return;
    }
    if m.srb(o(r, 0x17)) != 0xFF {
        return;
    }
    if m.srw(0x78E8) == 4 {
        return;
    }
    if m.srw(0x78F8) != 1 {
        return;
    }
    r.db(0, m.srb(0x7991));
    if m.srw(0x7972) != 0 {
        r.db(0, m.srb(0x7985));
    }
    if r.d[0] & (1 << 6) != 0 {
        return;
    }
    if r.d[0] & (1 << 5) == 0 {
        return;
    }
    if m.srw(0x78E0) == 0xE {
        m.sww(0x78EE, 1);
    }
    addw(m, 0x7908, 1);
    m.sww(0x78FA, 4);
    if m.srw(0x7972) != 0 {
        m.sww(o(r, 0x2C), 1);
    }
}

/// $12698
pub fn sub_12698(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12698", super::cycles::SUB_12698);
    sub_12698_own(m, r);
    m.sub_leave("sub_12698", caller);
}

fn sub_12698_own(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x78E2) < 0x10 {
        sub_126a8(m, r);
        return;
    }
    m.sww(0x78FA, 5);
}

/// $126A8. Table entry 1 of $12624 is $126B8, the middle of this routine.
pub fn sub_126a8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_126a8", super::cycles::SUB_126A8);
    sub_126a8_own(m, r);
    m.sub_leave("sub_126a8", caller);
}

fn sub_126a8_own(m: &mut Machine, r: &mut Regs) {
    m.sww(0x78FA, 1);
    if m.srw(0x78E2) >= 4 {
        return;
    }
    l_126b8(m, r);
}

/// $126B8. $2A is written as an absolute address in the original (`move.w #2,$2a.w`, not `$2a(a0)`).
fn l_126b8(m: &mut Machine, r: &mut Regs) {
    m.sww(r.a[0], 1);
    m.sww(0x2A, 2);
    m.sww(o(r, 0x28), 0);
    r.d[0] = 4;
    if m.srw(0x78E0) != 0xE {
        r.d[0] = 0;
        r.db(0, m.srb(0x7901));
    }
    m.swb(o(r, 0x17), r.d[0] as u8);
    r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
    r.a[3] = 0x11FEC;
    r.a[3] = r.a[3].wrapping_add(sx(r.d[0]));
    let v = m.srw(r.a[3]);
    m.sww(o(r, 0x6), v);
    r.a[3] = 0x11FFE;
    r.a[3] = r.a[3].wrapping_add(sx(r.d[0]));
    let v = m.srw(r.a[3]);
    m.sww(o(r, 0xA), v);
    m.sww(0x78FA, 2);
    r.dw(0, m.srw(0x78E0));
    r.a[3] = 0x11F30;
    tb(m, r, 0, r.a[3], 0);
    r.dw(1, 0xFF);
    call_sub(m, r, 0x150EE);
}

/// $12712
pub fn sub_12712(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12712", super::cycles::SUB_12712);
    sub_12712_own(m, r);
    m.sub_leave("sub_12712", caller);
}

fn sub_12712_own(m: &mut Machine, r: &mut Regs) {
    if m.srw(o(r, 0x28)) < 4 {
        return;
    }
    if m.srw(0x78E0) != 0xE {
        m.sww(0x78FA, 3);
        return;
    }
    m.sww(0x790C, 1);
    m.sww(0x78E8, 3);
    m.sww(0x78EA, 0);
    r.d[0] = 0;
    r.db(0, 0x47);
    r.dw(1, 0xFF);
    call_sub(m, r, 0x150EE);
}

/// $1274A
pub fn sub_1274a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1274a", super::cycles::SUB_1274A);
    sub_1274a_own(m, r);
    m.sub_leave("sub_1274a", caller);
}

fn sub_1274a_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    r.d[7] = 0;
    r.db(7, m.srb(o(r, 0x17)));
    r.d[6] = 0x50;
    r.d[6] = w(r, 6) as u32 * w(r, 7) as u32;
    r.a[1] = 0x8400;
    r.a[1] = r.a[1].wrapping_add(sx(r.d[6]));
    r.db(0, m.srb(r.a[1].wrapping_add(0x24)));
    r.dw(0, w(r, 0) & 0xF);
    if w(r, 0) < 2 || w(r, 0) >= 5 {
        l_1282e(m, r);
        return;
    }
    r.db(0, m.srb(r.a[1].wrapping_add(0x24)));
    r.dw(0, w(r, 0) & 0xF0);
    r.dw(0, w(r, 0) | 6);
    m.swb(r.a[1].wrapping_add(0x24), r.d[0] as u8);
    r.dw(0, w(r, 0) >> 4);
    r.dw(0, w(r, 0) & 1);
    if w(r, 0) == 0 {
        addw(m, 0x790C, 1);
        sub_1204e(m, r);
        r.dw(6, m.srw(0x78E0));
        r.a[3] = 0x11FD0;
        r.d[0] = 0;
        if tb(m, r, 0, r.a[3], 6) == 0 {
            r.d[0] = 0xE;
            r.dw(1, 0xFF);
            call_sub(m, r, 0x150EE);
        }
    } else {
        r.dw(0, m.srw(0x790A));
        r.dw(0, w(r, 0) & 7);
        if w(r, 0) == 7 {
            sub_1204e(m, r);
        }
        addw(m, 0x790A, 1);
        r.dw(0, m.srw(0x78E0));
        if w(r, 0) == 0 || w(r, 0) == 0xB {
            m.sww(0x8C70, 1);
            m.swb(0x8C95, 1);
            addw(m, 0x8C98, 1);
        }
        r.dw(6, m.srw(0x78E0));
        r.a[3] = 0x11F10;
        r.d[0] = 0;
        tb(m, r, 0, r.a[3], 6);
        r.dw(1, 0xFF);
        call_sub(m, r, 0x150EE);
    }
    // $12808
    if w(r, 6) == 0xA {
        l_12862(m, r);
        return;
    }
    if w(r, 6) == 9 {
        m.sww(0x7970, 0);
        m.sww(0x78F2, 1);
    }
    l_1281e(m, r);
}

fn l_1281e(m: &mut Machine, r: &mut Regs) {
    m.swb(o(r, 0x17), 0xFF);
    m.sww(r.a[0], 0);
    m.sww(0x78FA, 0);
}

fn l_1282e(m: &mut Machine, r: &mut Regs) {
    r.dw(6, m.srw(0x78E0));
    if w(r, 6) == 0xA {
        l_12862(m, r);
        return;
    }
    let mut skip = false;
    if m.srw(0x7972) == 0 {
        r.a[3] = 0x11FD0;
        r.d[0] = 0;
        skip = tb(m, r, 0, r.a[3], 6) != 0;
    }
    if !skip {
        sub_1205c(m, r);
    }
    l_12850(m, r);
}

fn l_12850(m: &mut Machine, r: &mut Regs) {
    addw(m, 0x790E, 1);
    if m.srw(0x790E) == 0 {
        m.sww(0x790E, 0xFF);
    }
    l_1281e(m, r);
}

fn l_12862(m: &mut Machine, r: &mut Regs) {
    r.a[3] = 0x12CE2;
    tb(m, r, 0, r.a[3], 7);
    r.dw(0, w(r, 0) & 2);
    if w(r, 0) == 0 {
        l_12850(m, r);
        return;
    }
    r.d[0] = 0x32;
    r.dw(1, 0xFF);
    call_sub(m, r, 0x150EE);
    sub_12e66(m, r);
    l_1281e(m, r);
}

/// $12884: runs $1289E for each $50-byte block from $8400 below $86D0.
pub fn sub_12884(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12884", super::cycles::SUB_12884);
    sub_12884_own(m, r);
    m.sub_leave("sub_12884", caller);
}

fn sub_12884_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x8400;
    m.sww(0x78EC, 0);
    loop {
        sub_1289e(m, r);
        r.a[0] = r.a[0].wrapping_add(0x50);
        if r.a[0] >= 0x86D0 {
            break;
        }
    }
}

/// $1289E: dispatch on the low nibble of $24(a0).
pub fn sub_1289e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1289e", super::cycles::SUB_1289E);
    sub_1289e_own(m, r);
    m.sub_leave("sub_1289e", caller);
}

fn sub_1289e_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    r.db(0, m.srb(o(r, 0x24)));
    if w(r, 0) == 0xFF {
        r.d[0] = 0;
    }
    r.dw(0, w(r, 0) & 0xF);
    if w(r, 0) != 0 {
        addw(m, 0x78EC, 1);
    }
    r.dw(0, w(r, 0) << 2);
    r.a[1] = m.srl(0x128BEu32.wrapping_add(sx(r.d[0])));
    match r.a[1] {
        0x128DE => sub_128de(m, r),
        0x1291A => sub_1291a(m, r),
        0x12948 => sub_12948(m, r),
        0x129A0 => sub_129a0(m, r),
        0x12A0C => sub_12a0c(m, r),
        0x12A72 => sub_12a72(m, r),
        0x12AB4 => sub_12ab4(m, r),
        0x12AF0 => sub_12af0(m, r),
        a => panic!("$1289E: target ${:x}", a),
    }
}

/// $128DE
pub fn sub_128de(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_128de", super::cycles::SUB_128DE);
    sub_128de_own(m, r);
    m.sub_leave("sub_128de", caller);
}

fn sub_128de_own(m: &mut Machine, r: &mut Regs) {
    r.d[7] = 0;
    sub_12042(m, r);
    if w(r, 5) == 2 {
        m.swb(o(r, 0x25), 3);
        return;
    }
    if w(r, 5) < 0x80 && m.srb(o(r, 0x24)) != 0xFF {
        m.sww(o(r, 0), 1);
        return;
    }
    m.swb(o(r, 0x24), 0xFF);
    m.swb(o(r, 0x25), 3);
    m.sww(o(r, 0), 0);
}

/// $1291A
pub fn sub_1291a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1291a", super::cycles::SUB_1291A);
    sub_1291a_own(m, r);
    m.sub_leave("sub_1291a", caller);
}

fn sub_1291a_own(m: &mut Machine, r: &mut Regs) {
    m.swb(o(r, 0x25), 0);
    r.d[7] = 1;
    sub_12920(m, r);
}

/// $12920: entered with D7.
pub fn sub_12920(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12920", super::cycles::SUB_12920);
    sub_12920_own(m, r);
    m.sub_leave("sub_12920", caller);
}

fn sub_12920_own(m: &mut Machine, r: &mut Regs) {
    sub_12042(m, r);
    if w(r, 5) != m.srw(o(r, 0x28)) {
        return;
    }
    r.dw(5, w(r, 5).wrapping_add(2));
    m.sww(o(r, 0x28), w(r, 5));
    l_12934(m, r);
}

fn l_12934(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(o(r, 0x24)).wrapping_add(1);
    m.swb(o(r, 0x24), v);
    sub_12030(m, r);
    r.dw(2, w(r, 2) << 1);
    let v = m.srw(0x78E2);
    r.dw(2, w(r, 2).wrapping_add(v));
    m.sww(o(r, 0x2C), w(r, 2));
}

/// $12948
pub fn sub_12948(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12948", super::cycles::SUB_12948);
    sub_12948_own(m, r);
    m.sub_leave("sub_12948", caller);
}

fn sub_12948_own(m: &mut Machine, r: &mut Regs) {
    if (subw(m, o(r, 0x2C), 1) as i16) >= 0 {
        return;
    }
    r.d[7] = 2;
    sub_12920(m, r);
    r.db(0, m.srb(o(r, 0x24)));
    r.dw(0, w(r, 0) & 0xF);
    if w(r, 0) == 2 {
        m.sww(o(r, 0x2C), 0);
        return;
    }
    r.dw(6, m.srw(0x78E0));
    r.a[3] = 0x11FD0;
    r.d[1] = 0;
    if tb(m, r, 1, r.a[3], 6) == 0 {
        return;
    }
    pick_a3(m, r, 0x11F80, 0x11F90);
    r.d[0] = 0;
    tb(m, r, 0, r.a[3], 6);
    if w(r, 0) >= m.srw(0x790A) {
        return;
    }
    r.d[7] = 5;
    sub_12ad2(m, r);
}

/// $129A0
pub fn sub_129a0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_129a0", super::cycles::SUB_129A0);
    sub_129a0_own(m, r);
    m.sub_leave("sub_129a0", caller);
}

fn sub_129a0_own(m: &mut Machine, r: &mut Regs) {
    if (subw(m, o(r, 0x2C), 1) as i16) >= 0 {
        return;
    }
    r.d[7] = 3;
    sub_12920(m, r);
    r.db(0, m.srb(o(r, 0x24)));
    r.dw(0, w(r, 0) & 0xF);
    if w(r, 0) == 3 {
        m.sww(o(r, 0x2C), 0);
        return;
    }
    r.dw(6, m.srw(0x78E0));
    r.a[3] = 0x11FD0;
    r.d[0] = 0;
    if tb(m, r, 0, r.a[3], 6) == 0 {
        return;
    }
    r.db(0, m.srb(o(r, 0x24)));
    r.dw(0, w(r, 0) & 0xF0);
    if w(r, 0) == 0x20 {
        return;
    }
    if m.srw(0x78FE) != 0 {
        return;
    }
    if m.srw(0x7946) != 0 {
        return;
    }
    if m.srw(0x78F8) >= 2 {
        return;
    }
    r.d[1] = r.a[0];
    r.d[1] = r.d[1].wrapping_sub(0x8400);
    r.d[1] = divu(r.d[1], 0x50);
    m.sww(0x791A, w(r, 1));
    m.sww(0x78FE, 1);
}

/// $12A0C
pub fn sub_12a0c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12a0c", super::cycles::SUB_12A0C);
    sub_12a0c_own(m, r);
    m.sub_leave("sub_12a0c", caller);
}

fn sub_12a0c_own(m: &mut Machine, r: &mut Regs) {
    if (subw(m, o(r, 0x2C), 1) as i16) >= 0 {
        return;
    }
    r.d[7] = 4;
    sub_12920(m, r);
    r.db(0, m.srb(o(r, 0x24)));
    r.dw(0, w(r, 0) & 0xF);
    if w(r, 0) == 4 {
        m.sww(o(r, 0x2C), 0);
        return;
    }
    r.dw(6, m.srw(0x78E0));
    r.a[3] = 0x11FD0;
    r.d[0] = 0;
    if tb(m, r, 0, r.a[3], 6) == 0 {
        return;
    }
    r.db(0, r.d[0] as u8 & 0x80);
    if r.d[0] as u8 == 0 {
        pick_a3(m, r, 0x11F80, 0x11F90);
        r.d[0] = 0;
        tb(m, r, 0, r.a[3], 6);
        if w(r, 0) >= m.srw(0x790A) {
            return;
        }
        sub_12030(m, r);
        if w(r, 2) >= 6 {
            return;
        }
    }
    r.d[7] = 3;
    sub_12ad2(m, r);
}

/// $12A72
pub fn sub_12a72(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12a72", super::cycles::SUB_12A72);
    sub_12a72_own(m, r);
    m.sub_leave("sub_12a72", caller);
}

fn sub_12a72_own(m: &mut Machine, r: &mut Regs) {
    r.d[7] = 5;
    sub_12920(m, r);
    r.db(0, m.srb(o(r, 0x24)));
    r.dw(0, w(r, 0) & 0xF);
    if w(r, 0) == 5 {
        return;
    }
    subw(m, o(r, 0x28), 2);
    r.dw(6, m.srw(0x78E0));
    r.a[3] = 0x11FD0;
    r.d[0] = 0;
    if tb(m, r, 0, r.a[3], 6) == 0 {
        r.d[0] = 0;
        r.db(0, m.srb(o(r, 0x24)));
        if w(r, 0) >= 0x30 {
            addw(m, 0x7910, 1);
        }
    }
    m.swb(o(r, 0x24), 0);
}

/// $12AB4
pub fn sub_12ab4(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12ab4", super::cycles::SUB_12AB4);
    sub_12ab4_own(m, r);
    m.sub_leave("sub_12ab4", caller);
}

fn sub_12ab4_own(m: &mut Machine, r: &mut Regs) {
    r.d[7] = 7;
    r.dw(7, w(r, 7).wrapping_sub(1));
    r.db(0, m.srb(o(r, 0x24)));
    r.dw(0, w(r, 0) & 0xF0);
    r.dw(0, w(r, 0).wrapping_add(w(r, 7)));
    m.swb(o(r, 0x24), r.d[0] as u8);
    sub_12042(m, r);
    m.sww(o(r, 0x28), w(r, 5));
    l_12934(m, r);
}

/// $12AD2: entered with D7.
pub fn sub_12ad2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12ad2", super::cycles::SUB_12AD2);
    sub_12ad2_own(m, r);
    m.sub_leave("sub_12ad2", caller);
}

fn sub_12ad2_own(m: &mut Machine, r: &mut Regs) {
    r.dw(7, w(r, 7).wrapping_sub(1));
    r.db(0, m.srb(o(r, 0x24)));
    r.dw(0, w(r, 0) & 0xF0);
    r.dw(0, w(r, 0).wrapping_add(w(r, 7)));
    m.swb(o(r, 0x24), r.d[0] as u8);
    sub_12042(m, r);
    r.dw(5, w(r, 5).wrapping_add(2));
    m.sww(o(r, 0x28), w(r, 5));
    l_12934(m, r);
}

/// $12AF0
pub fn sub_12af0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12af0", super::cycles::SUB_12AF0);
    sub_12af0_own(m, r);
    m.sub_leave("sub_12af0", caller);
}

fn sub_12af0_own(m: &mut Machine, r: &mut Regs) {
    r.d[7] = 7;
    sub_12920(m, r);
    r.db(0, m.srb(o(r, 0x24)));
    r.dw(0, w(r, 0) & 0xF);
    if w(r, 0) != 8 {
        return;
    }
    subw(m, o(r, 0x28), 2);
    m.swb(o(r, 0x24), 0);
    if m.srw(0x78E0) == 0 {
        return;
    }
    if m.srw(0x78E0) == 0xB {
        return;
    }
    if m.srw(0x78E0) == 7 {
        return;
    }
    m.swb(o(r, 0x25), 3);
}

/// $12B2E: dispatch on $78FC.
pub fn sub_12b2e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12b2e", super::cycles::SUB_12B2E);
    sub_12b2e_own(m, r);
    m.sub_leave("sub_12b2e", caller);
}

fn sub_12b2e_own(m: &mut Machine, r: &mut Regs) {
    match slot(m, r, 0x78FC, 0x12B3A) {
        0x12B46 => sub_12b46(m, r),
        0x12BD2 => sub_12bd2(m, r),
        0x12D1E => sub_12d1e(m, r),
        a => panic!("$12B2E: target ${:x}", a),
    }
}

/// $12B46
pub fn sub_12b46(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12b46", super::cycles::SUB_12B46);
    sub_12b46_own(m, r);
    m.sub_leave("sub_12b46", caller);
}

fn sub_12b46_own(m: &mut Machine, r: &mut Regs) {
    if (subw(m, 0x7944, 1) as i16) >= 0 {
        return;
    }
    r.dw(0, m.srw(0x78E0));
    pick_a3(m, r, 0x11F80, 0x11F90);
    r.d[1] = 0;
    if tb(m, r, 1, r.a[3], 0) != 0 && w(r, 1) <= m.srw(0x790A) {
        return;
    }
    r.a[3] = 0x11FA0;
    r.d[1] = 0;
    if tb(m, r, 1, r.a[3], 0) != 0 && w(r, 1) == m.srw(0x7906) {
        return;
    }
    pick_a3(m, r, 0x11FB0, 0x11FC0);
    r.d[1] = 0;
    tb(m, r, 1, r.a[3], 0);
    if w(r, 1) == m.srw(0x78EC) {
        return;
    }
    sub_12030(m, r);
    r.dw(2, w(r, 2) << 1);
    r.dw(2, w(r, 2).wrapping_add(0x10));
    let v = m.srw(0x78E2);
    r.dw(2, w(r, 2).wrapping_add(v));
    m.sww(0x7944, w(r, 2));
    sub_12030(m, r);
    if w(r, 2) >= 7 {
        m.sww(0x7944, 5);
    }
    m.sww(0x78FC, 1);
}

/// $12BD2
pub fn sub_12bd2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12bd2", super::cycles::SUB_12BD2);
    sub_12bd2_own(m, r);
    m.sub_leave("sub_12bd2", caller);
}

fn sub_12bd2_own(m: &mut Machine, r: &mut Regs) {
    sub_12030(m, r);
    r.dw(7, w(r, 2));
    r.a[0] = 0x8400;
    r.d[2] = w(r, 2) as u32 * 0x50;
    r.a[0] = r.a[0].wrapping_add(sx(r.d[2]));
    m.swl(0x791C, r.a[0]);
    r.db(0, m.srb(o(r, 0x24)));
    if r.d[0] as u8 == 0xFF {
        return;
    }
    r.dw(0, w(r, 0) & 0xF);
    if w(r, 0) != 0 {
        return;
    }
    m.sww(0x78FC, 2);
    addw(m, 0x7906, 1);
    sub_12c1e(m, r);
    r.dw(0, w(r, 0) << 4);
    m.swb(o(r, 0x24), r.d[0] as u8);
    if r.d[0] as u8 != 0x20 {
        return;
    }
    addw(m, 0x7914, 1);
    subw(m, 0x7906, 1);
}

/// $12C1E: dispatch on $78E0; the value goes back in D0.
pub fn sub_12c1e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12c1e", super::cycles::SUB_12C1E);
    sub_12c1e_own(m, r);
    m.sub_leave("sub_12c1e", caller);
}

fn sub_12c1e_own(m: &mut Machine, r: &mut Regs) {
    match slot(m, r, 0x78E0, 0x12C2A) {
        0x12C66 => sub_12c66(m, r),
        0x12C82 => sub_12c82(m, r),
        0x12CA4 => sub_12ca4(m, r),
        0x12CA8 => sub_12ca8(m, r),
        0x12CD2 => sub_12cd2(m, r),
        0x12CDA => sub_12cda(m, r),
        0x12CEC => sub_12cec(m, r),
        a => panic!("$12C1E: target ${:x}", a),
    }
}

/// $12C66
pub fn sub_12c66(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12c66", super::cycles::SUB_12C66);
    sub_12c66_own(m, r);
    m.sub_leave("sub_12c66", caller);
}

fn sub_12c66_own(m: &mut Machine, r: &mut Regs) {
    sub_12030(m, r);
    r.d[1] = 0;
    r.dw(2, w(r, 2) & 3);
    tb(m, r, 1, 0x12C9A, 2);
    r.dw(0, w(r, 1));
    r.dw(1, w(r, 1).wrapping_sub(1));
    sub_12cf0(m, r);
    m.sww(o(r, 0x28), 2);
}

/// $12C82
pub fn sub_12c82(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12c82", super::cycles::SUB_12C82);
    sub_12c82_own(m, r);
    m.sub_leave("sub_12c82", caller);
}

fn sub_12c82_own(m: &mut Machine, r: &mut Regs) {
    sub_12030(m, r);
    r.d[1] = 0;
    tb(m, r, 1, 0x12C9A, 2);
    r.dw(0, w(r, 1));
    r.dw(1, w(r, 1).wrapping_add(1));
    sub_12cf0(m, r);
    m.sww(o(r, 0x28), 2);
}

/// $12CA4
pub fn sub_12ca4(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12ca4", super::cycles::SUB_12CA4);
    sub_12ca4_own(m, r);
    m.sub_leave("sub_12ca4", caller);
}

fn sub_12ca4_own(_m: &mut Machine, r: &mut Regs) {
    r.d[0] = 1;
}

/// $12CA8
pub fn sub_12ca8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12ca8", super::cycles::SUB_12CA8);
    sub_12ca8_own(m, r);
    m.sub_leave("sub_12ca8", caller);
}

fn sub_12ca8_own(m: &mut Machine, r: &mut Regs) {
    r.dw(1, w(r, 7));
    r.d[0] = 0;
    if w(r, 1) < 3 {
        r.d[0] = 1;
    }
    let v = m.srw(0x7912);
    r.dw(0, w(r, 0) | v);
    r.dw(1, w(r, 0));
    r.dw(0, w(r, 0) & 2);
    r.dw(0, w(r, 0) ^ 2);
    m.sww(0x7912, w(r, 0));
    sub_12cf0(m, r);
    r.dw(0, w(r, 1));
    r.dw(0, w(r, 0) << 1);
    r.dw(0, w(r, 0) | 1);
}

/// $12CD2
pub fn sub_12cd2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12cd2", super::cycles::SUB_12CD2);
    sub_12cd2_own(m, r);
    m.sub_leave("sub_12cd2", caller);
}

fn sub_12cd2_own(m: &mut Machine, r: &mut Regs) {
    r.d[1] = 0;
    sub_12cf0(m, r);
    r.d[0] = 1;
}

/// $12CDA
pub fn sub_12cda(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12cda", super::cycles::SUB_12CDA);
    sub_12cda_own(m, r);
    m.sub_leave("sub_12cda", caller);
}

fn sub_12cda_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    tb(m, r, 0, 0x12CE2, 7);
}

/// $12CEC
pub fn sub_12cec(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12cec", super::cycles::SUB_12CEC);
    sub_12cec_own(m, r);
    m.sub_leave("sub_12cec", caller);
}

fn sub_12cec_own(_m: &mut Machine, r: &mut Regs) {
    r.d[0] = 2;
}

/// $12CF0: copies fields of the $50-byte block number D1.w at $8220 to the block at A0.
pub fn sub_12cf0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12cf0", super::cycles::SUB_12CF0);
    sub_12cf0_own(m, r);
    m.sub_leave("sub_12cf0", caller);
}

fn sub_12cf0_own(m: &mut Machine, r: &mut Regs) {
    r.dw(2, w(r, 1));
    r.a[2] = 0x8220;
    r.d[2] = w(r, 2) as u32 * 0x50;
    r.a[2] = r.a[2].wrapping_add(sx(r.d[2]));
    let v = m.srb(r.a[2].wrapping_add(0x16));
    m.swb(o(r, 0x16), v);
    let v = m.srw(r.a[2].wrapping_add(0x2A));
    m.sww(o(r, 0x2A), v);
    let v = m.srl(r.a[2].wrapping_add(0x2E));
    m.swl(o(r, 0x2E), v);
    let v = m.srl(r.a[2].wrapping_add(0x32));
    m.swl(o(r, 0x32), v);
    let v = m.srl(r.a[2].wrapping_add(0x36));
    m.swl(o(r, 0x36), v);
}

/// $12D1E
pub fn sub_12d1e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12d1e", super::cycles::SUB_12D1E);
    sub_12d1e_own(m, r);
    m.sub_leave("sub_12d1e", caller);
}

fn sub_12d1e_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = m.srl(0x791C);
    r.d[7] = 0;
    sub_12042(m, r);
    if w(r, 5) != 2 {
        r.dw(5, w(r, 5).wrapping_add(2));
    }
    m.sww(o(r, 0x28), w(r, 5));
    m.sww(o(r, 0), 1);
    r.db(0, m.srb(o(r, 0x24)));
    if w(r, 0) != 0x20 {
        r.dw(6, m.srw(0x78E0));
        if w(r, 6) == 0 || w(r, 6) == 0xB {
            m.sww(0x8C20, 1);
            m.swb(0x8C45, 1);
            addw(m, 0x8C48, 1);
        }
    }
    r.d[0] = 0;
    r.db(0, m.srb(o(r, 0x24)));
    r.dw(0, w(r, 0) & 0xF0);
    r.dw(0, w(r, 0) | 1);
    m.swb(o(r, 0x24), r.d[0] as u8);
    m.sww(0x78FC, 0);
    if m.srw(0x78E0) != 0 && m.srw(0x78E0) != 0xB {
        return;
    }
    r.d[0] = 0x22;
    r.d[1] = 0;
    call_sub(m, r, 0x150FA);
}

/// $12D9A
pub fn sub_12d9a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12d9a", super::cycles::SUB_12D9A);
    sub_12d9a_own(m, r);
    m.sub_leave("sub_12d9a", caller);
}

fn sub_12d9a_own(m: &mut Machine, r: &mut Regs) {
    r.dw(6, m.srw(0x78E0));
    r.a[3] = 0x11FD0;
    r.d[0] = 0;
    if tb(m, r, 0, r.a[3], 6) == 0 {
        return;
    }
    r.a[0] = 0x8180;
    match slot(m, r, 0x78FE, 0x12DC0) {
        0x12DD0 => sub_12dd0(m, r),
        0x12DE2 => sub_12de2(m, r),
        0x12E2C => sub_12e2c(m, r),
        0x12E40 => sub_12e40(m, r),
        a => panic!("$12D9A: target ${:x}", a),
    }
}

/// $12DD0
pub fn sub_12dd0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12dd0", super::cycles::SUB_12DD0);
    sub_12dd0_own(m, r);
    m.sub_leave("sub_12dd0", caller);
}

fn sub_12dd0_own(m: &mut Machine, r: &mut Regs) {
    m.sww(r.a[0], 0);
    m.sww(o(r, 0x28), 0);
    if m.srw(0x7946) != 0 {
        subw(m, 0x7946, 1);
    }
}

/// $12DE2
pub fn sub_12de2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12de2", super::cycles::SUB_12DE2);
    sub_12de2_own(m, r);
    m.sub_leave("sub_12de2", caller);
}

fn sub_12de2_own(m: &mut Machine, r: &mut Regs) {
    r.dw(0, m.srw(0x791A));
    r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
    r.a[1] = 0x7920;
    r.a[1] = r.a[1].wrapping_add(sx(r.d[0]));
    let v = m.srw(r.a[1]);
    m.sww(o(r, 0x6), v);
    r.a[1] = 0x7932;
    r.a[1] = r.a[1].wrapping_add(sx(r.d[0]));
    let v = m.srw(r.a[1]);
    m.sww(o(r, 0xA), v);
    m.sww(o(r, 0), 1);
    m.sww(o(r, 0x28), 2);
    m.sww(0x78FE, 2);
    r.dw(6, m.srw(0x78E0));
    r.a[3] = 0x11F40;
    r.d[0] = 0;
    if tb(m, r, 0, r.a[3], 6) == 0 {
        return;
    }
    r.dw(1, 0xFF);
    call_sub(m, r, 0x150EE);
}

/// $12E2C
pub fn sub_12e2c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12e2c", super::cycles::SUB_12E2C);
    sub_12e2c_own(m, r);
    m.sub_leave("sub_12e2c", caller);
}

fn sub_12e2c_own(m: &mut Machine, r: &mut Regs) {
    r.d[7] = 0;
    sub_12042(m, r);
    if w(r, 5) != m.srw(o(r, 0x28)) {
        return;
    }
    m.sww(0x78FE, 3);
}

/// $12E40
pub fn sub_12e40(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12e40", super::cycles::SUB_12E40);
    sub_12e40_own(m, r);
    m.sub_leave("sub_12e40", caller);
}

fn sub_12e40_own(m: &mut Machine, r: &mut Regs) {
    addw(m, 0x78F8, 0x38);
    m.sww(0x78FE, 0);
    m.sww(o(r, 0), 0);
    if m.srw(0x78E0) != 4 {
        sub_12e66(m, r);
        return;
    }
    r.d[0] = 0x34;
    r.dw(1, 0xFF);
    call_sub(m, r, 0x150EE);
    l_12e70(m, r);
}

/// $12E66
pub fn sub_12e66(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12e66", super::cycles::SUB_12E66);
    sub_12e66_own(m, r);
    m.sub_leave("sub_12e66", caller);
}

fn sub_12e66_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0x13;
    r.d[1] = 0;
    call_sub(m, r, 0x150FA);
    l_12e70(m, r);
}

fn l_12e70(m: &mut Machine, r: &mut Regs) {
    r.dw(0, m.srw(0x7910));
    if w(r, 0) >= 6 {
        return;
    }
    subw(m, 0x892C, 1);
    r.dw(0, m.srw(0x892C));
    r.a[1] = 0x12EA8;
    r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
    r.a[2] = 0x12EBC;
    r.a[2] = r.a[2].wrapping_add(sx(r.d[0]));
    let v = m.srw(r.a[2]);
    m.sww(r.a[1].wrapping_add(6), v);
    call_sub(m, r, 0xE81A);
    addw(m, 0x7910, 1);
}

/// $12EC8
pub fn sub_12ec8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12ec8", super::cycles::SUB_12EC8);
    sub_12ec8_own(m, r);
    m.sub_leave("sub_12ec8", caller);
}

fn sub_12ec8_own(m: &mut Machine, r: &mut Regs) {
    r.dw(6, m.srw(0x78E0));
    r.a[3] = 0x11FD0;
    r.d[0] = 0;
    if tb(m, r, 0, r.a[3], 6) != 0 && m.srw(0x7910) >= 6 {
        l_12fce(m, r);
        return;
    }
    pick_a3(m, r, 0x11F80, 0x11F90);
    r.d[0] = 0;
    if tb(m, r, 0, r.a[3], 6) != 0 && w(r, 0) > m.srw(0x790A) {
        return;
    }
    r.a[3] = 0x11FA0;
    r.d[0] = 0;
    if tb(m, r, 0, r.a[3], 6) != 0 {
        if m.srw(0x78FC) != 0 {
            return;
        }
        if w(r, 0) > m.srw(0x7906) {
            return;
        }
    }
    pick_a3(m, r, 0x11FB0, 0x11FC0);
    r.d[0] = 0;
    tb(m, r, 0, r.a[3], 6);
    if w(r, 0) != 1 && m.srw(0x78FE) != 0 {
        return;
    }
    if m.srw(0x78FA) != 0 {
        return;
    }
    r.a[0] = 0x8400;
    r.d[7] = 8;
    loop {
        r.d[0] = 0;
        r.db(0, m.srb(o(r, 0x24)));
        if w(r, 0) != 0xFF {
            r.dw(0, w(r, 0) & 0xF);
            if w(r, 0) != 0 {
                return;
            }
            r.dw(6, m.srw(0x78E0));
            r.a[3] = 0x11FD0;
            r.d[0] = 0;
            if tb(m, r, 0, r.a[3], 6) != 0 && w(r, 6) != 7 {
                m.sww(o(r, 0), 0);
            }
        }
        r.a[0] = r.a[0].wrapping_add(0x50);
        if !r.dbf(7) {
            break;
        }
    }
    r.dw(0, m.srw(0x78E0));
    if w(r, 0) == 0 || w(r, 0) == 0xB {
        m.sww(0x8B80, 1);
        m.sww(0x8BD0, 1);
        m.sww(0x8BA8, 2);
        m.sww(0x8BF8, 2);
    }
    m.sww(0x78E8, 3);
}

fn l_12fce(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x8400;
    r.d[7] = 8;
    loop {
        m.sset(o(r, 0x25), 0);
        r.a[0] = r.a[0].wrapping_add(0x50);
        if !r.dbf(7) {
            break;
        }
    }
    call_sub(m, r, 0xE4A0);
    m.sww(0x78E8, 3);
    m.sww(0x7910, 6);
}

/// $12FF6
pub fn sub_12ff6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_12ff6", super::cycles::SUB_12FF6);
    sub_12ff6_own(m, r);
    m.sub_leave("sub_12ff6", caller);
}

fn sub_12ff6_own(m: &mut Machine, r: &mut Regs) {
    r.dw(0, m.srw(0x7914));
    if w(r, 0) != 0 && w(r, 0) == m.srw(0x790C) {
        m.sww(0x7916, 1);
    }
    r.dw(0, m.srw(0x78E0));
    if w(r, 0) != 0 && w(r, 0) != 0xB {
        r.a[1] = if m.srw(0x7910) < 6 { 0x11E92 } else { 0x11E8C };
        call_sub(m, r, 0xE41A);
    }
    m.sww(0x8130, 0);
    m.sww(0x80E0, 0);
    m.sww(0x7970, 0);
    m.sww(0x78E8, 4);
    m.sww(0x78E4, 0);
    r.dw(0, 0xFF);
    call_sub(m, r, 0x150FA);
}

/// $13052: dispatch on $78EA.
pub fn sub_13052(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_13052", super::cycles::SUB_13052);
    sub_13052_own(m, r);
    m.sub_leave("sub_13052", caller);
}

fn sub_13052_own(m: &mut Machine, r: &mut Regs) {
    match slot(m, r, 0x78EA, 0x1305E) {
        0x13072 => sub_13072(m, r),
        0x130BE => {
            addw(m, 0x78EA, 1);
            m.sww(0x8090, 0);
            call_sub(m, r, 0xE4A0);
        }
        0x130CC => {
            addw(m, 0x78EA, 1);
            m.sww(0x78E4, 0);
            r.a[1] = 0x11E7E;
            call_sub(m, r, 0xE41A);
        }
        0x130DE => sub_130de(m, r),
        0x1310A => sub_1310a(m, r),
        a => panic!("$13052: target ${:x}", a),
    }
}

/// $13072
pub fn sub_13072(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_13072", super::cycles::SUB_13072);
    sub_13072_own(m, r);
    m.sub_leave("sub_13072", caller);
}

fn sub_13072_own(m: &mut Machine, r: &mut Regs) {
    if m.stst(0x1511E, 3) {
        return;
    }
    r.dw(0, m.srw(0x78E0));
    pick_a3(m, r, 0x11FB0, 0x11FC0);
    tb(m, r, 0, r.a[3], 0);
    if w(r, 0) != 1 {
        addw(m, 0x78E4, 1);
        if cmp_mi(m, 0x78E4, 0x40) {
            if m.srw(0x7910) >= 6 {
                return;
            }
            sub_12400(m, r);
            sub_125f2(m, r);
            return;
        }
    }
    addw(m, 0x78EA, 1);
}

/// $130DE
pub fn sub_130de(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_130de", super::cycles::SUB_130DE);
    sub_130de_own(m, r);
    m.sub_leave("sub_130de", caller);
}

fn sub_130de_own(m: &mut Machine, r: &mut Regs) {
    r.dw(0, m.srw(0x78E0));
    if w(r, 0) != 0 && w(r, 0) != 0xB {
        addw(m, 0x78E4, 1);
        if cmp_mi(m, 0x78E4, 2) {
            return;
        }
        m.sww(0x78E4, 0);
        r.a[1] = 0x11F02;
        call_sub(m, r, 0xE81A);
    }
    addw(m, 0x78EA, 1);
}

/// $1310A
pub fn sub_1310a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1310a", super::cycles::SUB_1310A);
    sub_1310a_own(m, r);
    m.sub_leave("sub_1310a", caller);
}

fn sub_1310a_own(m: &mut Machine, r: &mut Regs) {
    addw(m, 0x78E4, 1);
    if cmp_mi(m, 0x78E4, 2) {
        return;
    }
    m.sww(0x78E4, 0);
    m.sww(0x78E8, 5);
    m.sww(0x78EA, 0);
    r.a[1] = 0x11E74;
    call_sub(m, r, 0xE41A);
}

/// $1312E
pub fn sub_1312e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1312e", super::cycles::SUB_1312E);
    sub_1312e_own(m, r);
    m.sub_leave("sub_1312e", caller);
}

fn sub_1312e_own(m: &mut Machine, _r: &mut Regs) {
    addw(m, 0x78E4, 1);
    if cmp_mi(m, 0x78E4, 2) {
        return;
    }
    m.sww(0x78F8, 0);
    m.sww(0x78E8, 0);
    m.sww(0x78E2, 0);
    m.sww(0x7970, 0);
    m.swb(0x78AF, 0);
}

/// $13150: D0 = 1 with Z clear from the last state, otherwise D0 = 0 with Z set.
pub fn sub_13150(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_13150", super::cycles::SUB_13150);
    sub_13150_own(m, r);
    m.sub_leave("sub_13150", caller);
}

fn sub_13150_own(m: &mut Machine, r: &mut Regs) {
    r.dw(0, m.srw(0x7848));
    r.dw(0, w(r, 0) & 1);
    if w(r, 0) == 0 {
        match slot(m, r, 0x78E8, 0x13166) {
            0x13172 => {
                r.dw(0, m.srw(0x8C48));
                if w(r, 0) == 0 || (w(r, 0) as i16) < 0 {
                    addw(m, 0x78E8, 1);
                } else {
                    r.dw(0, w(r, 0).wrapping_sub(1));
                    m.sww(0x8C48, w(r, 0));
                    r.dw(1, m.srw(0x8C98));
                    if (w(r, 0).wrapping_sub(w(r, 1)) as i16) < 0 {
                        subw(m, 0x8C98, 1);
                    }
                }
            }
            0x1319E => {
                m.swb(0x8C45, 3);
                m.swb(0x8C95, 3);
                m.sww(0x8C48, 0xFFFF);
                m.sww(0x8C98, 0xFFFF);
                m.sww(0x8BA8, 0);
                m.sww(0x8BF8, 0);
                addw(m, 0x78E8, 1);
            }
            0x131D2 => {
                m.sww(0x78E8, 0);
                r.d[0] = 1;
                r.z = false;
                return;
            }
            a => panic!("$13150: target ${:x}", a),
        }
    }
    r.d[0] = 0;
    r.z = true;
}

pub const TABLE: &[Native] = &[
    Native { pc: 0x12030, name: "sub_12030", f: sub_12030, flags: 0, blocking: false },
    Native { pc: 0x12042, name: "sub_12042", f: sub_12042, flags: 0, blocking: false },
    Native { pc: 0x1204E, name: "sub_1204e", f: sub_1204e, flags: 0, blocking: false },
    Native { pc: 0x1205C, name: "sub_1205c", f: sub_1205c, flags: 0, blocking: false },
    Native { pc: 0x1208E, name: "sub_1208e", f: sub_1208e, flags: 0, blocking: false },
    Native { pc: 0x120B2, name: "sub_120b2", f: sub_120b2, flags: 0, blocking: false },
    Native { pc: 0x120CE, name: "sub_120ce", f: sub_120ce, flags: 0, blocking: false },
    Native { pc: 0x120E8, name: "sub_120e8", f: sub_120e8, flags: 0, blocking: false },
    Native { pc: 0x12152, name: "sub_12152", f: sub_12152, flags: 0, blocking: false },
    Native { pc: 0x12168, name: "sub_12168", f: sub_12168, flags: 0, blocking: false },
    Native { pc: 0x1220C, name: "sub_1220c", f: sub_1220c, flags: 0, blocking: false },
    Native { pc: 0x12322, name: "sub_12322", f: sub_12322, flags: 0, blocking: false },
    Native { pc: 0x123B2, name: "sub_123b2", f: sub_123b2, flags: 0, blocking: false },
    Native { pc: 0x12400, name: "sub_12400", f: sub_12400, flags: 0, blocking: false },
    Native { pc: 0x12516, name: "sub_12516", f: sub_12516, flags: 0, blocking: false },
    Native { pc: 0x1254E, name: "sub_1254e", f: sub_1254e, flags: 0, blocking: false },
    Native { pc: 0x1259C, name: "sub_1259c", f: sub_1259c, flags: 0, blocking: false },
    Native { pc: 0x125F2, name: "sub_125f2", f: sub_125f2, flags: 0, blocking: false },
    Native { pc: 0x1263C, name: "sub_1263c", f: sub_1263c, flags: 0, blocking: false },
    Native { pc: 0x12698, name: "sub_12698", f: sub_12698, flags: 0, blocking: false },
    Native { pc: 0x126A8, name: "sub_126a8", f: sub_126a8, flags: 0, blocking: false },
    Native { pc: 0x12712, name: "sub_12712", f: sub_12712, flags: 0, blocking: false },
    Native { pc: 0x1274A, name: "sub_1274a", f: sub_1274a, flags: 0, blocking: false },
    Native { pc: 0x12884, name: "sub_12884", f: sub_12884, flags: 0, blocking: false },
    Native { pc: 0x1289E, name: "sub_1289e", f: sub_1289e, flags: 0, blocking: false },
    Native { pc: 0x128DE, name: "sub_128de", f: sub_128de, flags: 0, blocking: false },
    Native { pc: 0x1291A, name: "sub_1291a", f: sub_1291a, flags: 0, blocking: false },
    Native { pc: 0x12920, name: "sub_12920", f: sub_12920, flags: 0, blocking: false },
    Native { pc: 0x12948, name: "sub_12948", f: sub_12948, flags: 0, blocking: false },
    Native { pc: 0x129A0, name: "sub_129a0", f: sub_129a0, flags: 0, blocking: false },
    Native { pc: 0x12A0C, name: "sub_12a0c", f: sub_12a0c, flags: 0, blocking: false },
    Native { pc: 0x12A72, name: "sub_12a72", f: sub_12a72, flags: 0, blocking: false },
    Native { pc: 0x12AB4, name: "sub_12ab4", f: sub_12ab4, flags: 0, blocking: false },
    Native { pc: 0x12AD2, name: "sub_12ad2", f: sub_12ad2, flags: 0, blocking: false },
    Native { pc: 0x12AF0, name: "sub_12af0", f: sub_12af0, flags: 0, blocking: false },
    Native { pc: 0x12B2E, name: "sub_12b2e", f: sub_12b2e, flags: 0, blocking: false },
    Native { pc: 0x12B46, name: "sub_12b46", f: sub_12b46, flags: 0, blocking: false },
    Native { pc: 0x12BD2, name: "sub_12bd2", f: sub_12bd2, flags: 0, blocking: false },
    Native { pc: 0x12C1E, name: "sub_12c1e", f: sub_12c1e, flags: 0, blocking: false },
    Native { pc: 0x12C66, name: "sub_12c66", f: sub_12c66, flags: 0, blocking: false },
    Native { pc: 0x12C82, name: "sub_12c82", f: sub_12c82, flags: 0, blocking: false },
    Native { pc: 0x12CA4, name: "sub_12ca4", f: sub_12ca4, flags: 0, blocking: false },
    Native { pc: 0x12CA8, name: "sub_12ca8", f: sub_12ca8, flags: 0, blocking: false },
    Native { pc: 0x12CD2, name: "sub_12cd2", f: sub_12cd2, flags: 0, blocking: false },
    Native { pc: 0x12CDA, name: "sub_12cda", f: sub_12cda, flags: 0, blocking: false },
    Native { pc: 0x12CEC, name: "sub_12cec", f: sub_12cec, flags: 0, blocking: false },
    Native { pc: 0x12CF0, name: "sub_12cf0", f: sub_12cf0, flags: 0, blocking: false },
    Native { pc: 0x12D1E, name: "sub_12d1e", f: sub_12d1e, flags: 0, blocking: false },
    Native { pc: 0x12D9A, name: "sub_12d9a", f: sub_12d9a, flags: 0, blocking: false },
    Native { pc: 0x12DD0, name: "sub_12dd0", f: sub_12dd0, flags: 0, blocking: false },
    Native { pc: 0x12DE2, name: "sub_12de2", f: sub_12de2, flags: 0, blocking: false },
    Native { pc: 0x12E2C, name: "sub_12e2c", f: sub_12e2c, flags: 0, blocking: false },
    Native { pc: 0x12E40, name: "sub_12e40", f: sub_12e40, flags: 0, blocking: false },
    Native { pc: 0x12E66, name: "sub_12e66", f: sub_12e66, flags: 0, blocking: false },
    Native { pc: 0x12EC8, name: "sub_12ec8", f: sub_12ec8, flags: 0, blocking: false },
    Native { pc: 0x12FF6, name: "sub_12ff6", f: sub_12ff6, flags: 0, blocking: false },
    Native { pc: 0x13052, name: "sub_13052", f: sub_13052, flags: 0, blocking: false },
    Native { pc: 0x13072, name: "sub_13072", f: sub_13072, flags: 0, blocking: false },
    Native { pc: 0x130DE, name: "sub_130de", f: sub_130de, flags: 0, blocking: false },
    Native { pc: 0x1310A, name: "sub_1310a", f: sub_1310a, flags: 0, blocking: false },
    Native { pc: 0x1312E, name: "sub_1312e", f: sub_1312e, flags: 0, blocking: false },
    Native { pc: 0x13150, name: "sub_13150", f: sub_13150, flags: Z, blocking: false },
];
