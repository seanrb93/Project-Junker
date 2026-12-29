//! Main CPU sound driver for the YM2612 and PSG, run from V-INT.
//!
//! A1 = channel record at $FF7A00 (0x80 bytes each), D3 = channel number, A2/A3 = YM2612 port pair,
//! A0 = position in the channel's sequence. Channels 6 and 7 are the sub CPU's: their events are forwarded
//! through $A1201A..D rather than played here. Patch data lives in Z80 RAM, used here as plain storage.

use super::{bclr, bset, btst, Native, B};
use crate::cpu::Regs;
use crate::hw::Machine;

const FLAGS24: u32 = 0xFF7F24;
const FLAGS2A: u32 = 0xFF7F2A;
const BUSY2E: u32 = 0xFF7F2E;
const FADE5E: u32 = 0xFF7F5E;
const CH_SLOT: u32 = 0xFF7F2D;
pub const CHANNELS: u32 = 0xFF7A00;
const QUEUE: u32 = 0xFF7F00;
const QUEUE_IN: u32 = 0xFF7F20;
const QUEUE_OUT: u32 = 0xFF7F21;
const PRIORITY: u32 = 0xFF7F22;
const PRIORITY_POS: u32 = 0xFF7F23;
const SOUND_TABLE: u32 = 0xFFFF_6142;
const YM: u32 = 0xA04000;
const SEQ_BASE: u32 = 0xFF7F34;

fn lo(r: &Regs, n: usize) -> u8 {
    r.d[n] as u8
}
fn wd(r: &Regs, n: usize) -> u16 {
    r.d[n] as u16
}
fn f(r: &Regs, off: u32) -> u32 {
    r.a[1].wrapping_add(off)
}
fn next(m: &mut Machine, r: &mut Regs) -> u8 {
    let v = m.rb(r.a[0]);
    r.a[0] = r.a[0].wrapping_add(1);
    v
}
fn ym_wait(m: &mut Machine, r: &Regs) {
    while m.rb(r.a[2]) & 0x80 != 0 {}
}
/// Writes (D4, D5) to the port at `port`, waiting for the chip before each.
fn ym_pair(m: &mut Machine, r: &Regs, port: u32) {
    ym_wait(m, r);
    m.wb(port, lo(r, 4));
    ym_wait(m, r);
    m.wb(port + 1, lo(r, 5));
}

/// Channels 4 and 5 may be borrowed by music from the sub's side: true when this one must stay silent.
fn borrowed(m: &mut Machine, r: &Regs) -> bool {
    if !btst(m, FLAGS24, 7) {
        return false;
    }
    let bit = match lo(r, 3) {
        4 => 0,
        5 => 1,
        _ => return false,
    };
    btst(m, FLAGS24, bit) && !btst(m, FLAGS24, 6)
}

/// $FF5704: all FM key-off helper: DAC disable.
pub fn dac_off(m: &mut Machine, r: &mut Regs) {
    r.d[4] = 0x2B;
    r.d[5] = 0;
    let p = r.a[2];
    ym_pair(m, r, p);
}

/// $FF573C: silence the PSG.
pub fn psg_silence(m: &mut Machine, _r: &mut Regs) {
    for v in [0x9F, 0xBF, 0xDF, 0xFF] {
        m.wb(0xC00011, v);
    }
}

/// $FF582A: operator release rates to maximum for the channel in D4, then key off.
fn fm_release_max(m: &mut Machine, r: &mut Regs) {
    r.db(5, 0xFF);
    r.db(4, lo(r, 4).wrapping_add(0x80));
    let p = r.a[3];
    for i in 0..4 {
        if i > 0 {
            r.db(4, lo(r, 4).wrapping_add(4));
        }
        ym_pair(m, r, p);
    }
    key_off(m, r);
}

/// $FF57CC: release for the current channel, or only key off if borrowed.
fn fm_release(m: &mut Machine, r: &mut Regs) {
    if borrowed(m, r) {
        key_off(m, r);
        return;
    }
    let v = m.rb(CH_SLOT);
    r.db(4, v);
    fm_release_max(m, r);
}

/// $FF575E: all six FM channels released.
pub fn fm_release_all(m: &mut Machine, r: &mut Regs) {
    r.a[2] = YM;
    r.a[3] = YM + 2;
    r.d[3] = 5;
    loop {
        if lo(r, 3) == 2 {
            r.a[3] = r.a[3].wrapping_sub(2);
        }
        let v = m.rb(0xFF5784 + wd(r, 3) as u32);
        r.db(4, v);
        fm_release_max(m, r);
        if !r.dbf(3) {
            break;
        }
    }
}

/// $FF578A: silence the operators of every active channel.
pub fn fm_mute_active(m: &mut Machine, r: &mut Regs) {
    r.a[1] = 0xFF7C80;
    r.d[3] = 5;
    r.a[2] = YM;
    r.a[3] = YM + 2;
    loop {
        if lo(r, 3) == 2 {
            r.a[3] = r.a[3].wrapping_sub(2);
        }
        let active = m.rb(f(r, 0));
        r.db(6, active);
        if active != 0 {
            let v = m.rb(0xFF5784 + wd(r, 3) as u32);
            r.db(7, v);
            m.wb(CH_SLOT, v);
            r.d[0] = 0;
            fm_total_level(m, r);
        }
        r.a[1] = r.a[1].wrapping_sub(0x80);
        if !r.dbf(3) {
            break;
        }
    }
}

/// $FF5890: key off.
fn key_off(m: &mut Machine, r: &mut Regs) {
    if !borrowed(m, r) && lo(r, 3) < 6 {
        r.d[4] = 0x28;
        let v = m.rb(0xFF5912 + wd(r, 3) as u32);
        r.db(5, v);
        let p = r.a[2];
        ym_pair(m, r, p);
    }
}

/// $FF5918: key on.
fn key_on(m: &mut Machine, r: &mut Regs) {
    if !borrowed(m, r) && lo(r, 3) < 6 {
        r.d[4] = 0x28;
        let v = m.rb(0xFF599A + wd(r, 3) as u32);
        r.db(5, v);
        let p = r.a[2];
        ym_pair(m, r, p);
    }
}

/// $FF59A0: LFO register.
fn lfo_write(m: &mut Machine, r: &mut Regs) {
    if !borrowed(m, r) {
        r.db(5, lo(r, 0));
        r.db(4, 0x22);
        let p = r.a[2];
        ym_pair(m, r, p);
    }
}

/// $FF5A9C: write pan/AMS/FMS register $B4+ch from D5.
fn pan_write(m: &mut Machine, r: &mut Regs) {
    if btst(m, FLAGS2A, 3) {
        r.db(5, lo(r, 5) | 0xC0);
    }
    m.wb(f(r, 0x30), lo(r, 5));
    let v = m.rb(CH_SLOT).wrapping_add(0xB4);
    r.db(4, v);
    let p = r.a[3];
    ym_pair(m, r, p);
}

/// Shared tail of $FF5A22, $FF5A2E and $FF5A3A: merge D0 into the pan byte, unless borrowed.
fn pan_merge(m: &mut Machine, r: &mut Regs, mask: u8) {
    r.db(5, m.rb(f(r, 0x30)) & mask);
    if borrowed(m, r) {
        return;
    }
    r.db(5, lo(r, 5) | lo(r, 0));
    pan_write(m, r);
}

/// $FF5A16: pan register refresh on channel start.
fn pan_refresh(m: &mut Machine, r: &mut Regs) {
    r.db(5, m.rb(f(r, 0x30)) & 0xC0);
    pan_write(m, r);
}

/// $FF5E5E: total level of the current channel's carrier operators from attenuation D0.
fn fm_total_level(m: &mut Machine, r: &mut Regs) {
    if borrowed(m, r) {
        return;
    }
    let slot = m.rb(CH_SLOT);
    r.db(7, slot);
    r.d[6] = 0;
    let algo = m.rb(f(r, 0x25)) as u32;
    r.db(6, algo as u8);
    let mut mask = m.rb(0xFF5E52 + wd(r, 6) as u32);
    r.db(6, mask);
    r.d[2] = 3;
    loop {
        let o = m.rb(0xFF5E5A + wd(r, 2) as u32).wrapping_add(lo(r, 7));
        r.db(4, o);
        let carrier = mask & 0x80 != 0;
        mask <<= 1;
        r.db(6, mask);
        if carrier {
            r.d[5] = m.rb(f(r, 0x26 + (wd(r, 2) as u32))) as u32;
            r.dw(5, wd(r, 5).wrapping_add(0x7F).wrapping_sub(wd(r, 0)));
            if lo(r, 5) >= 0x80 {
                r.db(5, 0x7F);
            }
            let p = r.a[3];
            ym_pair(m, r, p);
        }
        r.d[4] = r.d[4].wrapping_sub(4);
        if !r.dbf(2) {
            break;
        }
    }
}

/// $FF5F0A: frequency from pitch D0 (semitone in the high byte).
fn fm_frequency(m: &mut Machine, r: &mut Regs) {
    if borrowed(m, r) {
        return;
    }
    m.ww(f(r, 0x72), wd(r, 0));
    r.d[4] = lo(r, 0) as u32;
    r.d[5] = 0;
    r.dw(0, wd(r, 0) >> 8);
    let v = m.rb(0xFFFF_60CAu32.wrapping_add(wd(r, 0) as u32));
    r.db(5, v);
    r.dw(0, wd(r, 0).wrapping_add(wd(r, 0)));
    let base = m.rw(0xFFFF_5FCAu32.wrapping_add(wd(r, 0) as u32));
    r.dw(0, base);
    r.d[5] = (wd(r, 5) as u32) * (wd(r, 4) as u32);
    r.dw(5, wd(r, 5) >> 8);
    r.dw(5, wd(r, 5).wrapping_add(base));
    r.db(6, lo(r, 5));
    r.dw(5, ((wd(r, 5) as i16) >> 8) as u16);
    let v = m.rb(CH_SLOT).wrapping_add(0xA4);
    r.db(4, v);
    let p = r.a[3];
    ym_pair(m, r, p);
    r.db(5, lo(r, 6));
    r.db(4, lo(r, 4).wrapping_sub(4));
    ym_pair(m, r, p);
}

/// Writes D4 to the address port; the value follows through (A4) after the chip is free.
fn op_addr(m: &mut Machine, r: &mut Regs) {
    ym_wait(m, r);
    m.wb(r.a[3], lo(r, 4));
    r.db(4, lo(r, 4).wrapping_add(0x10));
    ym_wait(m, r);
}

fn op_byte(m: &mut Machine, r: &mut Regs) {
    op_addr(m, r);
    let v = m.rb(r.a[6]);
    r.a[6] = r.a[6].wrapping_add(1);
    m.wb(r.a[4], v);
}

/// One operator's total level byte: remembered in the record, forced to minimum volume if not a carrier.
fn op_level(m: &mut Machine, r: &mut Regs, field: u32) {
    op_addr(m, r);
    let v = m.rb(r.a[6]);
    r.a[6] = r.a[6].wrapping_add(1);
    r.db(6, v);
    m.wb(f(r, field), v);
    let d0 = (lo(r, 0) as i8 >> 1) as u8;
    let carry = lo(r, 0) & 1 != 0;
    r.db(0, d0);
    if carry {
        r.db(6, 0xFF);
    }
    m.wb(r.a[4], lo(r, 6));
}

/// $FF5AD6: load FM patch D0 for this channel.
fn fm_patch(m: &mut Machine, r: &mut Regs) {
    if borrowed(m, r) {
        return;
    }
    r.dw(0, wd(r, 0).wrapping_add(wd(r, 0)).wrapping_add(wd(r, 0)).wrapping_add(wd(r, 0)));
    r.a[6] = 0xA00000;
    let i = (wd(r, 0) as i16 as i32 as u32).wrapping_add(r.a[6]);
    r.d[4] = 0;
    for k in 0..4 {
        let v = m.rb(i + k);
        r.d[4] = if k < 3 { (r.d[4] & 0xFFFF_FF00 | v as u32) << 8 } else { r.d[4] & 0xFFFF_FF00 | v as u32 };
    }
    r.a[6] = r.a[6].wrapping_add(r.d[4]);
    let v = m.rb(CH_SLOT).wrapping_add(0xB0);
    r.db(4, v);
    m.wb(r.a[3], v);
    let alg = m.rb(r.a[6]);
    r.a[6] = r.a[6].wrapping_add(1);
    r.db(0, alg);
    ym_wait(m, r);
    m.wb(r.a[3] + 1, alg);
    r.dw(0, wd(r, 0) & 7);
    m.wb(f(r, 0x25), lo(r, 0));
    r.a[4] = 0xFFFF_5E52;
    let v = m.rb(r.a[4].wrapping_add(wd(r, 0) as u32));
    r.db(0, v >> 4);
    r.a[4] = r.a[3].wrapping_add(1);
    for (base, level_field) in [(0x30u8, 0x26u32), (0x38, 0x27), (0x34, 0x28), (0x3C, 0x29)] {
        let v = m.rb(CH_SLOT).wrapping_add(base);
        r.db(4, v);
        op_byte(m, r); // detune/multiple
        op_level(m, r, level_field);
        op_byte(m, r); // rate scale/attack
        op_byte(m, r); // decay 1
        op_byte(m, r); // decay 2
        op_byte(m, r); // sustain/release
    }
    if !btst(m, FLAGS24, 5) {
        r.db(0, 0xC0);
        m.wb(f(r, 0x17), 0xC0);
        m.wb(f(r, 0x16), 0);
    } else {
        let v = m.rb(f(r, 0x17));
        r.db(0, v);
    }
    pan_merge(m, r, 0x3F);
}

/// $FF4CB8: vibrato value for phase D0.
fn vibrato_value(m: &mut Machine, r: &mut Regs) {
    r.db(6, lo(r, 0));
    r.db(0, lo(r, 0) >> 1);
    r.dw(0, wd(r, 0) & 0x3F);
    r.a[6] = 0xFFFF_3DC0;
    let v = m.rb(r.a[6].wrapping_add(wd(r, 0) as u32));
    r.db(0, v);
    r.d[5] = m.rb(f(r, 0x4A)) as u32;
    r.d[0] = (wd(r, 0) as u32) * (wd(r, 5) as u32);
    if m.rb(f(r, 0x11)) & 0x80 == 0 {
        r.dw(0, ((wd(r, 0) as i16) >> 2) as u16);
    }
    if lo(r, 6) & 0x80 != 0 {
        r.dw(0, wd(r, 0).wrapping_neg());
    }
}

/// $FF4CEA: tremolo-like pitch noise in D1.
fn pitch_noise(m: &mut Machine, r: &mut Regs) {
    r.d[1] = 0;
    let rate = m.rb(f(r, 0x20));
    r.db(6, rate);
    if rate == 0 {
        return;
    }
    let old = m.rb(f(r, 0x1F));
    let (v, carry) = old.overflowing_add(rate);
    m.wb(f(r, 0x1F), v);
    if !carry {
        return;
    }
    let pos = m.rw(f(r, 0x4E));
    r.dw(6, pos);
    r.a[6] = 0xFFFF_3E00;
    let hi = m.rb(r.a[6].wrapping_add(pos as i16 as u32));
    r.db(5, hi);
    let lo_b = m.rb(r.a[6].wrapping_add(pos as i16 as u32).wrapping_add(1));
    r.db(1, lo_b);
    r.dw(5, wd(r, 5) << 8);
    r.dw(1, wd(r, 1) | wd(r, 5));
    r.dw(1, wd(r, 1) & m.rw(f(r, 0x50)));
    let p = pos.wrapping_add(1) & 0x1FF;
    r.dw(6, p);
    m.ww(f(r, 0x4E), p);
}

/// $FF4372: pan envelope.
fn pan_envelope(m: &mut Machine, r: &mut Regs) {
    let t = m.rb(f(r, 0x15)).wrapping_sub(1);
    m.wb(f(r, 0x15), t);
    if t != 0 {
        return;
    }
    let v = m.rb(f(r, 0x16));
    m.wb(f(r, 0x15), v);
    r.d[6] = 0;
    let step = m.rb(f(r, 0x19));
    r.db(5, step);
    let tab = m.rb(f(r, 0x18));
    r.db(6, (tab << 4).wrapping_add(step));
    let v = m.rb(0xFF4332 + wd(r, 6) as u32);
    r.db(0, v);
    m.wb(f(r, 0x17), v);
    let mut s = step.wrapping_add(1);
    if s > 0x0B {
        r.d[5] = 0;
        s = 0;
    } else {
        r.db(5, s);
    }
    m.wb(f(r, 0x19), s);
    pan_merge(m, r, 0x3F);
}

/// $FF43AC
fn ams_delay(m: &mut Machine, r: &mut Regs) {
    let t = m.rb(f(r, 0x2E));
    if t != 0 {
        let t = t - 1;
        m.wb(f(r, 0x2E), t);
        if t == 0 {
            let v = m.rb(f(r, 0x2A));
            r.db(0, v);
            pan_merge(m, r, 0xF0);
        }
    }
}

/// $FF43C6
fn fms_delay(m: &mut Machine, r: &mut Regs) {
    let t = m.rb(f(r, 0x2F));
    if t != 0 {
        let t = t - 1;
        m.wb(f(r, 0x2F), t);
        if t == 0 {
            let v = m.rb(f(r, 0x2B));
            r.db(0, v);
            pan_merge(m, r, 0xCF);
        }
    }
}

/// $FF43E0: gate time, then volume fall.
fn gate(m: &mut Machine, r: &mut Regs) {
    if m.rb(f(r, 0x1A)) != 0 {
        let t = m.rb(f(r, 0x1A)) - 1;
        m.wb(f(r, 0x1A), t);
        if t != 0 {
            return;
        }
        key_off(m, r);
    }
    let v = m.rw(f(r, 0x54));
    r.dw(6, v);
    if v == 0 {
        return;
    }
    m.wb(f(r, 0x31), 1);
    let (n, carry) = m.rw(f(r, 0x56)).overflowing_add(v);
    m.ww(f(r, 0x56), n);
    if carry {
        m.ww(f(r, 0x56), 0xFFFF);
    }
}

/// $FF4412: odd channels look ahead for a patch change.
fn patch_lookahead(m: &mut Machine, r: &mut Regs) {
    if lo(r, 3) & 1 != 0 && m.rb(r.a[0]) == 0xE2 {
        r.a[0] = r.a[0].wrapping_add(1);
        cmd_patch(m, r);
    }
}

/// $FF442A: portamento.
fn portamento(m: &mut Machine, r: &mut Regs) {
    if m.rb(f(r, 0x8)) != 0 {
        if m.rb(f(r, 0x24)) != 0 {
            let v = m.rb(f(r, 0x8)) - 1;
            m.wb(f(r, 0x8), v);
        }
        return;
    }
    let t = m.rb(f(r, 0x6)).wrapping_sub(1);
    m.wb(f(r, 0x6), t);
    if t == 0 {
        let v = m.rw(f(r, 0x46));
        r.dw(6, v);
        m.ww(f(r, 0x42), v);
    } else {
        let v = m.rw(f(r, 0x44));
        r.dw(6, v);
        let n = m.rw(f(r, 0x42)).wrapping_add(v);
        m.ww(f(r, 0x42), n);
    }
    bset(m, FLAGS2A, 2);
}

/// $FF4468: vibrato.
fn vibrato(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    if m.rb(f(r, 0x11)) == 0 {
        return;
    }
    if m.rb(f(r, 0xA)) != 0 {
        if m.rb(f(r, 0x24)) != 0 {
            let v = m.rb(f(r, 0xA)) - 1;
            m.wb(f(r, 0xA), v);
        }
        return;
    }
    if m.rb(f(r, 0xD)) != 0 && m.rb(f(r, 0x24)) != 0 {
        let t = m.rb(f(r, 0xD)) - 1;
        m.wb(f(r, 0xD), t);
        if t == 0 {
            let v = m.rb(f(r, 0x11));
            m.wb(f(r, 0x4A), v);
            m.wb(f(r, 0x4B), 0);
        } else {
            let v = m.rw(f(r, 0x4C));
            r.dw(0, v);
            // the original adds D6 here, not the D0 it has just loaded
            let n = m.rw(f(r, 0x4A)).wrapping_add(wd(r, 6));
            m.ww(f(r, 0x4A), n);
        }
    }
    let v = m.rb(f(r, 0xC)).wrapping_add(m.rb(f(r, 0xB)));
    r.db(0, v);
    m.wb(f(r, 0xB), v);
    vibrato_value(m, r);
    bset(m, FLAGS2A, 2);
}

/// $FF44D2
fn pitch_update(m: &mut Machine, r: &mut Regs) {
    pitch_noise(m, r);
    if wd(r, 1) != 0 || btst(m, FLAGS2A, 2) {
        r.dw(0, wd(r, 0).wrapping_add(wd(r, 1)));
        let p = m.rw(f(r, 0x42));
        r.dw(0, wd(r, 0).wrapping_add(p));
        fm_frequency(m, r);
    }
}

/// $FF44F4: volume slide.
fn volume_slide(m: &mut Machine, r: &mut Regs) {
    let t = m.rb(f(r, 0x13)).wrapping_sub(1);
    m.wb(f(r, 0x13), t);
    if t == 0 {
        let v = m.rb(f(r, 0x14));
        m.wb(f(r, 0x3E), v);
        m.wb(f(r, 0x3F), 0);
    } else {
        let v = m.rw(f(r, 0x40));
        r.dw(6, v);
        let n = m.rw(f(r, 0x3E)).wrapping_add(v);
        m.ww(f(r, 0x3E), n);
    }
    m.wb(f(r, 0x31), 1);
}

/// $FF451A: compute and apply this channel's volume.
fn volume_apply(m: &mut Machine, r: &mut Regs) {
    r.d[0] = m.rb(f(r, 0x12)) as u32;
    r.d[2] = m.rb(f(r, 0x56)) as u32;
    r.d[5] = m.rb(f(r, 0x3E)) as u32;
    r.d[4] = 0x7F;
    r.db(4, lo(r, 4).wrapping_sub(lo(r, 5)));
    let mut v = wd(r, 0).wrapping_sub(wd(r, 2)).wrapping_sub(wd(r, 4));
    v = v.wrapping_add(m.rw(f(r, 0x34)));
    v = v.wrapping_add(m.rw(f(r, 0x36)));
    r.dw(0, v);
    if v >= 0x8000 {
        r.d[0] = 0;
    } else if v >= 0x80 {
        r.d[0] = 0x7F;
    } else {
        r.db(0, ((lo(r, 0) as i8) >> 1) as u8);
        r.db(0, lo(r, 0).wrapping_add(0x40));
    }
    m.wb(f(r, 0x70), lo(r, 0));
    if m.rw(FADE5E) != 0xFFFF {
        r.d[5] = m.rw(FADE5E) as u32 & 0xFF;
        if lo(r, 5) != 0xFF {
            r.dw(5, wd(r, 5) >> 1);
            r.d[0] = (wd(r, 0) as u32) * (wd(r, 5) as u32);
            r.dw(0, wd(r, 0) >> 7);
        }
        r.d[5] = m.rw(FADE5E) as u32 & 0xFF00;
        if wd(r, 5) != 0xFF00 {
            let mut apply = true;
            if btst(m, FLAGS24, 6) {
                if lo(r, 3) == 4 {
                    apply = !btst(m, FLAGS24, 0);
                } else if lo(r, 3) == 5 {
                    apply = !btst(m, FLAGS24, 1);
                }
            }
            if apply {
                r.dw(5, wd(r, 5) >> 8);
                r.dw(5, wd(r, 5) >> 1);
                r.d[0] = (wd(r, 0) as u32) * (wd(r, 5) as u32);
                r.dw(0, wd(r, 0) >> 7);
            }
        }
    }
    fm_total_level(m, r);
    m.wb(f(r, 0x31), 0);
}

/// Sets the "volume changed" flag of the eight channels (at $FF42A8 and $FF47BE).
fn volume_all_dirty(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 1;
    for off in [0x31u32, 0xB1, 0x131, 0x1B1, 0x231, 0x2B1, 0x431, 0x4B1] {
        m.wb(CHANNELS + off, 1);
    }
}

/// $FF425A: per-tick channel update.
fn channel_update(m: &mut Machine, r: &mut Regs) {
    bclr(m, FLAGS2A, 2);
    if m.rb(f(r, 0x6)) != 0 {
        portamento(m, r);
    }
    vibrato(m, r);
    pitch_update(m, r);
    if m.rb(f(r, 0x22)) & 0x20 != 0 {
        bclr(m, f(r, 0x22), 5);
        return;
    }
    if m.rb(f(r, 0x13)) != 0 {
        volume_slide(m, r);
    }
    if m.rw(FADE5E) != 0xFFFF {
        volume_all_dirty(m, r);
    }
    if m.rb(f(r, 0x31)) != 0 {
        volume_apply(m, r);
    }
}

/// $FF4202: tempo tick landed: note length, then the update.
fn channel_tick(m: &mut Machine, r: &mut Regs) {
    let t = m.rb(f(r, 0x1E)).wrapping_sub(1);
    m.wb(f(r, 0x1E), t);
    if t == 0 {
        // $FF42E8: next event
        loop {
            r.d[6] = 0;
            let v = next(m, r);
            r.db(6, v);
            if v == 0 {
                continue;
            }
            r.db(5, v);
            if v >= 0xE0 {
                bclr(m, FLAGS2A, 4);
                seq_command(m, r);
                if btst(m, FLAGS2A, 4) {
                    return;
                }
                continue;
            }
            r.dw(5, wd(r, 5) & 0x7F);
            if lo(r, 5) < 0x60 {
                note_start(m, r);
                return;
            }
        }
    }
    if m.rb(f(r, 0x16)) != 0 {
        pan_envelope(m, r);
    }
    if m.rb(f(r, 0x2C)) != 0 {
        ams_delay(m, r);
    }
    if m.rb(f(r, 0x2D)) != 0 {
        fms_delay(m, r);
    }
    let d6 = m.rb(f(r, 0x1C));
    r.db(6, d6);
    if d6 != 0 && d6 != 0x7F {
        gate(m, r);
    }
    if m.rb(f(r, 0x1E)) == 1 {
        patch_lookahead(m, r);
    }
    channel_update(m, r);
}

/// $FF4812: portamento parameters from the sequence.
fn porta_params(m: &mut Machine, r: &mut Regs) {
    r.a[0] = r.a[0].wrapping_add(1);
    let v = next(m, r);
    m.wb(f(r, 0x8), v);
    let v = next(m, r);
    m.wb(f(r, 0x6), v);
    r.d[6] = 0;
    let v = next(m, r);
    r.db(6, v);
    r.db(6, lo(r, 6).wrapping_add(m.rb(f(r, 0x21))));
    r.dw(6, wd(r, 6) << 8);
    m.ww(f(r, 0x46), wd(r, 6));
    if m.rb(f(r, 0x6)) != 0 {
        r.a[0] = r.a[0].wrapping_add(1);
        let v = next(m, r);
        m.wb(f(r, 0x45), v);
        let v = next(m, r);
        m.wb(f(r, 0x44), v);
    }
}

/// $FF483E: portamento slope towards pitch D0.
fn porta_slope(m: &mut Machine, r: &mut Regs) {
    if wd(r, 0) >= 0x6000 {
        if wd(r, 0) >= 0x8000 {
            r.dw(0, 0);
        } else {
            r.dw(0, 0x5FFF);
        }
    }
    r.d[6] = 0;
    m.ww(f(r, 0x46), wd(r, 0));
    let cur = m.rw(f(r, 0x42));
    let (diff, borrow) = wd(r, 0).overflowing_sub(cur);
    r.dw(0, diff);
    // a zero distance becomes 1; the `move` clears the carry the branch then reads
    let negative = if diff == 0 {
        r.dw(0, 1);
        false
    } else {
        borrow
    };
    r.db(6, m.rb(f(r, 0x6)));
    let n = wd(r, 6) as i16 as i32;
    if negative {
        r.dw(0, wd(r, 0).wrapping_neg());
        let q = (wd(r, 0) as i16 as i32) / n;
        let rem = (wd(r, 0) as i16 as i32) % n;
        r.d[0] = ((rem as u16 as u32) << 16) | (q as u16 as u32);
        r.dw(0, wd(r, 0).wrapping_neg());
    } else {
        let q = (r.d[0] as i32) / n;
        let rem = (r.d[0] as i32) % n;
        r.d[0] = ((rem as u16 as u32) << 16) | (q as u16 as u32);
    }
    m.ww(f(r, 0x44), wd(r, 0));
}

/// $FF488C
fn porta_start(m: &mut Machine, r: &mut Regs) {
    let v = m.rb(f(r, 0x9));
    m.wb(f(r, 0x8), v);
    let v = m.rw(f(r, 0x42));
    r.dw(0, v);
    if m.rb(f(r, 0x22)) & 0x10 != 0 {
        m.ww(f(r, 0x42), wd(r, 1));
        porta_slope(m, r);
    } else {
        m.ww(f(r, 0x46), v);
        r.dw(6, v.wrapping_sub(m.rw(f(r, 0x48))));
        m.ww(f(r, 0x42), wd(r, 6));
    }
}

/// $FF4662: start note D5.
fn note_start(m: &mut Machine, r: &mut Regs) {
    if m.rb(f(r, 0x33)) != 0 {
        m.wb(f(r, 0x33), 0);
        key_off(m, r);
    }
    m.wb(f(r, 0x31), 1);
    r.d[0] = r.d[6];
    r.db(6, m.rb(f(r, 0x1B)));
    if lo(r, 0) & 0x80 == 0 {
        let v = next(m, r);
        r.db(6, v);
    }
    m.wb(f(r, 0x1B), lo(r, 6));
    m.wb(f(r, 0x1E), lo(r, 6));
    let v = next(m, r);
    r.db(6, v);
    r.db(5, v);
    if v & 0x80 != 0 {
        r.db(6, m.rb(f(r, 0x1C)));
    }
    let d6 = lo(r, 6);
    if d6 != 0 && d6 != 0x7F && m.rb(f(r, 0x1B)) == 1 {
        m.wb(f(r, 0x33), 1);
    }
    m.wb(f(r, 0x1C), d6);
    r.db(6, lo(r, 5));
    if lo(r, 5) & 0x80 == 0 {
        let v = next(m, r);
        r.db(6, v);
    }
    r.dw(6, wd(r, 6) & 0x7F);
    m.wb(f(r, 0x12), lo(r, 6));
    r.db(6, m.rb(f(r, 0x1B)));
    r.d[5] = m.rb(f(r, 0x1C)) as u32;
    let d5 = lo(r, 5);
    if d5 == 0 || d5 == 0x7F {
        r.db(5, m.rb(f(r, 0x1B)));
    } else {
        r.dw(5, wd(r, 5).wrapping_add(wd(r, 5)));
        r.d[6] = (wd(r, 6) as u32) * (wd(r, 5) as u32);
        r.dw(6, ((wd(r, 6) as i16) >> 8) as u16);
        if lo(r, 6) == 0 {
            r.d[6] = 1;
        }
    }
    m.wb(f(r, 0x1A), lo(r, 6));
    r.dw(1, m.rw(f(r, 0x42)));
    r.db(0, lo(r, 0).wrapping_add(m.rb(f(r, 0x21))));
    let mut d = wd(r, 0) << 8;
    d = d.wrapping_add(m.rw(f(r, 0x38)));
    d = d.wrapping_add(m.rw(f(r, 0x3A)));
    d = d.wrapping_add(m.rw(f(r, 0x52)));
    d &= 0x7FFF;
    r.dw(0, d);
    m.ww(f(r, 0x42), d);
    let v = m.rb(f(r, 0xF));
    m.wb(f(r, 0xA), v);
    let v = m.rb(f(r, 0x2C));
    m.wb(f(r, 0x2E), v);
    let v = m.rb(f(r, 0x2D));
    m.wb(f(r, 0x2F), v);
    let v = m.rb(f(r, 0x10));
    m.wb(f(r, 0xD), v);
    if v != 0 {
        m.ww(f(r, 0x4A), 0);
    }
    m.wb(f(r, 0xB), 0);
    m.ww(f(r, 0x56), 0);
    if m.rb(r.a[0]) == 0 {
        r.a[0] = r.a[0].wrapping_add(1);
    }
    if m.rb(r.a[0]) == 0xF3 {
        porta_params(m, r);
    } else {
        let v = m.rb(f(r, 0x7));
        m.wb(f(r, 0x6), v);
        if v != 0 {
            porta_start(m, r);
        }
    }
    let v = m.rw(f(r, 0x42));
    r.dw(0, v);
    fm_frequency(m, r);
    if m.rb(f(r, 0x2C)) != 0 {
        r.d[0] = 0;
        pan_merge(m, r, 0xF0);
    }
    if m.rb(f(r, 0x2D)) != 0 {
        r.d[0] = 0;
        pan_merge(m, r, 0xCF);
    }
    if m.rb(f(r, 0x22)) & 0x20 != 0 {
        bclr(m, f(r, 0x22), 5);
    } else {
        if m.rb(f(r, 0x13)) != 0 {
            volume_slide(m, r);
        }
        if m.rw(FADE5E) != 0xFFFF {
            volume_all_dirty(m, r);
        }
        if m.rb(f(r, 0x31)) != 0 {
            volume_apply(m, r);
        }
    }
    if m.rb(f(r, 0x1D)) != 0x7F {
        key_on(m, r);
    }
    let v = m.rb(f(r, 0x1C));
    m.wb(f(r, 0x1D), v);
}

/// $FF4938: patch change.
fn cmd_patch(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0;
    let v = next(m, r);
    r.db(0, v);
    if v != m.rb(f(r, 0x23)) {
        m.wb(f(r, 0x23), v);
        m.ww(f(r, 0x54), 0);
        fm_patch(m, r);
    }
}

/// $FF48BC: sequence command D6 ($E0-$FF), table at $FF400A.
fn seq_command(m: &mut Machine, r: &mut Regs) {
    r.d[6] &= 0xFF;
    r.db(6, lo(r, 6).wrapping_sub(0xE0));
    r.dw(6, wd(r, 6) << 2);
    r.a[6] = m.rl(0xFFFF_400Au32.wrapping_add(r.d[6]));
    match r.a[6] & 0xFF_FFFF {
        0xFF48D6 => {}
        0xFF48D8 => {
            let v = m.rb(r.a[0]);
            m.wb(f(r, 0x1B), v);
            let v = next(m, r);
            m.wb(f(r, 0x1E), v);
            for o in [0x1C, 0x1D, 0x1A, 0x12] {
                m.wb(f(r, o), 0);
            }
            key_off(m, r);
            bset(m, FLAGS2A, 4);
        }
        0xFF48FE => {
            r.d[0] = next(m, r) as u32;
            r.d[1] = next(m, r) as u32;
            m.wb(f(r, 0x1B), lo(r, 0));
            m.wb(f(r, 0x1E), lo(r, 0));
            m.wb(f(r, 0x1C), lo(r, 1));
            m.wb(f(r, 0x1D), lo(r, 1));
            r.db(1, lo(r, 1) << 1);
            r.d[1] = (wd(r, 1) as u32) * (wd(r, 0) as u32);
            r.dw(1, ((wd(r, 1) as i16) >> 8) as u16);
            if lo(r, 1) == 0 {
                r.d[1] = 1;
            }
            m.wb(f(r, 0x1A), lo(r, 1));
            bset(m, FLAGS2A, 4);
        }
        0xFF4932 => cmd_patch(m, r),
        0xFF4956 => {
            r.d[0] = 0;
            let i = next(m, r);
            r.db(0, i);
            let v = m.rb(0xFF4952 + i as u32);
            r.db(0, v);
            m.wb(f(r, 0x17), v);
            m.wb(f(r, 0x16), 0);
            pan_merge(m, r, 0x3F);
        }
        0xFF496C => {
            let v = next(m, r);
            m.wb(f(r, 0xF), v);
            let v = next(m, r);
            m.wb(f(r, 0xC), v);
            let v = next(m, r);
            r.db(2, v);
            m.wb(f(r, 0x11), v);
            r.dw(2, wd(r, 2) << 8);
            m.ww(f(r, 0x4A), wd(r, 2));
            m.wb(f(r, 0x10), 0);
        }
        0xFF4986 => {
            for o in [0x20, 0x50, 0x51] {
                let v = next(m, r);
                m.wb(f(r, o), v);
            }
            m.wb(f(r, 0x1F), 0);
            m.ww(f(r, 0x4E), 0);
        }
        0xFF499C => m.wl(f(r, 0x64), r.a[0]),
        0xFF49A2 => {
            m.wl(f(r, 0x68), r.a[0]);
            m.wb(f(r, 0x3), 0);
            m.ww(f(r, 0x36), 0);
            m.ww(f(r, 0x3A), 0);
        }
        0xFF49B4 => {
            let v = next(m, r);
            r.db(0, v);
            if v != 0 {
                let c = m.rb(f(r, 0x3)).wrapping_add(1);
                m.wb(f(r, 0x3), c);
                if v == c {
                    r.a[0] = r.a[0].wrapping_add(2);
                    return;
                }
            }
            let v = next(m, r);
            r.db(1, v);
            if v != 0 {
                m.wb(f(r, 0x31), 1);
                r.dw(1, v as i8 as i16 as u16);
                let n = m.rw(f(r, 0x36)).wrapping_add(wd(r, 1));
                m.ww(f(r, 0x36), n);
            }
            let v = next(m, r);
            r.db(2, v);
            r.dw(2, (v as i8 as i16 as u16) << 3);
            let n = m.rw(f(r, 0x3A)).wrapping_add(wd(r, 2));
            m.ww(f(r, 0x3A), n);
            r.a[0] = m.rl(f(r, 0x68));
        }
        0xFF49F2 => {
            let v = next(m, r);
            r.db(0, v);
            if v != 0 {
                let c = m.rb(f(r, 0x2)).wrapping_add(1);
                m.wb(f(r, 0x2), c);
                if v == c {
                    m.wb(f(r, 0x2), 0);
                    m.ww(f(r, 0x34), 0);
                    m.ww(f(r, 0x38), 0);
                    r.a[0] = r.a[0].wrapping_add(2);
                    return;
                }
            }
            let v = next(m, r);
            r.db(1, v);
            if v != 0 {
                m.wb(f(r, 0x31), 1);
                r.dw(1, v as i8 as i16 as u16);
                let n = m.rw(f(r, 0x34)).wrapping_add(wd(r, 1));
                m.ww(f(r, 0x34), n);
            }
            let v = next(m, r);
            r.db(2, v);
            r.dw(2, (v as i8 as i16 as u16) << 3);
            let n = m.rw(f(r, 0x38)).wrapping_add(wd(r, 2));
            m.ww(f(r, 0x38), n);
            r.a[0] = m.rl(f(r, 0x64));
        }
        0xFF4A3C => {
            r.d[0] = m.rw(0xFFE030) as u32 & 1;
            if r.d[0] == 0 {
                let v = next(m, r);
                m.wb(f(r, 0x4), v);
            } else {
                // tempo 6/5 + 2 in fast mode, capped at $FF
                let v = next(m, r);
                r.db(0, v);
                let p = (wd(r, 0) as u32) * 6;
                let q = p / 5;
                r.d[0] = (((p % 5) & 0xFFFF) << 16) | (q & 0xFFFF);
                r.dw(0, wd(r, 0).wrapping_add(2));
                if wd(r, 0) >= 0x100 {
                    r.db(0, 0xFF);
                }
                m.wb(f(r, 0x4), lo(r, 0));
            }
        }
        0xFF4A70 => {
            let v = next(m, r);
            m.wb(f(r, 0x21), v);
        }
        0xFF4A76 => {
            let v = next(m, r);
            r.db(0, v);
            m.wb(0xFF7F31, v);
            r.db(0, v | 8);
            lfo_write(m, r);
        }
        0xFF4A88 => {
            let v = next(m, r);
            r.db(0, v);
            r.dw(0, wd(r, 0) << 8);
            m.ww(f(r, 0x3E), wd(r, 0));
            m.wb(f(r, 0x13), 0);
        }
        0xFF4A96 => {
            r.d[0] = next(m, r) as u32;
            let v = next(m, r);
            r.db(1, v);
            m.wb(f(r, 0x13), lo(r, 0));
            if lo(r, 0) == 0 {
                r.dw(0, 1);
            }
            m.wb(f(r, 0x14), v);
            r.dw(1, wd(r, 1) << 8);
            r.dw(1, wd(r, 1).wrapping_sub(m.rw(f(r, 0x3E))));
            let d1 = wd(r, 1) as i16 as i32;
            let d0 = wd(r, 0) as i16 as i32;
            r.d[1] = (((d1 % d0) as u16 as u32) << 16) | ((d1 / d0) as u16 as u32);
            m.ww(f(r, 0x40), wd(r, 1));
        }
        0xFF4ABC => {
            let v = next(m, r);
            m.wb(f(r, 0x7), v);
            bset(m, f(r, 0x22), 4);
            m.wb(f(r, 0x9), 0);
        }
        0xFF4ACC => {
            let v = next(m, r);
            m.wb(f(r, 0x9), v);
            let v = next(m, r);
            m.wb(f(r, 0x7), v);
            let v = next(m, r);
            r.db(2, v);
            r.dw(2, wd(r, 2) << 8);
            m.ww(f(r, 0x48), wd(r, 2));
            bclr(m, f(r, 0x22), 4);
        }
        0xFF4AE4 => {
            r.d[0] = 0;
            let v = next(m, r);
            r.db(0, v);
            r.dw(0, (v as i8 as i16 as u16).wrapping_mul(4));
            m.ww(f(r, 0x52), wd(r, 0));
        }
        0xFF4AF4 => {}
        0xFF4AF6 => {
            let v = next(m, r);
            r.db(1, v);
            let v0 = next(m, r);
            r.db(0, v0);
            m.wb(f(r, 0x2A), v0);
            m.wb(f(r, 0x2C), lo(r, 1));
            if lo(r, 1) == 0 {
                pan_merge(m, r, 0xF0);
            }
        }
        0xFF4B0C => {
            let v0 = next(m, r);
            r.db(0, v0);
            let v1 = next(m, r) << 4;
            r.db(1, v1);
            m.wb(f(r, 0x2B), v1);
            m.wb(f(r, 0x2D), v0);
            if v0 == 0 {
                r.db(0, v1);
                pan_merge(m, r, 0xCF);
            }
        }
        0xFF4B26 => {
            m.wl(f(r, 0x5C), r.a[0]);
            let v = m.rb(f(r, 0x22)) & 0x3F;
            m.wb(f(r, 0x22), v);
        }
        0xFF4B32 => {
            let flags = m.rb(f(r, 0x22));
            if flags & 0x40 != 0 {
                bclr(m, f(r, 0x22), 6);
                bset(m, f(r, 0x22), 7);
                m.wl(f(r, 0x60), r.a[0]);
                r.a[0] = m.rl(f(r, 0x5C));
            } else if flags & 0x80 != 0 {
                bset(m, f(r, 0x22), 6);
                bclr(m, f(r, 0x22), 7);
                r.a[0] = m.rl(f(r, 0x60));
            } else {
                bset(m, f(r, 0x22), 6);
            }
        }
        0xFF4B7A => {
            let v0 = next(m, r);
            r.db(0, v0);
            let v1 = next(m, r);
            r.db(1, v1);
            m.wb(f(r, 0x16), v0);
            m.wb(f(r, 0x15), v0);
            m.wb(f(r, 0x18), v1);
            r.db(0, if v1 == 3 { 0x40 } else { 0x80 });
            m.wb(f(r, 0x17), lo(r, 0));
            pan_merge(m, r, 0x3F);
            m.wb(f(r, 0x19), 0);
        }
        0xFF4BA8 => {
            r.d[0] = 0;
            let v = next(m, r);
            r.db(0, v);
            m.wb(f(r, 0x10), v);
            if v != 0 {
                r.db(6, m.rb(f(r, 0x11)));
                r.dw(6, wd(r, 6) << 8);
                let d6 = wd(r, 6) as u32;
                let d0 = wd(r, 0) as u32;
                r.d[6] = ((d6 % d0) << 16) | (d6 / d0);
                m.ww(f(r, 0x4C), wd(r, 6));
            }
        }
        0xFF4BCA => {
            r.d[0] = 0;
            let v = next(m, r);
            r.db(0, v);
            r.dw(0, wd(r, 0) << 5);
            m.ww(f(r, 0x54), wd(r, 0));
        }
        0xFF4BD6 => {
            let v = next(m, r);
            m.wb(f(r, 0x45), v);
            let v = next(m, r);
            m.wb(f(r, 0x44), v);
        }
        0xFF4BE0 => seq_jump(m, r),
        0xFF4BE6 => {
            m.wl(f(r, 0x58), r.a[0].wrapping_add(4));
            bset(m, f(r, 0x22), 2);
            seq_jump(m, r);
        }
        0xFF4C12 => {
            if m.rb(f(r, 0x22)) & 4 != 0 {
                bclr(m, f(r, 0x22), 2);
                r.a[0] = m.rl(f(r, 0x58));
            } else {
                seq_end(m, r);
            }
        }
        t => panic!("sound command: bad target {:06x}", t),
    }
}

/// $FF4BFA: relative jump by the long at A0.
fn seq_jump(m: &mut Machine, r: &mut Regs) {
    r.d[6] = r.a[0];
    r.a[6] = SEQ_BASE;
    for k in 0..4 {
        let v = next(m, r);
        m.wb(SEQ_BASE + k, v);
    }
    r.d[6] = r.d[6].wrapping_add(m.rl(SEQ_BASE));
    r.a[0] = r.d[6];
}

/// $FF4C28: channel ended.
fn seq_end(m: &mut Machine, r: &mut Regs) {
    m.wb(f(r, 0), 0);
    let d3 = lo(r, 3);
    if !(6..8).contains(&d3) {
        bset(m, f(r, 0x22), 5);
        fm_release(m, r);
        key_off(m, r);
        sfx_channel_restore(m, r);
    }
    bset(m, FLAGS2A, 4);
    if !btst(m, FLAGS24, 6) {
        let bit = 1u8 << (lo(r, 3) & 7);
        let v = m.rb(0xFF7F4B) & !bit;
        m.wb(0xFF7F4B, v);
        if v == 0 {
            bset(m, 0xFF7F5D, 7);
        }
    }
    r.db(0, m.rb(0xFF7F5D));
    r.d[0] &= 0xC0;
    if r.d[0] != 0 {
        let v = (m.rb(0xFF7F5D) & 0x0F).wrapping_add(1);
        m.wb(0xFF7F5D, v);
        if v >= 0x10 {
            m.wb(0xFF7F5D, 0);
        }
        let d = lo(r, 0) | m.rb(0xFF7F5D);
        r.db(0, d);
        m.wb(0xA1201E, d);
    }
}

/// $FF4EB6: a sound effect on channel 4 or 5 ended: give the channel back to the music.
fn sfx_channel_restore(m: &mut Machine, r: &mut Regs) {
    let saved = r.a[1];
    if btst(m, FLAGS24, 7) {
        let d3 = lo(r, 3);
        let which = match d3 {
            4 if btst(m, FLAGS24, 0) => {
                bclr(m, FLAGS24, 0);
                m.wb(f(r, 1), 0);
                m.wb(0xFF7F62, 0);
                Some(())
            }
            5 if btst(m, FLAGS24, 1) => {
                bclr(m, FLAGS24, 1);
                m.wb(f(r, 1), 0);
                m.wb(0xFF7F63, 0);
                Some(())
            }
            _ => None,
        };
        if which.is_some() {
            r.db(0, m.rb(f(r, 0x23)));
            r.a[1] = if d3 == 4 { 0xFF7C00 } else { 0xFF7C80 };
            m.ww(f(r, 0x56), 0xFFFF);
            volume_apply(m, r);
            bset(m, FLAGS24, 5);
            if lo(r, 0) != m.rb(f(r, 0x23)) {
                r.db(0, m.rb(f(r, 0x23)));
                fm_patch(m, r);
            } else {
                // $FF5E2C
                if !btst(m, FLAGS24, 5) {
                    r.db(0, 0xC0);
                    m.wb(f(r, 0x17), 0xC0);
                    m.wb(f(r, 0x16), 0);
                } else {
                    let v = m.rb(f(r, 0x17));
                    r.db(0, v);
                }
                pan_merge(m, r, 0x3F);
            }
            bclr(m, FLAGS24, 5);
        }
    }
    r.db(0, m.rb(FLAGS24));
    r.d[0] &= 3;
    if r.d[0] == 0 {
        bclr(m, FLAGS24, 7);
        bset(m, 0xFF7F5D, 6);
    }
    r.a[1] = saved;
}

/// $FF45EA: PCM channel note: forwarded to the sub CPU.
fn pcm_note(m: &mut Machine, r: &mut Regs) {
    let d5 = lo(r, 5);
    if d5 == 0xE0 || d5 == 0xE2 {
        return;
    }
    let d5 = d5.wrapping_sub(0x60);
    r.db(5, d5);
    r.db(0, d5);
    if lo(r, 3) == 7 {
        let n = d5 << 3;
        r.db(5, n);
        let v = m.rb(0xFF7F49) | n;
        m.wb(0xFF7F49, v);
    } else {
        let v = m.rb(0xFF7F48) | d5;
        m.wb(0xFF7F48, v);
    }
    let v = m.rb(r.a[0]);
    m.wb(f(r, 0x1B), v);
    let v = next(m, r);
    m.wb(f(r, 0x1E), v);
    let v = next(m, r);
    m.wb(f(r, 0x1D), v);
    r.d[6] = 0;
    let v = next(m, r);
    r.db(6, v);
    r.d[5] = m.rb(f(r, 0x3E)) as u32;
    r.d[6] = (wd(r, 6) as u32) * (wd(r, 5) as u32);
    r.dw(6, wd(r, 6) >> 7);
    r.dw(6, wd(r, 6) >> 2);
    r.dw(5, wd(r, 6));
    if lo(r, 3) == 7 {
        let v = m.rb(0xFF7F4A) | lo(r, 5);
        m.wb(0xFF7F4A, v);
    } else {
        let d6 = lo(r, 6) & 7;
        r.db(6, d6);
        let v = m.rb(0xFF7F49) | d6;
        m.wb(0xFF7F49, v);
        let d5 = (lo(r, 5) << 2) & 0x60;
        r.db(5, d5);
        let v = m.rb(0xFF7F4A) | d5;
        m.wb(0xFF7F4A, v);
    }
}

/// $FF4D22: channels 6 and 7 (PCM on the sub CPU).
fn pcm_channels(m: &mut Machine, r: &mut Regs) {
    for a in [0xFF7F48, 0xFF7F49, 0xFF7F4A] {
        m.wb(a, 0);
    }
    r.db(3, 6);
    r.a[1] = 0xFF7D00;
    r.a[2] = YM;
    r.a[3] = YM;
    loop {
        'ch: {
            if m.rb(f(r, 0)) == 0 {
                break 'ch;
            }
            let step = m.rb(f(r, 4));
            r.db(6, step);
            let (v, carry) = m.rb(f(r, 5)).overflowing_add(step);
            m.wb(f(r, 5), v);
            if !carry {
                break 'ch;
            }
            r.a[0] = m.rl(f(r, 0x6C));
            let t = m.rb(f(r, 0x1E)).wrapping_sub(1);
            m.wb(f(r, 0x1E), t);
            if t != 0 {
                break 'ch;
            }
            loop {
                r.d[6] = 0;
                let e = next(m, r);
                r.db(6, e);
                r.db(5, e);
                if e < 0x60 {
                    continue;
                }
                if e >= 0xE0 {
                    bclr(m, FLAGS2A, 4);
                    seq_command(m, r);
                    if btst(m, FLAGS2A, 4) {
                        break;
                    }
                    continue;
                }
                pcm_note(m, r);
                break;
            }
            m.wl(f(r, 0x6C), r.a[0]);
        }
        r.a[1] = r.a[1].wrapping_add(0x80);
        r.db(3, lo(r, 3).wrapping_add(1));
        if lo(r, 3) >= 8 {
            break;
        }
    }
    if m.rb(0xFF7F48) != 0 || m.rb(0xFF7F49) != 0 || m.rb(0xFF7F4A) != 0 {
        let v = m.rb(0xFF7F48);
        m.wb(0xA1201A, v);
        let v = m.rb(0xFF7F49);
        m.wb(0xA1201B, v);
        let v = m.rb(0xFF7F4A);
        m.wb(0xA1201C, v);
        let v = m.rb(0xA1201D).wrapping_add(1);
        m.wb(0xA1201D, v);
    }
}

/// One FM channel's frame (the loops at $FF4130 and $FF4E42).
fn fm_channel_frame(m: &mut Machine, r: &mut Regs) {
    if m.rb(f(r, 0x32)) != 0 {
        pan_refresh(m, r);
        fm_release(m, r);
        m.wb(f(r, 0x32), 0);
    }
}

fn fm_channel_run(m: &mut Machine, r: &mut Regs) {
    let step = m.rb(f(r, 4));
    r.db(6, step);
    let (v, carry) = m.rb(f(r, 5)).overflowing_add(step);
    m.wb(f(r, 5), v);
    if carry {
        m.wb(f(r, 0x24), 1);
        r.a[0] = m.rl(f(r, 0x6C));
        channel_tick(m, r);
    } else {
        m.wb(f(r, 0x24), 0);
        r.a[0] = m.rl(f(r, 0x6C));
        channel_update(m, r);
    }
    m.wl(f(r, 0x6C), r.a[0]);
}

/// $FF4E08: sound effect channels 8 and 9 while they hold FM 4 and 5.
fn sfx_channels(m: &mut Machine, r: &mut Regs) {
    if !btst(m, FLAGS2A, 6) {
        let v = m.rb(FLAGS24) & 3;
        m.wb(FLAGS24, v);
        if v != 0 {
            bset(m, FLAGS24, 7);
            bset(m, FLAGS24, 6);
            r.a[1] = 0xFF7E00;
            r.a[2] = YM;
            r.a[3] = YM + 2;
            r.d[3] = 4;
            loop {
                let v = m.rb(0xFFFF_4000u32.wrapping_add(wd(r, 3) as u32));
                r.a[6] = 0xFFFF_4000;
                m.wb(CH_SLOT, v);
                fm_channel_frame(m, r);
                if m.rb(f(r, 0)) != 0 {
                    fm_channel_run(m, r);
                }
                r.a[1] = r.a[1].wrapping_add(0x80);
                r.db(3, lo(r, 3).wrapping_add(1));
                if lo(r, 3) >= 6 {
                    break;
                }
            }
        }
    }
    bclr(m, FLAGS24, 6);
}

/// $FF408A: one frame of the driver.
pub fn driver_frame(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("driver_frame", super::cycles::DRIVER_FRAME);
    driver_frame_own(m, r);
    m.main_leave("driver_frame", caller);
}

fn driver_frame_own(m: &mut Machine, r: &mut Regs) {
    if btst(m, 0xFF7F72, 7) || btst(m, BUSY2E, 0) || btst(m, BUSY2E, 1) {
        return;
    }
    bset(m, BUSY2E, 1);
    let saved = *r;
    r.a[5] = 0xA11100;
    let fade = m.rw(FADE5E);
    r.dw(3, fade & 0xFF00);
    let mut skip_music = true;
    if fade & 0xFF00 != 0 && (fade & 0xFF00) >= 0x1500 {
        let lowf = m.rw(FADE5E) & 0xFF;
        r.dw(3, lowf);
        if lowf != 0 && lowf >= 0x15 {
            bclr(m, FLAGS24, 3);
            skip_music = false;
        }
    }
    let mut run_sfx = true;
    if skip_music {
        if !btst(m, FLAGS24, 3) {
            bset(m, FLAGS24, 3);
            stop_music(m, r);
        }
    } else {
        if !btst(m, FLAGS2A, 6) {
            r.a[1] = CHANNELS;
            r.a[2] = YM;
            r.a[3] = YM;
            r.d[3] = 0;
            loop {
                r.a[6] = 0xFFFF_4000;
                let v = m.rb(0xFFFF_4000u32.wrapping_add(wd(r, 3) as u32));
                m.wb(CH_SLOT, v);
                if lo(r, 3) == 3 {
                    r.a[3] = r.a[3].wrapping_add(2);
                }
                fm_channel_frame(m, r);
                'one: {
                    if m.rb(f(r, 0)) == 0 {
                        break 'one;
                    }
                    let pace = m.rb(0xFF7F30);
                    r.db(0, pace);
                    if pace != 0 {
                        r.db(0, pace & 1);
                        r.db(6, lo(r, 3) & 1);
                        r.db(6, lo(r, 6) ^ lo(r, 0));
                        if lo(r, 6) == 0 {
                            break 'one;
                        }
                    }
                    fm_channel_run(m, r);
                }
                r.a[1] = r.a[1].wrapping_add(0x80);
                r.db(3, lo(r, 3).wrapping_add(1));
                if lo(r, 3) >= 6 {
                    break;
                }
            }
        }
        pcm_channels(m, r);
        if btst(m, FLAGS2A, 6) {
            bclr(m, FLAGS2A, 6);
            run_sfx = false;
        }
    }
    if run_sfx {
        sfx_channels(m, r);
        if m.rb(0xFF7F30) != 0 {
            let v = m.rb(0xFF7F30) - 1;
            m.wb(0xFF7F30, v);
        }
    }
    *r = saved;
    bclr(m, BUSY2E, 1);
}

/// $FF4F96: V-INT picks up the sound command from the sub CPU.
pub fn command_poll(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("command_poll", super::cycles::COMMAND_POLL);
    command_poll_own(m, r);
    m.main_leave("command_poll", caller);
}

fn command_poll_own(m: &mut Machine, r: &mut Regs) {
    let saved = *r;
    let seq = m.rb(0xA12025);
    r.db(1, seq);
    if seq != m.rb(0xFF7F26) {
        let v = m.rb(0xFF7F26).wrapping_add(1);
        m.wb(0xFF7F26, v);
        let v = m.rw(0xA12022);
        m.ww(FADE5E, v);
        let c = m.rb(0xA12024) as u32;
        r.d[0] = c;
        if c != 0 {
            queue_command(m, r);
        }
    }
    *r = saved;
}

/// Common part of $FF4FCA and $FF506E: priority check for effect commands, then queue.
fn queue_command(m: &mut Machine, r: &mut Regs) {
    let c = lo(r, 0);
    if c < 0xF1 {
        if c >= 0x7B {
            return;
        }
        if (0x32..0x3F).contains(&c) {
            r.dw(6, wd(r, 0) << 3);
            r.a[0] = SOUND_TABLE.wrapping_add(wd(r, 6) as i16 as u32).wrapping_add(3);
            let p = m.rb(r.a[0]);
            r.db(2, p);
            if p < m.rb(PRIORITY) {
                return;
            }
            m.wb(PRIORITY, p);
            r.d[2] = m.rb(QUEUE_IN) as u32;
            m.wb(PRIORITY_POS, lo(r, 2));
            queue_store(m, r);
            return;
        }
    }
    r.d[2] = m.rb(QUEUE_IN) as u32;
    queue_store(m, r);
}

/// $FF5024
fn queue_store(m: &mut Machine, r: &mut Regs) {
    r.a[0] = QUEUE + r.d[2];
    m.wb(r.a[0], lo(r, 0));
    let v = m.rb(QUEUE_IN).wrapping_add(1);
    m.wb(QUEUE_IN, v);
    if v == 0x20 {
        m.wb(QUEUE_IN, 0);
    }
}

/// $FF5182: driver commands $F1 and up run at once, through the table at $FF51A8.
fn immediate_command(m: &mut Machine, r: &mut Regs) {
    r.d[6] = lo(r, 0).wrapping_sub(0xF1) as u32;
    r.db(6, lo(r, 6) << 2);
    let target = m.rl(0xFF51A8 + wd(r, 6) as u32) & 0xFF_FFFF;
    r.a[6] = target;
    match target {
        0xFF52AC => driver_reset(m, r),
        0xFF51E4 => stop_all(m, r),
        0xFF52F0 => {
            bset(m, FLAGS2A, 3);
        }
        0xFF52FA => {
            bclr(m, FLAGS2A, 3);
        }
        0xFF5304 => {}
        t => panic!("sound command table: bad target {:06x}", t),
    }
}

/// $FF5058: sound command D0: driver commands run now, sounds are queued for V-INT.
pub fn sound_command(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("sound_command", super::cycles::SOUND_COMMAND);
    sound_command_own(m, r);
    m.main_leave("sound_command", caller);
}

fn sound_command_own(m: &mut Machine, r: &mut Regs) {
    bset(m, BUSY2E, 0);
    r.d[0] &= 0xFF;
    if r.d[0] != 0 {
        let saved = *r;
        if lo(r, 0) >= 0xF1 {
            immediate_command(m, r);
            let d0 = r.d[0];
            *r = saved;
            r.d[0] = d0;
            bclr(m, BUSY2E, 0);
            return;
        }
        queue_command(m, r);
        let d0 = r.d[0];
        *r = saved;
        r.d[0] = d0;
        if btst(m, FLAGS2A, 2) {
            return;
        }
    }
    bclr(m, BUSY2E, 0);
}

/// $FF51E4: stop everything.
pub fn stop_all(m: &mut Machine, r: &mut Regs) {
    m.audio.pce_song = None;
    fm_mute_active(m, r);
    r.d[5] = 0;
    r.dw(6, 9);
    m.wb(0xFF7F2F, 0);
    r.a[1] = CHANNELS;
    loop {
        m.wb(f(r, 0), 0);
        m.wb(f(r, 1), 0);
        r.a[1] = r.a[1].wrapping_add(0x80);
        if !r.dbf(6) {
            break;
        }
    }
    release_flags(m, r);
}

fn release_flags(m: &mut Machine, r: &mut Regs) {
    r.a[1] = CHANNELS;
    r.dw(6, 5);
    loop {
        m.wb(f(r, 0x32), 1);
        r.a[1] = r.a[1].wrapping_add(0x80);
        if !r.dbf(6) {
            break;
        }
    }
    m.wb(0xFF7F28, 0);
    m.wb(0xFF7F30, lo(r, 5));
}

/// $FF523A: stop the music channels only.
pub fn stop_music(m: &mut Machine, r: &mut Regs) {
    m.audio.pce_song = None;
    fm_mute_active(m, r);
    r.d[5] = 0;
    r.dw(6, 5);
    m.wb(0xFF7F2F, 0);
    r.a[1] = CHANNELS;
    loop {
        m.wb(f(r, 0), 0);
        m.wb(f(r, 1), 0);
        r.a[1] = r.a[1].wrapping_add(0x80);
        if !r.dbf(6) {
            break;
        }
    }
    release_flags(m, r);
    r.a[1] = 0xFF7D00;
    m.wb(f(r, 0), 0);
    m.wb(f(r, 1), 0);
    r.a[1] = r.a[1].wrapping_add(0x80);
    m.wb(f(r, 0), 0);
    m.wb(f(r, 1), 0);
}

/// $FF52AC: reset the driver (command $F1).
pub fn driver_reset(m: &mut Machine, r: &mut Regs) {
    m.audio.pce_song = None;
    r.a[5] = 0xA11100;
    r.a[0] = CHANNELS;
    r.d[0] = 0;
    m.wb(0xFF7F26, 0);
    m.wb(0xA1201D, 0);
    r.dw(1, 0x573);
    loop {
        m.wb(CHANNELS + wd(r, 1) as u32, 0);
        if !r.dbf(1) {
            break;
        }
    }
    psg_silence(m, r);
    fm_release_all(m, r);
    r.a[2] = YM;
    r.a[5] = 0xA11100;
    dac_off(m, r);
}

/// $FF55FE: copy (a slice of) the FM sample D1 from Word RAM to $FF8000, $54 longs per call.
pub fn sample_copy(m: &mut Machine, r: &mut Regs) {
    let saved = *r;
    if !btst(m, 0xFF7F72, 7) {
        bset(m, 0xFF7F72, 7);
        r.a[5] = 0x202846;
        r.dw(1, wd(r, 1) << 2);
        r.a[5] = r.a[5].wrapping_add(wd(r, 1) as i16 as u32);
        r.a[5] = m.rl(r.a[5]).wrapping_add(0x202846);
        r.db(7, lo(r, 0).wrapping_sub(0x3F) << 1);
        r.a[6] = 0xFFFF_5586u32.wrapping_add(r.d[7]);
        let v = m.rw(r.a[6]);
        m.ww(0xFF7F6E, v);
        r.a[6] = 0xFF8000;
        r.dw(7, 0x53);
        r.d[1] = 0;
    } else {
        r.a[5] = m.rl(0xFF7F64);
        r.a[6] = m.rl(0xFF7F68);
        r.dw(1, m.rw(0xFF7F6C));
        r.dw(7, 0x53);
    }
    loop {
        let v = m.rl(r.a[5]);
        m.wl(r.a[6], v);
        r.a[5] = r.a[5].wrapping_add(4);
        r.a[6] = r.a[6].wrapping_add(4);
        r.dw(1, wd(r, 1).wrapping_add(4));
        if wd(r, 1) >= m.rw(0xFF7F6E) {
            m.wl(0xFF7F64, 0);
            m.wl(0xFF7F68, 0);
            m.ww(0xFF7F6C, 0);
            bclr(m, 0xFF7F72, 7);
            *r = saved;
            r.d[0] = saved.d[0];
            return;
        }
        if !r.dbf(7) {
            break;
        }
    }
    m.wl(0xFF7F64, r.a[5]);
    m.wl(0xFF7F68, r.a[6]);
    m.ww(0xFF7F6C, wd(r, 1));
    *r = saved;
}

/// $FF5306: start sound D0: set up channels from the table at $FF6142.
fn sound_start(m: &mut Machine, r: &mut Regs) {
    m.wb(0xFF7F4B, 0);
    bclr(m, FLAGS24, 3);
    r.dw(6, wd(r, 0) << 3);
    r.a[0] = SOUND_TABLE.wrapping_add(wd(r, 6) as i16 as u32);
    let b = m.rb(r.a[0]) & 0x0F;
    r.db(5, b);
    if b != 0 {
        bclr(m, FLAGS2A, 5);
        m.wb(0xFF7F30, 2);
    } else {
        bset(m, FLAGS2A, 5);
        m.wb(0xFF7F30, 0);
    }
    if !btst(m, FLAGS2A, 5) {
        let (d0, a0) = (r.d[0], r.a[0]);
        stop_all(m, r);
        r.d[0] = d0;
        r.a[0] = a0;
    }
    bclr(m, FLAGS2A, 6);
    let v = next(m, r);
    r.db(4, (v & 0x80) ^ 0x80);
    r.d[1] = next(m, r) as u32;
    if !btst(m, FLAGS2A, 5) && lo(r, 1) >= 6 {
        bset(m, FLAGS2A, 6);
    } else {
        bclr(m, FLAGS2A, 6);
    }
    r.a[1] = CHANNELS;
    r.d[3] = next(m, r) as u32;
    r.d[6] = r.d[3];
    r.dw(6, wd(r, 6).wrapping_add(wd(r, 6)));
    let off = m.rw(0xFF53A8 + wd(r, 6) as u32);
    r.dw(6, off);
    r.a[1] = r.a[1].wrapping_add(r.d[6]);
    if lo(r, 0) < 0x32 {
        let v = next(m, r);
        r.db(6, v);
        if lo(r, 0) != m.rb(0xFF7F63) {
            if lo(r, 0) == m.rb(0xFF7F62) {
                r.a[1] = r.a[1].wrapping_sub(0x80);
                r.db(3, lo(r, 3).wrapping_sub(1));
            } else if v > m.rb(f(r, 1)) {
                m.wb(0xFF7F63, lo(r, 0));
            } else {
                r.a[1] = r.a[1].wrapping_sub(0x80);
                if v < m.rb(f(r, 1)) {
                    return;
                }
                m.wb(0xFF7F62, lo(r, 0));
                r.db(3, lo(r, 3).wrapping_sub(1));
            }
        }
    } else {
        r.a[0] = r.a[0].wrapping_add(1);
    }
    if !btst(m, FLAGS2A, 5) {
        m.wb(FLAGS24, 0);
        r.db(5, lo(r, 1));
        r.d[1] = m.rl(r.a[0]);
        r.a[0] = r.a[0].wrapping_add(4);
        bclr(m, 0xFF7F72, 7);
        sample_copy(m, r);
        r.db(1, lo(r, 5));
        r.a[4] = 0xFF8000;
    } else {
        let v = m.rb(FLAGS24) & 3;
        m.wb(FLAGS24, v);
        m.wb(0xFF7F61, lo(r, 6));
        r.db(5, lo(r, 1));
        r.d[1] = m.rl(r.a[0]);
        r.a[0] = r.a[0].wrapping_add(4);
        r.dw(1, wd(r, 1) << 2);
        r.a[4] = 0xFF9000u32.wrapping_add(r.d[1]);
        r.a[4] = m.rl(r.a[4]).wrapping_add(0xFF9000);
        r.db(1, lo(r, 5));
    }
    r.a[6] = SEQ_BASE;
    m.wl(SEQ_BASE, r.a[4]);
    loop {
        if btst(m, FLAGS2A, 5) && lo(r, 3) >= 8 {
            if lo(r, 3) == 8 {
                bset(m, FLAGS24, 0);
            } else {
                bset(m, FLAGS24, 1);
            }
        }
        r.a[6] = SEQ_BASE;
        r.d[6] = m.rl(r.a[4]);
        r.a[4] = r.a[4].wrapping_add(4);
        r.d[6] = r.d[6].wrapping_add(m.rl(SEQ_BASE));
        for o in [0x6C, 0x64, 0x68, 0x5C] {
            m.wl(f(r, o), r.d[6]);
        }
        m.wb(f(r, 4), 0xFF);
        m.wb(f(r, 0x1E), 1);
        m.wb(f(r, 5), 1);
        m.wb(f(r, 0x3E), 0x7F);
        m.wb(f(r, 0x12), 0x7F);
        m.wb(f(r, 0x23), 0xFF);
        m.wb(f(r, 0x22), 0);
        if btst(m, FLAGS2A, 5) {
            bset(m, f(r, 0x22), 0);
            let v = m.rb(0xFF7F61);
            m.wb(f(r, 1), v);
        } else {
            let bit = 1u8 << (lo(r, 3) & 7);
            let v = m.rb(0xFF7F4B) | bit;
            m.wb(0xFF7F4B, v);
        }
        r.d[6] = 0;
        for o in [0x21, 0x20, 0x13, 0x15] {
            m.wb(f(r, o), 0);
        }
        for o in [0x30, 0x2C, 0x10, 0x6, 0x2] {
            m.ww(f(r, o), 0);
        }
        for o in [0x1A, 0x34, 0x38, 0x52] {
            m.wl(f(r, o), 0);
        }
        m.ww(f(r, 0x4A), 0);
        m.wl(f(r, 0x70), 0);
        m.wb(f(r, 0), lo(r, 0));
        if !(6..8).contains(&lo(r, 3)) {
            m.wb(f(r, 0x32), 1);
        }
        r.a[1] = r.a[1].wrapping_add(0x80);
        r.db(3, lo(r, 3).wrapping_add(1));
        if !r.dbf(1) {
            break;
        }
    }
    // not a read of the game's, which would take time
    if m.main_ram[FLAGS2A as usize & 0xFFFF] & 0x20 == 0 {
        m.song_started(lo(r, 0));
    }
}

/// $FF5106: V-INT starts the next queued sound.
pub fn queue_service(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("queue_service", super::cycles::QUEUE_SERVICE);
    queue_service_own(m, r);
    m.main_leave("queue_service", caller);
}

fn queue_service_own(m: &mut Machine, r: &mut Regs) {
    bset(m, BUSY2E, 0);
    let saved = *r;
    if btst(m, 0xFF7F72, 7) {
        sample_copy(m, r);
    }
    let out = m.rb(QUEUE_OUT);
    r.db(6, out);
    if out != m.rb(QUEUE_IN) {
        if out == m.rb(PRIORITY_POS) {
            m.wb(PRIORITY, 0);
        }
        r.d[0] = 0;
        r.a[6] = QUEUE + m.rb(QUEUE_OUT) as u32;
        r.d[0] = m.rb(r.a[6]) as u32;
        let n = m.rb(QUEUE_OUT).wrapping_add(1);
        m.wb(QUEUE_OUT, n);
        let mut go = true;
        if n == 0x20 {
            m.wb(QUEUE_OUT, 0);
            r.dw(0, wd(r, 0) & 0xFF);
            if wd(r, 0) == 0 {
                go = false;
            }
        }
        if go {
            if wd(r, 0) >= 0xF1 {
                immediate_command(m, r);
            } else {
                sound_start(m, r);
            }
        }
    }
    let d0 = r.d[0];
    *r = saved;
    r.d[0] = d0;
    bclr(m, BUSY2E, 0);
}

/// $FF56AE: fetch the sound data from Word RAM: patches to Z80 RAM, the table to $FF9000.
pub fn load_sound_data(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("load_sound_data", super::cycles::LOAD_SOUND_DATA);
    load_sound_data_own(m, r);
    m.main_leave("load_sound_data", caller);
}

fn load_sound_data_own(m: &mut Machine, r: &mut Regs) {
    let saved = *r;
    r.a[5] = 0x200000;
    r.a[6] = 0xA00000;
    r.dw(7, 0x1DFF);
    loop {
        // the double read guards against a bus race on the original
        let v = loop {
            let a = m.rb(r.a[5]);
            if a == m.rb(r.a[5]) {
                break a;
            }
        };
        r.a[5] = (r.a[5] & 0xFFFF_0000) | ((r.a[5] as u16).wrapping_add(1) as u32);
        m.wb(r.a[6], v);
        r.a[6] = r.a[6].wrapping_add(1);
        if !r.dbf(7) {
            break;
        }
    }
    m.main_delay(420);
    r.a[5] = 0x201E00;
    r.a[6] = 0xFF9000;
    r.dw(7, 0x0A45);
    loop {
        let v = m.rb(r.a[5]);
        // a mismatch would jump back into the first loop on the original; Word RAM reads are stable
        let _ = m.rb(r.a[5]);
        r.a[5] = (r.a[5] & 0xFFFF_0000) | ((r.a[5] as u16).wrapping_add(1) as u32);
        m.wb(r.a[6], v);
        r.a[6] = r.a[6].wrapping_add(1);
        if !r.dbf(7) {
            break;
        }
    }
    m.main_delay(420);
    *r = saved;
}

pub const TABLE: &[Native] = &[
    Native { pc: 0xFF408A, name: "driver_frame", f: driver_frame, flags: 0, blocking: false },
    Native { pc: 0xFF4F96, name: "command_poll", f: command_poll, flags: 0, blocking: false },
    Native { pc: 0xFF5058, name: "sound_command", f: sound_command, flags: 0, blocking: false },
    Native { pc: 0xFF5106, name: "queue_service", f: queue_service, flags: 0, blocking: false },
    Native { pc: 0xFF56AE, name: "load_sound_data", f: load_sound_data, flags: 0, blocking: false },
];
