//! Sub CPU program SP at $6000: start-up, the level 2 handler, the boot load sequence and the ISO 9660 file
//! driver. Work area of the driver is at A5 = A6 = $A400.
//!
//! The driver is a coroutine in the original: `bsr $6986` pops its own return address into $922(a5) and
//! returns to whoever called the tick, and the next tick jumps back there. The same 68k address is kept here
//! as the state number, so `fs_run` is a `match` on the addresses the original resumes at, and $922/$926 in
//! RAM keep the values the original stores in them.

use super::{abcd, call_sub, cdbios, divu, set_ccr, Native, C, S};
use crate::cpu::Regs;
use crate::hw::Machine;

const FS_WORK: u32 = 0xA400;

const STATE: u32 = 0x920; // .w requested operation
const RESUME: u32 = 0x922; // .l where the next tick continues
const RET: u32 = 0x926; // .l where the sector reader goes back to
const CDC_DEST: u32 = 0x92A; // .b $FF8004 destination
const FRAME: u32 = 0x92B; // .b BCD frame number expected next
const DEST: u32 = 0x92C; // .l destination address
const STATUS: u32 = 0x930; // .w result: $64 ok, -1 directory error, -2 not found, -3 read error, -4 bad range, $FF9C failed
const SECTOR: u32 = 0x932; // .l first sector; ROMREADN packet with COUNT
const COUNT: u32 = 0x936; // .l sectors left
const ENTRIES: u32 = 0x93A; // .w directory entries
const HEADER: u32 = 0x93C; // .l header of the last sector
const TIMEOUT: u32 = 0x940; // .w
const RETRIES: u32 = 0x942; // .w
const DONE: u32 = 0x944; // .w sectors read
const DIRECTORY: u32 = 0x946; // 32 bytes per entry
const NAME: u32 = 0x1946; // file name of the request
const SIZE: u32 = 0x1952; // .l file size (.w sectors left while reading the directory)
const NAME_END: u32 = 0x1956;

/// The original's wait for ever (a fatal disc error).
fn hang(m: &mut Machine) -> ! {
    loop {
        m.sub_delay(40);
    }
}

/// `subq.w #1,x` / `bge`
fn dec_bge(m: &mut Machine, a: u32) -> bool {
    let v = m.srw(a);
    m.sww(a, v.wrapping_sub(1));
    (v as i16 as i32) - 1 >= 0
}

/// `lea $932(a5),a0` `move.l (a0),d0`, and D0 becomes the BCD frame number of that sector.
fn expected_frame(m: &mut Machine, r: &mut Regs, a5: u32) {
    r.a[0] = a5 + SECTOR;
    r.d[0] = m.srl(r.a[0]);
    r.d[0] = divu(r.d[0], 0x4B);
    r.d[0] = r.d[0].rotate_left(16);
    r.d[0] = r.d[0] as u16 as i16 as i32 as u32;
    r.d[0] = divu(r.d[0], 10);
    r.db(1, (r.d[0] as u8) << 4);
    r.d[0] = r.d[0].rotate_left(16);
    set_ccr(r, 0);
    let v = abcd(r, r.d[1] as u8, r.d[0] as u8);
    r.db(0, v);
    m.swb(a5 + FRAME, v);
}

/// D0.b + 1 in BCD, wrapping at 75.
fn next_frame(m: &mut Machine, r: &mut Regs, a5: u32) {
    set_ccr(r, 0);
    r.d[1] = 1;
    let v = abcd(r, r.d[1] as u8, r.d[0] as u8);
    r.db(0, v);
    m.swb(a5 + FRAME, v);
    if m.srb(a5 + FRAME) >= 0x75 {
        m.swb(a5 + FRAME, 0);
    }
}

/// The range check is passed; sets up SECTOR, SIZE and COUNT from the entry at A0, working in `dreg`.
fn setup_read(m: &mut Machine, r: &mut Regs, a5: u32, dreg: usize) {
    r.a[1] = a5 + SECTOR;
    let v = m.srl(r.a[0] + 0x18);
    m.swl(r.a[1], v);
    r.a[1] += 4;
    r.d[dreg] = m.srl(r.a[0] + 0x1C);
    m.swl(a5 + SIZE, r.d[dreg]);
    m.swl(r.a[1], 1);
    loop {
        let old = r.d[dreg] as i32;
        r.d[dreg] = r.d[dreg].wrapping_sub(0x800);
        if old as i64 - 0x800 <= 0 {
            break;
        }
        let v = m.srl(r.a[1]);
        m.swl(r.a[1], v.wrapping_add(1));
    }
}

/// $6962 onwards: runs the driver from address `pc` until it yields ($6986).
fn fs_run(m: &mut Machine, r: &mut Regs, mut pc: u32) {
    let a5 = r.a[5];
    macro_rules! yield_at {
        ($resume:expr) => {{
            m.swl(a5 + RESUME, $resume);
            return;
        }};
    }
    loop {
        pc = match pc {
            0x6962 => yield_at!(0x6966),
            0x6966 => {
                let v = m.srw(a5 + STATE);
                r.dw(0, v.wrapping_mul(4));
                match r.d[0] as u16 {
                    0 => 0x6962,
                    4 => 0x698C,
                    8 => 0x6A82,
                    12 => 0x6AE0,
                    16 => 0x6B8C,
                    n => panic!("file driver state {:x}", n),
                }
            }
            // ---- operation 1: read the root directory
            0x698C => {
                m.swb(a5 + CDC_DEST, 3);
                r.a[0] = a5 + SECTOR;
                m.swl(r.a[0], 0x10);
                r.a[0] += 4;
                m.swl(r.a[0], 1);
                r.a[0] = a5;
                m.swl(a5 + DEST, r.a[0]);
                m.swl(a5 + RET, 0x69AE);
                0x6F20
            }
            0x69AE => {
                if m.srw(a5 + STATUS) == 0xFF9C {
                    0x6A7A
                } else {
                    r.a[1] = a5;
                    let v = m.srl(r.a[1] + 0xA2);
                    m.swl(a5 + SECTOR, v);
                    r.d[0] = m.srl(r.a[1] + 0xAA);
                    r.d[0] = divu(r.d[0], 0x800);
                    r.d[0] = r.d[0].rotate_left(16);
                    if r.d[0] as u16 != 0 {
                        r.d[0] = r.d[0].wrapping_add(0x10000);
                    }
                    r.d[0] = r.d[0].rotate_left(16);
                    m.sww(a5 + SIZE, r.d[0] as u16);
                    m.sww(a5 + ENTRIES, 0);
                    0x69E0
                }
            }
            0x69E0 => {
                m.swl(a5 + COUNT, 1);
                r.a[1] = a5;
                m.swl(a5 + DEST, r.a[1]);
                m.swl(a5 + RET, 0x69F4);
                0x6F20
            }
            0x69F4 => {
                if m.srw(a5 + STATUS) == 0xFF9C {
                    0x6A7A
                } else {
                    r.a[0] = a5 + DIRECTORY;
                    let n = m.srw(a5 + ENTRIES);
                    r.d[0] = (n as u32) * 0x20;
                    r.a[0] = r.a[0].wrapping_add(r.d[0]);
                    r.a[1] = a5;
                    r.d[0] = 0;
                    0x6A12
                }
            }
            0x6A12 => {
                let v = m.srb(r.a[1]);
                r.db(0, v);
                if v == 0 {
                    0x6A62
                } else {
                    let v = m.srb(r.a[1] + 0x19);
                    m.swb(r.a[0] + 0x17, v);
                    r.d[1] = 0;
                    loop {
                        let i = r.d[1] as u16 as i16 as i32 as u32;
                        let v = m.srb(r.a[1].wrapping_add(6).wrapping_add(i));
                        m.swb(r.a[0].wrapping_add(0x18).wrapping_add(i), v);
                        let v = m.srb(r.a[1].wrapping_add(0xE).wrapping_add(i));
                        m.swb(r.a[0].wrapping_add(0x1C).wrapping_add(i), v);
                        r.dw(1, (r.d[1] as u16).wrapping_add(1));
                        if (r.d[1] as u16 as i16) >= 4 {
                            break;
                        }
                    }
                    r.d[1] = 0;
                    loop {
                        let i = r.d[1] as u16 as i16 as i32 as u32;
                        let v = m.srb(r.a[1].wrapping_add(0x21).wrapping_add(i));
                        m.swb(r.a[0].wrapping_add(i), v);
                        r.dw(1, (r.d[1] as u16).wrapping_add(1));
                        let len = m.srb(r.a[1] + 0x20);
                        if (r.d[1] as u8 as i8) >= (len as i8) {
                            break;
                        }
                    }
                    while (r.d[1] as u8 as i8) < 0xC {
                        let i = r.d[1] as u16 as i16 as i32 as u32;
                        m.swb(r.a[0].wrapping_add(i), 0x20);
                        r.dw(1, (r.d[1] as u16).wrapping_add(1));
                    }
                    let n = m.srw(a5 + ENTRIES);
                    m.sww(a5 + ENTRIES, n.wrapping_add(1));
                    r.a[1] = r.a[1].wrapping_add(r.d[0]);
                    r.a[0] = r.a[0].wrapping_add(0x20);
                    0x6A12
                }
            }
            0x6A62 => {
                let v = m.srw(a5 + SIZE).wrapping_sub(1);
                m.sww(a5 + SIZE, v);
                if v != 0 {
                    0x69E0
                } else {
                    m.sww(a5 + STATUS, 0x64);
                    m.sww(a5 + STATE, 0);
                    0x6962
                }
            }
            0x6A7A => {
                m.sww(a5 + STATUS, 0xFFFF);
                m.sww(a5 + STATE, 0);
                0x6962
            }
            // ---- operation 2: host-read the file named at $1946 to DEST
            0x6A82 => {
                m.swb(a5 + CDC_DEST, 2);
                if m.srb(a5 + NAME_END) == 0 {
                    r.a[0] = a5 + NAME;
                    fs_find(m, r);
                    if r.c {
                        m.sww(a5 + STATUS, 0xFFFE);
                        m.sww(a5 + STATE, 0);
                        pc = 0x6962;
                        continue;
                    }
                    setup_read(m, r, a5, 0);
                }
                m.swl(a5 + RET, 0x6AC0);
                0x6F20
            }
            0x6AC0 | 0x6B64 | 0x6C34 => {
                if m.srw(a5 + STATUS) != 0x64 {
                    m.sww(a5 + STATUS, 0xFFFD);
                }
                m.sww(a5 + STATE, 0);
                0x6962
            }
            // ---- operation 3: host-read to main or Word RAM, with a range check
            0x6AE0 => {
                m.swb(a5 + CDC_DEST, 3);
                r.a[0] = a5 + NAME;
                fs_find(m, r);
                if r.c {
                    m.sww(a5 + STATUS, 0xFFFE);
                    m.sww(a5 + STATE, 0);
                    pc = 0x6962;
                    continue;
                }
                let dest = m.srl(a5 + DEST);
                let size = m.srl(r.a[0] + 0x1C);
                r.d[0] = dest.wrapping_add(size);
                let d0 = r.d[0] as i32;
                let mut ok = true;
                if d0 >= 0x80000 {
                    let v = m.srw(0xFF8002);
                    r.dw(1, v);
                    if v & 4 != 0 {
                        ok = d0 >= 0xC0000 && d0 < 0xE0000 && (m.srl(a5 + DEST) as i32) >= 0xC0000;
                    } else {
                        ok = d0 < 0xC0000 && (m.srl(a5 + DEST) as i32) >= 0x80000;
                    }
                }
                if !ok {
                    m.sww(a5 + STATUS, 0xFFFC);
                    m.sww(a5 + STATE, 0);
                    pc = 0x6962;
                    continue;
                }
                setup_read(m, r, a5, 1);
                m.swl(a5 + RET, 0x6B64);
                0x6F20
            }
            // ---- operation 4: DMA read, the destination chosen by the address
            0x6B8C => {
                r.a[0] = a5 + NAME;
                fs_find(m, r);
                if r.c {
                    m.sww(a5 + STATUS, 0xFFFE);
                    m.sww(a5 + STATE, 0);
                    pc = 0x6962;
                    continue;
                }
                r.d[0] = m.srl(a5 + DEST);
                r.d[1] = r.d[0];
                let size = m.srl(r.a[0] + 0x1C);
                r.d[0] = r.d[0].wrapping_add(size);
                m.swb(a5 + CDC_DEST, 5);
                let d0 = r.d[0] as i32;
                let mut ok = true;
                if d0 >= 0x80000 {
                    m.swb(a5 + CDC_DEST, 4);
                    if d0 >= 0xFF8000 {
                        ok = false;
                    } else if (r.d[1] as i32) < 0xFF0000 {
                        m.swb(a5 + CDC_DEST, 7);
                        let v = m.srw(0xFF8002);
                        r.dw(1, v);
                        if v & 4 != 0 {
                            ok = d0 >= 0xC0000 && d0 < 0xE0000 && (m.srl(a5 + DEST) as i32) >= 0xC0000;
                        } else if v & 2 == 0 {
                            ok = false;
                        } else {
                            ok = d0 < 0xC0000 && (m.srl(a5 + DEST) as i32) >= 0x80000;
                        }
                    }
                }
                if !ok {
                    m.sww(a5 + STATUS, 0xFFFC);
                    m.sww(a5 + STATE, 0);
                    pc = 0x6962;
                    continue;
                }
                setup_read(m, r, a5, 0);
                m.swl(a5 + RET, 0x6C34);
                0x6E06
            }
            // ---- $6E06: sector reader with the CDC moving the data by DMA 
            0x6E06 => {
                m.sww(a5 + DONE, 0);
                m.sww(a5 + RETRIES, 0xA);
                0x6E16
            }
            0x6E16 => {
                r.a[0] = a5 + SECTOR;
                r.dw(0, 0x20);
                cdbios(m, r);
                expected_frame(m, r, a5);
                m.sww(a5 + TIMEOUT, 0x258);
                0x6E4A
            }
            0x6E4A => yield_at!(0x6E4E),
            0x6E4E => {
                r.dw(0, 0x8A);
                cdbios(m, r);
                if !r.c {
                    let v = m.srb(a5 + CDC_DEST);
                    m.swb(0xFF8004, v);
                    r.d[0] = m.srl(a5 + DEST) >> 3;
                    m.sww(0xFF800A, r.d[0] as u16);
                    r.dw(0, 0x8B);
                    cdbios(m, r);
                    let mut good = false;
                    if !r.c {
                        m.swl(a5 + HEADER, r.d[0]);
                        let v = m.srb(a5 + FRAME);
                        r.db(0, v);
                        good = v == m.srb(a5 + HEADER + 2);
                    }
                    if good {
                        next_frame(m, r, a5);
                        r.dw(0, 0x5FF);
                        let mut set;
                        loop {
                            set = m.stst(0xFF8004, 7);
                            if set || !r.dbf(0) {
                                break;
                            }
                        }
                        if set {
                            r.dw(0, 0x8D);
                            cdbios(m, r);
                            m.sww(a5 + TIMEOUT, 6);
                            m.sww(a5 + RETRIES, 0xA);
                            let v = m.srl(a5 + DEST).wrapping_add(0x800);
                            m.swl(a5 + DEST, v);
                            let v = m.srw(a5 + DONE).wrapping_add(1);
                            m.sww(a5 + DONE, v);
                            let v = m.srl(a5 + SECTOR).wrapping_add(1);
                            m.swl(a5 + SECTOR, v);
                            let v = m.srl(a5 + COUNT);
                            m.swl(a5 + COUNT, v.wrapping_sub(1));
                            if (v as i32 as i64) - 1 > 0 {
                                pc = 0x6E4E;
                                continue;
                            }
                            m.sww(a5 + STATUS, 0x64);
                            pc = 0x6F12;
                            continue;
                        }
                    }
                    if dec_bge(m, a5 + RETRIES) {
                        0x6E16
                    } else {
                        0x6F0C
                    }
                } else if dec_bge(m, a5 + TIMEOUT) {
                    0x6E4A
                } else if dec_bge(m, a5 + RETRIES) {
                    0x6E16
                } else {
                    0x6F0C
                }
            }
            0x6F0C => {
                m.sww(a5 + STATUS, 0xFF9C);
                0x6F12
            }
            0x6F12 | 0x7048 => {
                let v = m.srb(a5 + CDC_DEST);
                m.swb(0xFF8004, v);
                r.a[0] = m.srl(a5 + RET);
                r.a[0]
            }
            // ---- $6F20: sector reader; the sub CPU takes the data from the CDC itself
            0x6F20 => {
                m.sww(a5 + DONE, 0);
                m.sww(a5 + RETRIES, 0xA);
                0x6F30
            }
            0x6F30 => {
                let v = m.srb(a5 + CDC_DEST);
                m.swb(0xFF8004, v);
                expected_frame(m, r, a5);
                r.dw(0, 0x20);
                cdbios(m, r);
                m.sww(a5 + TIMEOUT, 0x258);
                0x6F68
            }
            0x6F68 => yield_at!(0x6F6C),
            0x6F6C => {
                r.dw(0, 0x8A);
                cdbios(m, r);
                if r.c {
                    if dec_bge(m, a5 + TIMEOUT) {
                        pc = 0x6F68;
                        continue;
                    }
                    pc = if dec_bge(m, a5 + RETRIES) { 0x6F30 } else { 0x7056 };
                    continue;
                }
                r.dw(0, 0x8B);
                cdbios(m, r);
                let mut good = false;
                if !r.c {
                    m.swl(a5 + HEADER, r.d[0]);
                    let v = m.srb(a5 + FRAME);
                    r.db(0, v);
                    good = v == m.srb(a5 + HEADER + 2);
                }
                if !good {
                    pc = if dec_bge(m, a5 + RETRIES) { 0x6F30 } else { 0x7056 };
                    continue;
                }
                r.dw(0, 0x7FF);
                let mut set;
                loop {
                    set = m.stst(0xFF8004, 6);
                    if set || !r.dbf(0) {
                        break;
                    }
                }
                if !set {
                    pc = if dec_bge(m, a5 + RETRIES) { 0x6F30 } else { 0x7056 };
                    continue;
                }
                if m.srb(a5 + CDC_DEST) == 2 {
                    // the main CPU takes the data: wait until the CDC says it is finished
                    m.sww(a5 + TIMEOUT, 6);
                    0x7064
                } else {
                    r.dw(0, 0x8C);
                    r.a[0] = m.srl(a5 + DEST);
                    r.a[1] = a5 + HEADER;
                    cdbios(m, r);
                    let mut good = false;
                    if !r.c {
                        let v = m.srb(a5 + FRAME);
                        r.db(0, v);
                        good = v == m.srb(a5 + HEADER + 2);
                    }
                    if !good {
                        pc = if dec_bge(m, a5 + RETRIES) { 0x6F30 } else { 0x7056 };
                        continue;
                    }
                    next_frame(m, r, a5);
                    0x7016
                }
            }
            0x7016 => {
                r.dw(0, 0x8D);
                cdbios(m, r);
                m.sww(a5 + TIMEOUT, 6);
                m.sww(a5 + RETRIES, 0xA);
                let v = m.srl(a5 + DEST).wrapping_add(0x800);
                m.swl(a5 + DEST, v);
                let v = m.srw(a5 + DONE).wrapping_add(1);
                m.sww(a5 + DONE, v);
                let v = m.srl(a5 + SECTOR).wrapping_add(1);
                m.swl(a5 + SECTOR, v);
                let v = m.srl(a5 + COUNT);
                m.swl(a5 + COUNT, v.wrapping_sub(1));
                if (v as i32 as i64) - 1 > 0 {
                    0x6F6C
                } else {
                    m.sww(a5 + STATUS, 0x64);
                    0x7048
                }
            }
            0x7056 => {
                m.sww(a5 + STATUS, 0xFF9C);
                0x7048
            }
            0x7064 => yield_at!(0x7068),
            0x7068 => {
                if m.stst(0xFF8004, 7) {
                    0x7016
                } else if dec_bge(m, a5 + TIMEOUT) {
                    0x7064
                } else {
                    0x7056
                }
            }
            n => panic!("file driver at ${:x}", n),
        };
    }
}

/// $707A: compares D1.w bytes at A1 and A2 (longs first). Registers are kept; returns equality in Z.
fn mem_cmp(m: &mut Machine, r: &mut Regs) {
    let (mut n, mut a1, mut a2) = (r.d[1] as u16, r.a[1], r.a[2]);
    loop {
        n = n.wrapping_sub(4);
        if (n as i16) < 0 {
            break;
        }
        let x = m.srl(a1);
        let y = m.srl(a2);
        a1 = a1.wrapping_add(4);
        a2 = a2.wrapping_add(4);
        if x != y {
            r.z = false;
            return;
        }
    }
    n = n.wrapping_add(4);
    loop {
        n = n.wrapping_sub(1);
        if (n as i16) < 0 {
            break;
        }
        let x = m.srb(a1);
        let y = m.srb(a2);
        a1 = a1.wrapping_add(1);
        a2 = a2.wrapping_add(1);
        if x != y {
            r.z = false;
            return;
        }
    }
    set_ccr(r, 4);
}

/// $709E: copies D1.w bytes from A1 to A2 (longs first). Registers are kept.
fn mem_copy(m: &mut Machine, r: &mut Regs) {
    let (mut n, mut a1, mut a2) = (r.d[1] as u16, r.a[1], r.a[2]);
    loop {
        n = n.wrapping_sub(4);
        if (n as i16) < 0 {
            break;
        }
        let v = m.srl(a1);
        m.swl(a2, v);
        a1 = a1.wrapping_add(4);
        a2 = a2.wrapping_add(4);
    }
    n = n.wrapping_add(4);
    loop {
        n = n.wrapping_sub(1);
        if (n as i16) < 0 {
            break;
        }
        let v = m.srb(a1);
        m.swb(a2, v);
        a1 = a1.wrapping_add(1);
        a2 = a2.wrapping_add(1);
    }
}

/// $6D9C (operation 9): finds the file named at A0 in the directory. Found: A0 = its entry, C clear.
fn fs_find(m: &mut Machine, r: &mut Regs) {
    let a5 = r.a[5];
    let a2 = r.a[2];
    r.d[1] = 0;
    r.a[1] = r.a[0];
    r.dw(0, 0xB);
    loop {
        let v = m.srb(r.a[1]);
        if v == 0 {
            break;
        }
        let v = m.srb(r.a[1]);
        if v == 0x3B {
            break;
        }
        let v = m.srb(r.a[1]);
        if v == 0x20 {
            break;
        }
        r.dw(1, (r.d[1] as u16).wrapping_add(1));
        r.a[1] = r.a[1].wrapping_add(1);
        if !r.dbf(0) {
            break;
        }
    }
    let n = m.srw(a5 + ENTRIES);
    r.dw(0, n);
    r.a[1] = r.a[0];
    r.a[0] = a5 + DIRECTORY;
    r.a[2] = 0x6DFA; // the root directory's own name
    mem_cmp(m, r);
    if r.z {
        r.c = false;
    } else {
        r.a[2] = r.a[0];
        r.dw(0, (r.d[0] as u16).wrapping_sub(1));
        loop {
            mem_cmp(m, r);
            if r.z {
                r.d[0] = 1;
                r.a[0] = r.a[2];
                r.c = false;
                break;
            }
            r.a[2] = r.a[2].wrapping_add(0x20);
            if !r.dbf(0) {
                set_ccr(r, 1);
                break;
            }
        }
    }
    r.a[2] = a2;
}

/// $6C5C (operation 2): C set while busy. When done, D0 = status and D1 = file size or sectors read.
fn fs_status(m: &mut Machine, r: &mut Regs) {
    let a5 = r.a[5];
    if m.srw(a5 + STATE) != 0 {
        set_ccr(r, 1);
        return;
    }
    let v = m.srw(a5 + STATUS);
    r.dw(0, v);
    if v == 0x64 {
        r.d[1] = m.srl(a5 + SIZE);
    } else if v == 0xFFFD {
        let n = m.srw(a5 + DONE);
        r.dw(1, n);
    }
    set_ccr(r, 0);
}

/// $6C92 (operation 4): starts a host read of the file named at A0.
fn fs_start_host(m: &mut Machine, r: &mut Regs) {
    let a5 = r.a[5];
    let a2 = r.a[2];
    r.a[1] = r.a[0];
    r.a[2] = a5 + NAME;
    r.d[1] = 0;
    r.dw(0, 0xB);
    loop {
        r.dw(1, (r.d[1] as u16).wrapping_add(1));
        let v = m.srb(r.a[0]);
        r.a[0] = r.a[0].wrapping_add(1);
        if v == 0 || !r.dbf(0) {
            break;
        }
    }
    let mut same = true;
    if m.srb(r.a[0]) != 0 {
        mem_cmp(m, r);
        same = r.z;
    }
    if same {
        mem_copy(m, r);
        let v = m.srb(r.a[0]);
        m.swb(a5 + NAME_END, v);
        m.sww(a5 + STATE, 2);
        set_ccr(r, 0);
    } else {
        set_ccr(r, 1);
    }
    r.a[2] = a2;
}

/// $6CCE / $6CF0 (operations 5, 6): starts a read of the file named at A0 to A1.
fn fs_start_read(m: &mut Machine, r: &mut Regs, op: u16) {
    let a5 = r.a[5];
    let a2 = r.a[2];
    m.swl(a5 + DEST, r.a[1]);
    r.a[1] = r.a[0];
    r.a[2] = a5 + NAME;
    r.dw(1, 0xC);
    mem_copy(m, r);
    m.sww(a5 + STATE, op);
    set_ccr(r, 0);
    r.a[2] = a2;
}

/// $6D12 (operation 7): lists directory entries matching the name at A0 ('*' ends the name) to A1.
/// D1 = number to skip (high word) and to return (low word); returns how many in D0.
/// When an entry doesn't match, the next one is compared for $20 bytes rather than the name's length: the
/// original swaps D1 once per pass and once more per copy, so a failed compare leaves the halves exchanged.
fn fs_list(m: &mut Machine, r: &mut Regs) {
    let a5 = r.a[5];
    let saved = (r.d[2], r.d[3], r.d[4], r.d[5], r.a[2], r.a[3]);
    r.dw(3, r.d[1] as u16);
    r.d[1] = r.d[1].rotate_left(16);
    r.dw(4, r.d[1] as u16);
    r.a[2] = r.a[0];
    r.d[2] = 0;
    r.dw(0, 0xB);
    loop {
        let v = m.srb(r.a[2]);
        if v == 0x2A {
            break;
        }
        let v = m.srb(r.a[2]);
        r.a[2] = r.a[2].wrapping_add(1);
        if v == 0 {
            break;
        }
        r.dw(2, (r.d[2] as u16).wrapping_add(1));
        if !r.dbf(0) {
            break;
        }
    }
    r.a[3] = r.a[1];
    r.a[1] = r.a[0];
    r.a[2] = a5 + DIRECTORY;
    let n = m.srw(a5 + ENTRIES);
    r.dw(5, n);
    if n == 0 {
        r.dw(0, 0xFFFF);
        set_ccr(r, 1);
    } else {
        r.dw(5, n.wrapping_sub(1));
        r.d[0] = 0;
        r.dw(1, r.d[2] as u16);
        r.d[1] = r.d[1].rotate_left(16);
        r.dw(1, 0x20);
        loop {
            r.d[1] = r.d[1].rotate_left(16);
            let mut copy = true;
            if r.d[1] as u16 != 0 {
                mem_cmp(m, r);
                if !r.z {
                    copy = false;
                } else if (r.d[4] as u16 as i16) > 0 {
                    r.dw(4, (r.d[4] as u16).wrapping_sub(1));
                    copy = false;
                }
            }
            if copy {
                r.d[1] = r.d[1].rotate_left(16);
                // exg a2,a1 / exg a2,a3: entry -> a1, destination -> a2, name -> a3
                let (name, entry, dest) = (r.a[1], r.a[2], r.a[3]);
                r.a[1] = entry;
                r.a[2] = dest;
                r.a[3] = name;
                mem_copy(m, r);
                r.a[1] = name;
                r.a[2] = entry;
                r.a[3] = dest.wrapping_add(0x20);
                r.dw(0, (r.d[0] as u16).wrapping_add(1));
                r.dw(3, (r.d[3] as u16).wrapping_sub(1));
            }
            r.a[2] = r.a[2].wrapping_add(0x20);
            r.c = false;
            if (r.d[3] as u16 as i16) <= 0 || !r.dbf(5) {
                break;
            }
        }
    }
    r.d[2] = saved.0;
    r.d[3] = saved.1;
    r.d[4] = saved.2;
    r.d[5] = saved.3;
    r.a[2] = saved.4;
    r.a[3] = saved.5;
}

/// $6910: the file driver's entry. A6 = work area, D0.w = operation, result in C.
pub fn fs_call(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("fs_call", super::cycles::FS_CALL);
    fs_call_own(m, r);
    m.sub_leave("fs_call", caller);
}

fn fs_call_own(m: &mut Machine, r: &mut Regs) {
    let saved_a5 = r.a[5];
    r.a[5] = r.a[6];
    let a5 = r.a[5];
    let op = r.d[0] as u16;
    r.dw(0, op.wrapping_mul(4));
    match op {
        0 => {
            r.a[0] = 0x6962;
            m.swl(a5 + RESUME, r.a[0]);
            // the last `move.w #0` leaves Z set and C clear
            m.sww(a5 + STATE, 0);
            move_flags(r, 0, false);
        }
        1 => {
            r.a[0] = m.srl(a5 + RESUME);
            fs_run(m, r, r.a[0]);
            // every yield leaves through $6986, whose `move.l` of the resume address clears C
            move_flags(r, 1, false);
        }
        2 => fs_status(m, r),
        3 => {
            m.sww(a5 + STATE, 1);
            move_flags(r, 1, false);
        }
        4 => fs_start_host(m, r),
        5 => fs_start_read(m, r, 3),
        6 => fs_start_read(m, r, 4),
        7 => fs_list(m, r),
        8 => {
            let v = m.srw(a5 + ENTRIES);
            r.dw(0, v);
            move_flags(r, v, v & 0x8000 != 0);
        }
        9 => fs_find(m, r),
        n => panic!("file driver operation {:x}", n),
    }
    r.a[5] = saved_a5;
}

/// The condition codes a `move` leaves: N and Z from the value moved, V and C clear, X as it was.
fn move_flags(r: &mut Regs, v: u16, negative: bool) {
    r.n = negative;
    r.z = v == 0;
    r.v = false;
    r.c = false;
}

/// $711C: settling delay after a PCM register write.
fn pcm_delay(m: &mut Machine) {
    m.sub_delay(41 * 10);
}

/// $712C: clears all 16 banks of PCM wave RAM.
fn pcm_clear(m: &mut Machine, r: &mut Regs) {
    let mut d5 = 0u32;
    for _ in 0..16 {
        m.swb(r.a[1] + 0xF, ((d5 as u16 >> 12) as u8).wrapping_add(0x80));
        pcm_delay(m);
        let mut a0 = 0xFF2000u32;
        for _ in 0..0x1000 {
            m.sww(a0, 0);
            a0 += 2;
        }
        d5 = (d5 as u16).wrapping_add(0x1000) as u32;
    }
}

/// $70BA: stops PCM and clears the sound driver's work area.
pub fn sound_init(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sound_init", super::cycles::SOUND_INIT);
    sound_init_own(m, r);
    m.sub_leave("sound_init", caller);
}

fn sound_init_own(m: &mut Machine, r: &mut Regs) {
    let (a0, a1) = (r.a[0], r.a[1]);
    r.a[1] = 0xFF0000;
    m.swb(r.a[1] + 0xF, 0x80);
    pcm_delay(m);
    m.swb(r.a[1] + 0x11, 0xFF);
    pcm_delay(m);
    let mut p = 0x7F800u32;
    for _ in 0..0x200 {
        m.swl(p, 0);
        p += 4;
    }
    m.swb(0x7F802, 0xFF);
    m.swb(0x7F803, 0xFF);
    m.swb(0x7F817, 0xFF);
    m.swb(0x7F819, 0xFF);
    m.swb(0x7FA07, 4);
    pcm_clear(m, r);
    r.a[0] = a0;
    r.a[1] = a1;
}

/// $602E: SP_init. Waits for the main CPU to hand over the Word RAM and answer the flag.
pub fn sp_init(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sp_init", super::cycles::SP_INIT);
    sp_init_own(m, r);
    m.sub_leave("sp_init", caller);
}

fn sp_init_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0xFF8020;
    for _ in 0..8 {
        m.sww(r.a[0], 0);
        r.a[0] += 2;
    }
    r.d[0] = 0xFFFF;
    m.sww(0xFF800E, 0);
    m.sclr(0xFF8003, 2);
    while !m.stst(0xFF8003, 1) {}
    r.a[0] = 0xFF800F;
    m.sset(r.a[0], 0);
    while !m.stst(r.a[0] - 1, 0) {}
    r.a[0] = 0x7800;
    r.d[1] = 0;
    for _ in 0..0x970 {
        m.swl(r.a[0], 0);
        r.a[0] += 4;
    }
    r.dw(0, 0xFFFF);
    sound_init(m, r);
    m.sww(0x7842, 0xFFFF);
    m.swl(0x90C0, 0x8FF0);
    m.swb(0x9B44, 0);
    r.a[6] = FS_WORK;
    r.dw(0, 0);
    fs_call(m, r);
    r.dw(0, 3);
    fs_call(m, r);
}

/// $60A8: SP_main. The game's main loop starts once the boot sequence has reached state 6.
pub fn sp_main(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sp_main", super::cycles::SP_MAIN);
    sp_main_own(m, r);
    m.sub_leave("sp_main", caller);
}

fn sp_main_own(m: &mut Machine, r: &mut Regs) {
    loop {
        if m.srb(0xFF802F) != 0 {
            continue;
        }
        if m.srw(0x7840) == 6 {
            break;
        }
    }
    call_sub(m, r, 0xD47C);
}

/// $60BE: the level 2 interrupt (the main CPU's V-INT), by way of the BIOS.
pub fn sp_int2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("sp_int2", super::cycles::SP_INT2);
    sp_int2_own(m, r);
    m.sub_leave("sp_int2", caller);
}

fn sp_int2_own(m: &mut Machine, r: &mut Regs) {
    if !m.stst(0xFF800E, 1) {
        m.sww(0x7864, 1);
        if m.srb(0x78C2) == 0 {
            r.a[6] = FS_WORK;
            r.dw(0, 1);
            fs_call(m, r);
        }
        if m.srb(0x784C) != 0 {
            return;
        }
        if m.srw(0x7840) == 6 {
            if m.srw(0x7854) != 0 {
                return;
            }
            m.sww(0x7854, 1);
        }
        m.swb(0x784C, 1);
        let v = m.srw(0x7848).wrapping_add(1);
        m.sww(0x7848, v);
        boot_state(m, r);
        m.swb(0x784C, 0);
    } else {
        if m.srw(0x7840) != 6 || m.srw(0x784C) != 0 || m.srw(0x7854) == 0 {
            return;
        }
        m.sww(0x7854, 0);
        m.swb(0x784D, 1);
        call_sub(m, r, 0xD482);
        m.swb(0x784D, 0);
        loop {
            m.sset(0xFF8003, 0);
            if !m.stst(0xFF8003, 0) {
                continue;
            }
            if m.stst(0xFF8003, 0) {
                break;
            }
        }
    }
}

/// $62AC: starts a DMA read of file table entry D1.w to A1. A missing file stops the machine.
fn load_file(m: &mut Machine, r: &mut Regs) {
    r.a[6] = FS_WORK;
    let idx = (r.d[1] as u16) << 4;
    r.dw(1, idx);
    let (d1, a1) = (r.d[1], r.a[1]);
    r.dw(0, 9);
    r.a[0] = 0x62FA + idx as u32;
    fs_call(m, r);
    if r.c {
        hang(m);
    }
    r.d[1] = d1;
    r.a[1] = a1;
    r.dw(0, 6);
    r.a[0] = 0x62FA + idx as u32;
    fs_call(m, r);
}

/// `lea $A400,a6` `moveq #2,d0` `jsr $6910`: C set while the driver is busy.
fn fs_poll(m: &mut Machine, r: &mut Regs) {
    r.a[6] = FS_WORK;
    r.dw(0, 2);
    fs_call(m, r);
}

/// $6224: next boot state.
fn boot_next(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7840).wrapping_add(1);
    r.dw(7, v);
    m.sww(0x7840, v);
    m.sww(0x7860, 0);
}

/// $6156: one step of the boot sequence, once per level 2 interrupt.
pub fn boot_state(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("boot_state", super::cycles::BOOT_STATE);
    boot_state_own(m, r);
    m.sub_leave("boot_state", caller);
}

fn boot_state_own(m: &mut Machine, r: &mut Regs) {
    let n = m.srw(0x7840) << 2;
    r.dw(0, n);
    r.a[0] = m.srl(0x6162u32.wrapping_add(n as i16 as i32 as u32));
    match r.a[0] {
        // the root directory was requested by SP_init
        0x617E => {
            fs_poll(m, r);
            if r.c {
                return;
            }
            if r.d[0] as u16 != 0x64 {
                hang(m); // $62E6 "FILE NOT FOUND"
            }
            boot_next(m, r);
        }
        // file $35 to Word RAM, then the main CPU's overlay into its place in Word RAM
        0x619C => {
            m.sww(0x7858, 0x400);
            m.sww(0x785A, 0x400);
            while !m.stst(0xFF8003, 1) {}
            r.dw(1, 0x35);
            r.a[1] = 0x80000;
            load_file(m, r);
            let v = m.srw(0xB6440);
            m.sww(0x78C8, v);
            r.a[0] = 0x7300;
            r.a[1] = 0xB7800;
            r.dw(0, 0xFFFF);
            for _ in 0..0xB4 {
                let v = m.srl(r.a[0]);
                m.swl(r.a[1], v);
                r.a[0] += 4;
                r.a[1] += 4;
            }
            m.sset(0xFF800F, 6);
            boot_next(m, r);
        }
        // file $60 (SUBCODE) to $D400
        0x61E0 => {
            fs_poll(m, r);
            if r.c {
                return;
            }
            r.dw(1, 0x60);
            r.a[1] = 0xD400;
            load_file(m, r);
            boot_next(m, r);
        }
        0x6202 => {
            fs_poll(m, r);
            if r.c {
                return;
            }
            boot_next(m, r);
        }
        // file $38 to $50000
        0x6216 => {
            r.dw(1, 0x38);
            r.a[1] = 0x50000;
            load_file(m, r);
            boot_next(m, r);
        }
        // then file $36 to $55000
        0x6236 => {
            match m.srw(0x7860) {
                0 => {
                    fs_poll(m, r);
                    if !r.c {
                        let v = m.srw(0x7860).wrapping_add(1);
                        m.sww(0x7860, v);
                    }
                }
                1 => {
                    r.dw(1, 0x36);
                    r.a[1] = 0x55000;
                    load_file(m, r);
                    let v = m.srw(0x7860).wrapping_add(1);
                    m.sww(0x7860, v);
                }
                2 => {
                    fs_poll(m, r);
                    if !r.c {
                        let v = m.srw(0x7860).wrapping_add(1);
                        m.sww(0x7860, v);
                    }
                }
                _ => {
                    m.sset(0xFF800F, 2);
                    boot_next(m, r);
                }
            }
        }
        0x6296 => call_sub(m, r, 0xD404),
        a => panic!("boot state ${:x}", a),
    }
}

pub const TABLE: &[Native] = &[
    Native { pc: 0x602E, name: "sp_init", f: sp_init, flags: 0, blocking: true },
    Native { pc: 0x60A8, name: "sp_main", f: sp_main, flags: 0, blocking: true },
    Native { pc: 0x60BE, name: "sp_int2", f: sp_int2, flags: 0, blocking: true },
    Native { pc: 0x6156, name: "boot_state", f: boot_state, flags: 0, blocking: true },
    Native { pc: 0x6910, name: "fs_call", f: fs_call, flags: C, blocking: false },
    Native { pc: 0x602A, name: "fs_call_slot", f: fs_call, flags: C, blocking: false },
    Native { pc: 0x70BA, name: "sound_init", f: sound_init, flags: 0, blocking: false },
];
