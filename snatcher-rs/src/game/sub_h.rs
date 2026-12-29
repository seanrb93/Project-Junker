//! Sub CPU code from $15F18 up to $1763E: PCM helpers, CD streaming ($16364), the game's main loop ($166BA)
//! and the opcode handlers of the script interpreter.
//!
//! In the interpreter A2 = script base, A3/A4 = script offsets (used as `(a2,aN.w)`), A5 = output word list,
//! A6 = a data stack in memory. All of these are ordinary registers and memory here.
//! The opcode table at $16CDC holds 4 bytes per opcode: kind, two nibbles, offset from $15400.

use super::{bios_wait_int2, call_sub, cdbios, divu, Native, S, Z};
use crate::cpu::Regs;
use crate::hw::Machine;

/// Sign-extends the low word.
#[inline]
fn sx(v: u32) -> u32 {
    v as u16 as i16 as i32 as u32
}

/// `disp(a2,aN.w)`
#[inline]
fn ix(r: &Regs, an: usize, disp: u32) -> u32 {
    r.a[2].wrapping_add(sx(r.a[an])).wrapping_add(disp)
}

/// `disp(a0,d3.w)`
#[inline]
fn x03(r: &Regs, disp: u32) -> u32 {
    r.a[0].wrapping_add(sx(r.d[3])).wrapping_add(disp)
}

/// `disp(a6)`
#[inline]
fn s6(r: &Regs, disp: u32) -> u32 {
    r.a[6].wrapping_add(disp)
}

/// `move.b disp(a2,aN.w),dK` `lsl.w #8,dK` `or.b disp+1(a2,aN.w),dK`
fn fetch(m: &mut Machine, r: &mut Regs, dk: usize, an: usize, disp: u32) {
    let v = m.srb(ix(r, an, disp));
    r.db(dk, v);
    r.dw(dk, (r.d[dk] as u16) << 8);
    let v = m.srb(ix(r, an, disp + 1));
    r.db(dk, r.d[dk] as u8 | v);
}

/// `move.w v,(a5)+`
fn put_w(m: &mut Machine, r: &mut Regs, v: u16) {
    m.sww(r.a[5], v);
    r.a[5] = r.a[5].wrapping_add(2);
}

/// `move.l v,(a5)+`
fn put_l(m: &mut Machine, r: &mut Regs, v: u32) {
    m.swl(r.a[5], v);
    r.a[5] = r.a[5].wrapping_add(4);
}

/// `addq.b #1,a`
fn inc_b(m: &mut Machine, a: u32) {
    let v = m.srb(a).wrapping_add(1);
    m.swb(a, v);
}

/// `addq.w #1,a`
fn inc_w(m: &mut Machine, a: u32) {
    let v = m.srw(a).wrapping_add(1);
    m.sww(a, v);
}

/// $15F18: passes on $7F87E/$7F880 queue bytes and $7F817/$7F819 through the table at $15FBA to $FF8022-$FF8025.
pub fn f15f18(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f15f18", super::cycles::F15F18);
    f15f18_own(m, r);
    m.sub_leave("f15f18", caller);
}

fn f15f18_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    let v = m.srb(0x7F87E);
    r.db(0, v);
    if r.d[0] as u8 != m.srb(0x7F87F) {
        // $15F46
        r.a[0] = 0x7F880;
        let v = m.srb(r.a[0].wrapping_add(sx(r.d[0])));
        r.db(1, v);
        r.d[0] = r.d[0].wrapping_add(1);
        if r.d[0] as u8 == 0x80 {
            r.d[0] = 0;
        }
        m.swb(0x7F87E, r.d[0] as u8);
        m.swb(0xFF8024, r.d[1] as u8);
    } else {
        let v = m.srb(0x7F817);
        r.db(0, v);
        let mut differ = r.d[0] as u8 != m.srb(0x7F818);
        if !differ {
            let v = m.srb(0x7F819);
            r.db(0, v);
            differ = r.d[0] as u8 != m.srb(0x7F81A);
        }
        if !differ {
            return;
        }
        // $15FB0
        m.swb(0xFF8024, 0);
    }
    // $15F66
    r.d[0] = 0;
    let v = m.srb(0x7F817);
    r.db(0, v);
    m.swb(0x7F818, v);
    r.a[0] = 0x15FBA;
    let v = m.srb(r.a[0].wrapping_add(sx(r.d[0])));
    r.db(0, v);
    m.swb(0xFF8022, v);
    let v = m.srb(0x7F819);
    r.db(0, v);
    m.swb(0x7F81A, v);
    let v = m.srb(r.a[0].wrapping_add(sx(r.d[0])));
    r.db(0, v);
    m.swb(0xFF8023, v);
    let v = m.srb(0x7F80B).wrapping_add(1);
    r.db(0, v);
    m.swb(0x7F80B, v);
    m.swb(0xFF8025, v);
}

/// $160BA: when $FF801D differs from $7F80A, reads $FF801A-$FF801C and calls $161F4 with D1 = 2 and 3.
pub fn f160ba(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f160ba", super::cycles::F160BA);
    f160ba_own(m, r);
    m.sub_leave("f160ba", caller);
}

fn f160ba_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(0xFF801D);
    r.db(0, v);
    if v == m.srb(0x7F80A) {
        return;
    }
    m.swb(0x7F80A, v);
    let v = m.srb(0xFF801A);
    r.db(0, v);
    r.db(0, r.d[0] as u8 & 0x1F);
    if r.d[0] as u8 != 0 && (r.d[0] as u8) < 0xD {
        let v = m.srb(0xFF801B);
        r.db(2, v);
        r.db(2, r.d[2] as u8 & 7);
        let v = m.srb(0xFF801C);
        r.db(3, v);
        r.db(3, r.d[3] as u8 & 0x60);
        r.db(3, r.d[3] as u8 >> 2);
        r.db(2, r.d[2] as u8 | r.d[3] as u8);
        r.db(2, (r.d[2] as u8) << 3);
        r.d[1] = 2;
        f161f4(m, r);
    }
    // $16100
    let v = m.srb(0xFF801B);
    r.db(0, v);
    r.db(0, r.d[0] as u8 & 0xF8);
    if r.d[0] as u8 == 0 {
        return;
    }
    r.db(0, r.d[0] as u8 >> 3);
    if r.d[0] as u8 >= 0xD {
        return;
    }
    let v = m.srb(0xFF801C);
    r.db(2, v);
    r.db(2, r.d[2] as u8 & 0x1F);
    r.db(2, (r.d[2] as u8) << 3);
    r.d[1] = 3;
    f161f4(m, r);
}

/// $16128: for entries 1..$C (except 6, 8, 9, $A) copies the bytes from the pointer at $54006+ to PCM wave RAM
/// up to an $FF, noting the start and end positions at $7FA40.
pub fn f16128(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16128", super::cycles::F16128);
    f16128_own(m, r);
    m.sub_leave("f16128", caller);
}

fn f16128_own(m: &mut Machine, r: &mut Regs) {
    let saved = (r.d[3], r.d[4], r.d[5], r.d[6], r.d[7], r.a[1], r.a[2], r.a[3], r.a[4]);
    r.a[1] = 0xFF0000;
    r.a[4] = 0x7FA40;
    r.d[5] = 0x8000;
    r.d[4] = 1;
    loop {
        let n = r.d[4] as u8;
        if n != 6 && n != 8 && n != 9 && n != 0xA {
            r.a[2] = 0x54000;
            r.d[3] = r.d[4];
            r.dw(3, (r.d[3] as u16) << 4);
            r.a[2] = r.a[2].wrapping_add(r.d[3]);
            r.a[2] = r.a[2].wrapping_add(6);
            r.a[2] = m.srl(r.a[2]);
            r.a[2] = r.a[2].wrapping_add(0x10);
            r.dw(3, r.d[4] as u16);
            r.dw(3, (r.d[3] as u16) << 3);
            m.swl(r.a[4].wrapping_add(sx(r.d[3])), r.d[5]);
            'bank: loop {
                // $16182
                r.d[7] = r.d[5];
                r.dw(7, r.d[7] as u16 >> 8);
                r.dw(7, r.d[7] as u16 >> 4);
                r.db(7, (r.d[7] as u8).wrapping_add(0x80));
                m.swb(r.a[1].wrapping_add(0xF), r.d[7] as u8);
                delay(m);
                r.a[3] = 0xFF2000;
                r.d[3] = r.d[5];
                r.dw(3, r.d[3] as u16 & 0xFFF);
                r.dw(6, 0xFFF);
                r.dw(6, (r.d[6] as u16).wrapping_sub(r.d[3] as u16));
                r.dw(3, (r.d[3] as u16).wrapping_add(r.d[3] as u16));
                r.a[3] = r.a[3].wrapping_add(r.d[3]);
                r.d[7] = 0;
                loop {
                    let v = m.srb(r.a[2]);
                    r.a[2] = r.a[2].wrapping_add(1);
                    r.db(7, v);
                    if v == 0xFF {
                        break 'bank;
                    }
                    m.sww(r.a[3], r.d[7] as u16);
                    r.a[3] = r.a[3].wrapping_add(2);
                    r.d[5] = r.d[5].wrapping_add(1);
                    if !r.dbf(6) {
                        break;
                    }
                }
            }
            // $161BE
            m.sww(r.a[3], 0x80);
            r.a[3] = r.a[3].wrapping_add(2);
            r.dw(3, r.d[4] as u16);
            r.dw(3, (r.d[3] as u16) << 3);
            m.swl(r.a[4].wrapping_add(sx(r.d[3])).wrapping_add(4), r.d[5]);
            for _ in 0..3 {
                m.sww(r.a[3], 0xFF);
                r.a[3] = r.a[3].wrapping_add(2);
            }
            r.d[5] = r.d[5].wrapping_add(4);
            if r.d[5] as u8 != 0 {
                r.dw(5, (r.d[5] as u16).wrapping_add(0xFF));
                r.db(5, 0);
            }
        }
        // $161E4
        r.db(4, (r.d[4] as u8).wrapping_add(1));
        if r.d[4] as u8 == 0xD {
            break;
        }
    }
    r.d[3] = saved.0;
    r.d[4] = saved.1;
    r.d[5] = saved.2;
    r.d[6] = saved.3;
    r.d[7] = saved.4;
    r.a[1] = saved.5;
    r.a[2] = saved.6;
    r.a[3] = saved.7;
    r.a[4] = saved.8;
}

/// $161F4: sets up channel D1 from table entry D0 at $54000, level scaled by D2 when it isn't 0, unless the first
/// byte of the entry is below the channel's $14 byte.
pub fn f161f4(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f161f4", super::cycles::F161F4);
    f161f4_own(m, r);
    m.sub_leave("f161f4", caller);
}

fn f161f4_own(m: &mut Machine, r: &mut Regs) {
    let n = r.d[0] as u8;
    if n == 6 || n == 8 || n == 9 || n == 0xA {
        return;
    }
    r.d[0] &= 0xFF;
    r.a[0] = 0x7F900;
    r.a[1] = 0xFF0000;
    r.a[2] = 0x54000;
    r.a[4] = 0x7FA40;
    r.d[3] = r.d[0];
    r.dw(3, (r.d[3] as u16) << 4);
    r.a[2] = r.a[2].wrapping_add(r.d[3]);
    r.d[3] = r.d[1];
    r.dw(3, (r.d[3] as u16) << 6);
    m.swb(x03(r, 1), r.d[0] as u8);
    let v = m.srb(r.a[2]);
    r.a[2] = r.a[2].wrapping_add(1);
    r.db(7, v);
    if v < m.srb(x03(r, 0x14)) {
        return;
    }
    call_sub(m, r, 0x15E24);
    m.swb(0x7F807, r.d[7] as u8);
    let v = m.srb(r.a[2]);
    r.a[2] = r.a[2].wrapping_add(1);
    m.swb(x03(r, 0x15), v);
    r.d[7] = 0;
    let v = m.srb(r.a[2]);
    r.a[2] = r.a[2].wrapping_add(1);
    r.db(7, v);
    m.swb(x03(r, 0x16), v);
    if r.d[2] as u8 != 0 {
        r.d[2] &= 0xFF;
        r.d[7] = (r.d[2] as u16 as u32) * (r.d[7] as u16 as u32);
        r.d[7] >>= 8;
    }
    // $16278
    m.swb(x03(r, 0x17), r.d[7] as u8);
    let v = m.srb(r.a[2]);
    r.a[2] = r.a[2].wrapping_add(1);
    m.swb(x03(r, 0x18), v);
    let v = m.srw(r.a[2]);
    r.a[2] = r.a[2].wrapping_add(2);
    m.sww(x03(r, 0x1A), v);
    r.d[2] = r.d[1];
    r.dw(2, (r.d[2] as u16).wrapping_add(r.d[2] as u16));
    r.db(7, r.d[2] as u8);
    call_sub(m, r, 0x15458);
    call_sub(m, r, 0x15466);
    r.dw(4, r.d[0] as u16);
    r.dw(4, (r.d[4] as u16) << 3);
    r.d[5] = m.srl(r.a[4].wrapping_add(sx(r.d[4])));
    r.d[5] >>= 8;
    r.db(7, r.d[5] as u8);
    m.swb(r.a[1].wrapping_add(0xD), r.d[7] as u8);
    delay(m);
    r.db(7, r.d[2] as u8);
    r.db(7, (r.d[7] as u8).wrapping_add(1));
    call_sub(m, r, 0x15458);
    call_sub(m, r, 0x15466);
    r.db(7, r.d[5] as u8);
    m.swb(r.a[1].wrapping_add(0xD), r.d[7] as u8);
    delay(m);
    r.d[6] = m.srl(r.a[4].wrapping_add(sx(r.d[4])).wrapping_add(4));
    call_sub(m, r, 0x15D8A);
    r.d[5] = r.d[1];
    r.dw(5, (r.d[5] as u16).wrapping_add(r.d[5] as u16));
    m.sclr(0x7F802, (r.d[5] & 7) as u8);
    r.dw(5, (r.d[5] as u16).wrapping_add(1));
    m.sclr(0x7F802, (r.d[5] & 7) as u8);
    let v = m.srb(0x7F807);
    m.swb(x03(r, 0x14), v);
    // it plays on a pair of the chip's channels
    m.pcm.drums |= 3 << (2 * (r.d[1] & 3));
}

/// $162E0: commands $F8-$FF, by the pointer table at $162FC. `pea $162F6` / `jmp (a0)` is an ordinary call.
pub fn f162e0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f162e0", super::cycles::F162E0);
    f162e0_own(m, r);
    m.sub_leave("f162e0", caller);
}

fn f162e0_own(m: &mut Machine, r: &mut Regs) {
    let saved_a0 = r.a[0];
    r.db(0, (r.d[0] as u8).wrapping_sub(0xF8));
    r.dw(0, (r.d[0] as u16) << 2);
    r.a[0] = m.srl(0x162FCu32.wrapping_add(sx(r.d[0])));
    match r.a[0] {
        0x16362 => {}
        0x1631C => m.swb(0x7F806, 1),
        0x16326 => m.swb(0x7F806, 0),
        0x16330 => {
            r.a[1] = 0xFF0000;
            m.swb(r.a[1].wrapping_add(0x11), 0xFF);
            delay(m);
            m.swb(0x7F802, 0xFF);
            m.swb(0x7F803, 0xFF);
            m.sclr(0x1511E, 3);
        }
        a => panic!("$162E0 target ${:x}", a),
    }
    r.a[0] = saved_a0;
}

/// $165CA: D1.b to BCD in D1.b; D1's other bytes as the original leaves them.
fn f165ca(r: &mut Regs) {
    r.d[1] &= 0xFF;
    r.d[1] = divu(r.d[1], 0xA);
    r.d[1] = r.d[1].rotate_left(16);
    r.dw(1, (r.d[1] as u16).rotate_right(4));
    r.d[1] <<= 4;
    r.d[1] = r.d[1].rotate_left(16);
}

/// $16364: when $7F80F is set, reads the sectors requested at $7F82C (first, count) to the address at $7F828,
/// waiting on the level 2 interrupt.
pub fn f16364(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16364", super::cycles::F16364);
    f16364_own(m, r);
    m.sub_leave("f16364", caller);
}

fn f16364_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x7F80F) == 0 {
        return;
    }
    m.sww(0x7FA08, 0);
    r.dw(0, 0x89);
    cdbios(m, r);
    inc_b(m, 0x7F844);
    let mut pc = 0x16384u32;
    loop {
        pc = match pc {
            0x16384 => {
                inc_b(m, 0x7F845);
                inc_w(m, 0x7FA08);
                if m.srw(0x7FA08) != 4 {
                    0x16434
                } else {
                    r.a[0] = 0x7F82C;
                    m.swl(r.a[0], 0x16);
                    r.a[0] = r.a[0].wrapping_add(4);
                    m.swl(r.a[0], 1);
                    r.a[0] = 0x7F82C;
                    r.dw(0, 0x20);
                    cdbios(m, r);
                    r.dw(0, 8);
                    cdbios(m, r);
                    m.swb(0x7F80D, 1);
                    m.swb(0x7F80C, 1);
                    m.swb(0x7F811, 0);
                    m.swb(0x7F80F, 0);
                    m.swb(0x7F81B, 0);
                    m.sww(0x7F800, 0);
                    r.d[1] = 0;
                    r.d[3] = 0;
                    r.a[0] = 0x7F900;
                    call_sub(m, r, 0x15E50);
                    m.swb(x03(r, 0), 0);
                    m.sclr(0x1511E, 2);
                    m.sclr(0x1511E, 1);
                    m.sclr(0x1511E, 0);
                    m.swb(0x7F80C, 0);
                    m.swb(0x7F80D, 0);
                    return;
                }
            }
            0x16434 => {
                r.a[0] = 0x7F82C;
                r.dw(0, 0x20);
                cdbios(m, r);
                r.dw(2, 0x258);
                0x16446
            }
            0x16446 => {
                bios_wait_int2(m);
                0x1644A
            }
            0x1644A => {
                r.dw(0, 0x8A);
                cdbios(m, r);
                // dbcc d2,$16446 / bcc $16462
                if r.c && r.dbf(2) {
                    0x16446
                } else if !r.c {
                    0x16462
                } else {
                    inc_b(m, 0x7F840);
                    0x16384
                }
            }
            0x16462 => {
                if m.srb(0x7F84F) == 0 {
                    0x164C4
                } else {
                    m.swb(0xFF8004, 3);
                    r.dw(0, 0x8B);
                    cdbios(m, r);
                    if r.c {
                        inc_b(m, 0x7F81C);
                        0x16384
                    } else {
                        r.a[1] = 0x7F82C;
                        r.d[1] = m.srl(r.a[1]);
                        r.d[1] = divu(r.d[1], 0x4B);
                        r.d[1] = r.d[1].rotate_left(16);
                        f165ca(r);
                        r.d[0] >>= 8;
                        if r.d[1] as u8 != r.d[0] as u8 {
                            0x16384
                        } else {
                            r.a[1] = 0x7F828;
                            r.a[0] = m.srl(r.a[1]);
                            r.a[1] = 0x7F834;
                            r.dw(0, 0x8C);
                            cdbios(m, r);
                            if !r.c {
                                0x16526
                            } else {
                                inc_b(m, 0x7F81D);
                                0x16384
                            }
                        }
                    }
                }
            }
            0x164C4 => {
                m.swb(0xFF8004, 5);
                r.a[1] = 0x7F828;
                r.d[0] = m.srl(r.a[1]);
                r.d[0] >>= 3;
                m.sww(0xFF800A, r.d[0] as u16);
                r.dw(0, 0x8B);
                cdbios(m, r);
                if r.c {
                    inc_b(m, 0x7F841);
                    0x16384
                } else {
                    r.a[1] = 0x7F82C;
                    r.d[1] = m.srl(r.a[1]);
                    r.d[1] = divu(r.d[1], 0x4B);
                    r.d[1] = r.d[1].rotate_left(16);
                    f165ca(r);
                    r.d[0] >>= 8;
                    if r.d[1] as u8 != r.d[0] as u8 {
                        0x16384
                    } else {
                        r.dw(1, 0x600);
                        let mut set;
                        loop {
                            set = m.stst(0xFF8004, 7);
                            if set || !r.dbf(1) {
                                break;
                            }
                        }
                        if set {
                            0x16526
                        } else {
                            inc_b(m, 0x7F842);
                            0x16384
                        }
                    }
                }
            }
            0x16526 => {
                r.a[1] = 0x7F828;
                r.a[0] = m.srl(r.a[1]);
                r.a[0] = r.a[0].wrapping_add(0x800);
                if m.srb(0x7F80F) == 1 && r.a[0] == 0x75000 {
                    r.a[0] = 0x65000;
                }
                m.swl(r.a[1], r.a[0]);
                r.dw(0, 0x8D);
                cdbios(m, r);
                r.dw(2, 6);
                r.a[0] = 0x7F82C;
                inc_b(m, 0x7F846);
                let v = m.srl(r.a[0]).wrapping_add(1);
                m.swl(r.a[0], v);
                let v = m.srl(r.a[0].wrapping_add(4)).wrapping_sub(1);
                m.swl(r.a[0].wrapping_add(4), v);
                if v != 0 {
                    0x1644A
                } else {
                    r.dw(0, 8);
                    cdbios(m, r);
                    m.swb(0x7F80D, 1);
                    m.swb(0x7F80C, 1);
                    if m.srl(0x7F824) != 0 {
                        m.swb(0x7F80E, 1);
                    }
                    if m.srb(0x7F80F) == 2 {
                        m.sclr(0x1511E, 2);
                    }
                    m.swb(0x7F80F, 0);
                    m.swb(0x7F80C, 0);
                    m.swb(0x7F80D, 0);
                    return;
                }
            }
            n => panic!("$16364 at ${:x}", n),
        };
    }
}

/// $165DE: silences PCM and clears the work area and wave RAM.
pub fn f165de(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f165de", super::cycles::F165DE);
    f165de_own(m, r);
    m.sub_leave("f165de", caller);
}

fn f165de_own(m: &mut Machine, r: &mut Regs) {
    m.swb(0x7F804, 1);
    let saved_a1 = r.a[1];
    r.a[1] = 0xFF0000;
    m.swb(r.a[1].wrapping_add(0xF), 0x80);
    delay(m);
    m.swb(r.a[1].wrapping_add(0x11), 0xFF);
    delay(m);
    f1661a(m, r);
    f16682(m, r);
    r.a[1] = saved_a1;
    m.swb(0x7F804, 0);
}

/// $1661A: clears $7F800-$7FFFF and sets the initial values. Registers are kept.
pub fn f1661a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f1661a", super::cycles::F1661A);
    f1661a_own(m, r);
    m.sub_leave("f1661a", caller);
}

fn f1661a_own(m: &mut Machine, _r: &mut Regs) {
    let mut a0 = 0x7F800u32;
    for _ in 0..0x200 {
        m.swl(a0, 0);
        a0 = a0.wrapping_add(4);
    }
    m.swb(0x7F802, 0xFF);
    m.swb(0x7F803, 0xFF);
    m.swb(0x7F817, 0xFF);
    m.swb(0x7F819, 0xFF);
    m.sww(0x1511E, 0);
    m.sww(0x15120, 0xFFFF);
    m.swl(0x1512A, 0);
    m.swb(0x7FA07, 4);
}

/// $16672: the delay loop after a PCM register write (41 passes of `dbra`).
fn delay(m: &mut Machine) {
    m.sub_delay(41 * 10);
}

/// $16672 as an entry.
pub fn f16672(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16672", super::cycles::F16672);
    f16672_own(m, r);
    m.sub_leave("f16672", caller);
}

fn f16672_own(m: &mut Machine, _r: &mut Regs) {
    delay(m);
}

/// $16682: clears the 16 banks of PCM wave RAM, with A1 = $FF0000. Registers are kept.
pub fn f16682(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16682", super::cycles::F16682);
    f16682_own(m, r);
    m.sub_leave("f16682", caller);
}

fn f16682_own(m: &mut Machine, r: &mut Regs) {
    let mut d5 = 0u16;
    for _ in 0..0x10 {
        let d7 = (d5 >> 12) as u8;
        m.swb(r.a[1].wrapping_add(0xF), d7.wrapping_add(0x80));
        delay(m);
        let mut a0 = 0xFF2000u32;
        for _ in 0..0x1000 {
            m.sww(a0, 0);
            a0 = a0.wrapping_add(2);
        }
        d5 = d5.wrapping_add(0x1000);
    }
}

/// $166BA: the game's main loop, stepped by the state word at $9808. Returns when $FF802F becomes non-zero
/// ($16952), after clearing $FF8030 and bit 3 of $FF8032 and writing 2 to $FF802F.
pub fn main_loop(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("main_loop", super::cycles::MAIN_LOOP);
    main_loop_own(m, r);
    m.sub_leave("main_loop", caller);
}

fn main_loop_own(m: &mut Machine, r: &mut Regs) {
    let mut pc = 0x166BAu32;
    loop {
        pc = match pc {
            0x166BA => {
                if m.srb(0xFF802F) != 0 {
                    0x16952
                } else {
                    let v = m.srw(0x9808);
                    r.dw(0, v);
                    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
                    let v = m.srw(0x166D4u32.wrapping_add(sx(r.d[0])));
                    r.dw(0, v);
                    let t = 0x166D4u32.wrapping_add(sx(r.d[0]));
                    match t {
                        0x166E0 | 0x16734 | 0x16814 | 0x166FA | 0x1670C | 0x16730 => t,
                        _ => panic!("main loop state, target ${:x}", t),
                    }
                }
            }
            0x166E0 => {
                let v = m.srb(0x78AD);
                if v & 0x80 != 0 {
                    call_sub(m, r, 0xEC5A);
                    inc_w(m, 0x9808);
                } else if v == 0 {
                    call_sub(m, r, 0x1510C);
                }
                0x166BA
            }
            0x166FA => {
                m.sww(0x7846, 1);
                m.sww(0x9808, 5);
                0x166BA
            }
            0x1670C => {
                m.sww(0x9940, 2);
                m.swb(0x9B44, 0xFF);
                while m.srb(0x9B44) != 0 {}
                m.swb(0x78AE, 0xFF);
                while m.srb(0x78AE) != 0 {}
                0x16952
            }
            0x16730 => 0x166BA,
            0x16734 => {
                r.d[0] = 0xFFFF_FFFF;
                m.sww(0x980A, r.d[0] as u16);
                m.sww(0x980C, r.d[0] as u16);
                m.sww(0x9802, r.d[0] as u16);
                m.sww(0x9840, 0x800);
                m.sww(0x9852, 0x1F00);
                m.sww(0x9892, 0xF00);
                m.sww(0x98B2, 0x1200);
                m.sww(0x98D8, 0x300);
                m.sww(0x98E0, 0x1000);
                r.a[5] = 0x9940;
                if m.srw(0x785C) == 0 {
                    r.a[0] = 0x9C00;
                    r.d[0] = 0;
                    r.dw(7, 0x6F);
                    loop {
                        m.swl(r.a[0], r.d[0]);
                        r.a[0] = r.a[0].wrapping_add(4);
                        if !r.dbf(7) {
                            break;
                        }
                    }
                    r.dw(0, 0x3F);
                    f16800(m, r);
                    put_w(m, r, 0xF);
                } else {
                    r.a[0] = 0x9C02;
                    let v = m.srl(r.a[0]);
                    r.a[0] = r.a[0].wrapping_add(4);
                    m.swl(0x79EA, v);
                    let v = m.srw(r.a[0]);
                    m.sww(0x79F0, v);
                    r.a[0] = 0x9C0C;
                    let v = m.srw(r.a[0]);
                    r.a[0] = r.a[0].wrapping_add(2);
                    r.dw(0, v);
                    let v = m.srw(r.a[0]);
                    r.a[0] = r.a[0].wrapping_add(2);
                    m.sww(0x9800, v);
                    r.a[1] = 0x98D8;
                    let v = m.srl(r.a[0]);
                    r.a[0] = r.a[0].wrapping_add(4);
                    m.swl(r.a[1], v);
                    r.a[1] = r.a[1].wrapping_add(4);
                    let v = m.srl(r.a[0]);
                    m.swl(r.a[1], v);
                    f16800(m, r);
                    call_sub(m, r, 0x1500E);
                }
                // $167CE
                m.swb(0x9B44, 0xFF);
                0x167D4
            }
            0x167D4 => {
                if m.srb(0xFF802F) != 0 {
                    0x16952
                } else {
                    call_sub(m, r, 0x1510C);
                    let v = m.srb(0x1511E);
                    r.db(0, v);
                    r.db(0, r.d[0] as u8 & 7);
                    if r.d[0] as u8 != 0 || m.srb(0x9B44) != 0 {
                        0x167D4
                    } else {
                        inc_w(m, 0x9808);
                        0x166BA
                    }
                }
            }
            0x16814 => {
                f16870(m, r);
                m.swb(0x9B44, 0xFF);
                0x1681E
            }
            0x1681E => {
                if m.srb(0xFF802F) != 0 {
                    0x16952
                } else {
                    call_sub(m, r, 0x1510C);
                    let v = m.srb(0x1511E);
                    r.db(0, v);
                    r.db(0, r.d[0] as u8 & 7);
                    if r.d[0] as u8 != 0 || m.srb(0x9B44) != 0 {
                        0x1681E
                    } else {
                        f16892(m, r);
                        if m.srb(0x9853) == 0 {
                            0x16922
                        } else {
                            call_sub(m, r, 0x1398E);
                            call_sub(m, r, 0xD4AC);
                            call_sub(m, r, 0x10CBE);
                            call_sub(m, r, 0x11004);
                            if m.srb(0xFF802F) != 0 {
                                0x16952
                            } else {
                                0x168CA
                            }
                        }
                    }
                }
            }
            0x168CA => {
                let v = m.srb(0x79F4);
                r.db(0, v);
                if v & 0x80 == 0 {
                    r.db(0, (r.d[0] as u8).wrapping_sub(1));
                    r.a[0] = 0x9852;
                    call_sub(m, r, 0x107DC);
                    r.a[0] = 0x9892;
                    call_sub(m, r, 0x10806);
                } else {
                    r.a[0] = 0x9840;
                    call_sub(m, r, 0x107FE);
                    if r.z {
                        r.d[7] = 0;
                    }
                    if r.d[7] as u8 != m.srb(0x9893) {
                        r.a[0] = 0x9892;
                        call_sub(m, r, 0x10778);
                    }
                }
                // $16910
                r.a[0] = 0x9852;
                call_sub(m, r, 0x10840);
                0x166BA
            }
            0x16922 => {
                r.a[0] = 0x9840;
                call_sub(m, r, 0x107FE);
                if r.z {
                    r.d[0] = 0;
                } else {
                    r.db(0, r.d[7] as u8);
                }
                r.a[0] = 0x9892;
                call_sub(m, r, 0x1082C);
                r.a[0] = 0x9852;
                call_sub(m, r, 0x10840);
                0x166BA
            }
            0x16952 => {
                let saved_mask = m.sub_int_mask;
                m.sub_int_mask = 7;
                m.sww(0xFF8030, 0);
                let v = m.srw(0xFF8032);
                m.sww(0xFF8032, v & 0xFFF7);
                m.set_sub_mask(saved_mask);
                m.swb(0xFF802F, 2);
                return;
            }
            n => panic!("main loop at ${:x}", n),
        };
    }
}

/// $16800: `move.w #$11,(a5)+` `move.l #$1A800,(a5)+` `move.w d0,(a5)+`, and D0.w to $980C.
pub fn f16800(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16800", super::cycles::F16800);
    f16800_own(m, r);
    m.sub_leave("f16800", caller);
}

fn f16800_own(m: &mut Machine, r: &mut Regs) {
    put_w(m, r, 0x11);
    put_l(m, r, 0x1A800);
    put_w(m, r, r.d[0] as u16);
    m.sww(0x980C, r.d[0] as u16);
}

/// $16870: sets up the interpreter registers from $9800 and runs the opcode there.
pub fn f16870(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16870", super::cycles::F16870);
    f16870_own(m, r);
    m.sub_leave("f16870", caller);
}

fn f16870_own(m: &mut Machine, r: &mut Regs) {
    m.swb(0x9805, 0);
    r.a[2] = 0x1A800;
    r.a[3] = sx(m.srw(0x9800) as u32);
    r.a[5] = 0x9940;
    r.a[6] = 0xA400;
    f16974(m, r);
}

/// $16892: when $9802 isn't $FFFF, calls $1071E with D7.w = $9800, A0 = $98D8 and moves $9802 to $9800.
pub fn f16892(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16892", super::cycles::F16892);
    f16892_own(m, r);
    m.sub_leave("f16892", caller);
}

fn f16892_own(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x9802) == 0xFFFF {
        return;
    }
    let v = m.srw(0x9800);
    r.dw(7, v);
    r.a[0] = 0x98D8;
    call_sub(m, r, 0x1071E);
    let v = m.srw(0x9802);
    m.sww(0x9800, v);
    m.sww(0x9802, 0xFFFF);
    m.swb(0x9716, 0);
}

/// $16920: `bra.b $16920`. The listing shows nothing that reaches it.
pub fn f16920(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16920", super::cycles::F16920);
    f16920_own(m, r);
    m.sub_leave("f16920", caller);
}

fn f16920_own(m: &mut Machine, _r: &mut Regs) {
    loop {
        m.sub_delay(10);
    }
}

/// $16974: runs the opcode at (a2,a3.w) by the table at $16CDC. The handler is entered with A0 = $15400 and
/// D0.w = the table's offset.
pub fn f16974(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16974", super::cycles::F16974);
    f16974_own(m, r);
    m.sub_leave("f16974", caller);
}

fn f16974_own(m: &mut Machine, r: &mut Regs) {
    f16984(m, r);
    r.a[0] = 0x15400;
    let t = r.a[0].wrapping_add(sx(r.d[0]));
    call_sub(m, r, t);
}

/// $16984: D0.w = handler offset of the opcode at (a2,a3.w).
pub fn f16984(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16984", super::cycles::F16984);
    f16984_own(m, r);
    m.sub_leave("f16984", caller);
}

fn f16984_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(ix(r, 3, 0));
    r.db(0, v);
    r.a[0] = 0x16CDC;
    r.dw(0, r.d[0] as u16 & 0xFF);
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
    let v = m.srw(r.a[0].wrapping_add(sx(r.d[0])).wrapping_add(2));
    r.dw(0, v);
}

/// One operand of $1699A, its kind in the byte at `disp(a6)`.
fn skip_operand(m: &mut Machine, r: &mut Regs, disp: u32) {
    let v = m.srb(s6(r, disp));
    r.db(0, v);
    if v == 0 || v == 7 {
        return;
    }
    if v == 4 {
        f1699a(m, r);
    } else {
        r.a[4] = r.a[4].wrapping_add(2);
    }
}

/// $1699A: moves A4 past the expression there, recursively. With bit 3 set in the opcode's nibbles it follows the
/// 16-bit value at 1(a2,a4.w) instead ($16A20).
pub fn f1699a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f1699a", super::cycles::F1699A);
    f1699a_own(m, r);
    m.sub_leave("f1699a", caller);
}

fn f1699a_own(m: &mut Machine, r: &mut Regs) {
    loop {
        f16a64(m, r);
        if r.z {
            break;
        }
        // $16A20
        fetch(m, r, 0, 4, 1);
        r.a[4] = sx(r.d[0]);
    }
    r.a[6] = r.a[6].wrapping_sub(4);
    f16a3e(m, r);
    m.swb(s6(r, 0), r.d[1] as u8);
    m.swb(s6(r, 1), r.d[2] as u8);
    m.swb(s6(r, 2), r.d[3] as u8);
    r.a[4] = r.a[4].wrapping_add(1);
    skip_operand(m, r, 0);
    skip_operand(m, r, 1);
    skip_operand(m, r, 2);
    r.a[6] = r.a[6].wrapping_add(4);
}

/// $16A30: A4 + 3 if the opcode there has bit 3 in its nibbles, + 1 if not.
pub fn f16a30(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16a30", super::cycles::F16A30);
    f16a30_own(m, r);
    m.sub_leave("f16a30", caller);
}

fn f16a30_own(m: &mut Machine, r: &mut Regs) {
    f16a64(m, r);
    if !r.z {
        r.a[4] = r.a[4].wrapping_add(2);
    }
    r.a[4] = r.a[4].wrapping_add(1);
}

/// $16A3E: table entry of the opcode at (a2,a4.w): D1 = kind, D2.b = high nibble, D3.b = low nibble.
pub fn f16a3e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16a3e", super::cycles::F16A3E);
    f16a3e_own(m, r);
    m.sub_leave("f16a3e", caller);
}

fn f16a3e_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(ix(r, 4, 0));
    r.db(0, v);
    r.d[1] = 0;
    r.a[0] = 0x16CDC;
    r.dw(0, r.d[0] as u16 & 0xFF);
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
    let v = m.srb(r.a[0].wrapping_add(sx(r.d[0])));
    r.db(1, v);
    let v = m.srb(r.a[0].wrapping_add(sx(r.d[0])).wrapping_add(1));
    r.db(2, v);
    r.db(3, v);
    r.db(2, r.d[2] as u8 >> 4);
    r.db(3, r.d[3] as u8 & 0xF);
}

/// $16A64: $16A3E, then Z clear if either nibble has bit 3.
pub fn f16a64(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16a64", super::cycles::F16A64);
    f16a64_own(m, r);
    m.sub_leave("f16a64", caller);
}

fn f16a64_own(m: &mut Machine, r: &mut Regs) {
    f16a3e(m, r);
    r.db(2, r.d[2] as u8 | r.d[3] as u8);
    r.db(2, r.d[2] as u8 & 8);
    r.z = r.d[2] as u8 == 0;
}

/// $16A6E: Z clear (D0.b = $FF) if the opcode at (a2,a4.w) has the handler offset $1A12.
pub fn f16a6e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16a6e", super::cycles::F16A6E);
    f16a6e_own(m, r);
    m.sub_leave("f16a6e", caller);
}

fn f16a6e_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(ix(r, 4, 0));
    r.db(0, v);
    r.a[0] = 0x16CDC;
    r.dw(0, r.d[0] as u16 & 0xFF);
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
    let v = m.srw(r.a[0].wrapping_add(sx(r.d[0])).wrapping_add(2));
    r.dw(0, v);
    r.db(0, if r.d[0] as u16 == 0x1A12 { 0xFF } else { 0 });
    r.z = r.d[0] as u8 == 0;
}

/// $16A8E: if the opcode at A4 is of kind 4 and the opcode after it has the handler offset $1C18, D7.w = that one's
/// 16-bit operand and D0 = -1, otherwise D0 = 0. Z from D0. A4 is kept, through the stack at A6.
pub fn f16a8e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16a8e", super::cycles::F16A8E);
    f16a8e_own(m, r);
    m.sub_leave("f16a8e", caller);
}

fn f16a8e_own(m: &mut Machine, r: &mut Regs) {
    r.a[6] = r.a[6].wrapping_sub(2);
    m.sww(r.a[6], r.a[4] as u16);
    f16a3e(m, r);
    let mut found = false;
    if r.d[1] as u8 == 4 {
        f16a30(m, r);
        let v = m.srb(ix(r, 4, 0));
        r.db(0, v);
        r.a[0] = 0x16CDC;
        r.dw(0, r.d[0] as u16 & 0xFF);
        r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
        r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
        let v = m.srw(r.a[0].wrapping_add(sx(r.d[0])).wrapping_add(2));
        r.dw(0, v);
        if r.d[0] as u16 == 0x1C18 {
            fetch(m, r, 7, 4, 1);
            found = true;
        }
    }
    r.d[0] = if found { 0xFFFF_FFFF } else { 0 };
    r.a[4] = sx(m.srw(r.a[6]) as u32);
    r.a[6] = r.a[6].wrapping_add(2);
    r.z = !found;
}

/// $16ACA: evaluates the operand at A3 of kind D0.b into D5.w, with A4 past it.
pub fn f16aca(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16aca", super::cycles::F16ACA);
    f16aca_own(m, r);
    m.sub_leave("f16aca", caller);
}

fn f16aca_own(m: &mut Machine, r: &mut Regs) {
    match r.d[0] as u8 {
        1 => {
            // $16B00
            fetch(m, r, 0, 3, 0);
            f16b14(m, r);
            r.dw(5, r.d[7] as u16);
            r.a[4] = r.a[3].wrapping_add(2);
        }
        3 | 5 => {
            // $16AF0
            fetch(m, r, 5, 3, 0);
            r.a[4] = r.a[3].wrapping_add(2);
        }
        _ => {
            // $16AE4
            r.a[6] = r.a[6].wrapping_sub(2);
            m.sww(r.a[6], r.a[3] as u16);
            f16974(m, r);
            r.a[4] = sx(m.srw(r.a[6]) as u32);
            r.a[6] = r.a[6].wrapping_add(2);
            f1699a(m, r);
        }
    }
}

/// $16B14: reads the bit field selected by D0.w from the bits at $9C60 into D7.w (through the buffer at $9810).
pub fn f16b14(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16b14", super::cycles::F16B14);
    f16b14_own(m, r);
    m.sub_leave("f16b14", caller);
}

fn f16b14_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x9C60;
    r.a[1] = 0x9810;
    m.swl(r.a[1], 0);
    r.dw(1, r.d[0] as u16);
    r.dw(1, r.d[1] as u16 >> 7);
    r.a[0] = r.a[0].wrapping_add(sx(r.d[1]));
    let v = m.srb(r.a[0]);
    m.swb(r.a[1], v);
    let v = m.srb(r.a[0].wrapping_add(1));
    m.swb(r.a[1].wrapping_add(1), v);
    let v = m.srb(r.a[0].wrapping_add(2));
    m.swb(r.a[1].wrapping_add(2), v);
    r.d[7] = m.srl(r.a[1]);
    r.d[1] = 0;
    r.dw(1, r.d[0] as u16);
    r.dw(1, r.d[1] as u16 >> 4);
    r.dw(1, r.d[1] as u16 & 7);
    r.dw(2, r.d[0] as u16);
    r.dw(2, r.d[2] as u16 & 0xF);
    r.dw(2, (r.d[2] as u16).wrapping_add(1));
    r.dw(1, (r.d[1] as u16).wrapping_add(r.d[2] as u16));
    r.d[7] = r.d[7].rotate_left(r.d[1] & 63);
    r.a[0] = 0x16B60;
    r.dw(2, (r.d[2] as u16).wrapping_add(r.d[2] as u16));
    let v = m.srw(r.a[0].wrapping_add(sx(r.d[2])).wrapping_sub(2));
    r.dw(2, v);
    r.dw(7, r.d[7] as u16 & r.d[2] as u16);
}

/// $16B80: writes D7 to the bit field selected by D0.w in the bits at $9C60.
pub fn f16b80(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16b80", super::cycles::F16B80);
    f16b80_own(m, r);
    m.sub_leave("f16b80", caller);
}

fn f16b80_own(m: &mut Machine, r: &mut Regs) {
    r.dw(2, r.d[0] as u16);
    r.dw(2, r.d[2] as u16 & 0xF);
    r.dw(2, (r.d[2] as u16).wrapping_add(1));
    r.d[3] = 0;
    r.dw(4, r.d[2] as u16);
    r.dw(4, (r.d[4] as u16).wrapping_add(r.d[4] as u16));
    r.a[0] = 0x16B60;
    let v = m.srw(r.a[0].wrapping_add(sx(r.d[4])).wrapping_sub(2));
    r.dw(3, v);
    r.d[7] &= r.d[3];
    r.d[3] = !r.d[3];
    r.dw(1, r.d[0] as u16);
    r.dw(1, r.d[1] as u16 >> 4);
    r.d[1] &= 7;
    r.dw(1, (r.d[1] as u16).wrapping_add(r.d[2] as u16));
    r.d[3] = r.d[3].rotate_right(r.d[1] & 63);
    r.d[7] = r.d[7].rotate_right(r.d[1] & 63);
    r.a[0] = 0x9C60;
    r.a[1] = 0x9810;
    r.dw(1, r.d[0] as u16);
    r.dw(1, r.d[1] as u16 >> 7);
    r.a[0] = r.a[0].wrapping_add(sx(r.d[1]));
    let v = m.srb(r.a[0]);
    m.swb(r.a[1], v);
    let v = m.srb(r.a[0].wrapping_add(1));
    m.swb(r.a[1].wrapping_add(1), v);
    let v = m.srb(r.a[0].wrapping_add(2));
    m.swb(r.a[1].wrapping_add(2), v);
    let v = m.srl(r.a[1]);
    m.swl(r.a[1], v & r.d[3]);
    let v = m.srl(r.a[1]);
    m.swl(r.a[1], v | r.d[7]);
    let v = m.srb(r.a[1]);
    m.swb(r.a[0], v);
    let v = m.srb(r.a[1].wrapping_add(1));
    m.swb(r.a[0].wrapping_add(1), v);
    let v = m.srb(r.a[1].wrapping_add(2));
    m.swb(r.a[0].wrapping_add(2), v);
}

/// $16BE2: counts the expressions from A4 on, into D0.b.
pub fn f16be2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16be2", super::cycles::F16BE2);
    f16be2_own(m, r);
    m.sub_leave("f16be2", caller);
}

fn f16be2_own(m: &mut Machine, r: &mut Regs) {
    r.a[6] = r.a[6].wrapping_sub(2);
    m.swb(s6(r, 0), 0);
    loop {
        // $16BEA
        inc_b(m, s6(r, 0));
        f16a6e(m, r);
        if r.z {
            break;
        }
        f16a8e(m, r);
        if !r.z {
            r.db(7, (r.d[7] as u8).wrapping_sub(1));
            let v = m.srb(s6(r, 0)).wrapping_add(r.d[7] as u8);
            m.swb(s6(r, 0), v);
        }
        // $16C00
        f16a3e(m, r);
        if r.d[2] as u8 == 7 {
            break;
        }
        f16a64(m, r);
        if !r.z {
            fetch(m, r, 0, 4, 1);
            r.a[4] = sx(r.d[0]);
        } else {
            r.a[4] = r.a[4].wrapping_add(1);
            f1699a(m, r);
        }
    }
    // $16C28
    let v = m.srb(s6(r, 0));
    r.db(0, v);
    r.a[6] = r.a[6].wrapping_add(2);
}

/// $16C32: moves A4 forward by D0.b expressions.
pub fn f16c32(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16c32", super::cycles::F16C32);
    f16c32_own(m, r);
    m.sub_leave("f16c32", caller);
}

fn f16c32_own(m: &mut Machine, r: &mut Regs) {
    r.a[6] = r.a[6].wrapping_sub(2);
    m.swb(s6(r, 0), r.d[0] as u8);
    loop {
        // $16C3A
        f16a6e(m, r);
        if r.z {
            break;
        }
        f16a8e(m, r);
        if !r.z {
            r.db(7, (r.d[7] as u8).wrapping_sub(1));
            let v = m.srb(s6(r, 0)).wrapping_sub(r.d[7] as u8);
            m.swb(s6(r, 0), v);
        }
        // $16C4C: subq.b #1 / ble
        let v = m.srb(s6(r, 0));
        m.swb(s6(r, 0), v.wrapping_sub(1));
        if (v as i8 as i32) - 1 <= 0 {
            // $16C84
            f16a30(m, r);
            break;
        }
        f16a64(m, r);
        if !r.z {
            fetch(m, r, 0, 4, 1);
            r.a[4] = sx(r.d[0]);
        } else {
            f16a3e(m, r);
            if r.d[1] as u8 == 4 {
                r.a[4] = r.a[4].wrapping_add(1);
                f1699a(m, r);
            } else {
                r.a[4] = r.a[4].wrapping_add(3);
            }
        }
    }
    // $16C88
    r.a[6] = r.a[6].wrapping_add(2);
}

/// $16C8E: `bra.b $16C8E`. The listing shows nothing that reaches it.
pub fn f16c8e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16c8e", super::cycles::F16C8E);
    f16c8e_own(m, r);
    m.sub_leave("f16c8e", caller);
}

fn f16c8e_own(m: &mut Machine, _r: &mut Regs) {
    loop {
        m.sub_delay(10);
    }
}

/// $16C90: the test most handlers begin with. D0 = -1 (Z clear) to go ahead, 0 (Z set) not to.
pub fn f16c90(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f16c90", super::cycles::F16C90);
    f16c90_own(m, r);
    m.sub_leave("f16c90", caller);
}

fn f16c90_own(m: &mut Machine, r: &mut Regs) {
    let mut go = false;
    if m.srb(0x9853) == 0 && m.srw(0x9802) == 0xFFFF {
        if m.srb(0x9805) == 0 {
            let v = m.srb(0x9804);
            r.db(0, v);
            go = v == m.srb(0x9893);
        } else {
            r.a[0] = 0x9840;
            call_sub(m, r, 0x107FE);
            go = r.z || (r.d[7] as u8) < m.srb(0x9804);
        }
    }
    r.d[0] = if go { 0xFFFF_FFFF } else { 0 };
    r.z = !go;
}

/// $16E08: A3 + 1, then $16974.
pub fn op_16e08(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_16e08", super::cycles::OP_16E08);
    op_16e08_own(m, r);
    m.sub_leave("op_16e08", caller);
}

fn op_16e08_own(m: &mut Machine, r: &mut Regs) {
    r.a[3] = r.a[3].wrapping_add(1);
    f16974(m, r);
}

/// $16E12: runs each of the expressions at A3 in turn.
pub fn op_16e12(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_16e12", super::cycles::OP_16E12);
    op_16e12_own(m, r);
    m.sub_leave("op_16e12", caller);
}

fn op_16e12_own(m: &mut Machine, r: &mut Regs) {
    r.a[6] = r.a[6].wrapping_sub(4);
    r.a[4] = sx(r.a[3]);
    f16be2(m, r);
    m.swb(s6(r, 0), r.d[0] as u8);
    m.swb(s6(r, 1), 1);
    m.sww(s6(r, 2), r.a[3] as u16);
    loop {
        // $16E2A
        let v = m.srb(s6(r, 1));
        r.db(0, v);
        r.a[4] = sx(m.srw(s6(r, 2)) as u32);
        f16c32(m, r);
        r.a[3] = sx(r.a[4]);
        f16974(m, r);
        let v = m.srb(s6(r, 0));
        r.db(0, v);
        if v == m.srb(s6(r, 1)) {
            break;
        }
        inc_b(m, s6(r, 1));
    }
    r.a[6] = r.a[6].wrapping_add(4);
}

/// $16E52: evaluates the operand at A3 + 1; if D5.w isn't 0, runs from where A4 ended up.
pub fn op_16e52(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_16e52", super::cycles::OP_16E52);
    op_16e52_own(m, r);
    m.sub_leave("op_16e52", caller);
}

fn op_16e52_own(m: &mut Machine, r: &mut Regs) {
    r.a[4] = sx(r.a[3]);
    f16a3e(m, r);
    r.db(0, r.d[1] as u8);
    r.a[3] = r.a[3].wrapping_add(1);
    f16aca(m, r);
    if r.d[5] as u16 != 0 {
        r.a[3] = sx(r.a[4]);
        f16974(m, r);
    }
}

/// $16E6E: evaluates the operand at A3 + 3; runs from where A4 ended up if D5.w isn't 0, from the 16-bit
/// value at A3 + 1 if it is.
pub fn op_16e6e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_16e6e", super::cycles::OP_16E6E);
    op_16e6e_own(m, r);
    m.sub_leave("op_16e6e", caller);
}

fn op_16e6e_own(m: &mut Machine, r: &mut Regs) {
    r.a[4] = sx(r.a[3]);
    f16a3e(m, r);
    fetch(m, r, 0, 3, 1);
    r.a[6] = r.a[6].wrapping_sub(2);
    m.sww(r.a[6], r.d[0] as u16);
    r.db(0, r.d[1] as u8);
    r.a[3] = r.a[3].wrapping_add(3);
    f16aca(m, r);
    r.a[3] = sx(m.srw(r.a[6]) as u32);
    r.a[6] = r.a[6].wrapping_add(2);
    if r.d[5] as u16 != 0 {
        r.a[3] = sx(r.a[4]);
    }
    f16974(m, r);
}

/// $16E96: reads bit field A3+1 and runs the expression whose selector equals it.
pub fn op_16e96(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_16e96", super::cycles::OP_16E96);
    op_16e96_own(m, r);
    m.sub_leave("op_16e96", caller);
}

fn op_16e96_own(m: &mut Machine, r: &mut Regs) {
    r.a[6] = r.a[6].wrapping_sub(2);
    fetch(m, r, 0, 3, 1);
    f16b14(m, r);
    m.swb(s6(r, 0), r.d[7] as u8);
    r.a[4] = r.a[3].wrapping_add(3);
    let matched = loop {
        // $16EB0
        f16a6e(m, r);
        if r.z {
            // $16ECC
            fetch(m, r, 7, 4, 1);
            break r.d[7] as u8 == m.srb(s6(r, 0));
        }
        f16a8e(m, r);
        if r.z {
            break false; // $16EEE
        }
        f16a30(m, r);
        if r.d[7] as u8 == m.srb(s6(r, 0)) {
            break true;
        }
        f1699a(m, r);
    };
    if matched {
        // $16EE2
        r.a[3] = r.a[4].wrapping_add(3);
        r.a[6] = r.a[6].wrapping_add(2);
        f16974(m, r);
    } else {
        // $16EDC
        r.a[6] = r.a[6].wrapping_add(2);
    }
}

/// $16EF0: runs the expression chosen by bit field A3+1, then stores field + 1 back unless it reached the count.
pub fn op_16ef0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_16ef0", super::cycles::OP_16EF0);
    op_16ef0_own(m, r);
    m.sub_leave("op_16ef0", caller);
}

fn op_16ef0_own(m: &mut Machine, r: &mut Regs) {
    r.a[6] = r.a[6].wrapping_sub(4);
    r.a[4] = r.a[3].wrapping_add(3);
    f16be2(m, r);
    m.swb(s6(r, 0), r.d[0] as u8);
    fetch(m, r, 0, 3, 1);
    m.sww(s6(r, 2), r.d[0] as u16);
    f16b14(m, r);
    m.swb(s6(r, 1), r.d[7] as u8);
    r.a[4] = r.a[3].wrapping_add(3);
    r.db(0, r.d[7] as u8);
    r.db(0, (r.d[0] as u8).wrapping_add(1));
    f16c32(m, r);
    r.a[3] = sx(r.a[4]);
    f16974(m, r);
    if m.srb(0x9853) == 0 {
        r.d[7] = 0;
        let v = m.srb(s6(r, 1));
        r.db(7, v);
        r.db(7, (r.d[7] as u8).wrapping_add(1));
        if r.d[7] as u8 != m.srb(s6(r, 0)) {
            let v = m.srw(s6(r, 2));
            r.dw(0, v);
            f16b80(m, r);
        }
    }
    r.a[6] = r.a[6].wrapping_add(4);
}

/// $16F4C: runs an expression chosen by $FD8C (D3 = 1, D4 = the count) and stores the choice in bit field A3+1.
pub fn op_16f4c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_16f4c", super::cycles::OP_16F4C);
    op_16f4c_own(m, r);
    m.sub_leave("op_16f4c", caller);
}

fn op_16f4c_own(m: &mut Machine, r: &mut Regs) {
    r.a[6] = r.a[6].wrapping_sub(4);
    fetch(m, r, 0, 3, 1);
    m.sww(s6(r, 2), r.d[0] as u16);
    r.a[4] = r.a[3].wrapping_add(3);
    f16be2(m, r);
    r.d[3] = 1;
    r.d[4] = 0;
    r.db(4, r.d[0] as u8);
    call_sub(m, r, 0xFD8C);
    m.swb(s6(r, 1), r.d[0] as u8);
    r.a[4] = r.a[3].wrapping_add(3);
    f16c32(m, r);
    r.a[3] = sx(r.a[4]);
    f16974(m, r);
    let v = m.srw(s6(r, 2));
    r.dw(0, v);
    r.d[7] = 0;
    let v = m.srb(s6(r, 1));
    r.db(7, v);
    r.a[6] = r.a[6].wrapping_add(4);
    f16b80(m, r);
}

/// $16F94
pub fn op_16f94(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_16f94", super::cycles::OP_16F94);
    op_16f94_own(m, r);
    m.sub_leave("op_16f94", caller);
}

fn op_16f94_own(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x9802) != 0xFFFF {
        return;
    }
    r.a[4] = sx(r.a[3]);
    let v = m.srb(0x9804);
    r.db(0, v);
    if v == m.srb(0x9893) {
        // $17000
        fetch(m, r, 7, 4, 1);
        r.a[0] = 0x9852;
        call_sub(m, r, 0x10732);
        return;
    }
    r.a[0] = 0x9892;
    call_sub(m, r, 0x107DC);
    fetch(m, r, 0, 4, 1);
    if r.d[7] as u16 != r.d[0] as u16 {
        return;
    }
    inc_b(m, 0x9804);
    r.a[3] = r.a[3].wrapping_add(3);
    f16974(m, r);
    let v = m.srb(0x9804);
    r.db(0, v);
    if v == m.srb(0x9893) && m.srb(0x9853) == 0 {
        m.swb(0x9805, 0xFF);
    }
    // $16FF8
    let v = m.srb(0x9804).wrapping_sub(1);
    m.swb(0x9804, v);
}

/// $17018
pub fn op_17018(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17018", super::cycles::OP_17018);
    op_17018_own(m, r);
    m.sub_leave("op_17018", caller);
}

fn op_17018_own(m: &mut Machine, r: &mut Regs) {
    f16a3e(m, r);
    if r.d[2] as u8 != 7 {
        r.a[3] = r.a[3].wrapping_add(3);
        f16974(m, r);
    }
}

/// $1702C: `rts`.
pub fn op_1702c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_1702c", super::cycles::OP_1702C);
    op_1702c_own(m, r);
    m.sub_leave("op_1702c", caller);
}

fn op_1702c_own(_m: &mut Machine, _r: &mut Regs) {}

/// $1702E
pub fn op_1702e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_1702e", super::cycles::OP_1702E);
    op_1702e_own(m, r);
    m.sub_leave("op_1702e", caller);
}

fn op_1702e_own(m: &mut Machine, r: &mut Regs) {
    f16c90(m, r);
    if r.z {
        return;
    }
    r.a[0] = 0x9840;
    call_sub(m, r, 0x107FE);
    if r.z {
        r.d[7] = 0;
    }
    if r.d[7] as u8 >= m.srb(0x9804) {
        return;
    }
    let v = m.srb(0x9804);
    r.db(7, v);
    r.a[0] = 0x9840;
    call_sub(m, r, 0x10806);
    r.a[4] = sx(r.a[3]);
    f16a3e(m, r);
    if r.d[2] as u8 == 4 {
        r.a[3] = r.a[3].wrapping_add(1);
        f16974(m, r);
    }
}

/// $17078
pub fn op_17078(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17078", super::cycles::OP_17078);
    op_17078_own(m, r);
    m.sub_leave("op_17078", caller);
}

fn op_17078_own(m: &mut Machine, r: &mut Regs) {
    f16c90(m, r);
    if r.z {
        return;
    }
    r.a[0] = 0x9840;
    call_sub(m, r, 0x10778);
}

/// $17090: bit field A3+1 = -1.
pub fn op_17090(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17090", super::cycles::OP_17090);
    op_17090_own(m, r);
    m.sub_leave("op_17090", caller);
}

fn op_17090_own(m: &mut Machine, r: &mut Regs) {
    f16c90(m, r);
    if r.z {
        return;
    }
    fetch(m, r, 0, 3, 1);
    r.d[7] = 0xFFFF_FFFF;
    f16b80(m, r);
}

/// $170AA: bit field A3+1 = 0.
pub fn op_170aa(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_170aa", super::cycles::OP_170AA);
    op_170aa_own(m, r);
    m.sub_leave("op_170aa", caller);
}

fn op_170aa_own(m: &mut Machine, r: &mut Regs) {
    f16c90(m, r);
    if r.z {
        return;
    }
    fetch(m, r, 0, 3, 1);
    r.d[7] = 0;
    f16b80(m, r);
}

/// $170C4: bit field A3+1 + 1, unless it has all its bits set.
pub fn op_170c4(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_170c4", super::cycles::OP_170C4);
    op_170c4_own(m, r);
    m.sub_leave("op_170c4", caller);
}

fn op_170c4_own(m: &mut Machine, r: &mut Regs) {
    f16c90(m, r);
    if r.z {
        return;
    }
    fetch(m, r, 0, 3, 1);
    r.dw(6, r.d[0] as u16);
    f16b14(m, r);
    r.dw(1, r.d[6] as u16);
    r.dw(1, r.d[1] as u16 & 0xF);
    r.d[2] = 0xF;
    r.d[3] = 0xFFFF_FFFF;
    r.dw(2, (r.d[2] as u16).wrapping_sub(r.d[1] as u16));
    r.dw(3, r.d[3] as u16 >> (r.d[2] & 15));
    if r.d[7] as u16 != r.d[3] as u16 {
        r.dw(7, (r.d[7] as u16).wrapping_add(1));
        r.dw(0, r.d[6] as u16);
        f16b80(m, r);
    }
}

/// $170FA
pub fn op_170fa(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_170fa", super::cycles::OP_170FA);
    op_170fa_own(m, r);
    m.sub_leave("op_170fa", caller);
}

fn op_170fa_own(m: &mut Machine, r: &mut Regs) {
    f16c90(m, r);
    if r.z {
        return;
    }
    r.a[4] = sx(r.a[3]);
    f16a3e(m, r);
    r.a[4] = r.a[4].wrapping_add(1);
    if r.d[1] as u8 != 5 {
        fetch(m, r, 0, 4, 1);
        r.a[4] = r.a[4].wrapping_add(3);
        if r.d[0] as u16 != m.srw(0x980C) {
            put_w(m, r, 0x11);
            put_l(m, r, 0x1A800);
            put_w(m, r, r.d[0] as u16);
            m.sww(0x980C, r.d[0] as u16);
        }
    }
    // $1713E
    fetch(m, r, 0, 4, 0);
    m.sww(0x9802, r.d[0] as u16);
}

/// $17150
pub fn op_17150(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17150", super::cycles::OP_17150);
    op_17150_own(m, r);
    m.sub_leave("op_17150", caller);
}

fn op_17150_own(m: &mut Machine, r: &mut Regs) {
    f16c90(m, r);
    if r.z {
        return;
    }
    let v = m.srw(0x980C);
    r.dw(7, v);
    r.a[0] = 0x98B2;
    call_sub(m, r, 0x10806);
    r.a[4] = sx(r.a[3]);
    f16a3e(m, r);
    r.a[4] = r.a[4].wrapping_add(1);
    if r.d[1] as u8 != 5 {
        fetch(m, r, 0, 4, 1);
        put_w(m, r, 0x11);
        put_l(m, r, 0x1A800);
        put_w(m, r, r.d[0] as u16);
        m.sww(0x980C, r.d[0] as u16);
        r.a[4] = r.a[4].wrapping_add(3);
    }
    // $1719E
    r.d[0] = 0;
    r.a[0] = 0x98E0;
    call_sub(m, r, 0x107DC);
    if r.z {
        let v = m.srw(0x9800);
        r.dw(7, v);
    }
    r.a[0] = 0x98B2;
    call_sub(m, r, 0x10806);
    fetch(m, r, 0, 4, 0);
    m.sww(0x9802, r.d[0] as u16);
}

/// $171D2
pub fn op_171d2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_171d2", super::cycles::OP_171D2);
    op_171d2_own(m, r);
    m.sub_leave("op_171d2", caller);
}

fn op_171d2_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x98B2;
    call_sub(m, r, 0x10816);
    m.sww(0x9802, r.d[7] as u16);
    r.a[0] = 0x98B2;
    call_sub(m, r, 0x10816);
    if r.d[7] as u16 != m.srw(0x980C) {
        put_w(m, r, 0x11);
        put_l(m, r, 0x1A800);
        put_w(m, r, r.d[7] as u16);
        m.sww(0x980C, r.d[7] as u16);
    }
}

/// $1720C
pub fn op_1720c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_1720c", super::cycles::OP_1720C);
    op_1720c_own(m, r);
    m.sub_leave("op_1720c", caller);
}

fn op_1720c_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x9800);
    r.dw(7, v);
    r.a[0] = 0x98E0;
    call_sub(m, r, 0x10806);
    fetch(m, r, 0, 3, 1);
    m.sww(0x9800, r.d[0] as u16);
    r.a[3] = sx(r.d[0]);
    f16974(m, r);
    r.a[0] = 0x98E0;
    call_sub(m, r, 0x10816);
    m.sww(0x9800, r.d[7] as u16);
}

/// $17248
pub fn op_17248(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17248", super::cycles::OP_17248);
    op_17248_own(m, r);
    m.sub_leave("op_17248", caller);
}

fn op_17248_own(m: &mut Machine, r: &mut Regs) {
    fetch(m, r, 0, 3, 1);
    r.a[0] = 0x98D8;
    call_sub(m, r, 0x107F4);
    if r.z {
        r.d[7] = 0xFFFF_FFFF;
    }
    r.dw(5, r.d[7] as u16);
}

/// $17266
pub fn op_17266(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17266", super::cycles::OP_17266);
    op_17266_own(m, r);
    m.sub_leave("op_17266", caller);
}

fn op_17266_own(m: &mut Machine, r: &mut Regs) {
    r.a[4] = sx(r.a[3]);
    f16a3e(m, r);
    if r.d[1] as u8 == 5 {
        // $1729E
        fetch(m, r, 7, 4, 1);
        r.a[0] = 0x98E0;
        call_sub(m, r, 0x10788);
        r.db(7, if r.z { 0xFF } else { 0 });
        r.db(7, (r.d[7] as u8).wrapping_add(1));
        r.dw(7, r.d[7] as u16 & 0xFF);
    } else {
        fetch(m, r, 0, 4, 1);
        if r.d[0] as u8 == 0 {
            let v = m.srw(0x9800);
            r.dw(7, v);
        } else {
            r.a[0] = 0x98E0;
            call_sub(m, r, 0x107F4);
            if r.z {
                r.d[7] = 0xFFFF_FFFF;
            }
        }
    }
    // $172BC
    r.dw(5, r.d[7] as u16);
}

/// $172C0: output word 8.
pub fn op_172c0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_172c0", super::cycles::OP_172C0);
    op_172c0_own(m, r);
    m.sub_leave("op_172c0", caller);
}

fn op_172c0_own(m: &mut Machine, r: &mut Regs) {
    f16c90(m, r);
    if r.z {
        return;
    }
    put_w(m, r, 8);
    r.a[4] = sx(r.a[3]);
    f16a3e(m, r);
    r.a[4] = r.a[4].wrapping_add(1);
    if r.d[1] as u8 == 4 {
        fetch(m, r, 7, 4, 1);
        put_w(m, r, r.d[7] as u16);
        r.a[4] = r.a[4].wrapping_add(3);
    } else {
        put_w(m, r, 0);
    }
    // $172F2
    fetch(m, r, 7, 4, 0);
    put_w(m, r, r.d[7] as u16);
}

/// $17300
pub fn op_17300(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17300", super::cycles::OP_17300);
    op_17300_own(m, r);
    m.sub_leave("op_17300", caller);
}

fn op_17300_own(m: &mut Machine, r: &mut Regs) {
    f16c90(m, r);
    if r.z {
        return;
    }
    fetch(m, r, 7, 3, 1);
    if r.d[7] as u16 != m.srw(0x980A) {
        r.dw(0, r.d[7] as u16);
        f1761c(m, r);
        r.dw(0, r.d[7] as u16);
        call_sub(m, r, 0x1763E);
        m.sww(0x980A, r.d[7] as u16);
    }
}

/// $17330: output word 9 and two operands.
pub fn op_17330(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17330", super::cycles::OP_17330);
    op_17330_own(m, r);
    m.sub_leave("op_17330", caller);
}

fn op_17330_own(m: &mut Machine, r: &mut Regs) {
    f16c90(m, r);
    if r.z {
        return;
    }
    fetch(m, r, 0, 3, 2);
    fetch(m, r, 1, 3, 4);
    put_w(m, r, 9);
    put_w(m, r, r.d[1] as u16);
    put_w(m, r, r.d[0] as u16);
}

/// $17358: output words 9, 3 and the operand.
pub fn op_17358(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17358", super::cycles::OP_17358);
    op_17358_own(m, r);
    m.sub_leave("op_17358", caller);
}

fn op_17358_own(m: &mut Machine, r: &mut Regs) {
    f16c90(m, r);
    if r.z {
        return;
    }
    fetch(m, r, 0, 3, 1);
    put_w(m, r, 9);
    put_w(m, r, 3);
    put_w(m, r, r.d[0] as u16);
}

/// $17378: output word $1C and the operand.
pub fn op_17378(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17378", super::cycles::OP_17378);
    op_17378_own(m, r);
    m.sub_leave("op_17378", caller);
}

fn op_17378_own(m: &mut Machine, r: &mut Regs) {
    f16c90(m, r);
    if r.z {
        return;
    }
    put_w(m, r, 0x1C);
    fetch(m, r, 7, 3, 1);
    put_w(m, r, r.d[7] as u16);
}

/// `jsr $16C90`, then if allowed the output word alone.
fn cmd_plain(m: &mut Machine, r: &mut Regs, cmd: u16) {
    f16c90(m, r);
    if r.z {
        return;
    }
    put_w(m, r, cmd);
}

/// `jsr $16C90`, then if allowed the output word and the 16-bit operand at A3 + 1.
fn cmd_word(m: &mut Machine, r: &mut Regs, cmd: u16) {
    f16c90(m, r);
    if r.z {
        return;
    }
    fetch(m, r, 0, 3, 1);
    put_w(m, r, cmd);
    put_w(m, r, r.d[0] as u16);
}

/// $17394
pub fn op_17394(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17394", super::cycles::OP_17394);
    op_17394_own(m, r);
    m.sub_leave("op_17394", caller);
}

fn op_17394_own(m: &mut Machine, r: &mut Regs) {
    cmd_plain(m, r, 0x19);
}
/// $173A4
pub fn op_173a4(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_173a4", super::cycles::OP_173A4);
    op_173a4_own(m, r);
    m.sub_leave("op_173a4", caller);
}

fn op_173a4_own(m: &mut Machine, r: &mut Regs) {
    cmd_word(m, r, 0xD);
}
/// $173C0
pub fn op_173c0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_173c0", super::cycles::OP_173C0);
    op_173c0_own(m, r);
    m.sub_leave("op_173c0", caller);
}

fn op_173c0_own(m: &mut Machine, r: &mut Regs) {
    cmd_word(m, r, 0xC);
}
/// $173DC
pub fn op_173dc(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_173dc", super::cycles::OP_173DC);
    op_173dc_own(m, r);
    m.sub_leave("op_173dc", caller);
}

fn op_173dc_own(m: &mut Machine, r: &mut Regs) {
    cmd_plain(m, r, 0xA);
}
/// $173EC
pub fn op_173ec(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_173ec", super::cycles::OP_173EC);
    op_173ec_own(m, r);
    m.sub_leave("op_173ec", caller);
}

fn op_173ec_own(m: &mut Machine, r: &mut Regs) {
    cmd_word(m, r, 7);
}
/// $17408
pub fn op_17408(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17408", super::cycles::OP_17408);
    op_17408_own(m, r);
    m.sub_leave("op_17408", caller);
}

fn op_17408_own(m: &mut Machine, r: &mut Regs) {
    cmd_plain(m, r, 0x13);
}
/// $17418
pub fn op_17418(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17418", super::cycles::OP_17418);
    op_17418_own(m, r);
    m.sub_leave("op_17418", caller);
}

fn op_17418_own(m: &mut Machine, r: &mut Regs) {
    cmd_word(m, r, 0xE);
}
/// $17434
pub fn op_17434(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17434", super::cycles::OP_17434);
    op_17434_own(m, r);
    m.sub_leave("op_17434", caller);
}

fn op_17434_own(m: &mut Machine, r: &mut Regs) {
    cmd_plain(m, r, 0xB);
}
/// $17444
pub fn op_17444(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17444", super::cycles::OP_17444);
    op_17444_own(m, r);
    m.sub_leave("op_17444", caller);
}

fn op_17444_own(m: &mut Machine, r: &mut Regs) {
    cmd_word(m, r, 0x10);
}

/// $17460: sub-commands, by the jump table at $17492.
pub fn op_17460(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_17460", super::cycles::OP_17460);
    op_17460_own(m, r);
    m.sub_leave("op_17460", caller);
}

fn op_17460_own(m: &mut Machine, r: &mut Regs) {
    f16c90(m, r);
    if r.z {
        return;
    }
    r.a[4] = sx(r.a[3]);
    f16a3e(m, r);
    r.a[4] = r.a[4].wrapping_add(1);
    if r.d[1] as u8 == 4 {
        r.a[4] = r.a[4].wrapping_add(1);
    }
    fetch(m, r, 0, 4, 0);
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
    let v = m.srw(0x17492u32.wrapping_add(sx(r.d[0])));
    r.dw(0, v);
    let t = 0x17492u32.wrapping_add(sx(r.d[0]));
    match t {
        0x174AE => put_w(m, r, 4),
        0x174B4 => {
            fetch(m, r, 0, 3, 4);
            put_w(m, r, 0x1E);
            put_w(m, r, r.d[0] as u16);
            call_sub(m, r, 0x14F12);
        }
        0x174C8 => put_w(m, r, 0x21),
        0x174CE => put_w(m, r, 0x1F),
        0x174D4 => {
            fetch(m, r, 0, 3, 4);
            m.sww(0x78E0, r.d[0] as u16);
            m.sww(0x78E8, 0);
            m.sww(0x78EA, 0);
            m.sww(0x78E4, 0);
            m.sww(0x78E6, 0);
            m.swb(0x78AF, 0xFF);
            put_w(m, r, 0x18);
        }
        0x174FC => {
            r.d[0] = 0;
            fetch(m, r, 0, 3, 4);
            r.a[0] = r.d[0];
            let v = m.srw(r.a[0]);
            r.dw(5, v);
        }
        0x1750E => {
            r.d[0] = 0;
            fetch(m, r, 0, 3, 5);
            fetch(m, r, 1, 3, 7);
            if r.d[0] as u16 == 0xFFFF {
                m.swb(0x1512A, r.d[1] as u8);
            } else {
                r.a[0] = r.d[0];
                m.sww(r.a[0], r.d[1] as u16);
            }
        }
        0x17538 => {
            fetch(m, r, 0, 3, 4);
            r.d[1] = 0;
            r.db(1, if r.d[0] as u16 == 0 { 0xFF } else { 0 });
            r.db(1, (r.d[1] as u8).wrapping_add(1));
            put_w(m, r, 0x1D);
            put_w(m, r, r.d[1] as u16);
        }
        0x17552 => {
            fetch(m, r, 0, 3, 4);
            if r.d[0] as u16 != 0 {
                fetch(m, r, 0, 3, 8);
                fetch(m, r, 1, 3, 0xA);
                put_w(m, r, 0x15);
                put_w(m, r, r.d[0] as u16);
                put_w(m, r, r.d[1] as u16);
            } else {
                put_w(m, r, 9);
                put_w(m, r, 2);
                put_w(m, r, 1);
            }
        }
        0x1758C => {
            fetch(m, r, 0, 3, 4);
            r.dw(0, (r.d[0] as u16).wrapping_add(2));
            m.sww(0x9808, r.d[0] as u16);
        }
        0x175A0 => {
            fetch(m, r, 0, 3, 4);
            m.sww(0x79FE, r.d[0] as u16);
            if r.d[0] as u16 == 1 {
                m.swl(0x96D0, 0);
                m.swl(0x96D4, 0);
            }
        }
        0x175C2 => {
            fetch(m, r, 0, 3, 4);
            if r.d[0] as u16 == 0 {
                call_sub(m, r, 0x14F70);
            } else {
                call_sub(m, r, 0x1500E);
            }
        }
        0x175DA => {
            r.a[0] = 0x9C95;
            r.d[0] = 0xFFFF_FFF8;
            let v = m.srb(r.a[0]) & r.d[0] as u8;
            m.swb(r.a[0], v);
            r.a[0] = r.a[0].wrapping_add(1);
            r.dw(7, 0x129);
            loop {
                m.swb(r.a[0], 0);
                r.a[0] = r.a[0].wrapping_add(1);
                if !r.dbf(7) {
                    break;
                }
            }
        }
        0x175F2 => {
            fetch(m, r, 0, 3, 5);
            fetch(m, r, 1, 3, 8);
            fetch(m, r, 2, 3, 0xA);
            put_w(m, r, 0x1B);
            put_w(m, r, r.d[0] as u16);
            put_w(m, r, r.d[1] as u16);
            put_w(m, r, r.d[2] as u16);
        }
        _ => panic!("$17460 target ${:x}", t),
    }
}

/// $1761C: output words chosen by D0.w's high byte against $980A.b.
pub fn f1761c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("f1761c", super::cycles::F1761C);
    f1761c_own(m, r);
    m.sub_leave("f1761c", caller);
}

fn f1761c_own(m: &mut Machine, r: &mut Regs) {
    r.dw(0, r.d[0] as u16 >> 8);
    if r.d[0] as u8 == m.srb(0x980A) {
        // $17638
        put_w(m, r, 0xF);
        return;
    }
    put_w(m, r, 0xF);
    put_w(m, r, 0x11);
    put_l(m, r, 0x28000);
    put_w(m, r, r.d[0] as u16);
}

pub const TABLE: &[Native] = &[
    Native { pc: 0x15F18, name: "f15f18", f: f15f18, flags: 0, blocking: false },
    Native { pc: 0x160BA, name: "f160ba", f: f160ba, flags: 0, blocking: false },
    Native { pc: 0x16128, name: "f16128", f: f16128, flags: 0, blocking: false },
    Native { pc: 0x161F4, name: "f161f4", f: f161f4, flags: 0, blocking: false },
    Native { pc: 0x162E0, name: "f162e0", f: f162e0, flags: 0, blocking: false },
    Native { pc: 0x16364, name: "f16364", f: f16364, flags: 0, blocking: true },
    Native { pc: 0x165DE, name: "f165de", f: f165de, flags: 0, blocking: false },
    Native { pc: 0x1661A, name: "f1661a", f: f1661a, flags: 0, blocking: false },
    Native { pc: 0x16672, name: "f16672", f: f16672, flags: 0, blocking: false },
    Native { pc: 0x16682, name: "f16682", f: f16682, flags: 0, blocking: false },
    Native { pc: 0x166BA, name: "main_loop", f: main_loop, flags: 0, blocking: true },
    Native { pc: 0x16800, name: "f16800", f: f16800, flags: 0, blocking: false },
    Native { pc: 0x16870, name: "f16870", f: f16870, flags: 0, blocking: false },
    Native { pc: 0x16892, name: "f16892", f: f16892, flags: 0, blocking: false },
    Native { pc: 0x16920, name: "f16920", f: f16920, flags: 0, blocking: true },
    Native { pc: 0x16974, name: "f16974", f: f16974, flags: 0, blocking: false },
    Native { pc: 0x16984, name: "f16984", f: f16984, flags: 0, blocking: false },
    Native { pc: 0x1699A, name: "f1699a", f: f1699a, flags: 0, blocking: false },
    Native { pc: 0x16A30, name: "f16a30", f: f16a30, flags: 0, blocking: false },
    Native { pc: 0x16A3E, name: "f16a3e", f: f16a3e, flags: 0, blocking: false },
    Native { pc: 0x16A64, name: "f16a64", f: f16a64, flags: Z, blocking: false },
    Native { pc: 0x16A6E, name: "f16a6e", f: f16a6e, flags: Z, blocking: false },
    Native { pc: 0x16A8E, name: "f16a8e", f: f16a8e, flags: Z, blocking: false },
    Native { pc: 0x16ACA, name: "f16aca", f: f16aca, flags: 0, blocking: false },
    Native { pc: 0x16B14, name: "f16b14", f: f16b14, flags: 0, blocking: false },
    Native { pc: 0x16B80, name: "f16b80", f: f16b80, flags: 0, blocking: false },
    Native { pc: 0x16BE2, name: "f16be2", f: f16be2, flags: 0, blocking: false },
    Native { pc: 0x16C32, name: "f16c32", f: f16c32, flags: 0, blocking: false },
    Native { pc: 0x16C8E, name: "f16c8e", f: f16c8e, flags: 0, blocking: true },
    Native { pc: 0x16C90, name: "f16c90", f: f16c90, flags: Z, blocking: false },
    Native { pc: 0x16E08, name: "op_16e08", f: op_16e08, flags: 0, blocking: false },
    Native { pc: 0x16E12, name: "op_16e12", f: op_16e12, flags: 0, blocking: false },
    Native { pc: 0x16E52, name: "op_16e52", f: op_16e52, flags: 0, blocking: false },
    Native { pc: 0x16E6E, name: "op_16e6e", f: op_16e6e, flags: 0, blocking: false },
    Native { pc: 0x16E96, name: "op_16e96", f: op_16e96, flags: 0, blocking: false },
    Native { pc: 0x16EF0, name: "op_16ef0", f: op_16ef0, flags: 0, blocking: false },
    Native { pc: 0x16F4C, name: "op_16f4c", f: op_16f4c, flags: 0, blocking: false },
    Native { pc: 0x16F94, name: "op_16f94", f: op_16f94, flags: 0, blocking: false },
    Native { pc: 0x17018, name: "op_17018", f: op_17018, flags: 0, blocking: false },
    Native { pc: 0x1702C, name: "op_1702c", f: op_1702c, flags: 0, blocking: false },
    Native { pc: 0x1702E, name: "op_1702e", f: op_1702e, flags: 0, blocking: false },
    Native { pc: 0x17078, name: "op_17078", f: op_17078, flags: 0, blocking: false },
    Native { pc: 0x17090, name: "op_17090", f: op_17090, flags: 0, blocking: false },
    Native { pc: 0x170AA, name: "op_170aa", f: op_170aa, flags: 0, blocking: false },
    Native { pc: 0x170C4, name: "op_170c4", f: op_170c4, flags: 0, blocking: false },
    Native { pc: 0x170FA, name: "op_170fa", f: op_170fa, flags: 0, blocking: false },
    Native { pc: 0x17150, name: "op_17150", f: op_17150, flags: 0, blocking: false },
    Native { pc: 0x171D2, name: "op_171d2", f: op_171d2, flags: 0, blocking: false },
    Native { pc: 0x1720C, name: "op_1720c", f: op_1720c, flags: 0, blocking: false },
    Native { pc: 0x17248, name: "op_17248", f: op_17248, flags: 0, blocking: false },
    Native { pc: 0x17266, name: "op_17266", f: op_17266, flags: 0, blocking: false },
    Native { pc: 0x172C0, name: "op_172c0", f: op_172c0, flags: 0, blocking: false },
    Native { pc: 0x17300, name: "op_17300", f: op_17300, flags: 0, blocking: false },
    Native { pc: 0x17330, name: "op_17330", f: op_17330, flags: 0, blocking: false },
    Native { pc: 0x17358, name: "op_17358", f: op_17358, flags: 0, blocking: false },
    Native { pc: 0x17378, name: "op_17378", f: op_17378, flags: 0, blocking: false },
    Native { pc: 0x17394, name: "op_17394", f: op_17394, flags: 0, blocking: false },
    Native { pc: 0x173A4, name: "op_173a4", f: op_173a4, flags: 0, blocking: false },
    Native { pc: 0x173C0, name: "op_173c0", f: op_173c0, flags: 0, blocking: false },
    Native { pc: 0x173DC, name: "op_173dc", f: op_173dc, flags: 0, blocking: false },
    Native { pc: 0x173EC, name: "op_173ec", f: op_173ec, flags: 0, blocking: false },
    Native { pc: 0x17408, name: "op_17408", f: op_17408, flags: 0, blocking: false },
    Native { pc: 0x17418, name: "op_17418", f: op_17418, flags: 0, blocking: false },
    Native { pc: 0x17434, name: "op_17434", f: op_17434, flags: 0, blocking: false },
    Native { pc: 0x17444, name: "op_17444", f: op_17444, flags: 0, blocking: false },
    Native { pc: 0x17460, name: "op_17460", f: op_17460, flags: 0, blocking: false },
    Native { pc: 0x1761C, name: "f1761c", f: f1761c, flags: 0, blocking: false },
];
