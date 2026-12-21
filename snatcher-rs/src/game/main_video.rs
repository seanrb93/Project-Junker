//! Main CPU: VDP transfers, palettes, pad 2 service, display modes.

use super::{bclr, bset, btst, Native, B};
use crate::cpu::Regs;
use crate::hw::Machine;

const VDP_CTRL: u32 = 0xC00004;
const VDP_DATA: u32 = 0xC00000;
const MODE2: u32 = 0xFFEF02;
const REG_SHADOW8: u32 = 0xFFEF04;
const REG_SHADOW9: u32 = 0xFFEF08;
/// bit 0: palette buffer changed, upload at the next V-INT
const DIRTY: u32 = 0xFFE0E0;

/// $FF183C: one queued transfer, entry at A6: +2 source, +6 destination, +10 length in words.
/// RAM sources are negative; anything else is Word RAM, whose DMA runs one word late, so the source
/// is advanced by 2 and the first words are rewritten by hand afterwards.
pub fn transfer_entry(m: &mut Machine, r: &mut Regs) {
    m.ww(r.a[5], 0x8F02);
    r.d[4] = m.rl(r.a[6] + 2);
    if r.d[4] & 0x8000_0000 == 0 {
        r.d[4] = r.d[4].wrapping_add(2);
    }
    r.d[5] = m.rl(r.a[6] + 6);
    r.dw(6, m.rw(r.a[6] + 10));
    let d = m.rw(MODE2) | 0x10;
    r.dw(0, d);
    m.ww(r.a[5], d);
    let mask = m.main_int_mask;
    m.main_int_mask = 7;
    r.d[0] = r.d[6] & 0xFFFF;
    r.d[0] <<= 7;
    r.dw(0, (r.d[0] as u16) >> 8);
    r.d[0] = (r.d[0] & 0x00FF_00FF) | 0x9400_9300;
    m.wl(r.a[5], r.d[0]);
    r.d[0] = r.d[4];
    r.a[4] = r.d[4];
    r.d[0] <<= 7;
    r.dw(0, (r.d[0] as u16) >> 8);
    r.d[0] = (r.d[0] & 0x00FF_00FF) | 0x9600_9500;
    m.wl(r.a[5], r.d[0]);
    r.d[4] = r.d[4].rotate_left(16);
    r.dw(4, (((r.d[4] as u16) >> 1) & 0x7F) | 0x9700);
    m.ww(r.a[5], r.d[4] as u16);
    r.d[1] = r.d[5];
    r.dw(1, (r.d[1] as u16 & 0x3FFE) | 0x4000);
    r.dw(5, (((r.d[5] as u16).rotate_left(2)) & 3) | 0x80);
    m.ww(r.a[5], r.d[1] as u16);
    m.ww(r.a[5], r.d[5] as u16);
    let v = m.rw(MODE2);
    m.ww(r.a[5], v);
    m.ww(r.a[5], r.d[1] as u16);
    r.dw(5, r.d[5] as u16 & 3);
    m.ww(r.a[5], r.d[5] as u16);
    // bit 5 of the top source byte separates work RAM from Word RAM; the data port is -4(a5), as the original addresses it
    let data = r.a[5].wrapping_sub(4);
    if r.d[4] & 0x20 == 0 {
        let v = m.rl(r.a[4].wrapping_sub(2));
        m.wl(data, v);
    } else {
        let v = m.rw(r.a[4]);
        m.ww(data, v);
    }
    m.set_main_mask(mask);
}

/// $FF1806: run the transfer list from A6 up to A3, clearing every entry.
pub fn transfer_list(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("transfer_list", super::cycles::TRANSFER_LIST);
    transfer_list_own(m, r);
    m.main_leave("transfer_list", caller);
}

fn transfer_list_own(m: &mut Machine, r: &mut Regs) {
    loop {
        let cmd = m.rw(r.a[6]);
        r.dw(0, cmd);
        if cmd == 2 {
            r.dw(0, (cmd & r.d[7] as u16) << 2);
            transfer_entry(m, r);
        }
        r.d[0] = 0;
        m.wl(r.a[6], 0);
        m.wl(r.a[6] + 4, 0);
        m.ww(r.a[6] + 8, 0);
        r.a[6] = r.a[6].wrapping_add(12);
        if r.a[6] >= r.a[3] {
            break;
        }
    }
}

/// $FF17C4: run the sub CPU's transfer list in Word RAM ($236000): 16 entries, or 3 with flag bit 3.
pub fn transfer_word_ram(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("transfer_word_ram", super::cycles::TRANSFER_WORD_RAM);
    transfer_word_ram_own(m, r);
    m.main_leave("transfer_word_ram", caller);
}

fn transfer_word_ram_own(m: &mut Machine, r: &mut Regs) {
    r.a[5] = VDP_CTRL;
    r.d[7] = 0x0F;
    if m.rw(0xFFE048) != 0 {
        r.a[6] = 0x236000;
        r.a[3] = 0x2360B4;
        if btst(m, 0xA1200F, 3) {
            r.a[3] = 0x236024;
        }
        transfer_list(m, r);
    }
}

/// $FF17F2: run the main CPU's own transfer list ($FFBA00) and reset the decompression pointer.
pub fn transfer_ram(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("transfer_ram", super::cycles::TRANSFER_RAM);
    transfer_ram_own(m, r);
    m.main_leave("transfer_ram", caller);
}

fn transfer_ram_own(m: &mut Machine, r: &mut Regs) {
    r.a[6] = 0xFFFF_BA00;
    r.a[3] = 0xFFFF_BAB4;
    transfer_list(m, r);
    m.wl(0xFFE0EC, 0xFFFF_BC00);
}

/// $FF1902: decompress (A5) to A6 and DMA it to VRAM address A4. The first source word is the size.
pub fn decompress_to_vram(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("decompress_to_vram", super::cycles::DECOMPRESS_TO_VRAM);
    decompress_to_vram_own(m, r);
    m.main_leave("decompress_to_vram", caller);
}

fn decompress_to_vram_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = m.rw(r.a[5]) as u32;
    r.a[5] = r.a[5].wrapping_add(2);
    let (size, dest, buffer) = (r.d[0], r.a[4], r.a[6]);
    super::main_cpu::lz_decompress(m, r);
    r.d[0] = size;
    r.d[1] = dest;
    r.d[3] = buffer;
    r.a[6] = r.d[3];
    r.d[2] = r.d[1];
    r.dw(1, (r.d[1] as u16 & 0x3FFF) | 0x4000);
    r.dw(2, (((r.d[2] as u16).rotate_left(2)) & 3) | 0x80);
    r.d[4] = r.d[3];
    r.d[3] <<= 7;
    r.dw(3, (r.d[3] as u16) >> 8);
    r.d[3] = (r.d[3] & 0x00FF_00FF) | 0x9600_9500;
    r.d[4] = r.d[4].rotate_left(16);
    r.dw(4, (((r.d[4] as u16) >> 1) & 0x7F) | 0x9700);
    r.d[0] >>= 1;
    r.d[0] <<= 8;
    r.dw(0, (r.d[0] as u16) >> 8);
    r.d[0] = (r.d[0] & 0x00FF_00FF) | 0x9400_9300;
    r.a[5] = VDP_CTRL;
    r.dw(7, m.rw(MODE2) | 0x10);
    m.ww(VDP_CTRL, r.d[7] as u16);
    let mask = m.main_int_mask;
    m.main_int_mask = 7;
    m.ww(VDP_CTRL, 0x8F02);
    m.wl(VDP_CTRL, r.d[0]);
    m.wl(VDP_CTRL, r.d[3]);
    m.ww(VDP_CTRL, r.d[4] as u16);
    m.ww(VDP_CTRL, r.d[1] as u16);
    m.ww(VDP_CTRL, r.d[2] as u16);
    let v = m.rw(MODE2);
    m.ww(VDP_CTRL, v);
    m.ww(VDP_CTRL, r.d[1] as u16);
    r.dw(2, r.d[2] as u16 & !0x80);
    m.ww(VDP_CTRL, r.d[2] as u16);
    let v = m.rw(r.a[6]);
    m.ww(VDP_DATA, v);
    m.set_main_mask(mask);
}

/// $FF1A10: rebuild the palette buffer from the four line numbers at $FFE0E4 (table $FF1ABE).
pub fn palette_apply(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("palette_apply", super::cycles::PALETTE_APPLY);
    palette_apply_own(m, r);
    m.main_leave("palette_apply", caller);
}

fn palette_apply_own(m: &mut Machine, _r: &mut Regs) {
    bset(m, DIRTY, 0);
    let mut dst = 0xFFFF_EB80u32;
    for i in 0..4u32 {
        let idx = m.rw(0xFFE0E4 + i * 2);
        let src = 0xFFFF_1ABEu32.wrapping_add((idx << 5) as i16 as u32);
        for k in 0..8u32 {
            let v = m.rl(src + k * 4);
            m.wl(dst, v);
            dst += 4;
        }
    }
}

/// $FF19F2: select four palette lines (one byte each in D0) and rebuild the buffer.
pub fn palette_select(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("palette_select", super::cycles::PALETTE_SELECT);
    palette_select_own(m, r);
    m.main_leave("palette_select", caller);
}

fn palette_select_own(m: &mut Machine, r: &mut Regs) {
    m.wl(0xFFE000, r.d[0]);
    for i in 0..4u32 {
        let v = m.rb(0xFFE000 + i) as u16;
        m.ww(0xFFE0E4 + i * 2, v);
    }
    palette_apply(m, r);
}

/// $FF1A44: DMA the palette buffer to CRAM when it changed. $FFE058 selects the alternate buffer.
pub fn palette_upload(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("palette_upload", super::cycles::PALETTE_UPLOAD);
    palette_upload_own(m, r);
    m.main_leave("palette_upload", caller);
}

fn palette_upload_own(m: &mut Machine, r: &mut Regs) {
    let forced = m.rw(0xFFE036) != 0 || m.rw(0xFFE058) != 0;
    if !forced && !bclr(m, DIRTY, 0) {
        return;
    }
    r.a[4] = VDP_CTRL;
    let d0 = m.rw(MODE2) | 0x10;
    r.dw(0, d0);
    m.ww(VDP_CTRL, d0);
    m.ww(VDP_CTRL, 0x8F02);
    m.wl(VDP_CTRL, 0x9400_9340);
    let alt = m.rw(0xFFE058) != 0;
    m.wl(VDP_CTRL, if alt { 0x96F6_9540 } else { 0x96F5_95C0 });
    m.ww(VDP_CTRL, 0x977F);
    m.ww(VDP_CTRL, 0xC000);
    m.ww(VDP_CTRL, 0x0080);
    let v = m.rw(MODE2);
    m.ww(VDP_CTRL, v);
    m.wl(VDP_CTRL, 0xC000_0000);
    // the original rewrites the first two colours by hand after the DMA
    let v = m.rl(if alt { 0xFFEC80 } else { 0xFFEB80 });
    m.wl(VDP_DATA, v);
}

/// $FF1750: DMA the sprite table: from Word RAM to $FE00 in game mode ($FFE048), else from RAM to $BE00.
pub fn sprites_upload(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("sprites_upload", super::cycles::SPRITES_UPLOAD);
    sprites_upload_own(m, r);
    m.main_leave("sprites_upload", caller);
}

fn sprites_upload_own(m: &mut Machine, r: &mut Regs) {
    r.a[4] = VDP_CTRL;
    let d = m.rw(MODE2) | 0x10;
    r.dw(4, d);
    m.ww(VDP_CTRL, d);
    m.ww(VDP_CTRL, 0x8F02);
    m.wl(VDP_CTRL, 0x9401_9300);
    if m.rw(0xFFE048) != 0 {
        m.wl(VDP_CTRL, 0x96B1_9501);
        m.ww(VDP_CTRL, 0x9711);
        m.ww(VDP_CTRL, 0x7E00);
        m.ww(VDP_CTRL, 0x0083);
        let v = m.rw(MODE2);
        m.ww(VDP_CTRL, v);
        m.wl(VDP_CTRL, 0x7E00_0003);
        let v = m.rl(0x236200);
        m.wl(VDP_DATA, v);
    } else {
        m.wl(VDP_CTRL, 0x96F6_9580);
        m.ww(VDP_CTRL, 0x977F);
        m.ww(VDP_CTRL, 0x7E00);
        m.ww(VDP_CTRL, 0x0082);
        let v = m.rw(MODE2);
        m.ww(VDP_CTRL, v);
        m.wl(VDP_CTRL, 0x7E00_0002);
        let v = m.rw(0xFFED00);
        m.ww(VDP_DATA, v);
    }
}

/// $FF154C: write the plane register word D0 (shadowed) and the five registers at A0.
fn plane_regs(m: &mut Machine, r: &mut Regs) {
    m.ww(VDP_CTRL, r.d[0] as u16);
    m.ww(REG_SHADOW8, r.d[0] as u16);
    let v = m.rw(REG_SHADOW9);
    m.ww(VDP_CTRL, v);
    r.d[0] = 4;
    loop {
        let v = m.rw(r.a[0]);
        r.a[0] += 2;
        m.ww(VDP_CTRL, v);
        if !r.dbf(0) {
            break;
        }
    }
}

/// $FF15F2: common tail of the screen resets: clear CRAM and VSRAM, display on.
fn screen_reset_tail(m: &mut Machine, r: &mut Regs) {
    super::main_cpu::cram_clear(m, r);
    super::main_cpu::vsram_clear(m, r);
    super::main_cpu::display_on(m, r);
}

/// $FF15B0: wait for vblank with the display off, clear 32-wide planes, patterns and sprites.
pub fn screen_reset_game(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("screen_reset_game", super::cycles::SCREEN_RESET_GAME);
    screen_reset_game_own(m, r);
    m.main_leave("screen_reset_game", caller);
}

fn screen_reset_game_own(m: &mut Machine, r: &mut Regs) {
    loop {
        super::main_cpu::display_off(m, r);
        let s = m.rw(VDP_CTRL);
        r.dw(0, s);
        if s & 8 != 0 {
            break;
        }
    }
    super::main_cpu::vram_clear_plane_e000(m, r);
    super::main_cpu::vram_clear_plane_c000(m, r);
    super::main_cpu::vram_clear_patterns(m, r);
    super::main_cpu::vram_clear_sat_f800(m, r);
    super::main_cpu::sat_first_clear_fe00(m, r);
    screen_reset_tail(m, r);
}

/// $FF15D2: as $FF15B0 for the boot screens' larger planes and the sprite table at $B800.
pub fn screen_reset_boot(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("screen_reset_boot", super::cycles::SCREEN_RESET_BOOT);
    screen_reset_boot_own(m, r);
    m.main_leave("screen_reset_boot", caller);
}

fn screen_reset_boot_own(m: &mut Machine, r: &mut Regs) {
    loop {
        super::main_cpu::display_off(m, r);
        let s = m.rw(VDP_CTRL);
        r.dw(0, s);
        if s & 8 != 0 {
            break;
        }
    }
    super::main_cpu::vram_clear_plane_e000_big(m, r);
    super::main_cpu::vram_clear_plane_c000_big(m, r);
    super::main_cpu::vram_clear_patterns_small(m, r);
    super::main_cpu::vram_clear_sat_b800(m, r);
    super::main_cpu::sat_first_clear_be00(m, r);
    screen_reset_tail(m, r);
}

/// $FF1528: boot screen setup (tables at $FF1588/$FF158E).
pub fn screen_setup_boot(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("screen_setup_boot", super::cycles::SCREEN_SETUP_BOOT);
    screen_setup_boot_own(m, r);
    m.main_leave("screen_setup_boot", caller);
}

fn screen_setup_boot_own(m: &mut Machine, r: &mut Regs) {
    screen_reset_boot(m, r);
    r.a[0] = 0xFF_1588;
    r.dw(0, m.rw(r.a[0]));
    r.a[0] = 0xFF_158E;
    plane_regs(m, r);
}

/// $FF1538: game screen setup, width from $FF15A2.
pub fn screen_setup_a(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("screen_setup_a", super::cycles::SCREEN_SETUP_A);
    screen_setup_a_own(m, r);
    m.main_leave("screen_setup_a", caller);
}

fn screen_setup_a_own(m: &mut Machine, r: &mut Regs) {
    screen_reset_game(m, r);
    r.a[0] = 0xFF_15A2;
    r.dw(0, m.rw(r.a[0]));
    r.a[0] = 0xFF_15A6;
    plane_regs(m, r);
}

/// $FF1540: game screen setup, width from $FF15A4.
pub fn screen_setup_b(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("screen_setup_b", super::cycles::SCREEN_SETUP_B);
    screen_setup_b_own(m, r);
    m.main_leave("screen_setup_b", caller);
}

fn screen_setup_b_own(m: &mut Machine, r: &mut Regs) {
    screen_reset_game(m, r);
    r.a[0] = 0xFF_15A4;
    r.dw(0, m.rw(r.a[0]));
    r.a[0] = 0xFF_15A6;
    plane_regs(m, r);
}

/// $FF1570: plane B base at $C000.
pub fn plane_b_c000(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("plane_b_c000", super::cycles::PLANE_B_C000);
    plane_b_c000_own(m, r);
    m.main_leave("plane_b_c000", caller);
}

fn plane_b_c000_own(m: &mut Machine, _r: &mut Regs) {
    m.ww(VDP_CTRL, 0x8406);
}
/// $FF157A: plane B base at $E000.
pub fn plane_b_e000(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("plane_b_e000", super::cycles::PLANE_B_E000);
    plane_b_e000_own(m, r);
    m.main_leave("plane_b_e000", caller);
}

fn plane_b_e000_own(m: &mut Machine, _r: &mut Regs) {
    m.ww(VDP_CTRL, 0x8407);
}

/// $FF138E: all-white alternate palette, point the $FFFD14 vector, clear bit 1 of the mode 1 shadow.
pub fn white_palette(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("white_palette", super::cycles::WHITE_PALETTE);
    white_palette_own(m, r);
    m.main_leave("white_palette", caller);
}

fn white_palette_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0xFFFF_EC80;
    r.dw(0, 0x3F);
    loop {
        m.ww(r.a[0], 0x0EEE);
        r.a[0] += 2;
        if !r.dbf(0) {
            break;
        }
    }
    m.wl(0xFFFFFD14, 0xFFFF_148A);
    bclr(m, 0xFFEF01, 1);
    let v = m.rw(0xFFEF00);
    m.ww(VDP_CTRL, v);
}

/// $FF13F6: read the type-1 device on port 2 (three lines), edge-detect, publish to the sub CPU.
fn port2_read_body(m: &mut Machine, r: &mut Regs) {
    m.wb(0xFFE050, 0);
    m.wb(0xA10005, 0);
    let mut d0;
    loop {
        d0 = m.rb(0xA10005);
        r.db(0, d0);
        let d1 = m.rb(0xA10005);
        r.db(1, d1);
        if d0 == d1 {
            break;
        }
    }
    d0 = !d0 & 7;
    r.db(0, d0);
    m.wb(0xA10005, 0x10);
    let prev = m.rb(0xFFE052);
    m.wb(0xFFE052, d0);
    let changed = prev ^ d0;
    r.db(1, changed);
    let pressed = d0 & changed;
    r.db(0, pressed);
    m.wb(0xFFE053, pressed);
    // the screen's one white frame on the trigger is for a real gun to see by: the mouse needn't
    if m.rw(0xFFE056) != 0 && m.gun.is_none() {
        let v = m.rb(0xFFE053);
        r.db(0, v);
        if v & 1 != 0 {
            m.ww(0xFFE058, 1);
        }
    }
    m.wb(0xA12015, 0);
    if btst(m, 0xFFE053, 0) {
        bset(m, 0xA12015, 5);
    }
    if btst(m, 0xFFE053, 1) {
        bset(m, 0xA12015, 6);
    }
    m.wb(0xA12014, 0);
}

/// $FF13E2: port 2 read with the "busy" flag up.
pub fn port2_read(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("port2_read", super::cycles::PORT2_READ);
    port2_read_own(m, r);
    m.main_leave("port2_read", caller);
}

fn port2_read_own(m: &mut Machine, r: &mut Regs) {
    bset(m, 0xA1200E, 6);
    port2_read_body(m, r);
    bclr(m, 0xA1200E, 6);
}

/// $FF1478: pulse port 2's TR line.
pub fn port2_pulse(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("port2_pulse", super::cycles::PORT2_PULSE);
    port2_pulse_own(m, r);
    m.main_leave("port2_pulse", caller);
}

fn port2_pulse_own(m: &mut Machine, _r: &mut Regs) {
    m.wb(0xA10005, 0x10);
    m.wb(0xA10005, 0);
}

/// $FF14E0: publish the port 2 device position.
fn port2_position_body(m: &mut Machine, r: &mut Regs) {
    if let Some(g) = m.gun {
        // instead of the interrupt that catches the beam passing a real gun
        let (v, h) = g.counters();
        m.wb(0xFFE054, v);
        m.wb(0xFFE055, h);
    }
    let d = m.rb(0xFFE055) << 1;
    r.db(0, d);
    m.wb(0xA12016, d);
    let v = m.rb(0xFFE054);
    m.wb(0xA12017, v);
    if m.rw(0xFFE058) != 0 {
        m.ww(0xFFE058, 0);
        bset(m, DIRTY, 0);
    }
}

/// $FF14CC: position publish with the "busy" flag up.
pub fn port2_position(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("port2_position", super::cycles::PORT2_POSITION);
    port2_position_own(m, r);
    m.main_leave("port2_position", caller);
}

fn port2_position_own(m: &mut Machine, r: &mut Regs) {
    bset(m, 0xA1200E, 6);
    port2_position_body(m, r);
    bclr(m, 0xA1200E, 6);
}

pub const TABLE: &[Native] = &[
    Native { pc: 0xFF138E, name: "white_palette", f: white_palette, flags: 0, blocking: false },
    Native { pc: 0xFF13E2, name: "port2_read", f: port2_read, flags: 0, blocking: false },
    Native { pc: 0xFF1478, name: "port2_pulse", f: port2_pulse, flags: 0, blocking: false },
    Native { pc: 0xFF14CC, name: "port2_position", f: port2_position, flags: 0, blocking: false },
    Native { pc: 0xFF1528, name: "screen_setup_boot", f: screen_setup_boot, flags: 0, blocking: true },
    Native { pc: 0xFF1538, name: "screen_setup_a", f: screen_setup_a, flags: 0, blocking: true },
    Native { pc: 0xFF1540, name: "screen_setup_b", f: screen_setup_b, flags: 0, blocking: true },
    Native { pc: 0xFF1570, name: "plane_b_c000", f: plane_b_c000, flags: 0, blocking: false },
    Native { pc: 0xFF157A, name: "plane_b_e000", f: plane_b_e000, flags: 0, blocking: false },
    Native { pc: 0xFF15B0, name: "screen_reset_game", f: screen_reset_game, flags: 0, blocking: true },
    Native { pc: 0xFF15D2, name: "screen_reset_boot", f: screen_reset_boot, flags: 0, blocking: true },
    Native { pc: 0xFF1750, name: "sprites_upload", f: sprites_upload, flags: 0, blocking: false },
    Native { pc: 0xFF17C4, name: "transfer_word_ram", f: transfer_word_ram, flags: 0, blocking: false },
    Native { pc: 0xFF17F2, name: "transfer_ram", f: transfer_ram, flags: 0, blocking: false },
    Native { pc: 0xFF1806, name: "transfer_list", f: transfer_list, flags: 0, blocking: false },
    Native { pc: 0xFF1902, name: "decompress_to_vram", f: decompress_to_vram, flags: 0, blocking: false },
    Native { pc: 0xFF19F2, name: "palette_select", f: palette_select, flags: 0, blocking: false },
    Native { pc: 0xFF1A10, name: "palette_apply", f: palette_apply, flags: 0, blocking: false },
    Native { pc: 0xFF1A44, name: "palette_upload", f: palette_upload, flags: 0, blocking: false },
];
