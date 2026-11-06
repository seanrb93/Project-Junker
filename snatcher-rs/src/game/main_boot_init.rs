//! Main CPU start-up.

use super::{bset, btst, B};
use crate::cpu::Regs;
use crate::hw::Machine;

const VDP_CTRL: u32 = 0xC00004;
const VINT_VECTOR: u32 = 0xFFFF_06C8;

/// $FF0584..$FF0692: the main program's start-up, also rerun from V-INT when the sub CPU restarts
/// ($A1202F = 6). On that path $A1201F is $FF, which marks the overlay as present and sends the caller back
/// into V-INT at $FF09B8; on a cold start the original then idles at $FF0696 for ever.
pub fn ip_init(m: &mut Machine, r: &mut Regs) {
    m.main_int_mask = 7;
    m.ww(VDP_CTRL, 0x8104);
    m.ww(0xA11100, 0x0100);
    while btst(m, 0xA11100, 0) {}
    m.ww(0x236440, 0);
    r.a[0] = 0xFFFF_7F00;
    r.dw(0, 0x1F);
    loop {
        m.wl(r.a[0], 0);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(0) {
            break;
        }
    }
    r.db(0, 0xF1);
    super::call_main(m, r, 0xFF5058);
    r.a[0] = 0x236400;
    r.dw(0, 0xD);
    loop {
        m.wl(r.a[0], 0);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(0) {
            break;
        }
    }
    r.a[1] = VINT_VECTOR;
    m.wl(0xFFFFFD08, r.a[1]); // BIOS $368: set the V-INT routine
    m.ww(0xA12006, 0x08E2);
    r.a[0] = 0xA12003;
    while btst(m, 0xA12003, 2) {}
    loop {
        bset(m, 0xA12003, 1);
        if btst(m, 0xA12003, 1) {
            break;
        }
    }
    let d1 = m.rb(0xA1201F);
    r.db(1, d1);
    if d1 != 0xFF {
        r.d[1] = 0;
    }
    r.a[0] = 0xA12010;
    r.d[0] = 7;
    loop {
        m.ww(r.a[0], 0);
        r.a[0] = r.a[0].wrapping_add(2);
        if !r.dbf(0) {
            break;
        }
    }
    m.wb(0xA1201F, r.d[1] as u8);
    r.a[0] = 0xA1200F;
    while !btst(m, 0xA1200F, 0) {}
    bset(m, 0xA1200E, 0);
    super::main_cpu::clear_sys_vars(m, r);
    super::main_cpu::clear_overlay_vars(m, r);
    m.ww(0xFFE030, 0);
    if m.rb(0xA1201F) == 0xFF {
        m.ww(0xFFE044, 1);
        m.ww(0xFFE02A, 1);
    }
    super::main_cpu::clear_palette_buffers(m, r);
    super::main_cpu::clear_sprite_buffer(m, r);
    m.ww(0xFFE058, 0);
    m.ww(0xFFFF_7010, 0);
    m.wl(0xFFE0EC, 0xFFFF_BC00);
    m.ww(0xA1200E, 0);
    super::main_cpu::vdp_init(m, r);
    super::main_cpu::pads_detect(m, r);
    let v = m.rw(0xFFEF02) | 0x24;
    r.dw(0, v);
    m.ww(0xFFEF02, v);
    m.ww(VDP_CTRL, v);
    m.set_main_mask(0);
}
