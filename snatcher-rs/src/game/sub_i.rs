//! Sub CPU, SUBCODE $1763E to $177A3: the last routines of the script interpreter. A2 = script base, A3 = script
//! position, A5 = output command list, A6 = data stack. All but $1763E are reached through the table at $16CDC
//! (base $15400), by way of `jmp (a0,d0.w)` at $16980; $1763E is called from $17324.
//!
//! Code ends with the `bra.w` at $177A0. $177A4 to the end of the file ($1A376) is data, read through pointers in
//! the blocks at $ECB6, $ECC4 and $146F4 onwards; there is nothing to translate there.

use super::{call_sub, Native, S};
use crate::cpu::Regs;
use crate::hw::Machine;

/// `move.w v,(a5)+`
fn put(m: &mut Machine, r: &mut Regs, v: u16) {
    m.sww(r.a[5], v);
    r.a[5] = r.a[5].wrapping_add(2);
}

/// `move.w v,-(a6)`
fn push(m: &mut Machine, r: &mut Regs, v: u16) {
    r.a[6] = r.a[6].wrapping_sub(2);
    m.sww(r.a[6], v);
}

/// `(a6)+`, word.
fn pop(m: &mut Machine, r: &mut Regs) -> u16 {
    let v = m.srw(r.a[6]);
    r.a[6] = r.a[6].wrapping_add(2);
    v
}

/// `movea.w aN,...` and the index `aN.w`.
fn sext(a: u32) -> u32 {
    a as u16 as i16 as i32 as u32
}

/// `sCC.b d5` `ext.w d5`
fn set_d5(r: &mut Regs, cond: bool) {
    r.dw(5, if cond { 0xFFFF } else { 0 });
}

/// The start shared by the two-operand routines, up to and including the second `bsr.w $16aca`, which runs from the
/// A4 the first one left. The first call's D5 is left on the data stack and the second call's in D5.
fn two_operands(m: &mut Machine, r: &mut Regs) {
    r.a[4] = sext(r.a[3]);
    call_sub(m, r, 0x16A3E);
    push(m, r, r.d[2] as u16);
    r.dw(0, r.d[1] as u16);
    r.a[3] = r.a[3].wrapping_add(1);
    call_sub(m, r, 0x16ACA);
    let v = pop(m, r);
    r.dw(0, v);
    push(m, r, r.d[5] as u16);
    r.a[3] = sext(r.a[4]);
    call_sub(m, r, 0x16ACA);
}

/// $1763E: D0.b goes out as command $12.
pub fn cmd_12(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("cmd_12", super::cycles::CMD_12);
    cmd_12_own(m, r);
    m.sub_leave("cmd_12", caller);
}

fn cmd_12_own(m: &mut Machine, r: &mut Regs) {
    r.dw(0, r.d[0] as u16 & 0xFF);
    put(m, r, 0x12);
    put(m, r, r.d[0] as u16);
}

/// $1764A: D5.w = sum of the two operands.
pub fn op_add(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_add", super::cycles::OP_ADD);
    op_add_own(m, r);
    m.sub_leave("op_add", caller);
}

fn op_add_own(m: &mut Machine, r: &mut Regs) {
    two_operands(m, r);
    let v = pop(m, r);
    r.dw(5, (r.d[5] as u16).wrapping_add(v));
}

/// $1766A: D5.w = AND of the two operands.
pub fn op_and(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_and", super::cycles::OP_AND);
    op_and_own(m, r);
    m.sub_leave("op_and", caller);
}

fn op_and_own(m: &mut Machine, r: &mut Regs) {
    two_operands(m, r);
    let v = pop(m, r);
    r.dw(5, r.d[5] as u16 & v);
}

/// $1768A: D5.w = OR of the two operands.
pub fn op_or(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_or", super::cycles::OP_OR);
    op_or_own(m, r);
    m.sub_leave("op_or", caller);
}

fn op_or_own(m: &mut Machine, r: &mut Regs) {
    two_operands(m, r);
    let v = pop(m, r);
    r.dw(5, r.d[5] as u16 | v);
}

/// $176AA: D5.w = $FFFF if the one operand is zero, else 0.
pub fn op_is_zero(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_is_zero", super::cycles::OP_IS_ZERO);
    op_is_zero_own(m, r);
    m.sub_leave("op_is_zero", caller);
}

fn op_is_zero_own(m: &mut Machine, r: &mut Regs) {
    r.a[4] = sext(r.a[3]);
    call_sub(m, r, 0x16A3E);
    r.dw(0, r.d[1] as u16);
    r.a[3] = r.a[3].wrapping_add(1);
    call_sub(m, r, 0x16ACA);
    let z = r.d[5] as u16 == 0;
    set_d5(r, z);
}

/// $176C2: `cmp.w (a6)+,d5` `seq`.
pub fn op_eq(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_eq", super::cycles::OP_EQ);
    op_eq_own(m, r);
    m.sub_leave("op_eq", caller);
}

fn op_eq_own(m: &mut Machine, r: &mut Regs) {
    two_operands(m, r);
    let v = pop(m, r);
    let c = r.d[5] as u16 == v;
    set_d5(r, c);
}

/// $176E6: `cmp.w (a6)+,d5` `scc`.
pub fn op_cc(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_cc", super::cycles::OP_CC);
    op_cc_own(m, r);
    m.sub_leave("op_cc", caller);
}

fn op_cc_own(m: &mut Machine, r: &mut Regs) {
    two_operands(m, r);
    let v = pop(m, r);
    let c = r.d[5] as u16 >= v;
    set_d5(r, c);
}

/// $1770A: `cmp.w (a6)+,d5` `shi`.
pub fn op_hi(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_hi", super::cycles::OP_HI);
    op_hi_own(m, r);
    m.sub_leave("op_hi", caller);
}

fn op_hi_own(m: &mut Machine, r: &mut Regs) {
    two_operands(m, r);
    let v = pop(m, r);
    let c = r.d[5] as u16 > v;
    set_d5(r, c);
}

/// $1772E: `cmp.w (a6)+,d5` `sls`.
pub fn op_ls(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_ls", super::cycles::OP_LS);
    op_ls_own(m, r);
    m.sub_leave("op_ls", caller);
}

fn op_ls_own(m: &mut Machine, r: &mut Regs) {
    two_operands(m, r);
    let v = pop(m, r);
    let c = r.d[5] as u16 <= v;
    set_d5(r, c);
}

/// $17752: `cmp.w (a6)+,d5` `scs`.
pub fn op_cs(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_cs", super::cycles::OP_CS);
    op_cs_own(m, r);
    m.sub_leave("op_cs", caller);
}

fn op_cs_own(m: &mut Machine, r: &mut Regs) {
    two_operands(m, r);
    let v = pop(m, r);
    let c = (r.d[5] as u16) < v;
    set_d5(r, c);
}

/// $17776: does nothing unless $16C90 returns non-zero. Then evaluates an operand into D7 and hands D0.w, the word
/// at script offset 1 and 2, to $16B80.
pub fn op_store(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("op_store", super::cycles::OP_STORE);
    op_store_own(m, r);
    m.sub_leave("op_store", caller);
}

fn op_store_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x16C90);
    if r.z {
        return;
    }
    r.a[4] = sext(r.a[3]);
    call_sub(m, r, 0x16A3E);
    let v = m.srb(r.a[2].wrapping_add(sext(r.a[3])).wrapping_add(1));
    r.db(0, v);
    r.dw(0, (r.d[0] as u16) << 8);
    let v = m.srb(r.a[2].wrapping_add(sext(r.a[3])).wrapping_add(2));
    r.db(0, r.d[0] as u8 | v);
    push(m, r, r.d[0] as u16);
    r.db(0, r.d[2] as u8);
    r.a[3] = r.a[3].wrapping_add(3);
    call_sub(m, r, 0x16ACA);
    let v = pop(m, r);
    r.dw(0, v);
    r.dw(7, r.d[5] as u16);
    call_sub(m, r, 0x16B80);
}

pub const TABLE: &[Native] = &[
    Native { pc: 0x1763E, name: "cmd_12", f: cmd_12, flags: 0, blocking: false },
    Native { pc: 0x1764A, name: "op_add", f: op_add, flags: 0, blocking: false },
    Native { pc: 0x1766A, name: "op_and", f: op_and, flags: 0, blocking: false },
    Native { pc: 0x1768A, name: "op_or", f: op_or, flags: 0, blocking: false },
    Native { pc: 0x176AA, name: "op_is_zero", f: op_is_zero, flags: 0, blocking: false },
    Native { pc: 0x176C2, name: "op_eq", f: op_eq, flags: 0, blocking: false },
    Native { pc: 0x176E6, name: "op_cc", f: op_cc, flags: 0, blocking: false },
    Native { pc: 0x1770A, name: "op_hi", f: op_hi, flags: 0, blocking: false },
    Native { pc: 0x1772E, name: "op_ls", f: op_ls, flags: 0, blocking: false },
    Native { pc: 0x17752, name: "op_cs", f: op_cs, flags: 0, blocking: false },
    Native { pc: 0x17776, name: "op_store", f: op_store, flags: 0, blocking: false },
];
