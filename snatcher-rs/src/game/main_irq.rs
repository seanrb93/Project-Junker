//! Main CPU interrupts: the V-INT handler that drives the whole frame, and the H-INT raster handlers.
//!
//! Handlers save and restore every register they use, so their translations work on a private copy.

use super::{bclr, bset, btst, call_main, Native, B};
use crate::cpu::Regs;
use crate::hw::Machine;

const VDP_CTRL: u32 = 0xC00004;
const VDP_DATA: u32 = 0xC00000;
const VDP_STATUS_LO: u32 = 0xC00005;
const MODE1: u32 = 0xFFEF00;
const MODE2: u32 = 0xFFEF02;
const LINE: u32 = 0xFFE034;
const VALUE: u32 = 0xFFE064;
const VALUE2: u32 = 0xFFE066;
const VALUE3: u32 = 0xFFE068;
const VSCROLL: u32 = 0xFFEB00;
const GA_RESET: u32 = 0xA12000;
const GA_MEM_MODE: u32 = 0xA12003;
const GA_FLAG_MAIN: u32 = 0xA1200E;
const GA_FLAG_SUB: u32 = 0xA1200F;
const GA_SUB_STATUS: u32 = 0xA1202F;
const BUSY: u32 = 0xFFE028;
const VSRAM: u32 = 0x4000_0010;

fn line_next(m: &mut Machine) {
    let v = m.rw(LINE).wrapping_add(1);
    m.ww(LINE, v);
}

/// `move.w #$8f02,(a0); move.l #$40000010,(a0)`: address the vertical scroll entries.
fn vsram_addr(m: &mut Machine) {
    m.ww(VDP_CTRL, 0x8F02);
    m.wl(VDP_CTRL, VSRAM);
}

fn h_int_off(m: &mut Machine) {
    let v = m.rw(MODE1);
    m.ww(VDP_CTRL, v);
}

fn mode2_write(m: &mut Machine) {
    let v = m.rw(MODE2);
    m.ww(VDP_CTRL, v);
}

/// $FF0C6C: in the last lines, stream the alternate palette to CRAM between scanlines.
fn hint_cram_stream(m: &mut Machine) {
    // timed against the scanlines, so it's charged apart from the rest of the handler
    let caller = m.main_enter("hint_cram_stream", super::cycles::HINT_CRAM_STREAM);
    m.ww(VDP_CTRL, 0x8AFF);
    m.ww(VDP_CTRL, 0x8F02);
    m.main_delay(220);
    loop {
        let cmd = m.rl(0xFFE038);
        m.wl(VDP_CTRL, cmd);
        let a0 = m.rl(0xFFE03C);
        let v = m.rl(a0);
        m.wl(VDP_DATA, v);
        let v = m.rl(a0 + 4);
        m.wl(VDP_DATA, v);
        let hi = m.rw(0xFFE038).wrapping_add(8);
        m.ww(0xFFE038, hi);
        let p = m.rl(0xFFE03C).wrapping_add(8);
        m.wl(0xFFE03C, p);
        if p as i32 >= 0xFFFF_EC80u32 as i32 {
            break;
        }
        m.main_delay(310);
    }
    h_int_off(m);
    m.main_leave("hint_cram_stream", caller);
}

/// $FF0C4A: H-INT handler: palette split at line $88.
pub fn hint_palette_split(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_palette_split", super::cycles::HINT_PALETTE_SPLIT);
    hint_palette_split_own(m, r);
    m.main_leave("hint_palette_split", caller);
}

fn hint_palette_split_own(m: &mut Machine, _r: &mut Regs) {
    m.main_int_mask = 7;
    if m.rw(LINE) == 0x88 {
        hint_cram_stream(m);
    } else {
        line_next(m);
    }
}

/// $FF0CCE: H-INT handler: horizontal band wobble while $FFE064 counts.
pub fn hint_cce(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_cce", super::cycles::HINT_CCE);
    hint_cce_own(m, r);
    m.main_leave("hint_cce", caller);
}

fn hint_cce_own(m: &mut Machine, _r: &mut Regs) {
    m.main_int_mask = 7;
    let line = m.rw(LINE);
    let value = m.rw(VALUE) as i16;
    let display_on = |m: &mut Machine| {
        bset(m, MODE2 + 1, 6);
        mode2_write(m);
        h_int_off(m);
    };
    let display_off = |m: &mut Machine| {
        bclr(m, MODE2 + 1, 6);
        mode2_write(m);
    };
    if value <= 0 {
        display_on(m);
    } else if value < 2 {
        match line {
            7 => {
                vsram_addr(m);
                m.ww(VDP_DATA, 0x3F0);
            }
            8 => display_on(m),
            6 => display_off(m),
            _ => {}
        }
    } else {
        match line {
            7 => {
                vsram_addr(m);
                m.ww(VDP_DATA, 0x3D0);
            }
            0xA => display_on(m),
            4 => display_off(m),
            _ => {}
        }
    }
    line_next(m);
}

/// $FF0DC4
fn strip_display_on(m: &mut Machine) {
    bset(m, MODE2 + 1, 6);
    mode2_write(m);
}

/// $FF0DDA: scroll up by the strip offset.
fn strip_scroll_up(m: &mut Machine) {
    let v = (m.rb(VALUE) as u16).wrapping_neg();
    vsram_addr(m);
    m.ww(VDP_DATA, v);
}

/// $FF0DF8
fn strip_scroll_down(m: &mut Machine) {
    let v = m.rb(VALUE) as u16;
    vsram_addr(m);
    m.ww(VDP_DATA, v);
}

/// $FF0E14
fn strip_end(m: &mut Machine) {
    bclr(m, MODE2 + 1, 6);
    mode2_write(m);
    h_int_off(m);
}

/// $FF0D6E: H-INT handler: strips. $FFE06C picks the line triplet through the table at $FF0D94.
pub fn hint_strips(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_strips", super::cycles::HINT_STRIPS);
    hint_strips_own(m, r);
    m.main_leave("hint_strips", caller);
}

fn hint_strips_own(m: &mut Machine, _r: &mut Regs) {
    m.main_int_mask = 7;
    let line = m.rw(LINE);
    let v = m.rw(0xFFE06C);
    let target = m.rl(0xFF0D94u32.wrapping_add((v.wrapping_mul(4)) as i16 as u32)) & 0xFF_FFFF;
    let (a, b, c) = match target {
        0xFF0DB0 => {
            match line {
                0 => {
                    strip_display_on(m);
                    strip_scroll_up(m);
                }
                7 => strip_scroll_down(m),
                8 => strip_end(m),
                _ => {}
            }
            line_next(m);
            return;
        }
        0xFF0E30 => (9, 0xA, 0xB),
        0xFF0E4C => (0xC, 0xD, 0xE),
        0xFF0E68 => (0xF, 0x10, 0x11),
        0xFF0E86 => (0x12, 0x13, 0x14),
        // $FFE06C = 0 or 1 reads code as a pointer. On hardware that is an address error, which restarts the BIOS.
        t => panic!("H-INT strips: table entry {} reads ${:06x}", v, t),
    };
    if line == a {
        strip_scroll_up(m);
    } else if line == b {
        strip_scroll_down(m);
    } else if line == c {
        strip_end(m);
    } else if line == 0 {
        strip_display_on(m);
    }
    line_next(m);
}

/// Common body of the split handlers: scroll = both words of D0, H-INT off, first hscroll entry cleared.
fn split_at(m: &mut Machine, src: u32) {
    let hi = m.rw(src);
    let v = ((hi as u32) << 16) | m.rw(src) as u32;
    vsram_addr(m);
    m.wl(VDP_DATA, v);
    h_int_off(m);
    m.wl(VDP_CTRL, 0x7800_0003);
    m.wl(VDP_DATA, 0);
}

/// $FF0EA8: at line $FFE064, scroll by $FFE066.
pub fn hint_split_var(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_split_var", super::cycles::HINT_SPLIT_VAR);
    hint_split_var_own(m, r);
    m.main_leave("hint_split_var", caller);
}

fn hint_split_var_own(m: &mut Machine, _r: &mut Regs) {
    m.main_int_mask = 7;
    if m.rw(LINE) == m.rw(VALUE) {
        split_at(m, VALUE2);
    }
    line_next(m);
}

/// $FF0EFA: at line $11, scroll by $FFE064.
pub fn hint_split_11(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_split_11", super::cycles::HINT_SPLIT_11);
    hint_split_11_own(m, r);
    m.main_leave("hint_split_11", caller);
}

fn hint_split_11_own(m: &mut Machine, _r: &mut Regs) {
    m.main_int_mask = 7;
    if m.rw(LINE) == 0x11 {
        split_at(m, VALUE);
    }
    line_next(m);
}

/// $FF0F4C
pub fn hint_f4c(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_f4c", super::cycles::HINT_F4C);
    hint_f4c_own(m, r);
    m.main_leave("hint_f4c", caller);
}

fn hint_f4c_own(m: &mut Machine, _r: &mut Regs) {
    m.main_int_mask = 7;
    let line = m.rw(LINE);
    if line == 0x63 {
        vsram_addr(m);
        m.wl(VDP_DATA, 0x0140_0140);
    } else if line == m.rw(VALUE) {
        vsram_addr(m);
        let v = m.rl(VSCROLL);
        m.wl(VDP_DATA, v);
        h_int_off(m);
    }
    line_next(m);
}

/// $FF0FA2
pub fn hint_fa2(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_fa2", super::cycles::HINT_FA2);
    hint_fa2_own(m, r);
    m.main_leave("hint_fa2", caller);
}

fn hint_fa2_own(m: &mut Machine, _r: &mut Regs) {
    m.main_int_mask = 7;
    match m.rw(LINE) {
        0x63 => {
            vsram_addr(m);
            m.wl(VDP_DATA, 0x0140_0140);
        }
        0x8F => {
            let hi = m.rw(VALUE);
            let v = ((hi as u32) << 16) | m.rw(VALUE) as u32;
            vsram_addr(m);
            m.wl(VDP_DATA, v);
            h_int_off(m);
        }
        0x75 => {
            vsram_addr(m);
            let v = m.rl(VSCROLL);
            m.wl(VDP_DATA, v);
        }
        _ => {}
    }
    line_next(m);
}

/// $FF1016
pub fn hint_1016(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_1016", super::cycles::HINT_1016);
    hint_1016_own(m, r);
    m.main_leave("hint_1016", caller);
}

fn hint_1016_own(m: &mut Machine, _r: &mut Regs) {
    m.main_int_mask = 7;
    let line = m.rw(LINE);
    if line == 0x63 {
        let hi = m.rw(VALUE2);
        let v = ((hi as u32) << 16) | m.rw(VALUE2) as u32;
        vsram_addr(m);
        m.wl(VDP_DATA, v);
    } else if line == 0x8F {
        vsram_addr(m);
        m.wl(VDP_DATA, 0x0070_0070);
        h_int_off(m);
    } else if line == m.rw(VALUE3) {
        vsram_addr(m);
        let v = m.rl(VSCROLL);
        m.wl(VDP_DATA, v);
    }
    line_next(m);
}

/// $FF1092
pub fn hint_1092(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_1092", super::cycles::HINT_1092);
    hint_1092_own(m, r);
    m.main_leave("hint_1092", caller);
}

fn hint_1092_own(m: &mut Machine, _r: &mut Regs) {
    m.main_int_mask = 7;
    if m.rw(LINE) == 0x8F {
        let hi = m.rw(VALUE);
        let v = ((hi as u32) << 16) | m.rw(VALUE) as u32;
        vsram_addr(m);
        m.wl(VDP_DATA, v);
        h_int_off(m);
    }
    line_next(m);
}

/// One-shot word scroll at a fixed line ($FF10D4, $FF1114, $FF1154).
fn hint_word_at(m: &mut Machine, at: u16) {
    m.main_int_mask = 7;
    if m.rw(LINE) == at {
        let v = m.rw(VALUE);
        vsram_addr(m);
        m.ww(VDP_DATA, v);
        h_int_off(m);
    }
    line_next(m);
}
/// $FF10D4
pub fn hint_10d4(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_10d4", super::cycles::HINT_10D4);
    hint_10d4_own(m, r);
    m.main_leave("hint_10d4", caller);
}

fn hint_10d4_own(m: &mut Machine, _r: &mut Regs) {
    hint_word_at(m, 0x13);
}
/// $FF1114
pub fn hint_1114(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_1114", super::cycles::HINT_1114);
    hint_1114_own(m, r);
    m.main_leave("hint_1114", caller);
}

fn hint_1114_own(m: &mut Machine, _r: &mut Regs) {
    hint_word_at(m, 0x08);
}
/// $FF1154
pub fn hint_1154(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_1154", super::cycles::HINT_1154);
    hint_1154_own(m, r);
    m.main_leave("hint_1154", caller);
}

fn hint_1154_own(m: &mut Machine, _r: &mut Regs) {
    hint_word_at(m, 0x14);
}

/// `neg.w; andi.l #$3ff`: value for the top half of the VSRAM pair, plane B entry zero.
fn neg_scroll(m: &mut Machine, src: u32) -> u32 {
    (m.rw(src).wrapping_neg() as u32) & 0x3FF
}

/// $FF1194
pub fn hint_1194(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_1194", super::cycles::HINT_1194);
    hint_1194_own(m, r);
    m.main_leave("hint_1194", caller);
}

fn hint_1194_own(m: &mut Machine, _r: &mut Regs) {
    m.main_int_mask = 7;
    match m.rw(LINE) {
        9 => {
            let v = neg_scroll(m, VALUE3);
            vsram_addr(m);
            m.wl(VDP_DATA, v);
        }
        0x11 => {
            vsram_addr(m);
            let v = m.rl(VSCROLL);
            m.wl(VDP_DATA, v);
            h_int_off(m);
        }
        _ => {}
    }
    line_next(m);
}

/// $FF11F4
pub fn hint_11f4(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_11f4", super::cycles::HINT_11F4);
    hint_11f4_own(m, r);
    m.main_leave("hint_11f4", caller);
}

fn hint_11f4_own(m: &mut Machine, _r: &mut Regs) {
    m.main_int_mask = 7;
    if m.rw(LINE) == 9 {
        let v = neg_scroll(m, VALUE);
        vsram_addr(m);
        m.wl(VDP_DATA, v);
        h_int_off(m);
    }
    line_next(m);
}

/// $FF123A: like $FF0C4A with an extra scroll split at line $48.
pub fn hint_123a(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("hint_123a", super::cycles::HINT_123A);
    hint_123a_own(m, r);
    m.main_leave("hint_123a", caller);
}

fn hint_123a_own(m: &mut Machine, _r: &mut Regs) {
    m.main_int_mask = 7;
    let line = m.rw(LINE);
    if line == 0x88 {
        hint_cram_stream(m);
        return;
    }
    if line == 0x48 {
        let v = neg_scroll(m, VALUE);
        vsram_addr(m);
        m.wl(VDP_DATA, v);
    }
    line_next(m);
}

/// $FF0B7E: program the H-INT vector and line interval (D1) from V-INT.
fn hint_arm(m: &mut Machine, r: &mut Regs, reg10: u16) {
    let v = m.rw(0xFFE032);
    m.ww(0xA12006, v);
    let d = m.rw(MODE1) | 0x10;
    r.dw(0, d);
    m.ww(VDP_CTRL, d);
    m.ww(VDP_CTRL, reg10);
}

/// $FF0AD4: set up this frame's raster effect, chosen by $FFE06C through the table at $FF0AF8.
pub fn raster_setup(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("raster_setup", super::cycles::RASTER_SETUP);
    raster_setup_own(m, r);
    m.main_leave("raster_setup", caller);
}

fn raster_setup_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = VDP_CTRL;
    m.ww(LINE, 0);
    m.ww(VDP_CTRL, 0x8F02);
    m.wl(VDP_CTRL, VSRAM);
    let v = m.rw(0xFFE06C);
    if v == 0 {
        r.d[0] = 0;
    } else {
        r.dw(0, v);
    }
    r.dw(0, v << 2);
    let d = r.d[0] as u16;
    r.a[1] = m.rl(0xFF0AF8 + d as u32);
    match r.a[1] & 0xFF_FFFF {
        0xFF0B58 => {
            m.ww(0xFFE032, 0x0C4A);
            raster_palette(m, r);
        }
        0xFF0B60 => {
            r.d[0] = m.rw(VALUE) as u32;
            m.wl(VSCROLL, r.d[0]);
            raster_palette(m, r);
        }
        0xFF0B96 => {
            r.dw(1, 0x8A0F);
            m.wl(VSCROLL, 0);
            let n = m.rw(VALUE).wrapping_sub(1);
            m.ww(VALUE, n);
            if n == 0 || (n as i16) < 0 {
                return;
            }
            m.wl(VSCROLL, if (n as i16) < 2 { 0x0010_0010 } else { 0x0030_0030 });
            hint_arm(m, r, 0x8A0F);
        }
        0xFF0BC2 => {
            r.dw(1, 0x8A07);
            hint_arm(m, r, 0x8A07);
        }
        0xFF0BC8 | 0xFF0BE0 => {
            let d1 = if r.a[1] & 0xFF_FFFF == 0xFF0BC8 { 0x8A00 } else { 0x8A07 };
            r.dw(1, d1);
            let v = m.rl(VSCROLL);
            m.wl(VDP_DATA, v);
            m.wl(VDP_CTRL, 0x7800_0003);
            let v = m.rl(0xFFE700);
            m.wl(VDP_DATA, v);
            hint_arm(m, r, d1);
        }
        0xFF0BF8 | 0xFF0C06 => {
            let d1 = if r.a[1] & 0xFF_FFFF == 0xFF0BF8 { 0x8A07 } else { 0x8A00 };
            r.dw(1, d1);
            let v = m.rl(VSCROLL);
            m.wl(VDP_DATA, v);
            hint_arm(m, r, d1);
        }
        0xFF0C14 => {
            r.dw(1, 0x8A07);
            r.d[0] = m.rw(VALUE3) as u32;
            m.wl(VSCROLL, r.d[0]);
            hint_arm(m, r, 0x8A07);
        }
        0xFF0C26 => {
            r.dw(1, 0x8A07);
            r.d[0] = m.rw(VALUE) as u32;
            m.wl(VSCROLL, r.d[0]);
            hint_arm(m, r, 0x8A07);
        }
        t => panic!("raster_setup: bad target {:06x}", t),
    }
}

/// $FF0B6A
fn raster_palette(m: &mut Machine, r: &mut Regs) {
    m.wl(0xFFE038, 0xC020_0000);
    m.wl(0xFFE03C, 0xFFFF_EC20);
    r.dw(1, 0x8A00);
    hint_arm(m, r, 0x8A00);
}

/// $FF08E4: H-INT off for now; re-armed if a raster effect is active.
pub fn raster_frame_start(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("raster_frame_start", super::cycles::RASTER_FRAME_START);
    raster_frame_start_own(m, r);
    m.main_leave("raster_frame_start", caller);
}

fn raster_frame_start_own(m: &mut Machine, r: &mut Regs) {
    h_int_off(m);
    if m.rw(0xFFE06C) != 0 || m.rw(0xFFE036) != 0 {
        raster_setup(m, r);
    }
}

/// `ori.w #$8100,$A12000`: raise INT2 on the sub CPU.
fn sub_int2(m: &mut Machine) {
    let v = m.rw(GA_RESET) | 0x8100;
    m.ww(GA_RESET, v);
}

/// $FF06F4: leave for the BIOS on request, unless the VDP is still busy with DMA.
fn exit_to_bios(m: &mut Machine, r: &mut Regs) {
    m.ww(0xFFE02C, 1);
    if !btst(m, VDP_STATUS_LO, 1) {
        if let Some(f) = m.bios_reset {
            f(m);
        }
        call_main(m, r, 0x00028C);
    }
}

/// $FF092C: common end of the short paths.
fn vint_tail(m: &mut Machine, r: &mut Regs) {
    if m.rw(0xFFE056) != 0 {
        super::main_video::port2_pulse(m, r);
        super::main_video::port2_position(m, r);
    }
    if !btst(m, GA_FLAG_SUB, 4) {
        call_main(m, r, 0xFF408A);
    }
}

/// $FF09B8
fn vint_resume(m: &mut Machine, r: &mut Regs) {
    loop {
        bset(m, GA_MEM_MODE, 1);
        if btst(m, GA_MEM_MODE, 1) {
            break;
        }
    }
    bset(m, GA_FLAG_MAIN, 1);
    sub_int2(m);
    m.set_main_mask(0);
    vint_tail(m, r);
}

/// $FF094E: the sub CPU asked for a pause: display off, palette black, sound muted or restored.
fn vint_pause(m: &mut Machine, r: &mut Regs) {
    bclr(m, MODE2 + 1, 6);
    mode2_write(m);
    m.ww(VDP_CTRL, 0x8700);
    m.ww(0xFFE058, 0);
    r.d[1] = 0;
    r.a[0] = 0xFFFF_EB80;
    r.dw(0, 0x1F);
    loop {
        m.wl(r.a[0], 0);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(0) {
            break;
        }
    }
    bset(m, 0xFFE0E0, 0);
    super::main_video::palette_upload(m, r);
    if (m.rb(GA_SUB_STATUS) as i8) >= 0 {
        let state = m.rw(0xFFE046) as i16;
        if state >= 0 {
            if state == 0 {
                r.db(0, 0x3D);
                m.ww(0xFFE046, 1);
            } else {
                r.db(0, 0xF2);
                m.ww(0xFFE046, 0xFFFF);
            }
            call_main(m, r, 0xFF5058);
        }
        call_main(m, r, 0xFF5106);
        call_main(m, r, 0xFF408A);
    }
    vint_resume(m, r);
}

/// $FF0900: V-INT while the previous frame's work is still running: keep the sub CPU ticking, nothing else.
fn vint_reentered(m: &mut Machine, r: &mut Regs) {
    bset(m, GA_FLAG_MAIN, 1);
    sub_int2(m);
    m.set_main_mask(0);
    if btst(m, MODE2 + 1, 6) {
        loop {
            let s = m.rw(VDP_CTRL);
            r.dw(0, s);
            if s & 8 == 0 {
                break;
            }
        }
    }
    vint_tail(m, r);
}

/// $FF06C8: V-INT.
pub fn vint(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("vint", super::cycles::VINT);
    vint_own(m, r);
    m.main_leave("vint", caller);
}

fn vint_own(m: &mut Machine, r: &mut Regs) {
    let saved = *r;
    vint_body(m, r);
    *r = saved;
}

fn vint_body(m: &mut Machine, r: &mut Regs) {
    let v = m.rw(0xA12018).wrapping_add(1);
    m.ww(0xA12018, v);
    bclr(m, GA_FLAG_MAIN, 1);
    r.a[0] = GA_RESET;
    sub_int2(m);
    if m.rw(0xFFE02C) != 0 || btst(m, GA_FLAG_SUB, 7) {
        exit_to_bios(m, r);
        return;
    }
    let status = m.rb(GA_SUB_STATUS);
    r.db(0, status);
    if status != 0 {
        if status == 6 {
            // the sub CPU restarted: run the main program's start-up again, then rejoin
            m.wb(0xA1201F, 0xFF);
            super::main_boot_init::ip_init(m, r);
            vint_resume(m, r);
        } else {
            vint_pause(m, r);
        }
        return;
    }
    m.wb(0xA1201F, 0);
    if (m.rw(0xFFE022) as i16) < 2 {
        let d = m.rb(0xA12010) & 0xF0;
        r.db(0, d);
        // A+B+C+START on the boot screens
        if d == 0xF0 {
            exit_to_bios(m, r);
            return;
        }
    }
    call_main(m, r, 0xFF4F96);
    raster_frame_start(m, r);
    super::main_cpu::pad_read(m, r);
    if m.rw(0xFFE05A) != 0 {
        super::main_video::port2_read(m, r);
    }
    super::main_video::palette_upload(m, r);
    if m.rb(BUSY) != 0 {
        vint_reentered(m, r);
        return;
    }
    m.wb(BUSY, 1);
    let v = m.rw(0xFFE020).wrapping_add(1);
    m.ww(0xFFE020, v);
    let sync = btst(m, GA_FLAG_SUB, 4);
    if sync {
        while !btst(m, GA_MEM_MODE, 0) {}
    }
    if sync || btst(m, GA_MEM_MODE, 0) || btst(m, GA_MEM_MODE, 0) {
        // Word RAM is ours this frame
        super::main_video::sprites_upload(m, r);
        super::main_game::scroll_upload(m, r);
        if !btst(m, GA_FLAG_SUB, 4) {
            call_main(m, r, 0xFF5106);
        }
        super::main_game::mailbox_frame(m, r);
        super::main_video::transfer_word_ram(m, r);
        if m.rw(0xFFE044) == 0 {
            call_main(m, r, 0xFF56AE);
            m.ww(0xFFE044, 1);
        } else if m.rw(0xFFE02A) == 0 && btst(m, GA_FLAG_SUB, 6) {
            r.a[0] = 0x237800;
            r.a[1] = 0xFFFF_E100;
            r.dw(0, 0xB3);
            loop {
                let v = m.rl(r.a[0]);
                m.wl(r.a[1], v);
                r.a[0] = r.a[0].wrapping_add(4);
                r.a[1] = r.a[1].wrapping_add(4);
                if !r.dbf(0) {
                    break;
                }
            }
            m.ww(0xFFE02A, 1);
        }
    } else {
        // Word RAM still with the sub CPU: only what doesn't need it
        let e076 = m.rw(0xFFE076) != 0;
        if !(e076 && m.rw(0xFFE048) != 0) {
            if e076 {
                super::main_video::sprites_upload(m, r);
            }
            super::main_game::scroll_upload(m, r);
        }
    }
    if btst(m, GA_FLAG_SUB, 5) {
        if !btst(m, GA_FLAG_MAIN, 5) {
            super::main_cpu::io_init(m, r);
            r.a[6] = 0xA10005;
            super::main_cpu::pad_identify(m, r);
            m.wb(0xA12013, r.d[7] as u8);
            if r.d[7] as u8 == 1 {
                m.wb(0xA1000B, 0xB0);
            }
        }
        bset(m, GA_FLAG_MAIN, 5);
    } else {
        bclr(m, GA_FLAG_MAIN, 5);
    }
    let d = m.rw(0xA12020);
    r.dw(0, d);
    if d != m.rw(0xFFE056) {
        m.ww(0xFFE056, d);
        if d != 0 {
            super::main_cpu::reg06_bit3_set(m, r);
        } else {
            super::main_cpu::reg06_bit3_clear(m, r);
            m.ww(0xFFE058, 0);
            bset(m, 0xFFE0E0, 0);
        }
    }
    r.d[0] = m.rb(0xA1202E) as u32;
    m.ww(0xFFE05A, r.d[0] as u16);
    m.set_main_mask(0);
    if btst(m, MODE2 + 1, 6) {
        while btst(m, VDP_CTRL, 3) {}
    }
    if m.rw(0xFFE056) != 0 {
        super::main_video::port2_pulse(m, r);
        super::main_video::port2_position(m, r);
    }
    super::main_boot::frame_state_dispatch(m, r);
    loop {
        bset(m, GA_MEM_MODE, 1);
        if btst(m, GA_MEM_MODE, 1) {
            break;
        }
    }
    bset(m, GA_FLAG_MAIN, 1);
    r.a[0] = GA_RESET;
    sub_int2(m);
    if !btst(m, GA_FLAG_SUB, 4) {
        call_main(m, r, 0xFF408A);
    }
    m.wb(BUSY, 0);
}

pub const TABLE: &[Native] = &[
    Native { pc: 0xFF06C8, name: "vint", f: vint, flags: 0, blocking: true },
    Native { pc: 0xFF08E4, name: "raster_frame_start", f: raster_frame_start, flags: 0, blocking: false },
    Native { pc: 0xFF0AD4, name: "raster_setup", f: raster_setup, flags: 0, blocking: false },
    Native { pc: 0xFF0C4A, name: "hint_palette_split", f: hint_palette_split, flags: 0, blocking: false },
    Native { pc: 0xFF0CCE, name: "hint_cce", f: hint_cce, flags: 0, blocking: false },
    Native { pc: 0xFF0D6E, name: "hint_strips", f: hint_strips, flags: 0, blocking: false },
    Native { pc: 0xFF0EA8, name: "hint_split_var", f: hint_split_var, flags: 0, blocking: false },
    Native { pc: 0xFF0EFA, name: "hint_split_11", f: hint_split_11, flags: 0, blocking: false },
    Native { pc: 0xFF0F4C, name: "hint_f4c", f: hint_f4c, flags: 0, blocking: false },
    Native { pc: 0xFF0FA2, name: "hint_fa2", f: hint_fa2, flags: 0, blocking: false },
    Native { pc: 0xFF1016, name: "hint_1016", f: hint_1016, flags: 0, blocking: false },
    Native { pc: 0xFF1092, name: "hint_1092", f: hint_1092, flags: 0, blocking: false },
    Native { pc: 0xFF10D4, name: "hint_10d4", f: hint_10d4, flags: 0, blocking: false },
    Native { pc: 0xFF1114, name: "hint_1114", f: hint_1114, flags: 0, blocking: false },
    Native { pc: 0xFF1154, name: "hint_1154", f: hint_1154, flags: 0, blocking: false },
    Native { pc: 0xFF1194, name: "hint_1194", f: hint_1194, flags: 0, blocking: false },
    Native { pc: 0xFF11F4, name: "hint_11f4", f: hint_11f4, flags: 0, blocking: false },
    Native { pc: 0xFF123A, name: "hint_123a", f: hint_123a, flags: 0, blocking: false },
];

/// Entered with an exception frame on the stack: they end in `rte`, not `rts`.
pub fn is_interrupt_entry(pc: u32) -> bool {
    matches!(
        pc,
        0xFF06C8 | 0xFF0C4A | 0xFF0CCE | 0xFF0D6E | 0xFF0EA8 | 0xFF0EFA | 0xFF0F4C | 0xFF0FA2 | 0xFF1016 | 0xFF1092 | 0xFF10D4 | 0xFF1114 | 0xFF1154 | 0xFF1194 | 0xFF11F4 | 0xFF123A
    )
}
