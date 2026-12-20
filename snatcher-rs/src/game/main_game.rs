//! Main CPU in game: the Word RAM mailbox at $236400 and raster effect selection.

use super::main_cpu::{vram_clear_low, vram_clear_plane_c000, vram_clear_plane_e000};
use super::main_video::{plane_b_c000, plane_b_e000, screen_setup_a, screen_setup_b};
use super::{bclr, bset, Native, B};
use crate::cpu::Regs;
use crate::hw::Machine;

const VDP_CTRL: u32 = 0xC00004;
const VDP_DATA: u32 = 0xC00000;
const MODE1: u32 = 0xFFEF00;
const REG_SHADOW6: u32 = 0xFFEF06;
const SAVE_STATE: u32 = 0xFFFF_7010;
const SLOT_READ: u32 = 0xFFFF_7024;
const SLOT_WRITE: u32 = 0xFFFF_7026;
const SLOT_RESULT: u32 = 0xFFFF_704A;
const SAVE_BUFFER: u32 = 0xFFFF_7700;
const MB: u32 = 0x236400; // mailbox shared with the sub CPU
const EFFECT_REQ: u32 = 0xFFE060;
const EFFECT_CUR: u32 = 0xFFE061;
const FADE_REQ: u32 = 0xFFE070;
const FADE_CUR: u32 = 0xFFE071;

fn copy_longs(m: &mut Machine, r: &mut Regs, src: u32, dst: u32, count_m1: u16) {
    r.a[0] = src;
    r.a[1] = dst;
    r.dw(0, count_m1);
    loop {
        let v = m.rl(r.a[0]);
        m.wl(r.a[1], v);
        r.a[0] = r.a[0].wrapping_add(4);
        r.a[1] = r.a[1].wrapping_add(4);
        if !r.dbf(0) {
            break;
        }
    }
}

/// $FF3124: pass the 448-byte save buffer to the sub CPU.
pub fn save_buffer_to_mailbox(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("save_buffer_to_mailbox", super::cycles::SAVE_BUFFER_TO_MAILBOX);
    save_buffer_to_mailbox_own(m, r);
    m.main_leave("save_buffer_to_mailbox", caller);
}

fn save_buffer_to_mailbox_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0x6F;
    copy_longs(m, r, SAVE_BUFFER, 0x236540, 0x6F);
}

/// $FF313A: publish cartridge save information to the sub CPU.
pub fn save_info_to_mailbox(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("save_info_to_mailbox", super::cycles::SAVE_INFO_TO_MAILBOX);
    save_info_to_mailbox_own(m, r);
    m.main_leave("save_info_to_mailbox", caller);
}

fn save_info_to_mailbox_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 3;
    copy_longs(m, r, 0xFFFF_7010, 0x236500, 3);
    let v = m.rb(r.a[0]);
    m.wb(r.a[1], v);
    r.d[0] = 7;
    copy_longs(m, r, 0xFFFF_7028, 0x236518, 7);
}

/// $FF3100: per-frame exchange with the sub CPU through the mailbox.
pub fn mailbox_frame(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("mailbox_frame", super::cycles::MAILBOX_FRAME);
    mailbox_frame_own(m, r);
    m.main_leave("mailbox_frame", caller);
}

fn mailbox_frame_own(m: &mut Machine, r: &mut Regs) {
    let state = m.rw(SAVE_STATE);
    if state == 0xFF {
        if m.rw(0x236514) == 1 {
            m.ww(SLOT_READ, 1);
            m.ww(0x236514, 0);
        }
        if m.rw(SLOT_READ) == 2 {
            save_buffer_to_mailbox(m, r);
            let v = m.rw(SLOT_RESULT);
            m.ww(0x23653A, v);
            m.ww(0x236514, 0xFF);
            m.ww(SLOT_READ, 0);
            m.ww(SLOT_RESULT, 0);
        }
        if m.rw(0x236516) == 1 {
            r.d[0] = 0x6F;
            copy_longs(m, r, 0x236540, SAVE_BUFFER, 0x6F);
            m.ww(SLOT_WRITE, 1);
            m.ww(0x236516, 0);
        }
        if m.rw(SLOT_WRITE) as i16 >= 3 {
            save_info_to_mailbox(m, r);
            let v = m.rw(SLOT_RESULT);
            m.ww(0x23653A, v);
            m.ww(0x236516, 0xFF);
            m.ww(SLOT_WRITE, 0);
            m.ww(SLOT_RESULT, 0);
        }
        let v = m.rb(0x236511);
        m.wb(0xFFFF_7021, v);
    } else if state != 0 {
        save_buffer_to_mailbox(m, r);
        save_info_to_mailbox(m, r);
        m.ww(SAVE_STATE, 0xFF);
    }
    // raster effect and fade requests
    let d = m.rb(MB + 8);
    r.db(0, d);
    if d != 0 {
        m.wb(EFFECT_REQ, d);
    }
    m.wb(MB + 8, 0);
    let v = m.rb(EFFECT_CUR);
    m.wb(MB + 9, v);
    let d = m.rb(MB + 0xC);
    r.db(0, d);
    if d != 0 {
        m.wb(FADE_REQ, d);
    }
    m.wb(MB + 0xC, 0);
    let v = m.rb(FADE_CUR);
    m.wb(MB + 0xD, v);
    let v = m.rw(0xFFE06E);
    m.ww(MB + 0xA, v);
    // plane B base
    let d = m.rw(MB + 0x2C) & 0xFF;
    r.dw(0, d);
    if d != 0 {
        if d == 0xFF {
            plane_b_e000(m, r);
            m.wb(MB + 0x2C, r.d[0] as u8);
        } else {
            plane_b_c000(m, r);
            m.ww(MB + 0x2C, 0);
        }
    }
    r.d[0] = if (m.rw(0xFFE022) as i16) >= 3 { 1 } else { 0 };
    m.ww(MB, r.d[0] as u16);
    r.d[0] = m.rb(MB + 5) as u32;
    if r.d[0] == 0xFF {
        bset(m, MB + 4, 0);
        r.d[0] = 0;
    }
    m.ww(0xFFE036, r.d[0] as u16);
    if bclr(m, MB + 4, 0) {
        bset(m, 0xFFE0E0, 0);
        r.dw(0, 0x1F);
        copy_longs(m, r, 0x236100, 0xFFFF_EB80, 0x1F);
    }
    if bclr(m, MB + 4, 1) {
        copy_longs(m, r, 0x236180, 0xFFFF_EC00, 0x1F);
    }
    if m.rw(MB + 0x2E) != 0 {
        m.ww(MB + 0x2E, 0);
        vram_clear_low(m, r);
    }
    if bclr(m, MB + 3, 0) {
        vram_clear_plane_e000(m, r);
    }
    if bclr(m, MB + 3, 1) {
        vram_clear_plane_c000(m, r);
    }
    let d = m.rw(MB + 6);
    r.dw(0, d);
    if d != 0 {
        m.ww(MB + 6, 0);
        if d == 0xFF {
            screen_setup_a(m, r);
        } else {
            screen_setup_b(m, r);
        }
    }
}

/// $FF33AE (D1 = 0 on all paths)
fn effect_reset_counters(m: &mut Machine, r: &mut Regs) {
    m.wl(0xFFE066, r.d[1]);
    m.ww(0xFFE062, r.d[1] as u16);
    m.ww(0xFFE064, r.d[1] as u16);
}

/// $FF33A2
pub fn effect_clear(m: &mut Machine, r: &mut Regs) {
    m.ww(EFFECT_REQ, r.d[1] as u16);
    m.ww(0xFFE06E, r.d[1] as u16);
    m.ww(0xFFE06C, r.d[1] as u16);
    effect_reset_counters(m, r);
}

/// $FF3398: H-INT off, effect cleared.
pub fn effect_stop(m: &mut Machine, r: &mut Regs) {
    let v = m.rw(MODE1);
    m.ww(VDP_CTRL, v);
    effect_clear(m, r);
}

/// $FF344C
fn fade_reset(m: &mut Machine, r: &mut Regs) {
    m.ww(0xFFE076, r.d[1] as u16);
    m.ww(0xFFE072, r.d[1] as u16);
    m.ww(0xFFE074, r.d[1] as u16);
}

/// $FF338E: drop the raster effect and its scroll.
pub fn effect_off(m: &mut Machine, r: &mut Regs) {
    m.wl(0xFFEB00, r.d[1]);
    m.ww(0xFFE06A, r.d[1] as u16);
    effect_clear(m, r);
}

/// $FF3438: end of the reset below.
pub fn effects_clear_tail(m: &mut Machine, r: &mut Regs) {
    m.ww(FADE_REQ, r.d[1] as u16);
    let v = m.rw(REG_SHADOW6) & 0xFFF8;
    m.ww(REG_SHADOW6, v);
    m.wl(0xFFE700, r.d[1]);
    m.wl(0xFFEB00, r.d[1]);
    fade_reset(m, r);
}

/// $FF3410: reset all effects. H-INT stays on if it was: the original relies on this not happening mid-raster.
pub fn effects_reset(m: &mut Machine, r: &mut Regs) {
    let z = r.d[1];
    m.ww(0xFFE078, z as u16);
    m.wl(0xFFE086, z);
    m.ww(0xFFE08A, z as u16);
    m.ww(EFFECT_REQ, z as u16);
    m.ww(0xFFE062, z as u16);
    m.ww(0xFFE064, z as u16);
    m.ww(0xFFE06E, z as u16);
    m.ww(0xFFE06C, z as u16);
    m.wl(0xFFE066, z);
    m.ww(0xFFE06A, z as u16);
    effects_clear_tail(m, r);
}

/// $FF3406: reset all effects with H-INT off.
pub fn effects_reset_full(m: &mut Machine, r: &mut Regs) {
    let v = m.rw(MODE1);
    m.ww(VDP_CTRL, v);
    effects_reset(m, r);
}

/// $FF332C: pick up effect requests, then run the current effects.
pub fn effects_frame(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("effects_frame", super::cycles::EFFECTS_FRAME);
    effects_frame_own(m, r);
    m.main_leave("effects_frame", caller);
}

fn effects_frame_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = m.rb(EFFECT_REQ) as u32;
    r.d[1] = 0;
    let d0 = r.d[0] as u8;
    let cur = m.rb(EFFECT_CUR);
    if d0 != cur || cur == 0 {
        if d0 == 0xFE {
            let in_effect_17 = m.rb(EFFECT_CUR) == 0x17;
            if in_effect_17 {
                m.wl(0xFFEB00, 0);
            }
            if in_effect_17 && m.rw(0xFFE06A) != 0 {
                effect_off(m, r);
                m.ww(EFFECT_REQ, 0x0F0F);
            } else {
                effect_stop(m, r);
            }
        } else if d0 != 0 {
            if d0 == 0x0F && m.rb(EFFECT_CUR) == 0x17 {
                m.wb(EFFECT_REQ, 0x17);
                m.ww(0xFFE06A, 1);
            } else {
                m.wb(EFFECT_CUR, d0);
                effect_reset_counters(m, r);
            }
        }
    }
    // $FF33BC: fade requests
    r.d[0] = m.rb(FADE_REQ) as u32;
    let d0 = r.d[0] as u8;
    let cur = m.rb(FADE_CUR);
    if d0 != cur || cur == 0 {
        match d0 {
            0xFF => {
                effects_reset_full(m, r);
                return;
            }
            0xFC => {
                effects_reset(m, r);
                return;
            }
            0xFD => {
                bset(m, 0xFFE078, 7);
            }
            0 => {}
            _ => {
                m.wb(FADE_CUR, d0);
                if (d0 as i8) < 3 {
                    fade_reset(m, r);
                } else {
                    m.ww(0xFFE078, r.d[1] as u16);
                    m.ww(0xFFE086, r.d[1] as u16);
                }
            }
        }
    }
    effects_run(m, r);
}

/// $FF345A: run the active fade and raster effect handlers through the table at $FF348E.
pub fn effects_run(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("effects_run", super::cycles::EFFECTS_RUN);
    effects_run_own(m, r);
    m.main_leave("effects_run", caller);
}

fn effects_run_own(m: &mut Machine, r: &mut Regs) {
    let d0 = m.rw(0xFFE078);
    r.dw(0, d0);
    let mut fade_active = false;
    if d0 != 0 {
        fade_active = true;
    }
    if fade_active {
        if super::btst(m, 0xFFE078, 7) {
            effects_last(m, r);
            return;
        }
        effect_handler(m, r);
    }
    r.d[0] = m.rb(FADE_REQ) as u32;
    if r.d[0] != 0 {
        r.dw(1, m.rw(0xFFE062));
        effect_handler(m, r);
    }
    effects_last(m, r);
}

fn effects_last(m: &mut Machine, r: &mut Regs) {
    r.d[0] = m.rb(EFFECT_REQ) as u32;
    if r.d[0] != 0 {
        r.dw(1, m.rw(0xFFE062));
        effect_handler(m, r);
    }
}

/// $FF3484: `add d0,d0; move.w table(d0),d0; jmp table(d0)`
fn effect_handler(m: &mut Machine, r: &mut Regs) {
    super::main_effects::effect_run(m, r);
}

/// $FF3CC6: vertical scroll (VSRAM) from the buffer, or negated values from the sub CPU.
fn vscroll_upload(m: &mut Machine, r: &mut Regs) {
    m.ww(r.a[1], 0x8F02);
    m.wl(r.a[1], 0x4000_0010);
    if m.rw(0xFFE076) != 0 {
        r.dw(1, m.rw(0xA12028).wrapping_neg());
        r.dw(2, m.rw(0xA1202C).wrapping_neg());
        r.d[1] = r.d[1].rotate_left(16);
        r.dw(1, r.d[2] as u16);
        r.d[1] &= 0x03FF_03FF;
        m.wl(VDP_DATA, r.d[1]);
        m.wl(0xFFEB00, r.d[1]);
    } else {
        let v = m.rl(0xFFEB00);
        m.wl(VDP_DATA, v);
    }
}

/// $FF3D02: horizontal scroll: full-screen from buffer or sub CPU, or per-line from $FFE722.
fn hscroll_upload(m: &mut Machine, r: &mut Regs) {
    let d0 = m.rw(REG_SHADOW6) & 3;
    r.dw(0, d0);
    if d0 == 3 {
        m.ww(r.a[1], 0x8F04);
        m.wl(r.a[1], 0x7822_0003);
        r.a[2] = 0xFFFF_E722;
        r.dw(0, m.rw(0xFFE07A));
        loop {
            let v = m.rw(r.a[2]);
            m.ww(VDP_DATA, v);
            r.a[2] = r.a[2].wrapping_add(4);
            if !r.dbf(0) {
                break;
            }
        }
        return;
    }
    m.ww(r.a[1], 0x8F02);
    if m.rw(0xFFE048) == 0 {
        m.wl(r.a[1], 0x7800_0002);
        let v = m.rl(0xFFE700);
        m.wl(VDP_DATA, v);
        return;
    }
    m.wl(r.a[1], 0x7800_0003);
    if m.rw(0xFFE076) != 0 {
        r.dw(1, m.rw(0xA12026));
        r.d[1] = r.d[1].rotate_left(16);
        r.dw(1, m.rw(0xA1202A));
        r.d[1] &= 0x03FF_03FF;
        m.wl(VDP_DATA, r.d[1]);
        m.wl(0xFFE700, r.d[1]);
    } else {
        let v = m.rl(0xFFE700);
        m.wl(VDP_DATA, v);
    }
}

/// $FF3CAA: scroll registers for this frame. While a fade runs ($FFE078) VSRAM is left alone.
pub fn scroll_upload(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("scroll_upload", super::cycles::SCROLL_UPLOAD);
    scroll_upload_own(m, r);
    m.main_leave("scroll_upload", caller);
}

fn scroll_upload_own(m: &mut Machine, r: &mut Regs) {
    r.a[1] = VDP_CTRL;
    let d0 = m.rw(REG_SHADOW6);
    r.dw(0, d0);
    m.ww(VDP_CTRL, d0);
    if m.rw(0xFFE078) == 0 {
        vscroll_upload(m, r);
    }
    hscroll_upload(m, r);
}

pub const TABLE: &[Native] = &[
    Native { pc: 0xFF3100, name: "mailbox_frame", f: mailbox_frame, flags: 0, blocking: true },
    Native { pc: 0xFF3124, name: "save_buffer_to_mailbox", f: save_buffer_to_mailbox, flags: 0, blocking: false },
    Native { pc: 0xFF313A, name: "save_info_to_mailbox", f: save_info_to_mailbox, flags: 0, blocking: false },
    Native { pc: 0xFF332C, name: "effects_frame", f: effects_frame, flags: 0, blocking: false },
    Native { pc: 0xFF345A, name: "effects_run", f: effects_run, flags: 0, blocking: false },
    Native { pc: 0xFF3CAA, name: "scroll_upload", f: scroll_upload, flags: 0, blocking: false },
];
