//! Main CPU overlay at $FFE100 (copied from Word RAM by V-INT): saves on the optional RAM cartridge.
//! The file names are data inside the overlay: "SNATCHER_01".."04" at $FFE38A, 12 bytes each,
//! and the write template "SNATCHER_0x" at $FFE250.

use super::{bset, Native, B};
use crate::cpu::Regs;
use crate::hw::cd::BiosRegs;
use crate::hw::Machine;

const CART_OK: u32 = 0xFFFF_7012;
const CART_PRESENT: u32 = 0xFFFF_7014;
const FREE_BLOCKS: u32 = 0xFFFF_7016;
const SLOT_FLAGS: u32 = 0xFFFF_7018;
const SLOT_BITS: u32 = 0xFFFF_7020;
const SLOT: u32 = 0xFFFF_7021;
const READ_STATE: u32 = 0xFFFF_7024;
const WRITE_STATE: u32 = 0xFFFF_7026;
const RETRIES: u32 = 0xFFFF_7048;
const RESULT: u32 = 0xFFFF_704A;
const SAVE_BUFFER: u32 = 0xFFFF_7700;
const WORK: u32 = 0xFFFF_7080;
const NAME_BUFFER: u32 = 0xFFFF_7000;

/// `jsr $FFFFFDAE`: BIOS backup RAM service for the cartridge.
fn brm(m: &mut Machine, r: &mut Regs, func: u32) {
    r.d[0] = (r.d[0] & 0xFFFF_0000) | func;
    let mut b = BiosRegs { d0: r.d[0], d1: r.d[1], a0: r.a[0], a1: r.a[1], carry: false };
    m.bios_brm_main_no_cart(&mut b);
    r.d[0] = b.d0;
    r.d[1] = b.d1;
    r.c = b.carry;
}

/// $FFE2A0: look for a cartridge.
fn cart_detect(m: &mut Machine, r: &mut Regs) {
    m.ww(CART_OK, 0);
    m.wb(CART_PRESENT, 0);
    r.a[0] = WORK;
    r.a[1] = NAME_BUFFER;
    brm(m, r, 0);
    if !r.c {
        m.ww(CART_OK, 1);
        m.ww(CART_PRESENT, 1);
    } else if r.d[1] as u16 != 0 {
        m.ww(CART_OK, 1);
    }
}

/// $FFE2E2
fn cart_free_blocks(m: &mut Machine, r: &mut Regs) {
    r.a[1] = NAME_BUFFER;
    brm(m, r, 1);
    m.ww(FREE_BLOCKS, r.d[0] as u16);
}

/// $FFE2F8: find which of the four slots exist; keep the first 8 bytes of each as its summary.
fn cart_scan(m: &mut Machine, r: &mut Regs) {
    m.wb(SLOT_BITS, 0);
    m.wb(SLOT, 0);
    r.a[2] = 0xFFFF_E3AE;
    r.a[3] = SLOT_FLAGS;
    r.a[4] = 0xFFFF_7040;
    r.dw(2, 3);
    r.dw(3, 6);
    loop {
        m.ww(r.a[3].wrapping_add(r.d[3] as u16 as u32), 0);
        r.a[0] = r.a[2];
        brm(m, r, 2);
        if !r.c {
            m.wb(SLOT, r.d[2] as u8);
            bset(m, SLOT_BITS, r.d[2] as u8 & 7);
            m.ww(r.a[3].wrapping_add(r.d[3] as u16 as u32), 1);
            m.wl(r.a[4], 0);
            m.wl(r.a[4] + 4, 0);
            r.a[0] = r.a[2];
            r.a[1] = SAVE_BUFFER;
            brm(m, r, 3);
            let v = m.rl(SAVE_BUFFER);
            m.wl(r.a[4], v);
            let v = m.rl(SAVE_BUFFER + 4);
            m.wl(r.a[4] + 4, v);
        }
        r.a[4] = r.a[4].wrapping_sub(8);
        r.a[2] = r.a[2].wrapping_sub(12);
        r.dw(3, (r.d[3] as u16).wrapping_sub(2));
        let d2 = (r.d[2] as u16).wrapping_sub(1);
        r.dw(2, d2);
        if (d2 as i16) < 0 {
            break;
        }
    }
}

/// $FFE290 (via $FFE100): overlay start-up.
pub fn overlay_init(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("overlay_init", super::cycles::OVERLAY_INIT);
    overlay_init_own(m, r);
    m.main_leave("overlay_init", caller);
}

fn overlay_init_own(m: &mut Machine, r: &mut Regs) {
    cart_detect(m, r);
    cart_free_blocks(m, r);
    cart_scan(m, r);
    m.ww(0xFFFF_7010, 1);
}

/// $FFE10C: read the save in slot $FF7021.
fn slot_read(m: &mut Machine, r: &mut Regs) {
    m.ww(RESULT, 0);
    let slot = m.rb(SLOT) as u32;
    r.d[0] = slot * 12;
    r.a[0] = 0xFFFF_E38A + r.d[0];
    r.a[1] = SAVE_BUFFER;
    brm(m, r, 3);
    if r.c {
        m.ww(RESULT, 1);
    }
}

/// $FFE162: save write state machine: count, check space, write, verify.
fn slot_write(m: &mut Machine, r: &mut Regs) {
    let state = m.rw(WRITE_STATE);
    r.dw(0, state);
    if state == 2 {
        r.a[0] = WORK;
        r.a[1] = NAME_BUFFER;
        brm(m, r, 0);
        if r.c {
            m.ww(WRITE_STATE, 3);
            return;
        }
        let d2 = m.rb(SLOT).wrapping_add(0x30);
        r.db(2, d2);
        r.a[0] = 0xFFFF_E250;
        m.wb(0xFFFF_E25A, d2);
        r.a[1] = SAVE_BUFFER;
        r.d[1] = 0;
        brm(m, r, 4);
        if r.c {
            let n = m.rw(RETRIES).wrapping_sub(1);
            m.ww(RETRIES, n);
            if n != 0 {
                return;
            }
            let v = m.rb(SAVE_BUFFER + 1);
            m.wb(SAVE_BUFFER, v);
            m.ww(RESULT, 0xFF);
            m.ww(WRITE_STATE, 3);
            return;
        }
        r.a[0] = 0xFFFF_E250;
        r.a[1] = SAVE_BUFFER;
        brm(m, r, 8);
        if r.c {
            let v = m.rb(SAVE_BUFFER + 1);
            m.wb(SAVE_BUFFER, v);
            m.ww(RESULT, 0xFF);
            m.ww(WRITE_STATE, 3);
            return;
        }
        r.a[3] = SLOT_FLAGS;
        let d2 = (r.d[2] as u8).wrapping_sub(0x31);
        bset(m, SLOT_BITS, d2 & 7);
        r.dw(2, (d2 as u16) * 2);
        m.ww(r.a[3].wrapping_add((d2 as u32) * 2), 1);
        m.ww(RESULT, 0);
        m.ww(WRITE_STATE, 3);
        return;
    }
    if (state as i16) >= 3 {
        return;
    }
    // bump the BCD save counter
    let v = m.rb(SAVE_BUFFER);
    m.wb(SAVE_BUFFER + 1, v);
    let b = m.rb(SAVE_BUFFER);
    r.db(0, b);
    let (low, carry_low) = {
        let lo = (b & 0x0F) + 1;
        if lo > 9 {
            (lo + 6, true)
        } else {
            (lo, false)
        }
    };
    let mut res = (b & 0xF0) as u16 + low as u16;
    let _ = carry_low;
    if res > 0x99 {
        res += 0x60;
    }
    let bcd = if res > 0xFF { 0x99 } else { res as u8 };
    r.d[1] = 1;
    r.db(0, bcd);
    m.wb(SAVE_BUFFER, bcd);
    let slot = m.rb(SLOT).wrapping_sub(1);
    r.db(0, slot);
    if m.rb(SLOT_BITS) & (1 << (slot & 7)) == 0 {
        r.a[1] = NAME_BUFFER;
        brm(m, r, 1);
        if (r.d[0] as u16) < 0x0E {
            let v = m.rb(SAVE_BUFFER + 1);
            m.wb(SAVE_BUFFER, v);
            m.ww(RESULT, 1);
            m.ww(WRITE_STATE, 3);
            return;
        }
    }
    m.ww(RETRIES, 8);
    m.ww(WRITE_STATE, 2);
}

/// $FFE140 (via $FFE106): one frame of the save service.
pub fn overlay_frame(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("overlay_frame", super::cycles::OVERLAY_FRAME);
    overlay_frame_own(m, r);
    m.main_leave("overlay_frame", caller);
}

fn overlay_frame_own(m: &mut Machine, r: &mut Regs) {
    if m.rw(READ_STATE) == 1 {
        slot_read(m, r);
        m.ww(READ_STATE, 2);
    } else if m.rw(WRITE_STATE) != 0 {
        slot_write(m, r);
    }
}

pub const TABLE: &[Native] = &[
    Native { pc: 0xFFE100, name: "overlay_init", f: overlay_init, flags: 0, blocking: false },
    Native { pc: 0xFFE106, name: "overlay_frame", f: overlay_frame, flags: 0, blocking: false },
];
