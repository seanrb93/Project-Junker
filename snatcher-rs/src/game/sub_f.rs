//! SUBCODE $135A8-$14A52: the state machine at $135B2 and the text printer at $13BC8, with their helpers.
//!
//! Data in this range, read at run time through the bus and not translated:
//! $135A8 (last entries of the offset table at $13552), $135EE (jump table of $135DC), $13622, $1387C, $13894,
//! $138AC, $138C4, $1391C, $139D0, $13BA0, $13BAC, $13BB8 (jump tables of $13B64/$13B72/$13B80), $13BC4 (.w written
//! by the $F8 code of $13C04), $13FEC, $144C6, $14510 onwards (including the offset table at $146CE read by $F696).

use super::{call_sub, Native, S};
use crate::cpu::Regs;
use crate::hw::{Machine, TextEvent};

/// Sign-extended word index or displacement.
#[inline]
fn sx(d: u32) -> u32 {
    d as u16 as i16 as i32 as u32
}

/// `add.w d0,d0`
#[inline]
fn d0_double(r: &mut Regs) {
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
}

/// `tst.b $7893.w` and the choice of $F, $14 or $16 for D0 (`moveq`), then `jsr $F3F8`.
fn sound_by_7893(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x7893) != 0 {
        if m.srb(0x7893) != 1 {
            r.d[0] = 0x16;
        } else {
            r.d[0] = 0x14;
        }
    } else {
        r.d[0] = 0xF;
    }
    call_sub(m, r, 0xF3F8);
}

/// $1361A: `addq.b #1,$9740`, the shared tail of several states.
fn next_state(m: &mut Machine) {
    let v = m.srb(0x9740).wrapping_add(1);
    m.swb(0x9740, v);
}

/// $135B2: one step of the state machine with its state in $9740. Does nothing while $9720 is set.
pub fn state_tick(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("state_tick", super::cycles::STATE_TICK);
    state_tick_own(m, r);
    m.sub_leave("state_tick", caller);
}

fn state_tick_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x9727) != 0 {
        m.swb(0x9722, 0);
    }
    if m.stst(0x7991, 5) {
        m.swb(0x9722, 0);
    }
    if m.srb(0x9720) != 0 {
        return;
    }
    r.d[0] = 0;
    let v = m.srb(0x9740);
    r.db(0, v);
    d0_double(r);
    // $135EA: jmp $135EE(pc,d0.w)
    let off = m.srw(0x135EEu32.wrapping_add(sx(r.d[0])));
    r.dw(0, off);
    match 0x135EEu32.wrapping_add(sx(r.d[0])) {
        0x13604 => state_0(m, r),
        0x13626 => state_1(m),
        0x13636 => state_9(m, r),
        0x13658 => state_10(m, r),
        0x13682 => state_2(m, r),
        0x13748 => state_3(m, r),
        0x13756 => state_4(m),
        0x1377C => state_7(m, r),
        0x13784 => state_8(m, r),
        0x137AC => state_5(m, r),
        0x13930 => state_6(m),
        a => panic!("$135EA jumps to ${:x}", a),
    }
}

/// $13604: state 0.
fn state_0(m: &mut Machine, r: &mut Regs) {
    clear_7b90(m, r);
    r.a[1] = 0x13622;
    call_sub(m, r, 0xE41A);
    m.sww(0x7A00, 0);
    next_state(m);
}

/// $13626: state 1.
fn state_1(m: &mut Machine) {
    m.swb(0x7891, 0xFF);
    m.swb(0x9740, 9);
}

/// $13636: state 9. Takes two words from A0, whatever A0 is when $135B2 is entered.
fn state_9(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(r.a[0]);
    r.a[0] = r.a[0].wrapping_add(2);
    m.sww(0x97CC, v);
    let v = m.srw(r.a[0]);
    r.a[0] = r.a[0].wrapping_add(2);
    m.sww(0x97CE, v);
    r.a[1] = 0xECB6;
    call_sub(m, r, 0xE81A);
    m.swb(0x9740, 0xA);
}

/// $13658: state 10.
fn state_10(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x97CE);
    m.sww(0x97D0, v);
    text_clear(m, r);
    let v = m.srb(0x97CD);
    r.db(0, v);
    r.db(0, (r.d[0] as u8).wrapping_sub(1));
    m.swb(0x9744, r.d[0] as u8);
    sub_1395a(m, r);
    m.swb(0x9740, 2);
}

/// $13682: state 2.
fn state_2(m: &mut Machine, r: &mut Regs) {
    sub_13686(m, r);
    next_state(m);
}

/// $13686
fn sub_13686(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    let v = m.srb(0x9744);
    r.db(0, v);
    if v == 0 {
        r.d[0] = 0x15;
        call_sub(m, r, 0xF3F8);
        m.swb(0x9717, 0xFF);
    } else if v != 0xFF {
        // $136B2
        d0_double(r);
        r.a[0] = 0x13552;
        let v = m.srw(r.a[0].wrapping_add(sx(r.d[0])));
        r.dw(0, v);
        r.a[0] = r.a[0].wrapping_add(sx(r.d[0]));
        sub_136e6(m, r);
        r.a[0] = 0x9750;
        text_start(m, r);
        let v = m.srb(0x971D);
        r.db(0, v);
        r.db(0, (r.d[0] as u8).wrapping_add(9));
        m.swb(0x9741, r.d[0] as u8);
        return;
    }
    // $136A6
    let v = m.srb(0x971D);
    m.swb(0x9741, v);
}

/// $136E6: builds the text at $9750 from the string at A0, at most $19 bytes or up to and including $FF.
fn sub_136e6(m: &mut Machine, r: &mut Regs) {
    r.a[1] = 0x9750;
    m.swb(r.a[1], 0xFC);
    r.a[1] += 1;
    m.swb(r.a[1], 0);
    r.a[1] += 1;
    m.swb(r.a[1], 0xF9);
    r.a[1] += 1;
    m.swb(r.a[1], 1);
    r.a[1] += 1;
    m.swb(r.a[1], 0xFB);
    r.a[1] += 1;
    m.swb(r.a[1], 0x10);
    r.a[1] += 1;
    let v = m.srb(0x971D);
    m.swb(r.a[1], v);
    r.a[1] += 1;
    m.swb(r.a[1], 0xFE);
    r.a[1] = 0x9759;
    r.dw(1, 0x18);
    let v = m.srb(r.a[0]);
    r.db(0, v);
    if v & 0x80 != 0 {
        m.swb(0x9758, 3);
    } else {
        r.db(0, (r.d[0] as u8) & 7);
        m.swb(0x9758, r.d[0] as u8);
        r.a[0] = r.a[0].wrapping_add(1);
    }
    loop {
        let v = m.srb(r.a[0]);
        r.a[0] = r.a[0].wrapping_add(1);
        m.swb(r.a[1], v);
        r.a[1] = r.a[1].wrapping_add(1);
        if m.srb(r.a[0].wrapping_sub(1)) == 0xFF {
            break;
        }
        if !r.dbf(1) {
            break;
        }
    }
}

/// $13748: state 3.
fn state_3(m: &mut Machine, r: &mut Regs) {
    sub_13a0e(m, r);
    sub_13a90(m, r);
    if r.c {
        next_state(m);
    }
}

/// $13756: state 4.
fn state_4(m: &mut Machine) {
    sub_1376c(m);
    if m.srb(0x9744) == 0 {
        m.swb(0x83D5, 2);
    }
    next_state(m);
}

/// $1376C
fn sub_1376c(m: &mut Machine) {
    m.auto_waited = 0;
    m.auto_silent = 0;
    m.swb(0x9742, 0);
    m.swb(0x9743, 1);
}

/// $1377C: state 7.
fn state_7(m: &mut Machine, r: &mut Regs) {
    text_clear(m, r);
    next_state(m);
}

/// $13784: state 8.
fn state_8(m: &mut Machine, r: &mut Regs) {
    sound_by_7893(m, r);
    m.swb(0x9740, 2);
}

/// $137AC: state 5.
fn state_5(m: &mut Machine, r: &mut Regs) {
    sub_137e8(m, r);
    if r.z {
        return;
    }
    r.d[0] = 0xFE;
    call_sub(m, r, 0xF3F8);
    if m.srb(0x9749) == 0 {
        // $137DE
        m.swb(0x9740, 7);
        return;
    }
    m.swb(0x9740, 6);
    if m.srb(0x9744) == 0 {
        m.swb(0x83D5, 3);
    }
}

/// $137E8: Z is what $137AE tests.
fn sub_137e8(m: &mut Machine, r: &mut Regs) {
    if m.stst(0x7991, 5) {
        r.z = false;
        return;
    }
    if auto_advance_due(m) {
        r.z = false;
        return;
    }
    let v = m.srb(0x9743).wrapping_sub(1);
    m.swb(0x9743, v);
    if v == 0 && m.srb(0x9744) != 0 {
        r.a[0] = 0x1391C;
        r.d[0] = 0;
        let v = m.srb(0x9742);
        r.db(0, v);
        r.a[0] = r.a[0].wrapping_add(r.d[0]);
        sub_1383c(m, r);
        let v = m.srb(r.a[0].wrapping_add(1));
        m.swb(0x9743, v);
        let v = m.srb(0x9742).wrapping_add(2);
        m.swb(0x9742, v);
        if m.srb(r.a[0].wrapping_add(3)) == 0 {
            if m.srb(0x97CC) != 0 {
                r.z = false;
                return;
            }
            m.swb(0x9742, 0);
        }
    }
    // $13838
    r.d[0] = 0;
    r.z = true;
}

/// The port's auto-advance, standing in for the press $137E8 waits for: time to read what's on the page, and the voice
/// finished. $1511E's low nibble is the sound driver's busy state, as in the script's own wait at $1016C.
fn auto_advance_due(m: &mut Machine) -> bool {
    let (settle, per_glyph) = match m.auto_advance {
        0 => return false,
        1 => (90, 5),
        2 => (60, 3),
        _ => (30, 2),
    };
    // the same 60 seconds the script's wait allows, should a sample never end
    const LONGEST: u32 = 3600;
    m.auto_waited += 1;
    m.auto_silent = if m.prg_ram[0x1511E] & 0xF != 0 { 0 } else { m.auto_silent + 1 };
    let read = m.auto_waited >= settle + m.auto_glyphs * per_glyph;
    (read && m.auto_silent >= settle) || m.auto_waited >= LONGEST
}

/// $1383C: patches two pointers of the table chosen by $7893 and passes it to $E81A.
fn sub_1383c(m: &mut Machine, r: &mut Regs) {
    r.a[1] = 0x1387C;
    if m.srb(0x7893) != 0 {
        if m.srb(0x7893) != 1 {
            r.a[1] = 0x138AC;
        } else {
            r.a[1] = 0x13894;
        }
    }
    r.dw(0, (r.d[0] as u16) << 2);
    r.a[2] = 0x138C4;
    r.a[2] = r.a[2].wrapping_add(sx(r.d[0]));
    m.swl(r.a[1].wrapping_add(2), r.a[2]);
    r.a[2] = r.a[2].wrapping_add(4);
    m.swl(r.a[1].wrapping_add(0xC), r.a[2]);
    call_sub(m, r, 0xE81A);
}

/// $13930: state 6.
fn state_6(m: &mut Machine) {
    m.swb(0x9740, 0);
    let v = m.srw(0x9B40).wrapping_add(6);
    m.sww(0x9B40, v);
    m.sww(0x97CE, 0);
    m.sww(0x97CC, 0);
    if m.srb(0x9744) == 0 {
        m.swb(0x9717, 0xFF);
    }
}

/// $1395A
fn sub_1395a(m: &mut Machine, r: &mut Regs) {
    sub_139ea(m);
    m.swb(0x9745, 1);
    sound_by_7893(m, r);
    m.swb(0x9717, 0);
}

/// $1398E: queues command $22 with the pointer $139D0 and waits for $9B44 to be cleared.
pub fn sub_1398e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1398e", super::cycles::SUB_1398E);
    sub_1398e_own(m, r);
    m.sub_leave("sub_1398e", caller);
}

fn sub_1398e_own(m: &mut Machine, r: &mut Regs) {
    clear_7b90(m, r);
    let v = m.srw(0x9B40);
    r.dw(0, v);
    r.a[1] = 0x9940;
    r.a[1] = r.a[1].wrapping_add(sx(r.d[0]));
    m.sww(r.a[1], 0x22);
    r.a[1] = r.a[1].wrapping_add(2);
    r.a[0] = 0x139D0;
    m.swl(r.a[1], r.a[0]);
    r.a[1] = r.a[1].wrapping_add(4);
    let v = m.srw(0x9B40).wrapping_add(6);
    m.sww(0x9B40, v);
    m.sww(0x9B40, 0);
    m.swb(0x9B44, 1);
    while m.srb(0x9B44) != 0 {}
    m.swb(0x7891, 0xFF);
}

/// $139D4: clears the first word of ten $50-byte records at $7B90.
fn clear_7b90(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x7B90;
    r.dw(0, 9);
    loop {
        m.sww(r.a[0], 0);
        r.a[0] = r.a[0].wrapping_add(0x50);
        if !r.dbf(0) {
            break;
        }
    }
}

/// $139EA
fn sub_139ea(m: &mut Machine) {
    let v = m.srw(0x97D0);
    m.sww(0x9746, v);
    m.swb(0x9749, 0);
    m.swb(0x974B, 0);
    m.swb(0x974E, 0);
    m.sww(0x974C, 0);
}

/// $13A0E: builds the text at $9750 from the next piece of the data at $1E000 and starts it.
fn sub_13a0e(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x9756;
    m.swb(0x9750, 0xFC);
    m.swb(0x9751, 1);
    m.swb(0x9752, 0xF9);
    m.swb(0x9753, 1);
    m.swb(0x9754, 0xFE);
    let v = m.srb(0x9745);
    m.swb(0x9755, v);
    m.swb(0x97CA, 0xFF);
    m.swb(r.a[0], 0xFB);
    r.a[0] = r.a[0].wrapping_add(1);
    if m.srb(0x9744) == 0 {
        r.db(0, 0x28);
    } else {
        r.db(0, 0x18);
    }
    m.swb(r.a[0], r.d[0] as u8);
    r.a[0] = r.a[0].wrapping_add(1);
    let v = m.srb(0x9741);
    m.swb(r.a[0], v);
    r.a[0] = r.a[0].wrapping_add(1);
    // both paths of the original load the same value
    if m.srb(0x9744) == 0 {
        r.db(0, 0x32);
    } else {
        r.db(0, 0x32);
    }
    sub_13ac0(m, r);
    m.swb(r.a[0], 0xFF);
    r.a[0] = 0x9750;
    text_start(m, r);
}

/// $13A90: C is what $13750 tests. Only C changes, as with `andi/ori #,ccr`.
fn sub_13a90(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x9749) != 0 || m.srb(0x974A) == 3 {
        r.c = true;
        return;
    }
    let v = m.srb(0x9741).wrapping_add(9);
    m.swb(0x9741, v);
    r.c = m.srb(0x9741) >= 0x39;
}

/// The jump tables at $13BA0, $13BAC and $13BB8, indexed by $78BA.w: the targets $13B8E, $13B94 and $13B9A
/// load the byte $41, $42 or $43 into D0.
fn char_from_table(m: &mut Machine, r: &mut Regs, table: u32) {
    let v = m.srw(0x78BA);
    r.dw(0, v);
    d0_double(r);
    let off = m.srw(table.wrapping_add(sx(r.d[0])));
    r.dw(0, off);
    let c = match table.wrapping_add(sx(r.d[0])) {
        0x13B8E => 0x41,
        0x13B94 => 0x42,
        0x13B9A => 0x43,
        a => panic!("${:x} table jumps to ${:x}", table, a),
    };
    r.db(0, c);
}

/// $13AC0: copies bytes from $1E000 + $9746.w to A0 until D0.b plain bytes went through or a stop code.
fn sub_13ac0(m: &mut Machine, r: &mut Regs) {
    m.swb(0x9748, r.d[0] as u8);
    m.swb(0x974A, 0);
    r.d[1] = 0;
    r.d[0] = r.d[1];
    r.a[1] = 0x1E000;
    let v = m.srw(0x9746);
    r.dw(0, v);
    r.a[1] = r.a[1].wrapping_add(r.d[0]);
    loop {
        // $13AE0
        let v = m.srb(r.a[1]);
        r.a[1] = r.a[1].wrapping_add(1);
        r.db(0, v);
        let n = m.srw(0x9746).wrapping_add(1);
        m.sww(0x9746, n);
        match v {
            0xFF => {
                m.swb(0x9749, 1);
                return;
            }
            0xF2 => {
                m.swb(0x974A, 1);
                return;
            }
            0xF4 => {
                m.swb(0x97CC, 2);
                continue;
            }
            0xF6 => {
                m.swb(0x974A, 3);
                return;
            }
            0xEC => char_from_table(m, r, 0x13BA0),
            0xEE => char_from_table(m, r, 0x13BAC),
            0xF0 => char_from_table(m, r, 0x13BB8),
            _ if v >= 0xF8 => {
                m.swb(r.a[0], 0xFE);
                r.a[0] = r.a[0].wrapping_add(1);
                r.db(0, (r.d[0] as u8) & 7);
                m.swb(0x9745, r.d[0] as u8);
                m.swb(r.a[0], r.d[0] as u8);
                r.a[0] = r.a[0].wrapping_add(1);
                continue;
            }
            _ => {}
        }
        // $13B2A
        m.swb(r.a[0], r.d[0] as u8);
        r.a[0] = r.a[0].wrapping_add(1);
        r.d[1] = r.d[1].wrapping_add(1);
        if (r.d[1] as u8) >= m.srb(0x9748) {
            return;
        }
    }
}

/// $13BC8: the text printer's tick, following the byte stream at the pointer in $9730.
pub fn text_tick(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("text_tick", super::cycles::TEXT_TICK);
    text_tick_own(m, r);
    m.sub_leave("text_tick", caller);
}

fn text_tick_own(m: &mut Machine, r: &mut Regs) {
    text_run(m, r, 0x13BC8);
}

/// $13CD8: nothing in the program reaches this code; it is part of the printer's loop.
pub fn text_13cd8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("text_13cd8", super::cycles::TEXT_13CD8);
    text_13cd8_own(m, r);
    m.sub_leave("text_13cd8", caller);
}

fn text_13cd8_own(m: &mut Machine, r: &mut Regs) {
    text_run(m, r, 0x13CD8);
}

/// The body of $13BC8, as a `match` on the 68k addresses of its labels.
fn text_run(m: &mut Machine, r: &mut Regs, mut pc: u32) {
    let mut fast_budget = 3i32;
    loop {
        pc = match pc {
            0x13BC8 => {
                m.swb(0x9729, 0);
                r.a[0] = m.srl(0x9730);
                if m.srb(0x972C) != 0 {
                    0x13D08
                } else if m.srb(0x9720) == 0 {
                    0x13D08
                } else {
                    0x13BE8
                }
            }
            0x13BE8 => {
                // the port's fast text: delays of a frame or two go, longer ones are the script's pauses
                if m.text_speed == 1 && m.srb(0x9721) != 0 && m.srb(0x9722) <= 2 && fast_budget > 0 {
                    fast_budget -= 1;
                    m.swb(0x9721, 0);
                }
                if m.srb(0x9721) != 0 {
                    let v = m.srb(0x9721).wrapping_sub(1);
                    m.swb(0x9721, v);
                    0x13D08
                } else {
                    0x13BFA
                }
            }
            0x13BFA => {
                let v = m.srb(0x9722);
                // the port's slow text: half the pace, the script's pauses as they are
                let v = if m.text_speed == 2 && (1..=2).contains(&v) { v * 2 } else { v };
                m.swb(0x9721, v);
                r.d[0] = 0;
                let v = m.srb(r.a[0]);
                r.a[0] = r.a[0].wrapping_add(1);
                r.db(0, v);
                match v {
                    0xFF => {
                        m.swb(0x9720, 0);
                        0x13D08
                    }
                    0xFE => {
                        let v = m.srb(r.a[0]);
                        r.a[0] = r.a[0].wrapping_add(1);
                        m.swb(0x9723, v);
                        0x13BFA
                    }
                    0xFD => {
                        // $13CE2
                        let v = m.srb(0x972B).wrapping_add(9);
                        m.swb(0x972B, v);
                        m.swb(0x972A, 0x18);
                        0x13CF2
                    }
                    0xFC => {
                        let v = m.srb(r.a[0]);
                        m.swb(0x9722, v);
                        let v = m.srb(r.a[0]);
                        r.a[0] = r.a[0].wrapping_add(1);
                        m.swb(0x9721, v);
                        0x13BE8
                    }
                    0xF9 => {
                        let v = m.srb(r.a[0]);
                        r.a[0] = r.a[0].wrapping_add(1);
                        m.swb(0x972F, v);
                        0x13BFA
                    }
                    0xFB => {
                        let v = m.srb(r.a[0]);
                        r.a[0] = r.a[0].wrapping_add(1);
                        m.swb(0x972A, v);
                        let v = m.srb(r.a[0]);
                        r.a[0] = r.a[0].wrapping_add(1);
                        m.swb(0x972B, v);
                        0x13BFA
                    }
                    0xFA => {
                        let v = m.srb(r.a[0]);
                        r.a[0] = r.a[0].wrapping_add(1);
                        m.swb(0x972D, v);
                        let v = m.srb(r.a[0]);
                        r.a[0] = r.a[0].wrapping_add(1);
                        m.swb(0x972E, v);
                        m.swb(0x972C, 1);
                        0x13D08
                    }
                    0xF8 => {
                        let v = m.srw(r.a[0]);
                        r.a[0] = r.a[0].wrapping_add(2);
                        m.sww(0x13BC4, v);
                        0x13BFA
                    }
                    0xF7 => {
                        let v = m.srb(r.a[0]);
                        r.a[0] = r.a[0].wrapping_add(1);
                        m.swb(0x9728, v);
                        0x13BFA
                    }
                    // `cmpi.b #$20,d0` `bpl` then `cmpi.b #0,d0` `bpl`: these are N tests on the byte results,
                    // so $00-$1F go to $13CF2; $20-$9F take the first branch and $A0-$F6 pass both tests
                    _ if v.wrapping_sub(0x20) & 0x80 != 0 && v & 0x80 == 0 => 0x13CF2,
                    _ => {
                        // $13C5A
                        r.d[1] = 0;
                        r.db(1, r.d[0] as u8);
                        r.db(1, (r.d[1] as u8).wrapping_sub(0x20));
                        m.auto_glyphs += 1;
                        if m.text_capture {
                            let e = TextEvent::Glyph { code: v, x: m.prg_ram[0x972A], y: m.prg_ram[0x972B], colour: m.prg_ram[0x9723] };
                            m.text_events.push(e);
                        }
                        let a0 = r.a[0];
                        glyph_address(m, r);
                        glyph_draw(m, r);
                        glyph_advance(m, r);
                        r.a[0] = a0;
                        0x13BE8
                    }
                }
            }
            0x13CD8 => {
                let v = m.srb(0x972A).wrapping_add(8);
                m.swb(0x972A, v);
                0x13BFA
            }
            0x13CF2 => {
                r.db(0, (r.d[0] as u8).wrapping_add(r.d[0] as u8));
                r.db(0, (r.d[0] as u8).wrapping_add(r.d[0] as u8));
                let v = m.srb(0x9725);
                r.db(0, (r.d[0] as u8).wrapping_add(v));
                m.swb(0x9725, r.d[0] as u8);
                r.a[0] = r.a[0].wrapping_add(1);
                0x13BFA
            }
            0x13D08 => {
                m.swl(0x9730, r.a[0]);
                if m.srb(0x9729) != 0 {
                    sub_13f46(m, r);
                }
                return;
            }
            a => panic!("text printer at ${:x}", a),
        };
    }
}

/// $13D1C: queues command $16 and waits for $9B44 to be cleared.
pub fn sub_13d1c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_13d1c", super::cycles::SUB_13D1C);
    sub_13d1c_own(m, r);
    m.sub_leave("sub_13d1c", caller);
}

fn sub_13d1c_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x9B40);
    r.dw(0, v);
    r.a[1] = 0x9940;
    r.a[1] = r.a[1].wrapping_add(sx(r.d[0]));
    m.sww(r.a[1], 0x16);
    r.a[1] = r.a[1].wrapping_add(2);
    let v = m.srw(0x9B40).wrapping_add(2);
    m.sww(0x9B40, v);
    m.sww(0x9B40, 0);
    m.swb(0x9B44, 1);
    while m.srb(0x9B44) != 0 {}
}

/// $13D4E: fills the table at $BD000 and the area at $BE000, passing both to $E322.
pub fn text_clear(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("text_clear", super::cycles::TEXT_CLEAR);
    text_clear_own(m, r);
    m.sub_leave("text_clear", caller);
}

fn text_clear_own(m: &mut Machine, r: &mut Regs) {
    m.auto_glyphs = 0;
    if m.text_capture {
        m.text_events.push(TextEvent::Clear);
    }
    r.a[6] = 0xBD000;
    r.d[4] = 0x8000;
    r.dw(2, 0xFE);
    loop {
        m.sww(r.a[6], r.d[4] as u16);
        r.a[6] = r.a[6].wrapping_add(2);
        r.dw(4, (r.d[4] as u16).wrapping_add(1));
        if !r.dbf(2) {
            break;
        }
    }
    m.sww(r.a[6], 0x8000);
    r.a[5] = 0x23D000;
    r.d[6] = 0;
    r.dw(6, 0xEC80);
    r.a[6] = r.d[6];
    r.d[6] = 2;
    r.d[7] = 0;
    r.dw(7, 0x200);
    call_sub(m, r, 0xE322);
    text_clear_area(m, r);
}

/// $13D84: entered from $EC0E as well.
pub fn text_clear_area(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("text_clear_area", super::cycles::TEXT_CLEAR_AREA);
    text_clear_area_own(m, r);
    m.sub_leave("text_clear_area", caller);
}

fn text_clear_area_own(m: &mut Machine, r: &mut Regs) {
    m.swb(0x9720, 0);
    r.a[6] = 0xBE000;
    r.dw(2, 0x7F7);
    r.d[3] = 0;
    loop {
        m.swl(r.a[6], r.d[3]);
        r.a[6] = r.a[6].wrapping_add(4);
        if !r.dbf(2) {
            break;
        }
    }
    r.d[3] = 0x77777777;
    r.dw(2, 7);
    loop {
        m.swl(r.a[6], r.d[3]);
        r.a[6] = r.a[6].wrapping_add(4);
        if !r.dbf(2) {
            break;
        }
    }
    m.swb(0xB642E, 1);
    r.a[5] = 0x23FFE0;
    r.d[6] = 0;
    r.dw(6, 0x1FE0);
    r.a[6] = r.d[6];
    r.d[6] = 2;
    r.d[7] = 0;
    r.dw(7, 0x20);
    call_sub(m, r, 0xE322);
}

/// $13DD0: starts the printer on the text at A0.
pub fn text_start(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("text_start", super::cycles::TEXT_START);
    text_start_own(m, r);
    m.sub_leave("text_start", caller);
}

fn text_start_own(m: &mut Machine, r: &mut Regs) {
    if m.text_capture {
        m.text_events.push(TextEvent::Start(r.a[0]));
    }
    m.swl(0x9730, r.a[0]);
    m.swb(0x9722, 0);
    m.swb(0x9721, 0);
    m.swb(0x9720, 1);
}

/// $13DEC: queues command 5 with the pointer in A0.
pub fn sub_13dec(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_13dec", super::cycles::SUB_13DEC);
    sub_13dec_own(m, r);
    m.sub_leave("sub_13dec", caller);
}

fn sub_13dec_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x9B40);
    r.dw(0, v);
    r.a[1] = 0x9940;
    r.a[1] = r.a[1].wrapping_add(sx(r.d[0]));
    m.sww(r.a[1], 5);
    r.a[1] = r.a[1].wrapping_add(2);
    m.swl(r.a[1], r.a[0]);
    r.a[1] = r.a[1].wrapping_add(4);
    let v = m.srw(0x9B40).wrapping_add(6);
    m.sww(0x9B40, v);
}

/// $13E0A: queues command $1C with the word in D0 and waits for $9B44 to be cleared. D1 and A1 are saved.
pub fn sub_13e0a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_13e0a", super::cycles::SUB_13E0A);
    sub_13e0a_own(m, r);
    m.sub_leave("sub_13e0a", caller);
}

fn sub_13e0a_own(m: &mut Machine, r: &mut Regs) {
    let (d1, a1) = (r.d[1], r.a[1]);
    let v = m.srw(0x9B40);
    r.dw(1, v);
    r.a[1] = 0x9940;
    r.a[1] = r.a[1].wrapping_add(sx(r.d[1]));
    m.sww(r.a[1], 0x1C);
    r.a[1] = r.a[1].wrapping_add(2);
    m.sww(r.a[1], r.d[0] as u16);
    r.a[1] = r.a[1].wrapping_add(2);
    let v = m.srw(0x9B40).wrapping_add(4);
    m.sww(0x9B40, v);
    r.d[1] = d1;
    r.a[1] = a1;
    m.sww(0x9B40, 0);
    m.swb(0x9B44, 1);
    while m.srb(0x9B44) != 0 {}
}

/// $13E46: with $9728 set, D5.b + 1 for the characters $11 and $29 in D1.b.
fn sub_13e46(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x9728) == 0 {
        return;
    }
    if r.d[1] as u8 == 0x11 || r.d[1] as u8 == 0x29 {
        r.db(5, (r.d[5] as u8).wrapping_add(1));
    }
}

/// $13E5E: A6 = address in the area at $BE000 of the position in $972A, $972B.
fn glyph_address(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(0x972A);
    r.db(5, v);
    sub_13e46(m, r);
    r.db(3, r.d[5] as u8);
    r.dw(5, (r.d[5] as u16) & 7);
    r.dw(5, (r.d[5] as u16) >> 1);
    r.dw(3, (r.d[3] as u16) & 0xF8);
    r.dw(3, (r.d[3] as u16).wrapping_add(r.d[3] as u16));
    r.dw(3, (r.d[3] as u16).wrapping_add(r.d[3] as u16));
    r.dw(5, (r.d[5] as u16).wrapping_add(r.d[3] as u16));
    let v = m.srb(0x972B);
    r.db(2, v);
    r.db(3, r.d[2] as u8);
    r.dw(2, (r.d[2] as u16) & 7);
    r.dw(2, (r.d[2] as u16).wrapping_add(r.d[2] as u16));
    r.dw(2, (r.d[2] as u16).wrapping_add(r.d[2] as u16));
    r.dw(5, (r.d[5] as u16).wrapping_add(r.d[2] as u16));
    r.dw(3, (r.d[3] as u16) & 0xF8);
    r.dw(3, (r.d[3] as u16) << 7);
    r.dw(5, (r.d[5] as u16).wrapping_add(r.d[3] as u16));
    r.a[6] = 0xBE000;
    r.a[6] = r.a[6].wrapping_add(sx(r.d[5]));
}

/// $13E9C: draws the 8x8 bitmap number D1.w of the table at $14B7C at A6, in 4-bit pixels of colour $9723.
fn glyph_draw(m: &mut Machine, r: &mut Regs) {
    r.d[4] = 0;
    let v = m.srb(0x972B);
    r.db(4, v);
    r.db(5, r.d[4] as u8);
    r.db(5, (r.d[5] as u8).wrapping_add(7));
    r.db(4, (r.d[4] as u8) >> 3);
    r.db(5, (r.d[5] as u8) >> 3);
    m.sset(0x9729, (r.d[4] & 7) as u8);
    m.sset(0x9729, (r.d[5] & 7) as u8);
    r.a[5] = 0x14B7C;
    // movem.l d1 around the shift: the shifted value is only used as the index
    r.a[5] = r.a[5].wrapping_add(((r.d[1] as u16) << 3) as i16 as i32 as u32);
    let v = m.srb(0x9723);
    r.db(6, v);
    r.db(7, r.d[6] as u8);
    r.db(7, (r.d[7] as u8) << 4);
    r.dw(2, 7);
    let v = m.srb(0x972B);
    r.db(4, v);
    r.dw(4, (r.d[4] as u16) & 7);
    r.dw(4, (r.d[4] as u16).wrapping_sub(1));
    loop {
        // $13EE6
        r.dw(4, (r.d[4] as u16).wrapping_add(1));
        r.a[4] = r.a[6];
        r.dw(3, 7);
        let v = m.srb(0x972A);
        r.db(5, v);
        sub_13e46(m, r);
        r.dw(5, (r.d[5] as u16) & 7);
        r.dw(5, (r.d[5] as u16).wrapping_sub(1));
        loop {
            // $13EFE
            r.dw(5, (r.d[5] as u16).wrapping_add(1));
            if m.stst(r.a[5], (r.d[3] & 7) as u8) {
                if r.d[5] & 1 != 0 {
                    let v = m.srb(r.a[4]) & 0xF0;
                    m.swb(r.a[4], v);
                    let v = m.srb(r.a[4]) | r.d[6] as u8;
                    m.swb(r.a[4], v);
                } else {
                    let v = m.srb(r.a[4]) & 0x0F;
                    m.swb(r.a[4], v);
                    let v = m.srb(r.a[4]) | r.d[7] as u8;
                    m.swb(r.a[4], v);
                }
            }
            if r.d[5] & 1 != 0 {
                r.a[4] = r.a[4].wrapping_add(1);
            }
            if r.d[5] as u8 == 7 {
                r.a[4] = r.a[4].wrapping_add(0x1C);
            }
            if !r.dbf(3) {
                break;
            }
        }
        r.a[5] = r.a[5].wrapping_add(1);
        r.a[6] = r.a[6].wrapping_add(4);
        if r.d[4] as u8 == 7 {
            r.a[6] = r.a[6].wrapping_add(0x3E0);
        }
        if !r.dbf(2) {
            break;
        }
    }
}

/// $13F46: passes the rows marked in the bits of $9729 to $E322. With $9729 = 0 it never returns, as the original.
fn sub_13f46(m: &mut Machine, r: &mut Regs) {
    r.d[6] = 0xFFFFFFFF;
    loop {
        r.d[6] = r.d[6].wrapping_add(1);
        if m.stst(0x9729, (r.d[6] & 7) as u8) {
            break;
        }
    }
    r.d[7] = 8;
    loop {
        r.d[7] = r.d[7].wrapping_sub(1);
        if m.stst(0x9729, (r.d[7] & 7) as u8) {
            break;
        }
    }
    r.d[7] = r.d[7].wrapping_sub(r.d[6]);
    r.d[7] = r.d[7].wrapping_add(1);
    r.db(5, 0xA);
    r.d[6] = r.d[6].wrapping_shl(r.d[5] & 0x3F);
    r.d[7] = r.d[7].wrapping_shl(r.d[5] & 0x3F);
    r.a[5] = 0x23E000;
    r.a[5] = r.a[5].wrapping_add(r.d[6]);
    r.d[5] = 0;
    r.dw(5, 0);
    r.a[6] = r.d[5];
    r.a[6] = r.a[6].wrapping_add(r.d[6]);
    r.d[6] = 2;
    call_sub(m, r, 0xE322);
}

/// $13F86: moves $972A on by 9 when $9728 is set, else by the width in the table at $14EAC.
fn glyph_advance(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x9728) != 0 {
        r.db(0, 9);
    } else {
        r.a[5] = 0x14EAC;
        r.a[5] = r.a[5].wrapping_add(sx(r.d[1]));
        r.d[0] = 0;
        let v = m.srb(r.a[5]);
        r.db(0, v);
    }
    let v = m.srb(0x972A).wrapping_add(r.d[0] as u8);
    m.swb(0x972A, v);
}

/// $13FAA: D0.w = byte number D0.w of the table at $13FEC; unless it is $FF, sets $7891 to 1.
pub fn sub_13faa(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_13faa", super::cycles::SUB_13FAA);
    sub_13faa_own(m, r);
    m.sub_leave("sub_13faa", caller);
}

fn sub_13faa_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x13FEC;
    let v = m.srb(r.a[0].wrapping_add(sx(r.d[0])));
    r.db(0, v);
    r.dw(0, (r.d[0] as u16) & 0xFF);
    if r.d[0] as u8 != 0xFF {
        m.swb(0x7891, 1);
    }
}

/// $13FC6: D0.w = byte number D0.w of the table at $13FEC; unless it is $FF, calls $F68E with $78BC set.
pub fn sub_13fc6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_13fc6", super::cycles::SUB_13FC6);
    sub_13fc6_own(m, r);
    m.sub_leave("sub_13fc6", caller);
}

fn sub_13fc6_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x13FEC;
    let v = m.srb(r.a[0].wrapping_add(sx(r.d[0])));
    r.db(0, v);
    r.dw(0, (r.d[0] as u16) & 0xFF);
    if r.d[0] as u8 != 0xFF {
        m.swb(0x78BC, 1);
        call_sub(m, r, 0xF68E);
        m.swb(0x78BC, 0);
    }
}

/// $1449A: calls $F696 with the word at A0, then sets two words at $7A50 from the table at $144C6, indexed by
/// the word at A0 + 2.
pub fn sub_1449a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sub_1449a", super::cycles::SUB_1449A);
    sub_1449a_own(m, r);
    m.sub_leave("sub_1449a", caller);
}

fn sub_1449a_own(m: &mut Machine, r: &mut Regs) {
    let a0 = r.a[0];
    let v = m.srw(r.a[0]);
    r.dw(0, v);
    call_sub(m, r, 0xF696);
    r.a[0] = a0;
    let v = m.srw(r.a[0].wrapping_add(2));
    r.dw(0, v);
    r.dw(0, (r.d[0] as u16) << 2);
    r.a[0] = 0x144C6;
    r.a[1] = 0x7A50;
    let v = m.srw(r.a[0].wrapping_add(sx(r.d[0])));
    m.sww(r.a[1].wrapping_add(6), v);
    let v = m.srw(r.a[0].wrapping_add(sx(r.d[0])).wrapping_add(2));
    m.sww(r.a[1].wrapping_add(0xA), v);
}

pub const TABLE: &[Native] = &[
    Native { pc: 0x135B2, name: "state_tick", f: state_tick, flags: 0, blocking: false },
    Native { pc: 0x1398E, name: "sub_1398e", f: sub_1398e, flags: 0, blocking: true },
    Native { pc: 0x13BC8, name: "text_tick", f: text_tick, flags: 0, blocking: false },
    Native { pc: 0x13CD8, name: "text_13cd8", f: text_13cd8, flags: 0, blocking: false },
    Native { pc: 0x13D1C, name: "sub_13d1c", f: sub_13d1c, flags: 0, blocking: true },
    Native { pc: 0x13D4E, name: "text_clear", f: text_clear, flags: 0, blocking: false },
    Native { pc: 0x13D84, name: "text_clear_area", f: text_clear_area, flags: 0, blocking: false },
    Native { pc: 0x13DD0, name: "text_start", f: text_start, flags: 0, blocking: false },
    Native { pc: 0x13DEC, name: "sub_13dec", f: sub_13dec, flags: 0, blocking: false },
    Native { pc: 0x13E0A, name: "sub_13e0a", f: sub_13e0a, flags: 0, blocking: true },
    Native { pc: 0x13FAA, name: "sub_13faa", f: sub_13faa, flags: 0, blocking: false },
    Native { pc: 0x13FC6, name: "sub_13fc6", f: sub_13fc6, flags: 0, blocking: false },
    Native { pc: 0x1449A, name: "sub_1449a", f: sub_1449a, flags: 0, blocking: false },
];
