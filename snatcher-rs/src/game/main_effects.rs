//! Main CPU: screen fade and wipe effects. $FFE060 selects a raster effect, $FFE070 a scroll or fade one;
//! both run from the table at $FF348E with their step counter ($FFE062) in D1.

use super::main_game::{effect_clear, effect_off, effect_stop, effects_clear_tail, effects_reset_full};
use super::{mi_w, Native, B};
use crate::cpu::Regs;
use crate::hw::Machine;

const REG_SHADOW6: u32 = 0xFFEF06;
const STEP: u32 = 0xFFE062;
const VALUE: u32 = 0xFFE064;
const VALUE2: u32 = 0xFFE066;
const VALUE3: u32 = 0xFFE068;
const VARIANT: u32 = 0xFFE06C;
const DONE: u32 = 0xFFE06E;
const HINT_VEC: u32 = 0xFFE032;
const LINE_SCROLL_COUNT: u32 = 0xFFE07A;
const CNT1: u32 = 0xFFE07C;
const CNT2: u32 = 0xFFE07E;
const CNT3: u32 = 0xFFE080;
const CNT4: u32 = 0xFFE082;
const CNT5: u32 = 0xFFE084;

fn add(m: &mut Machine, a: u32, n: i16) -> u16 {
    let v = m.rw(a).wrapping_add(n as u16);
    m.ww(a, v);
    v
}

fn step_next(m: &mut Machine) {
    add(m, STEP, 1);
}

/// `add d1,d1; move.w table(d1),d1; jmp table(d1)`: the jump target of step D1 in the table at `base`.
fn step_target(m: &mut Machine, r: &mut Regs, base: u32) -> u32 {
    let i = (r.d[1] as u16).wrapping_add(r.d[1] as u16);
    let off = m.rw(base + i as u32);
    r.dw(1, off);
    base.wrapping_add(off as i16 as u32)
}

/// Starts raster variant `v`, with H-INT handler `vec` and first value `value`, when D1 (step) is 0.
fn start_if_first(m: &mut Machine, r: &Regs, v: u16, vec: u16, value: u16) {
    if r.d[1] as u16 == 0 {
        m.ww(VARIANT, v);
        m.ww(HINT_VEC, vec);
        m.ww(VALUE, value);
        step_next(m);
    }
}

/// $FF34CA: effects 1, 2: scroll values taken from the sub CPU.
fn scroll_from_sub(m: &mut Machine, _r: &mut Regs) {
    let v = m.rw(REG_SHADOW6) & 0xFFF8;
    m.ww(REG_SHADOW6, v);
    m.ww(0xFFE076, 1);
}

/// $FF34E0: enter per-line scrolling.
fn line_scroll_init(m: &mut Machine, r: &mut Regs) {
    r.d[0] = m.rb(0xFFE070) as u32;
    m.ww(0xFFE078, r.d[0] as u16);
    m.ww(0xFFE070, 0);
    m.ww(LINE_SCROLL_COUNT, 0x7F);
    m.ww(0xFFE076, 0);
    m.wl(CNT1, 0);
    m.wl(CNT3, 0);
    m.ww(CNT5, 0);
    r.a[0] = 0xFFFF_E722;
    r.d[0] = 0;
    r.dw(1, 0x7F);
    loop {
        m.wl(r.a[0], 0);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(1) {
            break;
        }
    }
    let v = (m.rw(REG_SHADOW6) & 0xFFF8) | 3;
    r.dw(0, v);
    m.ww(REG_SHADOW6, v);
}

/// $FF362E: bands of per-line scroll entries drift by `-1`.
fn band_dec(m: &mut Machine, r: &mut Regs, count: u16, addr: u32, n: u32) {
    m.ww(LINE_SCROLL_COUNT, count);
    r.a[0] = addr;
    r.d[3] = n;
    loop {
        let v = m.rw(r.a[0]).wrapping_sub(1) & 0x3FF;
        r.dw(4, v);
        m.ww(r.a[0], v);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(3) {
            break;
        }
    }
}

/// $FF36EA: same, drifting by `+1`.
fn band_inc(m: &mut Machine, r: &mut Regs, count: u16, addr: u32, n: u32) {
    m.ww(LINE_SCROLL_COUNT, count);
    r.a[0] = addr;
    r.d[3] = n;
    loop {
        let v = m.rw(r.a[0]).wrapping_add(1) & 0x3FF;
        r.dw(4, v);
        m.ww(r.a[0], v);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(3) {
            break;
        }
    }
}

/// $FF34DA: effect 3, parallax: bands drifting left at different rates.
fn parallax_left(m: &mut Machine, r: &mut Regs) {
    if m.rw(0xFFE078) == 0 {
        line_scroll_init(m, r);
        return;
    }
    for c in [CNT1, CNT2, CNT3, CNT4, CNT5] {
        add(m, c, 1);
    }
    let d0 = m.rw(0xFFE020);
    r.dw(0, d0);
    r.dw(2, d0 & 1);
    if d0 & 1 == 0 {
        band_dec(m, r, 0x07, 0xFFFF_E722, 7);
    }
    r.dw(2, d0 & 3);
    if d0 & 3 == 0 {
        band_dec(m, r, 0x10, 0xFFFF_E742, 8);
    }
    if m.rw(CNT1) == 6 {
        m.ww(CNT1, 0);
        band_dec(m, r, 0x1C, 0xFFFF_E766, 0xB);
    }
    r.dw(2, d0 & 7);
    if d0 & 7 == 0 {
        band_dec(m, r, 0x26, 0xFFFF_E796, 9);
    }
    if m.rw(CNT2) == 0xA {
        m.ww(CNT2, 0);
        band_dec(m, r, 0x2E, 0xFFFF_E7BE, 7);
    }
    if m.rw(CNT3) == 0xC {
        m.ww(CNT3, 0);
        band_dec(m, r, 0x34, 0xFFFF_E7DE, 5);
    }
    if m.rw(CNT4) == 0xE {
        m.ww(CNT4, 0);
        band_dec(m, r, 0x39, 0xFFFF_E7F6, 4);
    }
    r.dw(2, d0 & 0xF);
    if d0 & 0xF == 0 {
        band_dec(m, r, 0x3D, 0xFFFF_E80A, 3);
    }
    if m.rw(CNT5) == 0x12 {
        m.ww(CNT5, 0);
        band_dec(m, r, 0x40, 0xFFFF_E81A, 2);
    }
}

/// $FF3642: effect 4, bands drifting right.
fn parallax_right(m: &mut Machine, r: &mut Regs) {
    if m.rw(0xFFE078) == 0 {
        line_scroll_init(m, r);
        return;
    }
    for c in [CNT1, CNT2, CNT3, CNT4, CNT5] {
        add(m, c, 1);
    }
    if m.rw(CNT1) == 7 {
        m.ww(CNT1, 0);
        band_inc(m, r, 0x6F, 0xFFFF_E722, 0x6F);
    }
    if m.rw(CNT2) == 6 {
        m.ww(CNT2, 0);
        band_inc(m, r, 0x73, 0xFFFF_E8E2, 3);
    }
    if m.rw(CNT3) == 5 {
        m.ww(CNT3, 0);
        band_inc(m, r, 0x77, 0xFFFF_E8F2, 3);
    }
    if m.rw(CNT4) == 4 {
        m.ww(CNT4, 0);
        band_inc(m, r, 0x7B, 0xFFFF_E902, 3);
    }
    if m.rw(CNT5) == 3 {
        m.ww(CNT5, 0);
        band_inc(m, r, 0x7F, 0xFFFF_E912, 3);
    }
}

/// $FF3762: fill `d3 + 1` per-line entries with D2.
fn band_fill(m: &mut Machine, r: &mut Regs, addr: u32, n: u32, v: u16) {
    r.a[0] = addr;
    r.d[3] = n;
    r.dw(2, v);
    loop {
        m.ww(r.a[0], v);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(3) {
            break;
        }
    }
}

/// $FF36FE: effect 5, a timed shake, with its own step counter at $FFE086.
fn shake(m: &mut Machine, r: &mut Regs) {
    r.dw(1, m.rw(0xFFE086));
    let target = step_target(m, r, 0xFF370C);
    match target {
        0xFF3716 => {
            add(m, 0xFFE086, 1);
            line_scroll_init(m, r);
        }
        0xFF371E => {
            add(m, 0xFFE086, 1);
            m.ww(LINE_SCROLL_COUNT, 0x6F);
            band_fill(m, r, 0xFFFF_E7E2, 2, 0x3F8);
            band_fill(m, r, 0xFFFF_E7EE, 1, 0x3F4);
            band_fill(m, r, 0xFFFF_E7F6, 2, 0x3F8);
            band_fill(m, r, 0xFFFF_E842, 0x17, 2);
            band_fill(m, r, 0xFFFF_E8A2, 0xF, 4);
        }
        0xFF376E => {
            if !mi_w(add(m, CNT1, 1), 8) {
                let v = m.rw(REG_SHADOW6) & 0xFFF8;
                m.ww(REG_SHADOW6, v);
                add(m, 0xFFE086, 1);
            }
        }
        0xFF3788 => {
            if !mi_w(add(m, CNT2, 1), 0xD) {
                let v = (m.rw(REG_SHADOW6) & 0xFFF8) | 3;
                r.dw(0, v);
                m.ww(REG_SHADOW6, v);
                add(m, 0xFFE086, 1);
            }
        }
        0xFF37AE => {
            if !mi_w(add(m, CNT3, 1), 7) {
                r.d[1] = 0;
                effects_reset_full(m, r);
            }
        }
        t => panic!("shake: bad target {:06x}", t),
    }
}

/// $FF37EC: band of entries moved by D5.
fn band_add(m: &mut Machine, r: &mut Regs, count: u16, addr: u32, n: u32, step: u32) {
    m.ww(LINE_SCROLL_COUNT, count);
    r.a[0] = addr;
    r.d[3] = n;
    r.d[5] = step;
    loop {
        let v = m.rw(r.a[0]).wrapping_add(step as u16) & 0x3FF;
        r.dw(4, v);
        m.ww(r.a[0], v);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(3) {
            break;
        }
    }
}

/// $FF37C0: effect 6.
fn split_drift(m: &mut Machine, r: &mut Regs) {
    if m.rw(0xFFE078) == 0 {
        line_scroll_init(m, r);
        return;
    }
    // `move.w #$fffe,d5` keeps the upper word; `moveq #2,d5` clears it
    r.d[5] = (r.d[5] & 0xFFFF_0000) | 0xFFFE;
    let d5 = r.d[5];
    band_add(m, r, 0x78, 0xFFFF_E8E2, 8, d5);
    band_add(m, r, 0x7F, 0xFFFF_E906, 6, 2);
}

/// $FF3800: effect 7.
fn effect7(m: &mut Machine, r: &mut Regs) {
    match step_target(m, r, 0xFF380A) {
        0xFF380E => {
            m.ww(VARIANT, 1);
            m.ww(HINT_VEC, 0x0CCE);
            m.ww(VALUE, 5);
            step_next(m);
            r.d[1] = 0;
            effects_clear_tail(m, r);
        }
        _ => {
            r.d[1] = 0;
            if (m.rw(VALUE) as i16) < 0 {
                effects_reset_full(m, r);
            }
        }
    }
}

/// $FF3836: effects 8-12, mosaic style strips: speed falls with each frame.
fn strips(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0xC00004;
    if mi_w(m.rw(STEP), 1) {
        m.ww(VALUE, 0x17);
        r.d[0] = m.rb(0xFFE060) as u32;
        r.dw(0, (r.d[0] as u16).wrapping_sub(6));
        m.ww(VARIANT, r.d[0] as u16);
        m.ww(HINT_VEC, 0x0D6E);
        step_next(m);
        r.d[1] = 0;
        effects_clear_tail(m, r);
    } else {
        r.d[1] = 0;
        let v = m.rb(VALUE + 1).wrapping_sub(1);
        m.wb(VALUE + 1, v);
        if (v as i8) < 0 {
            m.ww(VALUE, 0);
            if m.rb(0xFFE060) == 0x0C {
                effects_reset_full(m, r);
            }
            return;
        }
    }
    r.d[0] = 0;
    let v = m.rb(VALUE + 1) >> 2;
    r.db(0, v);
    m.wb(VALUE, v);
}

/// $FF388E: effect 13.
fn effect13(m: &mut Machine, r: &mut Regs) {
    match step_target(m, r, 0xFF3898) {
        0xFF389E => {
            m.ww(VARIANT, 7);
            m.ww(HINT_VEC, 0x0EA8);
            m.ww(VALUE, 0xFC);
            m.ww(VALUE2, 0x90);
            step_next(m);
        }
        0xFF38BC => {
            add(m, VALUE, -0x13);
            if !mi_w(add(m, VALUE2, 0x13), 0x100) {
                m.ww(VALUE, 0x88);
                m.ww(VALUE2, 0x100);
                m.ww(DONE, 1);
                step_next(m);
            }
        }
        _ => {}
    }
}

/// $FF38E8: effect 14.
fn effect14(m: &mut Machine, r: &mut Regs) {
    match step_target(m, r, 0xFF38F2) {
        0xFF38F8 => {
            m.ww(VARIANT, 8);
            m.ww(HINT_VEC, 0x0EA8);
            m.ww(VALUE, 0x8C);
            m.ww(VALUE2, 0x100);
            step_next(m);
        }
        0xFF3916 => {
            add(m, VALUE, 0x13);
            if mi_w(add(m, VALUE2, -0x13), 0x90) {
                m.ww(VALUE2, 0x90);
                step_next(m);
            }
        }
        _ => {
            r.d[1] = 0;
            effect_stop(m, r);
        }
    }
}

/// $FF393C: effect 15.
fn effect15(m: &mut Machine, r: &mut Regs) {
    start_if_first(m, r, 9, 0x0EFA, 0x100);
}

/// $FF3958: effect 16.
fn effect16(m: &mut Machine, r: &mut Regs) {
    match step_target(m, r, 0xFF3962) {
        0xFF396E => {
            m.ww(VARIANT, 0xA);
            m.ww(HINT_VEC, 0x0F4C);
            m.ww(VALUE, 0x64);
            step_next(m);
        }
        0xFF3986 => {
            if !mi_w(add(m, VALUE, 3), 0x75) {
                m.ww(VALUE, 0x75);
                m.ww(HINT_VEC, 0x0FA2);
                step_next(m);
            }
        }
        0xFF39A4 => {
            m.ww(VALUE, 0);
            step_next(m);
        }
        0xFF39AE => {
            if !mi_w(add(m, VALUE, 0xA), 0x70) {
                m.ww(VALUE, 0x70);
                step_next(m);
            }
        }
        0xFF39C8 => {
            m.ww(DONE, 1);
            step_next(m);
        }
        _ => {}
    }
}

/// $FF39D4: effect 17.
fn effect17(m: &mut Machine, r: &mut Regs) {
    match step_target(m, r, 0xFF39DE) {
        0xFF39EA => {
            m.ww(VARIANT, 0xB);
            m.ww(HINT_VEC, 0x1016);
            m.ww(VALUE3, 0x75);
            m.ww(VALUE, 0x70);
            m.ww(VALUE2, 0x140);
            step_next(m);
        }
        0xFF3A0E => {
            let v = add(m, VALUE3, -3);
            add(m, VALUE2, 3);
            if mi_w(v, 0x64) {
                m.ww(VALUE3, 0x65);
                step_next(m);
            }
        }
        0xFF3A2A => {
            m.ww(VALUE, 0x70);
            step_next(m);
        }
        0xFF3A36 => {
            m.ww(HINT_VEC, 0x1092);
            step_next(m);
        }
        0xFF3A42 => {
            if (add(m, VALUE, -0xA) as i16) < 0 {
                m.ww(VALUE, 0);
                step_next(m);
            }
        }
        _ => {
            r.d[1] = 0;
            effect_stop(m, r);
        }
    }
}

/// $FF3A5A: effect 18.
fn effect18(m: &mut Machine, r: &mut Regs) {
    match step_target(m, r, 0xFF3A64) {
        0xFF3A6A => {
            m.ww(VARIANT, 0xC);
            m.ww(HINT_VEC, 0x10D4);
            m.ww(VALUE, 0x90);
            step_next(m);
        }
        0xFF3A82 => {
            if !mi_w(add(m, VALUE, 0x13), 0xF0) {
                m.ww(VALUE, 0xF0);
                m.ww(DONE, 1);
                step_next(m);
            }
        }
        _ => {}
    }
}

/// $FF3AA2: effect 19.
fn effect19(m: &mut Machine, r: &mut Regs) {
    match step_target(m, r, 0xFF3AAC) {
        0xFF3AB2 => {
            m.ww(VARIANT, 0xD);
            m.ww(HINT_VEC, 0x10D4);
            m.ww(VALUE, 0xF0);
            step_next(m);
        }
        0xFF3ACA => {
            if mi_w(add(m, VALUE, -0x13), 0x90) {
                m.ww(VALUE, 0x90);
                step_next(m);
            }
        }
        _ => {
            r.d[1] = 0;
            effect_stop(m, r);
        }
    }
}

/// $FF3AEA: effect 20.
fn effect20(m: &mut Machine, r: &mut Regs) {
    start_if_first(m, r, 0xE, 0x10D4, 0xF0);
}
/// $FF3B06: effect 21.
fn effect21(m: &mut Machine, r: &mut Regs) {
    start_if_first(m, r, 0xF, 0x1114, 0x148);
}
/// $FF3B22: effect 22.
fn effect22(m: &mut Machine, r: &mut Regs) {
    start_if_first(m, r, 0x10, 0x1154, 0xE8);
}

/// $FF3B3E: effect 23, steps held in $FFE066.
fn effect23(m: &mut Machine, r: &mut Regs) {
    r.dw(1, m.rw(VALUE2));
    match step_target(m, r, 0xFF3B4C) {
        0xFF3B52 => {
            m.ww(VALUE3, 0x30);
            add(m, VALUE2, 1);
        }
        0xFF3B5E => {
            if !mi_w(add(m, VALUE3, 8), 0x60) {
                m.ww(VALUE3, 0x60);
                add(m, VALUE2, 1);
            }
            m.ww(VARIANT, 0x11);
            m.ww(HINT_VEC, 0x1194);
        }
        _ => {
            m.ww(VARIANT, 0x11);
            m.ww(HINT_VEC, 0x1194);
        }
    }
}

/// $FF3B82: effect 24.
fn effect24(m: &mut Machine, r: &mut Regs) {
    match step_target(m, r, 0xFF3B8C) {
        0xFF3B92 => {
            m.ww(VARIANT, 0x12);
            m.ww(HINT_VEC, 0x11F4);
            m.ww(VALUE, 0xFFC0);
            step_next(m);
        }
        0xFF3BAA => {
            if (add(m, VALUE, 8) as i16) >= 0 {
                m.ww(VALUE, 0);
                step_next(m);
            }
        }
        _ => {
            r.d[1] = 0;
            effect_clear(m, r);
        }
    }
}

/// $FF3BC0: effect 25.
fn effect25(m: &mut Machine, r: &mut Regs) {
    start_if_first(m, r, 0x13, 0x11F4, 0x60);
}

/// $FF3BDC: effect 26.
fn effect26(m: &mut Machine, r: &mut Regs) {
    match step_target(m, r, 0xFF3BE6) {
        0xFF3BEC => {
            m.ww(VARIANT, 0x14);
            m.ww(HINT_VEC, 0x11F4);
            m.ww(VALUE, 0x60);
            step_next(m);
        }
        0xFF3C04 => {
            if mi_w(add(m, VALUE, -8), 0x30) {
                m.ww(VALUE, 0x30);
                step_next(m);
            }
        }
        _ => {
            r.d[1] = 0;
            effect_off(m, r);
        }
    }
}

/// $FF3C22: effect 27.
fn effect27(m: &mut Machine, r: &mut Regs) {
    if step_target(m, r, 0xFF3C2C) == 0xFF3C30 {
        m.ww(VARIANT, 0x15);
        m.ww(HINT_VEC, 0x11F4);
        m.ww(VALUE, 0xFFC0);
        step_next(m);
    }
}

/// $FF3C48: effect 28.
fn effect28(m: &mut Machine, r: &mut Regs) {
    start_if_first(m, r, 0x16, 0x123A, 0x60);
}

/// $FF3C64: effect 29.
fn effect29(m: &mut Machine, r: &mut Regs) {
    match step_target(m, r, 0xFF3C6E) {
        0xFF3C74 => {
            m.ww(VARIANT, 0x17);
            m.ww(HINT_VEC, 0x123A);
            m.ww(VALUE, 0x60);
            step_next(m);
        }
        0xFF3C8C => {
            if mi_w(add(m, VALUE, -8), 0x30) {
                m.ww(VALUE, 0x30);
                step_next(m);
            }
        }
        _ => {
            r.d[1] = 0;
            effect_off(m, r);
        }
    }
}

/// $FF3484: run effect D0 with its step in D1.
pub fn effect_run(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("effect_run", super::cycles::EFFECT_RUN);
    effect_run_own(m, r);
    m.main_leave("effect_run", caller);
}

fn effect_run_own(m: &mut Machine, r: &mut Regs) {
    let i = (r.d[0] as u16).wrapping_add(r.d[0] as u16);
    let off = m.rw(0xFF348E + i as u32);
    r.dw(0, off);
    let target = 0xFF348Eu32.wrapping_add(off as i16 as u32);
    match target {
        0xFF3458 => {}
        0xFF34CA => scroll_from_sub(m, r),
        0xFF34DA => parallax_left(m, r),
        0xFF3642 => parallax_right(m, r),
        0xFF36FE => shake(m, r),
        0xFF37C0 => split_drift(m, r),
        0xFF3800 => effect7(m, r),
        0xFF3836 => strips(m, r),
        0xFF388E => effect13(m, r),
        0xFF38E8 => effect14(m, r),
        0xFF393C => effect15(m, r),
        0xFF3958 => effect16(m, r),
        0xFF39D4 => effect17(m, r),
        0xFF3A5A => effect18(m, r),
        0xFF3AA2 => effect19(m, r),
        0xFF3AEA => effect20(m, r),
        0xFF3B06 => effect21(m, r),
        0xFF3B22 => effect22(m, r),
        0xFF3B3E => effect23(m, r),
        0xFF3B82 => effect24(m, r),
        0xFF3BC0 => effect25(m, r),
        0xFF3BDC => effect26(m, r),
        0xFF3C22 => effect27(m, r),
        0xFF3C48 => effect28(m, r),
        0xFF3C64 => effect29(m, r),
        t => panic!("effect table: bad target {:06x}", t),
    }
}

pub const TABLE: &[Native] = &[Native { pc: 0xFF3484, name: "effect_run", f: effect_run, flags: 0, blocking: false }];
