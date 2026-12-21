//! Main CPU program (IP, loaded at $FF0000).
//!
//! Translated by hand from the 68k listing. Register results match the original even where the caller
//! ignores them, so a translation can be compared against its original on real game state.

use super::{bclr, bset, Native};
use crate::cpu::Regs;
use crate::hw::Machine;

const VDP_CTRL: u32 = 0xC00004;
const VDP_DATA: u32 = 0xC00000;
const GA_FLAG_MAIN: u32 = 0xA1200E;
const GA_CMD: u32 = 0xA12010;
const GA_PAD1_TYPE: u32 = 0xA12012;
const GA_PAD2_TYPE: u32 = 0xA12013;
const IO_DATA1: u32 = 0xA10003;
const IO_DATA2: u32 = 0xA10005;
const IO_CTRL1: u32 = 0xA10009;
const IO_CTRL2: u32 = 0xA1000B;
const IO_CTRL3: u32 = 0xA1000D;
/// VDP register shadows: $FFEF00 mode 1, $FFEF02 mode 2, $FFEF04 plane sizes etc.
const VDP_SHADOW: u32 = 0xFFEF00;
const VDP_MODE2: u32 = 0xFFEF02;
const VDP_SHADOW_REG0C: u32 = 0xFFEF06;

/// `clr.l (a0)+` loop shared by the RAM-clear routines ($FF06A0).
fn clear_longs(m: &mut Machine, r: &mut Regs, start: u32, count_m1: u16) {
    r.a[0] = start;
    r.dw(0, count_m1);
    loop {
        m.main_write32(r.a[0], 0);
        r.a[0] = r.a[0].wrapping_add(4);
        if !r.dbf(0) {
            break;
        }
    }
}

/// $FF0698: clear system variables $FFE000..$FFE0FF.
pub fn clear_sys_vars(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("clear_sys_vars", super::cycles::CLEAR_SYS_VARS);
    clear_sys_vars_own(m, r);
    m.main_leave("clear_sys_vars", caller);
}

fn clear_sys_vars_own(m: &mut Machine, r: &mut Regs) {
    clear_longs(m, r, 0xFFFF_E000, 0x3F);
}
/// $FF06A8: clear overlay variables $FF7000..$FF704F.
pub fn clear_overlay_vars(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("clear_overlay_vars", super::cycles::CLEAR_OVERLAY_VARS);
    clear_overlay_vars_own(m, r);
    m.main_leave("clear_overlay_vars", caller);
}

fn clear_overlay_vars_own(m: &mut Machine, r: &mut Regs) {
    clear_longs(m, r, 0xFFFF_7000, 0x13);
}
/// $FF06B4: clear palette buffers $FFEB80..$FFECFF.
pub fn clear_palette_buffers(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("clear_palette_buffers", super::cycles::CLEAR_PALETTE_BUFFERS);
    clear_palette_buffers_own(m, r);
    m.main_leave("clear_palette_buffers", caller);
}

fn clear_palette_buffers_own(m: &mut Machine, r: &mut Regs) {
    clear_longs(m, r, 0xFFFF_EB80, 0x5F);
}
/// $FF06BE: clear the sprite attribute buffer $FFED00..$FFEEFF.
pub fn clear_sprite_buffer(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("clear_sprite_buffer", super::cycles::CLEAR_SPRITE_BUFFER);
    clear_sprite_buffer_own(m, r);
    m.main_leave("clear_sprite_buffer", caller);
}

fn clear_sprite_buffer_own(m: &mut Machine, r: &mut Regs) {
    clear_longs(m, r, 0xFFFF_ED00, 0x7F);
}

/// $FF1316: configure the three I/O ports.
pub fn io_init(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("io_init", super::cycles::IO_INIT);
    io_init_own(m, r);
    m.main_leave("io_init", caller);
}

fn io_init_own(m: &mut Machine, r: &mut Regs) {
    r.d[7] = 0x40;
    m.main_write8(IO_CTRL1, 0x40);
    m.main_write8(IO_CTRL3, 0x40);
    if m.main_read8(GA_PAD2_TYPE) != 1 {
        m.main_write8(IO_CTRL2, 0x40);
        return;
    }
    // port 2 holds the type 1 device: pulse its select lines
    m.main_write8(IO_CTRL2, 0x50);
    m.main_write8(IO_DATA2, 0x10);
    m.main_write8(IO_DATA2, 0x30);
    m.main_write8(IO_CTRL2, 0x40);
}

/// $FF1358: identify the device on the port at A6. Result in D7 (0xD = 3-button pad).
/// The probe table at $FF1386 holds (output, mask) pairs.
pub fn pad_identify(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("pad_identify", super::cycles::PAD_IDENTIFY);
    pad_identify_own(m, r);
    m.main_leave("pad_identify", caller);
}

fn pad_identify_own(m: &mut Machine, r: &mut Regs) {
    r.a[5] = 0xFF_1386;
    let first = m.main_read8(r.a[5]);
    m.main_write8(r.a[6].wrapping_add(6), first);
    r.d[7] = 0;
    r.d[1] = 8;
    loop {
        let out = m.main_read8(r.a[5]);
        r.a[5] = r.a[5].wrapping_add(1);
        m.main_write8(r.a[6], out);
        let d2 = m.main_read8(r.a[6]) & m.main_read8(r.a[5]);
        r.a[5] = r.a[5].wrapping_add(1);
        r.db(2, d2);
        if d2 != 0 {
            r.db(7, r.d[7] as u8 | r.d[1] as u8);
        }
        let d1 = (r.d[1] as u8) >> 1;
        r.db(1, d1);
        if d1 == 0 {
            break;
        }
    }
}

/// $FF0A5A: identify both controllers and publish the types to the sub CPU.
pub fn pads_detect(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("pads_detect", super::cycles::PADS_DETECT);
    pads_detect_own(m, r);
    m.main_leave("pads_detect", caller);
}

fn pads_detect_own(m: &mut Machine, r: &mut Regs) {
    io_init(m, r);
    r.a[6] = IO_DATA1;
    pad_identify(m, r);
    m.main_write8(GA_PAD1_TYPE, r.d[7] as u8);
    r.a[6] = IO_DATA2;
    pad_identify(m, r);
    m.main_write8(GA_PAD2_TYPE, r.d[7] as u8);
}

/// $FF1298: read pad 1 into the command registers: $A12010 = held, $A12011 = newly pressed.
fn pad_read_body(m: &mut Machine, r: &mut Regs) {
    if m.main_read8(GA_PAD1_TYPE) != 0x0D {
        m.main_write16(GA_CMD, 0);
        m.main_write16(0xA12014, 0);
        return;
    }
    r.a[5] = GA_CMD;
    r.a[6] = IO_DATA1;
    m.main_write8(IO_DATA1, 0x00);
    let low = m.main_read8(IO_DATA1) << 2;
    m.main_write8(IO_DATA1, 0x40);
    let high = m.main_read8(IO_DATA1) & 0x3F;
    r.dw(7, low as u16 & 0x00C0);
    r.dw(6, high as u16);
    let mut d7 = !(r.d[7] as u8 | high);
    // opposing directions cancel: up+down clears both, left+right clears left
    if d7 & 3 == 3 {
        d7 &= 0x0E;
    }
    if d7 & 0x0C == 0x0C {
        d7 &= 0x0B;
    }
    let held_before = m.main_read8(GA_CMD);
    m.main_write8(GA_CMD, d7);
    let changed = held_before ^ d7;
    r.db(6, changed);
    let newly = d7 & changed;
    r.db(7, newly);
    m.main_write8(GA_CMD + 1, newly);
    r.a[5] = GA_CMD + 2;
    if m.main_read8(GA_PAD2_TYPE) != 1 {
        m.main_write16(0xA12014, 0);
    }
}

/// $FF1284: pad read, with bit 6 of the main flag held as "busy" for the sub CPU.
pub fn pad_read(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("pad_read", super::cycles::PAD_READ);
    pad_read_own(m, r);
    m.main_leave("pad_read", caller);
}

fn pad_read_own(m: &mut Machine, r: &mut Regs) {
    bset(m, GA_FLAG_MAIN, 6);
    pad_read_body(m, r);
    bclr(m, GA_FLAG_MAIN, 6);
}

/// $FF13BA: set bit 3 of the register word shadowed at $FFEF06.
pub fn reg06_bit3_set(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("reg06_bit3_set", super::cycles::REG06_BIT3_SET);
    reg06_bit3_set_own(m, r);
    m.main_leave("reg06_bit3_set", caller);
}

fn reg06_bit3_set_own(m: &mut Machine, _r: &mut Regs) {
    bset(m, VDP_SHADOW_REG0C + 1, 3);
    let v = m.main_read16(VDP_SHADOW_REG0C);
    m.main_write16(VDP_CTRL, v);
}
/// $FF13CE: clear bit 3 of the register word shadowed at $FFEF06.
pub fn reg06_bit3_clear(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("reg06_bit3_clear", super::cycles::REG06_BIT3_CLEAR);
    reg06_bit3_clear_own(m, r);
    m.main_leave("reg06_bit3_clear", caller);
}

fn reg06_bit3_clear_own(m: &mut Machine, _r: &mut Regs) {
    bclr(m, VDP_SHADOW_REG0C + 1, 3);
    let v = m.main_read16(VDP_SHADOW_REG0C);
    m.main_write16(VDP_CTRL, v);
}

/// $FF1506: write the initial VDP register set from the table at $FF1584, then seed the shadows.
pub fn vdp_init(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("vdp_init", super::cycles::VDP_INIT);
    vdp_init_own(m, r);
    m.main_leave("vdp_init", caller);
}

fn vdp_init_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0xFF_1584;
    r.d[0] = 0x0E;
    loop {
        let v = m.main_read16(r.a[0]);
        r.a[0] += 2;
        m.main_write16(VDP_CTRL, v);
        if !r.dbf(0) {
            break;
        }
    }
    r.a[0] = 0xFF_1584;
    r.a[1] = VDP_SHADOW;
    for _ in 0..5 {
        let v = m.main_read16(r.a[0]);
        r.a[0] += 2;
        m.main_write16(r.a[1], v);
        r.a[1] += 2;
    }
}

/// $FF15FA: zero both vertical scroll entries.
pub fn vsram_clear(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("vsram_clear", super::cycles::VSRAM_CLEAR);
    vsram_clear_own(m, r);
    m.main_leave("vsram_clear", caller);
}

fn vsram_clear_own(m: &mut Machine, _r: &mut Regs) {
    m.main_write32(VDP_CTRL, 0x4000_0010);
    m.main_write32(VDP_DATA, 0);
}

/// $FF1660: clear CRAM.
pub fn cram_clear(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("cram_clear", super::cycles::CRAM_CLEAR);
    cram_clear_own(m, r);
    m.main_leave("cram_clear", caller);
}

fn cram_clear_own(m: &mut Machine, r: &mut Regs) {
    r.a[4] = VDP_CTRL;
    m.main_write16(VDP_CTRL, 0x8F02);
    m.main_write32(VDP_CTRL, 0xC000_0000);
    r.dw(0, 0x3F);
    r.d[1] = 0;
    loop {
        m.main_write16(VDP_DATA, 0);
        if !r.dbf(0) {
            break;
        }
    }
}

/// $FF1744: rewrite mode register 2 from its shadow.
pub fn vdp_apply_mode2(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("vdp_apply_mode2", super::cycles::VDP_APPLY_MODE2);
    vdp_apply_mode2_own(m, r);
    m.main_leave("vdp_apply_mode2", caller);
}

fn vdp_apply_mode2_own(m: &mut Machine, _r: &mut Regs) {
    let v = m.main_read16(VDP_MODE2);
    m.main_write16(VDP_CTRL, v);
}

/// $FF1720: display on.
pub fn display_on(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("display_on", super::cycles::DISPLAY_ON);
    display_on_own(m, r);
    m.main_leave("display_on", caller);
}

fn display_on_own(m: &mut Machine, r: &mut Regs) {
    bset(m, VDP_MODE2 + 1, 6);
    vdp_apply_mode2(m, r);
}

/// $FF172A: blank the backdrop colour, then display off.
pub fn display_off(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("display_off", super::cycles::DISPLAY_OFF);
    display_off_own(m, r);
    m.main_leave("display_off", caller);
}

fn display_off_own(m: &mut Machine, r: &mut Regs) {
    m.main_write32(VDP_CTRL, 0xC000_0000);
    m.main_write16(VDP_DATA, 0);
    bclr(m, VDP_MODE2 + 1, 6);
    vdp_apply_mode2(m, r);
}

/// $FF16D2: DMA fill of VRAM. D5 = destination command, D7.w = length - 1.
fn dma_fill(m: &mut Machine, r: &mut Regs) {
    r.d[6] = 0;
    r.a[4] = VDP_CTRL;
    m.main_write16(VDP_CTRL, 0x8F01);
    let mut d4 = m.main_read16(VDP_MODE2);
    d4 |= 0x10;
    m.main_write16(VDP_CTRL, d4);
    // $9400 | hi(len), $9300 | lo(len)
    let len = r.d[7] as u16;
    let d4l: u32 = ((0x0094_0000u32 | len as u32) << 8) & 0xFFFF_0000;
    let d4l = d4l | 0x9300 | (len & 0xFF) as u32;
    r.d[4] = d4l;
    m.main_write32(VDP_CTRL, d4l);
    m.main_write16(VDP_CTRL, 0x9780);
    r.d[5] |= 0x4000_0080;
    m.main_write32(VDP_CTRL, r.d[5]);
    m.main_write16(VDP_DATA, 0);
    loop {
        let s = m.main_read16(VDP_CTRL);
        r.dw(4, s);
        if s & 2 == 0 {
            break;
        }
    }
    let v = m.main_read16(VDP_MODE2);
    m.main_write16(VDP_CTRL, v);
    m.main_write16(VDP_CTRL, 0x8F02);
}

macro_rules! fill_fn {
    ($(#[$doc:meta])* $name:ident, $cost:ident, $cmd:expr, $len:expr) => {
        $(#[$doc])*
        pub fn $name(m: &mut Machine, r: &mut Regs) {
            let caller = m.main_enter(stringify!($name), super::cycles::$cost);
            r.d[5] = $cmd;
            r.dw(7, $len);
            dma_fill(m, r);
            m.main_leave(stringify!($name), caller);
        }
    };
}

fill_fn!(/// $FF1680: clear $0000..$AFFF (patterns).
    vram_clear_patterns_small, VRAM_CLEAR_PATTERNS_SMALL, 0x4000_0000, 0xAFFF);
fill_fn!(/// $FF168C: clear plane B at $E000.
    vram_clear_plane_e000_big, VRAM_CLEAR_PLANE_E000_BIG, 0x6000_0003, 0x1FFF);
fill_fn!(/// $FF1698: clear plane A at $C000.
    vram_clear_plane_c000_big, VRAM_CLEAR_PLANE_C000_BIG, 0x4000_0003, 0x1FFF);
fill_fn!(/// $FF16A4: clear $0000..$BFFF (patterns).
    vram_clear_patterns, VRAM_CLEAR_PATTERNS, 0x4000_0000, 0xBFFF);
fill_fn!(/// $FF16B0: clear $0000..$1FDF.
    vram_clear_low, VRAM_CLEAR_LOW, 0x4000_0000, 0x1FDF);
fill_fn!(/// $FF16BC: clear plane B at $E000 (32-wide).
    vram_clear_plane_e000, VRAM_CLEAR_PLANE_E000, 0x6000_0003, 0x0FFF);
fill_fn!(/// $FF16C8: clear plane A at $C000 (32-wide).
    vram_clear_plane_c000, VRAM_CLEAR_PLANE_C000, 0x4000_0003, 0x0FFF);
fill_fn!(/// $FF1610: clear the sprite table at $F800.
    vram_clear_sat_f800, VRAM_CLEAR_SAT_F800, 0x7800_0003, 0x01FF);
fill_fn!(/// $FF1638: clear the sprite table at $B800.
    vram_clear_sat_b800, VRAM_CLEAR_SAT_B800, 0x7800_0002, 0x01FF);

/// $FF161E: first sprite entry at $FE00 zeroed, with its buffer.
pub fn sat_first_clear_fe00(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("sat_first_clear_fe00", super::cycles::SAT_FIRST_CLEAR_FE00);
    sat_first_clear_fe00_own(m, r);
    m.main_leave("sat_first_clear_fe00", caller);
}

fn sat_first_clear_fe00_own(m: &mut Machine, _r: &mut Regs) {
    m.main_write32(0xFFFF_ED00, 0);
    m.main_write32(VDP_CTRL, 0x7E00_0003);
    m.main_write32(VDP_DATA, 0);
}
/// $FF1646: first sprite entry at $BE00 zeroed, with its buffer.
pub fn sat_first_clear_be00(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("sat_first_clear_be00", super::cycles::SAT_FIRST_CLEAR_BE00);
    sat_first_clear_be00_own(m, r);
    m.main_leave("sat_first_clear_be00", caller);
}

fn sat_first_clear_be00_own(m: &mut Machine, _r: &mut Regs) {
    m.main_write32(0xFFFF_ED00, 0);
    m.main_write32(VDP_CTRL, 0x7E00_0002);
    m.main_write32(VDP_DATA, 0);
}

/// $FF18E4: queue a transfer (D6 command, A5 source, A6 destination, D7 length) in the 16-entry
/// list at $FFBA00. Silently dropped when the list is full (original behaviour).
pub fn queue_transfer(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("queue_transfer", super::cycles::QUEUE_TRANSFER);
    queue_transfer_own(m, r);
    m.main_leave("queue_transfer", caller);
}

fn queue_transfer_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0xFFFF_BA00;
    r.d[0] = 0x1F;
    loop {
        if m.main_read16(r.a[0]) == 0 {
            m.main_write16(r.a[0], r.d[6] as u16);
            m.main_write32(r.a[0] + 2, r.a[5]);
            m.main_write32(r.a[0] + 6, r.a[6]);
            m.main_write16(r.a[0] + 10, r.d[7] as u16);
            r.a[0] += 12;
            return;
        }
        r.a[0] += 12;
        if !r.dbf(0) {
            return;
        }
    }
}

/// $FF1996: LZ decompressor. A5 = source, A6 = destination.
///
/// Control bits come LSB first, one byte per 8 tokens. Bit 0 = literal byte. Bit 1 = code byte:
/// - `$00-$7F`: long match: offset = (code << 3 & $FF00) | next byte, length = (code & $1F) + 3. `$1F` ends.
/// - `$80-$BF`: short match: offset = low nibble, length = (code >> 4) - 6.
/// - `$C0-$FF`: literal run of (code + $47 & $FF) + 1 bytes.
pub fn lz_decompress(m: &mut Machine, r: &mut Regs) {
    let caller = m.main_enter("lz_decompress", super::cycles::LZ_DECOMPRESS);
    lz_decompress_own(m, r);
    m.main_leave("lz_decompress", caller);
}

fn lz_decompress_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0xFFFF_199E; // loop address kept in A0 by the original (jmp (a0))
    r.d[7] = 0;
    loop {
        // dbf d7: refill the control byte every 8 bits
        if !r.dbf(7) {
            r.d[7] = 7;
            let b = m.main_read8(r.a[5]);
            r.a[5] = r.a[5].wrapping_add(1);
            r.db(1, b);
        }
        let d1 = r.d[1] as u16;
        let bit = d1 & 1 != 0;
        r.dw(1, d1 >> 1);
        if !bit {
            let b = m.main_read8(r.a[5]);
            m.main_write8(r.a[6], b);
            r.a[5] = r.a[5].wrapping_add(1);
            r.a[6] = r.a[6].wrapping_add(1);
            continue;
        }
        r.d[0] = 0;
        let code = m.main_read8(r.a[5]);
        r.a[5] = r.a[5].wrapping_add(1);
        r.db(0, code);
        if code & 0x80 == 0 {
            if code == 0x1F {
                return;
            }
            r.d[2] = r.d[0];
            let hi = (r.d[0] as u16) << 3;
            let lo = m.main_read8(r.a[5]);
            r.a[5] = r.a[5].wrapping_add(1);
            r.dw(0, (hi & 0xFF00) | lo as u16);
            r.dw(2, (r.d[2] as u16 & 0x1F) + 2);
        } else if code & 0x40 == 0 {
            r.d[2] = r.d[0];
            r.dw(2, (r.d[2] as u16 >> 4).wrapping_sub(7));
            r.dw(0, r.d[0] as u16 & 0x0F);
        } else {
            let n = code.wrapping_add(0x47);
            r.db(0, n);
            loop {
                let b = m.main_read8(r.a[5]);
                m.main_write8(r.a[6], b);
                r.a[5] = r.a[5].wrapping_add(1);
                r.a[6] = r.a[6].wrapping_add(1);
                if !r.dbf(0) {
                    break;
                }
            }
            continue;
        }
        // match copy: neg d0, then copy d2+1 bytes from (a6 + d0.w)
        let off = (r.d[0] as u16).wrapping_neg();
        r.dw(0, off);
        loop {
            let src = r.a[6].wrapping_add(off as i16 as u32);
            let b = m.main_read8(src);
            m.main_write8(r.a[6], b);
            r.a[6] = r.a[6].wrapping_add(1);
            if !r.dbf(2) {
                break;
            }
        }
    }
}

pub const TABLE: &[Native] = &[
    Native { pc: 0xFF0698, name: "clear_sys_vars", f: clear_sys_vars, flags: 0, blocking: false },
    Native { pc: 0xFF06A8, name: "clear_overlay_vars", f: clear_overlay_vars, flags: 0, blocking: false },
    Native { pc: 0xFF06B4, name: "clear_palette_buffers", f: clear_palette_buffers, flags: 0, blocking: false },
    Native { pc: 0xFF06BE, name: "clear_sprite_buffer", f: clear_sprite_buffer, flags: 0, blocking: false },
    Native { pc: 0xFF0A5A, name: "pads_detect", f: pads_detect, flags: 0, blocking: false },
    Native { pc: 0xFF1284, name: "pad_read", f: pad_read, flags: 0, blocking: false },
    Native { pc: 0xFF1316, name: "io_init", f: io_init, flags: 0, blocking: false },
    Native { pc: 0xFF1358, name: "pad_identify", f: pad_identify, flags: 0, blocking: false },
    Native { pc: 0xFF13BA, name: "reg06_bit3_set", f: reg06_bit3_set, flags: 0, blocking: false },
    Native { pc: 0xFF13CE, name: "reg06_bit3_clear", f: reg06_bit3_clear, flags: 0, blocking: false },
    Native { pc: 0xFF1506, name: "vdp_init", f: vdp_init, flags: 0, blocking: false },
    Native { pc: 0xFF15FA, name: "vsram_clear", f: vsram_clear, flags: 0, blocking: false },
    Native { pc: 0xFF1610, name: "vram_clear_sat_f800", f: vram_clear_sat_f800, flags: 0, blocking: false },
    Native { pc: 0xFF161E, name: "sat_first_clear_fe00", f: sat_first_clear_fe00, flags: 0, blocking: false },
    Native { pc: 0xFF1638, name: "vram_clear_sat_b800", f: vram_clear_sat_b800, flags: 0, blocking: false },
    Native { pc: 0xFF1646, name: "sat_first_clear_be00", f: sat_first_clear_be00, flags: 0, blocking: false },
    Native { pc: 0xFF1660, name: "cram_clear", f: cram_clear, flags: 0, blocking: false },
    Native { pc: 0xFF1680, name: "vram_clear_patterns_small", f: vram_clear_patterns_small, flags: 0, blocking: false },
    Native { pc: 0xFF168C, name: "vram_clear_plane_e000_big", f: vram_clear_plane_e000_big, flags: 0, blocking: false },
    Native { pc: 0xFF1698, name: "vram_clear_plane_c000_big", f: vram_clear_plane_c000_big, flags: 0, blocking: false },
    Native { pc: 0xFF16A4, name: "vram_clear_patterns", f: vram_clear_patterns, flags: 0, blocking: false },
    Native { pc: 0xFF16B0, name: "vram_clear_low", f: vram_clear_low, flags: 0, blocking: false },
    Native { pc: 0xFF16BC, name: "vram_clear_plane_e000", f: vram_clear_plane_e000, flags: 0, blocking: false },
    Native { pc: 0xFF16C8, name: "vram_clear_plane_c000", f: vram_clear_plane_c000, flags: 0, blocking: false },
    Native { pc: 0xFF1720, name: "display_on", f: display_on, flags: 0, blocking: false },
    Native { pc: 0xFF172A, name: "display_off", f: display_off, flags: 0, blocking: false },
    Native { pc: 0xFF1744, name: "vdp_apply_mode2", f: vdp_apply_mode2, flags: 0, blocking: false },
    Native { pc: 0xFF18E4, name: "queue_transfer", f: queue_transfer, flags: 0, blocking: false },
    Native { pc: 0xFF1996, name: "lz_decompress", f: lz_decompress, flags: 0, blocking: false },
];
