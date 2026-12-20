//! Main CPU: frame states ($FFE022) and the Sega/Konami boot screens ($FFE04A sub-states).

use super::main_cpu::pads_detect;
use super::main_video::{decompress_to_vram, palette_select, screen_setup_a, screen_setup_boot, transfer_ram, white_palette};
use super::{bset, btst, call_main, mi_w, Native, B};
use crate::cpu::Regs;
use crate::hw::Machine;

const VDP_CTRL: u32 = 0xC00004;
const VDP_DATA: u32 = 0xC00000;
const MODE1: u32 = 0xFFEF00;
const SOUND_COMMAND: u32 = 0xFF5058;
const OVERLAY_INIT: u32 = 0xFFFFE100;
const OVERLAY_FRAME: u32 = 0xFFFFE106;
const FRAME_STATE: u32 = 0xFFE022;
const STATE_DONE: u32 = 0xFFE026;
const SUBSTATE: u32 = 0xFFE04A;
const TIMER_A: u32 = 0xFFE04C;
const TIMER_B: u32 = 0xFFE04E;
const DIRTY: u32 = 0xFFE0E0;
const HSCROLL: u32 = 0xFFE700;
const VSCROLL: u32 = 0xFFEB00;
const PALETTE: u32 = 0xFFFF_EB80;
const SPRITES: u32 = 0xFFFF_ED00;
/// Boot palettes in the IP ($FF1ABE, 32 bytes per line).
const BOOT_PALETTES: u32 = 0xFFFF_1ABE;
const DECOMP_BUFFER: u32 = 0xFFFF_C000;

fn add_w(m: &mut Machine, a: u32, n: u16) -> u16 {
    let v = m.rw(a).wrapping_add(n);
    m.ww(a, v);
    v
}

fn next_frame_state(m: &mut Machine, r: &mut Regs) {
    let v = m.rw(FRAME_STATE).wrapping_add(1);
    r.dw(7, v);
    m.ww(FRAME_STATE, v);
}

/// $FF09F0: run the handler for the current frame state.
pub fn frame_state_dispatch(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("frame_state_dispatch", super::cycles::FRAME_STATE_DISPATCH);
    frame_state_dispatch_own(m, r);
    m.main_leave("frame_state_dispatch", caller);
}

fn frame_state_dispatch_own(m: &mut Machine, r: &mut Regs) {
    let d0 = m.rw(FRAME_STATE) << 2;
    r.dw(0, d0);
    r.a[0] = m.rl(0xFF09FC + d0 as u32);
    call_main(m, r, r.a[0] & 0xFF_FFFF);
}

/// $FF0A0C: state 0, Sega screen.
pub fn state0_sega(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("state0_sega", super::cycles::STATE0_SEGA);
    state0_sega_own(m, r);
    m.main_leave("state0_sega", caller);
}

fn state0_sega_own(m: &mut Machine, r: &mut Regs) {
    let v = m.rw(MODE1) & 0xFFEF;
    r.dw(7, v);
    m.ww(VDP_CTRL, v);
    sega_dispatch(m, r);
    if m.rw(STATE_DONE) != 0 {
        m.ww(STATE_DONE, 0);
        next_frame_state(m, r);
    }
}

/// $FF0A36: state 1, Konami screen. Falls through to the pad detection when it ends.
pub fn state1_konami(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("state1_konami", super::cycles::STATE1_KONAMI);
    state1_konami_own(m, r);
    m.main_leave("state1_konami", caller);
}

fn state1_konami_own(m: &mut Machine, r: &mut Regs) {
    konami_dispatch(m, r);
    if m.rw(STATE_DONE) != 0 {
        m.ww(0xFFE048, 1);
        m.ww(STATE_DONE, 0);
        next_frame_state(m, r);
        m.ww(SUBSTATE, 0);
        pads_detect(m, r);
    }
}

/// $FF0A80: state 2, wait for the sub CPU's overlay, then enter the game.
pub fn state2_enter_game(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("state2_enter_game", super::cycles::STATE2_ENTER_GAME);
    state2_enter_game_own(m, r);
    m.main_leave("state2_enter_game", caller);
}

fn state2_enter_game_own(m: &mut Machine, r: &mut Regs) {
    if m.rw(0xFFE02A) == 0 {
        return;
    }
    call_main(m, r, OVERLAY_INIT);
    let v = m.rw(MODE1) & 0xFFEF;
    r.dw(7, v);
    m.ww(VDP_CTRL, v);
    r.dw(0, 0x11F);
    r.d[1] = 0;
    r.a[1] = 0xFFFF_E700;
    loop {
        m.wl(r.a[1], 0);
        r.a[1] = r.a[1].wrapping_add(4);
        if !r.dbf(0) {
            break;
        }
    }
    pads_detect(m, r);
    if m.rb(0xA12013) == 1 {
        m.wb(0xA1000B, 0xB0);
    }
    next_frame_state(m, r);
    white_palette(m, r);
}

/// $FF0ACC: state 3, in game.
pub fn state3_game(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("state3_game", super::cycles::STATE3_GAME);
    state3_game_own(m, r);
    m.main_leave("state3_game", caller);
}

fn state3_game_own(m: &mut Machine, r: &mut Regs) {
    super::main_game::effects_frame(m, r);
    call_main(m, r, OVERLAY_FRAME);
}

/// $FF2B66: Sega screen sub-states.
pub fn sega_dispatch(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("sega_dispatch", super::cycles::SEGA_DISPATCH);
    sega_dispatch_own(m, r);
    m.main_leave("sega_dispatch", caller);
}

fn sega_dispatch_own(m: &mut Machine, r: &mut Regs) {
    let d0 = m.rw(SUBSTATE) << 2;
    r.dw(0, d0);
    r.a[0] = m.rl(0xFF2B72 + d0 as u32);
    call_main(m, r, r.a[0] & 0xFF_FFFF);
}

/// $FF2BBC
pub fn substate_next(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("substate_next", super::cycles::SUBSTATE_NEXT);
    substate_next_own(m, r);
    m.main_leave("substate_next", caller);
}

fn substate_next_own(m: &mut Machine, _r: &mut Regs) {
    add_w(m, SUBSTATE, 1);
}

/// $FF2B8E
pub fn sega_setup(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("sega_setup", super::cycles::SEGA_SETUP);
    sega_setup_own(m, r);
    m.main_leave("sega_setup", caller);
}

fn sega_setup_own(m: &mut Machine, r: &mut Regs) {
    let v = m.rw(0xFFEF06) & 0xFFF8;
    m.ww(0xFFEF06, v);
    m.ww(VDP_CTRL, v);
    m.ww(VDP_CTRL, 0x8700);
    m.wl(HSCROLL, 0);
    m.wl(VSCROLL, 0);
    r.db(0, 0xF2);
    call_main(m, r, SOUND_COMMAND);
    screen_setup_boot(m, r);
    add_w(m, SUBSTATE, 1);
}

/// $FF2BC2
pub fn sega_load(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("sega_load", super::cycles::SEGA_LOAD);
    sega_load_own(m, r);
    m.main_leave("sega_load", caller);
}

fn sega_load_own(m: &mut Machine, r: &mut Regs) {
    r.a[4] = 0;
    r.a[5] = 0xFF_1B9E;
    r.a[6] = DECOMP_BUFFER;
    decompress_to_vram(m, r);
    add_w(m, SUBSTATE, 1);
}

/// $FF2BD4
pub fn sega_done(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("sega_done", super::cycles::SEGA_DONE);
    sega_done_own(m, r);
    m.main_leave("sega_done", caller);
}

fn sega_done_own(m: &mut Machine, _r: &mut Regs) {
    m.ww(STATE_DONE, 1);
    m.ww(SUBSTATE, 0);
    m.ww(TIMER_A, 0);
}

/// $FF2BE4: Konami screen. From sub-state 2 on, START (bit 7 of the newly-pressed byte) skips it.
pub fn konami_dispatch(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("konami_dispatch", super::cycles::KONAMI_DISPATCH);
    konami_dispatch_own(m, r);
    m.main_leave("konami_dispatch", caller);
}

fn konami_dispatch_own(m: &mut Machine, r: &mut Regs) {
    // `blt`: a true signed compare
    if (m.rw(SUBSTATE) as i16) >= 2 && btst(m, 0xA12011, 7) {
        r.db(0, 0xF2);
        call_main(m, r, SOUND_COMMAND);
        m.wl(HSCROLL, 0);
        m.wl(VSCROLL, 0);
        screen_setup_a(m, r);
        m.ww(STATE_DONE, 1);
        return;
    }
    let d0 = (m.rw(SUBSTATE) & 0xFF) << 2;
    r.dw(0, d0);
    r.a[0] = m.rl(0xFF2C22 + d0 as u32);
    call_main(m, r, r.a[0] & 0xFF_FFFF);
}

/// $FF2D76: Konami logo palette, sprite positions.
fn konami_palette(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0x0404_0405;
    palette_select(m, r);
    r.a[0] = 0xFFFF_EBE4;
    m.wl(r.a[0], 0);
    m.wl(r.a[0] + 4, 0x0020_0040);
    m.wl(r.a[0] + 8, 0x0060_0080);
    r.a[0] += 12;
    m.ww(r.a[0], 0xA0);
}

/// $FF2C52: license text. The text is only drawn on a cold start: a signature at $FFEF10 marks a warm one.
pub fn konami_text(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("konami_text", super::cycles::KONAMI_TEXT);
    konami_text_own(m, r);
    m.main_leave("konami_text", caller);
}

fn konami_text_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0xFFEF10;
    r.a[1] = 0xFF_3084;
    r.d[0] = 3;
    loop {
        let (x, y) = (m.rl(r.a[1]), m.rl(r.a[0]));
        r.a[1] += 4;
        r.a[0] += 4;
        if x != y {
            break;
        }
        if !r.dbf(0) {
            m.ww(SUBSTATE, 2);
            konami_palette(m, r);
            return;
        }
    }
    r.a[0] = 0xFFEF10;
    r.a[1] = 0xFF_3084;
    for _ in 0..4 {
        let v = m.rl(r.a[1]);
        m.wl(r.a[0], v);
        r.a[1] += 4;
        r.a[0] += 4;
    }
    r.a[4] = 0x2000;
    r.a[5] = 0xFF_286E;
    r.a[6] = DECOMP_BUFFER;
    decompress_to_vram(m, r);
    r.d[0] = 0x0606_0606;
    palette_select(m, r);
    r.a[0] = 0xFFFF_BC00;
    r.a[1] = 0xFFFF_3094;
    r.dw(0, 0x6A);
    loop {
        let b = m.rb(r.a[1]);
        r.a[1] = r.a[1].wrapping_add(1);
        r.db(1, b);
        let w = (r.d[1] as u16 & 0xFF) | 0x100;
        r.dw(1, w);
        m.ww(r.a[0], w);
        r.a[0] = r.a[0].wrapping_add(2);
        if !r.dbf(0) {
            break;
        }
    }
    r.d[6] = 2;
    for (len, src, dst) in [
        (0x16u16, 0xFFFF_BC00u32, 0xE294u32),
        (0x04, 0xFFFF_BC18, 0xE39C),
        (0x3C, 0xFFFF_BC1C, 0xE482),
        (0x3A, 0xFFFF_BC58, 0xE704),
        (0x16, 0xFFFF_BC94, 0xEA94),
        (0x2A, 0xFFFF_BCAC, 0xEB8C),
    ] {
        r.dw(7, len);
        r.a[5] = src;
        r.a[6] = dst;
        super::main_cpu::queue_transfer(m, r);
    }
    while !btst(m, 0xC00005, 3) {}
    r.d[7] = 0x0F;
    r.a[5] = VDP_CTRL;
    transfer_ram(m, r);
    add_w(m, SUBSTATE, 1);
}

/// $FF2D50: hold the license text for 3 seconds, until the sub CPU is ready too.
pub fn konami_text_wait(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("konami_text_wait", super::cycles::KONAMI_TEXT_WAIT);
    konami_text_wait_own(m, r);
    m.main_leave("konami_text_wait", caller);
}

fn konami_text_wait_own(m: &mut Machine, r: &mut Regs) {
    let t = add_w(m, TIMER_A, 1);
    if mi_w(t, 0xB4) {
        return;
    }
    if !btst(m, 0xA1200F, 2) || m.rw(0xFFE044) == 0 || m.rw(0xFFE02A) == 0 {
        return;
    }
    add_w(m, SUBSTATE, 1);
    konami_palette(m, r);
}

/// $FF2D98
pub fn konami_logo_load1(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("konami_logo_load1", super::cycles::KONAMI_LOGO_LOAD1);
    konami_logo_load1_own(m, r);
    m.main_leave("konami_logo_load1", caller);
}

fn konami_logo_load1_own(m: &mut Machine, r: &mut Regs) {
    super::main_cpu::display_off(m, r);
    r.a[4] = 0xC000;
    r.a[5] = 0xFF_25C8;
    r.a[6] = DECOMP_BUFFER;
    decompress_to_vram(m, r);
    m.ww(TIMER_A, 2);
    add_w(m, SUBSTATE, 1);
}

/// $FF2DBA
pub fn konami_logo_load2(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("konami_logo_load2", super::cycles::KONAMI_LOGO_LOAD2);
    konami_logo_load2_own(m, r);
    m.main_leave("konami_logo_load2", caller);
}

fn konami_logo_load2_own(m: &mut Machine, r: &mut Regs) {
    if add_w(m, TIMER_A, 0xFFFF) != 0 {
        return;
    }
    r.a[4] = 0xE000;
    r.a[5] = 0xFF_24B4;
    r.a[6] = DECOMP_BUFFER;
    decompress_to_vram(m, r);
    r.a[5] = VDP_DATA;
    m.wl(VDP_CTRL, 0x6140_0003);
    r.d[2] = 0x5FF;
    loop {
        m.ww(VDP_DATA, 0x6001);
        if !r.dbf(2) {
            break;
        }
    }
    m.wl(VDP_CTRL, 0x60C0_0003);
    r.d[2] = 0x1F;
    loop {
        m.ww(VDP_DATA, 0x6002);
        if !r.dbf(2) {
            break;
        }
    }
    m.wl(VDP_CTRL, 0x6140_0003);
    r.d[2] = 0x1F;
    loop {
        m.ww(VDP_DATA, 0x6003);
        if !r.dbf(2) {
            break;
        }
    }
    m.wl(VDP_CTRL, 0x6080_0003);
    m.ww(VDP_DATA, 0x6002);
    m.wl(VDP_CTRL, 0x6100_0003);
    m.ww(VDP_DATA, 0x6003);
    super::main_cpu::display_on(m, r);
    r.a[1] = SPRITES;
    m.wl(SPRITES, 0x0088_0500);
    m.wl(SPRITES + 4, 0xE004_0080);
    add_w(m, SUBSTATE, 1);
}

/// $FF2E46: sweep sprite and scroll sideways. $FFE030 selects the faster speed.
pub fn konami_sweep(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("konami_sweep", super::cycles::KONAMI_SWEEP);
    konami_sweep_own(m, r);
    m.main_leave("konami_sweep", caller);
}

fn konami_sweep_own(m: &mut Machine, r: &mut Regs) {
    r.a[1] = SPRITES;
    let b = m.rb(0xFFE021);
    r.db(0, b);
    let i = ((r.d[0] as u16) >> 1) & 3;
    r.dw(0, i);
    let v = m.rb(0xFF2E92 + i as u32);
    m.wb(SPRITES + 5, v);
    r.d[0] = if m.rw(0xFFE030) != 0 { 8 } else { 6 };
    add_w(m, SPRITES + 6, r.d[0] as u16);
    let d = r.d[0] as u16;
    let v = d.wrapping_add(m.rw(HSCROLL)) & 0x1FF;
    r.dw(0, v);
    m.ww(HSCROLL, v);
    if v >= 0x100 {
        m.ww(HSCROLL, 0x100);
        m.ww(TIMER_A, 0x10);
        m.ww(TIMER_B, 5);
        add_w(m, SUBSTATE, 1);
    }
}

/// $FF2E96: fade by stepping colour entries every 8 frames.
pub fn konami_fade1(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("konami_fade1", super::cycles::KONAMI_FADE1);
    konami_fade1_own(m, r);
    m.main_leave("konami_fade1", caller);
}

fn konami_fade1_own(m: &mut Machine, r: &mut Regs) {
    let d0 = m.rw(TIMER_A);
    r.dw(0, d0);
    if (add_w(m, TIMER_A, 0xFFFF) as i16) < 0 {
        add_w(m, SUBSTATE, 1);
        return;
    }
    let d0 = d0 & 7;
    r.dw(0, d0);
    if d0 != 0 {
        return;
    }
    r.dw(3, m.rw(TIMER_B));
    r.a[0] = 0xFFFF_EBF2;
    loop {
        r.a[0] = r.a[0].wrapping_sub(2);
        add_w(m, r.a[0], 0x20);
        if !r.dbf(3) {
            break;
        }
    }
    add_w(m, TIMER_B, 1);
    bset(m, DIRTY, 0);
}

/// $FF2EC2: scroll up until $318, then load the logo colours and start the jingle.
pub fn konami_scroll(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("konami_scroll", super::cycles::KONAMI_SCROLL);
    konami_scroll_own(m, r);
    m.main_leave("konami_scroll", caller);
}

fn konami_scroll_own(m: &mut Machine, r: &mut Regs) {
    r.d[1] = if m.rw(0xFFE030) != 0 { 3 } else { 2 };
    let v = m.rw(VSCROLL);
    m.ww(VSCROLL, v);
    let v = v.wrapping_sub(r.d[1] as u16) & 0x3FF;
    r.dw(0, v);
    m.ww(VSCROLL, v);
    if v as i16 >= 0x318 {
        return;
    }
    add_w(m, SUBSTATE, 1);
    m.ww(TIMER_B, 0x1E);
    r.a[0] = 0xFFFF_EBA0;
    r.a[1] = 0xFFFF_1ADE;
    r.d[0] = 0x0F;
    loop {
        let v = m.rl(r.a[1]);
        m.wl(r.a[0], v);
        r.a[1] = r.a[1].wrapping_add(4);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(0) {
            break;
        }
    }
    r.db(0, 0x3F);
    call_main(m, r, SOUND_COMMAND);
}

/// Shared setup of the two colour-sweep states: D1 = offset, D3 = entries.
fn sweep_counts(m: &mut Machine, r: &mut Regs) {
    r.dw(1, m.rw(TIMER_B) & 0xFF);
    r.d[0] = 0;
    r.d[3] = 0x20;
    r.dw(3, (r.d[3] as u16).wrapping_sub(r.d[1] as u16) >> 1);
    r.d[3] &= 0xFF;
}

/// $FF2F0A: sweep colours into lines 1 and 2, every other frame.
pub fn konami_sweep_colours(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("konami_sweep_colours", super::cycles::KONAMI_SWEEP_COLOURS);
    konami_sweep_colours_own(m, r);
    m.main_leave("konami_sweep_colours", caller);
}

fn konami_sweep_colours_own(m: &mut Machine, r: &mut Regs) {
    if btst(m, 0xFFE021, 0) {
        return;
    }
    bset(m, DIRTY, 0);
    r.a[0] = BOOT_PALETTES;
    r.a[1] = PALETTE;
    sweep_counts(m, r);
    loop {
        let (i, j) = (r.d[0] as u16 as u32, r.d[1] as u16 as u32);
        let v = m.rw(r.a[0] + 0x2C + i);
        r.dw(2, v);
        m.ww(r.a[1] + 0x20 + j, v);
        let v = m.rw(r.a[0] + 0x4C + i);
        r.dw(2, v);
        m.ww(r.a[1] + 0x40 + j, v);
        r.dw(0, r.d[0] as u16 + 2);
        r.dw(1, r.d[1] as u16 + 2);
        r.dw(3, (r.d[3] as u16).wrapping_sub(1));
        if r.d[3] as u16 == 0 {
            break;
        }
    }
    if add_w(m, TIMER_B, 0xFFFE) != 0x0A {
        return;
    }
    m.ww(TIMER_B, 0x1E);
    add_w(m, SUBSTATE, 1);
    r.a[0] = PALETTE;
    r.a[1] = BOOT_PALETTES;
    r.d[0] = 7;
    loop {
        let v = m.rl(r.a[1]);
        m.wl(r.a[0], v);
        r.a[1] = r.a[1].wrapping_add(4);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(0) {
            break;
        }
    }
    m.ww(0xFFEB80, 0);
}

/// $FF2F7E: sweep colours into line 0, every other frame.
pub fn konami_sweep_line0(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("konami_sweep_line0", super::cycles::KONAMI_SWEEP_LINE0);
    konami_sweep_line0_own(m, r);
    m.main_leave("konami_sweep_line0", caller);
}

fn konami_sweep_line0_own(m: &mut Machine, r: &mut Regs) {
    if btst(m, 0xFFE021, 0) {
        return;
    }
    bset(m, DIRTY, 0);
    r.a[1] = PALETTE;
    r.a[0] = BOOT_PALETTES;
    sweep_counts(m, r);
    loop {
        let v = m.rw(r.a[0] + 0x0C + r.d[0] as u16 as u32);
        r.dw(2, v);
        m.ww(r.a[1] + r.d[1] as u16 as u32, v);
        r.dw(0, r.d[0] as u16 + 2);
        r.dw(1, r.d[1] as u16 + 2);
        r.dw(3, (r.d[3] as u16).wrapping_sub(1));
        if r.d[3] as u16 == 0 {
            break;
        }
    }
    if add_w(m, TIMER_B, 0xFFFE) == 0x0A {
        m.ww(TIMER_B, 0);
        m.ww(TIMER_A, 3);
        add_w(m, SUBSTATE, 1);
    }
}

/// $FF2FD8: brighten the backdrop to white.
pub fn konami_white(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("konami_white", super::cycles::KONAMI_WHITE);
    konami_white_own(m, r);
    m.main_leave("konami_white", caller);
}

fn konami_white_own(m: &mut Machine, r: &mut Regs) {
    if add_w(m, TIMER_A, 0xFFFF) != 0 {
        return;
    }
    m.ww(TIMER_A, 3);
    bset(m, DIRTY, 0);
    r.a[1] = PALETTE;
    if add_w(m, PALETTE, 0x222) == 0xEEE {
        r.d[0] = 0x0001_0203;
        palette_select(m, r);
        m.ww(TIMER_B, 0x200);
        add_w(m, SUBSTATE, 1);
    }
}

/// $FF300E: hold the logo.
pub fn konami_hold(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("konami_hold", super::cycles::KONAMI_HOLD);
    konami_hold_own(m, r);
    m.main_leave("konami_hold", caller);
}

fn konami_hold_own(m: &mut Machine, _r: &mut Regs) {
    if add_w(m, TIMER_B, 0xFFFF) == 0 {
        m.ww(TIMER_B, 0x28);
        add_w(m, SUBSTATE, 1);
    }
}

/// $FF3020: fade to black, then set up the game screen.
pub fn konami_fade_out(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("konami_fade_out", super::cycles::KONAMI_FADE_OUT);
    konami_fade_out_own(m, r);
    m.main_leave("konami_fade_out", caller);
}

fn konami_fade_out_own(m: &mut Machine, r: &mut Regs) {
    let t = add_w(m, TIMER_B, 0xFFFF);
    if t == 0 {
        m.wl(HSCROLL, 0);
        m.wl(VSCROLL, 0);
        screen_setup_a(m, r);
        m.ww(STATE_DONE, 1);
        return;
    }
    let v = t & 1;
    r.dw(0, v);
    if v != 0 {
        return;
    }
    bset(m, DIRTY, 0);
    r.a[0] = PALETTE;
    r.d[0] = 0x3F;
    loop {
        let w = m.rw(r.a[0]);
        let (mut d1, mut d2, mut d3) = (w & 0xE00, w & 0xE0, w & 0xE);
        if d1 != 0 {
            d1 -= 0x200;
        }
        if d2 != 0 {
            d2 -= 0x20;
        }
        if d3 != 0 {
            d3 -= 2;
        }
        r.dw(2, d2);
        r.dw(3, d3);
        let v = d1 | d2 | d3;
        r.dw(1, v);
        m.ww(r.a[0], v);
        r.a[0] = r.a[0].wrapping_add(2);
        if !r.dbf(0) {
            break;
        }
    }
}

pub const TABLE: &[Native] = &[
    Native { pc: 0xFF09F0, name: "frame_state_dispatch", f: frame_state_dispatch, flags: 0, blocking: true },
    Native { pc: 0xFF0A0C, name: "state0_sega", f: state0_sega, flags: 0, blocking: true },
    Native { pc: 0xFF0A36, name: "state1_konami", f: state1_konami, flags: 0, blocking: true },
    Native { pc: 0xFF0A80, name: "state2_enter_game", f: state2_enter_game, flags: 0, blocking: false },
    Native { pc: 0xFF0ACC, name: "state3_game", f: state3_game, flags: 0, blocking: false },
    Native { pc: 0xFF2B66, name: "sega_dispatch", f: sega_dispatch, flags: 0, blocking: true },
    Native { pc: 0xFF2B8E, name: "sega_setup", f: sega_setup, flags: 0, blocking: true },
    Native { pc: 0xFF2BBC, name: "substate_next", f: substate_next, flags: 0, blocking: false },
    Native { pc: 0xFF2BC2, name: "sega_load", f: sega_load, flags: 0, blocking: false },
    Native { pc: 0xFF2BD4, name: "sega_done", f: sega_done, flags: 0, blocking: false },
    Native { pc: 0xFF2BE4, name: "konami_dispatch", f: konami_dispatch, flags: 0, blocking: true },
    Native { pc: 0xFF2C52, name: "konami_text", f: konami_text, flags: 0, blocking: true },
    Native { pc: 0xFF2D50, name: "konami_text_wait", f: konami_text_wait, flags: 0, blocking: false },
    Native { pc: 0xFF2D98, name: "konami_logo_load1", f: konami_logo_load1, flags: 0, blocking: false },
    Native { pc: 0xFF2DBA, name: "konami_logo_load2", f: konami_logo_load2, flags: 0, blocking: false },
    Native { pc: 0xFF2E46, name: "konami_sweep", f: konami_sweep, flags: 0, blocking: false },
    Native { pc: 0xFF2E96, name: "konami_fade1", f: konami_fade1, flags: 0, blocking: false },
    Native { pc: 0xFF2EC2, name: "konami_scroll", f: konami_scroll, flags: 0, blocking: false },
    Native { pc: 0xFF2F0A, name: "konami_sweep_colours", f: konami_sweep_colours, flags: 0, blocking: false },
    Native { pc: 0xFF2F7E, name: "konami_sweep_line0", f: konami_sweep_line0, flags: 0, blocking: false },
    Native { pc: 0xFF2FD8, name: "konami_white", f: konami_white, flags: 0, blocking: false },
    Native { pc: 0xFF300E, name: "konami_hold", f: konami_hold, flags: 0, blocking: false },
    Native { pc: 0xFF3020, name: "konami_fade_out", f: konami_fade_out, flags: 0, blocking: true },
];
