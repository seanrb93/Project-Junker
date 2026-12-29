//! SUBCODE $D400-$E8C5: the jump slots, the level 3 timer handler, the level 2 command dispatcher, the frame
//! update and its state machine, the request queue at $B6000, and the slot lists at $9000 and $8E00.
//!
//! Stack trick: $E540 pops its own return address into D0 (`movem.l (a7)+,d0`) and so returns to its caller's
//! caller. Here it returns true in that case, with D0 holding the return address, and each caller returns at
//! once. Each caller passes the address following its `bsr` as `ret`.

use super::{abcd, call_sub, cdbios, divu, set_ccr, Native, C, N, S, Z};
use crate::cpu::Regs;
use crate::hw::Machine;

/// `d0.w`-style index: sign-extends the low word.
#[inline]
fn sx(v: u32) -> u32 {
    v as u16 as i16 as i32 as u32
}

/// `addq.b` / `addi.b` / `subq.b` on memory; returns the result.
fn add_b(m: &mut Machine, a: u32, n: u8) -> u8 {
    let v = m.srb(a).wrapping_add(n);
    m.swb(a, v);
    v
}

/// `addq.w` / `addi.w` / `subq.w` on memory; returns the result.
fn add_w(m: &mut Machine, a: u32, n: u16) -> u16 {
    let v = m.srw(a).wrapping_add(n);
    m.sww(a, v);
    v
}

/// `addq.l` on memory.
fn add_l(m: &mut Machine, a: u32, n: u32) {
    let v = m.srl(a).wrapping_add(n);
    m.swl(a, v);
}

/// N and Z as a move or tst sets them; V and C clear, X kept.
fn set_nz(r: &mut Regs, n: bool, z: bool) {
    r.n = n;
    r.z = z;
    r.v = false;
    r.c = false;
}

/// `add.w d0,d0`
fn double_d0(r: &mut Regs) {
    let v = r.d[0] as u16;
    r.dw(0, v.wrapping_add(v));
}

/// `move.w tbl(pc,d0.w),d0`: D0.w becomes the offset; returns the address `jmp tbl(pc,d0.w)` goes to.
fn jump_table(m: &mut Machine, r: &mut Regs, base: u32) -> u32 {
    let off = m.srw(base.wrapping_add(sx(r.d[0])));
    r.dw(0, off);
    base.wrapping_add(sx(off as u32))
}

// ---- the jump slots

/// $D400: two `nop`s, then the first slot.
pub fn d400(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d400", super::cycles::D400);
    d400_own(m, r);
    m.sub_leave("d400", caller);
}

fn d400_own(m: &mut Machine, r: &mut Regs) {
    slot_d404(m, r);
}
pub fn slot_d404(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d404", super::cycles::SLOT_D404);
    slot_d404_own(m, r);
    m.sub_leave("slot_d404", caller);
}

fn slot_d404_own(m: &mut Machine, r: &mut Regs) {
    d4c4(m, r);
}
pub fn slot_d40a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d40a", super::cycles::SLOT_D40A);
    slot_d40a_own(m, r);
    m.sub_leave("slot_d40a", caller);
}

fn slot_d40a_own(m: &mut Machine, r: &mut Regs) {
    d48e(m, r);
}
pub fn slot_d410(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d410", super::cycles::SLOT_D410);
    slot_d410_own(m, r);
    m.sub_leave("slot_d410", caller);
}

fn slot_d410_own(m: &mut Machine, r: &mut Regs) {
    e046(m, r);
}
pub fn slot_d416(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d416", super::cycles::SLOT_D416);
    slot_d416_own(m, r);
    m.sub_leave("slot_d416", caller);
}

fn slot_d416_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0xEEB6);
}
pub fn slot_d41c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d41c", super::cycles::SLOT_D41C);
    slot_d41c_own(m, r);
    m.sub_leave("slot_d41c", caller);
}

fn slot_d41c_own(m: &mut Machine, r: &mut Regs) {
    d7ea(m, r);
}
pub fn slot_d422(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d422", super::cycles::SLOT_D422);
    slot_d422_own(m, r);
    m.sub_leave("slot_d422", caller);
}

fn slot_d422_own(m: &mut Machine, r: &mut Regs) {
    d4c0(m, r);
}
pub fn slot_d428(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d428", super::cycles::SLOT_D428);
    slot_d428_own(m, r);
    m.sub_leave("slot_d428", caller);
}

fn slot_d428_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x150EE);
}
pub fn slot_d42e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d42e", super::cycles::SLOT_D42E);
    slot_d42e_own(m, r);
    m.sub_leave("slot_d42e", caller);
}

fn slot_d42e_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0xF326);
}
pub fn slot_d434(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d434", super::cycles::SLOT_D434);
    slot_d434_own(m, r);
    m.sub_leave("slot_d434", caller);
}

fn slot_d434_own(m: &mut Machine, r: &mut Regs) {
    e41a(m, r);
}
pub fn slot_d43a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d43a", super::cycles::SLOT_D43A);
    slot_d43a_own(m, r);
    m.sub_leave("slot_d43a", caller);
}

fn slot_d43a_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x150E8);
}
pub fn slot_d440(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d440", super::cycles::SLOT_D440);
    slot_d440_own(m, r);
    m.sub_leave("slot_d440", caller);
}

fn slot_d440_own(m: &mut Machine, r: &mut Regs) {
    e322(m, r);
}
pub fn slot_d446(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d446", super::cycles::SLOT_D446);
    slot_d446_own(m, r);
    m.sub_leave("slot_d446", caller);
}

fn slot_d446_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0xEEA0);
}
pub fn slot_d44c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d44c", super::cycles::SLOT_D44C);
    slot_d44c_own(m, r);
    m.sub_leave("slot_d44c", caller);
}

fn slot_d44c_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x150FA);
}
pub fn slot_d452(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d452", super::cycles::SLOT_D452);
    slot_d452_own(m, r);
    m.sub_leave("slot_d452", caller);
}

fn slot_d452_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0xF3F8);
}
pub fn slot_d458(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d458", super::cycles::SLOT_D458);
    slot_d458_own(m, r);
    m.sub_leave("slot_d458", caller);
}

fn slot_d458_own(m: &mut Machine, r: &mut Regs) {
    e4a0(m, r);
}
pub fn slot_d45e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d45e", super::cycles::SLOT_D45E);
    slot_d45e_own(m, r);
    m.sub_leave("slot_d45e", caller);
}

fn slot_d45e_own(m: &mut Machine, r: &mut Regs) {
    e81a(m, r);
}
pub fn slot_d464(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d464", super::cycles::SLOT_D464);
    slot_d464_own(m, r);
    m.sub_leave("slot_d464", caller);
}

fn slot_d464_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0xF68E);
}
pub fn slot_d46a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d46a", super::cycles::SLOT_D46A);
    slot_d46a_own(m, r);
    m.sub_leave("slot_d46a", caller);
}

fn slot_d46a_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0xF5E8);
}
pub fn slot_d470(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d470", super::cycles::SLOT_D470);
    slot_d470_own(m, r);
    m.sub_leave("slot_d470", caller);
}

fn slot_d470_own(m: &mut Machine, r: &mut Regs) {
    e2fe(m, r);
}
pub fn slot_d476(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d476", super::cycles::SLOT_D476);
    slot_d476_own(m, r);
    m.sub_leave("slot_d476", caller);
}

fn slot_d476_own(m: &mut Machine, r: &mut Regs) {
    e30a(m, r);
}
pub fn slot_d47c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d47c", super::cycles::SLOT_D47C);
    slot_d47c_own(m, r);
    m.sub_leave("slot_d47c", caller);
}

fn slot_d47c_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x166BA);
}
pub fn slot_d482(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d482", super::cycles::SLOT_D482);
    slot_d482_own(m, r);
    m.sub_leave("slot_d482", caller);
}

fn slot_d482_own(m: &mut Machine, r: &mut Regs) {
    d4dc(m, r);
}
pub fn slot_d488(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("slot_d488", super::cycles::SLOT_D488);
    slot_d488_own(m, r);
    m.sub_leave("slot_d488", caller);
}

fn slot_d488_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0xF446);
}

// ---- interrupts and small entries

/// $D48E: level 3 timer handler. Counts $7F81E up, and every $7FA07 ticks (down-counter $7870) calls $15106.
pub fn d48e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d48e", super::cycles::D48E);
    d48e_own(m, r);
    m.sub_leave("d48e", caller);
}

fn d48e_own(m: &mut Machine, r: &mut Regs) {
    add_b(m, 0x7F81E, 1);
    if add_b(m, 0x7870, 0xFF) == 0 {
        let v = m.srb(0x7FA07);
        m.swb(0x7870, v);
        call_sub(m, r, 0x15106);
    }
}

/// $D4AC: waits until $FF802F is non-zero or $78B0.w differs from its value on entry (kept in D0.w).
pub fn d4ac(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d4ac", super::cycles::D4AC);
    d4ac_own(m, r);
    m.sub_leave("d4ac", caller);
}

fn d4ac_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x78B0);
    r.dw(0, v);
    loop {
        if m.srb(0xFF802F) != 0 {
            return;
        }
        if m.srw(0x78B0) != r.d[0] as u16 {
            return;
        }
    }
}

/// $D4C0: `jmp $602A.w`.
pub fn d4c0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d4c0", super::cycles::D4C0);
    d4c0_own(m, r);
    m.sub_leave("d4c0", caller);
}

fn d4c0_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x602A);
}

/// $D4C4: calls $15100 when both $FF802F and $FF801F are zero.
pub fn d4c4(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d4c4", super::cycles::D4C4);
    d4c4_own(m, r);
    m.sub_leave("d4c4", caller);
}

fn d4c4_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0xFF802F) != 0 {
        return;
    }
    if m.srb(0xFF801F) != 0 {
        return;
    }
    call_sub(m, r, 0x15100);
}

/// $D4DC: level 2 command dispatcher on $FF802F; $FF goes to $DF14, the rest through the table at $D4F6.
pub fn d4dc(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d4dc", super::cycles::D4DC);
    d4dc_own(m, r);
    m.sub_leave("d4dc", caller);
}

fn d4dc_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    let v = m.srb(0xFF802F);
    r.db(0, v);
    if v == 0xFF {
        df14(m, r);
        return;
    }
    double_d0(r);
    match jump_table(m, r, 0xD4F6) {
        0xD504 => d504(m, r),
        0xD540 => d540(m, r),
        0xD548 => d548(m, r),
        0xD572 => d572(m, r),
        0xD59C => d59c(m, r),
        0xD5BE => d5be(m, r),
        0xDE42 => de42(m, r),
        a => panic!("command table $D4F6 target ${:x}", a),
    }
}

/// $D504: while $78AE is zero and the top nibble of $7980 isn't $F, the $D5CC update; otherwise next command.
pub fn d504(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d504", super::cycles::D504);
    d504_own(m, r);
    m.sub_leave("d504", caller);
}

fn d504_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x78AE) == 0 {
        let v = m.srb(0x7980);
        r.db(0, v);
        let v = v & 0xF0;
        r.db(0, v);
        if v != 0xF0 {
            d5cc(m, r);
            return;
        }
    }
    add_b(m, 0xFF802F, 1);
    m.swb(0x9B44, 0);
    m.swb(0x78AE, 0);
    m.swb(0x7892, 0);
    m.sww(0x788C, 1);
    r.d[0] = 0xFFFF_FFFF;
    r.dw(1, r.d[0] as u16);
    call_sub(m, r, 0x150EE);
}

/// $D540
pub fn d540(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d540", super::cycles::D540);
    d540_own(m, r);
    m.sub_leave("d540", caller);
}

fn d540_own(m: &mut Machine, _r: &mut Regs) {
    m.swb(0x9B44, 0);
}

/// $D548: when the $E2FE word is positive with low byte 0 or 5 and file driver call 2 returns C clear, next command.
pub fn d548(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d548", super::cycles::D548);
    d548_own(m, r);
    m.sub_leave("d548", caller);
}

fn d548_own(m: &mut Machine, r: &mut Regs) {
    e2fe(m, r);
    if r.n {
        return;
    }
    let v = r.d[0] as u8;
    if v != 0 && v != 5 {
        return;
    }
    r.a[6] = 0xA400;
    r.dw(0, 2);
    d4c0(m, r);
    if !r.c {
        add_b(m, 0xFF802F, 1);
    }
}

/// $D572
pub fn d572(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d572", super::cycles::D572);
    d572_own(m, r);
    m.sub_leave("d572", caller);
}

fn d572_own(m: &mut Machine, r: &mut Regs) {
    e2fe(m, r);
    if r.n {
        return;
    }
    let v = r.d[0] as u16 & 0xFF00;
    r.dw(0, v);
    if v != 0 && v != 0x500 {
        add_b(m, 0xFF802F, 1);
        e31a(m, r);
        return;
    }
    m.sww(0x784E, 0x20);
    add_b(m, 0xFF802F, 2);
}

/// $D59C
pub fn d59c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d59c", super::cycles::D59C);
    d59c_own(m, r);
    m.sub_leave("d59c", caller);
}

fn d59c_own(m: &mut Machine, r: &mut Regs) {
    e2fe(m, r);
    if r.n {
        return;
    }
    let v = r.d[0] as u16 & 0xFF00;
    r.dw(0, v);
    if v != 0 && v != 0x500 {
        return;
    }
    m.sww(0x784E, 0x20);
    add_b(m, 0xFF802F, 1);
}

/// $D5BE: counts $784E down, then next command.
pub fn d5be(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d5be", super::cycles::D5BE);
    d5be_own(m, r);
    m.sub_leave("d5be", caller);
}

fn d5be_own(m: &mut Machine, _r: &mut Regs) {
    if add_w(m, 0x784E, 0xFFFF) == 0 {
        add_b(m, 0xFF802F, 1);
    }
}

/// $D5CC: adds $78C8 to $78C4 and runs $D5FE; when that reaches 5 it may run twice.
pub fn d5cc(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d5cc", super::cycles::D5CC);
    d5cc_own(m, r);
    m.sub_leave("d5cc", caller);
}

fn d5cc_own(m: &mut Machine, r: &mut Regs) {
    m.swb(0x78C6, 0);
    m.swb(0x78C7, 0);
    let v = m.srw(0x78C8);
    r.dw(0, v);
    add_w(m, 0x78C4, v);
    if m.srw(0x78C4) != 5 {
        d5fe(m, r);
        return;
    }
    d5fe(m, r);
    if m.srb(0x78C7) != 0 {
        add_w(m, 0x78C4, 0xFFFF);
        return;
    }
    m.sww(0x78C4, 0);
    m.swb(0x78C6, 1);
    d5fe(m, r);
}

/// $D5FE: the frame update.
pub fn d5fe(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d5fe", super::cycles::D5FE);
    d5fe_own(m, r);
    m.sub_leave("d5fe", caller);
}

fn d5fe_own(m: &mut Machine, r: &mut Regs) {
    m.swl(0x7876, 0);
    m.swl(0x787A, 0);
    r.dw(0, 0x81);
    cdbios(m, r);
    let v = m.srw(r.a[0]);
    r.dw(0, v);
    if v == 0x100 {
        r.d[0] = m.srl(r.a[0].wrapping_add(8));
        if r.d[0] != 0xFFFF_FFFF {
            m.swl(0x7876, r.d[0]);
        }
        r.d[0] = m.srl(r.a[0].wrapping_add(0xC));
        if r.d[0] != 0xFFFF_FFFF {
            m.swl(0x787A, r.d[0]);
        }
    }
    call_sub(m, r, 0xFD96);
    while !m.stst(0xFF8003, 1) {}
    if m.srw(0xB6000) != 0 {
        return;
    }
    if m.srb(0x78C6) == 0 {
        d7b2(m, r);
        df86(m, r);
        dfd6(m, r);
        let v = m.srw(0xFF8018);
        r.dw(0, v);
        let v = v.wrapping_sub(m.srw(0x78B0));
        r.dw(0, v);
        m.sww(0x78B2, v);
        let v = m.srw(0xFF8018);
        m.sww(0x78B0, v);
    }
    if m.srw(0x7842) == 5 {
        // BCD counter $79EA-$79ED; X carries from one abcd to the next
        set_ccr(r, 4);
        r.d[1] = 1;
        let v = m.srb(0x79ED);
        r.db(0, v);
        let v = abcd(r, r.d[1] as u8, r.d[0] as u8);
        r.db(0, v);
        m.swb(0x79ED, v);
        if v == 0x60 {
            m.swb(0x79ED, 0);
            r.d[1] = 1;
            let v = m.srb(0x79EC);
            r.db(0, v);
            let v = abcd(r, r.d[1] as u8, r.d[0] as u8);
            r.db(0, v);
            m.swb(0x79EC, v);
            if v == 0x60 {
                m.swb(0x79EC, 0);
                r.d[1] = 1;
                let v = m.srb(0x79EB);
                r.db(0, v);
                let v = abcd(r, r.d[1] as u8, r.d[0] as u8);
                r.db(0, v);
                m.swb(0x79EB, v);
                if v == 0x60 {
                    m.swb(0x79EB, 0);
                    r.d[1] = 1;
                    let v = m.srb(0x79EA);
                    r.db(0, v);
                    let v = abcd(r, r.d[1] as u8, r.d[0] as u8);
                    r.db(0, v);
                    m.swb(0x79EA, v);
                    // The original's `move.b d0,$79EA.w` clears C before its `bcc`: the branch is always taken.
                    r.c = false;
                    if r.c {
                        m.sww(0x79EA, 0x9959);
                    }
                }
            }
        }
    }
    call_sub(m, r, 0x10990);
    let mut skip = m.srb(0x7887) != 0 || m.srb(0x7886) != 0;
    if !skip {
        df52(m, r);
        if m.srb(0x9B44) != 0 {
            call_sub(m, r, 0xFFC4);
            skip = m.srb(0x7887) != 0 || m.srb(0x7886) != 0;
        }
    }
    if !skip {
        e046(m, r);
        call_sub(m, r, 0xF7F0);
    }
    call_sub(m, r, 0xF446);
    let sp = r.a[7];
    call_sub(m, r, 0xED28);
    if r.a[7] != sp {
        // the sprite table filled up: $EE98 popped the return to here, so the frame ends now
        r.a[7] = sp;
        return;
    }
    e4b4(m, r);
    e846(m, r);
    e34e(m, r);
    if m.srb(0x9720) != 0 {
        call_sub(m, r, 0x13BC8);
    }
    let v = m.srb(0xB6409);
    m.swb(0x7892, v);
    let v = m.srw(0xB640A);
    m.sww(0x788C, v);
    let v = m.srw(0x7970);
    m.sww(0xFF8020, v);
    r.d[0] = 0;
    if m.srw(0x78B8) != 0 && m.srb(0x7983) == 1 {
        r.d[0] = 1;
    }
    m.sww(0x7972, r.d[0] as u16);
    m.swb(0xFF802E, r.d[0] as u8);
    if m.srb(0x78B4) != 0 {
        let v = m.srb(0x78B4);
        m.swb(0xB6404, v);
        m.swb(0x78B4, 0);
    }
    if m.srb(0x7891) != 0 {
        let v = m.srb(0x7891);
        m.swb(0xB6405, v);
        m.swb(0x7891, 0);
    }
    if m.srb(0x7867) != 0 {
        m.sww(0xB642E, 1);
        m.swb(0x7867, 0);
    }
}

/// $D7B2: waits for bit 6 of $FF800E to clear, copies 4 words $FF8010 -> $7980, and stores two differences.
pub fn d7b2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d7b2", super::cycles::D7B2);
    d7b2_own(m, r);
    m.sub_leave("d7b2", caller);
}

fn d7b2_own(m: &mut Machine, r: &mut Regs) {
    while m.stst(0xFF800E, 6) {}
    r.d[0] = 3;
    r.a[0] = 0xFF8010;
    r.a[1] = 0x7980;
    loop {
        let v = m.srw(r.a[0]);
        m.sww(r.a[1], v);
        r.a[0] = r.a[0].wrapping_add(2);
        r.a[1] = r.a[1].wrapping_add(2);
        if !r.dbf(0) {
            break;
        }
    }
    let v = m.srb(0x7986);
    r.db(0, v);
    let v = v.wrapping_sub(m.srb(0x7988));
    r.db(0, v);
    m.swb(0x798A, v);
    let v = m.srb(0x7987);
    r.db(0, v);
    let v = v.wrapping_sub(m.srb(0x7989));
    r.db(0, v);
    m.swb(0x798B, v);
}

/// $D7EA: file driver call 9 then 6 on name D1.w of the table at $D832, destination A1. C set if call 9 sets it.
pub fn d7ea(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("d7ea", super::cycles::D7EA);
    d7ea_own(m, r);
    m.sub_leave("d7ea", caller);
}

fn d7ea_own(m: &mut Machine, r: &mut Regs) {
    r.dw(0, 6);
    m.sww(0x9100, 0);
    m.sww(0x787E, 1);
    r.a[6] = 0xA400;
    r.dw(1, (r.d[1] as u16) << 4);
    r.d[1] = sx(r.d[1]);
    let (d0, d1, a1) = (r.d[0], r.d[1], r.a[1]);
    r.dw(0, 9);
    r.a[0] = 0xD832u32.wrapping_add(sx(r.d[1]));
    d4c0(m, r);
    r.d[0] = d0;
    r.d[1] = d1;
    r.a[1] = a1;
    if r.c {
        r.c = true;
        return;
    }
    r.a[0] = 0xD832u32.wrapping_add(sx(r.d[1]));
    d4c0(m, r);
    r.c = false;
}

/// $DE42: table command 6. Keeps six words across clearing $7800-$9DBF, restarts the file driver, and sets
/// $FF802F to $FF if $FF801F is $FF.
pub fn de42(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("de42", super::cycles::DE42);
    de42_own(m, r);
    m.sub_leave("de42", caller);
}

fn de42_own(m: &mut Machine, r: &mut Regs) {
    m.sclr(0xFF800F, 3);
    m.sclr(0xFF800F, 4);
    m.sset(0xFF800F, 0);
    r.a[0] = 0xFF8020;
    r.d[0] = 6;
    loop {
        m.sww(r.a[0], 0);
        r.a[0] = r.a[0].wrapping_add(2);
        if !r.dbf(0) {
            break;
        }
    }
    r.a[0] = 0x9DC0;
    for src in [0x7840u32, 0x78A2, 0x78B8, 0x78BA, 0x7988, 0x78C8] {
        let v = m.srw(src);
        m.sww(r.a[0], v);
        r.a[0] = r.a[0].wrapping_add(2);
    }
    r.a[0] = 0x7800;
    r.dw(0, 0x96F);
    r.d[1] = 0;
    loop {
        m.swl(r.a[0], r.d[1]);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(0) {
            break;
        }
    }
    r.a[0] = 0x9DC0;
    let v = m.srw(r.a[0]);
    r.a[0] = r.a[0].wrapping_add(2);
    r.dw(0, v);
    if v > 4 {
        r.d[0] = 4;
    }
    m.sww(0x7840, r.d[0] as u16);
    for dst in [0x78A2u32, 0x78B8, 0x78BA, 0x7988, 0x78C8] {
        let v = m.srw(r.a[0]);
        r.a[0] = r.a[0].wrapping_add(2);
        m.sww(dst, v);
    }
    m.sww(0x7842, 0xFFFF);
    m.swl(0x90C0, 0x8FF0);
    m.swb(0x9B44, 0);
    m.sww(0x7858, 0x400);
    m.sww(0x785A, 0x400);
    call_sub(m, r, 0x150E8);
    r.a[6] = 0xA400;
    r.dw(0, 0);
    d4c0(m, r);
    r.dw(0, 3);
    d4c0(m, r);
    if m.srb(0xFF801F) == 0xFF {
        m.swb(0xFF802F, 0xFF);
    }
}

/// $DF14: command $FF. Sets bit 2 of $FF800F, waits for bit 1 of $FF8003, clears $B6400 and $B6100 areas and $FF802F.
pub fn df14(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("df14", super::cycles::DF14);
    df14_own(m, r);
    m.sub_leave("df14", caller);
}

fn df14_own(m: &mut Machine, r: &mut Regs) {
    m.sset(0xFF800F, 2);
    while !m.stst(0xFF8003, 1) {}
    r.d[0] = 0;
    r.a[0] = 0xB6400;
    r.dw(7, 0xC);
    loop {
        m.swl(r.a[0], r.d[0]);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(7) {
            break;
        }
    }
    r.a[0] = 0xB6100;
    r.dw(7, 0x3F);
    loop {
        m.swl(r.a[0], r.d[0]);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(7) {
            break;
        }
    }
    m.swb(0xFF802F, 0);
}

/// $DF52: when the low nibble of $FF801E differs from that of $78B5, clears $980E/$980F by bits 7/6 and stores it.
pub fn df52(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("df52", super::cycles::DF52);
    df52_own(m, r);
    m.sub_leave("df52", caller);
}

fn df52_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(0xFF801E);
    r.db(0, v);
    r.db(1, v & 0xF);
    let w = m.srb(0x78B5);
    r.db(2, w & 0xF);
    if r.d[1] as u8 == r.d[2] as u8 {
        return;
    }
    if v & 0x80 != 0 {
        m.swb(0x980E, 0);
    }
    if v & 0x40 != 0 {
        m.swb(0x980F, 0);
    }
    m.swb(0x78B5, v);
}

/// $DF86: per-bit repeat counters at $7994 for the bytes $7981 and $7980; the result byte goes to $7993.
/// D1 only shifts on the bits where D0's bit was clear.
pub fn df86(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("df86", super::cycles::DF86);
    df86_own(m, r);
    m.sub_leave("df86", caller);
}

fn df86_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(0x7981);
    r.db(0, v);
    let v = m.srb(0x7980);
    r.db(1, v);
    r.a[0] = 0x7994;
    r.dw(2, 0);
    r.dw(4, 0);
    loop {
        let d4 = r.d[4] as u16;
        let v = r.d[0] as u8;
        r.db(0, v >> 1);
        let mut store = true;
        if v & 1 != 0 {
            r.db(3, 0x20);
            r.dw(4, d4 | 0x100);
        } else {
            let w = r.d[1] as u8;
            r.db(1, w >> 1);
            if w & 1 != 0 {
                r.dw(4, d4 & 0xFF);
                if add_b(m, r.a[0].wrapping_add(sx(r.d[2])), 0xFF) != 0 {
                    store = false;
                } else {
                    r.db(3, 4);
                    r.dw(4, (r.d[4] as u16) | 0x100);
                }
            } else {
                r.db(3, 0);
                r.dw(4, d4 & 0xFF);
            }
        }
        if store {
            m.swb(r.a[0].wrapping_add(sx(r.d[2])), r.d[3] as u8);
        }
        r.dw(4, (r.d[4] as u16).rotate_right(1));
        r.dw(2, (r.d[2] as u16).wrapping_add(1));
        if r.d[2] as u16 == 8 {
            break;
        }
    }
    m.swb(0x7993, r.d[4] as u8);
}

/// $DFD6: runs $DFF6 on $7980, $7981 and $7993, storing to $7990, $7991 and $7992.
pub fn dfd6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("dfd6", super::cycles::DFD6);
    dfd6_own(m, r);
    m.sub_leave("dfd6", caller);
}

fn dfd6_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(0x7980);
    r.db(0, v);
    dff6(m, r);
    m.swb(0x7990, r.d[1] as u8);
    let v = m.srb(0x7981);
    r.db(0, v);
    dff6(m, r);
    m.swb(0x7991, r.d[1] as u8);
    let v = m.srb(0x7993);
    r.db(0, v);
    dff6(m, r);
    m.swb(0x7992, r.d[1] as u8);
}

/// $DFF6: D1.b = D0.b with bits 6, 4, 5 moved to the positions in the 3-byte table row $78BA at $E034.
pub fn dff6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("dff6", super::cycles::DFF6);
    dff6_own(m, r);
    m.sub_leave("dff6", caller);
}

fn dff6_own(m: &mut Machine, r: &mut Regs) {
    r.db(1, r.d[0] as u8 & 0x8F);
    let v = m.srw(0x78BA);
    r.dw(2, v);
    r.d[2] = (r.d[2] as u16 as u32) * 3;
    r.a[0] = 0xE034;
    r.a[0] = r.a[0].wrapping_add(sx(r.d[2]));
    for bit in [6u32, 4, 5] {
        r.d[2] = 0;
        let v = m.srb(r.a[0]);
        r.a[0] = r.a[0].wrapping_add(1);
        r.db(2, v);
        if r.d[0] & (1 << bit) != 0 {
            r.d[1] |= 1 << (r.d[2] & 31); // bset on a data register is a long operation
        }
    }
}

// ---- $E046: the state machine on $7842 and $7844

/// $E046: counts $784A and dispatches on $7842.w through the table at $E05A. The initial state -1 ($DEC0) reads
/// the word in front of the table, at $E058.
pub fn e046(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e046", super::cycles::E046);
    e046_own(m, r);
    m.sub_leave("e046", caller);
}

fn e046_own(m: &mut Machine, r: &mut Regs) {
    add_w(m, 0x784A, 1);
    let v = m.srw(0x7842);
    r.dw(0, v);
    double_d0(r);
    match jump_table(m, r, 0xE05A) {
        0xE06A => e06a(m, r),
        0xE08A => e08a(m, r),
        0xE136 => e136(m, r),
        0xE1A0 => e1a0(m, r),
        0xE1DC => e1dc(m, r),
        0xE204 => {}
        0xE206 => e206(m, r),
        0xE22A => e22a(m, r),
        0xE2AE => e2ae(m, r),
        a => panic!("state table $E05A target ${:x}", a),
    }
}

/// $E06A: state -1. BIOS functions $10 (A0 = $E088) and $84 (D1.w = $FFFE), then state 0.
pub fn e06a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e06a", super::cycles::E06A);
    e06a_own(m, r);
    m.sub_leave("e06a", caller);
}

fn e06a_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0xE088;
    r.dw(0, 0x10);
    cdbios(m, r);
    r.dw(1, 0xFFFE);
    r.dw(0, 0x84);
    cdbios(m, r);
    m.sww(0x7842, 0);
}

/// $E08A: state 0, dispatches on $7844.w through the table at $E098.
pub fn e08a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e08a", super::cycles::E08A);
    e08a_own(m, r);
    m.sub_leave("e08a", caller);
}

fn e08a_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7844);
    r.dw(0, v);
    double_d0(r);
    match jump_table(m, r, 0xE098) {
        0xE0A0 => e0a0(m, r),
        0xE0CC => e0cc(m, r),
        0xE0F8 => e0f8(m, r),
        0xE120 => e120(m, r),
        a => panic!("state table $E098 target ${:x}", a),
    }
}

/// $E0A0: with interrupts masked, sets up $FF8030/$FF8032 and points the level 3 vector at $D48E.
pub fn e0a0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e0a0", super::cycles::E0A0);
    e0a0_own(m, r);
    m.sub_leave("e0a0", caller);
}

fn e0a0_own(m: &mut Machine, _r: &mut Regs) {
    let sr = m.sub_int_mask;
    m.sub_int_mask = 7;
    m.sww(0xFF8030, 0x87);
    m.swl(0x5F84, 0xD48E);
    let v = m.srw(0xFF8032);
    m.sww(0xFF8032, v | 8);
    m.swb(0x7870, 0x3C);
    m.set_sub_mask(sr);
    add_w(m, 0x7844, 1);
}

/// $E0CC
pub fn e0cc(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e0cc", super::cycles::E0CC);
    e0cc_own(m, r);
    m.sub_leave("e0cc", caller);
}

fn e0cc_own(m: &mut Machine, r: &mut Regs) {
    e2fe(m, r);
    let v = r.d[0] as u16 & 0xFF00;
    r.dw(0, v);
    if v != 0 && v != 0x500 {
        return;
    }
    call_sub(m, r, 0x16128);
    r.dw(1, 4);
    r.a[1] = 0x28000;
    d7ea(m, r);
    add_w(m, 0x7844, 1);
}

/// $E0F8: when the file driver is idle and $E2FE agrees, clears $787E and advances $7844.
pub fn e0f8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e0f8", super::cycles::E0F8);
    e0f8_own(m, r);
    m.sub_leave("e0f8", caller);
}

fn e0f8_own(m: &mut Machine, r: &mut Regs) {
    r.a[6] = 0xA400;
    r.dw(0, 2);
    d4c0(m, r);
    if r.c {
        return;
    }
    e2fe(m, r);
    if r.n {
        return;
    }
    let v = r.d[0] as u8 & 0xD;
    r.db(0, v);
    if v != 0 {
        return;
    }
    m.sww(0x787E, 0);
    add_w(m, 0x7844, 1);
}

/// $E120
pub fn e120(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e120", super::cycles::E120);
    e120_own(m, r);
    m.sub_leave("e120", caller);
}

fn e120_own(m: &mut Machine, _r: &mut Regs) {
    if m.srw(0xB6400) != 0 {
        m.sww(0x7846, 0);
        m.sww(0x7844, 0);
        add_w(m, 0x7842, 1);
    }
}

/// $E136: state 1. Runs the loaded code through the pointer at $28008 once $7844 reaches 2.
pub fn e136(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e136", super::cycles::E136);
    e136_own(m, r);
    m.sub_leave("e136", caller);
}

fn e136_own(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x7844) == 0 {
        m.sww(0x7896, 0);
        add_w(m, 0x7844, 1);
        r.dw(0, 0x1E);
        call_sub(m, r, 0x150F4);
        return;
    }
    if m.srw(0x7844) != 2 {
        let v = m.srb(0x1511E);
        r.db(0, v);
        let v = v & 0xF;
        r.db(0, v);
        if v == 0 {
            add_w(m, 0x7844, 1);
        }
        return;
    }
    r.a[0] = m.srl(0x28008);
    call_sub(m, r, r.a[0]);
    if m.srw(0x7846) == 0 {
        return;
    }
    m.sww(0x7846, 0);
    m.sww(0x7844, 0);
    add_w(m, 0x7842, 1);
    m.sww(0x7852, 0);
    m.swb(0x78AD, 1);
    if m.srw(0x785C) != 0 {
        m.sww(0x7842, 7);
        m.sww(0x7844, 0);
    }
}

/// $E1A0: state 2.
pub fn e1a0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e1a0", super::cycles::E1A0);
    e1a0_own(m, r);
    m.sub_leave("e1a0", caller);
}

fn e1a0_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x14A52);
    if m.srw(0x7846) != 0 {
        m.sww(0x7842, 7);
        m.sww(0x7844, 0);
        r.dw(0, 0xFF);
        call_sub(m, r, 0xF3F8);
        m.swb(0xB642D, 1);
        call_sub(m, r, 0xEEB6);
        e4a0(m, r);
        m.sclr(0xFF800F, 4);
    }
    m.sww(0x7846, 0);
}

/// $E1DC: state 3.
pub fn e1dc(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e1dc", super::cycles::E1DC);
    e1dc_own(m, r);
    m.sub_leave("e1dc", caller);
}

fn e1dc_own(m: &mut Machine, r: &mut Regs) {
    m.swb(0xB6402, 1);
    m.sww(0x7846, 0);
    m.sww(0x7844, 0);
    m.sww(0x7842, 0);
    r.a[0] = 0x8F00;
    r.dw(0, 0xF);
    r.d[1] = 0;
    loop {
        m.swl(r.a[0], r.d[1]);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(0) {
            break;
        }
    }
}

/// $E206: state 5.
pub fn e206(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e206", super::cycles::E206);
    e206_own(m, r);
    m.sub_leave("e206", caller);
}

fn e206_own(m: &mut Machine, _r: &mut Regs) {
    m.sset(0xFF800F, 3);
    if m.srw(0x7846) != 0 {
        m.sclr(0xFF800F, 3);
        m.sww(0x7844, 0);
        add_w(m, 0x7842, 1);
        m.sww(0x7846, 0);
    }
}

/// $E22A: state 6, dispatches on $7844.w through the table at $E238.
pub fn e22a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e22a", super::cycles::E22A);
    e22a_own(m, r);
    m.sub_leave("e22a", caller);
}

fn e22a_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7844);
    r.dw(0, v);
    double_d0(r);
    match jump_table(m, r, 0xE238) {
        0xE242 => e242(m, r),
        0xE26C => e26c(m, r),
        0xE0F8 => e0f8(m, r),
        0xE292 => e292(m, r),
        0xE2AC => {}
        a => panic!("state table $E238 target ${:x}", a),
    }
}

/// $E242 (the listing misdecodes the first instructions: `tst.w $83B0.l` / `bne $E26A`).
pub fn e242(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e242", super::cycles::E242);
    e242_own(m, r);
    m.sub_leave("e242", caller);
}

fn e242_own(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x83B0) != 0 {
        return;
    }
    call_sub(m, r, 0xF560);
    call_sub(m, r, 0xEEB6);
    m.swb(0x7891, 0xFF);
    m.sww(0x7898, 0);
    m.sww(0x7896, 0xFFFF);
    add_w(m, 0x7844, 1);
}

/// $E26C
pub fn e26c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e26c", super::cycles::E26C);
    e26c_own(m, r);
    m.sub_leave("e26c", caller);
}

fn e26c_own(m: &mut Machine, r: &mut Regs) {
    e2fe(m, r);
    let v = r.d[0] as u16 & 0xFF00;
    r.dw(0, v);
    if v != 0 && v != 0x500 {
        return;
    }
    r.dw(1, 0x34);
    r.a[1] = 0x28000;
    add_w(m, 0x7844, 1);
    d7ea(m, r);
}

/// $E292: runs the code through the pointer at $28008.
pub fn e292(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e292", super::cycles::E292);
    e292_own(m, r);
    m.sub_leave("e292", caller);
}

fn e292_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = m.srl(0x28008);
    call_sub(m, r, r.a[0]);
    if m.srw(0x7846) != 0 {
        m.swb(0x78AE, 0xFF);
        add_w(m, 0x7844, 1);
    }
}

/// $E2AE: state 7, dispatches on $7844.w through the table at $E2BC.
pub fn e2ae(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e2ae", super::cycles::E2AE);
    e2ae_own(m, r);
    m.sub_leave("e2ae", caller);
}

fn e2ae_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7844);
    r.dw(0, v);
    double_d0(r);
    match jump_table(m, r, 0xE2BC) {
        0xE2C6 => e2c6(m, r),
        0xE0F8 => e0f8(m, r),
        0xE2DA => e2da(m, r),
        0xE2EE => e2ee(m, r),
        a => panic!("state table $E2BC target ${:x}", a),
    }
}

/// $E2C6: file table entry $38 to $50000.
pub fn e2c6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e2c6", super::cycles::E2C6);
    e2c6_own(m, r);
    m.sub_leave("e2c6", caller);
}

fn e2c6_own(m: &mut Machine, r: &mut Regs) {
    r.dw(1, 0x38);
    r.a[1] = 0x50000;
    add_w(m, 0x7844, 1);
    d7ea(m, r);
}

/// $E2DA: file table entry $36 to $55000.
pub fn e2da(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e2da", super::cycles::E2DA);
    e2da_own(m, r);
    m.sub_leave("e2da", caller);
}

fn e2da_own(m: &mut Machine, r: &mut Regs) {
    r.dw(1, 0x36);
    r.a[1] = 0x55000;
    add_w(m, 0x7844, 1);
    d7ea(m, r);
}

/// $E2EE
pub fn e2ee(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e2ee", super::cycles::E2EE);
    e2ee_own(m, r);
    m.sub_leave("e2ee", caller);
}

fn e2ee_own(m: &mut Machine, _r: &mut Regs) {
    m.sww(0x7842, 5);
    m.sww(0x7844, 0);
    m.swb(0x78AD, 0xFF);
}

/// $E2FE: BIOS function $81; D0.w = the word at the returned A0, with N and Z from it.
pub fn e2fe(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e2fe", super::cycles::E2FE);
    e2fe_own(m, r);
    m.sub_leave("e2fe", caller);
}

fn e2fe_own(m: &mut Machine, r: &mut Regs) {
    r.dw(0, 0x81);
    cdbios(m, r);
    let v = m.srw(r.a[0]);
    r.dw(0, v);
    set_nz(r, v & 0x8000 != 0, v == 0);
}

/// $E30A: stores D0.w at $E318 (a data word in front of $E31A), BIOS function $12 with A0 pointing at it.
pub fn e30a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e30a", super::cycles::E30A);
    e30a_own(m, r);
    m.sub_leave("e30a", caller);
}

fn e30a_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0xE318;
    m.sww(r.a[0], r.d[0] as u16);
    r.dw(0, 0x12);
    cdbios(m, r);
}

/// $E31A: BIOS function 3.
pub fn e31a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e31a", super::cycles::E31A);
    e31a_own(m, r);
    m.sub_leave("e31a", caller);
}

fn e31a_own(m: &mut Machine, r: &mut Regs) {
    r.dw(0, 3);
    cdbios(m, r);
}

/// $E322: puts D6.w, A5, A6, D7.w in the first free 12-byte slot of the $B6000 queue (16 slots, or 4 with bit 3
/// of $FF800F set). No free slot: nothing written.
pub fn e322(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e322", super::cycles::E322);
    e322_own(m, r);
    m.sub_leave("e322", caller);
}

fn e322_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0xB6000;
    r.d[0] = 0xF;
    if m.stst(0xFF800F, 3) {
        r.d[0] = 3;
    }
    loop {
        let v = m.srw(r.a[0]);
        if v == 0 {
            break;
        }
        set_nz(r, v & 0x8000 != 0, false);
        r.a[0] = r.a[0].wrapping_add(0xC);
        if !r.dbf(0) {
            return;
        }
    }
    m.sww(r.a[0], r.d[6] as u16);
    r.a[0] = r.a[0].wrapping_add(2);
    m.swl(r.a[0], r.a[5]);
    r.a[0] = r.a[0].wrapping_add(4);
    m.swl(r.a[0], r.a[6]);
    r.a[0] = r.a[0].wrapping_add(4);
    let v = r.d[7] as u16;
    m.sww(r.a[0], v);
    r.a[0] = r.a[0].wrapping_add(2);
    set_nz(r, v & 0x8000 != 0, v == 0);
}

/// $E34E: handles $7887, then the list at $7880 while $7886 is set, queuing one request per $7884 count.
pub fn e34e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e34e", super::cycles::E34E);
    e34e_own(m, r);
    m.sub_leave("e34e", caller);
}

fn e34e_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x7887) != 0 {
        if m.srb(0x7887) == 1 {
            m.swb(0xB6403, 3);
            m.swb(0x7887, 2);
        } else {
            m.swb(0x7887, 0);
        }
        return;
    }
    if m.srb(0x7886) == 0 {
        return;
    }
    if m.srw(0x7884) != 0 {
        add_w(m, 0x7884, 0xFFFF);
        return;
    }
    if m.srw(0xB6000) != 0 {
        return;
    }
    r.a[0] = m.srl(0x7880);
    if m.srw(r.a[0]) == 0xFFFF {
        m.swb(0x7886, 0);
        return;
    }
    let v = m.srw(r.a[0].wrapping_add(4));
    m.sww(0x7884, v);
    r.d[0] = m.srl(r.a[0]);
    r.d[0] &= 0xFF_FFFF;
    r.a[5] = r.d[0];
    r.d[0] = 0;
    let v = m.srw(r.a[0].wrapping_add(6));
    r.dw(0, v);
    r.a[6] = r.d[0];
    if m.srb(0x78BD) == 0 {
        add_l(m, 0x7880, 8);
        call_sub(m, r, 0xF326);
        return;
    }
    if m.srw(0x78BE) == 0 {
        call_sub(m, r, 0xF32C);
        m.sww(0x78C0, r.d[7] as u16);
    }
    r.d[6] = 2;
    r.a[5] = 0x238000;
    r.d[0] = 0;
    let v = m.srw(0x78BE);
    r.dw(0, v);
    r.a[5] = r.a[5].wrapping_add(r.d[0]);
    r.a[6] = r.a[6].wrapping_add(r.d[0]);
    if m.srw(0x78C0) > 0x800 {
        add_w(m, 0x78C0, 0u16.wrapping_sub(0x800));
        r.dw(7, 0x800);
        add_w(m, 0x78BE, 0x800);
        e322(m, r);
    } else {
        let v = m.srw(0x78C0);
        r.dw(7, v);
        add_l(m, 0x7880, 8);
        m.sww(0x78BE, 0);
        e322(m, r);
    }
}

// ---- $E41A: the 16-byte slots at $9000-$90BF

/// $E41A: starts the script at A1 in the free slot after the one at $90C0. D7 = 0 with Z set if started; N and Z
/// come from the last slot tested otherwise, with D7.w = $FFFF. A type byte >= $80 first frees all type 6 slots.
pub fn e41a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e41a", super::cycles::E41A);
    e41a_own(m, r);
    m.sub_leave("e41a", caller);
}

fn e41a_own(m: &mut Machine, r: &mut Regs) {
    r.dw(7, 0xB);
    r.a[6] = m.srl(0x90C0);
    loop {
        r.a[6] = r.a[6].wrapping_add(0x10);
        if r.a[6] >= 0x90C0 {
            r.a[6] = 0x9000;
        }
        let v = m.srb(r.a[6]);
        if v == 0 {
            break;
        }
        set_nz(r, v & 0x80 != 0, false);
        if !r.dbf(7) {
            return;
        }
    }
    let a6 = r.a[6];
    m.swl(a6.wrapping_add(8), r.a[1]);
    let v = m.srb(r.a[1]);
    r.a[1] = r.a[1].wrapping_add(1);
    m.swb(a6, v);
    m.swb(a6.wrapping_add(1), 0);
    r.a[1] = r.a[1].wrapping_add(1);
    let v = m.srb(r.a[1]);
    r.a[1] = r.a[1].wrapping_add(1);
    m.swb(a6.wrapping_add(2), v);
    let v = m.srb(r.a[1]);
    r.a[1] = r.a[1].wrapping_add(1);
    m.swb(a6.wrapping_add(3), v);
    m.swl(a6.wrapping_add(4), r.a[1]);
    m.swb(a6.wrapping_add(0xC), 0);
    if m.srb(a6) >= 0x80 {
        r.a[6] = 0x9000;
        r.dw(7, 0xB);
        loop {
            if m.srb(r.a[6]) == 6 {
                m.swb(r.a[6], 0);
            }
            r.a[6] = r.a[6].wrapping_add(0x10);
            if !r.dbf(7) {
                break;
            }
        }
        r.a[6] = a6;
    }
    let v = m.srb(a6);
    m.swb(a6, v & 0x7F);
    r.d[7] = 0;
    set_nz(r, false, true);
}

/// $E4A0: clears the $9000 slots.
pub fn e4a0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e4a0", super::cycles::E4A0);
    e4a0_own(m, r);
    m.sub_leave("e4a0", caller);
}

fn e4a0_own(m: &mut Machine, r: &mut Regs) {
    r.a[6] = 0x9000;
    r.dw(0, 0x2F);
    r.d[1] = 0;
    loop {
        m.swl(r.a[6], r.d[1]);
        r.a[6] = r.a[6].wrapping_add(4);
        if !r.dbf(0) {
            break;
        }
    }
}

/// $E4B4: runs every active $9000 slot, starting after the one at $90C0.
pub fn e4b4(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e4b4", super::cycles::E4B4);
    e4b4_own(m, r);
    m.sub_leave("e4b4", caller);
}

fn e4b4_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x7886) != 0 {
        return;
    }
    m.swb(0x78CA, 0);
    r.a[1] = m.srl(0x90C0);
    r.dw(7, 0xB);
    loop {
        r.a[1] = r.a[1].wrapping_add(0x10);
        if r.a[1] >= 0x90C0 {
            r.a[1] = 0x9000;
        }
        if m.srb(r.a[1]) != 0 {
            e4ee(m, r);
        }
        if !r.dbf(7) {
            break;
        }
    }
    m.swl(0x90C0, r.a[1]);
}

/// $E4EE: dispatches on the type byte of slot A1 through the long table at $E4FC.
pub fn e4ee(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e4ee", super::cycles::E4EE);
    e4ee_own(m, r);
    m.sub_leave("e4ee", caller);
}

fn e4ee_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    let v = m.srb(r.a[1]);
    r.db(0, v);
    r.dw(0, (r.d[0] as u16) << 2);
    r.a[2] = m.srl(0xE4FCu32.wrapping_add(sx(r.d[0])));
    match r.a[2] {
        0xE4EC => {} // an rts
        0xE576 => e576(m, r),
        0xE6AC => e6ac(m, r),
        0xE5C6 => e5c6(m, r),
        0xE6A2 => e6a2(m, r),
        0xE61A => e61a(m, r),
        0xE598 => e598(m, r),
        0xE70E => e70e(m, r),
        0xE750 => e750(m, r),
        0xE6CE => e6ce(m, r),
        0xE67E => e67e(m, r),
        a => panic!("slot type table $E4FC target ${:x}", a),
    }
}

/// $E528: A2 = the long at the slot's script pointer, A3 = $B6100 + offset byte 2 of the slot.
pub fn e528(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e528", super::cycles::E528);
    e528_own(m, r);
    m.sub_leave("e528", caller);
}

fn e528_own(m: &mut Machine, r: &mut Regs) {
    let a1 = r.a[1];
    r.a[2] = m.srl(a1.wrapping_add(4));
    r.a[2] = m.srl(r.a[2]);
    r.a[3] = 0xB6100;
    let v = m.srb(a1.wrapping_add(2));
    r.db(1, v);
    r.dw(1, (r.d[1] as u16) & 0xFF);
    r.a[3] = r.a[3].wrapping_add(sx(r.d[1]));
}

/// $E540: the slot's delay. While byte 1 is non-zero it counts down and the original pops its own return address
/// into D0, returning to its caller's caller: returns true here, and the caller must return at once. `ret` is the
/// address following the caller's `bsr`. Otherwise reloads the delay and sets a bit of $B6404 by bit 7 of byte 2.
fn e540(m: &mut Machine, r: &mut Regs, ret: u32) -> bool {
    let a1 = r.a[1];
    if m.srb(a1.wrapping_add(1)) != 0 {
        add_b(m, a1.wrapping_add(1), 0xFF);
        r.d[0] = ret;
        return true;
    }
    r.a[2] = m.srl(a1.wrapping_add(8));
    let v = m.srb(r.a[2].wrapping_add(1));
    m.swb(a1.wrapping_add(1), v);
    if m.stst(a1.wrapping_add(2), 7) {
        m.sset(0xB6404, 1);
    } else {
        m.sset(0xB6404, 0);
    }
    false
}

/// `moveq #0,d0` `move.b 3(a1),d0` `move.w (a2)+,(a3)+` `dbra d0`, shared by $E576 and $E598, then the next script entry.
fn copy_step(m: &mut Machine, r: &mut Regs) {
    let a1 = r.a[1];
    r.d[0] = 0;
    let v = m.srb(a1.wrapping_add(3));
    r.db(0, v);
    loop {
        let v = m.srw(r.a[2]);
        m.sww(r.a[3], v);
        r.a[2] = r.a[2].wrapping_add(2);
        r.a[3] = r.a[3].wrapping_add(2);
        if !r.dbf(0) {
            break;
        }
    }
    add_l(m, a1.wrapping_add(4), 4);
    r.a[2] = m.srl(a1.wrapping_add(4));
}

/// $E576: type 1. Copies a script entry to $B6100; the end of the script ($FFFF) frees the slot.
pub fn e576(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e576", super::cycles::E576);
    e576_own(m, r);
    m.sub_leave("e576", caller);
}

fn e576_own(m: &mut Machine, r: &mut Regs) {
    if e540(m, r, 0xE578) {
        return;
    }
    e528(m, r);
    copy_step(m, r);
    if m.srw(r.a[2]) == 0xFFFF {
        m.sww(r.a[1], 0);
    }
}

/// $E598: type 6. As $E576, but the end of the script restarts it.
pub fn e598(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e598", super::cycles::E598);
    e598_own(m, r);
    m.sub_leave("e598", caller);
}

fn e598_own(m: &mut Machine, r: &mut Regs) {
    if e540(m, r, 0xE59A) {
        return;
    }
    e528(m, r);
    copy_step(m, r);
    if m.srw(r.a[2]) == 0xFFFF {
        let a1 = r.a[1];
        r.a[2] = m.srl(a1.wrapping_add(8));
        r.a[2] = r.a[2].wrapping_add(4);
        m.swl(a1.wrapping_add(4), r.a[2]);
    }
}

/// `lea $b6100.l,a2` `move.b 2(a1),d1` `andi.w #$ff,d1` `adda.w d1,a2` `move.b 3(a1),d0`
fn words_setup(m: &mut Machine, r: &mut Regs) {
    let a1 = r.a[1];
    r.a[2] = 0xB6100;
    let v = m.srb(a1.wrapping_add(2));
    r.db(1, v);
    r.dw(1, (r.d[1] as u16) & 0xFF);
    r.a[2] = r.a[2].wrapping_add(sx(r.d[1]));
    let v = m.srb(a1.wrapping_add(3));
    r.db(0, v);
}

/// $E5C6: type 3. Steps D0.w+1 words at $B6100+offset down towards 0, and frees the slot after 8 passes.
pub fn e5c6(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e5c6", super::cycles::E5C6);
    e5c6_own(m, r);
    m.sub_leave("e5c6", caller);
}

fn e5c6_own(m: &mut Machine, r: &mut Regs) {
    if e540(m, r, 0xE5CA) {
        return;
    }
    m.fade_pass(r.a[1]);
    words_setup(m, r);
    let (d1, d2) = (r.d[1], r.d[2]);
    loop {
        let high = m.srb(r.a[2]);
        let v = high;
        r.db(1, v);
        if v != 0 {
            r.db(1, v.wrapping_sub(2));
        }
        m.swb(r.a[2], r.d[1] as u8);
        let new_high = r.d[1] as u8;
        r.a[2] = r.a[2].wrapping_add(1);
        let low = m.srb(r.a[2]);
        let v = low & 0xF0;
        r.db(1, v);
        if v != 0 {
            r.db(1, v.wrapping_sub(0x20));
        }
        let v = m.srb(r.a[2]) & 0xF;
        r.db(2, v);
        if v != 0 {
            r.db(2, v.wrapping_sub(2));
        }
        let v = (r.d[2] as u8).wrapping_add(r.d[1] as u8);
        r.db(2, v);
        m.swb(r.a[2], v);
        m.fade_step(r.a[2] - 1, u16::from_be_bytes([high, low]), u16::from_be_bytes([new_high, v]));
        r.a[2] = r.a[2].wrapping_add(1);
        if !r.dbf(0) {
            break;
        }
    }
    r.d[1] = d1;
    r.d[2] = d2;
    e7fa(m, r);
    if !r.c {
        m.swb(r.a[1], 0);
    }
}

/// $E61A: type 5. As $E5C6, stepping up towards $E.
pub fn e61a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e61a", super::cycles::E61A);
    e61a_own(m, r);
    m.sub_leave("e61a", caller);
}

fn e61a_own(m: &mut Machine, r: &mut Regs) {
    if e540(m, r, 0xE61E) {
        return;
    }
    m.fade_pass(r.a[1]);
    words_setup(m, r);
    let (d1, d2) = (r.d[1], r.d[2]);
    loop {
        let high = m.srb(r.a[2]);
        let v = high & 0xF;
        r.db(1, v);
        if v != 0xE {
            r.db(1, v.wrapping_add(2));
        }
        m.swb(r.a[2], r.d[1] as u8);
        let new_high = r.d[1] as u8;
        r.a[2] = r.a[2].wrapping_add(1);
        let low = m.srb(r.a[2]);
        let v = low & 0xF0;
        r.db(1, v);
        if v != 0xE0 {
            r.db(1, v.wrapping_add(0x20));
        }
        let v = m.srb(r.a[2]) & 0xF;
        r.db(2, v);
        if v != 0xE {
            r.db(2, v.wrapping_add(2));
        }
        let v = (r.d[2] as u8).wrapping_add(r.d[1] as u8);
        r.db(2, v);
        m.swb(r.a[2], v);
        m.fade_step(r.a[2] - 1, u16::from_be_bytes([high, low]), u16::from_be_bytes([new_high, v]));
        r.a[2] = r.a[2].wrapping_add(1);
        if !r.dbf(0) {
            break;
        }
    }
    r.d[1] = d1;
    r.d[2] = d2;
    e7fa(m, r);
    if !r.c {
        m.swb(r.a[1], 0);
    }
}

/// $E67E: type 10. Clears the words and frees the slot.
pub fn e67e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e67e", super::cycles::E67E);
    e67e_own(m, r);
    m.sub_leave("e67e", caller);
}

fn e67e_own(m: &mut Machine, r: &mut Regs) {
    if e540(m, r, 0xE682) {
        return;
    }
    words_setup(m, r);
    loop {
        m.sww(r.a[2], 0);
        r.a[2] = r.a[2].wrapping_add(2);
        if !r.dbf(0) {
            break;
        }
    }
    m.sww(r.a[1], 0);
}

/// $E6A2: type 4. Fills with $EEE (the word of D0), then runs on as type 9.
pub fn e6a2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e6a2", super::cycles::E6A2);
    e6a2_own(m, r);
    m.sub_leave("e6a2", caller);
}

fn e6a2_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0x0EEE_0EEE;
    e6ae(m, r);
}

/// $E6AC: type 2. Fills with 0, then runs on as type 9.
pub fn e6ac(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e6ac", super::cycles::E6AC);
    e6ac_own(m, r);
    m.sub_leave("e6ac", caller);
}

fn e6ac_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    e6ae(m, r);
}

/// $E6AE: fills the words with D0.w, sets the slot's type to 9 and falls into $E6CE.
fn e6ae(m: &mut Machine, r: &mut Regs) {
    let a1 = r.a[1];
    r.d[1] = 0;
    r.d[2] = r.d[1];
    let v = m.srb(a1.wrapping_add(3));
    r.db(1, v);
    r.a[2] = 0xB6100;
    let v = m.srb(a1.wrapping_add(2));
    r.db(2, v);
    r.a[2] = r.a[2].wrapping_add(r.d[2]);
    loop {
        m.sww(r.a[2], r.d[0] as u16);
        r.a[2] = r.a[2].wrapping_add(2);
        if !r.dbf(1) {
            break;
        }
    }
    m.swb(a1, 9);
    e6ce(m, r);
}

/// $E6CE: type 9. Steps each word at A3 towards its own word in the script, and frees the slot after 8 passes.
pub fn e6ce(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e6ce", super::cycles::E6CE);
    e6ce_own(m, r);
    m.sub_leave("e6ce", caller);
}

fn e6ce_own(m: &mut Machine, r: &mut Regs) {
    if e540(m, r, 0xE6D2) {
        return;
    }
    m.fade_pass(r.a[1]);
    let d7 = r.d[7];
    e528(m, r);
    r.d[6] = 0;
    r.d[7] = r.d[6];
    let v = m.srb(r.a[1].wrapping_add(3));
    r.db(7, v);
    loop {
        let v = m.srw(r.a[2]);
        r.dw(0, v & 0xF);
        let v = m.srw(r.a[2]);
        r.dw(1, v & 0xF0);
        let v = m.srw(r.a[2]);
        r.a[2] = r.a[2].wrapping_add(2);
        r.dw(2, v & 0xF00);
        e7a8(m, r);
        if !r.dbf(7) {
            break;
        }
    }
    e7fa(m, r);
    if !r.c {
        m.sww(r.a[1], 0);
    }
    r.d[7] = d7;
}

/// $E70E: type 7. Steps all the words at A3 towards the script's first word, and frees the slot after 8 passes.
pub fn e70e(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e70e", super::cycles::E70E);
    e70e_own(m, r);
    m.sub_leave("e70e", caller);
}

fn e70e_own(m: &mut Machine, r: &mut Regs) {
    if e540(m, r, 0xE712) {
        return;
    }
    m.fade_pass(r.a[1]);
    let d7 = r.d[7];
    e528(m, r);
    r.d[6] = 0;
    r.d[7] = r.d[6];
    let v = m.srb(r.a[1].wrapping_add(3));
    r.db(7, v);
    let v = m.srw(r.a[2]);
    r.dw(0, v & 0xF);
    let v = m.srw(r.a[2]);
    r.dw(1, v & 0xF0);
    let v = m.srw(r.a[2]);
    r.dw(2, v & 0xF00);
    loop {
        e7a8(m, r);
        if !r.dbf(7) {
            break;
        }
    }
    e7fa(m, r);
    if !r.c {
        m.swb(r.a[1], 0);
    }
    r.d[7] = d7;
}

/// $E750: type 8. As $E6CE towards the mean of each script word's three nibbles.
pub fn e750(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e750", super::cycles::E750);
    e750_own(m, r);
    m.sub_leave("e750", caller);
}

fn e750_own(m: &mut Machine, r: &mut Regs) {
    if e540(m, r, 0xE754) {
        return;
    }
    m.fade_pass(r.a[1]);
    let d7 = r.d[7];
    e528(m, r);
    r.d[6] = 0;
    r.d[7] = r.d[6];
    let v = m.srb(r.a[1].wrapping_add(3));
    r.db(7, v);
    loop {
        let v = m.srw(r.a[2]);
        r.dw(0, v & 0xF);
        let v = m.srw(r.a[2]);
        r.dw(1, (v & 0xF0) >> 4);
        r.dw(0, (r.d[0] as u16).wrapping_add(r.d[1] as u16));
        let v = m.srw(r.a[2]);
        r.a[2] = r.a[2].wrapping_add(2);
        r.dw(2, (v & 0xF00) >> 8);
        r.dw(0, (r.d[0] as u16).wrapping_add(r.d[2] as u16));
        r.d[0] = divu(r.d[0], 3);
        r.d[0] &= 0xFFFE;
        r.dw(1, (r.d[0] as u16) << 4);
        r.dw(2, (r.d[0] as u16) << 8);
        e7a8(m, r);
        if !r.dbf(7) {
            break;
        }
    }
    e7fa(m, r);
    if !r.c {
        m.sww(r.a[1], 0);
    }
    r.d[7] = d7;
}

/// $E7A8: steps the three fields of the word at A3 by one step (2, $20, $200) towards D0, D1, D2; A3 advances, D6
/// counts the fields that moved.
pub fn e7a8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e7a8", super::cycles::E7A8);
    e7a8_own(m, r);
    m.sub_leave("e7a8", caller);
}

fn e7a8_own(m: &mut Machine, r: &mut Regs) {
    let old = m.srw(r.a[3]);
    r.dw(3, old & 0xF);
    let v = m.srw(r.a[3]);
    r.dw(4, v & 0xF0);
    let v = m.srw(r.a[3]);
    r.dw(5, v & 0xF00);
    for (t, f, step) in [(0usize, 3usize, 2u16), (1, 4, 0x20), (2, 5, 0x200)] {
        let (target, field) = (r.d[t] as u16 as i16, r.d[f] as u16 as i16);
        if field != target {
            r.dw(6, (r.d[6] as u16).wrapping_add(1));
            let v = if field > target { (field as u16).wrapping_sub(step) } else { (field as u16).wrapping_add(step) };
            r.dw(f, v);
        }
    }
    let v = r.d[3] as u16 | r.d[4] as u16 | r.d[5] as u16;
    r.dw(3, v);
    m.sww(r.a[3], v);
    m.fade_step(r.a[3], old, v);
    r.a[3] = r.a[3].wrapping_add(2);
}

/// $E7FA: counts byte $C of the slot; C set while below 8.
pub fn e7fa(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e7fa", super::cycles::E7FA);
    e7fa_own(m, r);
    m.sub_leave("e7fa", caller);
}

fn e7fa_own(m: &mut Machine, r: &mut Regs) {
    let a = r.a[1].wrapping_add(0xC);
    add_b(m, a, 1);
    r.c = m.srb(a) < 8;
}

// ---- the 8-byte slots at $8E00

/// $E806: clears the $8E00 slots.
pub fn e806(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e806", super::cycles::E806);
    e806_own(m, r);
    m.sub_leave("e806", caller);
}

fn e806_own(m: &mut Machine, r: &mut Regs) {
    r.a[6] = 0x8E00;
    r.dw(0, 0xD);
    r.d[1] = 0;
    loop {
        m.swl(r.a[6], r.d[1]);
        r.a[6] = r.a[6].wrapping_add(4);
        if !r.dbf(0) {
            break;
        }
    }
}

/// $E81A: starts the script at A1 in the first free of 7 slots at $8E00. N and Z: from A1 if started, else from the
/// last slot tested with D7.w = $FFFF.
pub fn e81a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e81a", super::cycles::E81A);
    e81a_own(m, r);
    m.sub_leave("e81a", caller);
}

fn e81a_own(m: &mut Machine, r: &mut Regs) {
    r.dw(7, 6);
    r.a[6] = 0x8E00;
    loop {
        let v = m.srb(r.a[6]);
        if v == 0 {
            let v = m.srb(r.a[1]);
            r.a[1] = r.a[1].wrapping_add(1);
            m.swb(r.a[6], v);
            m.swb(r.a[6].wrapping_add(1), 0);
            r.a[1] = r.a[1].wrapping_add(1);
            m.swl(r.a[6].wrapping_add(2), r.a[1]);
            set_nz(r, r.a[1] & 0x8000_0000 != 0, r.a[1] == 0);
            return;
        }
        set_nz(r, v & 0x80 != 0, false);
        r.a[6] = r.a[6].wrapping_add(8);
        if !r.dbf(7) {
            return;
        }
    }
}

/// $E846: runs the $8E00 slots. A slot with bit 6 set is run and the loop goes on; the first active slot without
/// it is entered with `bne` rather than `bsr`, so its return ends this routine.
pub fn e846(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e846", super::cycles::E846);
    e846_own(m, r);
    m.sub_leave("e846", caller);
}

fn e846_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x7886) != 0 {
        return;
    }
    call_sub(m, r, 0xEB28);
    r.a[1] = 0x8E00;
    r.dw(5, 6);
    loop {
        if m.stst(r.a[1], 6) {
            let d5 = r.d[5];
            e880(m, r);
            r.d[5] = d5;
        } else if m.srb(r.a[1]) != 0 {
            e880(m, r);
            return;
        }
        r.a[1] = r.a[1].wrapping_add(8);
        if !r.dbf(5) {
            return;
        }
    }
}

/// $E880: bits 4-5 of the slot's type select the long stored to $8E38; the low nibble selects a pointer in the table
/// that starts at $E89E, read at run time.
pub fn e880(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("e880", super::cycles::E880);
    e880_own(m, r);
    m.sub_leave("e880", caller);
}

fn e880_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    let v = m.srb(r.a[1]);
    r.db(0, v);
    r.dw(1, r.d[0] as u16);
    r.dw(1, (r.d[1] as u16) & 0x30);
    r.dw(1, (r.d[1] as u16) >> 2);
    let v = m.srl(0xE8B6u32.wrapping_add(sx(r.d[1])));
    m.swl(0x8E38, v);
    r.dw(0, (r.d[0] as u16) & 0xF);
    r.dw(0, (r.d[0] as u16) << 2);
    r.a[2] = m.srl(0xE89Eu32.wrapping_add(sx(r.d[0])));
    call_sub(m, r, r.a[2]);
}

macro_rules! native {
    ($pc:expr, $f:ident, $flags:expr, $blocking:expr) => {
        Native { pc: $pc, name: stringify!($f), f: $f, flags: $flags, blocking: $blocking }
    };
}

pub const TABLE: &[Native] = &[
    native!(0xD400, d400, 0, false),
    native!(0xD404, slot_d404, 0, false),
    native!(0xD40A, slot_d40a, 0, false),
    native!(0xD410, slot_d410, 0, false),
    native!(0xD416, slot_d416, 0, false),
    native!(0xD41C, slot_d41c, C, false),
    native!(0xD422, slot_d422, C, false),
    native!(0xD428, slot_d428, 0, false),
    native!(0xD42E, slot_d42e, 0, false),
    native!(0xD434, slot_d434, N | Z, false),
    native!(0xD43A, slot_d43a, 0, false),
    native!(0xD440, slot_d440, N | Z, false),
    native!(0xD446, slot_d446, 0, false),
    native!(0xD44C, slot_d44c, 0, false),
    native!(0xD452, slot_d452, 0, false),
    native!(0xD458, slot_d458, 0, false),
    native!(0xD45E, slot_d45e, N | Z, false),
    native!(0xD464, slot_d464, 0, false),
    native!(0xD46A, slot_d46a, 0, false),
    native!(0xD470, slot_d470, N | Z, false),
    native!(0xD476, slot_d476, 0, false),
    native!(0xD47C, slot_d47c, 0, true),
    native!(0xD482, slot_d482, 0, true),
    native!(0xD488, slot_d488, 0, false),
    native!(0xD48E, d48e, 0, false),
    native!(0xD4AC, d4ac, 0, true),
    native!(0xD4C0, d4c0, C, false),
    native!(0xD4C4, d4c4, 0, false),
    native!(0xD4DC, d4dc, 0, true),
    native!(0xD504, d504, 0, true),
    native!(0xD540, d540, 0, false),
    native!(0xD548, d548, 0, false),
    native!(0xD572, d572, 0, false),
    native!(0xD59C, d59c, 0, false),
    native!(0xD5BE, d5be, 0, false),
    native!(0xD5CC, d5cc, 0, true),
    native!(0xD5FE, d5fe, 0, true),
    native!(0xD7B2, d7b2, 0, true),
    native!(0xD7EA, d7ea, C, false),
    native!(0xDE42, de42, 0, false),
    native!(0xDF14, df14, 0, true),
    native!(0xDF52, df52, 0, false),
    native!(0xDF86, df86, 0, false),
    native!(0xDFD6, dfd6, 0, false),
    native!(0xDFF6, dff6, 0, false),
    native!(0xE046, e046, 0, false),
    native!(0xE06A, e06a, 0, false),
    native!(0xE08A, e08a, 0, false),
    native!(0xE0A0, e0a0, 0, false),
    native!(0xE0CC, e0cc, 0, false),
    native!(0xE0F8, e0f8, 0, false),
    native!(0xE120, e120, 0, false),
    native!(0xE136, e136, 0, false),
    native!(0xE1A0, e1a0, 0, false),
    native!(0xE1DC, e1dc, 0, false),
    native!(0xE206, e206, 0, false),
    native!(0xE22A, e22a, 0, false),
    native!(0xE242, e242, 0, false),
    native!(0xE26C, e26c, 0, false),
    native!(0xE292, e292, 0, false),
    native!(0xE2AE, e2ae, 0, false),
    native!(0xE2C6, e2c6, 0, false),
    native!(0xE2DA, e2da, 0, false),
    native!(0xE2EE, e2ee, 0, false),
    native!(0xE2FE, e2fe, N | Z, false),
    native!(0xE30A, e30a, 0, false),
    native!(0xE31A, e31a, 0, false),
    native!(0xE322, e322, N | Z, false),
    native!(0xE34E, e34e, 0, false),
    native!(0xE41A, e41a, N | Z, false),
    native!(0xE4A0, e4a0, 0, false),
    native!(0xE4B4, e4b4, 0, false),
    native!(0xE4EE, e4ee, 0, false),
    native!(0xE528, e528, 0, false),
    native!(0xE576, e576, 0, false),
    native!(0xE598, e598, 0, false),
    native!(0xE5C6, e5c6, 0, false),
    native!(0xE61A, e61a, 0, false),
    native!(0xE67E, e67e, 0, false),
    native!(0xE6A2, e6a2, 0, false),
    native!(0xE6AC, e6ac, 0, false),
    native!(0xE6CE, e6ce, 0, false),
    native!(0xE70E, e70e, 0, false),
    native!(0xE750, e750, 0, false),
    native!(0xE7A8, e7a8, 0, false),
    native!(0xE7FA, e7fa, C, false),
    native!(0xE806, e806, 0, false),
    native!(0xE81A, e81a, N | Z, false),
    native!(0xE846, e846, 0, false),
    native!(0xE880, e880, 0, false),
];
