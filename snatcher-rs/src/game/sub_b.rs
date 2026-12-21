//! Sub CPU program, $E8C6 up to $FFC4: transfer-list runners, the sprite table builder, the $F348 decompressor,
//! scroll registers, the object script interpreter ($F7F0, $F8C0) and object link commands ($FDD2, $FEB2).
//!
//! Two routines leave by a return address that isn't their own (see the comments at `ed28` and `fdd2`). Translated
//! code has no stack frames to pop, so those paths add 4 to `r.a[7]` on return: the routine that called them must
//! then go straight back to its own caller (`let sp = r.a[7]; ...; if r.a[7] != sp { r.a[7] = sp; return; }`).
//! When the caller is running as the 68k original, this a7 gives the original's behaviour by itself.

use super::{call_sub, Native, S};
use crate::cpu::Regs;
use crate::hw::Machine;

/// Low word of a register sign-extended, as an index register `dN.w`.
#[inline]
fn sx(v: u32) -> u32 {
    v as u16 as i16 as i32 as u32
}

/// `o(aN)`
#[inline]
fn at(r: &Regs, n: usize, o: u32) -> u32 {
    r.a[n].wrapping_add(o)
}

/// `dN.w`
#[inline]
fn w(r: &Regs, n: usize) -> u16 {
    r.d[n] as u16
}

/// `move.w #v,(aN)+`
fn put_w(m: &mut Machine, r: &mut Regs, n: usize, v: u16) {
    m.sww(r.a[n], v);
    r.a[n] = r.a[n].wrapping_add(2);
}

/// `move.l #v,(aN)+`
fn put_l(m: &mut Machine, r: &mut Regs, n: usize, v: u32) {
    m.swl(r.a[n], v);
    r.a[n] = r.a[n].wrapping_add(4);
}

/// `move.b (aN)+,...`
fn get_b(m: &mut Machine, r: &mut Regs, n: usize) -> u8 {
    let v = m.srb(r.a[n]);
    r.a[n] = r.a[n].wrapping_add(1);
    v
}

/// `move.w (aN)+,...`
fn get_w(m: &mut Machine, r: &mut Regs, n: usize) -> u16 {
    let v = m.srw(r.a[n]);
    r.a[n] = r.a[n].wrapping_add(2);
    v
}

/// `add.w #v,a` for any source; returns the result.
fn add_mw(m: &mut Machine, a: u32, v: u16) -> u16 {
    let x = m.srw(a).wrapping_add(v);
    m.sww(a, x);
    x
}

/// The bare `rts` routines: table targets and code nothing branches to.
pub fn rts_only(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("rts_only", super::cycles::RTS_ONLY);
    rts_only_own(m, r);
    m.sub_leave("rts_only", caller);
}

fn rts_only_own(_m: &mut Machine, _r: &mut Regs) {}

/// $E8C6: queues a $E322 transfer from the entry at A0, the source relative to the long at $8E38.
pub fn e8c6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e8c6", super::cycles::E8C6);
    e8c6_own(m, r);
    m.sub_leave("e8c6", caller);
}

fn e8c6_own(m: &mut Machine, r: &mut Regs) {
    r.a[5] = 0;
    r.a[5] = sx(m.srw(at(r, 0, 6)) as u32);
    r.a[5] = r.a[5].wrapping_add(m.srl(0x8E38));
    r.a[5] = r.a[5].wrapping_add(0x180000);
    r.d[6] = 0;
    r.dw(6, m.srw(at(r, 0, 4)));
    r.a[6] = r.d[6];
    r.d[6] = 2;
    r.d[7] = 0;
    r.dw(7, m.srw(at(r, 0, 8)));
    call_sub(m, r, 0xE322);
}

/// `move.b d1,d0` `bne` `tst.w $B6000` `bne`: false when the runner returns at once.
fn list_gate(m: &mut Machine, r: &mut Regs) -> bool {
    let v = r.d[1] as u8;
    r.db(0, v);
    v != 0 || m.srw(0xB6000) == 0
}

/// `addi.l #$A,2(a1)` `movea.l 2(a1),a0` `cmpi.w #$FFFF,(a0)`: true at the end of the list.
fn list_step(m: &mut Machine, r: &mut Regs) -> bool {
    let v = m.srl(at(r, 1, 2)).wrapping_add(0xA);
    m.swl(at(r, 1, 2), v);
    r.a[0] = m.srl(at(r, 1, 2));
    m.srw(r.a[0]) == 0xFFFF
}

/// $E8F2: unpacks (unless bit 7 of 0(a1)) and queues the current list entry, then steps once.
pub fn e8f2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e8f2", super::cycles::E8F2);
    e8f2_own(m, r);
    m.sub_leave("e8f2", caller);
}

fn e8f2_own(m: &mut Machine, r: &mut Regs) {
    if !list_gate(m, r) {
        return;
    }
    r.a[0] = m.srl(at(r, 1, 2));
    r.a[5] = m.srl(r.a[0]);
    if !m.stst(at(r, 1, 0), 7) {
        r.a[6] = m.srl(0x8E38);
        let a0 = r.a[0];
        f346(m, r);
        r.a[0] = a0;
    }
    e8c6(m, r);
    if list_step(m, r) {
        m.swb(at(r, 1, 0), 0);
    }
}

/// $E93C: copies and queues every entry of the list.
pub fn e93c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e93c", super::cycles::E93C);
    e93c_own(m, r);
    m.sub_leave("e93c", caller);
}

fn e93c_own(m: &mut Machine, r: &mut Regs) {
    if !list_gate(m, r) {
        return;
    }
    loop {
        r.a[0] = m.srl(at(r, 1, 2));
        r.a[5] = m.srl(r.a[0]);
        r.a[6] = m.srl(0x8E38);
        r.dw(7, m.srw(at(r, 0, 6)));
        r.a[6] = r.a[6].wrapping_add(sx(r.d[7]));
        r.dw(7, m.srw(at(r, 0, 8)));
        r.d[7] = r.d[7].wrapping_sub(1);
        loop {
            let v = get_b(m, r, 5);
            m.swb(r.a[6], v);
            r.a[6] = r.a[6].wrapping_add(1);
            if !r.dbf(7) {
                break;
            }
        }
        e8c6(m, r);
        if list_step(m, r) {
            break;
        }
    }
    m.swb(at(r, 1, 0), 0);
}

/// $E986: unpacks the first entry (unless bit 7 of 0(a1)), then queues all entries, moving the pointer back 4 each.
pub fn e986(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e986", super::cycles::E986);
    e986_own(m, r);
    m.sub_leave("e986", caller);
}

fn e986_own(m: &mut Machine, r: &mut Regs) {
    if !list_gate(m, r) {
        return;
    }
    r.a[0] = m.srl(at(r, 1, 2));
    r.a[5] = m.srl(r.a[0]);
    if !m.stst(at(r, 1, 0), 7) {
        r.a[6] = m.srl(0x8E38);
        let a0 = r.a[0];
        f346(m, r);
        r.a[0] = a0;
    }
    loop {
        e8c6(m, r);
        if list_step(m, r) {
            break;
        }
        let v = m.srl(at(r, 1, 2)).wrapping_sub(4);
        m.swl(at(r, 1, 2), v);
        r.a[0] = r.a[0].wrapping_sub(4);
    }
    m.swb(at(r, 1, 0), 0);
}

/// $EA14 / $EAAC: A6 = long at $8E38 plus the position for step 1(a1); leaves the table index in D0.
fn step_pos(m: &mut Machine, r: &mut Regs) {
    r.a[6] = m.srl(0x8E38);
    r.d[0] = 0;
    r.db(0, m.srb(at(r, 1, 1)));
    r.db(0, r.d[0] as u8 & 7);
    r.d[1] = r.d[0];
    r.db(0, m.srb(at(r, 1, 1)));
    r.db(0, r.d[0] as u8 >> 3);
    r.d[0] = (w(r, 0) as u32).wrapping_mul(5);
    r.db(0, r.d[0] as u8 & 7);
    r.dw(0, w(r, 0).wrapping_add(w(r, 1)));
    r.db(0, r.d[0] as u8 & 7);
    r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
    r.dw(1, w(r, 1).wrapping_add(w(r, 1)));
    r.dw(1, w(r, 1).wrapping_add(w(r, 1)));
    let v = m.srb(0xEA78u32.wrapping_add(sx(r.d[0])));
    r.db(1, (r.d[1] as u8).wrapping_add(v));
    r.a[6] = r.a[6].wrapping_add(r.d[1]);
}

/// `addq.b #1,1(a1)` `cmpi.b #$41,1(a1)` `bne` `clr.b 0(a1)`
fn step_count(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(at(r, 1, 1)).wrapping_add(1);
    m.swb(at(r, 1, 1), v);
    if m.srb(at(r, 1, 1)) == 0x41 {
        m.swb(at(r, 1, 0), 0);
    }
}

/// $E9DC: unpacks once, then per call ANDs a mask from $EA79 into every $20th byte and queues the entry.
pub fn e9dc(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e9dc", super::cycles::E9DC);
    e9dc_own(m, r);
    m.sub_leave("e9dc", caller);
}

fn e9dc_own(m: &mut Machine, r: &mut Regs) {
    if !list_gate(m, r) {
        return;
    }
    r.a[0] = m.srl(at(r, 1, 2));
    r.a[5] = m.srl(r.a[0]);
    if !m.stst(at(r, 1, 0), 7) {
        r.a[6] = m.srl(0x8E38);
        let a0 = r.a[0];
        f346(m, r);
        r.a[0] = a0;
        m.sset(at(r, 1, 0), 7);
    }
    step_pos(m, r);
    r.a[6] = r.a[6].wrapping_add(sx(m.srw(at(r, 0, 6)) as u32));
    r.db(0, m.srb(0xEA79u32.wrapping_add(sx(r.d[0]))));
    r.d[7] = 0;
    r.dw(7, m.srw(at(r, 0, 8)));
    r.dw(7, w(r, 7) >> 5);
    r.dw(7, w(r, 7).wrapping_sub(1));
    loop {
        let v = m.srb(r.a[6]) & r.d[0] as u8;
        m.swb(r.a[6], v);
        r.a[6] = r.a[6].wrapping_add(0x20);
        if !r.dbf(7) {
            break;
        }
    }
    e8c6(m, r);
    step_count(m, r);
}

/// $EA88: on step 0 clears 8 longs at the long at $8E38; ORs one pixel in and queues $20 bytes per call.
pub fn ea88(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("ea88", super::cycles::EA88);
    ea88_own(m, r);
    m.sub_leave("ea88", caller);
}

fn ea88_own(m: &mut Machine, r: &mut Regs) {
    if !list_gate(m, r) {
        return;
    }
    if m.srb(at(r, 1, 1)) == 0 {
        r.a[6] = m.srl(0x8E38);
        r.dw(7, 7);
        loop {
            put_l(m, r, 6, 0);
            if !r.dbf(7) {
                break;
            }
        }
    }
    step_pos(m, r);
    r.db(0, m.srb(0xEA79u32.wrapping_add(sx(r.d[0]))));
    r.d[7] = 0;
    r.db(0, r.d[0] as u8 ^ 0xFF);
    r.db(0, r.d[0] as u8 & 0x77);
    loop {
        let v = m.srb(r.a[6]) | r.d[0] as u8;
        m.swb(r.a[6], v);
        if !r.dbf(7) {
            break;
        }
    }
    r.a[5] = 0;
    r.a[5] = r.a[5].wrapping_add(m.srl(0x8E38));
    r.a[5] = r.a[5].wrapping_add(0x180000);
    r.d[6] = 0;
    r.dw(6, m.srw(0));
    r.a[6] = r.d[6];
    r.d[6] = 2;
    r.d[7] = 0;
    r.dw(7, 0x20);
    call_sub(m, r, 0xE322);
    step_count(m, r);
}

/// $EB28: runs the command in $78A6 (argument $78A7) once and clears it.
pub fn eb28(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("eb28", super::cycles::EB28);
    eb28_own(m, r);
    m.sub_leave("eb28", caller);
}

fn eb28_own(m: &mut Machine, r: &mut Regs) {
    r.d[1] = 0;
    r.d[0] = r.d[1];
    r.db(1, m.srb(0x78A6));
    r.db(0, m.srb(0x78A7));
    m.swb(0x78A6, 0);
    r.dw(1, w(r, 1).wrapping_add(w(r, 1)));
    r.dw(2, m.srw(0xEB42u32.wrapping_add(sx(r.d[1]))));
    match 0xEB42u32.wrapping_add(sx(r.d[2])) {
        0xEBE4 | 0xED24 | 0xED26 | 0xEB58 | 0xEC58 | 0xEC0C => {}
        0xEC0E => ec0e(m, r),
        0xEB5A => eb5a(m, r),
        0xEB96 => eb96(m, r),
        0xEBE6 => ebe6(m, r),
        t => panic!("$EB28 jumps to ${:06x}", t),
    }
}

/// $EB5A
pub fn eb5a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("eb5a", super::cycles::EB5A);
    eb5a_own(m, r);
    m.sub_leave("eb5a", caller);
}

fn eb5a_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x9B44) != 0 {
        m.swb(0x78A6, 8);
        return;
    }
    m.sww(0x7842, 4);
    m.swb(0x9B44, 1);
    m.sww(0x9B40, 0);
    r.a[0] = 0x9940;
    put_w(m, r, 0, 0xD);
    r.dw(0, m.srw(0x78A8));
    put_w(m, r, 0, w(r, 0));
    put_w(m, r, 0, 0);
}

/// $EBCE
fn ebce(m: &mut Machine, r: &mut Regs) {
    put_w(m, r, 0, 0x12);
    r.db(0, m.srb(0x78A8));
    put_w(m, r, 0, w(r, 0));
    put_w(m, r, 0, 0);
}

/// $EB96
pub fn eb96(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("eb96", super::cycles::EB96);
    eb96_own(m, r);
    m.sub_leave("eb96", caller);
}

fn eb96_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x9B44) != 0 {
        m.swb(0x78A6, 9);
        return;
    }
    m.sww(0x7842, 4);
    m.swb(0x9B44, 1);
    m.sww(0x9B40, 0);
    r.a[0] = 0x9940;
    put_w(m, r, 0, 0xF);
    put_w(m, r, 0, 0x11);
    put_l(m, r, 0, 0x28000);
    r.d[0] = 0;
    r.db(0, m.srb(0x78A7));
    put_w(m, r, 0, w(r, 0));
    ebce(m, r);
}

/// $EBE6
pub fn ebe6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("ebe6", super::cycles::EBE6);
    ebe6_own(m, r);
    m.sub_leave("ebe6", caller);
}

fn ebe6_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x9B44) != 0 {
        m.swb(0x78A6, 0xA);
        return;
    }
    m.swb(0x9B44, 1);
    m.sww(0x9B40, 0);
    r.a[0] = 0x9940;
    ebce(m, r);
}

/// $EC0E
pub fn ec0e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("ec0e", super::cycles::EC0E);
    ec0e_own(m, r);
    m.sub_leave("ec0e", caller);
}

fn ec0e_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x13D84);
}

/// $EC12: no reference to it in the program. Sets 7 words at $B6102 and goes to $13D4E.
pub fn ec12(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("ec12", super::cycles::EC12);
    ec12_own(m, r);
    m.sub_leave("ec12", caller);
}

fn ec12_own(m: &mut Machine, r: &mut Regs) {
    m.sww(0xB6102, 0xEEE);
    m.sww(0xB6104, 0xEE);
    m.sww(0xB6106, 0x86E);
    m.sww(0xB6108, 0xEE0);
    m.sww(0xB610A, 0xE42);
    m.sww(0xB610C, 0x4E0);
    m.sww(0xB610E, 0);
    m.sset(0xB6404, 0);
    call_sub(m, r, 0x13D4E);
}

/// $EC5A: waits for $9B44 to clear, queues a command list at $9940 and waits for it to be done.
pub fn ec5a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("ec5a", super::cycles::EC5A);
    ec5a_own(m, r);
    m.sub_leave("ec5a", caller);
}

fn ec5a_own(m: &mut Machine, r: &mut Regs) {
    while m.srb(0x9B44) != 0 {}
    if m.srw(0x785C) == 0 {
        m.sset(0x788A, 1);
    } else {
        m.swb(0x7866, 1);
    }
    m.sww(0x9B40, 0);
    r.a[0] = 0x9940;
    put_w(m, r, 0, 0x16);
    put_w(m, r, 0, 3);
    put_l(m, r, 0, 0xECB6);
    put_w(m, r, 0, 3);
    put_l(m, r, 0, 0xECC4);
    put_w(m, r, 0, 1);
    put_l(m, r, 0, 0xED0E);
    m.swb(0x9B44, 1);
    while m.srb(0x9B44) != 0 {}
}

/// $ED28: builds the sprite table at $B6200 from the objects at $7A00.
///
/// Stack: $EE98 is `lea 8(a7),a7` `bra $ED98`. From $EDA0 the 8 bytes are its return address and the D2 saved
/// around the call, so that path just leaves here with D2 not restored. From $EEFC/$F0DA (called through $EED0
/// with nothing saved) they are the return to $ED8C and the return to this routine's caller ($D72E): the original
/// then returns to its caller's caller, skipping the rest of the routine at $D72A. That path adds 4 to a7, see the
/// file comment.
pub fn ed28(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("ed28", super::cycles::ED28);
    ed28_own(m, r);
    m.sub_leave("ed28", caller);
}

fn ed28_own(m: &mut Machine, r: &mut Regs) {
    r.a[1] = 0xB6200;
    m.swl(at(r, 1, 0), 0);
    m.swl(at(r, 1, 4), 0);
    r.a[2] = 0x7A00;
    r.d[7] = 1;
    r.a[6] = r.a[2];
    r.d[2] = 0x3F;
    loop {
        if m.srw(at(r, 6, 0)) != 0 && m.srl(at(r, 6, 0x36)) != 0 && !m.stst(at(r, 6, 0x25), 1) {
            r.dw(1, m.srw(at(r, 6, 2)));
            if w(r, 1) != 0xFFFF {
                r.dw(1, w(r, 1) & m.srw(0x7848));
                if w(r, 1) == 0 {
                    r.a[0] = r.a[6];
                    let d2 = r.d[2];
                    if eda0(m, r) {
                        m.swb(r.a[1].wrapping_sub(5), 0);
                        return;
                    }
                    r.d[2] = d2;
                }
            }
        }
        r.a[6] = r.a[6].wrapping_add(0x50);
        if w(r, 2) == 0x20 && eed0(m, r) {
            m.swb(r.a[1].wrapping_sub(5), 0);
            r.a[7] = r.a[7].wrapping_add(4);
            return;
        }
        if !r.dbf(2) {
            break;
        }
    }
    if r.a[1] != 0xB6200 {
        m.swb(r.a[1].wrapping_sub(5), 0);
    }
}

/// $EDA0: appends the sprites of object A0. True when the table filled up ($EE98).
fn eda0(m: &mut Machine, r: &mut Regs) -> bool {
    r.a[3] = m.srl(at(r, 0, 0x36));
    let v = get_w(m, r, 3);
    r.dw(6, v);
    r.d[5] = m.srl(at(r, 0, 0xA));
    r.d[5] = r.d[5].wrapping_add(0x800000);
    r.d[1] = m.srl(at(r, 0, 6));
    r.d[1] = r.d[1].wrapping_add(0x800000);
    r.db(3, m.srb(at(r, 0, 5)));
    if r.d[3] & 4 != 0 {
        r.d[2] = 0;
        r.dw(2, m.srw(0xFF8026));
        r.d[2] = r.d[2].rotate_left(16);
        r.d[1] = r.d[1].wrapping_add(r.d[2]);
        r.d[2] = 0;
        r.dw(2, m.srw(0xFF8028));
        r.d[2] = r.d[2].rotate_left(16);
        r.d[5] = r.d[5].wrapping_add(r.d[2]);
    }
    if r.d[3] & 8 != 0 {
        r.d[2] = 0;
        r.dw(2, w(r, 2).wrapping_add(m.srw(0xFF802A)));
        r.d[2] = r.d[2].rotate_left(16);
        r.d[1] = r.d[1].wrapping_add(r.d[2]);
        r.d[2] = 0;
        r.dw(2, m.srw(0xFF802C));
        r.d[2] = r.d[2].rotate_left(16);
        r.d[5] = r.d[5].wrapping_add(r.d[2]);
    }
    r.dw(4, m.srw(at(r, 0, 0x18)));
    r.dw(4, w(r, 4) & 0xFC);
    r.dw(4, w(r, 4).rotate_right(3));
    r.d[4] = r.d[4].rotate_left(16);
    r.dw(4, w(r, 3));
    r.dw(4, w(r, 4) & 3);
    r.dw(4, w(r, 4).rotate_right(5));
    r.d[4] = r.d[4].rotate_left(16);
    r.a[5] = 0;
    loop {
        let v = get_w(m, r, 3);
        r.dw(0, v);
        let v = get_w(m, r, 3);
        m.sww(0x7810, v);
        if r.d[3] & 2 != 0 {
            r.dw(0, w(r, 0).wrapping_neg());
            r.dw(2, m.srw(0x7810));
            r.dw(2, ((w(r, 2) as i16) >> 5) as u16);
            r.dw(2, w(r, 2) & 0x18);
            r.dw(2, w(r, 2).wrapping_add(8));
            r.dw(0, w(r, 0).wrapping_sub(w(r, 2)));
        }
        r.dw(0, w(r, 0).wrapping_add((r.d[5] >> 16) as u16));
        put_w(m, r, 1, w(r, 0));
        r.dw(0, m.srw(0x7810));
        r.dw(0, w(r, 0).wrapping_add(w(r, 7)));
        put_w(m, r, 1, w(r, 0));
        let v = get_w(m, r, 3);
        r.dw(0, v);
        r.dw(0, w(r, 0).wrapping_add(r.a[5] as u16));
        r.dw(0, w(r, 0) | w(r, 4));
        r.dw(0, w(r, 0) ^ (r.d[4] >> 16) as u16);
        if m.stst(at(r, 0, 0x16), 7) {
            r.dw(2, 0);
            r.db(2, m.srb(at(r, 0, 0x16)));
            r.db(2, r.d[2] as u8 & 3);
            r.dw(2, w(r, 2).rotate_right(3));
            r.dw(0, w(r, 0) & 0x9FFF);
            r.dw(0, w(r, 0) | w(r, 2));
        }
        put_w(m, r, 1, w(r, 0));
        let v = get_w(m, r, 3);
        r.dw(0, v);
        if r.d[3] & 1 != 0 {
            r.dw(0, w(r, 0).wrapping_neg());
            r.dw(2, m.srw(0x7810));
            r.dw(2, ((w(r, 2) as i16) >> 7) as u16);
            r.dw(2, w(r, 2) & 0x18);
            r.dw(2, w(r, 2).wrapping_add(8));
            r.dw(0, w(r, 0).wrapping_sub(w(r, 2)));
        }
        r.dw(0, w(r, 0).wrapping_add((r.d[1] >> 16) as u16));
        put_w(m, r, 1, w(r, 0));
        r.dw(7, w(r, 7).wrapping_add(1));
        if w(r, 7) == 0x41 {
            return true;
        }
        if !r.dbf(6) {
            return false;
        }
    }
}

/// $EEA0: clears the $50 bytes at A0. Registers are kept.
pub fn eea0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("eea0", super::cycles::EEA0);
    eea0_own(m, r);
    m.sub_leave("eea0", caller);
}

fn eea0_own(m: &mut Machine, r: &mut Regs) {
    let mut a = r.a[0];
    for _ in 0..0x14 {
        m.swl(a, 0);
        a = a.wrapping_add(4);
    }
}

/// $EEB6: clears the $1400 bytes at $7A00. Registers are kept.
pub fn eeb6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("eeb6", super::cycles::EEB6);
    eeb6_own(m, r);
    m.sub_leave("eeb6", caller);
}

fn eeb6_own(m: &mut Machine, _r: &mut Regs) {
    let mut a = 0x7A00u32;
    for _ in 0..0x500 {
        m.swl(a, 0);
        a += 4;
    }
}

/// $EED0: extra sprites by the type in $79EE. True when the original popped its caller's return ($EE98).
fn eed0(m: &mut Machine, r: &mut Regs) -> bool {
    r.dw(0, m.srw(0x79EE));
    r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
    r.dw(0, m.srw(0xEEDEu32.wrapping_add(sx(r.d[0]))));
    match 0xEEDEu32.wrapping_add(sx(r.d[0])) {
        0xEECE => false,
        0xEEFC => eefc(m, r),
        0xF0DA => f0da(m, r),
        t => panic!("$EED0 jumps to ${:06x}", t),
    }
}

/// $EF2A / $F0FC: the start of a pass, from the first sprite of the table into $7810-$7817.
fn extra_load(m: &mut Machine, r: &mut Regs) {
    let v = m.srl(at(r, 1, 0));
    m.swl(0x7810, v);
    let v = m.srl(at(r, 1, 4));
    m.swl(0x7814, v);
    m.swb(0x7810, 0);
    m.swb(0x7816, 0);
    add_mw(m, 0x7810, 0xFF80);
    add_mw(m, 0x7816, 0xFF80);
}

/// $EF60-$EF88 / $F12C-$F154: D6 = D7-1, and $7826 from it.
fn extra_shift(m: &mut Machine, r: &mut Regs) {
    r.dw(6, w(r, 7));
    r.dw(6, w(r, 6).wrapping_sub(1));
    r.dw(0, w(r, 7));
    r.dw(0, w(r, 0) & 3);
    if w(r, 0) != 0 {
        r.dw(0, w(r, 6));
        r.dw(0, w(r, 0) << 4);
        r.dw(0, w(r, 0).wrapping_add(m.srw(0x7828)));
        r.dw(0, w(r, 0) >> 1);
    } else {
        r.dw(0, w(r, 6));
        r.dw(0, w(r, 0) ^ 0xFF);
        r.dw(0, w(r, 0) << 3);
        r.dw(0, w(r, 0).wrapping_add(m.srw(0x7828)));
    }
    r.dw(0, w(r, 0) & 0x7F);
    m.sww(0x7826, w(r, 0));
}

/// `move.w d6,d0` `add.w $7816,d0` `lsr.w #2,d0` `andi.w #6,d0`
fn extra_frame(m: &mut Machine, r: &mut Regs) {
    r.dw(0, w(r, 6));
    r.dw(0, w(r, 0).wrapping_add(m.srw(0x7816)));
    r.dw(0, w(r, 0) >> 2);
    r.dw(0, w(r, 0) & 6);
}

/// `move.w $7824,$7814`, then $7816 from the table at $F0BA by D6.
fn extra_restart(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7824);
    m.sww(0x7814, v);
    r.dw(0, w(r, 6));
    r.dw(0, w(r, 0) & 0x1F);
    r.a[0] = 0xF0BA;
    r.db(0, m.srb(r.a[0].wrapping_add(sx(r.d[0]))));
    r.dw(0, w(r, 0) & 0xFF);
    m.sww(0x7816, w(r, 0));
}

/// $F05E / $F26A: the end of a pass. True when the table is full; false to return; otherwise `None` loops.
fn extra_store(m: &mut Machine, r: &mut Regs) -> Option<bool> {
    add_mw(m, 0x7810, 0x80);
    add_mw(m, 0x7816, 0x80);
    let v = m.srl(0x7810);
    put_l(m, r, 1, v);
    let v = m.srl(0x7814);
    put_l(m, r, 1, v);
    r.dw(7, w(r, 7).wrapping_add(1));
    if w(r, 7) == 0x41 {
        return Some(true);
    }
    let v = m.srb(0x783C).wrapping_sub(1);
    m.swb(0x783C, v);
    if v & 0x80 == 0 {
        None
    } else {
        Some(false)
    }
}

/// $EEFC: types 1 and 2.
fn eefc(m: &mut Machine, r: &mut Regs) -> bool {
    r.dw(0, m.srw(0x7848));
    r.dw(0, w(r, 0) >> 1);
    m.sww(0x7828, w(r, 0));
    r.dw(0, m.srw(0x79EE));
    r.dw(0, w(r, 0).wrapping_sub(1));
    r.dw(0, w(r, 0) << 3);
    m.sww(0x782A, w(r, 0));
    m.sww(0x7824, 0x2000);
    r.dw(0, m.srw(0x79EE));
    r.a[0] = 0xEEF8;
    r.db(0, m.srb(r.a[0].wrapping_add(sx(r.d[0]))));
    m.swb(0x783C, r.d[0] as u8);
    loop {
        extra_load(m, r);
        r.dw(0, 0);
        if m.srw(0x79EE) == 2 {
            r.dw(0, 0x500);
        }
        r.dw(0, w(r, 0) | w(r, 7));
        m.sww(0x7812, w(r, 0));
        extra_shift(m, r);
        extra_frame(m, r);
        r.dw(0, w(r, 0).wrapping_add(m.srw(0x782A)));
        r.dw(1, m.srw(0x7814));
        r.dw(1, w(r, 1) & 0x7FF);
        r.a[0] = 0xF0A2;
        if m.srw(r.a[0].wrapping_add(sx(r.d[0]))) != w(r, 1) {
            extra_restart(m, r);
        }
        let v = m.srw(0x7826);
        m.sww(0x7810, v);
        add_mw(m, 0x7810, 8);
        r.dw(0, w(r, 6));
        r.dw(0, w(r, 0).wrapping_add(m.srw(0x7828)));
        r.dw(0, w(r, 0) & 0xF);
        r.a[0] = 0xF092;
        r.db(0, m.srb(r.a[0].wrapping_add(sx(r.d[0]))));
        r.dw(1, m.srw(0x79EE));
        r.dw(0, w(r, 0).wrapping_add(m.srw(0x7816)));
        m.sww(0x7816, w(r, 0));
        m.swb(0x7816, 0);
        r.a[0] = 0xF086;
        if (r.d[0] as u8) < m.srb(r.a[0].wrapping_add(sx(r.d[1]))) {
            m.sww(0x7810, 0);
        } else {
            r.dw(0, m.srw(0x7816));
            r.a[0] = 0xF08A;
            if (r.d[0] as u8) >= m.srb(r.a[0].wrapping_add(sx(r.d[1]))) {
                m.sww(0x7810, 0);
            }
            r.dw(0, m.srw(0x7810));
            r.a[0] = 0xF08E;
            if (r.d[0] as u8) >= m.srb(r.a[0].wrapping_add(sx(r.d[1]))) {
                m.sww(0x7810, 0);
            }
        }
        let v = m.srw(0x7814) & 0xF800;
        m.sww(0x7814, v);
        extra_frame(m, r);
        r.dw(0, w(r, 0).wrapping_add(m.srw(0x782A)));
        r.a[0] = 0xF0A2;
        r.dw(0, m.srw(r.a[0].wrapping_add(sx(r.d[0]))));
        r.dw(0, w(r, 0) | m.srw(0x7814));
        m.sww(0x7814, w(r, 0));
        if let Some(full) = extra_store(m, r) {
            return full;
        }
    }
}

/// $F0DA: types 3 and up.
fn f0da(m: &mut Machine, r: &mut Regs) -> bool {
    r.dw(0, m.srw(0x7848));
    r.dw(0, w(r, 0) >> 1);
    m.sww(0x7828, w(r, 0));
    r.dw(0, m.srw(0x79EE));
    r.dw(0, w(r, 0).wrapping_sub(3));
    r.dw(0, w(r, 0) << 4);
    m.sww(0x782A, w(r, 0));
    m.sww(0x7824, 0x4000);
    m.swb(0x783C, 0x20);
    loop {
        extra_load(m, r);
        let v = m.srw(0x7816) & 0xFF;
        m.sww(0x7816, v);
        r.dw(0, 0x500);
        r.dw(0, w(r, 0) | w(r, 7));
        m.sww(0x7812, w(r, 0));
        extra_shift(m, r);
        extra_frame(m, r);
        r.dw(1, m.srw(0x7814));
        r.dw(1, w(r, 1) & 0x7FF);
        r.a[0] = 0xF31A;
        if m.srw(r.a[0].wrapping_add(sx(r.d[0]))) != w(r, 1) {
            extra_restart(m, r);
        }
        let v = m.srw(0x7826);
        m.sww(0x7810, v);
        r.dw(0, w(r, 6));
        r.dw(0, w(r, 0).wrapping_add(m.srw(0x7828)));
        r.dw(0, w(r, 0) & 0xF);
        r.dw(0, w(r, 0).wrapping_add(m.srw(0x782A)));
        r.dw(1, w(r, 0));
        if m.srw(0x7816) >= 0x80 {
            r.a[0] = 0xF292;
            r.db(0, m.srb(r.a[0].wrapping_add(sx(r.d[1]))));
            r.dw(0, w(r, 0) & 0xFF);
            r.dw(0, w(r, 0).wrapping_add(m.srw(0x7816)));
            m.sww(0x7816, w(r, 0));
            m.swb(0x7816, 0);
            if w(r, 0) >= 0xD8 {
                r.dw(0, m.srw(0x7848));
                r.dw(0, w(r, 0) & 7);
                r.a[0] = 0xF312;
                r.db(0, m.srb(r.a[0].wrapping_add(sx(r.d[0]))));
                r.dw(0, w(r, 0).wrapping_add(0x80));
                m.sww(0x7816, w(r, 0));
            }
        } else {
            r.a[0] = 0xF292;
            r.db(0, m.srb(r.a[0].wrapping_add(sx(r.d[1]))));
            r.dw(0, w(r, 0) & 0xFF);
            add_mw(m, 0x7816, w(r, 0).wrapping_neg());
            r.dw(0, m.srw(0x7816));
            if w(r, 0) < 0x10 {
                r.dw(1, m.srw(0x7848));
                r.dw(1, w(r, 1) & 7);
                r.dw(0, 0x7F);
                r.a[0] = 0xF312;
                let v = m.srb(r.a[0].wrapping_add(sx(r.d[1])));
                r.db(0, (r.d[0] as u8).wrapping_sub(v));
                m.sww(0x7816, w(r, 0));
            }
        }
        if w(r, 0) < 0x10 {
            m.sww(0x7810, 0);
        } else {
            r.dw(0, m.srw(0x7810));
            if w(r, 0) >= 0x70 {
                m.sww(0x7810, 0xFFFC);
            }
        }
        let v = m.srw(0x7814) & 0xF800;
        m.sww(0x7814, v);
        extra_frame(m, r);
        r.a[0] = 0xF31A;
        r.dw(0, m.srw(r.a[0].wrapping_add(sx(r.d[0]))));
        r.dw(0, w(r, 0) | m.srw(0x7814));
        m.sww(0x7814, w(r, 0));
        if let Some(full) = extra_store(m, r) {
            return full;
        }
    }
}

/// $F326: unpacks to $B8000 and queues the transfer.
pub fn f326(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f326", super::cycles::F326);
    f326_own(m, r);
    m.sub_leave("f326", caller);
}

fn f326_own(m: &mut Machine, r: &mut Regs) {
    f32c(m, r);
    call_sub(m, r, 0xE322);
}

/// $F32C: the word at A5 is the length; unpacks the rest to $B8000. D6 = 2, D7 = length, A5 = $238000.
pub fn f32c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f32c", super::cycles::F32C);
    f32c_own(m, r);
    m.sub_leave("f32c", caller);
}

fn f32c_own(m: &mut Machine, r: &mut Regs) {
    let a6 = r.a[6];
    r.a[6] = 0xB8000;
    let len = get_w(m, r, 5);
    f348(m, r);
    r.d[6] = 2;
    r.dw(7, len);
    r.a[5] = 0x238000;
    r.a[6] = a6;
}

/// $F346: skips the word at A5 and unpacks.
pub fn f346(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f346", super::cycles::F346);
    f346_own(m, r);
    m.sub_leave("f346", caller);
}

fn f346_own(m: &mut Machine, r: &mut Regs) {
    r.a[5] = r.a[5].wrapping_add(2);
    f348(m, r);
}

/// $F348: unpacks A5 to A6. The original leaves $F350 in A0 and loops by `jmp (a0)`.
pub fn f348(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f348", super::cycles::F348);
    f348_own(m, r);
    m.sub_leave("f348", caller);
}

fn f348_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0xF350;
    r.d[7] = 0;
    loop {
        if !r.dbf(7) {
            r.d[7] = 7;
            let v = get_b(m, r, 5);
            r.db(1, v);
        }
        let carry = r.d[1] & 1 != 0;
        r.dw(1, w(r, 1) >> 1);
        if !carry {
            let v = get_b(m, r, 5);
            m.swb(r.a[6], v);
            r.a[6] = r.a[6].wrapping_add(1);
            continue;
        }
        r.d[0] = 0;
        let v = get_b(m, r, 5);
        r.db(0, v);
        if v & 0x80 == 0 {
            if v == 0x1F {
                return;
            }
            r.d[2] = r.d[0];
            r.dw(0, w(r, 0) << 3);
            let v = get_b(m, r, 5);
            r.db(0, v);
            r.dw(2, w(r, 2) & 0x1F);
            r.dw(2, w(r, 2).wrapping_add(2));
        } else if r.d[0] & 0x40 != 0 {
            r.db(0, (r.d[0] as u8).wrapping_sub(0xB9));
            loop {
                let v = get_b(m, r, 5);
                m.swb(r.a[6], v);
                r.a[6] = r.a[6].wrapping_add(1);
                if !r.dbf(0) {
                    break;
                }
            }
            continue;
        } else {
            r.d[2] = r.d[0];
            r.dw(2, w(r, 2) >> 4);
            r.dw(2, w(r, 2).wrapping_sub(7));
            r.dw(0, w(r, 0) & 0xF);
        }
        r.dw(0, w(r, 0).wrapping_neg());
        loop {
            let v = m.srb(r.a[6].wrapping_add(sx(r.d[0])));
            m.swb(r.a[6], v);
            r.a[6] = r.a[6].wrapping_add(1);
            if !r.dbf(2) {
                break;
            }
        }
    }
}

/// $F3B0: clears $8F00-$8F3F and the stamp registers at $FF8026-$FF802D; $8F0C = D0.w.
pub fn f3b0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f3b0", super::cycles::F3B0);
    f3b0_own(m, r);
    m.sub_leave("f3b0", caller);
}

fn f3b0_own(m: &mut Machine, r: &mut Regs) {
    r.dw(7, w(r, 0));
    r.d[1] = 0;
    r.a[0] = 0x8F00;
    r.d[0] = 0xF;
    loop {
        put_l(m, r, 0, r.d[1]);
        if !r.dbf(0) {
            break;
        }
    }
    m.swl(0xFF8026, r.d[1]);
    m.swl(0xFF802A, r.d[1]);
    m.sww(0x8F0C, w(r, 7));
}

/// $F3D6: writes D1 to 6 longs at $B6408, the byte of $8F0C to $B640C, and clears $8F0C.
pub fn f3d6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f3d6", super::cycles::F3D6);
    f3d6_own(m, r);
    m.sub_leave("f3d6", caller);
}

fn f3d6_own(m: &mut Machine, r: &mut Regs) {
    r.dw(7, m.srw(0x8F0C));
    r.a[0] = 0xB6408;
    r.d[0] = 5;
    loop {
        put_l(m, r, 0, r.d[1]);
        if !r.dbf(0) {
            break;
        }
    }
    m.swb(0xB640C, r.d[7] as u8);
    m.sww(0x8F0C, 0);
}

/// $F3F8: takes the request in D0.b.
pub fn f3f8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f3f8", super::cycles::F3F8);
    f3f8_own(m, r);
    m.sub_leave("f3f8", caller);
}

fn f3f8_own(m: &mut Machine, r: &mut Regs) {
    m.swb(0x78C7, 1);
    let v = r.d[0] as u8;
    if v == 0xFF || v == 0xFC {
        f3b0(m, r);
        return;
    }
    if v != 0xFD && v >= 7 {
        m.swb(0x8F0A, v);
        return;
    }
    m.swb(0x8F0B, v);
    if v >= 3 {
        m.sww(0x8F00, 0);
        return;
    }
    m.sww(0x8F00, w(r, 0));
    if v == 1 {
        m.swb(0x8F00, v);
    }
}

/// $F446: passes the requests kept by $F3F8 on to $B6408 and $B640C, and runs the scroll.
pub fn f446(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f446", super::cycles::F446);
    f446_own(m, r);
    m.sub_leave("f446", caller);
}

fn f446_own(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x8F0C) != 0 {
        f3d6(m, r);
        return;
    }
    r.db(0, m.srb(0x8F0A));
    if r.d[0] as u8 != 0 {
        m.swb(0xB6408, r.d[0] as u8);
    }
    r.db(0, m.srb(0x8F0B));
    if r.d[0] as u8 != 0 {
        m.swb(0xB640C, r.d[0] as u8);
    }
    m.sww(0x8F0A, 0);
    r.dw(0, m.srw(0x8F00));
    if w(r, 0) != 0 {
        f47c(m, r);
    }
}

/// $F4D6 and on: D0 = the word at `a`, sign-extended, shifted left by 8.
fn scroll_speed(m: &mut Machine, r: &mut Regs, a: u32) -> u32 {
    r.d[0] = 0;
    r.dw(0, m.srw(a));
    if w(r, 0) & 0x8000 != 0 {
        r.d[0] |= 0xFFFF0000;
    }
    r.d[0] <<= 8;
    r.d[0]
}

/// $F47C: adds up the four scroll values and writes them to $FF8026-$FF802C.
pub fn f47c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f47c", super::cycles::F47C);
    f47c_own(m, r);
    m.sub_leave("f47c", caller);
}

fn f47c_own(m: &mut Machine, r: &mut Regs) {
    r.d[1] = m.srl(0x8F18);
    m.swl(0x8F18, 0);
    r.d[2] = m.srl(0x8F1C);
    m.swl(0x8F1C, 0);
    r.d[3] = m.srl(0x8F28);
    m.swl(0x8F28, 0);
    r.d[4] = m.srl(0x8F2C);
    m.swl(0x8F2C, 0);
    if m.srb(0x8F00) != 1 {
        r.d[1] = r.d[1].wrapping_add(m.srl(0x8F30));
        r.d[2] = r.d[2].wrapping_add(m.srl(0x8F34));
        r.d[3] = r.d[3].wrapping_add(m.srl(0x8F38));
        r.d[4] = r.d[4].wrapping_add(m.srl(0x8F3C));
    } else {
        m.swb(0x8F00, 0);
    }
    let v = scroll_speed(m, r, 0x8F02);
    r.d[1] = r.d[1].wrapping_add(v);
    let v = scroll_speed(m, r, 0x8F04);
    r.d[2] = r.d[2].wrapping_add(v);
    let v = scroll_speed(m, r, 0x8F06);
    r.d[3] = r.d[3].wrapping_add(v);
    let v = scroll_speed(m, r, 0x8F08);
    r.d[4] = r.d[4].wrapping_add(v);
    m.swl(0x8F30, r.d[1]);
    m.swl(0x8F34, r.d[2]);
    m.swl(0x8F38, r.d[3]);
    m.swl(0x8F3C, r.d[4]);
    r.d[1] = r.d[1].rotate_left(16);
    r.d[2] = r.d[2].rotate_left(16);
    r.d[3] = r.d[3].rotate_left(16);
    r.d[4] = r.d[4].rotate_left(16);
    m.sww(0xFF8026, w(r, 1));
    m.sww(0xFF8028, w(r, 2));
    m.sww(0xFF802A, w(r, 3));
    m.sww(0xFF802C, w(r, 4));
}

/// $F560
pub fn f560(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f560", super::cycles::F560);
    f560_own(m, r);
    m.sub_leave("f560", caller);
}

fn f560_own(m: &mut Machine, r: &mut Regs) {
    m.swb(0x78C7, 1);
    if m.stst(0x788A, 0) {
        return;
    }
    m.sset(0x788A, 0);
    let a0 = r.a[0];
    call_sub(m, r, 0xE4A0);
    r.a[0] = 0xB6120;
    r.d[0] = 0;
    r.dw(1, 0x17);
    if m.stst(0x788A, 1) || m.srb(0x7866) != 0 {
        m.sclr(0x788A, 1);
        r.a[0] = 0xB6100;
        r.dw(1, 0x1F);
    }
    loop {
        put_l(m, r, 0, r.d[0]);
        if !r.dbf(1) {
            break;
        }
    }
    if !m.stst(0x788A, 2) {
        r.a[0] = 0xB61A0;
        r.d[0] = 0;
        r.dw(1, 0x17);
        loop {
            put_l(m, r, 0, r.d[0]);
            if !r.dbf(1) {
                break;
            }
        }
        m.sset(0xB6404, 1);
    }
    m.sclr(0x788A, 2);
    r.a[0] = a0;
    m.sset(0xB6404, 0);
    m.swb(0x78CA, 1);
}

/// $F5E8
pub fn f5e8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f5e8", super::cycles::F5E8);
    f5e8_own(m, r);
    m.sub_leave("f5e8", caller);
}

fn f5e8_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x788B) == 0 {
        f560(m, r);
    }
    call_sub(m, r, 0xE4A0);
    if m.srb(0x7866) != 0 {
        m.swb(0x7866, 0);
        m.sww(0xB6100, 0);
        m.sww(0xB6102, 0xEEE);
        m.sww(0xB6104, 0xEE);
        m.sww(0xB6106, 0x86E);
        m.sww(0xB6108, 0xEE0);
        m.sww(0xB610A, 0xE42);
        m.sww(0xB610C, 0x4E0);
        m.sww(0xB610E, 0);
        m.sset(0xB6404, 0);
    }
    call_sub(m, r, 0xE806);
    r.d[0] = 0xFC;
    f3f8(m, r);
    r.dw(2, 0x3E);
    r.a[0] = 0x7A50;
    loop {
        if !m.stst(at(r, 0, 0x4E), 0) && m.srw(at(r, 0, 0)) != 0 {
            eea0(m, r);
        }
        r.a[0] = r.a[0].wrapping_add(0x50);
        if !r.dbf(2) {
            break;
        }
    }
    if !m.stst(0x788B, 1) {
        m.swb(0x7887, 1);
    }
    m.swb(0x788B, 0);
}

/// $F68E: script number D0 from the table pointed to by the long at $28004.
pub fn f68e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f68e", super::cycles::F68E);
    f68e_own(m, r);
    m.sub_leave("f68e", caller);
}

fn f68e_own(m: &mut Machine, r: &mut Regs) {
    r.a[5] = m.srl(0x28004);
    f69c(m, r);
}

/// $F696: script number D0 from the table at $146CE.
pub fn f696(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f696", super::cycles::F696);
    f696_own(m, r);
    m.sub_leave("f696", caller);
}

fn f696_own(m: &mut Machine, r: &mut Regs) {
    r.a[5] = 0x146CE;
    f69c(m, r);
}

/// $F69C
fn f69c(m: &mut Machine, r: &mut Regs) {
    r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
    r.dw(0, m.srw(r.a[5].wrapping_add(sx(r.d[0]))));
    r.a[5] = r.a[5].wrapping_add(sx(r.d[0]));
    f6a6(m, r);
}

/// $F6A6: runs the records at A5: type byte (negative ends), length byte, data.
fn f6a6(m: &mut Machine, r: &mut Regs) {
    loop {
        r.d[0] = 0;
        let v = get_b(m, r, 5);
        r.db(0, v);
        if v & 0x80 != 0 {
            return;
        }
        r.d[1] = 0;
        let v = get_b(m, r, 5);
        r.db(1, v);
        r.a[4] = r.a[5].wrapping_add(sx(r.d[1]));
        r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
        r.dw(0, m.srw(0xF6C2u32.wrapping_add(sx(r.d[0]))));
        match 0xF6C2u32.wrapping_add(sx(r.d[0])) {
            0xF6D6 => {
                r.a[1] = r.a[5];
                call_sub(m, r, 0xE41A);
                if r.n {
                    return;
                }
                r.a[5] = r.a[4];
            }
            0xF6E8 => {
                m.sclr(0x788A, 0);
                let v = m.srb(0x78BC);
                m.swb(0x78BD, v);
                m.sww(0x78BE, 0);
                m.swl(0x7880, r.a[5]);
                m.swb(0x7886, 1);
                r.a[5] = r.a[4];
            }
            0xF708 => {
                if !f708(m, r) {
                    return;
                }
            }
            0xF78E => loop {
                r.d[0] = 0;
                let v = get_b(m, r, 5);
                r.db(0, v);
                r.dw(1, w(r, 0));
                r.d[0] = (w(r, 0) as u32).wrapping_mul(0x50);
                r.a[1] = 0x7A00;
                r.a[1] = r.a[1].wrapping_add(sx(r.d[0]));
                r.d[0] = 0;
                let v = get_b(m, r, 5);
                r.db(0, v);
                r.dw(2, w(r, 0));
                r.d[0] = (w(r, 0) as u32).wrapping_mul(0x50);
                r.a[2] = 0x7A00;
                r.a[2] = r.a[2].wrapping_add(sx(r.d[0]));
                let v = m.srw(at(r, 1, 0x4A));
                m.sww(at(r, 2, 0x4C), v);
                m.sww(at(r, 1, 0x4A), w(r, 2));
                m.sww(at(r, 2, 0x48), w(r, 1));
                if r.a[5] >= r.a[4] {
                    break;
                }
            },
            0xF7CA => {
                let v = m.srb(at(r, 5, 1));
                m.swb(0x7893, v);
                r.a[5] = r.a[4];
            }
            0xF7D6 => {
                let v = m.srw(at(r, 5, 0));
                m.sww(0xB6406, v);
                r.a[5] = r.a[4];
            }
            0xF7E4 => {
                let v = m.srb(at(r, 5, 1));
                m.swb(0x78BC, v);
                r.a[5] = r.a[4];
            }
            t => panic!("$F6BE jumps to ${:06x}", t),
        }
    }
}

/// $F708: sets up the objects listed up to A4. False when the original returned (the object slot was in use).
fn f708(m: &mut Machine, r: &mut Regs) -> bool {
    loop {
        r.d[0] = 0;
        let v = get_b(m, r, 5);
        r.db(0, v);
        r.d[0] = (w(r, 0) as u32).wrapping_mul(0x50);
        r.a[1] = 0x7A00;
        r.a[1] = r.a[1].wrapping_add(sx(r.d[0]));
        if m.srb(r.a[1]) != 0 {
            return false;
        }
        r.a[0] = r.a[1];
        eea0(m, r);
        m.sww(at(r, 1, 0), 1);
        let v = get_b(m, r, 5);
        m.swb(at(r, 1, 0x25), v);
        let v = get_w(m, r, 5);
        m.sww(at(r, 1, 6), v);
        let v = get_w(m, r, 5);
        m.sww(at(r, 1, 0xA), v);
        let v = m.srl(r.a[5]);
        r.a[5] = r.a[5].wrapping_add(4);
        m.swl(at(r, 1, 0x2E), v);
        let v = get_w(m, r, 5);
        r.dw(0, v);
        r.a[0] = r.a[5].wrapping_add(sx(r.d[0]));
        m.swl(at(r, 1, 0x32), r.a[0]);
        m.sww(at(r, 1, 0x28), 0xFFFF);
        r.a[0] = m.srl(at(r, 1, 0x32));
        r.d[0] = 0;
        r.db(0, m.srb(at(r, 0, 0)));
        loop {
            if r.d[0] as u8 & 0x80 == 0 {
                r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
                r.a[0] = m.srl(at(r, 1, 0x2E));
                r.dw(0, m.srw(r.a[0].wrapping_add(sx(r.d[0]))));
                r.a[0] = r.a[0].wrapping_add(sx(r.d[0]));
                m.swl(at(r, 1, 0x36), r.a[0]);
                break;
            }
            let v = r.d[0] as u8;
            if v != 0xA1 && v != 0xA7 {
                break;
            }
            r.db(0, m.srb(at(r, 0, 1)));
            m.swb(at(r, 1, 0x16), r.d[0] as u8);
            r.db(0, m.srb(at(r, 0, 4)));
        }
        if r.a[5] >= r.a[4] {
            return true;
        }
    }
}

/// $F7F0: runs the scripts of the objects at $7A00, then applies their frames and speeds.
pub fn f7f0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f7f0", super::cycles::F7F0);
    f7f0_own(m, r);
    m.sub_leave("f7f0", caller);
}

fn f7f0_own(m: &mut Machine, r: &mut Regs) {
    r.a[1] = 0x7A00;
    loop {
        let v = m.srw(0x78B2);
        m.sww(0x7868, v);
        if !((m.srb(at(r, 1, 0x1C)) != 0 || m.srb(at(r, 1, 0x26)) != 0) && m.srb(0x78C6) != 0) {
            loop {
                if m.srw(at(r, 1, 0)) != 1 {
                    break;
                }
                if m.stst(at(r, 1, 0x25), 2) {
                    fd52(m, r);
                    if !r.c {
                        break;
                    }
                    m.sclr(at(r, 1, 0x25), 2);
                }
                if m.stst(at(r, 1, 0x25), 0) {
                    break;
                }
                f8c0(m, r);
                let v = m.srw(0x7868);
                m.sww(0x7868, v.wrapping_sub(1));
                if v <= 1 {
                    break;
                }
                if m.srb(at(r, 1, 0x26)) == 0 {
                    break;
                }
            }
        }
        r.a[1] = r.a[1].wrapping_add(0x50);
        if r.a[1] >= 0x8E00 {
            break;
        }
    }
    r.a[1] = 0x7A00;
    loop {
        if m.srw(at(r, 1, 0)) == 1 {
            r.db(0, m.srb(at(r, 1, 0x1C)));
            r.db(0, r.d[0] as u8 & m.srb(0x78C6));
            if r.d[0] as u8 == 0 {
                r.a[5] = m.srl(at(r, 1, 0x32));
                r.dw(0, m.srw(at(r, 1, 0x28)));
                if w(r, 0) == 0xFFFF {
                    r.dw(0, 0);
                }
                r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
                r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
                r.a[5] = r.a[5].wrapping_add(sx(r.d[0]));
                r.d[0] = 0;
                r.db(0, m.srb(at(r, 5, 0)));
                if r.d[0] as u8 & 0x80 == 0 {
                    r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
                    r.a[0] = m.srl(at(r, 1, 0x2E));
                    r.dw(0, m.srw(r.a[0].wrapping_add(sx(r.d[0]))));
                    r.a[0] = r.a[0].wrapping_add(sx(r.d[0]));
                    m.swl(at(r, 1, 0x36), r.a[0]);
                }
                if !m.stst(at(r, 1, 0x25), 0) {
                    r.d[0] = m.srl(at(r, 1, 0x40));
                    let v = m.srl(at(r, 1, 6)).wrapping_add(r.d[0]);
                    m.swl(at(r, 1, 6), v);
                    r.d[0] = m.srl(at(r, 1, 0x44));
                    let v = m.srl(at(r, 1, 0xA)).wrapping_add(r.d[0]);
                    m.swl(at(r, 1, 0xA), v);
                }
            }
        }
        r.a[1] = r.a[1].wrapping_add(0x50);
        if r.a[1] >= 0x8E00 {
            break;
        }
    }
}

/// `moveq #0,d0` `move.b 1(a5),d0` `mulu.w #$50,d0` `lea $7A00.w,a0` `lea (a0,d0.w),a0`
fn cmd_object(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    r.db(0, m.srb(at(r, 5, 1)));
    r.d[0] = (w(r, 0) as u32).wrapping_mul(0x50);
    r.a[0] = 0x7A00;
    r.a[0] = r.a[0].wrapping_add(sx(r.d[0]));
}

/// $F8C0: one step of the script of object A1: counts down its delay, and when that runs out executes commands
/// from the entry 28(a1) up to one that returns.
fn f8c0(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(at(r, 1, 0x2A)).wrapping_sub(1);
    m.sww(at(r, 1, 0x2A), v);
    let mut pc = 0xF8ECu32;
    if v != 0 && v & 0x8000 == 0 {
        r.d[0] = 0;
        r.a[5] = m.srl(at(r, 1, 0x32));
        r.dw(0, m.srw(at(r, 1, 0x28)));
        r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
        r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
        r.a[5] = r.a[5].wrapping_add(sx(r.d[0]));
        r.d[0] = 0;
        r.db(0, m.srb(r.a[5]));
        if r.d[0] as u8 != 0x97 {
            m.sclr(at(r, 1, 0x25), 1);
        }
        return;
    }
    loop {
        pc = match pc {
            0xF8EC => {
                if m.srb(at(r, 1, 0x4F)) == 0 {
                    0xF8F2
                } else {
                    0xF8F6
                }
            }
            0xF8F2 => {
                add_mw(m, at(r, 1, 0x28), 1);
                0xF8F6
            }
            0xF8F6 => {
                m.sclr(at(r, 1, 0x25), 1);
                r.d[0] = 0;
                r.a[5] = m.srl(at(r, 1, 0x32));
                r.dw(0, m.srw(at(r, 1, 0x28)));
                r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
                r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
                r.a[5] = r.a[5].wrapping_add(sx(r.d[0]));
                r.d[0] = 0;
                r.db(0, m.srb(r.a[5]));
                if r.d[0] as u8 & 0x80 == 0 {
                    fd68(m, r); // $F984
                    return;
                }
                r.dw(0, w(r, 0).wrapping_sub(0x80));
                r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
                r.dw(0, m.srw(0xF924u32.wrapping_add(sx(r.d[0]))));
                0xF924u32.wrapping_add(sx(r.d[0]))
            }
            0xF988 => {
                r.a[0] = r.a[1];
                eea0(m, r);
                return;
            }
            0xF990 => {
                r.d[0] = 0;
                r.db(0, m.srb(at(r, 5, 1)));
                m.sww(at(r, 1, 0x28), w(r, 0));
                0xF8F6
            }
            0xF99E => {
                r.db(0, m.srb(at(r, 5, 1)));
                0xF9A2
            }
            0xF9A2 => {
                if r.d[0] as u8 == m.srb(at(r, 1, 0x27)) {
                    m.swb(at(r, 1, 0x27), 0);
                    0xF8F2
                } else {
                    let v = m.srb(at(r, 1, 0x27)).wrapping_add(1);
                    m.swb(at(r, 1, 0x27), v);
                    r.d[0] = 0;
                    r.db(0, m.srb(at(r, 5, 3)));
                    m.sww(at(r, 1, 0x28), w(r, 0));
                    0xF8F6
                }
            }
            0xF9C2 => {
                if m.srb(at(r, 1, 0x27)) == 0 {
                    r.d[3] = 2;
                    r.d[4] = 0;
                    r.db(4, m.srb(at(r, 5, 2)));
                    let v = m.srb(at(r, 5, 1));
                    r.db(4, (r.d[4] as u8).wrapping_sub(v));
                    super::sub_e::RNG_SITE.store(3, std::sync::atomic::Ordering::Relaxed);
                    fd8c(m, r);
                    m.swb(at(r, 1, 0x27), r.d[0] as u8);
                }
                r.db(0, m.srb(at(r, 5, 2)));
                0xF9A2
            }
            0xF9E2 => {
                fef0(m, r);
                0xF8F2
            }
            0xF9EA => {
                ff08(m, r);
                0xF8F2
            }
            0xF9F2 => {
                r.db(0, m.srb(at(r, 5, 1)));
                m.swb(at(r, 1, 0x10), r.d[0] as u8);
                m.swb(at(r, 1, 0x11), 0);
                r.dw(0, m.srw(at(r, 5, 2)));
                m.sww(at(r, 1, 0xE), w(r, 0));
                ff20(m, r);
                0xF8F2
            }
            0xFA10 => {
                r.db(0, m.srb(at(r, 5, 1)));
                m.swb(at(r, 1, 0x14), r.d[0] as u8);
                m.swb(at(r, 1, 0x15), 0);
                r.dw(0, m.srw(at(r, 5, 2)));
                m.sww(at(r, 1, 0x12), w(r, 0));
                ff4e(m, r);
                0xF8F2
            }
            0xFA2E => {
                if m.srb(0x78CA) != 0 {
                    0xF8F2
                } else {
                    r.dw(0, m.srw(at(r, 5, 2)));
                    r.a[0] = m.srl(at(r, 1, 0x32));
                    let a1 = r.a[1];
                    r.a[1] = r.a[0].wrapping_add(sx(r.d[0]));
                    call_sub(m, r, 0xE41A);
                    r.a[1] = a1;
                    if r.n {
                        return;
                    }
                    m.swb(0x78C7, 1);
                    0xF8F2
                }
            }
            0xFA5E => {
                call_sub(m, r, 0xE4A0);
                0xF8F2
            }
            0xFA66 => {
                r.dw(0, m.srw(at(r, 5, 2)));
                r.a[0] = m.srl(at(r, 1, 0x32));
                let a1 = r.a[1];
                r.a[1] = r.a[0].wrapping_add(sx(r.d[0]));
                call_sub(m, r, 0xE81A);
                r.a[1] = a1;
                if r.n {
                    return;
                }
                0xF8F2
            }
            0xFA88 | 0xFC08 => 0xF8F2,
            0xFA8C => {
                r.d[0] = 1;
                f3f8(m, r);
                r.dw(0, m.srw(at(r, 5, 2)));
                let a = if m.srb(at(r, 5, 1)) == 0 { 0x8F18 } else { 0x8F28 };
                m.sww(a, w(r, 0));
                0xF8F2
            }
            0xFAB0 => {
                r.d[0] = 1;
                f3f8(m, r);
                r.dw(0, m.srw(at(r, 5, 2)));
                let a = if m.srb(at(r, 5, 1)) == 0 { 0x8F1C } else { 0x8F2C };
                m.sww(a, w(r, 0));
                0xF8F2
            }
            0xFAD4 => {
                r.d[0] = 2;
                f3f8(m, r);
                r.dw(0, m.srw(at(r, 5, 2)));
                let a = if m.srb(at(r, 5, 1)) == 0 { 0x8F02 } else { 0x8F06 };
                m.sww(a, w(r, 0));
                0xF8F2
            }
            0xFAF8 => {
                r.d[0] = 2;
                f3f8(m, r);
                r.dw(0, m.srw(at(r, 5, 2)));
                let a = if m.srb(at(r, 5, 1)) == 0 { 0x8F04 } else { 0x8F08 };
                m.sww(a, w(r, 0));
                0xF8F2
            }
            0xFB1C => {
                ff8a(m, r);
                0xF8F2
            }
            0xFB24 => {
                cmd_object(m, r);
                let a1 = r.a[1];
                r.a[1] = r.a[0];
                ff7c(m, r);
                r.a[1] = a1;
                0xF8F2
            }
            0xFB48 => {
                cmd_object(m, r);
                eea0(m, r);
                0xF8F2
            }
            0xFB62 => {
                cmd_object(m, r);
                m.swb(at(r, 0, 0x25), 3);
                0xF8F2
            }
            0xFB7E => {
                m.sset(at(r, 1, 0x25), 1);
                fd68(m, r);
                return;
            }
            0xFB88 => {
                m.sset(at(r, 1, 0x4E), 1);
                0xF8F2
            }
            0xFB92 => {
                r.db(0, m.srb(at(r, 5, 1)));
                m.swb(at(r, 1, 0x20), r.d[0] as u8);
                r.db(0, m.srb(at(r, 5, 2)));
                m.swb(at(r, 1, 0x21), r.d[0] as u8);
                r.db(0, m.srb(at(r, 5, 3)));
                m.swb(at(r, 1, 0x22), r.d[0] as u8);
                m.swb(at(r, 1, 0x23), 0);
                m.sset(at(r, 1, 0x25), 2);
                0xF8F2
            }
            0xFBBC => {
                m.sset(at(r, 1, 0x4E), 0);
                let v = m.srb(at(r, 5, 1));
                m.swb(0x788B, v);
                0xF8F2
            }
            0xFBCC => {
                m.sset(at(r, 1, 0x4E), 7);
                r.db(0, m.srb(at(r, 1, 0x4E)));
                m.swb(0x788B, r.d[0] as u8);
                0xF8F2
            }
            0xFBDE => {
                if m.srb(0x78C3) == 0 {
                    r.d[0] = 0;
                    r.db(0, m.srb(at(r, 5, 1)));
                    m.swb(0x980F, r.d[0] as u8);
                    if r.d[0] as u8 == 0x3D {
                        m.swb(0x980F, 0);
                    }
                    r.d[1] = 0;
                    call_sub(m, r, 0x150FA);
                }
                0xF8F2
            }
            0xFC0C => {
                if m.srb(0x7890) != 0 {
                    0xF8F2
                } else {
                    r.db(0, m.srb(0x1511E));
                    r.db(0, r.d[0] as u8 & 7);
                    if r.d[0] as u8 != 0 {
                        0xF8F2
                    } else {
                        r.d[0] = 0;
                        r.d[1] = 0xFFFFFFFF;
                        r.db(0, m.srb(at(r, 5, 1)));
                        call_sub(m, r, 0x150EE);
                        0xF8F2
                    }
                }
            }
            0xFC34 => {
                r.dw(0, m.srw(at(r, 5, 2)));
                m.sww(at(r, 1, 4), w(r, 0));
                0xF8F2
            }
            0xFC40 => {
                m.swb(at(r, 1, 0x4F), 0);
                if m.srb(0x7886) == 0 {
                    0xF8F2
                } else {
                    m.swb(at(r, 1, 0x4F), 1);
                    return;
                }
            }
            0xFC54 => {
                m.swb(0x7866, 1);
                0xF8F2
            }
            0xFC5E => {
                m.sset(0x788A, 0);
                0xF8F2
            }
            0xFC68 | 0xFC86 => {
                let a1 = r.a[1];
                r.a[1] = if pc == 0xFC68 { 0xFC84 } else { 0xFCA2 };
                call_sub(m, r, 0xE81A);
                r.a[1] = a1;
                if r.n {
                    return;
                }
                0xF8F2
            }
            // the sweep of the listing runs through this one as data, from the end of the data at $FCA2
            0xFCAE => {
                r.db(0, m.srb(at(r, 5, 1)));
                m.swb(at(r, 1, 0x16), r.d[0] as u8);
                0xF8F2
            }
            0xFCBA => {
                r.d[0] = 0;
                r.db(0, m.srb(at(r, 5, 1)));
                f3f8(m, r);
                0xF8F2
            }
            0xFCC8 => {
                m.swb(at(r, 1, 0x4F), 0);
                if m.stst(0x1511E, 1) {
                    0xF8F2
                } else {
                    m.swb(at(r, 1, 0x4F), 1);
                    return;
                }
            }
            0xFCE0 => {
                r.d[0] = 0;
                r.db(0, m.srb(at(r, 5, 1)));
                if r.d[0] as u8 != 0 {
                    r.dw(0, m.srw(0x784A));
                    r.dw(0, w(r, 0).wrapping_sub(m.srw(0x78AA)));
                    m.sww(0x78AA, w(r, 0));
                } else {
                    let v = m.srw(0x784A);
                    m.sww(0x78AA, v);
                }
                0xF8F2
            }
            0xFD00 => {
                r.d[0] = 0;
                r.db(0, m.srb(at(r, 5, 1)));
                m.swb(0x7891, r.d[0] as u8);
                0xF8F2
            }
            0xFD0E => {
                m.swb(at(r, 1, 0x26), 1);
                0xF8F2
            }
            0xFD18 => {
                r.d[0] = 0;
                r.db(0, m.srb(at(r, 5, 1)));
                m.swb(0x980E, r.d[0] as u8);
                if r.d[0] as u8 == 0xFF {
                    m.swb(0x980E, 0);
                }
                r.d[1] = 1;
                call_sub(m, r, 0x150FA);
                0xF8F2
            }
            0xFD3C => {
                m.sset(0x788A, 1);
                0xF8F2
            }
            0xFD46 => {
                r.db(0, m.srb(at(r, 5, 1)));
                m.swb(at(r, 1, 0x1C), r.d[0] as u8);
                0xF8F2
            }
            t => panic!("$F920 jumps to ${:06x}", t),
        };
    }
}

/// $FD52: C set when the long at $787A has reached the long at 20(a1).
fn fd52(m: &mut Machine, r: &mut Regs) {
    r.d[0] = m.srl(0x787A);
    r.c = r.d[0] >= m.srl(at(r, 1, 0x20));
}

/// $FD68: sets the delay 2A(a1) from the command at A5, fixed or random.
fn fd68(m: &mut Machine, r: &mut Regs) {
    if m.srb(at(r, 5, 1)) == 0 {
        let v = m.srw(at(r, 5, 2));
        m.sww(at(r, 1, 0x2A), v);
        return;
    }
    r.d[3] = 0;
    r.d[4] = 0;
    r.db(3, m.srb(at(r, 5, 2)));
    r.db(4, m.srb(at(r, 5, 3)));
    r.dw(4, w(r, 4).wrapping_sub(w(r, 3)));
    super::sub_e::RNG_SITE.store(1, std::sync::atomic::Ordering::Relaxed);
    fd8c(m, r);
    m.sww(at(r, 1, 0x2A), w(r, 0));
}

/// $FD8C: random number in D0.w, scaled by D4.w, plus D3.w.
pub fn fd8c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("fd8c", super::cycles::FD8C);
    fd8c_own(m, r);
    m.sub_leave("fd8c", caller);
}

fn fd8c_own(m: &mut Machine, r: &mut Regs) {
    let site = super::sub_e::RNG_SITE.swap(2, std::sync::atomic::Ordering::Relaxed);
    super::sub_e::rng_pin(m, site);
    fd96(m, r);
    r.d[0] = (w(r, 0) as u32).wrapping_mul(w(r, 4) as u32);
    r.d[0] = r.d[0].rotate_left(16);
    r.dw(0, w(r, 0).wrapping_add(w(r, 3)));
}

/// $FD96: steps the random number at $786A and returns it in D0.w.
pub fn fd96(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("fd96", super::cycles::FD96);
    fd96_own(m, r);
    m.sub_leave("fd96", caller);
}

fn fd96_own(m: &mut Machine, r: &mut Regs) {
    r.db(0, m.srb(0x786B));
    let v = m.srb(0x786A).wrapping_add(r.d[0] as u8);
    m.swb(0x786A, v);
    r.dw(0, m.srw(0x786C));
    add_mw(m, 0x786A, w(r, 0));
    r.dw(0, w(r, 0) << 8);
    r.db(0, r.d[0] as u8 | m.srb(0x786C));
    add_mw(m, 0x786A, w(r, 0));
    r.db(0, m.srb(0x786D));
    let v = m.srb(0x786C);
    let (x, carry) = v.overflowing_add(r.d[0] as u8);
    m.swb(0x786C, x);
    if carry {
        add_mw(m, 0x786A, 1);
    }
    let v = m.srw(0x786C);
    let (x, carry) = v.overflowing_add(1);
    m.sww(0x786C, x);
    if carry {
        add_mw(m, 0x786A, 1);
    }
    r.dw(0, m.srw(0x786A));
}

/// $FDD2: object command: A0 -> .w operation, .w object number. Operation 0-2, 5 apply to the object and its links.
///
/// Stack: for operation 3 on an active object whose bit 1 of 4E(a1) is clear, `movem.l (a7)+,d0` `rts` ($FE52) pops
/// the return address into D0 and returns to the caller's caller. The only caller is $10164 (`bsr $FDD2` `bra $FFC4`),
/// so D0 becomes $10168, the `bra $FFC4` is skipped and $9B40 isn't advanced. That path adds 4 to a7, see the file
/// comment.
pub fn fdd2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("fdd2", super::cycles::FDD2);
    fdd2_own(m, r);
    m.sub_leave("fdd2", caller);
}

fn fdd2_own(m: &mut Machine, r: &mut Regs) {
    let v = get_w(m, r, 0);
    r.dw(0, v);
    r.dw(1, m.srw(r.a[0]));
    r.a[1] = 0x7A00;
    r.d[1] = (w(r, 1) as u32).wrapping_mul(0x50);
    r.a[1] = r.a[1].wrapping_add(sx(r.d[1]));
    if w(r, 0) == 3 {
        r.dw(0, m.srw(at(r, 1, 0)));
        if w(r, 0) != 0 {
            if !m.stst(at(r, 1, 0x4E), 1) {
                r.d[0] = 0x10168;
                r.a[7] = r.a[7].wrapping_add(4);
                return;
            }
            m.sclr(at(r, 1, 0x4E), 1);
        }
        add_mw(m, 0x9B40, 6);
        return;
    }
    add_mw(m, 0x9B40, 6);
    match w(r, 0) {
        0 => fe0e(m, r),
        1 => fe1a(m, r),
        2 => fe26(m, r),
        4 => m.swb(at(r, 1, 0x4E), 0xFF),
        5 => fe60(m, r),
        _ => {}
    }
}

/// $FE0E
fn fe0e(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(at(r, 1, 0x25)) & 2;
    m.swb(at(r, 1, 0x25), v);
    r.dw(1, 0);
    fe78(m, r);
}

/// $FE1A
fn fe1a(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(at(r, 1, 0x25)) | 1;
    m.swb(at(r, 1, 0x25), v);
    r.dw(1, 2);
    fe78(m, r);
}

/// $FE26
fn fe26(m: &mut Machine, r: &mut Regs) {
    m.swb(at(r, 1, 0x25), 3);
    m.swb(at(r, 1, 0x4E), 0);
    r.dw(1, 4);
    fe78(m, r);
}

/// $FE60
fn fe60(m: &mut Machine, r: &mut Regs) {
    m.swb(at(r, 1, 0x4E), 0);
    m.swb(at(r, 1, 0x25), 0);
    m.sww(at(r, 1, 0x28), 0xFFFF);
    m.sww(at(r, 1, 0x2A), 0xFFFF);
    r.dw(1, 8);
    fe78(m, r);
}

/// $FE78: applies the operation in D1 ($FEA0) to the objects linked from 4A(a1), along their 4C(a1).
fn fe78(m: &mut Machine, r: &mut Regs) {
    r.dw(0, m.srw(at(r, 1, 0x4A)));
    if w(r, 0) == 0 {
        return;
    }
    loop {
        let a1 = r.a[1];
        r.d[0] = (w(r, 0) as u32).wrapping_mul(0x50);
        r.a[1] = 0x7A00;
        r.a[1] = r.a[1].wrapping_add(sx(r.d[0]));
        r.dw(0, m.srw(0xFEA8u32.wrapping_add(sx(r.d[1]))));
        match 0xFEA8u32.wrapping_add(sx(r.d[0])) {
            0xFE0E => fe0e(m, r),
            0xFE1A => fe1a(m, r),
            0xFE26 => fe26(m, r),
            0xFE60 => fe60(m, r),
            t => panic!("$FEA4 jumps to ${:06x}", t),
        }
        r.dw(0, m.srw(at(r, 1, 0x4C)));
        r.a[1] = a1;
        if w(r, 0) == 0 {
            return;
        }
    }
}

/// $FEB2: applies the operation in D1 ($FEDA) to the objects linked from 4A(a1), along their 4C(a1).
fn feb2(m: &mut Machine, r: &mut Regs) {
    r.dw(0, m.srw(at(r, 1, 0x4A)));
    if w(r, 0) == 0 {
        return;
    }
    loop {
        let a1 = r.a[1];
        r.d[0] = (w(r, 0) as u32).wrapping_mul(0x50);
        r.a[1] = 0x7A00;
        r.a[1] = r.a[1].wrapping_add(sx(r.d[0]));
        r.dw(0, m.srw(0xFEE2u32.wrapping_add(sx(r.d[1]))));
        match 0xFEE2u32.wrapping_add(sx(r.d[0])) {
            0xFEFE => fefe(m, r),
            0xFF16 => ff16(m, r),
            0xFF20 => ff20(m, r),
            0xFF4E => ff4e(m, r),
            0xFF7C => ff7c(m, r),
            0xFF8A => ff8a(m, r),
            0xFF98 => ff98(m, r),
            t => panic!("$FEDE jumps to ${:06x}", t),
        }
        r.dw(0, m.srw(at(r, 1, 0x4C)));
        r.a[1] = a1;
        if w(r, 0) == 0 {
            return;
        }
    }
}

/// $FEF0: moves the object's X to 2(a5), and its links by the same distance.
fn fef0(m: &mut Machine, r: &mut Regs) {
    r.dw(2, m.srw(at(r, 5, 2)));
    r.dw(2, w(r, 2).wrapping_sub(m.srw(at(r, 1, 6))));
    m.swb(at(r, 1, 0x2A), 0xFF);
    fefe(m, r);
}

/// $FEFE
fn fefe(m: &mut Machine, r: &mut Regs) {
    add_mw(m, at(r, 1, 6), w(r, 2));
    r.dw(1, 0);
    feb2(m, r);
}

/// $FF08: moves the object's Y to 2(a5), and its links by the same distance.
fn ff08(m: &mut Machine, r: &mut Regs) {
    r.dw(2, m.srw(at(r, 5, 2)));
    r.dw(2, w(r, 2).wrapping_sub(m.srw(at(r, 1, 0xA))));
    m.swb(at(r, 1, 0x2A), 0xFF);
    ff16(m, r);
}

/// $FF16
fn ff16(m: &mut Machine, r: &mut Regs) {
    add_mw(m, at(r, 1, 0xA), w(r, 2));
    r.dw(1, 2);
    feb2(m, r);
}

/// $FF20
fn ff20(m: &mut Machine, r: &mut Regs) {
    r.dw(2, m.srw(at(r, 1, 0x48)));
    if w(r, 2) == 0 {
        let v = m.srl(at(r, 1, 0xE));
        m.swl(at(r, 1, 0x40), v);
    } else {
        r.a[2] = 0x7A00;
        r.d[2] = (w(r, 2) as u32).wrapping_mul(0x50);
        r.a[2] = r.a[2].wrapping_add(sx(r.d[2]));
        r.d[2] = m.srl(at(r, 1, 0xE));
        r.d[2] = r.d[2].wrapping_add(m.srl(at(r, 2, 0x40)));
        m.swl(at(r, 1, 0x40), r.d[2]);
    }
    r.dw(1, 4);
    feb2(m, r);
}

/// $FF4E
fn ff4e(m: &mut Machine, r: &mut Regs) {
    r.dw(2, m.srw(at(r, 1, 0x48)));
    if w(r, 2) == 0 {
        let v = m.srl(at(r, 1, 0x12));
        m.swl(at(r, 1, 0x44), v);
    } else {
        r.a[2] = 0x7A00;
        r.d[2] = (w(r, 2) as u32).wrapping_mul(0x50);
        r.a[2] = r.a[2].wrapping_add(sx(r.d[2]));
        r.d[2] = m.srl(at(r, 1, 0x12));
        r.d[2] = r.d[2].wrapping_add(m.srl(at(r, 2, 0x44)));
        m.swl(at(r, 1, 0x44), r.d[2]);
    }
    r.dw(1, 6);
    feb2(m, r);
}

/// $FF7C
fn ff7c(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(at(r, 1, 0x25)) & 2;
    m.swb(at(r, 1, 0x25), v);
    r.dw(1, 8);
    feb2(m, r);
}

/// $FF8A
fn ff8a(m: &mut Machine, r: &mut Regs) {
    m.sset(at(r, 1, 0x25), 0);
    r.dw(1, 0xA);
    feb2(m, r);
}

/// $FF98: reached only through the table at $FEE2, with an index nothing in this range sets.
pub fn ff98(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("ff98", super::cycles::FF98);
    ff98_own(m, r);
    m.sub_leave("ff98", caller);
}

fn ff98_own(m: &mut Machine, r: &mut Regs) {
    m.swb(at(r, 1, 0x25), 3);
    r.dw(1, 0xC);
    feb2(m, r);
}

/// $FFA6: moves on 8 bytes in the command list and runs the next command.
pub fn ffa6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("ffa6", super::cycles::FFA6);
    ffa6_own(m, r);
    m.sub_leave("ffa6", caller);
}

fn ffa6_own(m: &mut Machine, r: &mut Regs) {
    add_mw(m, 0x9B40, 8);
    call_sub(m, r, 0xFFC4);
}

/// $FFAE: 6 bytes.
pub fn ffae(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("ffae", super::cycles::FFAE);
    ffae_own(m, r);
    m.sub_leave("ffae", caller);
}

fn ffae_own(m: &mut Machine, r: &mut Regs) {
    add_mw(m, 0x9B40, 6);
    call_sub(m, r, 0xFFC4);
}

/// $FFB6: 4 bytes.
pub fn ffb6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("ffb6", super::cycles::FFB6);
    ffb6_own(m, r);
    m.sub_leave("ffb6", caller);
}

fn ffb6_own(m: &mut Machine, r: &mut Regs) {
    add_mw(m, 0x9B40, 4);
    call_sub(m, r, 0xFFC4);
}

/// $FFBE: 2 bytes.
pub fn ffbe(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("ffbe", super::cycles::FFBE);
    ffbe_own(m, r);
    m.sub_leave("ffbe", caller);
}

fn ffbe_own(m: &mut Machine, r: &mut Regs) {
    add_mw(m, 0x9B40, 2);
    call_sub(m, r, 0xFFC4);
}

pub const TABLE: &[Native] = &[
    Native { pc: 0xE8C6, name: "e8c6", f: e8c6, flags: 0, blocking: false },
    Native { pc: 0xE8F2, name: "e8f2", f: e8f2, flags: 0, blocking: false },
    Native { pc: 0xE93C, name: "e93c", f: e93c, flags: 0, blocking: false },
    Native { pc: 0xE986, name: "e986", f: e986, flags: 0, blocking: false },
    Native { pc: 0xE9DC, name: "e9dc", f: e9dc, flags: 0, blocking: false },
    Native { pc: 0xEA88, name: "ea88", f: ea88, flags: 0, blocking: false },
    Native { pc: 0xEB28, name: "eb28", f: eb28, flags: 0, blocking: false },
    Native { pc: 0xEB58, name: "eb58", f: rts_only, flags: 0, blocking: false },
    Native { pc: 0xEB5A, name: "eb5a", f: eb5a, flags: 0, blocking: false },
    Native { pc: 0xEB94, name: "eb94", f: rts_only, flags: 0, blocking: false },
    Native { pc: 0xEB96, name: "eb96", f: eb96, flags: 0, blocking: false },
    Native { pc: 0xEBE4, name: "ebe4", f: rts_only, flags: 0, blocking: false },
    Native { pc: 0xEBE6, name: "ebe6", f: ebe6, flags: 0, blocking: false },
    Native { pc: 0xEC0C, name: "ec0c", f: rts_only, flags: 0, blocking: false },
    Native { pc: 0xEC0E, name: "ec0e", f: ec0e, flags: 0, blocking: false },
    Native { pc: 0xEC12, name: "ec12", f: ec12, flags: 0, blocking: false },
    Native { pc: 0xEC58, name: "ec58", f: rts_only, flags: 0, blocking: false },
    Native { pc: 0xEC5A, name: "ec5a", f: ec5a, flags: 0, blocking: true },
    Native { pc: 0xED24, name: "ed24", f: rts_only, flags: 0, blocking: false },
    Native { pc: 0xED26, name: "ed26", f: rts_only, flags: 0, blocking: false },
    Native { pc: 0xED28, name: "ed28", f: ed28, flags: 0, blocking: false },
    Native { pc: 0xEEA0, name: "eea0", f: eea0, flags: 0, blocking: false },
    Native { pc: 0xEEB6, name: "eeb6", f: eeb6, flags: 0, blocking: false },
    Native { pc: 0xF326, name: "f326", f: f326, flags: 0, blocking: false },
    Native { pc: 0xF32C, name: "f32c", f: f32c, flags: 0, blocking: false },
    Native { pc: 0xF346, name: "f346", f: f346, flags: 0, blocking: false },
    Native { pc: 0xF348, name: "f348", f: f348, flags: 0, blocking: false },
    Native { pc: 0xF3B0, name: "f3b0", f: f3b0, flags: 0, blocking: false },
    Native { pc: 0xF3D6, name: "f3d6", f: f3d6, flags: 0, blocking: false },
    Native { pc: 0xF3F8, name: "f3f8", f: f3f8, flags: 0, blocking: false },
    Native { pc: 0xF446, name: "f446", f: f446, flags: 0, blocking: false },
    Native { pc: 0xF47C, name: "f47c", f: f47c, flags: 0, blocking: false },
    Native { pc: 0xF560, name: "f560", f: f560, flags: 0, blocking: false },
    Native { pc: 0xF5E8, name: "f5e8", f: f5e8, flags: 0, blocking: false },
    Native { pc: 0xF68E, name: "f68e", f: f68e, flags: 0, blocking: false },
    Native { pc: 0xF696, name: "f696", f: f696, flags: 0, blocking: false },
    Native { pc: 0xF7F0, name: "f7f0", f: f7f0, flags: 0, blocking: false },
    Native { pc: 0xFBBA, name: "fbba", f: rts_only, flags: 0, blocking: false },
    Native { pc: 0xFD8C, name: "fd8c", f: fd8c, flags: 0, blocking: false },
    Native { pc: 0xFD96, name: "fd96", f: fd96, flags: 0, blocking: false },
    // blocking only so that check mode won't run it: the frozen comparison waits for a return to $10168 that the
    // popping path of $FE52 never makes
    Native { pc: 0xFDD2, name: "fdd2", f: fdd2, flags: 0, blocking: true },
    Native { pc: 0xFF98, name: "ff98", f: ff98, flags: 0, blocking: false },
    // these run the next command list entry through $FFC4, not in this range; its commands may wait
    Native { pc: 0xFFA6, name: "ffa6", f: ffa6, flags: 0, blocking: true },
    Native { pc: 0xFFAE, name: "ffae", f: ffae, flags: 0, blocking: true },
    Native { pc: 0xFFB6, name: "ffb6", f: ffb6, flags: 0, blocking: true },
    Native { pc: 0xFFBE, name: "ffbe", f: ffbe, flags: 0, blocking: true },
];
