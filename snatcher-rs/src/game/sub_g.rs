//! Sub CPU program, $14A52 up to $15F18: a state routine, save/restore of game state to $9C00.., and the sound
//! driver (jump slots at $150E8, tick at $15106 called from the level 3 interrupt, PCM chip at $FF0000).
//! Functions are named after the address of the routine they replace.

use super::{call_sub, Native, S};
use crate::cpu::Regs;
use crate::hw::Machine;

/// `n(base,Xn.w)`
#[inline]
fn ix(base: u32, disp: u32, i: u32) -> u32 {
    base.wrapping_add(disp).wrapping_add(i as u16 as i16 as i32 as u32)
}
/// Low word of a data register.
#[inline]
fn w(r: &Regs, n: usize) -> u16 {
    r.d[n] as u16
}
/// Low byte of a data register.
#[inline]
fn b(r: &Regs, n: usize) -> u8 {
    r.d[n] as u8
}
/// `addq.b #n,addr` / `subq.b` with a negative n.
#[inline]
fn add_b(m: &mut Machine, a: u32, n: u8) {
    let v = m.srb(a).wrapping_add(n);
    m.swb(a, v);
}
/// `addq.w #1,addr`
#[inline]
fn inc_w(m: &mut Machine, a: u32) {
    let v = m.srw(a).wrapping_add(1);
    m.sww(a, v);
}
/// `move.b v,(An)+`
#[inline]
fn put_b(m: &mut Machine, r: &mut Regs, an: usize, v: u8) {
    m.swb(r.a[an], v);
    r.a[an] = r.a[an].wrapping_add(1);
}
/// `move.w v,(An)+`
#[inline]
fn put_w(m: &mut Machine, r: &mut Regs, an: usize, v: u16) {
    m.sww(r.a[an], v);
    r.a[an] = r.a[an].wrapping_add(2);
}
/// `move.l v,(An)+`
#[inline]
fn put_l(m: &mut Machine, r: &mut Regs, an: usize, v: u32) {
    m.swl(r.a[an], v);
    r.a[an] = r.a[an].wrapping_add(4);
}
/// `move.b (An)+,x`
#[inline]
fn get_b(m: &mut Machine, r: &mut Regs, an: usize) -> u8 {
    let v = m.srb(r.a[an]);
    r.a[an] = r.a[an].wrapping_add(1);
    v
}
/// `move.w (An)+,x`
#[inline]
fn get_w(m: &mut Machine, r: &mut Regs, an: usize) -> u16 {
    let v = m.srw(r.a[an]);
    r.a[an] = r.a[an].wrapping_add(2);
    v
}
/// `bsr $16672`: the delay after a PCM register write.
#[inline]
fn delay(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x16672);
}

/// `move.b` of a byte to `disp(a0,d3.w)`
#[inline]
fn wr_ch_b(m: &mut Machine, r: &Regs, disp: u32, v: u8) {
    m.swb(ix(r.a[0], disp, r.d[3]), v);
}
/// `move.w` of a word to `disp(a0,d3.w)`
#[inline]
fn wr_ch_w(m: &mut Machine, r: &Regs, disp: u32, v: u16) {
    m.sww(ix(r.a[0], disp, r.d[3]), v);
}
/// Byte read of `disp(a0,d3.w)`
#[inline]
fn rd_ch_b(m: &mut Machine, r: &Regs, disp: u32) -> u8 {
    m.srb(ix(r.a[0], disp, r.d[3]))
}
/// Word read of `disp(a0,d3.w)`
#[inline]
fn rd_ch_w(m: &mut Machine, r: &Regs, disp: u32) -> u16 {
    m.srw(ix(r.a[0], disp, r.d[3]))
}

/// `move.l d1,d3` `lsl.w #6,d3`
#[inline]
fn d3_from_d1(r: &mut Regs) {
    r.d[3] = r.d[1];
    r.dw(3, w(r, 3) << 6);
}

/// $14A52: state routine, jump table on $7844.w.
pub fn s14a52(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s14a52", super::cycles::S14A52);
    s14a52_own(m, r);
    m.sub_leave("s14a52", caller);
}

fn s14a52_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7844);
    r.dw(0, v);
    r.dw(0, w(r, 0).wrapping_add(w(r, 0)));
    let off = m.srw(ix(0x14A60, 0, r.d[0]));
    r.dw(0, off);
    match off {
        // $14A68
        0x08 => {
            let v = m.srw(0x7848);
            r.dw(0, v);
            r.dw(0, w(r, 0) & 0x1F);
            if w(r, 0) != 0 {
                return;
            }
            call_sub(m, r, 0xE2FE);
            r.dw(0, w(r, 0) & 0xFF00);
            if w(r, 0) != 0 && w(r, 0) != 0x500 {
                call_sub(m, r, 0xE31A);
                return;
            }
            let v = m.srw(0x7852);
            r.dw(1, v);
            r.dw(1, w(r, 1).wrapping_add(w(r, 1)));
            let v = m.srw(ix(0x14AA0, 0, r.d[1]));
            r.dw(1, v);
            r.a[1] = 0x28000;
            call_sub(m, r, 0xD7EA);
            inc_w(m, 0x7844);
        }
        // $14AA4
        0x44 => {
            let v = m.srw(0x7848);
            r.dw(0, v);
            r.dw(0, w(r, 0) & 0x1F);
            if w(r, 0) != 0 {
                return;
            }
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
            r.db(0, b(r, 0) & 0xD);
            if b(r, 0) != 0 {
                return;
            }
            m.sww(0x787E, 0);
            m.sww(0x7896, 0xFFFF);
            inc_w(m, 0x7844);
        }
        // $14ADC
        0x7C => {
            r.a[0] = m.srl(0x28008);
            call_sub(m, r, r.a[0]);
            let v = m.srw(0x7846);
            if v & 0x8000 != 0 {
                // $14B04
                m.sww(0x7846, 0);
                m.sww(0x784E, 0xA);
                inc_w(m, 0x7844);
                r.a[1] = 0x14B1C;
                call_sub(m, r, 0xE41A);
                return;
            }
            if v == 0 {
                return;
            }
            if m.srw(0x7852) == 0 {
                inc_w(m, 0x7852);
                m.sww(0x7846, 0);
            }
            call_sub(m, r, 0xEEB6);
            m.sww(0x7844, 0);
        }
        // $14B20
        0xC0 => {
            let v = m.srw(0x784E).wrapping_sub(1);
            m.sww(0x784E, v);
            if v == 0 {
                m.sww(0x7846, 0xFFFF);
                call_sub(m, r, 0xF5E8);
                m.sww(0x7844, 0);
                return;
            }
            if m.srw(0x784E) == 1 {
                r.a[1] = 0x14B4E;
                call_sub(m, r, 0xE81A);
            }
        }
        n => panic!("$14A52: jump table offset {:x}", n),
    }
}

/// $14F12: copies state to $9C02.., then goes on into $14F70.
pub fn s14f12(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s14f12", super::cycles::S14F12);
    s14f12_own(m, r);
    m.sub_leave("s14f12", caller);
}

fn s14f12_own(m: &mut Machine, r: &mut Regs) {
    r.a[1] = 0x9C02;
    let v = m.srl(0x79EA);
    put_l(m, r, 1, v);
    let v = m.srw(0x79F0);
    put_w(m, r, 1, v);
    let v = m.srw(0x7988);
    put_w(m, r, 1, v);
    let v = m.srw(0x78BA);
    r.dw(0, v);
    r.db(0, b(r, 0) & 7);
    if m.srw(0x78B8) != 0 {
        r.d[0] |= 0x40;
    }
    if m.srw(0x78A2) != 0 {
        r.d[0] |= 0x80;
    }
    m.swb(r.a[1], b(r, 0));
    r.a[1] = 0x9C0C;
    let v = m.srw(0x980C);
    put_w(m, r, 1, v);
    r.d[0] = 0;
    r.a[0] = 0x98E0;
    call_sub(m, r, 0x107DC);
    if r.z {
        let v = m.srw(0x9800);
        r.dw(7, v);
    }
    put_w(m, r, 1, w(r, 7));
    r.a[0] = 0x98D8;
    let v = m.srl(r.a[0]);
    r.a[0] = r.a[0].wrapping_add(4);
    put_l(m, r, 1, v);
    let v = m.srl(r.a[0]);
    m.swl(r.a[1], v);
    s14f70(m, r);
}

/// $14F70: copies state to $9C18.. and a status byte per $7A00 entry to $9C20...
pub fn s14f70(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s14f70", super::cycles::S14F70);
    s14f70_own(m, r);
    m.sub_leave("s14f70", caller);
}

fn s14f70_own(m: &mut Machine, r: &mut Regs) {
    r.a[1] = 0x9C18;
    let v = m.srw(0x980A);
    put_w(m, r, 1, v);
    let v = m.srw(0x15120);
    put_w(m, r, 1, v);
    let v = m.srb(0x980E);
    put_b(m, r, 1, v);
    let v = m.srw(0x79EE);
    r.dw(0, v);
    r.db(0, b(r, 0) & 0xF);
    let v = m.srw(0x79FE);
    r.dw(2, v);
    r.db(2, b(r, 2) & 3);
    r.db(2, b(r, 2) << 4);
    r.db(0, b(r, 0) | b(r, 2));
    if m.srb(0x1512A) != 0 {
        r.d[0] |= 0x40;
    }
    if m.srb(0x7890) != 0 {
        r.d[0] |= 0x80;
    }
    m.swb(r.a[1], b(r, 0));
    r.a[0] = 0x7A00;
    r.a[1] = 0x9C20;
    r.d[7] = 0x3F;
    loop {
        r.d[0] = 0;
        if m.srw(r.a[0]) != 0 {
            r.d[0] |= 0x80;
            if m.srb(r.a[0].wrapping_add(0x4E)) & 0x80 != 0 {
                r.d[0] |= 0x40;
            } else {
                let v = m.srb(r.a[0].wrapping_add(0x25));
                r.db(1, v);
                r.db(1, b(r, 1) & 3);
                r.db(0, b(r, 0) | b(r, 1));
                let v = m.srb(r.a[0].wrapping_add(0x24));
                r.db(1, v);
                r.db(1, b(r, 1) & 0xC);
                r.db(0, b(r, 0) | b(r, 1));
                if m.stst(r.a[0].wrapping_add(0x4E), 0) {
                    r.d[0] |= 0x10;
                }
                if m.srb(r.a[0].wrapping_add(0x26)) != 0 {
                    r.d[0] |= 0x20;
                }
            }
        }
        put_b(m, r, 1, b(r, 0));
        r.a[0] = r.a[0].wrapping_add(0x50);
        if !r.dbf(7) {
            break;
        }
    }
}

/// $1500E: reads back the $9C18 block, appending words to the list at A5.
pub fn s1500e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s1500e", super::cycles::S1500E);
    s1500e_own(m, r);
    m.sub_leave("s1500e", caller);
}

fn s1500e_own(m: &mut Machine, r: &mut Regs) {
    r.a[1] = 0x9C18;
    let v = get_w(m, r, 1);
    r.dw(7, v);
    let v = get_w(m, r, 1);
    r.dw(6, v);
    r.dw(0, w(r, 7));
    call_sub(m, r, 0x1761C);
    if w(r, 6) != 0xFFFF {
        put_w(m, r, 5, 0xD);
        put_w(m, r, 5, w(r, 6));
        put_w(m, r, 5, 0xA);
    }
    r.dw(0, w(r, 7));
    r.dw(0, w(r, 0) & 0xFF);
    put_w(m, r, 5, 0x20);
    put_w(m, r, 5, w(r, 0));
    m.sww(0x980A, w(r, 7));
    let v = get_b(m, r, 1);
    r.db(0, v);
    if v != 0 {
        put_w(m, r, 5, 7);
        put_w(m, r, 5, w(r, 0));
    }
    r.d[0] = 0;
    let v = m.srb(r.a[1]);
    r.db(0, v);
    if v & 0x80 != 0 {
        m.swb(0x7890, 1);
    }
    r.dw(2, w(r, 0));
    r.dw(3, w(r, 0));
    r.db(0, b(r, 0) & 0xF);
    m.sww(0x79EE, w(r, 0));
    r.db(2, b(r, 2) >> 4);
    r.db(2, b(r, 2) & 3);
    m.sww(0x79FE, w(r, 2));
    r.db(3, b(r, 3).rotate_left(2));
    r.db(3, b(r, 3) & 1);
    m.swb(0x1512A, b(r, 3));
}

/// $1507A: applies the bytes at $9C20.. to the $7A00 entries.
pub fn s1507a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s1507a", super::cycles::S1507A);
    s1507a_own(m, r);
    m.sub_leave("s1507a", caller);
}

fn s1507a_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x7A00;
    r.a[1] = 0x9C20;
    r.d[7] = 0x3F;
    loop {
        let v = get_b(m, r, 1);
        r.db(0, v);
        if m.srw(r.a[0]) != 0 {
            if b(r, 0) & 0x80 == 0 {
                call_sub(m, r, 0xEEA0);
            } else if b(r, 0) & 0x40 == 0 {
                r.db(1, b(r, 0));
                r.db(1, b(r, 1) & 3);
                let a = r.a[0].wrapping_add(0x25);
                let v = m.srb(a);
                m.swb(a, v & 0xFC);
                let v = m.srb(a);
                m.swb(a, v | b(r, 1));
                r.db(1, b(r, 0));
                r.db(1, b(r, 1) & 0xC);
                let a = r.a[0].wrapping_add(0x24);
                let v = m.srb(a);
                m.swb(a, v & 0xF3);
                let v = m.srb(a);
                m.swb(a, v | b(r, 1));
                let a = r.a[0].wrapping_add(0x4E);
                if b(r, 0) & 0x10 != 0 {
                    m.sset(a, 0);
                } else {
                    m.sclr(a, 0);
                }
                let a = r.a[0].wrapping_add(0x26);
                m.swb(a, if b(r, 0) & 0x20 == 0 { 0xFF } else { 0 });
                add_b(m, a, 1);
            }
        }
        r.a[0] = r.a[0].wrapping_add(0x50);
        if !r.dbf(7) {
            break;
        }
    }
}

/// $150E8: slot, `jmp $165DE`.
pub fn s150e8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s150e8", super::cycles::S150E8);
    s150e8_own(m, r);
    m.sub_leave("s150e8", caller);
}

fn s150e8_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x165DE);
}

/// $1512E: `rts`.
pub fn s1512e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s1512e", super::cycles::S1512E);
    s1512e_own(m, r);
    m.sub_leave("s1512e", caller);
}

fn s1512e_own(_m: &mut Machine, _r: &mut Regs) {}

/// $15130: calls $16364 keeping d0-d3/a0-a1.
pub fn s15130(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15130", super::cycles::S15130);
    s15130_own(m, r);
    m.sub_leave("s15130", caller);
}

fn s15130_own(m: &mut Machine, r: &mut Regs) {
    let (d0, d1, d2, d3, a0, a1) = (r.d[0], r.d[1], r.d[2], r.d[3], r.a[0], r.a[1]);
    call_sub(m, r, 0x16364);
    r.d[0] = d0;
    r.d[1] = d1;
    r.d[2] = d2;
    r.d[3] = d3;
    r.a[0] = a0;
    r.a[1] = a1;
}

/// $1513E: `rts`.
pub fn s1513e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s1513e", super::cycles::S1513E);
    s1513e_own(m, r);
    m.sub_leave("s1513e", caller);
}

fn s1513e_own(_m: &mut Machine, _r: &mut Regs) {}

/// $15140: the tick, from the level 3 interrupt. Skipped while $7F80D or $7F805 is set; keeps d0-d7/a0-a5.
pub fn s15140(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15140", super::cycles::S15140);
    s15140_own(m, r);
    m.sub_leave("s15140", caller);
}

fn s15140_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x7F80D) != 0 {
        return;
    }
    if m.srb(0x7F805) != 0 {
        return;
    }
    m.swb(0x7F805, 1);
    let d = r.d;
    let a = [r.a[0], r.a[1], r.a[2], r.a[3], r.a[4], r.a[5]];
    s158fe(m, r);
    s1573c(m, r);
    call_sub(m, r, 0x160BA);
    s15228(m, r);
    s15674(m, r);
    s151d4(m, r);
    s15e90(m, r);
    call_sub(m, r, 0x15F18);
    r.d = d;
    r.a[..6].copy_from_slice(&a);
    m.swb(0x7F805, 0);
}

/// $1518A: stores D6 - $65000 in the word ring at $7F860, index $7F87A, with $FFFF after it.
pub fn s1518a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s1518a", super::cycles::S1518A);
    s1518a_own(m, r);
    m.sub_leave("s1518a", caller);
}

fn s1518a_own(m: &mut Machine, r: &mut Regs) {
    r.d[6] = r.d[6].wrapping_sub(0x65000);
    r.a[3] = 0x7F860;
    let v = m.srw(0x7F87A);
    r.dw(7, v);
    m.sww(ix(r.a[3], 0, r.d[7]), w(r, 6));
    r.dw(7, w(r, 7).wrapping_add(2));
    if w(r, 7) == 0x1A {
        r.d[7] = 0;
    }
    m.sww(ix(r.a[3], 0, r.d[7]), 0xFFFF);
    m.sww(0x7F87A, w(r, 7));
}

/// $151B8: clears the ring at $7F860 to $FFFF, 13 words.
pub fn s151b8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s151b8", super::cycles::S151B8);
    s151b8_own(m, r);
    m.sub_leave("s151b8", caller);
}

fn s151b8_own(m: &mut Machine, r: &mut Regs) {
    m.sww(0x7F87A, 0);
    r.a[3] = 0x7F860;
    r.dw(0, 0xC);
    loop {
        put_w(m, r, 3, 0xFFFF);
        if !r.dbf(0) {
            break;
        }
    }
}

/// $151D4: channels 1, 0: when bit 2 of the channel byte is set, calls $15BB8 for it.
pub fn s151d4(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s151d4", super::cycles::S151D4);
    s151d4_own(m, r);
    m.sub_leave("s151d4", caller);
}

fn s151d4_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x7F900;
    r.a[1] = 0xFF0000;
    r.d[1] = 1;
    loop {
        d3_from_d1(r);
        if m.stst(ix(r.a[0], 0, r.d[3]), 2) {
            r.a[2] = m.srl(ix(r.a[0], 2, r.d[3]));
            r.d[5] = 0;
            let v = rd_ch_w(m, r, 0xA);
            r.dw(5, v);
            s15bb8(m, r);
            m.sclr(ix(r.a[0], 0, r.d[3]), 2);
            if b(r, 1) == 0 && m.stst(0x1511E, 1) && !m.stst(0x7F900, 0) {
                r.d[6] = m.srl(ix(r.a[0], 2, r.d[3]));
                s1518a(m, r);
            }
        }
        if !r.dbf(1) {
            break;
        }
    }
}

/// $15228: updates the bytes at $7F813-$7F819.
pub fn s15228(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15228", super::cycles::S15228);
    s15228_own(m, r);
    m.sub_leave("s15228", caller);
}

fn s15228_own(m: &mut Machine, _r: &mut Regs) {
    if m.srb(0x1512A) != 0 {
        m.swb(0x7F819, 0x70);
    } else {
        m.swb(0x7F819, 0xFF);
    }
    if m.srb(0x7F815) != 0 {
        m.swb(0x7F813, 0);
        add_b(m, 0x7F816, 1);
        if m.srb(0x7F816) != 1 {
            return;
        }
        m.swb(0x7F816, 0);
        if m.srb(0x7F817) < 3 {
            return;
        }
        add_b(m, 0x7F817, 3u8.wrapping_neg());
        return;
    }
    if m.stst(0x7F813, 0) {
        add_b(m, 0x7F814, 1);
        if m.srb(0x7F814) != 2 {
            return;
        }
        m.swb(0x7F814, 0);
        if m.srb(0x7F817) >= 0x9A {
            add_b(m, 0x7F817, 2u8.wrapping_neg());
            return;
        }
        m.sclr(0x7F813, 0);
        m.swb(0x7F814, 0);
        return;
    }
    if m.stst(0x7F813, 1) {
        add_b(m, 0x7F814, 1);
        if m.srb(0x7F814) != 3 {
            return;
        }
        m.swb(0x7F814, 0);
        if m.srb(0x7F817) != 0xFF {
            add_b(m, 0x7F817, 2);
            return;
        }
        m.sclr(0x7F813, 1);
        m.swb(0x7F814, 0);
    }
}

/// $1530E: slot $150EE, D0.b = number. 0 does nothing, >= $F8 goes to $162E0, else $1535E if below $54000.b.
pub fn s1530e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s1530e", super::cycles::S1530E);
    s1530e_own(m, r);
    m.sub_leave("s1530e", caller);
}

fn s1530e_own(m: &mut Machine, r: &mut Regs) {
    if b(r, 0) == 0 {
        return;
    }
    m.swb(0x7F80D, 1);
    let (d0, d1, d2) = (r.d[0], r.d[1], r.d[2]);
    r.d[0] &= 0xFF;
    m.sww(0x7F84A, w(r, 0));
    if b(r, 0) >= 0xF8 {
        call_sub(m, r, 0x162E0);
    } else if b(r, 0) < m.srb(0x54000) {
        m.sset(0x1511E, 3);
        r.d[2] = 0;
        s1535e(m, r);
    }
    r.d[0] = d0;
    r.d[1] = d1;
    r.d[2] = d2;
    m.swb(0x7F80D, 0);
}

/// $1535E: starts sound D0.b from the table at $54000 on channel D1.b ($FF: channel from the table), keeps d0-d7/a0-a3.
pub fn s1535e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s1535e", super::cycles::S1535E);
    s1535e_own(m, r);
    m.sub_leave("s1535e", caller);
}

fn s1535e_own(m: &mut Machine, r: &mut Regs) {
    let d = r.d;
    let a = [r.a[0], r.a[1], r.a[2], r.a[3]];
    s1535e_body(m, r);
    r.d = d;
    r.a[..4].copy_from_slice(&a);
}

fn s1535e_body(m: &mut Machine, r: &mut Regs) {
    r.d[0] &= 0xFF;
    r.d[6] = 0;
    r.d[7] = 0;
    r.a[0] = 0x7F900;
    r.a[1] = 0xFF0000;
    r.a[2] = 0x54000;
    r.d[3] = r.d[0];
    r.dw(3, w(r, 3) << 4);
    r.a[2] = r.a[2].wrapping_add(r.d[3]);
    r.d[1] &= 0xFF;
    if b(r, 1) != 0xFF {
        if b(r, 1) >= 2 {
            return;
        }
        d3_from_d1(r);
        wr_ch_b(m, r, 1, b(r, 0));
        let v = get_b(m, r, 2);
        r.db(0, v);
        if b(r, 0) < rd_ch_b(m, r, 0x14) {
            return;
        }
        s15e24(m, r);
        m.swb(0x7F807, b(r, 0));
        let v = get_b(m, r, 2);
        wr_ch_b(m, r, 0x15, v);
    } else {
        let v = get_b(m, r, 2);
        m.swb(0x7F807, v);
        let v = get_b(m, r, 2);
        r.db(1, v);
        d3_from_d1(r);
        wr_ch_b(m, r, 1, b(r, 0));
        let v = m.srb(0x7F807);
        r.db(0, v);
        if b(r, 0) < rd_ch_b(m, r, 0x14) {
            return;
        }
        s15e24(m, r);
        wr_ch_b(m, r, 0x15, b(r, 1));
    }
    // $153E0
    r.d[0] = 0;
    let v = get_b(m, r, 2);
    r.db(0, v);
    wr_ch_b(m, r, 0x16, b(r, 0));
    if b(r, 2) != 0 {
        r.d[2] &= 0xFF;
        r.d[0] = (w(r, 0) as u32) * (w(r, 2) as u32);
        r.d[0] >>= 8;
    }
    wr_ch_b(m, r, 0x17, b(r, 0));
    let v = get_b(m, r, 2);
    wr_ch_b(m, r, 0x18, v);
    let v = get_w(m, r, 2);
    wr_ch_w(m, r, 0x1A, v);
    r.a[2] = m.srl(r.a[2]);
    r.a[2] = r.a[2].wrapping_add(0x10);
    m.swl(ix(r.a[0], 2, r.d[3]), r.a[2]);
    s15420(m, r);
    let v = m.srb(0x7F807);
    wr_ch_b(m, r, 0x14, v);
}

/// $15420: programs the two PCM channels of D1, loads the first wave data, clears their bits in $7F802.
pub fn s15420(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15420", super::cycles::S15420);
    s15420_own(m, r);
    m.sub_leave("s15420", caller);
}

fn s15420_own(m: &mut Machine, r: &mut Regs) {
    r.d[4] = r.d[1];
    r.dw(4, w(r, 4).wrapping_add(w(r, 4)));
    r.db(7, b(r, 4));
    s15458(m, r);
    s15466(m, r);
    r.db(7, b(r, 4));
    r.db(7, b(r, 7).wrapping_add(1));
    s15458(m, r);
    s15466(m, r);
    r.d[5] = r.d[1];
    r.dw(5, w(r, 5) << 6);
    r.dw(5, w(r, 5) << 8);
    s15bb8(m, r);
    r.d[5] = r.d[1];
    r.dw(5, w(r, 5).wrapping_add(w(r, 5)));
    m.sclr(0x7F802, (r.d[5] & 7) as u8);
    r.dw(5, w(r, 5).wrapping_add(1));
    m.sclr(0x7F802, (r.d[5] & 7) as u8);
}

/// $15458: PCM control register = $C0 + D7.b.
pub fn s15458(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15458", super::cycles::S15458);
    s15458_own(m, r);
    m.sub_leave("s15458", caller);
}

fn s15458_own(m: &mut Machine, r: &mut Regs) {
    r.db(7, b(r, 7).wrapping_add(0xC0));
    m.swb(r.a[1].wrapping_add(0xF), b(r, 7));
    delay(m, r);
}

/// $15466: writes volume, pan, loop and start registers of the PCM channel selected, from the channel block.
pub fn s15466(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15466", super::cycles::S15466);
    s15466_own(m, r);
    m.sub_leave("s15466", caller);
}

fn s15466_own(m: &mut Machine, r: &mut Regs) {
    r.d[7] = 0;
    let v = rd_ch_b(m, r, 0x17);
    r.db(7, v);
    if m.srb(0x1512A) != 0 {
        r.d[6] = 0;
        r.db(6, 0x70);
        r.d[7] = (w(r, 7) as u32) * (w(r, 6) as u32);
        r.dw(7, w(r, 7) >> 8);
    }
    if b(r, 1) >= 2 {
        r.d[6] = 0;
        let v = m.srb(0x7F817);
        r.db(6, v);
        if b(r, 6) != 0xFF {
            r.d[7] = (w(r, 7) as u32) * (w(r, 6) as u32);
            r.dw(7, w(r, 7) >> 8);
        }
    }
    m.swb(r.a[1].wrapping_add(1), b(r, 7));
    delay(m, r);
    r.d[7] = 0;
    r.d[6] = 0;
    let v = rd_ch_b(m, r, 0x18);
    r.db(7, v);
    r.db(6, b(r, 7));
    r.dw(7, w(r, 7) >> 4);
    r.dw(6, w(r, 6) << 4);
    r.db(7, b(r, 7) | b(r, 6));
    if m.srb(0x7F806) != 0 {
        r.db(6, b(r, 7));
        r.db(7, b(r, 7) & 0xF);
        r.db(6, b(r, 6) >> 4);
        r.db(7, b(r, 7).wrapping_add(b(r, 6)));
        r.db(7, b(r, 7) >> 1);
        r.db(6, b(r, 7));
        r.db(6, b(r, 6) << 4);
        r.db(7, b(r, 7).wrapping_add(b(r, 6)));
    }
    m.swb(r.a[1].wrapping_add(3), b(r, 7));
    delay(m, r);
    let v = rd_ch_b(m, r, 0x1A);
    r.db(7, v);
    m.swb(r.a[1].wrapping_add(7), b(r, 7));
    delay(m, r);
    let v = rd_ch_b(m, r, 0x1B);
    r.db(7, v);
    m.swb(r.a[1].wrapping_add(5), b(r, 7));
    delay(m, r);
    r.dw(6, w(r, 1));
    r.dw(6, w(r, 6) << 6);
    r.db(7, b(r, 6));
    m.swb(r.a[1].wrapping_add(0xD), b(r, 7));
    delay(m, r);
}

/// The original's `bra.b $15552` after the size check: it stops there for ever ("pcm.size_over_error!" follows it).
fn hang(m: &mut Machine) -> ! {
    loop {
        m.sub_delay(40);
    }
}

/// $154F8: slot $150F4, D0.w = number in the table at $50000; keeps d0-d7/a0-a3.
pub fn s154f8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s154f8", super::cycles::S154F8);
    s154f8_own(m, r);
    m.sub_leave("s154f8", caller);
}

fn s154f8_own(m: &mut Machine, r: &mut Regs) {
    let d = r.d;
    let a = [r.a[0], r.a[1], r.a[2], r.a[3]];
    r.d[0] &= 0xFFFF;
    m.sww(0x15120, w(r, 0));
    m.sww(0x7F84C, w(r, 0));
    r.a[2] = 0x50000;
    r.dw(0, w(r, 0) << 3);
    r.a[2] = r.a[2].wrapping_add(r.d[0]);
    let v = get_b(m, r, 2);
    m.swb(0x7F807, v);
    let v = get_b(m, r, 2);
    r.db(1, v);
    m.swb(0x7F811, b(r, 1));
    m.swb(0x7F812, b(r, 1));
    if b(r, 1) == 1 {
        let v = get_b(m, r, 2);
        m.swb(0x7F808, v);
        let v = get_b(m, r, 2);
        m.swb(0x7F809, v);
        r.d[0] = 0;
        let v = get_w(m, r, 2);
        r.dw(0, v);
        r.d[0] = r.d[0].wrapping_add(0x17);
        r.d[1] = 0;
        let v = get_w(m, r, 2);
        r.dw(1, v);
        if w(r, 1) >= 0x35 {
            hang(m);
        }
        m.swb(0x7F80E, 0);
        m.swl(0x7F824, 0);
        r.a[0] = 0x7F828;
        put_l(m, r, 0, 0x65000);
        m.swl(r.a[0], r.d[0]);
        put_l(m, r, 0, r.d[0]);
        m.swl(r.a[0], r.d[1]);
        put_l(m, r, 0, r.d[1]);
        m.swb(0x7F80F, 2);
        m.sset(0x1511E, 2);
    } else {
        let go = if b(r, 1) == 2 {
            m.sclr(0x7F813, 1);
            m.sset(0x7F813, 0);
            m.swb(0x7F814, 0);
            true
        } else {
            b(r, 1) == 0x82
        };
        if go {
            // $155CC
            m.sclr(0x1511E, 3);
            r.a[0] = 0x7F900;
            r.d[1] = 0;
            d3_from_d1(r);
            s15e24(m, r);
            r.d[1] = 1;
            d3_from_d1(r);
            s15e24(m, r);
            m.sww(0x15120, 0xFFFF);
            let v = get_b(m, r, 2);
            m.swb(0x7F808, v);
            let v = get_b(m, r, 2);
            m.swb(0x7F809, v);
            r.d[0] = 0;
            let v = get_w(m, r, 2);
            r.dw(0, v);
            r.d[0] = r.d[0].wrapping_add(0x17);
            r.d[1] = r.d[0];
            r.d[1] = r.d[1].wrapping_add(0x20);
            m.swl(0x7F820, r.d[1]);
            r.d[1] = 0;
            let v = get_w(m, r, 2);
            r.dw(1, v);
            r.dw(2, w(r, 1));
            if w(r, 2) >= 0x21 {
                r.d[1] = 0x20;
                r.dw(2, w(r, 2).wrapping_sub(0x20));
                m.swl(0x7F824, r.d[2]);
            } else {
                m.swb(0x7F80E, 0);
                m.swl(0x7F824, 0);
            }
            r.a[0] = 0x7F828;
            put_l(m, r, 0, 0x65000);
            m.swl(r.a[0], r.d[0]);
            put_l(m, r, 0, r.d[0]);
            m.swl(r.a[0], r.d[1]);
            put_l(m, r, 0, r.d[1]);
            m.swb(0x7F80F, 1);
            m.sset(0x1511E, 0);
        }
    }
    r.d = d;
    r.a[..4].copy_from_slice(&a);
}

/// $15674: once $7F80F is clear and bit 0 of $1511E set, starts the stream on channel 0.
pub fn s15674(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15674", super::cycles::S15674);
    s15674_own(m, r);
    m.sub_leave("s15674", caller);
}

fn s15674_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x7F80F) != 0 {
        return;
    }
    if !m.stst(0x1511E, 0) {
        return;
    }
    m.swb(0x7F87D, 1);
    r.a[0] = 0x7F900;
    r.a[1] = 0xFF0000;
    r.d[1] = 0;
    d3_from_d1(r);
    let v = m.srb(0x7F808);
    wr_ch_b(m, r, 0x17, v);
    let v = m.srb(0x7F809);
    wr_ch_b(m, r, 0x18, v);
    wr_ch_w(m, r, 0x1A, 0x400);
    r.a[2] = 0x65000;
    m.swl(ix(r.a[0], 2, r.d[3]), r.a[2]);
    s156e6(m, r);
    m.sset(0x1511E, 1);
    m.sclr(0x1511E, 0);
    let v = m.srb(0x7F807);
    wr_ch_b(m, r, 0x14, v);
    m.swb(0x7F87D, 0);
}

/// $156E6: programs PCM channels 0-3, loads the first wave data, starts the ring at $7F860.
pub fn s156e6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s156e6", super::cycles::S156E6);
    s156e6_own(m, r);
    m.sub_leave("s156e6", caller);
}

fn s156e6_own(m: &mut Machine, r: &mut Regs) {
    for ch in 0..4 {
        r.d[7] = ch;
        s15458(m, r);
        s15466(m, r);
    }
    r.d[5] = 0;
    s15bb8(m, r);
    m.swb(0x7F87C, 1);
    s151b8(m, r);
    r.d[6] = m.srl(ix(r.a[0], 2, r.d[3]));
    s1518a(m, r);
    let v = m.srb(0x7F802);
    m.swb(0x7F802, v & 0xF0);
}

/// $15778.. `move.w (a3)+,d0` `cmpi.w #$FFFF,d0`: true at the end of the ring contents.
fn ring_next(m: &mut Machine, r: &mut Regs) -> bool {
    let v = get_w(m, r, 3);
    r.dw(0, v);
    w(r, 0) == 0xFFFF
}

/// $1573C: when the stream is running, walks the ring at $7F860 and requests the next part. Keeps a0.
pub fn s1573c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s1573c", super::cycles::S1573C);
    s1573c_own(m, r);
    m.sub_leave("s1573c", caller);
}

fn s1573c_own(m: &mut Machine, r: &mut Regs) {
    if !m.stst(0x1511E, 1) {
        return;
    }
    if m.srb(0x7F87D) != 0 {
        return;
    }
    if m.srb(0x7F80F) != 0 {
        return;
    }
    if m.srb(0x7F80E) == 0 {
        return;
    }
    let a0 = r.a[0];
    s1573c_body(m, r);
    r.a[0] = a0;
}

/// $15732: `addq.b #1,$7F843`, on the way to the end of $1573C.
fn s15732(m: &mut Machine) {
    add_b(m, 0x7F843, 1);
}

/// Body of $1573C from $1576A to the `movem` at $15892 (the returns here).
fn s1573c_body(m: &mut Machine, r: &mut Regs) {
    r.a[3] = 0x7F860;
    if m.srb(0x7F87C) != 0 {
        if ring_next(m, r) {
            return;
        }
        for v in [0x2000u16, 0x4000, 0x6000, 0x8000, 0xA000] {
            if w(r, 0) == v && ring_next(m, r) {
                return;
            }
        }
        if w(r, 0) != 0xC000 && w(r, 0) != 0xE000 {
            s15732(m);
            return;
        }
        m.swb(0x7F87C, 0);
        s151b8(m, r);
        s15898(m, r);
        return;
    }
    // $157F4
    if ring_next(m, r) {
        return;
    }
    let first = w(r, 0);
    if first == 0xE000 || first == 0 {
        if first == 0xE000 {
            // $1580C
            if ring_next(m, r) {
                return;
            }
            if w(r, 0) == 0 {
                // $1581A
                if ring_next(m, r) {
                    return;
                }
            }
        } else if ring_next(m, r) {
            return;
        }
        // $15822
        if w(r, 0) == 0x2000 && ring_next(m, r) {
            return;
        }
        // $15830
        if w(r, 0) != 0x4000 && w(r, 0) != 0x6000 {
            s15732(m);
            return;
        }
        s151b8(m, r);
        s158a0(m, r);
        return;
    }
    // $15848
    if first == 0x6000 {
        if ring_next(m, r) {
            return;
        }
        if w(r, 0) == 0x8000 {
            // $15866
            if ring_next(m, r) {
                return;
            }
        }
    } else if first == 0x8000 {
        // $15866
        if ring_next(m, r) {
            return;
        }
    } else {
        s15732(m);
        return;
    }
    // $1586E
    if w(r, 0) == 0xA000 && ring_next(m, r) {
        return;
    }
    // $1587C
    if w(r, 0) != 0xC000 && w(r, 0) != 0xE000 {
        s15732(m);
        return;
    }
    s151b8(m, r);
    s15898(m, r);
}

/// $15898: a0 = $65000, then $158A6.
pub fn s15898(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15898", super::cycles::S15898);
    s15898_own(m, r);
    m.sub_leave("s15898", caller);
}

fn s15898_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x65000;
    s158a6(m, r);
}

/// $158A0: a0 = $6D000, then $158A6.
pub fn s158a0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s158a0", super::cycles::S158A0);
    s158a0_own(m, r);
    m.sub_leave("s158a0", caller);
}

fn s158a0_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x6D000;
    s158a6(m, r);
}

/// $158A6: requests the next part of the stream to A0 through $7F820-$7F834.
fn s158a6(m: &mut Machine, r: &mut Regs) {
    r.d[0] = m.srl(0x7F820);
    r.d[1] = r.d[0];
    r.d[1] = r.d[1].wrapping_add(0x10);
    m.swl(0x7F820, r.d[1]);
    r.d[1] = m.srl(0x7F824);
    r.dw(2, w(r, 1));
    if w(r, 2) >= 0x11 {
        r.d[1] = 0x10;
        r.dw(2, w(r, 2).wrapping_sub(0x10));
        m.swl(0x7F824, r.d[2]);
    } else {
        m.swb(0x7F80E, 0);
        m.swl(0x7F824, 0);
    }
    r.a[3] = 0x7F828;
    put_l(m, r, 3, r.a[0]);
    put_l(m, r, 3, r.d[0]);
    put_l(m, r, 3, r.d[1]);
    m.swb(0x7F80F, 1);
}

/// $158FE: per tick; $159DE when $7F811 is 2 or $82, otherwise $15922 for channels 1, 0.
pub fn s158fe(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s158fe", super::cycles::S158FE);
    s158fe_own(m, r);
    m.sub_leave("s158fe", caller);
}

fn s158fe_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x7F811) == 2 || m.srb(0x7F811) == 0x82 {
        s159de(m, r);
        return;
    }
    r.d[1] = 1;
    loop {
        s15922(m, r);
        if !r.dbf(1) {
            break;
        }
    }
}

/// $15922: follows the play position of channel D1 from the PCM chip.
pub fn s15922(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15922", super::cycles::S15922);
    s15922_own(m, r);
    m.sub_leave("s15922", caller);
}

fn s15922_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x7F900;
    r.a[1] = 0xFF0000;
    d3_from_d1(r);
    if rd_ch_b(m, r, 0x14) == 0 {
        return;
    }
    r.d[7] = r.d[1];
    r.dw(7, w(r, 7) << 3);
    let v = m.srw(ix(r.a[1], 0x20, r.d[7]));
    r.dw(6, v);
    delay(m, r);
    let v = m.srw(ix(r.a[1], 0x22, r.d[7]));
    r.dw(2, v);
    r.dw(2, w(r, 2) << 8);
    r.db(2, b(r, 6));
    wr_ch_w(m, r, 0x10, w(r, 2));
    if m.stst(ix(r.a[0], 0, r.d[3]), 1) {
        r.dw(6, w(r, 2));
        r.dw(6, w(r, 6) & 0x3FFF);
        if w(r, 6) < 0x2000 {
            m.sclr(ix(r.a[0], 0, r.d[3]), 1);
            let v = rd_ch_w(m, r, 0x12);
            r.dw(6, v);
            s15d8a(m, r);
        }
    }
    let v = rd_ch_w(m, r, 0x12);
    r.dw(0, v);
    if w(r, 0) == w(r, 2) {
        if b(r, 1) >= 2 {
            s15e24(m, r);
            return;
        }
        let v = m.srb(0x7F811);
        r.db(6, v);
        if b(r, 6) == 1 {
            m.sclr(0x1511E, 3);
            s15e24(m, r);
        }
        return;
    }
    if w(r, 0) >= w(r, 2) {
        r.dw(0, w(r, 0).wrapping_sub(w(r, 2)));
        if w(r, 0) >= 0x2000 {
            return;
        }
    } else {
        r.dw(2, w(r, 2).wrapping_sub(w(r, 0)));
        if w(r, 2) < 0x2000 {
            return;
        }
    }
    if m.stst(ix(r.a[0], 0, r.d[3]), 0) {
        return;
    }
    m.sset(ix(r.a[0], 0, r.d[3]), 2);
}

/// $159DE: as $15922 for channel 0 while $7F811 is 2 or $82.
pub fn s159de(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s159de", super::cycles::S159DE);
    s159de_own(m, r);
    m.sub_leave("s159de", caller);
}

fn s159de_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x7F900;
    r.a[1] = 0xFF0000;
    r.d[1] = 0;
    r.d[3] = 0;
    if rd_ch_b(m, r, 0x14) == 0 {
        return;
    }
    r.d[7] = 0;
    let v = m.srw(ix(r.a[1], 0x20, r.d[7]));
    r.dw(6, v);
    delay(m, r);
    let v = m.srw(ix(r.a[1], 0x22, r.d[7]));
    r.dw(2, v);
    r.dw(2, w(r, 2) << 8);
    r.db(2, b(r, 6));
    if m.srb(0x7F81B) != 0 {
        s15ad6(m, r);
        return;
    }
    wr_ch_w(m, r, 0x10, w(r, 2));
    if m.stst(ix(r.a[0], 0, r.d[3]), 1) {
        r.dw(6, w(r, 2));
        r.dw(6, w(r, 6) & 0x7FFF);
        if w(r, 6) < 0x2000 {
            m.sclr(ix(r.a[0], 0, r.d[3]), 1);
            let v = rd_ch_w(m, r, 0x12);
            r.dw(6, v);
            s15d8a(m, r);
        }
    }
    let v = rd_ch_w(m, r, 0x12);
    r.dw(0, v);
    if w(r, 0) == w(r, 2) {
        let v = m.srb(0x7F811);
        r.db(6, v);
        if b(r, 6) == 2 {
            m.sclr(0x7F813, 0);
            m.sset(0x7F813, 1);
            m.swb(0x7F814, 0);
            m.swb(0x7F811, 0);
            s15e50(m, r);
            m.sclr(0x1511E, 1);
            return;
        }
        if b(r, 6) == 0x82 {
            m.swb(0x7F811, 0);
            s15e50(m, r);
            m.sclr(0x1511E, 1);
        }
        return;
    }
    if w(r, 0) >= w(r, 2) {
        r.dw(0, w(r, 0).wrapping_sub(w(r, 2)));
        if w(r, 0) >= 0x2000 {
            return;
        }
        if m.stst(ix(r.a[0], 0, r.d[3]), 0) {
            return;
        }
        m.sset(ix(r.a[0], 0, r.d[3]), 2);
        return;
    }
    r.dw(2, w(r, 2).wrapping_sub(w(r, 0)));
    if w(r, 2) < 0x6000 {
        return;
    }
    if m.stst(ix(r.a[0], 0, r.d[3]), 0) {
        return;
    }
    s15ad6(m, r);
}

/// $15AD6: reached from two places in $159DE.
fn s15ad6(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x7F81B) != 0 {
        if m.srb(0x7F80F) != 0 {
            return;
        }
        m.swb(0x7F81B, 0);
        for ch in 0..4 {
            r.d[7] = ch;
            s15458(m, r);
            s15ba6(m, r);
        }
        r.d[1] = 0;
        r.dw(6, w(r, 1));
        s15d8a(m, r);
        let v = m.srb(0x7F802);
        m.swb(0x7F802, v | 0xF);
        s15e90(m, r);
        let v = m.srb(0x7F802);
        m.swb(0x7F802, v & 0xF0);
        s15e90(m, r);
        return;
    }
    // $15B3C
    if m.srb(0x7F80F) == 0 {
        m.sset(ix(r.a[0], 0, r.d[3]), 2);
        return;
    }
    m.swb(0x7F81B, 1);
    r.dw(2, w(r, 2).wrapping_add(0x200));
    r.dw(2, w(r, 2) & 0xFF00);
    m.sww(0x7F800, w(r, 2));
    r.dw(2, w(r, 2).wrapping_sub(2));
    r.d[7] = 0;
    r.dw(7, w(r, 2));
    r.dw(7, w(r, 7) >> 8);
    r.dw(7, w(r, 7) >> 4);
    r.db(7, b(r, 7).wrapping_add(0x80));
    m.swb(r.a[1].wrapping_add(0xF), b(r, 7));
    delay(m, r);
    r.d[7] = 0;
    r.dw(7, w(r, 2));
    r.dw(7, w(r, 7) & 0xFFF);
    r.dw(7, w(r, 7).wrapping_add(w(r, 7)));
    r.a[2] = 0xFF2000;
    m.sww(ix(r.a[2], 0, r.d[7]), 0x80);
    m.sub_delay(20); // five `nop`
    m.sww(ix(r.a[2], 2, r.d[7]), 0xFF);
    r.dw(6, w(r, 2));
    s15d8a(m, r);
}

/// $15BA6: PCM register $D = high byte of $7F800.w.
pub fn s15ba6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15ba6", super::cycles::S15BA6);
    s15ba6_own(m, r);
    m.sub_leave("s15ba6", caller);
}

fn s15ba6_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7F800);
    r.dw(7, v);
    r.dw(7, w(r, 7) >> 8);
    m.swb(r.a[1].wrapping_add(0xD), b(r, 7));
    delay(m, r);
}

/// $15BB8: copies wave data at A2 to PCM wave RAM from D5.w; $15CB8 when $7F811 is 2 or $82, $15BE2 otherwise.
/// Nothing when D3.b is $80 or $C0.
pub fn s15bb8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15bb8", super::cycles::S15BB8);
    s15bb8_own(m, r);
    m.sub_leave("s15bb8", caller);
}

fn s15bb8_own(m: &mut Machine, r: &mut Regs) {
    if b(r, 3) == 0x80 || b(r, 3) == 0xC0 {
        return;
    }
    if m.srb(0x7F811) == 2 || m.srb(0x7F811) == 0x82 {
        s15cb8(m, r);
    } else {
        s15be2(m, r);
    }
}

/// $15BE2: keeps d2-d3.
fn s15be2(m: &mut Machine, r: &mut Regs) {
    let (d2, d3) = (r.d[2], r.d[3]);
    r.dw(4, w(r, 5));
    r.dw(4, w(r, 4).wrapping_add(0x2000));
    wr_ch_w(m, r, 0xA, w(r, 4));
    r.d[6] = 1;
    loop {
        // $15BF2
        r.d[7] = r.d[5];
        r.dw(7, w(r, 7) >> 8);
        r.dw(7, w(r, 7) >> 4);
        r.db(7, b(r, 7).wrapping_add(0x80));
        m.swb(r.a[1].wrapping_add(0xF), b(r, 7));
        delay(m, r);
        r.dw(2, 0xFFF);
        r.d[4] = 0;
        r.d[7] = 0;
        r.dw(7, w(r, 5));
        r.dw(7, w(r, 7) & 0x3000);
        if w(r, 7) == 0x3000 {
            m.sww(0xFF3FFE, 0xFF);
            r.dw(2, 0xFFE);
            r.d[4] = 1;
        }
        r.d[7] = 0;
        r.db(0, 0xFF);
        r.a[3] = 0xFF2000;
        loop {
            let v = get_b(m, r, 2);
            r.db(7, v);
            put_w(m, r, 3, w(r, 7));
            if b(r, 7) == b(r, 0) {
                // $15C40: end marker in the data
                r.d[6] = 0;
                r.dw(6, w(r, 5));
                r.d[7] = r.a[3];
                r.dw(7, w(r, 7) & 0x1FFF);
                r.dw(7, w(r, 7) >> 1);
                r.d[7] = r.d[7].wrapping_sub(2);
                r.dw(6, w(r, 6).wrapping_add(w(r, 7)));
                wr_ch_w(m, r, 0x12, w(r, 6));
                r.dw(7, w(r, 6));
                r.dw(7, w(r, 7) & 0x3FFF);
                if w(r, 7) < 0x2000 {
                    m.sset(ix(r.a[0], 0, r.d[3]), 1);
                } else {
                    s15d8a(m, r);
                }
                m.sset(ix(r.a[0], 0, r.d[3]), 0);
                r.d[2] = d2;
                r.d[3] = d3;
                return;
            }
            if !r.dbf(2) {
                break;
            }
        }
        r.dw(5, w(r, 5).wrapping_add(0x1000));
        if !r.dbf(6) {
            break;
        }
    }
    if w(r, 4) != 0 {
        r.dw(5, w(r, 5).wrapping_sub(0x4000));
        r.a[2] = r.a[2].wrapping_add(1);
        r.d[6] = 0;
        r.dw(6, w(r, 5));
        s15d8a(m, r);
    }
    if r.a[2] == 0x75000 {
        r.a[2] = 0x65000;
    }
    m.swl(ix(r.a[0], 2, r.d[3]), r.a[2]);
    wr_ch_w(m, r, 0xA, w(r, 5));
    wr_ch_w(m, r, 0x12, w(r, 5));
    add_b(m, 0x7F847, 1);
    r.d[2] = d2;
    r.d[3] = d3;
}

/// $15CB8: keeps d2-d3.
fn s15cb8(m: &mut Machine, r: &mut Regs) {
    let (d2, d3) = (r.d[2], r.d[3]);
    r.dw(4, w(r, 5));
    r.dw(4, w(r, 4).wrapping_add(0x2000));
    wr_ch_w(m, r, 0xA, w(r, 4));
    r.d[6] = 1;
    loop {
        // $15CC8
        r.d[7] = r.d[5];
        r.dw(7, w(r, 7) >> 8);
        r.dw(7, w(r, 7) >> 4);
        r.db(7, b(r, 7).wrapping_add(0x80));
        m.swb(r.a[1].wrapping_add(0xF), b(r, 7));
        delay(m, r);
        r.dw(2, 0xFFF);
        r.d[4] = 0;
        if w(r, 5) == 0x7000 {
            r.d[4] |= 2;
            m.sww(0xFF3FFE, 0xFF);
            r.dw(2, 0xFFE);
        }
        r.d[7] = 0;
        r.db(0, 0xFF);
        r.a[3] = 0xFF2000;
        loop {
            let v = get_b(m, r, 2);
            r.db(7, v);
            put_w(m, r, 3, w(r, 7));
            if b(r, 7) == b(r, 0) {
                // $15D10: end marker in the data
                r.d[6] = 0;
                r.dw(6, w(r, 5));
                r.d[7] = r.a[3];
                r.dw(7, w(r, 7) & 0x1FFF);
                r.dw(7, w(r, 7) >> 1);
                r.d[7] = r.d[7].wrapping_sub(2);
                r.dw(6, w(r, 6).wrapping_add(w(r, 7)));
                wr_ch_w(m, r, 0x12, w(r, 6));
                r.dw(7, w(r, 6));
                r.dw(7, w(r, 7) & 0x7FFF);
                if w(r, 7) < 0x2000 {
                    m.sset(ix(r.a[0], 0, r.d[3]), 1);
                } else {
                    s15d8a(m, r);
                }
                m.sset(ix(r.a[0], 0, r.d[3]), 0);
                r.d[2] = d2;
                r.d[3] = d3;
                return;
            }
            if !r.dbf(2) {
                break;
            }
        }
        r.dw(5, w(r, 5).wrapping_add(0x1000));
        if !r.dbf(6) {
            break;
        }
    }
    if r.d[4] & 2 != 0 {
        r.a[2] = r.a[2].wrapping_add(1);
        r.dw(5, w(r, 5).wrapping_sub(0x8000));
        r.d[6] = 0;
        r.dw(6, w(r, 5));
        s15d8a(m, r);
    }
    if r.a[2] == 0x75000 {
        r.a[2] = 0x65000;
    }
    m.swl(ix(r.a[0], 2, r.d[3]), r.a[2]);
    wr_ch_w(m, r, 0xA, w(r, 5));
    wr_ch_w(m, r, 0x12, w(r, 5));
    add_b(m, 0x7F847, 1);
    r.d[2] = d2;
    r.d[3] = d3;
}

/// `bsr $15458`, then PCM registers $B and $9 = D6.w.
fn loop_regs(m: &mut Machine, r: &mut Regs) {
    s15458(m, r);
    r.dw(7, w(r, 6));
    r.dw(7, w(r, 7) >> 8);
    m.swb(r.a[1].wrapping_add(0xB), b(r, 7));
    delay(m, r);
    r.db(7, b(r, 6));
    m.swb(r.a[1].wrapping_add(9), b(r, 7));
    delay(m, r);
}

/// $15D8A: writes D6.w to PCM registers $B/$9 of the channels of D1, also 2 and 3 for channel 0 if $7F812 & 3 is 2.
/// Keeps d5-d7.
pub fn s15d8a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15d8a", super::cycles::S15D8A);
    s15d8a_own(m, r);
    m.sub_leave("s15d8a", caller);
}

fn s15d8a_own(m: &mut Machine, r: &mut Regs) {
    let (d5, d6, d7) = (r.d[5], r.d[6], r.d[7]);
    r.d[5] = r.d[1];
    r.dw(5, w(r, 5).wrapping_add(w(r, 5)));
    r.db(7, b(r, 5));
    loop_regs(m, r);
    r.db(7, b(r, 5));
    r.db(7, b(r, 7).wrapping_add(1));
    loop_regs(m, r);
    if b(r, 1) == 0 {
        r.d[5] = 0;
        let v = m.srb(0x7F812);
        r.db(5, v);
        r.db(5, b(r, 5) & 3);
        if b(r, 5) == 2 {
            r.db(7, 2);
            loop_regs(m, r);
            r.db(7, 3);
            loop_regs(m, r);
        }
    }
    r.d[5] = d5;
    r.d[6] = d6;
    r.d[7] = d7;
}

/// $15E24: clears the channel's $14 and bit 0, sets its two bits in $7F802, then $15E90. Keeps d7.
pub fn s15e24(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15e24", super::cycles::S15E24);
    s15e24_own(m, r);
    m.sub_leave("s15e24", caller);
}

fn s15e24_own(m: &mut Machine, r: &mut Regs) {
    let d7 = r.d[7];
    wr_ch_b(m, r, 0x14, 0);
    m.sclr(ix(r.a[0], 0, r.d[3]), 0);
    r.dw(7, w(r, 1));
    r.dw(7, w(r, 7).wrapping_add(w(r, 7)));
    m.sset(0x7F802, (r.d[7] & 7) as u8);
    r.db(7, b(r, 7).wrapping_add(1));
    m.sset(0x7F802, (r.d[7] & 7) as u8);
    s15e90(m, r);
    r.d[7] = d7;
}

/// $15E50: as $15E24, with bits 2 and 3 of $7F802 too for channel 0. Keeps d7.
pub fn s15e50(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15e50", super::cycles::S15E50);
    s15e50_own(m, r);
    m.sub_leave("s15e50", caller);
}

fn s15e50_own(m: &mut Machine, r: &mut Regs) {
    let d7 = r.d[7];
    wr_ch_b(m, r, 0x14, 0);
    m.sclr(ix(r.a[0], 0, r.d[3]), 0);
    r.dw(7, w(r, 1));
    r.dw(7, w(r, 7).wrapping_add(w(r, 7)));
    m.sset(0x7F802, (r.d[7] & 7) as u8);
    r.db(7, b(r, 7).wrapping_add(1));
    m.sset(0x7F802, (r.d[7] & 7) as u8);
    if b(r, 1) == 0 {
        m.sset(0x7F802, 2);
        m.sset(0x7F802, 3);
    }
    s15e90(m, r);
    r.d[7] = d7;
}

/// $15E90: PCM register $11 = $7F802 when it differs from $7F803.
pub fn s15e90(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15e90", super::cycles::S15E90);
    s15e90_own(m, r);
    m.sub_leave("s15e90", caller);
}

fn s15e90_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(0x7F802);
    r.db(7, v);
    if b(r, 7) == m.srb(0x7F803) {
        return;
    }
    r.a[1] = 0xFF0000;
    m.swb(0x7F803, b(r, 7));
    m.swb(r.a[1].wrapping_add(0x11), b(r, 7));
    delay(m, r);
}

/// $15EB4: slot $150FA, D0.b = number, appended to the queue at $7F880 (index $7F87F). $FF sets $7F815 instead.
pub fn s15eb4(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s15eb4", super::cycles::S15EB4);
    s15eb4_own(m, r);
    m.sub_leave("s15eb4", caller);
}

fn s15eb4_own(m: &mut Machine, r: &mut Regs) {
    if b(r, 0) == 0 {
        return;
    }
    if b(r, 0) == 0xFF {
        m.swb(0x7F815, 1);
        return;
    }
    r.dw(0, w(r, 0) & 0xFF);
    m.sww(0x7F848, w(r, 0));
    if b(r, 0) < 0xF1 && b(r, 1) != 0 {
        m.swb(0x7F815, 0);
        m.swb(0x7F817, 0xFF);
    }
    let (d0, d1, a0) = (r.d[0], r.d[1], r.a[0]);
    r.d[1] = 0;
    let v = m.srb(0x7F87F);
    r.db(1, v);
    r.a[0] = 0x7F880;
    m.swb(ix(r.a[0], 0, r.d[1]), b(r, 0));
    r.d[1] = r.d[1].wrapping_add(1);
    if b(r, 1) == 0x80 {
        r.d[1] = 0;
    }
    m.swb(0x7F87F, b(r, 1));
    r.d[0] = d0;
    r.d[1] = d1;
    r.a[0] = a0;
}

pub const TABLE: &[Native] = &[
    Native { pc: 0x14A52, name: "s14a52", f: s14a52, flags: 0, blocking: false },
    Native { pc: 0x14F12, name: "s14f12", f: s14f12, flags: 0, blocking: false },
    Native { pc: 0x14F70, name: "s14f70", f: s14f70, flags: 0, blocking: false },
    Native { pc: 0x1500E, name: "s1500e", f: s1500e, flags: 0, blocking: false },
    Native { pc: 0x1507A, name: "s1507a", f: s1507a, flags: 0, blocking: false },
    // the slots at $150E8
    Native { pc: 0x150E8, name: "s150e8", f: s150e8, flags: 0, blocking: false },
    Native { pc: 0x150EE, name: "s1530e_slot", f: s1530e, flags: 0, blocking: false },
    Native { pc: 0x150F4, name: "s154f8_slot", f: s154f8, flags: 0, blocking: false },
    Native { pc: 0x150FA, name: "s15eb4_slot", f: s15eb4, flags: 0, blocking: false },
    Native { pc: 0x15100, name: "s1513e_slot", f: s1513e, flags: 0, blocking: false },
    Native { pc: 0x15106, name: "s15140_slot", f: s15140, flags: 0, blocking: false },
    Native { pc: 0x1510C, name: "s15130_slot", f: s15130, flags: 0, blocking: true },
    Native { pc: 0x15112, name: "s1512e_slot1", f: s1512e, flags: 0, blocking: false },
    Native { pc: 0x15118, name: "s1512e_slot2", f: s1512e, flags: 0, blocking: false },
    Native { pc: 0x1512E, name: "s1512e", f: s1512e, flags: 0, blocking: false },
    Native { pc: 0x15130, name: "s15130", f: s15130, flags: 0, blocking: true },
    Native { pc: 0x1513E, name: "s1513e", f: s1513e, flags: 0, blocking: false },
    Native { pc: 0x15140, name: "s15140", f: s15140, flags: 0, blocking: false },
    Native { pc: 0x1518A, name: "s1518a", f: s1518a, flags: 0, blocking: false },
    Native { pc: 0x151B8, name: "s151b8", f: s151b8, flags: 0, blocking: false },
    Native { pc: 0x151D4, name: "s151d4", f: s151d4, flags: 0, blocking: false },
    Native { pc: 0x15228, name: "s15228", f: s15228, flags: 0, blocking: false },
    Native { pc: 0x1530E, name: "s1530e", f: s1530e, flags: 0, blocking: false },
    Native { pc: 0x1535E, name: "s1535e", f: s1535e, flags: 0, blocking: false },
    Native { pc: 0x15420, name: "s15420", f: s15420, flags: 0, blocking: false },
    Native { pc: 0x15458, name: "s15458", f: s15458, flags: 0, blocking: false },
    Native { pc: 0x15466, name: "s15466", f: s15466, flags: 0, blocking: false },
    Native { pc: 0x154F8, name: "s154f8", f: s154f8, flags: 0, blocking: false },
    Native { pc: 0x15674, name: "s15674", f: s15674, flags: 0, blocking: false },
    Native { pc: 0x156E6, name: "s156e6", f: s156e6, flags: 0, blocking: false },
    Native { pc: 0x1573C, name: "s1573c", f: s1573c, flags: 0, blocking: false },
    Native { pc: 0x15898, name: "s15898", f: s15898, flags: 0, blocking: false },
    Native { pc: 0x158A0, name: "s158a0", f: s158a0, flags: 0, blocking: false },
    Native { pc: 0x158FE, name: "s158fe", f: s158fe, flags: 0, blocking: false },
    Native { pc: 0x15922, name: "s15922", f: s15922, flags: 0, blocking: false },
    Native { pc: 0x159DE, name: "s159de", f: s159de, flags: 0, blocking: false },
    Native { pc: 0x15BA6, name: "s15ba6", f: s15ba6, flags: 0, blocking: false },
    Native { pc: 0x15BB8, name: "s15bb8", f: s15bb8, flags: 0, blocking: false },
    Native { pc: 0x15D8A, name: "s15d8a", f: s15d8a, flags: 0, blocking: false },
    Native { pc: 0x15E24, name: "s15e24", f: s15e24, flags: 0, blocking: false },
    Native { pc: 0x15E50, name: "s15e50", f: s15e50, flags: 0, blocking: false },
    Native { pc: 0x15E90, name: "s15e90", f: s15e90, flags: 0, blocking: false },
    Native { pc: 0x15EB4, name: "s15eb4", f: s15eb4, flags: 0, blocking: false },
];
