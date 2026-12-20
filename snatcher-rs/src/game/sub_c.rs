//! Sub CPU, $FFC4 up to $10CBE: the command list stepper at $9940 and its commands, helpers for
//! byte-counted lists of words, $10846, $10990 and the data table at $109E8.
//!
//! Commands end by going to $FFA6 / $FFAE / $FFB6 / $FFBE, which advance the list offset at $9B40 and come
//! back to `list_step`; those are outside this file and are reached with `call_sub`.

use super::{abcd, bios_brm, call_sub, set_ccr, Native, N, S, Z};
use crate::cpu::Regs;
use crate::hw::Machine;

/// `d0.w` as an index: sign-extended.
#[inline]
fn sx(v: u32) -> u32 {
    v as u16 as i16 as i32 as u32
}

/// `moveq #v,dn`, with its flags.
#[inline]
fn moveq(r: &mut Regs, n: usize, v: i8) {
    r.d[n] = v as i32 as u32;
    r.n = v < 0;
    r.z = v == 0;
    r.v = false;
    r.c = false;
}

/// `addq.w #1,x`
fn inc_w(m: &mut Machine, a: u32) {
    let v = m.srw(a).wrapping_add(1);
    m.sww(a, v);
}

/// `subq.w #1,x`: returns whether the result is zero.
fn dec_w(m: &mut Machine, a: u32) -> bool {
    let v = m.srw(a).wrapping_sub(1);
    m.sww(a, v);
    v == 0
}

/// `move.w (a0),d0`, no increment.
fn d0_from_a0(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(r.a[0]);
    r.dw(0, v);
}

/// $FFC4: runs the command at $9940 + ($9B40). D0 is left with the offset read from the jump table.
pub fn list_step(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("list_step", super::cycles::LIST_STEP);
    list_step_own(m, r);
    m.sub_leave("list_step", caller);
}

fn list_step_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    r.a[0] = 0x9940;
    let v = m.srw(0x9B40);
    r.dw(0, v);
    r.a[0] = r.a[0].wrapping_add(sx(r.d[0]));
    let v = m.srw(r.a[0]);
    r.a[0] = r.a[0].wrapping_add(2);
    r.dw(0, v);
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
    let off = m.srw(0xFFE2u32.wrapping_add(sx(r.d[0])));
    r.dw(0, off);
    let target = 0xFFE2u32.wrapping_add(sx(r.d[0]));
    match target {
        0x1002A => clear_list(m, r),
        0x1004E => cmd_1004e(m, r),
        0x10096 => cmd_10096(m, r),
        0x100DC => cmd_100dc(m, r),
        0x100E8 => cmd_100e8(m, r),
        0x100F0 => cmd_100f0(m, r),
        0x1011A => cmd_1011a(m, r),
        0x1011E => cmd_1011e(m, r),
        0x1013E => cmd_1013e(m, r),
        0x1015E => cmd_1015e(m, r),
        0x10164 => cmd_10164(m, r),
        0x1016C => cmd_1016c(m, r),
        0x101A6 => cmd_101a6(m, r),
        0x101BC => cmd_101bc(m, r),
        0x101DC => cmd_101dc(m, r),
        0x10238 => cmd_10238(m, r),
        0x1027E => cmd_1027e(m, r),
        0x102AC => cmd_102ac(m, r),
        0x102C8 => cmd_102c8(m, r),
        0x10330 => cmd_10330(m, r),
        0x1033C => cmd_1033c(m, r),
        0x10368 => cmd_10368(m, r),
        0x1036C => cmd_1036c(m, r),
        0x1037C => cmd_1037c(m, r),
        0x10386 => cmd_10386(m, r),
        0x10392 => cmd_10392(m, r),
        0x103A2 => cmd_103a2(m, r),
        0x103CE => cmd_103ce(m, r),
        0x103D2 => cmd_103d2(m, r),
        0x103F2 => cmd_103f2(m, r),
        0x103FC => cmd_103fc(m, r),
        0x105DC => cmd_105dc(m, r),
        0x105E8 => cmd_105e8(m, r),
        0x105FE => cmd_105fe(m, r),
        0x1060C => cmd_1060c(m, r),
        0x10618 => cmd_10618(m, r),
        n => panic!("list command at ${:x}", n),
    }
}

/// $1002A: clears the list at $9940 and the variables that go with it.
pub fn clear_list(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("clear_list", super::cycles::CLEAR_LIST);
    clear_list_own(m, r);
    m.sub_leave("clear_list", caller);
}

fn clear_list_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x9940;
    r.dw(7, 0x7F);
    r.d[0] = 0;
    loop {
        m.swl(r.a[0], r.d[0]);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(7) {
            break;
        }
    }
    m.sww(0x7862, 0);
    m.sww(0x9B40, 0);
    m.swb(0x9B44, 0);
}

/// $1004E
fn cmd_1004e(m: &mut Machine, r: &mut Regs) {
    r.a[3] = m.srl(r.a[0]);
    r.a[0] = r.a[0].wrapping_add(4);
    loop {
        r.d[0] = 0;
        let v = m.srb(r.a[3]);
        r.a[3] = r.a[3].wrapping_add(1);
        r.db(0, v);
        r.d[0] = (r.d[0] as u16 as u32).wrapping_mul(0x50);
        r.a[1] = 0x7A00;
        r.a[1] = r.a[1].wrapping_add(sx(r.d[0]));
        r.a[0] = r.a[1];
        call_sub(m, r, 0xEEA0);
        m.sww(r.a[1], 1);
        let v = m.srb(r.a[3]);
        r.a[3] = r.a[3].wrapping_add(1);
        m.swb(r.a[1].wrapping_add(0x25), v);
        let v = m.srw(r.a[3]);
        r.a[3] = r.a[3].wrapping_add(2);
        m.sww(r.a[1].wrapping_add(6), v);
        let v = m.srw(r.a[3]);
        r.a[3] = r.a[3].wrapping_add(2);
        m.sww(r.a[1].wrapping_add(0xA), v);
        let v = m.srl(r.a[3]);
        r.a[3] = r.a[3].wrapping_add(4);
        m.swl(r.a[1].wrapping_add(0x2E), v);
        let v = m.srw(r.a[3]);
        r.a[3] = r.a[3].wrapping_add(2);
        r.dw(0, v);
        r.a[2] = r.a[3].wrapping_add(sx(r.d[0]));
        m.swl(r.a[1].wrapping_add(0x32), r.a[2]);
        m.sww(r.a[1].wrapping_add(0x28), 0xFFFF);
        if m.srb(r.a[3]) == 0xFF {
            break;
        }
    }
    call_sub(m, r, 0xFFAE);
}

/// $10096
fn cmd_10096(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x7856) == 0 {
        r.a[0] = 0x7A00;
        r.d[7] = 0x3F;
        loop {
            m.sset(r.a[0].wrapping_add(0x25), 0);
            r.a[0] = r.a[0].wrapping_add(0x50);
            if !r.dbf(7) {
                break;
            }
        }
        call_sub(m, r, 0xE4A0);
        r.a[1] = 0x100D8;
        call_sub(m, r, 0xE41A);
        inc_w(m, 0x7856);
        m.sww(0x784E, 0x30);
    } else {
        if !dec_w(m, 0x784E) {
            return;
        }
        m.sww(0x7856, 0);
        call_sub(m, r, 0xFFBE);
    }
}

/// $100DC
fn cmd_100dc(m: &mut Machine, r: &mut Regs) {
    r.a[1] = m.srl(r.a[0]);
    call_sub(m, r, 0xE81A);
    call_sub(m, r, 0xFFAE);
}

/// $100E8
fn cmd_100e8(m: &mut Machine, r: &mut Regs) {
    m.swb(0x78C3, 0xFF);
    call_sub(m, r, 0xFFBE);
}

/// $100F0
fn cmd_100f0(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x9720) != 0 {
        return;
    }
    let v = m.srl(r.a[0]);
    r.a[0] = r.a[0].wrapping_add(4);
    m.swl(0x9730, v);
    m.swb(0x9722, 0);
    m.swb(0x9721, 0);
    m.swb(0x9720, 1);
    call_sub(m, r, 0xFFAE);
}

/// $1011A
fn cmd_1011a(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0xFFBE);
}

/// $1011E
fn cmd_1011e(m: &mut Machine, r: &mut Regs) {
    d0_from_a0(m, r);
    m.swb(0x980E, r.d[0] as u8);
    if r.d[0] as u8 == 0xFF {
        m.swb(0x980E, 0);
    }
    r.d[1] = 1;
    call_sub(m, r, 0x150FA);
    call_sub(m, r, 0xFFB6);
}

/// $1013E
fn cmd_1013e(m: &mut Machine, r: &mut Regs) {
    d0_from_a0(m, r);
    m.swb(0x980F, r.d[0] as u8);
    if r.d[0] as u8 == 0x3D {
        m.swb(0x980F, 0);
    }
    r.d[1] = 0;
    call_sub(m, r, 0x150FA);
    call_sub(m, r, 0xFFB6);
}

/// $1015E
fn cmd_1015e(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x135B2);
}

/// $10164
fn cmd_10164(m: &mut Machine, r: &mut Regs) {
    let sp = r.a[7];
    call_sub(m, r, 0xFDD2);
    if r.a[7] != sp {
        // $FE52 popped the return to here, so the list isn't continued
        r.a[7] = sp;
        return;
    }
    list_step(m, r);
}

/// $1016C
fn cmd_1016c(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7856);
    r.dw(0, v);
    let d = (r.d[0] as u16).wrapping_sub(1);
    r.dw(0, d);
    if d != 0 {
        if (d as i16) >= 0 {
            // $1019E
            m.sww(0x7856, 0);
            call_sub(m, r, 0xFFBE);
            return;
        }
        m.sww(0x784E, 0xE10);
        inc_w(m, 0x7856);
    }
    // $10180
    if !dec_w(m, 0x784E) {
        let v = m.srb(0x1511E);
        r.db(0, v);
        let v = (r.d[0] as u8) & 0xF;
        r.db(0, v);
        if v != 0 {
            return;
        }
    }
    // $10194
    m.sww(0x784E, 0);
    inc_w(m, 0x7856);
}

/// $101A6
fn cmd_101a6(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0xE2FE);
    let v = (r.d[0] as u16) & 0xFF00;
    r.dw(0, v);
    if v == 0 || v == 0x500 {
        call_sub(m, r, 0xFFBE);
    }
}

/// $101BC
fn cmd_101bc(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x7890) == 0 {
        let v = m.srb(0x1511E);
        r.db(0, v);
        let v = (r.d[0] as u8) & 7;
        r.db(0, v);
        if v == 0 {
            d0_from_a0(m, r);
            r.d[1] = 0xFFFF_FFFF;
            call_sub(m, r, 0x150EE);
        }
    }
    call_sub(m, r, 0xFFB6);
}

/// $101DC
fn cmd_101dc(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x7856) == 0 {
        d0_from_a0(m, r);
        call_sub(m, r, 0x150F4);
        m.swb(0x9717, 0xFF);
        inc_w(m, 0x7856);
        return;
    }
    if m.srw(0x7856) == 1 {
        inc_w(m, 0x7856);
        return;
    }
    if m.srw(0x7856) == 2 {
        d0_from_a0(m, r);
        call_sub(m, r, 0x13FAA);
        if m.srb(0x7891) != 0 {
            m.swb(0x78C7, 1);
            inc_w(m, 0x7856);
            return;
        }
    } else {
        // $10228
        d0_from_a0(m, r);
        call_sub(m, r, 0x13FC6);
    }
    // $10230
    m.sww(0x7856, 0);
    call_sub(m, r, 0xFFB6);
}

/// $10238: jump table at $10246 on ($7856).
fn cmd_10238(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7856);
    r.dw(0, v);
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
    let off = m.srw(0x10246u32.wrapping_add(sx(r.d[0])));
    r.dw(0, off);
    let target = 0x10246u32.wrapping_add(sx(r.d[0]));
    match target {
        0x1024E => {
            d0_from_a0(m, r);
            call_sub(m, r, 0xE30A);
            inc_w(m, 0x7856); // $10278
        }
        0x10258 => {
            call_sub(m, r, 0xE2FE);
            if r.d[0] as u16 != 0x100 {
                return;
            }
            m.swl(0x787A, 0);
            m.sww(0x7856, 0); // $10270
            call_sub(m, r, 0xFFB6);
        }
        0x1026C => inc_w(m, 0x7856), // bra $10278
        0x10270 => {
            m.sww(0x7856, 0);
            call_sub(m, r, 0xFFB6);
        }
        n => panic!("$10238 state at ${:x}", n),
    }
}

/// $1027E
fn cmd_1027e(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x7856) != 0 {
        m.sww(0x7856, 0);
        call_sub(m, r, 0xFFBE);
        return;
    }
    let v = m.srb(0x788B);
    r.db(0, v);
    r.db(0, (r.d[0] as u8) & 0x7F);
    let v = m.srb(0x788A);
    r.db(1, v);
    r.db(1, (r.d[1] as u8) & 1);
    let v = (r.d[0] as u8) | (r.d[1] as u8);
    r.db(0, v);
    if v == 0 {
        call_sub(m, r, 0xF560);
    } else {
        inc_w(m, 0x7856);
        call_sub(m, r, 0xF5E8);
    }
}

/// $102AC
fn cmd_102ac(m: &mut Machine, r: &mut Regs) {
    inc_w(m, 0x9B42);
    d0_from_a0(m, r);
    if r.d[0] as u16 != m.srw(0x9B42) {
        return;
    }
    m.sww(0x9B42, 0);
    call_sub(m, r, 0xFFB6);
}

/// $102C8
fn cmd_102c8(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x7856) == 0 {
        inc_w(m, 0x7856);
        call_sub(m, r, 0xE31A);
        return;
    }
    if m.srw(0x7856) != 2 {
        let a0 = r.a[0];
        call_sub(m, r, 0xE2FE);
        r.a[0] = a0;
        if r.n {
            return;
        }
        let v = (r.d[0] as u16) & 0xFF00;
        r.dw(0, v);
        if v != 0 && v != 0x500 {
            return;
        }
        inc_w(m, 0x7856);
        r.a[1] = m.srl(r.a[0]);
        r.a[0] = r.a[0].wrapping_add(4);
        let v = m.srw(r.a[0]);
        r.a[0] = r.a[0].wrapping_add(2);
        r.dw(1, v);
        call_sub(m, r, 0xD7EA);
        return;
    }
    // $10304
    r.a[6] = 0xA400;
    r.dw(0, 2);
    call_sub(m, r, 0xD4C0);
    if r.c {
        return;
    }
    call_sub(m, r, 0xE2FE);
    if r.n {
        return;
    }
    let v = (r.d[0] as u8) & 0xD;
    r.db(0, v);
    if v != 0 {
        return;
    }
    m.sww(0x787E, 0);
    m.sww(0x7856, 0);
    call_sub(m, r, 0xFFA6);
}

/// $10330
fn cmd_10330(m: &mut Machine, r: &mut Regs) {
    d0_from_a0(m, r);
    call_sub(m, r, 0xF68E);
    call_sub(m, r, 0xFFB6);
}

/// $1033C
fn cmd_1033c(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x7856) == 0 {
        m.sww(0x784E, 0xA8C);
        inc_w(m, 0x7856);
    }
    if !dec_w(m, 0x784E) && m.srb(0x980E) != 0 {
        return;
    }
    m.sww(0x784E, 0);
    m.sww(0x7856, 0);
    call_sub(m, r, 0xFFBE);
}

/// $10368
fn cmd_10368(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0xFFBE);
}

/// $1036C
fn cmd_1036c(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x7886) != 0 {
        return;
    }
    call_sub(m, r, 0x1449A);
    call_sub(m, r, 0xFFAE);
}

/// $1037C
fn cmd_1037c(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x13D4E);
    call_sub(m, r, 0xFFBE);
}

/// $10386
fn cmd_10386(m: &mut Machine, r: &mut Regs) {
    m.swb(0x9717, 0xFF);
    call_sub(m, r, 0xFFBE);
}

/// $10392
fn cmd_10392(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x1208E);
    if m.srb(0x78AF) != 0 {
        return;
    }
    call_sub(m, r, 0xFFBE);
}

/// $103A2
fn cmd_103a2(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x7856) == 0 {
        m.sww(0x784E, 0x258);
        inc_w(m, 0x7856);
    }
    if !dec_w(m, 0x784E) && m.srb(0x980F) != 0 {
        return;
    }
    m.sww(0x784E, 0);
    m.sww(0x7856, 0);
    call_sub(m, r, 0xFFBE);
}

/// $103CE
fn cmd_103ce(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0xFFB6);
}

/// $103D2
fn cmd_103d2(m: &mut Machine, r: &mut Regs) {
    r.d[0] = m.srl(0x787A);
    let v = m.srw(r.a[0]);
    r.a[0] = r.a[0].wrapping_add(2);
    r.dw(2, v);
    r.d[2] = r.d[2].rotate_left(16);
    let v = m.srw(r.a[0]);
    r.a[0] = r.a[0].wrapping_add(2);
    r.dw(1, v);
    r.dw(1, (r.d[1] as u16) << 8);
    r.dw(2, r.d[1] as u16);
    r.d[2] <<= 8;
    let v = m.srw(r.a[0]);
    r.a[0] = r.a[0].wrapping_add(2);
    r.dw(1, v);
    r.dw(1, (r.d[1] as u16) << 8);
    r.dw(2, r.d[1] as u16);
    if r.d[0] < r.d[2] {
        return;
    }
    call_sub(m, r, 0xFFA6);
}

/// $103F2
fn cmd_103f2(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(r.a[0].wrapping_add(1));
    m.swb(0x7890, v);
    call_sub(m, r, 0xFFB6);
}

/// $104D6: common end of the $103FC command.
fn end_103fc(m: &mut Machine, r: &mut Regs) {
    m.sww(0x7856, 0);
    call_sub(m, r, 0xFFB6);
}

/// $103FC: with $CDAC clear, writes to backup RAM through BIOS $5F16; otherwise the $B65xx path.
fn cmd_103fc(m: &mut Machine, r: &mut Regs) {
    if m.srb(0xCDAC) != 0 {
        cmd_104de(m, r);
        return;
    }
    if m.srw(0x7856) == 0 {
        let v = m.srb(0x9C00);
        m.swb(0x9C01, v);
        let v = m.srb(0x9C00);
        r.db(0, v);
        r.d[1] = 1;
        set_ccr(r, 4);
        let v = abcd(r, r.d[1] as u8, r.d[0] as u8);
        r.db(0, v);
        if r.c {
            r.db(0, 0x99);
        }
        m.swb(0x9C00, r.d[0] as u8);
        let v = m.srb(r.a[0].wrapping_add(1));
        r.db(0, v);
        r.db(0, (r.d[0] as u8).wrapping_sub(1));
        // btst dn on memory: the bit number is taken modulo 8.
        if !m.stst(0x78B6, (r.d[0] & 7) as u8) {
            r.a[1] = 0xCDA0;
            r.dw(0, 1);
            bios_brm(m, r);
            if (r.d[0] as u16) < 0xE {
                fail_105a0(m, r);
                return;
            }
        }
        // $10452
        m.sww(0x784E, 8);
        inc_w(m, 0x7856);
        return;
    }
    // $1045E
    let a0 = r.a[0];
    r.a[0] = 0xCDB0;
    r.a[1] = 0xCDA0;
    r.dw(0, 0);
    bios_brm(m, r);
    r.a[0] = a0;
    if r.c {
        end_103fc(m, r);
        return;
    }
    let v = m.srb(r.a[0].wrapping_add(1));
    r.db(2, v);
    r.db(2, (r.d[2] as u8).wrapping_add(0x30));
    r.a[0] = 0x10592;
    m.swb(r.a[0].wrapping_add(0xA), r.d[2] as u8);
    r.a[1] = 0x9C00;
    r.dw(0, 4);
    r.d[1] = 0;
    bios_brm(m, r);
    if r.c {
        // $105B4
        if !dec_w(m, 0x784E) {
            return;
        }
        fail_105bc(m, r);
        return;
    }
    r.a[0] = 0x10592;
    r.a[1] = 0x9C00;
    r.dw(0, 8);
    bios_brm(m, r);
    if r.c {
        fail_105bc(m, r);
        return;
    }
    r.a[3] = 0x79E2;
    r.db(2, (r.d[2] as u8).wrapping_sub(0x31));
    r.dw(2, (r.d[2] as u16) & 0xFF);
    m.sset(0x78B6, (r.d[2] & 7) as u8);
    r.dw(2, (r.d[2] as u16).wrapping_add(r.d[2] as u16));
    m.sww(r.a[3].wrapping_add(sx(r.d[2])), 1);
    m.sww(0x79E0, 0);
    end_103fc(m, r);
}

/// $104DE: the other half of the $103FC command, with the data handed over through $B65xx.
fn cmd_104de(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x7856) == 0 {
        r.d[0] = 0;
        let v = m.srb(r.a[0].wrapping_add(1));
        r.db(0, v);
        m.swb(0xB6511, v);
        r.a[0] = 0x9C00;
        r.a[1] = 0xB6540;
        r.dw(0, 0x6F);
        loop {
            let v = m.srl(r.a[0]);
            m.swl(r.a[1], v);
            r.a[0] = r.a[0].wrapping_add(4);
            r.a[1] = r.a[1].wrapping_add(4);
            if !r.dbf(0) {
                break;
            }
        }
        let v = m.srw(0x79E2);
        m.sww(0xB6508, v);
        let v = m.srw(0x79E4);
        m.sww(0xB650A, v);
        let v = m.srw(0x79E6);
        m.sww(0xB650C, v);
        let v = m.srw(0x79E8);
        m.sww(0xB650E, v);
        let v = m.srb(0x78B6);
        m.swb(0xB6510, v);
        m.sww(0xB6516, 1);
        inc_w(m, 0x7856);
        return;
    }
    // $1053C
    if m.srw(0xB6516) != 0xFF {
        return;
    }
    if m.srw(0xB653A) == 0 {
        let v = m.srw(0xB6508);
        m.sww(0x79E2, v);
        let v = m.srw(0xB650A);
        m.sww(0x79E4, v);
        let v = m.srw(0xB650C);
        m.sww(0x79E6, v);
        let v = m.srw(0xB650E);
        m.sww(0x79E8, v);
        let v = m.srb(0xB6510);
        m.swb(0x78B6, v);
    } else {
        // $1057C
        let v = m.srw(0xB653A);
        m.sww(0x79E0, v);
        let v = m.srb(0x9C01);
        m.swb(0x9C00, v);
    }
    end_103fc(m, r);
}

/// $105A0
fn fail_105a0(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(0x9C01);
    m.swb(0x9C00, v);
    m.sww(0x79E0, 1);
    end_103fc(m, r);
}

/// $105BC
fn fail_105bc(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(0x9C01);
    m.swb(0x9C00, v);
    m.sww(0x79E0, 0xFF);
    end_103fc(m, r);
}

/// $105D0: nothing in the program jumps here. Ends in `bra.b` to itself.
pub fn hang_105d0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("hang_105d0", super::cycles::HANG_105D0);
    hang_105d0_own(m, r);
    m.sub_leave("hang_105d0", caller);
}

fn hang_105d0_own(m: &mut Machine, _r: &mut Regs) {
    let v = m.srb(0x9C01);
    m.swb(0x9C00, v);
    loop {
        m.sub_delay(40);
    }
}

/// $105DC
fn cmd_105dc(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x13150);
    if r.z {
        return;
    }
    call_sub(m, r, 0xFFBE);
}

/// $105E8
fn cmd_105e8(m: &mut Machine, r: &mut Regs) {
    d0_from_a0(m, r);
    call_sub(m, r, 0xF68E);
    call_sub(m, r, 0xF7F0);
    call_sub(m, r, 0x1507A);
    call_sub(m, r, 0xFFB6);
}

/// $105FE
fn cmd_105fe(m: &mut Machine, r: &mut Regs) {
    if !m.stst(0x7981, 7) {
        return;
    }
    call_sub(m, r, 0xFFBE);
}

/// $1060C
fn cmd_1060c(m: &mut Machine, r: &mut Regs) {
    r.a[1] = m.srl(r.a[0]);
    call_sub(m, r, 0xE41A);
    call_sub(m, r, 0xFFAE);
}

/// $10618
fn cmd_10618(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0xBEC00;
    r.dw(1, 0xC7);
    r.d[0] = 0;
    loop {
        m.swl(r.a[0], r.d[0]);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(1) {
            break;
        }
    }
    call_sub(m, r, 0xFFBE);
}

/// $1062E: state machine on ($9820), jump table at $1063E. Nothing in the program refers to it.
pub fn routine_1062e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("routine_1062e", super::cycles::ROUTINE_1062E);
    routine_1062e_own(m, r);
    m.sub_leave("routine_1062e", caller);
}

fn routine_1062e_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x9820);
    r.dw(0, v);
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
    let off = m.srw(0x1063Eu32.wrapping_add(sx(r.d[0])));
    r.dw(0, off);
    let target = 0x1063Eu32.wrapping_add(sx(r.d[0]));
    match target {
        // $10644
        0x10644 => {
            let v = m.srb(0x7980);
            r.db(0, v);
            r.db(0, (r.d[0] as u8) & 0x70);
            if r.d[0] as u8 != 0x70 {
                m.swb(0x9822, 0);
                return;
            }
            let v = m.srb(0x9822);
            if v < 0x5A {
                let v = m.srb(0x9822).wrapping_add(1);
                m.swb(0x9822, v);
                r.d[0] = 0;
                return;
            }
            call_sub(m, r, 0x13D4E);
            m.sww(0x7A00, 0);
            m.swb(0x9822, 0);
            inc_w(m, 0x9820);
        }
        // $10684
        0x10684 => {
            r.d[0] = 0xF;
            call_sub(m, r, 0xF3F8);
            r.a[1] = 0x9E00;
            r.a[0] = 0x106CC;
            r.d[7] = 4;
            loop {
                let v = m.srb(r.a[0]);
                r.a[0] = r.a[0].wrapping_add(1);
                m.swb(r.a[1], v);
                r.a[1] = r.a[1].wrapping_add(1);
                if !r.dbf(7) {
                    break;
                }
            }
            r.a[5] = 0x106D2;
            r.d[6] = 4;
            loop {
                r.a[0] = m.srl(r.a[5]);
                r.a[5] = r.a[5].wrapping_add(4);
                hex_byte(m, r);
                hex_byte(m, r);
                m.swb(r.a[1], 0x20);
                r.a[1] = r.a[1].wrapping_add(1);
                if !r.dbf(6) {
                    break;
                }
            }
            m.swb(r.a[1], 0xFF);
            r.a[1] = r.a[1].wrapping_add(1);
            r.a[0] = 0x9E00;
            call_sub(m, r, 0x13DD0);
            inc_w(m, 0x9820);
        }
        // $106E6
        0x106E6 => {
            if m.stst(0x7981, 7) {
                clear_list(m, r);
                m.sww(0x9820, 0);
            }
            r.d[0] = 0xFFFF_FFFF;
        }
        n => panic!("$1062E state at ${:x}", n),
    }
}

/// $106FC: the byte at (A0)+ as two hex characters at (A1)+.
fn hex_byte(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(r.a[0]);
    r.a[0] = r.a[0].wrapping_add(1);
    r.db(0, v);
    r.db(1, v);
    r.db(0, (r.d[0] as u8) >> 4);
    r.db(1, (r.d[1] as u8) & 0xF);
    hex_digit(m, r);
    r.db(0, r.d[1] as u8);
    hex_digit(m, r);
}

/// $1070A
fn hex_digit(m: &mut Machine, r: &mut Regs) {
    let d0 = r.d[0] as u8;
    if d0 < 0xA {
        r.db(0, d0.wrapping_add(0x30));
    } else {
        r.db(0, d0.wrapping_add(0x37));
    }
    m.swb(r.a[1], r.d[0] as u8);
    r.a[1] = r.a[1].wrapping_add(1);
}

// Lists of words: byte 0 of the list at A0 is its capacity, byte 1 the count, the words start at 2.

/// $1071E: appends D7.w; a full list first loses its first word.
pub fn list_push_drop(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("list_push_drop", super::cycles::LIST_PUSH_DROP);
    list_push_drop_own(m, r);
    m.sub_leave("list_push_drop", caller);
}

fn list_push_drop_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(r.a[0].wrapping_add(1));
    r.db(0, v);
    if (r.d[0] as u8) >= m.srb(r.a[0]) {
        r.d[0] = 0;
        list_remove(m, r);
    }
    list_append(m, r);
}

/// $10732: as $10806 with the same comparison.
pub fn list_push_10732(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("list_push_10732", super::cycles::LIST_PUSH_10732);
    list_push_10732_own(m, r);
    m.sub_leave("list_push_10732", caller);
}

fn list_push_10732_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(r.a[0].wrapping_add(1));
    r.db(0, v);
    if (r.d[0] as u8) >= m.srb(r.a[0]) {
        moveq(r, 1, 0);
        return;
    }
    list_append(m, r);
}

/// $10742
fn list_append(m: &mut Machine, r: &mut Regs) {
    let a = r.a[0].wrapping_add(1);
    let v = m.srb(a);
    r.db(0, v);
    let v = m.srb(a).wrapping_add(1);
    m.swb(a, v);
    list_store(m, r);
}

/// $1074E: removes the word with index D0.b.
fn list_remove(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(r.a[0].wrapping_add(1));
    r.db(2, v);
    r.db(2, (r.d[2] as u8).wrapping_sub(1));
    if r.d[0] as u8 != r.d[2] as u8 {
        r.d[1] = 0;
        r.db(6, r.d[0] as u8);
        loop {
            r.db(1, r.d[6] as u8);
            r.dw(1, (r.d[1] as u16).wrapping_add(r.d[1] as u16));
            let i = sx(r.d[1]);
            let v = m.srw(r.a[0].wrapping_add(4).wrapping_add(i));
            m.sww(r.a[0].wrapping_add(2).wrapping_add(i), v);
            r.db(6, (r.d[6] as u8).wrapping_add(1));
            let v = m.srb(r.a[0].wrapping_add(1));
            r.db(2, v);
            r.db(2, (r.d[2] as u8).wrapping_sub(1));
            if r.d[6] as u8 == r.d[2] as u8 {
                break;
            }
        }
    }
    let a = r.a[0].wrapping_add(1);
    let v = m.srb(a).wrapping_sub(1);
    m.swb(a, v);
}

/// $10778: drops the last word if there is one.
pub fn list_pop_10778(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("list_pop_10778", super::cycles::LIST_POP_10778);
    list_pop_10778_own(m, r);
    m.sub_leave("list_pop_10778", caller);
}

fn list_pop_10778_own(m: &mut Machine, r: &mut Regs) {
    let a = r.a[0].wrapping_add(1);
    let v = m.srb(a);
    if v == 0 {
        r.n = false;
        r.z = true;
        r.v = false;
        r.c = false;
        return;
    }
    let v = m.srb(a).wrapping_sub(1);
    m.swb(a, v);
    moveq(r, 1, -1);
}

/// $10788: searches for the word D7.w from the start. Found: D1 = -1, Z clear. D0 = index reached.
pub fn list_find_w(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("list_find_w", super::cycles::LIST_FIND_W);
    list_find_w_own(m, r);
    m.sub_leave("list_find_w", caller);
}

fn list_find_w_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(r.a[0].wrapping_add(1));
    r.db(6, v);
    if v != 0 {
        r.d[0] = 0;
        loop {
            r.dw(1, r.d[0] as u16);
            r.dw(1, (r.d[1] as u16).wrapping_add(r.d[1] as u16));
            let w = m.srw(r.a[0].wrapping_add(2).wrapping_add(sx(r.d[1])));
            if r.d[7] as u16 == w {
                moveq(r, 1, -1);
                return;
            }
            r.db(0, (r.d[0] as u8).wrapping_add(1));
            if r.d[0] as u8 == r.d[6] as u8 {
                break;
            }
        }
    }
    // $107A0: Z is set on both ways here.
    r.n = false;
    r.z = true;
    r.v = false;
    r.c = false;
}

/// $107A6: searches backwards, comparing D7.b with the high bytes of the words. Nothing in the program calls it.
pub fn list_find_b(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("list_find_b", super::cycles::LIST_FIND_B);
    list_find_b_own(m, r);
    m.sub_leave("list_find_b", caller);
}

fn list_find_b_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    let v = m.srb(r.a[0].wrapping_add(1));
    r.db(0, v);
    if v != 0 {
        loop {
            r.dw(0, (r.d[0] as u16).wrapping_sub(1));
            r.dw(1, r.d[0] as u16);
            r.dw(1, (r.d[1] as u16).wrapping_add(r.d[1] as u16));
            let b = m.srb(r.a[0].wrapping_add(2).wrapping_add(sx(r.d[1])));
            if r.d[7] as u8 == b {
                moveq(r, 1, -1);
                return;
            }
            if r.d[0] as u8 == 0 {
                break;
            }
        }
    }
    // $107BE: Z is set on both ways here.
    r.n = false;
    r.z = true;
    r.v = false;
    r.c = false;
}

/// $107C4: stores D7.w at index D0.b if it is below the count. Z set if not.
fn list_store(m: &mut Machine, r: &mut Regs) {
    if (r.d[0] as u8) >= m.srb(r.a[0].wrapping_add(1)) {
        moveq(r, 0, 0);
        return;
    }
    r.d[1] = 0;
    r.db(1, r.d[0] as u8);
    r.dw(1, (r.d[1] as u16).wrapping_add(r.d[1] as u16));
    m.sww(r.a[0].wrapping_add(2).wrapping_add(sx(r.d[1])), r.d[7] as u16);
    moveq(r, 1, -1);
}

/// $107DC: D7.w = word at index D0.b if it is below the count. Z set if not.
pub fn list_get(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("list_get", super::cycles::LIST_GET);
    list_get_own(m, r);
    m.sub_leave("list_get", caller);
}

fn list_get_own(m: &mut Machine, r: &mut Regs) {
    if (r.d[0] as u8) >= m.srb(r.a[0].wrapping_add(1)) {
        moveq(r, 1, 0);
        return;
    }
    r.d[1] = 0;
    r.db(1, r.d[0] as u8);
    r.dw(1, (r.d[1] as u16).wrapping_add(r.d[1] as u16));
    let v = m.srw(r.a[0].wrapping_add(2).wrapping_add(sx(r.d[1])));
    r.dw(7, v);
    moveq(r, 1, -1);
}

/// $107F4: as $107DC with the index D0.b = count - D0.b.
pub fn list_get_from_end(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("list_get_from_end", super::cycles::LIST_GET_FROM_END);
    list_get_from_end_own(m, r);
    m.sub_leave("list_get_from_end", caller);
}

fn list_get_from_end_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(r.a[0].wrapping_add(1));
    r.db(1, v);
    r.db(0, (r.d[0] as u8).wrapping_sub(r.d[1] as u8));
    r.db(0, (r.d[0] as u8).wrapping_neg());
    list_get(m, r);
}

/// $107FE: as $107DC for the last word.
pub fn list_get_last(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("list_get_last", super::cycles::LIST_GET_LAST);
    list_get_last_own(m, r);
    m.sub_leave("list_get_last", caller);
}

fn list_get_last_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(r.a[0].wrapping_add(1));
    r.db(0, v);
    r.db(0, (r.d[0] as u8).wrapping_sub(1));
    list_get(m, r);
}

/// $10806: appends D7.w if the count is below the capacity. Z set if not.
pub fn list_push(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("list_push", super::cycles::LIST_PUSH);
    list_push_own(m, r);
    m.sub_leave("list_push", caller);
}

fn list_push_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(r.a[0].wrapping_add(1));
    r.db(0, v);
    if (r.d[0] as u8) >= m.srb(r.a[0]) {
        moveq(r, 1, 0);
        return;
    }
    list_append(m, r);
}

/// $10816: pops the last word to D7.w. Z set if the list was empty.
pub fn list_pop(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("list_pop", super::cycles::LIST_POP);
    list_pop_own(m, r);
    m.sub_leave("list_pop", caller);
}

fn list_pop_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(r.a[0].wrapping_add(1)) == 0 {
        moveq(r, 1, 0);
        return;
    }
    list_get_last(m, r);
    let a = r.a[0].wrapping_add(1);
    let v = m.srb(a).wrapping_sub(1);
    m.swb(a, v);
    moveq(r, 1, -1);
}

/// $1082C: lowers the count to D0.b if it is above it. Z set if not.
pub fn list_truncate(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("list_truncate", super::cycles::LIST_TRUNCATE);
    list_truncate_own(m, r);
    m.sub_leave("list_truncate", caller);
}

fn list_truncate_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(r.a[0].wrapping_add(1));
    r.db(1, v);
    if (r.d[1] as u8) <= (r.d[0] as u8) {
        moveq(r, 1, 0);
        return;
    }
    m.swb(r.a[0].wrapping_add(1), r.d[0] as u8);
    moveq(r, 1, -1);
}

/// $10840: count = 0.
pub fn list_clear(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("list_clear", super::cycles::LIST_CLEAR);
    list_clear_own(m, r);
    m.sub_leave("list_clear", caller);
}

fn list_clear_own(m: &mut Machine, r: &mut Regs) {
    m.swb(r.a[0].wrapping_add(1), 0);
}

/// $10846
pub fn routine_10846(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("routine_10846", super::cycles::ROUTINE_10846);
    routine_10846_own(m, r);
    m.sub_leave("routine_10846", caller);
}

fn routine_10846_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(0x9893);
    r.db(0, v);
    if r.d[0] as u8 != 0 {
        return;
    }
    let v = m.srb(0x7990);
    r.db(0, v);
    if m.stst(0x7990, 4) {
        routine_108c2(m, r);
        return;
    }
    routine_1086e(m, r);
    m.swb(0x9717, 0);
    m.swb(0x7A25, 0);
}

/// $1086E: ($96D0) and ($96D4) to the indexes $96D9, $96DA, and the table byte they select to $96DC.
fn routine_1086e(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x96D0);
    r.dw(0, v);
    r.dw(0, (r.d[0] as u16).wrapping_add(0x48));
    r.dw(0, (r.d[0] as u16) >> 2);
    m.swb(0x96D9, r.d[0] as u8);
    let v = m.srw(0x96D4);
    r.dw(0, v);
    r.dw(0, (r.d[0] as u16).wrapping_add(0x28));
    r.dw(0, (r.d[0] as u16) >> 2);
    m.swb(0x96DA, r.d[0] as u8);
    lookup_1089c(m, r);
    m.sww(0x96DC, r.d[0] as u16);
}

/// $1089C: D0 = byte of the table at $109E8 ($24 per row), A0 its address.
fn lookup_1089c(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    r.d[1] = r.d[0];
    let v = m.srb(0x96DA);
    r.db(0, v);
    r.d[0] = (r.d[0] as u16 as u32).wrapping_mul(0x24);
    r.a[0] = 0x109E8;
    let v = m.srb(0x96D9);
    r.db(1, v);
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[1] as u16));
    r.a[0] = r.a[0].wrapping_add(sx(r.d[0]));
    r.d[0] = 0;
    let v = m.srb(r.a[0]);
    r.db(0, v);
}

/// $108C2
fn routine_108c2(m: &mut Machine, r: &mut Regs) {
    m.swb(0x96D8, r.d[0] as u8);
    m.swb(0x9717, 0xFF);
    m.swb(0x7A25, 3);
    if m.stst(0x96D8, 0) {
        // $1091A
        r.d[0] = m.srl(0x96D4).wrapping_sub(0x200);
        range_10962(r);
        if !r.c {
            m.swl(0x96D4, r.d[0]);
        }
    }
    if m.stst(0x96D8, 1) {
        // $10908
        r.d[0] = m.srl(0x96D4).wrapping_add(0x200);
        range_10962(r);
        if !r.c {
            m.swl(0x96D4, r.d[0]);
        }
    }
    if m.stst(0x96D8, 3) {
        // $1093E
        r.d[0] = m.srl(0x96D0).wrapping_add(0x200);
        range_10950(r);
        if !r.c {
            m.swl(0x96D0, r.d[0]);
        }
    }
    if m.stst(0x96D8, 2) {
        // $1092C
        r.d[0] = m.srl(0x96D0).wrapping_sub(0x200);
        range_10950(r);
        if !r.c {
            m.swl(0x96D0, r.d[0]);
        }
    }
}

/// $10950: C set if D0.l is in $450000..$FFB90000 (unsigned).
fn range_10950(r: &mut Regs) {
    r.c = r.d[0] < 0xFFB9_0000 && r.d[0] >= 0x45_0000;
}

/// $10962: C set if D0.l is in $250000..$FFD90000 (unsigned).
fn range_10962(r: &mut Regs) {
    r.c = r.d[0] < 0xFFD9_0000 && r.d[0] >= 0x25_0000;
}

/// $10990
pub fn routine_10990(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("routine_10990", super::cycles::ROUTINE_10990);
    routine_10990_own(m, r);
    m.sub_leave("routine_10990", caller);
}

fn routine_10990_own(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x79FE) != 1 {
        return;
    }
    let v = m.srw(0x96D0);
    m.sww(0x7810, v);
    let v = m.srw(0x96D4);
    m.sww(0x7820, v);
    call_sub(m, r, 0xFD96);
    // btst on a data register works on the long, so this is bit 15.
    if r.d[0] & 0x8000 != 0 {
        inc_w(m, 0x7810);
    }
    let v = m.srw(0x7820).wrapping_sub(0x28);
    m.sww(0x7820, v);
    call_sub(m, r, 0xFD96);
    if r.d[0] & 0x8000 != 0 {
        inc_w(m, 0x7820);
    }
    r.d[0] = 1;
    call_sub(m, r, 0xF3F8);
    let v = m.srw(0x7810);
    m.sww(0x8F18, v);
    let v = m.srw(0x7820);
    m.sww(0x8F1C, v);
}

pub const TABLE: &[Native] = &[
    Native { pc: 0xFFC4, name: "list_step", f: list_step, flags: 0, blocking: false },
    Native { pc: 0x1002A, name: "clear_list", f: clear_list, flags: 0, blocking: false },
    Native { pc: 0x105D0, name: "hang_105d0", f: hang_105d0, flags: 0, blocking: true },
    Native { pc: 0x1062E, name: "routine_1062e", f: routine_1062e, flags: 0, blocking: false },
    Native { pc: 0x1071E, name: "list_push_drop", f: list_push_drop, flags: N | Z, blocking: false },
    Native { pc: 0x10732, name: "list_push_10732", f: list_push_10732, flags: N | Z, blocking: false },
    Native { pc: 0x10778, name: "list_pop_10778", f: list_pop_10778, flags: N | Z, blocking: false },
    Native { pc: 0x10788, name: "list_find_w", f: list_find_w, flags: N | Z, blocking: false },
    Native { pc: 0x107A6, name: "list_find_b", f: list_find_b, flags: N | Z, blocking: false },
    Native { pc: 0x107DC, name: "list_get", f: list_get, flags: N | Z, blocking: false },
    Native { pc: 0x107F4, name: "list_get_from_end", f: list_get_from_end, flags: N | Z, blocking: false },
    Native { pc: 0x107FE, name: "list_get_last", f: list_get_last, flags: N | Z, blocking: false },
    Native { pc: 0x10806, name: "list_push", f: list_push, flags: N | Z, blocking: false },
    Native { pc: 0x10816, name: "list_pop", f: list_pop, flags: N | Z, blocking: false },
    Native { pc: 0x1082C, name: "list_truncate", f: list_truncate, flags: N | Z, blocking: false },
    Native { pc: 0x10840, name: "list_clear", f: list_clear, flags: 0, blocking: false },
    Native { pc: 0x10846, name: "routine_10846", f: routine_10846, flags: 0, blocking: false },
    Native { pc: 0x10990, name: "routine_10990", f: routine_10990, flags: 0, blocking: false },
];
