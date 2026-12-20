//! Sub CPU code overlays DATA_D0, DATA_D1, DATA_D2 and DATA_Y16. All four load at $28000, one at a time; +8 of
//! each file holds the entry called by `jsr (a0)` from SUBCODE ($E16E, $E298, $14AE2). The rest of each file is data, read
//! through the bus, and some of it is variables the code writes.
//!
//! D0, D1 and Y16 are tables of timed events: 6 bytes per row, word offset of a handler from the table base, then a
//! long compared with $787A. D2 is a `match` on the 68k addresses of its jump tables.
//!
//! `move.w d0,-(a7)` ... `move.w (a7)+,d0` around a call is a local here (`play`). Nothing else uses the stack.

use super::{bios_brm, call_sub, Native, S};
use crate::cpu::Regs;
use crate::hw::Machine;

/// `d0.w` / `d1.w` as an index.
#[inline]
fn sx(v: u32) -> u32 {
    v as u16 as i16 as i32 as u32
}

/// `addq.w #n,a`
fn addw(m: &mut Machine, a: u32, n: u16) {
    let v = m.srw(a);
    m.sww(a, v.wrapping_add(n));
}

/// `subq.w #1,a`; returns the result.
fn decw(m: &mut Machine, a: u32) -> u16 {
    let v = m.srw(a).wrapping_sub(1);
    m.sww(a, v);
    v
}

/// `andi.b #v,a`
fn andb(m: &mut Machine, a: u32, v: u8) {
    let x = m.srb(a);
    m.swb(a, x & v);
}

/// `move.b a,d0` / `andi.b #v,d0`; returns the result.
fn input(m: &mut Machine, r: &mut Regs, a: u32, v: u8) -> u8 {
    let x = m.srb(a);
    r.db(0, x & v);
    x & v
}

/// `lea x(pc),a1` / `jmp $D434`
fn d434(m: &mut Machine, r: &mut Regs, a1: u32) {
    r.a[1] = a1;
    call_sub(m, r, 0xD434);
}

/// `move.w d0,-(a7)` / `jsr $D46A` / `move.w (a7)+,d0` / `jmp $D464`: $2AA22 in D0, $29412 in D1, $292C8 in Y16.
fn play(m: &mut Machine, r: &mut Regs) {
    let saved = r.d[0] as u16;
    call_sub(m, r, 0xD46A);
    r.dw(0, saved);
    call_sub(m, r, 0xD464);
}

/// `moveq #n,d0` / $2AA22
fn play_n(m: &mut Machine, r: &mut Regs, n: u32) {
    r.d[0] = n;
    play(m, r);
}

/// `moveq #n,d0` / `jmp $D452`
fn d452_n(m: &mut Machine, r: &mut Regs, n: u32) {
    r.d[0] = n;
    call_sub(m, r, 0xD452);
}

/// `move.w $7896.w,d0` was negative: $2A92C in D0, $29346 in D1, $291A4 in Y16, which differ only in the value of D0.
fn start_or_wait(m: &mut Machine, r: &mut Regs, n: u16) {
    if m.srw(0x7898) == 0 {
        addw(m, 0x7898, 1);
        r.dw(0, n);
        call_sub(m, r, 0xD476);
    } else {
        call_sub(m, r, 0xD470);
        if r.d[0] as u16 == 0x100 {
            m.swl(0x787A, 0);
            m.sww(0x7898, 0);
            m.sww(0x7896, 0);
        }
    }
}

/// D0.w = row number. Row number times 6, reads the long of that row, and `bls` on `cmp.l $787A.w,d1`.
fn row_due(m: &mut Machine, r: &mut Regs, table: u32) -> bool {
    let w = (r.d[0] as u16).wrapping_add(r.d[0] as u16);
    r.dw(0, w);
    r.dw(1, w);
    let w = w.wrapping_add(w);
    r.dw(0, w);
    let w = w.wrapping_add(r.d[1] as u16);
    r.dw(0, w);
    r.d[1] = m.srl(table.wrapping_add(2).wrapping_add(sx(r.d[0])));
    let t = m.srl(0x787A);
    r.d[1] <= t
}

/// `addq.w #1,$7896.w`, the handler's offset goes to D0.w; returns the address of the handler.
fn row_handler(m: &mut Machine, r: &mut Regs, table: u32) -> u32 {
    addw(m, 0x7896, 1);
    let off = m.srw(table.wrapping_add(sx(r.d[0])));
    r.dw(0, off);
    table.wrapping_add(sx(r.d[0]))
}

/// $2AA06 in D0, $293CE in D1.
fn event_skip(m: &mut Machine) {
    m.sww(0x7846, 0xFFFF);
    m.sww(0x7896, 0);
}

/// $2AA12 in D0, $293DA in D1.
fn event_last(m: &mut Machine, r: &mut Regs) {
    m.sww(0x7846, 1);
    m.sww(0x7896, 0);
    call_sub(m, r, 0xD46A);
}

// ---------------------------------------------------------------- DATA_D0

const D0_TABLE: u32 = 0x2A85A;

/// $2A828: entry of DATA_D0.
pub fn d0_entry(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d0_entry", super::cycles::D0_ENTRY);
    d0_entry_own(m, r);
    m.sub_leave("d0_entry", caller);
}

fn d0_entry_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7896);
    r.dw(0, v);
    if v & 0x8000 != 0 {
        return start_or_wait(m, r, 5);
    }
    if !row_due(m, r, D0_TABLE) {
        if m.stst(0x7981, 7) {
            event_skip(m);
        }
        return;
    }
    let h = row_handler(m, r, D0_TABLE);
    match h {
        0x2A95C => {
            m.sset(0xFF800F, 4);
        }
        0x2A966 => {
            r.dw(0, 4);
            call_sub(m, r, 0xD476);
        }
        0x2A970 => {
            decw(m, 0x7896);
            call_sub(m, r, 0xD470);
            if r.d[0] as u16 == 0x100 {
                m.swl(0x787A, 0);
                m.sww(0x7898, 0);
                addw(m, 0x7896, 1);
            }
        }
        0x2A98E => play_n(m, r, 0),
        0x2A994 => play_n(m, r, 1),
        0x2A99A => play_n(m, r, 2),
        0x2A9A0 => {
            m.swb(0xB642D, 0xFF);
            play_n(m, r, 3);
        }
        0x2A9AE => {
            m.swb(0xB642D, 1);
            play_n(m, r, 4);
        }
        0x2A9BC => play_n(m, r, 5),
        0x2A9C2 => play_n(m, r, 6),
        0x2A9C8 => play_n(m, r, 7),
        0x2A9CE => play_n(m, r, 8),
        0x2A9D4 => play_n(m, r, 9),
        0x2A9DA => play_n(m, r, 0xA),
        0x2A9E0 => play_n(m, r, 0xB),
        0x2A9E6 => play_n(m, r, 0xC),
        0x2A9EC => play_n(m, r, 0xD),
        0x2A9F2 => play_n(m, r, 0xE),
        0x2A9F8 => play_n(m, r, 0xF),
        0x2A9FE => m.swb(0x7F25, 1),
        0x2AA12 => event_last(m, r),
        // No row of the file's table points at $2AA32 or $2AA6A.
        0x2AA32 => d434(m, r, 0x2AA3C),
        0x2AA40 => d434(m, r, 0x2AA4A),
        0x2AA4E => d434(m, r, 0x2AA58),
        0x2AA5C => d434(m, r, 0x2AA66),
        0x2AA6A => m.sww(0x7896, 0),
        a => panic!("DATA_D0 event handler ${:x}", a),
    }
}

// ---------------------------------------------------------------- DATA_D1

const D1_TABLE: u32 = 0x29298;

/// $29266: entry of DATA_D1.
pub fn d1_entry(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d1_entry", super::cycles::D1_ENTRY);
    d1_entry_own(m, r);
    m.sub_leave("d1_entry", caller);
}

fn d1_entry_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7896);
    r.dw(0, v);
    if v & 0x8000 != 0 {
        return start_or_wait(m, r, 3);
    }
    if !row_due(m, r, D1_TABLE) {
        if m.stst(0x7981, 7) {
            event_skip(m);
        }
        return;
    }
    let h = row_handler(m, r, D1_TABLE);
    match h {
        0x29376 => play_n(m, r, 0),
        0x2937C => play_n(m, r, 1),
        0x29382 => {
            play_n(m, r, 2);
            m.sww(0x8F1C, 0x110);
            d452_n(m, r, 1);
        }
        0x29398 => play_n(m, r, 3),
        0x2939E => play_n(m, r, 4),
        0x293A4 => play_n(m, r, 5),
        0x293AA => play_n(m, r, 6),
        0x293B0 => play_n(m, r, 7),
        0x293B6 => play_n(m, r, 8),
        0x293BC => play_n(m, r, 9),
        0x293C2 => play_n(m, r, 0xA),
        0x293C8 => play_n(m, r, 0xB),
        0x293DA => event_last(m, r),
        0x293EA => d452_n(m, r, 8),
        0x293F2 => d452_n(m, r, 9),
        0x293FA => d452_n(m, r, 0xA),
        0x29402 => d452_n(m, r, 0xB),
        0x2940A => d452_n(m, r, 0xC),
        0x29422 => d434(m, r, 0x2942C),
        0x29430 => d434(m, r, 0x2943A),
        a => panic!("DATA_D1 event handler ${:x}", a),
    }
}

// ---------------------------------------------------------------- DATA_Y16

const Y16_TABLE: u32 = 0x290FC;

/// $290D4: entry of DATA_Y16.
pub fn y16_entry(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("y16_entry", super::cycles::Y16_ENTRY);
    y16_entry_own(m, r);
    m.sub_leave("y16_entry", caller);
}

fn y16_entry_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7896);
    r.dw(0, v);
    if v & 0x8000 != 0 {
        return start_or_wait(m, r, 0x13);
    }
    if !row_due(m, r, Y16_TABLE) {
        return;
    }
    let h = row_handler(m, r, Y16_TABLE);
    match h {
        0x291D4 => play_n(m, r, 0),
        0x291DA => play_n(m, r, 1),
        0x291E0 => play_n(m, r, 2),
        0x291E6 => play_n(m, r, 3),
        0x291EC => play_n(m, r, 4),
        0x291F2 => play_n(m, r, 5),
        0x291F8 => play_n(m, r, 6),
        0x291FE => play_n(m, r, 7),
        0x29204 => play_n(m, r, 8),
        0x2920A => {
            call_sub(m, r, 0xD470);
            let v = r.d[0] as u16 & 0xFF00;
            r.dw(0, v);
            if v == 0 || v == 0x500 {
                m.sww(0x784E, 0x12C);
                if m.srb(0x9C00) != 0 {
                    m.sww(0x7896, 0x18);
                }
            } else {
                decw(m, 0x7896);
            }
        }
        0x2923A => {
            if decw(m, 0x784E) != 0 {
                decw(m, 0x7896);
            } else {
                m.sww(0x784E, 0x40);
                d434(m, r, 0x292E2); // $292D8
            }
        }
        0x29250 | 0x29280 => {
            if decw(m, 0x784E) != 0 {
                decw(m, 0x7896);
            }
        }
        0x2925C => {
            r.dw(0, 2);
            call_sub(m, r, 0xD476);
        }
        0x29266 => {
            call_sub(m, r, 0xD470);
            if r.d[0] as u16 == 0x100 {
                m.sww(0x784E, 0x18);
            } else {
                decw(m, 0x7896);
            }
        }
        0x2928C => {
            m.sww(0x784E, 0x12C);
            play_n(m, r, 9);
        }
        0x29298 => {
            if m.stst(0x7981, 7) {
                m.sww(0x784E, 0x40);
                d434(m, r, 0x292E2); // $292D8
            } else {
                decw(m, 0x7896);
            }
        }
        0x292AE => {
            if decw(m, 0x784E) != 0 {
                decw(m, 0x7896);
            }
        }
        0x292BC => {
            m.sww(0x7846, 1);
            m.sww(0x7896, 0);
        }
        // $292D8 has no row, it's reached from $2923A and $29298. No row points at $29302.
        0x292D8 => d434(m, r, 0x292E2),
        0x292E6 => d434(m, r, 0x292F0),
        0x292F4 => d434(m, r, 0x292FE),
        0x29302 => d434(m, r, 0x2930C),
        0x29310 => d434(m, r, 0x2931A),
        a => panic!("DATA_Y16 event handler ${:x}", a),
    }
}

// ---------------------------------------------------------------- DATA_D2

/// `move.w idx,d0` / `add.w d0,d0` / `move.w tbl(pc,d0.w),d0`; returns the address the `jmp tbl(pc,d0.w)` goes to.
fn jump_table(m: &mut Machine, r: &mut Regs, idx: u32, tbl: u32) -> u32 {
    let v = m.srw(idx);
    r.dw(0, v);
    r.dw(0, v.wrapping_add(v));
    let off = m.srw(tbl.wrapping_add(sx(r.d[0])));
    r.dw(0, off);
    tbl.wrapping_add(sx(r.d[0]))
}

/// `lea tbl,a1` / `move.w (a1,d0.w),d1` / `lea (a1,d1.w),a1` / `jsr $D45E`
fn d45e_indexed(m: &mut Machine, r: &mut Regs, tbl: u32) {
    r.a[1] = tbl;
    let v = m.srw(r.a[1].wrapping_add(sx(r.d[0])));
    r.dw(1, v);
    r.a[1] = r.a[1].wrapping_add(sx(r.d[1]));
    call_sub(m, r, 0xD45E);
}

/// `jsr $D46A` / `moveq #n,d0` / `jsr $D464`
fn d46a_d464(m: &mut Machine, r: &mut Regs, n: u32) {
    call_sub(m, r, 0xD46A);
    r.d[0] = n;
    call_sub(m, r, 0xD464);
}

/// `moveq #-1,d1` / `move.b #n,d0` / `jsr $D428`
fn d428_n(m: &mut Machine, r: &mut Regs, n: u8) {
    r.d[1] = 0xFFFF_FFFF;
    r.db(0, n);
    call_sub(m, r, 0xD428);
}

/// `move.l #n,d0` / `moveq #0,d1` / `jsr $D44C`
fn d44c_n(m: &mut Machine, r: &mut Regs, n: u32) {
    r.d[0] = n;
    r.d[1] = 0;
    call_sub(m, r, 0xD44C);
}

/// $287BE
fn next_state(m: &mut Machine) {
    addw(m, 0x7896, 1);
    m.sww(0x7898, 0);
}

/// $287C8
fn next_sub(m: &mut Machine) {
    addw(m, 0x7898, 1);
}

/// $285CE: entry of DATA_D2.
pub fn d2_entry(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d2_entry", super::cycles::D2_ENTRY);
    d2_entry_own(m, r);
    m.sub_leave("d2_entry", caller);
}

fn d2_entry_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(0x28ADB);
    r.db(0, v);
    let v = m.srb(0x7981);
    m.swb(0x28ADB, v);
    if v != 0 {
        let x = m.srb(0x7981);
        if r.d[0] as u8 == x {
            return;
        }
    }
    let t = jump_table(m, r, 0x7896, 0x285F4);
    match t {
        0x287CE => d2_287ce(m, r),
        0x28860 => d2_28860(m, r),
        0x28888 => d2_28888(m, r),
        0x288B0 => d2_288b0(m, r),
        0x288CA => d2_288ca(m, r),
        0x28948 => {
            if decw(m, 0x784E) == 0 {
                next_state(m);
            }
        }
        0x28954 => d2_28954(m, r),
        0x289A4 => d2_289a4(m, r),
        0x289C0 => d2_289c0(m, r),
        0x28A20 => d2_28a20(m, r),
        0x28ADC => d2_28adc(m, r),
        0x28E32 => d2_28e32(m, r),
        0x290F6 => d2_290f6(m, r),
        a => panic!("DATA_D2 state ${:x}", a),
    }
}

/// $2860E
fn d2_2860e(m: &mut Machine) {
    m.sset(0xFF800F, 7);
}

/// $28618
fn d2_28618(m: &mut Machine, r: &mut Regs) {
    m.swb(0xCDAC, 0);
    m.swb(0xCDAD, 0);
    r.a[0] = 0xCDB0;
    r.a[1] = 0xCDA0;
    r.dw(0, 0);
    bios_brm(m, r);
    if !r.c {
        m.swb(0xCDAD, 1);
    }
}

/// $28664
fn d2_28664(m: &mut Machine, r: &mut Regs) {
    m.swb(0x78B7, 0);
    if m.srb(0xCDAC) != 0 {
        // $286E6
        let v = m.srb(0xB6510);
        m.swb(0x78B6, v);
        r.a[2] = 0xB6508;
        r.a[3] = 0x79E2;
        r.a[4] = 0xB6530;
        r.a[5] = 0x2865C;
        r.dw(2, 3);
        r.dw(3, 6);
        loop {
            let v = m.srw(r.a[2].wrapping_add(sx(r.d[3])));
            m.sww(r.a[3].wrapping_add(sx(r.d[3])), v);
            if v != 0 {
                m.swb(0x78B7, r.d[2] as u8);
                let v = m.srl(r.a[4]);
                m.swl(r.a[5], v);
                let v = m.srl(r.a[4].wrapping_add(4));
                m.swl(r.a[5].wrapping_add(4), v);
            }
            r.a[4] = r.a[4].wrapping_sub(8);
            r.a[5] = r.a[5].wrapping_sub(8);
            r.dw(3, (r.d[3] as u16).wrapping_sub(2));
            let v = (r.d[2] as u16).wrapping_sub(1);
            r.dw(2, v);
            if v & 0x8000 != 0 {
                return;
            }
        }
    }
    m.swb(0x78B6, 0);
    r.a[2] = 0x29136;
    r.a[3] = 0x79E2;
    r.a[4] = 0x2865C;
    r.dw(2, 3);
    r.dw(3, 6);
    loop {
        m.sww(r.a[3].wrapping_add(sx(r.d[3])), 0);
        r.a[0] = r.a[2];
        r.dw(0, 2);
        bios_brm(m, r);
        if !r.c {
            m.swb(0x78B7, r.d[2] as u8);
            m.sset(0x78B6, (r.d[2] & 7) as u8);
            m.sww(r.a[3].wrapping_add(sx(r.d[3])), 1);
            m.swl(r.a[4], 0);
            m.swl(r.a[4].wrapping_add(4), 0);
            r.a[0] = r.a[2];
            r.a[1] = 0x9C00;
            r.dw(0, 3);
            bios_brm(m, r);
            if !r.c {
                let v = m.srl(0x9C00);
                m.swl(r.a[4], v);
                let v = m.srl(0x9C04);
                m.swl(r.a[4].wrapping_add(4), v);
            }
        }
        r.a[4] = r.a[4].wrapping_sub(8);
        r.a[2] = r.a[2].wrapping_sub(0xC);
        r.dw(3, (r.d[3] as u16).wrapping_sub(2));
        let v = (r.d[2] as u16).wrapping_sub(1);
        r.dw(2, v);
        if v & 0x8000 != 0 {
            return;
        }
    }
}

/// $28734
fn d2_28734(m: &mut Machine, r: &mut Regs) {
    if m.srb(0xCDAC) != 0 {
        let v = m.srw(0xB6506);
        r.dw(0, v);
    } else {
        r.a[1] = 0xCDA0;
        r.dw(0, 1);
        bios_brm(m, r);
    }
    // $2874A
    m.swb(0xCDAF, 0);
    if r.d[0] as u16 >= 0xE {
        m.swb(0xCDAF, 1);
    }
}

/// $28768: C from the BIOS call is read by the caller.
fn d2_28768(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x29112;
    r.d[0] = 0;
    let v = m.srb(0x78B7);
    r.db(0, v);
    r.d[0] = (r.d[0] & 0xFFFF).wrapping_mul(0xC);
    r.a[0] = r.a[0].wrapping_add(sx(r.d[0]));
    r.a[1] = 0x9C00;
    r.dw(0, 3);
    bios_brm(m, r);
}

/// $2878C
fn d2_2878c(m: &mut Machine) {
    let v = m.srw(0x79E2);
    m.sww(0xB6508, v);
    let v = m.srw(0x79E4);
    m.sww(0xB650A, v);
    let v = m.srw(0x79E6);
    m.sww(0xB650C, v);
    let v = m.srw(0x79E8);
    m.sww(0xB650E, v);
    let v = m.srb(0x78B7);
    m.swb(0xB6511, v);
    m.sww(0xB6514, 1);
}

/// $287CE
fn d2_287ce(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7898);
    r.dw(0, v);
    if v == 0 {
        let z = m.srw(0x78A2) == 0;
        d2_2902c(m, r, z);
        m.sww(0x9C00, 0);
        d2_28618(m, r);
        next_sub(m);
    } else if v == 1 {
        if m.srw(0xB6502) == 0 {
            next_state(m);
        } else {
            let v = m.srb(0xB6505);
            m.swb(0xCDAE, v);
            d46a_d464(m, r, 1);
            next_sub(m);
        }
    } else if v == 2 {
        if input(m, r, 0x7981, 3) != 0 {
            andb(m, 0x7F25, 2);
            let v = m.srb(0xCDAC);
            m.swb(0xCDAC, v ^ 1);
        }
        if input(m, r, 0x7981, 0x80) != 0 {
            d2_290e2(m, r);
            next_sub(m);
        }
    } else if decw(m, 0x784E) == 0 {
        if m.srb(0xCDAC) != 0 {
            let v = m.srb(0xCDAE);
            m.swb(0xCDAD, v);
        }
        next_state(m);
    }
}

/// $28860
fn d2_28860(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x7898) == 0 {
        next_sub(m);
        r.dw(0, 2);
        call_sub(m, r, 0xD476);
    } else {
        call_sub(m, r, 0xD470);
        if r.d[0] as u16 == 0x100 {
            next_state(m);
        }
    }
}

/// $28888
fn d2_28888(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0xD46A);
    d452_n(m, r, 1);
    m.sww(0x8F1C, 0x100);
    r.d[0] = 0;
    call_sub(m, r, 0xD464);
    m.sww(0x784E, 0x18);
    next_state(m);
}

/// $288B0
fn d2_288b0(m: &mut Machine, r: &mut Regs) {
    if decw(m, 0x784E) == 0 {
        d452_n(m, r, 7);
        m.sww(0x784E, 4);
        next_state(m);
    }
}

/// $288CA
fn d2_288ca(m: &mut Machine, r: &mut Regs) {
    if decw(m, 0x784E) == 0 {
        d434(m, r, 0x288E6);
        m.sww(0x784E, 0x56);
        next_state(m);
    }
}

/// $28954
fn d2_28954(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x7898) == 0 {
        if m.srb(0xCDAD) != 0 {
            next_state(m);
        } else {
            d434(m, r, 0x28944);
            m.sww(0x784E, 0x11);
            next_sub(m);
        }
    } else if m.srw(0x7898) == 1 {
        if decw(m, 0x784E) == 0 {
            d46a_d464(m, r, 2);
            next_sub(m);
        }
    } else if m.stst(0x7981, 7) {
        d2_2860e(m);
    }
}

/// $289A4
fn d2_289a4(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x7898) == 0 {
        d2_28664(m, r);
        next_sub(m);
    } else {
        next_state(m);
        if m.srb(0x78B6) != 0 {
            next_state(m);
        }
    }
}

/// $289C0
fn d2_289c0(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x7898) == 0 {
        d2_28734(m, r);
        next_sub(m);
    } else if m.srw(0x7898) == 1 {
        if m.srb(0xCDAF) != 0 {
            next_state(m);
        } else {
            d434(m, r, 0x28944);
            m.sww(0x784E, 0x11);
            next_sub(m);
        }
    } else if m.srw(0x7898) == 2 {
        if decw(m, 0x784E) == 0 {
            d46a_d464(m, r, 3);
            next_sub(m);
        }
    } else if m.stst(0x7981, 7) {
        d2_2860e(m);
    }
}

/// $28A20
fn d2_28a20(m: &mut Machine, r: &mut Regs) {
    let t = jump_table(m, r, 0x7898, 0x28A2E);
    match t {
        0x28A34 => {
            r.d[0] = 0xFF;
            call_sub(m, r, 0xD452);
            if m.srb(0x78B6) != 0 {
                andb(m, 0x7F75, 2);
                m.sww(0x7898, 1);
            } else {
                andb(m, 0x7F25, 2);
                m.sww(0x7898, 2);
            }
        }
        0x28A62 => {
            if input(m, r, 0x7981, 0x80) != 0 {
                d2_28aa4(m, r);
            }
        }
        0x28A70 => {
            if input(m, r, 0x7981, 3) != 0 {
                andb(m, 0x7F75, 2);
            }
            if input(m, r, 0x7981, 0x80) != 0 {
                m.sww(0x785C, 1);
                m.swb(0x7F75, 3);
                if m.srw(0x7F78) == 3 {
                    d2_28aa4(m, r);
                } else {
                    d2_28aac(m, r);
                }
            }
        }
        a => panic!("DATA_D2 $28A2E ${:x}", a),
    }
}

/// $28AA4
fn d2_28aa4(m: &mut Machine, r: &mut Regs) {
    m.sww(0x785C, 0);
    addw(m, 0x7896, 1);
    d2_28aac(m, r);
}

/// $28AAC
fn d2_28aac(m: &mut Machine, r: &mut Regs) {
    r.dw(0, 0x38);
    m.swb(0x980F, r.d[0] as u8);
    r.d[1] = 0;
    call_sub(m, r, 0xD44C);
    m.sww(0x784E, 0);
    m.sww(0x28AD8, 0);
    m.swb(0x7F25, 3);
    m.swb(0x7F75, 3);
    next_state(m);
}

/// $28ADC
fn d2_28adc(m: &mut Machine, r: &mut Regs) {
    let t = jump_table(m, r, 0x7898, 0x28AEA);
    match t {
        0x28AF4 => d2_28af4(m, r),
        0x28C82 => d2_28c82(m, r),
        0x28CCA => {
            if decw(m, 0x784E) == 0 {
                decw(m, 0x7896);
                m.sww(0x7898, 1);
                m.sww(0x7F78, 0);
                m.swb(0x7F75, 1);
            }
        }
        0x28CE6 => {
            if m.stst(0x7981, 7) {
                d2_2860e(m);
            }
        }
        0x28CF2 => d2_28cf2(m, r),
        a => panic!("DATA_D2 $28AEA ${:x}", a),
    }
}

/// $28AF4
fn d2_28af4(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x784E);
    r.dw(0, v);
    if v != 0x15 {
        if v == 3 {
            d2_28d26(m, r);
        }
        let v = m.srw(0x784E);
        r.dw(0, v.wrapping_add(v));
        addw(m, 0x784E, 1);
        d45e_indexed(m, r, 0x29142);
        if r.d[0] as u16 != 0 {
            d45e_indexed(m, r, 0x29412);
        }
        return;
    }
    // $28B3E
    m.swb(0x81A5, 0);
    m.swb(0x81F5, 0);
    loop {
        if input(m, r, 0x7981, 2) != 0 {
            let v = m.srb(0x78B7);
            m.swb(0x78B7, v.wrapping_add(1));
        } else if input(m, r, 0x7981, 1) != 0 {
            let v = m.srb(0x78B7);
            m.swb(0x78B7, v.wrapping_sub(1));
        }
        andb(m, 0x78B7, 3);
        let v = m.srb(0x78B7);
        r.db(0, v);
        if m.stst(0x78B6, v & 7) {
            break;
        }
    }
    let w = r.d[0] as u16 & 0xFF;
    let w = w.wrapping_add(w);
    let w = w.wrapping_add(w);
    r.dw(0, w);
    m.sww(0x81A8, w);
    m.sww(0x81F8, w);
    if input(m, r, 0x7981, 0x80) != 0 {
        // $28BA6
        r.dw(0, 0x38);
        m.swb(0x980F, r.d[0] as u8);
        r.d[1] = 0;
        call_sub(m, r, 0xD44C);
        m.swb(0x28ADA, 0);
        if m.srb(0xCDAC) != 0 {
            m.sww(0x7898, 4);
            d2_2878c(m);
            return;
        }
        d2_28768(m, r);
        if r.c {
            d2_28bd6(m, r);
        } else {
            d2_28bec(m, r);
        }
    } else if input(m, r, 0x7981, 0x10) != 0 {
        m.swb(0x28ADA, 1);
        d2_28c6a(m);
    }
}

/// $28BD6
fn d2_28bd6(m: &mut Machine, r: &mut Regs) {
    d46a_d464(m, r, 4);
    m.sww(0x7898, 3);
}

/// $28BEC
fn d2_28bec(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(0x9C0A);
    r.db(0, v);
    let w = r.d[0] as u16 & 7;
    r.dw(0, w);
    m.sww(0x78BA, w);
    m.sww(0x78B8, 0);
    if m.stst(0x9C0A, 6) {
        m.sww(0x78B8, 1);
    }
    m.sww(0x78A2, 0);
    if m.stst(0x9C0A, 7) {
        m.sww(0x78A2, 1);
        d44c_n(m, r, 0xF3);
        d428_n(m, r, 0xFC);
    } else {
        d44c_n(m, r, 0xF4);
        d428_n(m, r, 0xFD);
    }
    let v = m.srw(0x9C08);
    m.sww(0x7988, v);
    d2_28c6a(m);
}

/// $28C6A
fn d2_28c6a(m: &mut Machine) {
    m.sww(0x784E, 0);
    m.swb(0x81A5, 3);
    m.swb(0x81F5, 3);
    next_sub(m);
}

/// $28C82
fn d2_28c82(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x784E);
    r.dw(0, v);
    if v != 0x14 {
        addw(m, 0x784E, 1);
        r.dw(0, v.wrapping_add(v));
        d45e_indexed(m, r, 0x296C6);
        return;
    }
    m.sww(0x784E, 0);
    if m.srb(0x28ADA) == 0 {
        next_state(m);
        return;
    }
    next_sub(m);
    m.sww(0x784E, 2);
    r.a[1] = 0x29806;
    call_sub(m, r, 0xD45E);
}

/// $28CF2
fn d2_28cf2(m: &mut Machine, r: &mut Regs) {
    if m.srw(0xB6514) != 0xFF {
        return;
    }
    if m.srw(0xB653A) != 0 {
        d2_28bd6(m, r);
        return;
    }
    r.a[0] = 0xB6540;
    r.a[1] = 0x9C00;
    r.dw(0, 0x6F);
    loop {
        let v = m.srl(r.a[0]);
        r.a[0] = r.a[0].wrapping_add(4);
        m.swl(r.a[1], v);
        r.a[1] = r.a[1].wrapping_add(4);
        if !r.dbf(0) {
            break;
        }
    }
    m.sww(0x7898, 0);
    d2_28bec(m, r);
}

/// `move.b src,d0` / `andi.w #$F0,d0`, then if `beq` isn't taken (or `always`): `lsr.w #3,d0` / `addi.w #$4580,d0` /
/// `move.w d0,o0(a0)` / `addq.w #1,d0` / `move.w d0,o1(a0)`
fn d2_digit_hi(m: &mut Machine, r: &mut Regs, src: u32, always: bool, o0: u32, o1: u32) {
    let v = m.srb(src);
    r.db(0, v);
    let w = r.d[0] as u16 & 0xF0;
    r.dw(0, w);
    if w != 0 || always {
        let w = (w >> 3).wrapping_add(0x4580);
        r.dw(0, w);
        m.sww(r.a[0].wrapping_add(o0), w);
        let w = w.wrapping_add(1);
        r.dw(0, w);
        m.sww(r.a[0].wrapping_add(o1), w);
    }
}

/// `move.b src,d0` / `andi.w #$F,d0` / `add.w d0,d0` / `addi.w #$4580,d0` / `move.w d0,o0(a0)` / `addq.w #1,d0` / `move.w d0,o1(a0)`
fn d2_digit_lo(m: &mut Machine, r: &mut Regs, src: u32, o0: u32, o1: u32) {
    let v = m.srb(src);
    r.db(0, v);
    let w = r.d[0] as u16 & 0xF;
    let w = w.wrapping_add(w).wrapping_add(0x4580);
    r.dw(0, w);
    m.sww(r.a[0].wrapping_add(o0), w);
    let w = w.wrapping_add(1);
    r.dw(0, w);
    m.sww(r.a[0].wrapping_add(o1), w);
}

/// $28D26
fn d2_28d26(m: &mut Machine, r: &mut Regs) {
    r.d[7] = 0;
    r.a[0] = 0xB8256;
    r.a[1] = 0x79E2;
    r.a[2] = 0x28644;
    loop {
        if m.srw(r.a[1].wrapping_add(sx(r.d[7]))) == 0 {
            m.swl(r.a[0], 0x459C459D);
            m.swl(r.a[0].wrapping_add(4), 0x459E459F);
            m.sww(r.a[0].wrapping_add(8), 0x45A0);
            m.swl(r.a[0].wrapping_add(0x40), 0x45A145A2);
            m.swl(r.a[0].wrapping_add(0x44), 0x45A345A4);
            m.sww(r.a[0].wrapping_add(0x48), 0x45A5);
        } else {
            let a2 = r.a[2];
            d2_digit_hi(m, r, a2.wrapping_add(2), false, 0, 0x40);
            d2_digit_lo(m, r, a2.wrapping_add(2), 2, 0x42);
            m.sww(r.a[0].wrapping_add(4), 0x4594);
            m.sww(r.a[0].wrapping_add(0x44), 0x4595);
            d2_digit_hi(m, r, a2.wrapping_add(3), true, 6, 0x46);
            d2_digit_lo(m, r, a2.wrapping_add(3), 8, 0x48);
            let v = m.srw(a2.wrapping_add(6));
            let w = v.wrapping_add(v).wrapping_add(0x4596);
            r.dw(0, w);
            m.sww(r.a[0].wrapping_sub(0x68), w);
            let w = w.wrapping_add(1);
            r.dw(0, w);
            m.sww(r.a[0].wrapping_sub(0x28), w);
            d2_digit_hi(m, r, a2, false, 0x16, 0x56);
            d2_digit_lo(m, r, a2, 0x18, 0x58);
        }
        r.a[2] = r.a[2].wrapping_add(8);
        r.a[0] = r.a[0].wrapping_add(0x100);
        let v = (r.d[7] as u16).wrapping_add(2);
        r.dw(7, v);
        if v == 8 {
            return;
        }
    }
}

/// $28E32
fn d2_28e32(m: &mut Machine, r: &mut Regs) {
    if m.skip_options && m.srw(0x7898) == 0 && m.srw(0x784E) == 0 {
        // the port's settings screen has these: leave as the screen's QUIT does, sound included, without having drawn it
        d2_290ce(m, r);
        return;
    }
    let t = jump_table(m, r, 0x7898, 0x28E40);
    match t {
        0x28E4A => d2_28e4a(m, r),
        0x28F52 => {
            if decw(m, 0x784E) == 0 {
                d46a_d464(m, r, 7);
                next_sub(m);
            }
        }
        0x29814 => d2_29814(m),
        0x298B4 => d2_298b4(m, r),
        0x28F6C => {
            if decw(m, 0x784E) == 0 {
                if m.srb(0x7983) != 1 {
                    m.sww(0x78B8, 0);
                    m.sww(0x28AD8, 0);
                }
                d46a_d464(m, r, 8);
                decw(m, 0x7896);
                next_state(m);
            }
        }
        a => panic!("DATA_D2 $28E40 ${:x}", a),
    }
}

/// $28E4A
fn d2_28e4a(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x784E);
    r.dw(0, v);
    if v != 0x18 {
        addw(m, 0x784E, 1);
        r.dw(0, v.wrapping_add(v));
        d45e_indexed(m, r, 0x29292);
        if r.d[0] as u16 != 0 {
            d45e_indexed(m, r, 0x29554);
        }
        return;
    }
    // $28E88
    m.swb(0x8425, 0);
    m.swb(0x8475, 0);
    m.swb(0x84C5, 0);
    m.swb(0x8515, 0);
    m.swb(0x8565, 0);
    loop {
        if input(m, r, 0x7981, 2) != 0 {
            addw(m, 0x28AD8, 1);
            if m.srw(0x28AD8) == 5 {
                m.sww(0x28AD8, 0);
            }
        } else if input(m, r, 0x7981, 1) != 0 && decw(m, 0x28AD8) & 0x8000 != 0 {
            m.sww(0x28AD8, 4);
        }
        // $28EE2
        let v = m.srw(0x28AD8);
        r.dw(0, v);
        if m.srw(0x28AD8) != 3 || m.srw(0x78B8) != 0 {
            break;
        }
    }
    d2_28f9c(m, r);
    d2_29066(m, r);
    if input(m, r, 0x7981, 0x80) != 0 {
        if m.srw(0x28AD8) != 3 {
            d2_290ce(m, r);
            return;
        }
        d2_28f18(m, r);
        return;
    }
    // $28F2C
    if input(m, r, 0x7981, 0x70) == 0 {
        return;
    }
    if m.srw(0x28AD8) == 4 {
        d2_290ce(m, r);
    } else if m.srw(0x28AD8) == 3 {
        d2_28f18(m, r);
    }
}

/// $28F18
fn d2_28f18(m: &mut Machine, r: &mut Regs) {
    d428_n(m, r, 0x3A);
    d2_290e2(m, r);
    next_sub(m);
}

/// $28F9C
fn d2_28f9c(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x7983) != 1 {
        m.sww(0x78B8, 0);
        if m.srw(0x28AD8) == 3 {
            m.sww(0x28AD8, 4);
        }
    }
    let t = jump_table(m, r, 0x28AD8, 0x28FCA);
    match t {
        0x28FD4 => {
            if m.srb(0x7983) == 1 && input(m, r, 0x7981, 0xC) != 0 {
                let v = m.srw(0x78B8);
                m.sww(0x78B8, v ^ 1);
            }
        }
        0x28FEE => {
            if m.stst(0x7981, 3) {
                addw(m, 0x78BA, 1);
                if m.srw(0x78BA) != 6 {
                    return;
                }
                m.sww(0x78BA, 0);
            }
            if m.stst(0x7981, 2) && decw(m, 0x78BA) & 0x8000 != 0 {
                m.sww(0x78BA, 5);
            }
        }
        0x2901C => {
            if input(m, r, 0x7981, 0xC) != 0 {
                let v = m.srw(0x78A2) ^ 1;
                m.sww(0x78A2, v);
                d2_2902c(m, r, v == 0);
            }
        }
        0x29064 => {}
        a => panic!("DATA_D2 $28FCA ${:x}", a),
    }
}

/// $2902C: `z` is the Z flag on entry, from `tst.w $78A2.w` at $287D4 or `eori.w #1,$78A2.w` at $29026.
fn d2_2902c(m: &mut Machine, r: &mut Regs, z: bool) {
    if z {
        d44c_n(m, r, 0xF4);
        d428_n(m, r, 0xFD);
    } else {
        d44c_n(m, r, 0xF3);
        d428_n(m, r, 0xFC);
    }
}

/// $29066
fn d2_29066(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x28AD8);
    let v = v.wrapping_add(v);
    let v = v.wrapping_add(v);
    r.dw(0, v);
    m.sww(0x8428, v);
    r.d[0] = 0;
    if m.srw(0x28AD8) != 0 {
        r.d[0] = 2;
    }
    let v = (r.d[0] as u16).wrapping_add(m.srw(0x78B8));
    let v = v.wrapping_add(v);
    r.dw(0, v);
    m.sww(0x8478, v);
    let v = v & 2;
    r.dw(0, v);
    m.sww(0x8568, v);
    r.d[0] = 0;
    if m.srw(0x28AD8) != 1 {
        r.d[0] = 6;
    }
    let v = (r.d[0] as u16).wrapping_add(m.srw(0x78BA));
    let v = v.wrapping_add(v);
    r.dw(0, v);
    m.sww(0x84C8, v);
    r.d[0] = 0;
    if m.srw(0x28AD8) != 2 {
        r.d[0] = 2;
    }
    let v = (r.d[0] as u16).wrapping_add(m.srw(0x78A2));
    let v = v.wrapping_add(v);
    r.dw(0, v);
    m.sww(0x8518, v);
}

/// $290CE
fn d2_290ce(m: &mut Machine, r: &mut Regs) {
    d428_n(m, r, 0x38);
    d2_290e2(m, r);
    next_state(m);
}

/// $290E2
fn d2_290e2(m: &mut Machine, r: &mut Regs) {
    m.sww(0x784E, 0xA);
    d434(m, r, 0x290F2);
}

/// $290F6
fn d2_290f6(m: &mut Machine, r: &mut Regs) {
    if decw(m, 0x784E) == 0 {
        m.sww(0x7896, 0);
        m.sww(0x7898, 0);
        m.sww(0x7846, 1);
        call_sub(m, r, 0xD46A);
    }
}

/// $29814
fn d2_29814(m: &mut Machine) {
    m.sww(0x7970, 1);
    m.swl(0x784E, 0);
    m.swb(0x7F25, 3);
    m.sww(0x7F28, 0);
    m.sww(0x7F8A, 0);
    m.sww(0x7F90, 0);
    m.sww(0x7F78, 0);
    m.sww(0x7FDA, 0);
    m.sww(0x7FE0, 0);
    m.sww(0x7FC8, 0);
    m.sww(0x802A, 0);
    m.sww(0x8030, 0);
    m.sww(0x8018, 0);
    m.sset(0xFF800F, 5);
    next_sub(m);
}

/// $2985E
fn d2_2985e(m: &mut Machine, r: &mut Regs) {
    r.a[1] = 0x7F50;
    r.d[0] = 2;
    loop {
        m.swb(r.a[1].wrapping_add(0x25), 3);
        if m.srw(r.a[1].wrapping_add(0x40)) != 0 {
            m.swb(r.a[1].wrapping_add(0x25), 1);
        }
        if m.srw(r.a[1].wrapping_add(0x3A)) == 1 {
            d2_2988a(m, r);
        }
        r.a[1] = r.a[1].wrapping_add(0x50);
        if !r.dbf(0) {
            return;
        }
    }
}

/// $2988A: `bmi` after `cmpi.w` tests the top bit of the difference.
fn d2_2988a(m: &mut Machine, r: &mut Regs) {
    let a1 = r.a[1];
    addw(m, a1.wrapping_add(0x3C), 1);
    if m.srw(a1.wrapping_add(0x3C)).wrapping_sub(0x10) & 0x8000 != 0 {
        return;
    }
    m.sww(a1.wrapping_add(0x3C), 0);
    let v = m.srw(a1.wrapping_add(0x40));
    m.sww(a1.wrapping_add(0x40), v ^ 1);
    addw(m, a1.wrapping_add(0x3E), 1);
    if m.srw(a1.wrapping_add(0x3E)).wrapping_sub(6) & 0x8000 != 0 {
        return;
    }
    m.sww(a1.wrapping_add(0x3A), 0);
}

/// $299E0
fn d2_299e0(m: &mut Machine, r: &mut Regs) {
    m.sww(0x7970, 0);
    d2_290e2(m, r);
    next_sub(m);
}

/// $298B4
fn d2_298b4(m: &mut Machine, r: &mut Regs) {
    if m.stst(0x7981, 7) {
        d2_299e0(m, r);
        return;
    }
    d2_2985e(m, r);
    let t = jump_table(m, r, 0x784E, 0x298CE);
    match t {
        0x298DA => {
            if m.stst(0xFF800E, 5) {
                m.sclr(0xFF800F, 5);
                m.sww(0x7FDA, 1);
                m.sww(0x7FE0, 1);
                addw(m, 0x784E, 1);
            }
        }
        0x298FE => {
            if m.stst(0x7985, 5) {
                d428_n(m, r, 0x39);
                m.sww(0x7FDA, 0);
                m.sww(0x7FE0, 0);
                m.sww(0x802A, 1);
                m.sww(0x8030, 1);
                addw(m, 0x784E, 1);
            }
        }
        0x29930 => {
            r.d[0] = m.srb(0x7986) as u32;
            r.db(0, (r.d[0] as u8).wrapping_sub(0x80));
            m.swb(0x7988, r.d[0] as u8);
            r.d[1] = m.srb(0x7987) as u32;
            r.db(1, (r.d[1] as u8).wrapping_sub(0x80));
            m.swb(0x7989, r.d[1] as u8);
            m.swb(0x7F25, 1);
            m.sww(0x7F06, 0x75);
            m.sww(0x7F0A, 0x5D);
            addw(m, 0x784E, 1);
        }
        0x29964 => {
            if m.stst(0x7985, 6) {
                m.sww(0x802A, 0);
                m.sww(0x8030, 0);
                m.sww(0x7F8A, 1);
                m.sww(0x7F90, 1);
                m.sww(0x7970, 0);
                addw(m, 0x784E, 2);
                d44c_n(m, r, 0x1D);
            } else if m.stst(0x7985, 5) {
                d428_n(m, r, 0x39);
                addw(m, 0x784E, 1);
            }
        }
        0x299B2 => {
            r.d[0] = m.srb(0x798A) as u32;
            r.dw(0, (r.d[0] as u16).wrapping_sub(0xB));
            m.sww(0x7F06, r.d[0] as u16);
            r.d[1] = m.srb(0x798B) as u32;
            r.dw(1, (r.d[1] as u16).wrapping_sub(0x23));
            m.sww(0x7F0A, r.d[1] as u16);
            decw(m, 0x784E);
        }
        0x299D4 => {
            addw(m, 0x7850, 1);
            if m.srw(0x7850).wrapping_sub(0xB4) & 0x8000 == 0 {
                d2_299e0(m, r);
            }
        }
        a => panic!("DATA_D2 $298CE ${:x}", a),
    }
}

// ----------------------------------------------------------------

pub const TABLE: &[Native] = &[];

const D0: &[Native] = &[Native { pc: 0x2A828, name: "d0_entry", f: d0_entry, flags: 0, blocking: false }];
const D1: &[Native] = &[Native { pc: 0x29266, name: "d1_entry", f: d1_entry, flags: 0, blocking: false }];
// $28B4A and $28EA6 loop on $7981, which this code doesn't change.
const D2: &[Native] = &[Native { pc: 0x285CE, name: "d2_entry", f: d2_entry, flags: 0, blocking: true }];
const Y16: &[Native] = &[Native { pc: 0x290D4, name: "y16_entry", f: y16_entry, flags: 0, blocking: false }];

pub const OVERLAYS: &[(&[u8], &[Native])] = &[(b"DATA_D0_BIN", D0), (b"DATA_D1_BIN", D1), (b"DATA_D2_BIN", D2), (b"DATA_Y16_BIN", Y16)];
