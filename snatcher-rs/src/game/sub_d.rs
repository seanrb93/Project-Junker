//! Sub CPU program, $10CBE up to $12030. From $11E6A on the range holds only data, read by later code.
//!
//! Routines keep the 68k entry address in their name. `movem.l dN,-(a7)` ... `movem.l (a7)+,dN` pairs are Rust
//! locals; none of this code addresses the stack otherwise.

use super::{call_sub, Native, C, S, Z};
use crate::cpu::Regs;
use crate::hw::Machine;

/// `(aN,dM.w)`: `a` plus the sign-extended low word of `d`.
#[inline]
fn ix(a: u32, d: u32) -> u32 {
    a.wrapping_add(d as u16 as i16 as i32 as u32)
}

/// `addq.b`/`subq.b` on memory: returns the new value.
fn add_b(m: &mut Machine, a: u32, n: u8) -> u8 {
    let v = m.srb(a).wrapping_add(n);
    m.swb(a, v);
    v
}

/// `move.b a,b` between memory.
fn copy_b(m: &mut Machine, from: u32, to: u32) {
    let v = m.srb(from);
    m.swb(to, v);
}

/// `tst.b $9B44` / `bne` spin.
fn wait_9b44(m: &mut Machine) {
    while m.srb(0x9B44) != 0 {}
}

/// `clr.w $9B40`, `move.b #1,$9B44` and the spin.
fn flush_9b40(m: &mut Machine) {
    m.sww(0x9B40, 0);
    m.swb(0x9B44, 1);
    wait_9b44(m);
}

/// $10DE4 and $112D0: the same loop in both places, D1.b counting from 0. Ends on $FF from $10E5A or at $10CBC.
fn entries_loop(m: &mut Machine, r: &mut Regs) {
    r.db(1, 0);
    loop {
        let d1 = r.d[1];
        r.db(0, d1 as u8);
        s_10e5a(m, r);
        r.d[1] = d1;
        let v = r.d[0] as u8;
        if v == 0xFF {
            break;
        }
        if v != 0x80 {
            s_10f3c(m, r);
            s_10f5c(m, r);
        }
        r.db(1, (r.d[1] as u8).wrapping_add(1));
        let lim = m.srb(0x10CBC);
        if (r.d[1] as u8) >= lim {
            break;
        }
    }
}

/// $10CBE: does nothing when $971A.w is 2. Otherwise sets the bytes at $10CB8-$10CBC and the variables at $96E0 etc.
pub fn s_10cbe(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_10cbe", super::cycles::S_10CBE);
    s_10cbe_own(m, r);
    m.sub_leave("s_10cbe", caller);
}

fn s_10cbe_own(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x971A) == 2 {
        return;
    }
    if m.hint_menus || m.load_menu {
        hint_item(m);
    }
    m.swb(0x10CB8, 6);
    m.swb(0x10CB9, 5);
    m.swb(0x10CBA, 2);
    m.swb(0x10CBB, 3);
    m.swb(0x10CBC, 7);
    if m.srb(0x7893) != 0 {
        m.swb(0x10CB8, 5);
        m.swb(0x10CB9, 4);
        m.swb(0x10CBA, 3);
        m.swb(0x10CBB, 4);
        m.swb(0x10CBC, 6);
    }
    s_1130a(m, r);
    call_sub(m, r, 0x13D1C);
    call_sub(m, r, 0xD4AC);
    m.sww(0x971C, 0);
    let v = m.srb(0x79FF);
    r.db(0, v);
    if v >= 2 {
        s_113a0(m, r);
        return;
    }
    m.swb(0x96E0, 0xFC);
    m.swb(0x96E1, 0);
    m.swb(0x96E2, 0xF9);
    m.swb(0x96E3, 1);
    m.swb(0x96E4, 0xFE);
    m.swb(0x96E5, 4);
    m.swb(0x96E6, 0xFB);
    m.swb(0x9709, 0xFF);
    m.swb(0x9715, 0);
    let mut two = m.srb(0x9853) == 8;
    if !two && m.srb(0x7893) != 0 && m.srb(0x9853) == 7 {
        m.swb(0x10CBA, 2);
        m.swb(0x10CBB, 3);
        two = true;
    }
    if two {
        m.swb(0x9715, 1);
        s_10f84(m, r);
        if r.z {
            let v = m.srb(0x10CB8);
            r.db(6, v);
            let v = m.srb(0x9716);
            r.db(5, v);
            if (r.d[5] as u8) >= (r.d[6] as u8) {
                m.swb(0x9715, 2);
                let v = m.srb(0x10CB9);
                r.db(6, v);
                add_b(m, 0x9716, (r.d[6] as u8).wrapping_neg());
            }
        }
    }
    entries_loop(m, r);
    m.swb(0x9712, r.d[1] as u8);
    if m.srb(0x9715) == 2 {
        copy_b(m, 0x10CBC, 0x9712);
    }
    m.swb(0x79F4, 0);
    s_10f84(m, r);
    if !r.z {
        r.d[0] = 0;
    } else {
        r.db(1, (r.d[1] as u8).wrapping_sub(1));
        let v = m.srb(0x9716);
        if (r.d[1] as u8) >= v {
            let v = m.srb(0x9716);
            r.db(0, v);
        }
        r.db(1, (r.d[1] as u8).wrapping_add(1));
    }
    m.swb(0x9710, r.d[0] as u8);
    m.swb(0x9711, r.d[0] as u8);
    s_10f90(m, r);
}

/// $10EA4: `bsr $10F62`, D0.b = $80.
fn s_10ea4(m: &mut Machine, r: &mut Regs) {
    s_10f62(m, r);
    r.db(0, 0x80);
}

/// $10EB2: looks up D0 in the list at $9852, and copies the $1E000 data found there to $96E9. `saved` is the D0 pushed
/// at entry to $10E5A, which comes back at the end.
fn s_10eb2(m: &mut Machine, r: &mut Regs, saved: u32) {
    r.a[0] = 0x9852;
    call_sub(m, r, 0x107DC);
    if r.z {
        r.d[0] = saved;
        r.db(0, 0xFF);
        return;
    }
    r.dw(1, 0x20);
    r.a[0] = 0x1E000;
    r.a[0] = ix(r.a[0], r.d[7]);
    r.a[1] = 0x96E9;
    let mut ended = false;
    loop {
        let v = m.srb(r.a[0]);
        r.a[0] = r.a[0].wrapping_add(1);
        m.swb(r.a[1], v);
        r.a[1] = r.a[1].wrapping_add(1);
        if m.srb(r.a[0].wrapping_sub(1)) == 0xFF {
            ended = true;
            break;
        }
        if !r.dbf(1) {
            break;
        }
    }
    if !ended {
        m.swb(0x970F, 0xFF);
    }
    r.d[0] = saved;
}

/// $10E5A: D0.b = entry. Returns D0.b = $80 when one of the three data blocks at $10EFA was sent, $FF when the entry
/// is not in the list, otherwise D0 as it came in.
pub fn s_10e5a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_10e5a", super::cycles::S_10E5A);
    s_10e5a_own(m, r);
    m.sub_leave("s_10e5a", caller);
}

fn s_10e5a_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x9715) == 0 {
        let saved = r.d[0];
        s_10eb2(m, r, saved);
        return;
    }
    if m.srb(0x9715) == 1 {
        if (r.d[0] as u8) != m.srb(0x10CB8) {
            let saved = r.d[0];
            s_10eb2(m, r, saved);
            return;
        }
        r.a[0] = 0x10F10;
        if m.srb(0x7893) != 0 {
            r.a[0] = 0x10F26;
        }
        s_10ea4(m, r);
        return;
    }
    let saved = r.d[0];
    let v = m.srb(0x10CB9);
    r.db(0, (r.d[0] as u8).wrapping_add(v));
    let v = m.srb(0x10CB9);
    if (r.d[0] as u8) != v {
        s_10eb2(m, r, saved);
        return;
    }
    r.d[0] = saved;
    r.a[0] = 0x10EFA;
    s_10ea4(m, r);
}

/// $10F3C: $96E7 = $10, $96E8 = D0.b * 9. Registers are kept.
pub fn s_10f3c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_10f3c", super::cycles::S_10F3C);
    s_10f3c_own(m, r);
    m.sub_leave("s_10f3c", caller);
}

fn s_10f3c_own(m: &mut Machine, r: &mut Regs) {
    m.swb(0x96E7, 0x10);
    let d0 = (r.d[0] & 0xFF).wrapping_mul(9);
    m.swb(0x96E8, d0 as u8);
}

/// $10F5C: $10F62 with A0 = $96E0.
pub fn s_10f5c(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_10f5c", super::cycles::S_10F5C);
    s_10f5c_own(m, r);
    m.sub_leave("s_10f5c", caller);
}

fn s_10f5c_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x96E0;
    s_10f62(m, r);
}

/// $10F62: calls $13DEC with A0, flushes $9B40 and waits at $D4AC.
pub fn s_10f62(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_10f62", super::cycles::S_10F62);
    s_10f62_own(m, r);
    m.sub_leave("s_10f62", caller);
}

fn s_10f62_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x13DEC);
    flush_9b40(m);
    call_sub(m, r, 0xD4AC);
}

/// $10F84: D0.b = $9893, Z set when it is 0.
pub fn s_10f84(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_10f84", super::cycles::S_10F84);
    s_10f84_own(m, r);
    m.sub_leave("s_10f84", caller);
}

fn s_10f84_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(0x9893);
    r.db(0, v);
    r.n = v & 0x80 != 0;
    r.z = v == 0;
    r.v = false;
    r.c = false;
}

/// $10F90
pub fn s_10f90(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_10f90", super::cycles::S_10F90);
    s_10f90_own(m, r);
    m.sub_leave("s_10f90", caller);
}

fn s_10f90_own(m: &mut Machine, r: &mut Regs) {
    m.swb(0x96E5, 4);
    let v = m.srb(0x9711);
    r.db(0, v);
    s_10e5a(m, r);
    if (r.d[0] as u8) != 0x80 {
        s_10f3c(m, r);
        s_10f5c(m, r);
    }
    m.sww(0x7A06, 0x10);
    r.d[0] = m.srb(0x9710) as u32;
    r.d[0] = (r.d[0] & 0xFFFF).wrapping_mul(9);
    r.dw(0, (r.d[0] as u16).wrapping_add(0x8F));
    if m.srb(0x7893) != 0 {
        r.dw(0, (r.d[0] as u16).wrapping_add(0x10));
    }
    m.sww(0x7A0A, r.d[0] as u16);
    m.swb(0x96E5, 1);
    let v = m.srb(0x9710);
    r.db(0, v);
    s_10e5a(m, r);
    if (r.d[0] as u8) != 0x80 {
        s_10f3c(m, r);
        s_10f5c(m, r);
    }
    copy_b(m, 0x9710, 0x9711);
    m.swb(0x7A25, 0);
}

/// Whether it's time for an auto-save, given the play clock in seconds: every 10 minutes of play.
fn auto_save_due(last: &mut Option<u32>, now: u32) -> bool {
    const EVERY: u32 = 10 * 60;
    match *last {
        Some(t) if now >= t + EVERY => {
            *last = Some(now);
            true
        }
        // the clock went back: an earlier save has been loaded
        Some(t) if now < t => {
            *last = Some(now);
            false
        }
        Some(_) => false,
        None => {
            *last = Some(now);
            false
        }
    }
}

/// The port's auto-save, at the top of the command menu's loop. Only where the menu offers USE METAL GEAR, whose own menu
/// is where the player saves from, so only where the game itself could be saved. $14F12 packs the state as the script's save
/// does, naming the script block to enter again on loading. The count of saves at $9C00 is the player's and doesn't go up.
fn auto_save(m: &mut Machine, r: &mut Regs) {
    const LEN: usize = 0x1C0;
    let count = m.prg_ram[0x9853] as usize;
    let at_metal_gear = (0..count.min(8)).any(|i| {
        let off = u16::from_be_bytes([m.prg_ram[0x9854 + i * 2], m.prg_ram[0x9855 + i * 2]]) as usize;
        m.prg_ram.get(0x1E000 + off..0x1E000 + off + 15) == Some(b"USE METAL GEAR\xFF".as_slice())
    });
    if !at_metal_gear {
        return;
    }
    // the play clock at $79EA: hours, minutes, seconds, in BCD. It stands still in the title and options, and comes back
    // with a loaded save, so a game just loaded isn't saved again straight away.
    let bcd = |b: u8| (b >> 4) as u32 * 10 + (b & 0xF) as u32;
    let now = bcd(m.prg_ram[0x79EA]) * 3600 + bcd(m.prg_ram[0x79EB]) * 60 + bcd(m.prg_ram[0x79EC]);
    if !auto_save_due(&mut m.auto_save_clock, now) && !m.save_now {
        return;
    }
    m.auto_save_clock = Some(now);
    let Some(slot) = m.brm.auto_save_slot(m.auto_save_slot) else {
        return;
    };
    let keep = r.clone();
    call_sub(m, r, 0x14F12);
    *r = keep;
    let mut data = m.prg_ram[0x9C00..0x9C00 + LEN].to_vec();
    // $9C00 still holds nothing if the player has never saved: the first save would make it 1
    data[0] = data[0].max(1);
    m.brm.write_auto_save(slot, data);
    m.save_now = false;
    // what $103FC's end leaves, so that the game's own save menu shows this slot as used
    m.sset(0x78B6, (slot & 7) as u8);
    m.sww(0x79E2 + slot as u32 * 2, 1);
}

/// The port's items in the game's own menus: a hint, from Metal Gear or from Gillian, and loading a save.
pub const HINT_METAL_GEAR: u8 = 1;
pub const HINT_GILLIAN: u8 = 2;
pub const HINT_LOAD: u8 = 3;
/// Where the items' words are put: memory past the end of SUBCODE that nothing uses, in reach of the menu's offsets
/// (signed words from $1E000).
const HINT_WORDS: u32 = 0x1A400;

/// The port's items, added to the end of the menu about to be drawn ($9853 items, their text at $1E000 + the words at
/// $9854): LOAD (while there's a save, `load_menu`) and HINT (with hints, `hint_menus`) in Metal Gear's own menu, one
/// with VIDEOPHONE, SAVE or TURN ON LIGHT; THINK where USE METAL GEAR would be, at the end of a place's commands
/// ($9893 = 0, with MOVE, LOOK, ASK and the like) when he isn't there; never in the save-or-not and continue-or-finish
/// questions. Only while the menu has fewer than seven, so the game's paging never comes into it; once each. Choosing
/// one is caught in the menu's loop ($11004) and never reaches the script.
fn hint_item(m: &mut Machine) {
    m.hint_item.clear();
    let n = m.srb(0x9853) as usize;
    if n == 0 {
        return;
    }
    let text = |m: &mut Machine, i: usize| -> Vec<u8> {
        let off = m.srw(0x9854 + 2 * i as u32);
        let at = ix(0x1E000, off as u32);
        (0..24).map(|k| m.srb(at + k)).take_while(|&b| b != 0xFF).collect()
    };
    let items: Vec<Vec<u8>> = (0..n).map(|i| text(m, i)).collect();
    let has = |w: &[u8]| items.iter().any(|t| t == w);
    // not the save-or-not question, nor the continue-or-finish one after it
    let question = has(b"DON'T SAVE") || has(b"CONTINUE GAME") || has(b"FINISH");
    // a place's own commands, the menu USE METAL GEAR is at the end of when he's there
    let place = [&b"MOVE"[..], b"LOOK", b"INVESTIGATE", b"ASK", b"TALK", b"SHOW", b"POSSESSIONS", b"KNOCK", b"LISTEN", b"SMELL", b"CALL"].iter().any(|w| has(w));
    let mut wanted: Vec<(&[u8], u8)> = Vec::new();
    if !question && (has(b"VIDEOPHONE") || has(b"SAVE") || has(b"TURN ON LIGHT")) {
        if m.load_menu {
            wanted.push((b"LOAD", HINT_LOAD));
        }
        if m.hint_menus {
            wanted.push((b"HINT", HINT_METAL_GEAR));
        }
    } else if !question && place && m.srb(0x9893) == 0 && !has(b"USE METAL GEAR") && m.hint_menus {
        wanted.push((b"THINK", HINT_GILLIAN));
    }
    for (word, what) in wanted {
        let at = HINT_WORDS + 0x10 * (what as u32 - 1);
        for (k, &b) in word.iter().chain([0xFFu8].iter()).enumerate() {
            m.swb(at + k as u32, b);
        }
        let off = (at as i32 - 0x1E000) as u16;
        let n = m.srb(0x9853) as usize;
        // already there, if the menu's being drawn again
        let i = match (0..n).find(|&i| m.srw(0x9854 + 2 * i as u32) == off) {
            Some(i) => i,
            None if n < 7 => {
                m.sww(0x9854 + 2 * n as u32, off);
                m.swb(0x9853, n as u8 + 1);
                n
            }
            None => continue,
        };
        m.hint_item.push((i as u8 + 1, what));
    }
}

/// $11004
pub fn s_11004(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11004", super::cycles::S_11004);
    s_11004_own(m, r);
    m.sub_leave("s_11004", caller);
}

fn s_11004_own(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x971A) == 2 {
        s_11aa8(m, r);
    } else {
        if m.srw(0x79FE) < 2 {
            r.d[0] = if m.srb(0x7893) != 0 { 0x12 } else { 0xD };
            call_sub(m, r, 0xF3F8);
            call_sub(m, r, 0xD4AC);
            call_sub(m, r, 0xD4AC);
            while m.srw(0x788C) == 0 {}
            m.swb(0x9717, 0);
        }
        m.swb(0x7A25, 0);
        m.sww(0x7A00, 1);
        s_11496(m, r);
        call_sub(m, r, 0xD4AC);
        if m.auto_save {
            auto_save(m, r);
        }
        loop {
            // asked for while the menu waits
            if m.save_now && m.auto_save {
                auto_save(m, r);
            }
            s_11078(m, r);
            if m.srb(0xFF802F) != 0 {
                break;
            }
            // the port's hint item: the host shows the hint, and the menu carries on
            let chosen = m.srb(0x79F4);
            if let Some(&(_, what)) = m.hint_item.iter().find(|h| chosen != 0 && h.0 == chosen) {
                m.swb(0x79F4, 0);
                m.hint_request = Some(what);
                continue;
            }
            if m.srb(0x79F4) != 0 {
                break;
            }
        }
    }
    m.swb(0x7A25, 3);
    s_11dce(m, r);
}

/// $11078
pub fn s_11078(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11078", super::cycles::S_11078);
    s_11078_own(m, r);
    m.sub_leave("s_11078", caller);
}

fn s_11078_own(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x79FE) == 1 {
        call_sub(m, r, 0x10846);
        s_10f84(m, r);
        if r.z && m.stst(0x7990, 4) {
            return;
        }
    } else if m.srw(0x79FE) >= 2 {
        call_sub(m, r, 0xD4AC);
        s_11b7a(m, r);
        s_110b0(m, r);
        s_11684(m, r);
        return;
    }
    s_110b0(m, r);
    s_11150(m, r);
}

/// $110F8, $11112, $1112C: D0.w = $7848, D1.b = $9714, D0.b = (D0.b ^ D1.b) & mask. True when that is not zero.
fn s_masked(m: &mut Machine, r: &mut Regs, mask: u8) -> bool {
    let v = m.srw(0x7848);
    r.dw(0, v);
    let v = m.srb(0x9714);
    r.db(1, v);
    r.db(0, r.d[0] as u8 ^ r.d[1] as u8);
    r.db(0, r.d[0] as u8 & mask);
    r.d[0] as u8 != 0
}

/// $110B0: returns a value in D0.b from $7991, $7990 or $7992, 0 between repeats.
pub fn s_110b0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_110b0", super::cycles::S_110B0);
    s_110b0_own(m, r);
    m.sub_leave("s_110b0", caller);
}

fn s_110b0_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srb(0x7991);
    r.db(0, v);
    if v != 0 {
        m.swb(0x9713, 0);
        return;
    }
    let first = if m.srb(0x9713) == 0 {
        let v = m.srw(0x7848);
        r.dw(0, v);
        m.swb(0x9714, v as u8);
        if m.srb(0x7990) == 0 {
            r.d[0] = 0;
            return;
        }
        add_b(m, 0x9713, 1);
        add_b(m, 0x9714, 0xFF);
        true
    } else {
        m.srb(0x9713) == 1
    };
    if first {
        if s_masked(m, r, 0x1F) {
            r.d[0] = 0;
            return;
        }
        add_b(m, 0x9713, 1);
    } else if m.srw(0x79FE) == 3 {
        let v = m.srb(0x7992);
        r.db(0, v);
        return;
    } else {
        let mask = if m.srw(0x79FE) >= 2 { 7 } else { 0xF };
        if s_masked(m, r, mask) {
            r.d[0] = 0;
            return;
        }
    }
    let v = m.srb(0x7990);
    r.db(0, v);
}

/// $1118A: moves $9710 down, then falls through to $10F90.
fn s_1118a(m: &mut Machine, r: &mut Regs) {
    loop {
        let v = add_b(m, 0x9710, 0xFF);
        if v == 0 {
            if m.srb(0x9715) == 2 {
                continue;
            }
        } else if v & 0x80 != 0 {
            let v = m.srb(0x9712);
            r.db(0, v);
            r.db(0, (r.d[0] as u8).wrapping_sub(1));
            m.swb(0x9710, r.d[0] as u8);
            if m.srb(0x9715) != 0 {
                add_b(m, 0x9710, 0xFF);
                if m.srb(0x9715) == 1 {
                    copy_b(m, 0x10CBA, 0x9710);
                }
                s_112b2(m, r);
            }
        }
        break;
    }
    s_10f90(m, r);
}

/// $111D8: moves $9710 up, then falls through to $10F90.
fn s_111d8(m: &mut Machine, r: &mut Regs) {
    loop {
        add_b(m, 0x9710, 1);
        let v = m.srb(0x9710);
        r.db(0, v);
        r.db(0, (r.d[0] as u8).wrapping_add(1));
        if (r.d[0] as u8) == m.srb(0x9712) && m.srb(0x9715) == 1 {
            continue;
        }
        break;
    }
    r.db(0, (r.d[0] as u8).wrapping_sub(1));
    let mut wrap = (r.d[0] as u8) == m.srb(0x9712);
    if !wrap && m.srb(0x9715) == 2 {
        wrap = (r.d[0] as u8) == m.srb(0x10CBB);
    }
    if wrap {
        m.swb(0x9710, 0);
        if m.srb(0x9715) != 0 {
            if m.srb(0x9715) == 1 {
                m.swb(0x9710, 1);
            }
            s_112b2(m, r);
        }
    }
    s_10f90(m, r);
}

/// $1124A
fn s_1124a(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x9715) != 0 {
        if m.srb(0x9715) == 1 {
            let v = m.srb(0x10CB8);
            r.db(6, v);
            if (r.d[6] as u8) == m.srb(0x9710) {
                return;
            }
        } else if m.srb(0x9710) == 0 {
            return;
        }
    }
    let v = m.srb(0x9710);
    r.db(0, v);
    r.db(0, (r.d[0] as u8).wrapping_add(1));
    m.swb(0x79F4, r.d[0] as u8);
    if m.srb(0x9715) == 2 {
        let v = m.srb(0x10CB9);
        r.db(6, v);
        add_b(m, 0x79F4, r.d[6] as u8);
    }
    s_10f84(m, r);
    if r.z {
        let v = m.srb(0x79F4);
        r.db(0, v);
        r.db(0, (r.d[0] as u8).wrapping_sub(1));
        m.swb(0x9716, r.d[0] as u8);
    }
    r.dw(0, 0x1D);
    call_sub(m, r, 0x13E0A);
}

/// $11150: acts on the value D0.b from $110B0.
pub fn s_11150(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11150", super::cycles::S_11150);
    s_11150_own(m, r);
    m.sub_leave("s_11150", caller);
}

fn s_11150_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x9853) != 1 {
        let v = r.d[0] as u8;
        if v == 1 {
            s_1118a(m, r);
            return;
        }
        if v == 2 {
            s_111d8(m, r);
            return;
        }
        if v == 4 {
            s_1118a(m, r);
            return;
        }
        if v == 8 {
            s_111d8(m, r);
            return;
        }
    }
    if m.srb(0x7991) == 0x10 {
        s_10f84(m, r);
        if !r.z {
            m.swb(0x79F4, 0xFF);
        }
        return;
    }
    if m.srb(0x7991) == 0x20 {
        s_1124a(m, r);
    }
}

/// $112B2
pub fn s_112b2(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_112b2", super::cycles::S_112B2);
    s_112b2_own(m, r);
    m.sub_leave("s_112b2", caller);
}

fn s_112b2_own(m: &mut Machine, r: &mut Regs) {
    m.swb(0x7A25, 3);
    call_sub(m, r, 0x13D1C);
    call_sub(m, r, 0xD4AC);
    m.swb(0x96E5, 4);
    let v = m.srb(0x9715) ^ 3;
    m.swb(0x9715, v);
    entries_loop(m, r);
    copy_b(m, 0x9710, 0x9711);
}

/// $1130A: when $9853 >= 9, sets $79FE.w to 2 or 3 and queues command $22 with a data pointer.
pub fn s_1130a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_1130a", super::cycles::S_1130A);
    s_1130a_own(m, r);
    m.sub_leave("s_1130a", caller);
}

fn s_1130a_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x9853) < 9 {
        return;
    }
    r.d[0] = 0;
    r.a[0] = 0x9852;
    call_sub(m, r, 0x107DC);
    r.a[0] = 0x1E000;
    let v = m.srb(ix(r.a[0], r.d[7]));
    r.db(0, v);
    m.sww(0x79FE, 2);
    if v >= 0x41 {
        m.sww(0x79FE, 3);
        r.a[0] = 0x11382;
    } else {
        r.a[0] = 0x1138C;
    }
    let v = m.srw(0x9B40);
    r.dw(0, v);
    r.a[1] = 0x9940;
    r.a[1] = ix(r.a[1], r.d[0]);
    m.sww(r.a[1], 0x22);
    r.a[1] = r.a[1].wrapping_add(2);
    m.swl(r.a[1], r.a[0]);
    r.a[1] = r.a[1].wrapping_add(4);
    let v = m.srw(0x9B40).wrapping_add(6);
    m.sww(0x9B40, v);
    flush_9b40(m);
}

/// $113A0: reached from $10CBE with D0.b = $79FF.
pub fn s_113a0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_113a0", super::cycles::S_113A0);
    s_113a0_own(m, r);
    m.sub_leave("s_113a0", caller);
}

fn s_113a0_own(m: &mut Machine, r: &mut Regs) {
    if (r.d[0] as u8) != 3 {
        s_1144a(m, r);
        s_11bde(m, r);
        m.swb(0x97F6, 0x40);
        if m.srw(0x9718) == 0 {
            m.swb(0x97F6, 0x18);
            m.sww(0x9718, 0xA);
            m.sww(0x8DD8, 2);
        }
    } else {
        s_11bee(m, r);
        m.swb(0x97F6, 0x40);
        if m.srw(0x9718) == 0 {
            m.sww(0x9718, 0x11);
            m.swb(0x97F6, 0x30);
            m.sww(0x8DD8, 0);
        }
    }
    s_11c30(m, r);
    s_11cb0(m, r);
    m.swb(0x79F4, 0);
    r.d[0] = 0;
    let v = m.srw(0x79FE);
    r.dw(0, v);
    r.dw(0, (r.d[0] as u16).wrapping_sub(2));
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
    let v = m.srb(ix(0x1148E, r.d[0]));
    m.swb(0x97F0, v);
    let v = m.srb(ix(0x1148F, r.d[0]));
    m.swb(0x97F1, v);
    let v = m.srb(ix(0x11492, r.d[0]));
    m.swb(0x97F7, v);
    let v = m.srb(ix(0x11493, r.d[0]));
    m.swb(0x97F8, v);
    s_11d62(m, r);
    call_sub(m, r, 0xD4AC);
    m.swb(0x9717, 0);
}

/// $1144A: $1194A with A0 = $11454.
pub fn s_1144a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_1144a", super::cycles::S_1144A);
    s_1144a_own(m, r);
    m.sub_leave("s_1144a", caller);
}

fn s_1144a_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x11454;
    s_1194a(m, r);
}

/// $11496: when $79FE.w >= 2, picks the table pointer for $79F6 from $114D4.
pub fn s_11496(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11496", super::cycles::S_11496);
    s_11496_own(m, r);
    m.sub_leave("s_11496", caller);
}

fn s_11496_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x79FE);
    r.dw(0, v);
    if v < 2 {
        return;
    }
    r.dw(0, (r.d[0] as u16).wrapping_sub(2));
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
    r.dw(0, (r.d[0] as u16).wrapping_add(r.d[0] as u16));
    let v = m.srl(ix(0x114D4, r.d[0]));
    m.swl(0x79F6, v);
    m.swb(0x7A25, 3);
    call_sub(m, r, 0xD4AC);
    m.swb(0x8DD5, 0);
    m.sww(0x8DD8, 0);
    if m.srw(0x79FE) == 2 {
        m.sww(0x8DD8, 2);
    }
}

/// $116CC: `sub.b $97F1,d0` / `bsr $119E0` / `bcs` loop.
fn s_116cc(m: &mut Machine, r: &mut Regs) {
    loop {
        let v = m.srb(0x97F1);
        r.db(0, (r.d[0] as u8).wrapping_sub(v));
        s_119e0(m, r);
        if !r.c {
            break;
        }
    }
}

/// $116E0: `add.b $97F1,d0` / `bsr $119E0` / `bcs` loop.
fn s_116e0(m: &mut Machine, r: &mut Regs) {
    loop {
        let v = m.srb(0x97F1);
        r.db(0, (r.d[0] as u8).wrapping_add(v));
        s_119e0(m, r);
        if !r.c {
            break;
        }
    }
}

/// $116F4: `addq.b #1,d0` / `bsr $119E0` / `bcs` loop.
fn s_116f4(m: &mut Machine, r: &mut Regs) {
    loop {
        r.db(0, (r.d[0] as u8).wrapping_add(1));
        s_119e0(m, r);
        if !r.c {
            break;
        }
    }
}

/// $11704: `subq.b #1,d0` / `bsr $119E0` / `bcs` loop.
fn s_11704(m: &mut Machine, r: &mut Regs) {
    loop {
        r.db(0, (r.d[0] as u8).wrapping_sub(1));
        s_119e0(m, r);
        if !r.c {
            break;
        }
    }
}

/// $11684: acts on the bits of D0 from $110B0.
pub fn s_11684(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11684", super::cycles::S_11684);
    s_11684_own(m, r);
    m.sub_leave("s_11684", caller);
}

fn s_11684_own(m: &mut Machine, r: &mut Regs) {
    let d0 = r.d[0];
    if d0 & 1 != 0 {
        let v = m.srb(0x97F0);
        r.db(0, v);
        s_116cc(m, r);
        return;
    }
    if d0 & 2 != 0 {
        let v = m.srb(0x97F0);
        r.db(0, v);
        s_116e0(m, r);
        return;
    }
    if d0 & 8 != 0 {
        let v = m.srb(0x97F0);
        r.db(0, v);
        s_116f4(m, r);
        return;
    }
    if d0 & 4 != 0 {
        let v = m.srb(0x97F0);
        r.db(0, v);
        s_11704(m, r);
        return;
    }
    if d0 & 0x10 != 0 {
        s_11710(m, r);
        return;
    }
    if m.srw(0x971E) == 0 && m.stst(0x7991, 7) {
        s_11792(m, r);
        return;
    }
    if d0 & 0x20 != 0 {
        s_11808(m, r);
        if r.c {
            s_118d4(m, r);
        }
    }
}

/// $11710
fn s_11710(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x79FE) == 3 {
        copy_b(m, 0x8D67, 0x1170E);
        copy_b(m, 0x8D6B, 0x1170F);
        m.swb(0x8D67, 0x58);
        m.swb(0x8D6B, 0xC0);
        m.sww(0x8D88, 0x68);
        m.swb(0x8D85, 0);
        if m.srb(0x97F0) != 0x8B {
            m.swb(0x8DD5, 3);
        }
    }
    s_11a64(m, r);
    s_118d4(m, r);
    if m.srw(0x79FE) == 3 {
        while m.srb(0x8D85) != 3 {}
        m.swb(0x8DD5, 0);
        copy_b(m, 0x1170E, 0x8D67);
        copy_b(m, 0x1170F, 0x8D6B);
    }
}

/// $11792
fn s_11792(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x79FE) == 3 {
        copy_b(m, 0x8D67, 0x1170E);
        copy_b(m, 0x8D6B, 0x1170F);
        m.swb(0x8D67, 0xC8);
        m.swb(0x8D6B, 0xC0);
        m.sww(0x8D88, 0x6C);
        m.swb(0x8D85, 0);
        m.swb(0x8DD5, 3);
    }
    s_117d4(m, r);
}

/// $117D4: the second half of $11792, also reached from $11854. Ends in $11AA8, whose C goes back to $11808's caller.
fn s_117d4(m: &mut Machine, r: &mut Regs) {
    s_11a94(m, r);
    while m.srb(0x8D85) != 3 {}
    if m.srw(0x79FE) == 3 {
        m.swb(0x8DD5, 0);
        copy_b(m, 0x1170E, 0x8D67);
        copy_b(m, 0x1170F, 0x8D6B);
    }
    s_11aa8(m, r);
}

/// $11808: takes the table byte at $97F0 and acts on it. C set: the caller goes on to $118D4.
pub fn s_11808(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11808", super::cycles::S_11808);
    s_11808_own(m, r);
    m.sub_leave("s_11808", caller);
}

fn s_11808_own(m: &mut Machine, r: &mut Regs) {
    r.d[1] = m.srb(0x97F0) as u32;
    r.a[0] = m.srl(0x79F6);
    let v = m.srb(ix(r.a[0], r.d[1]));
    r.db(0, v);
    if m.srw(0x971E) != 0 {
        // $1189E
        let saved = r.d[0];
        let v = r.d[0] as u8;
        if v == 0x2A {
            m.swb(0x7AC5, 0);
        } else if v == 0x23 {
            m.swb(0x7B15, 0);
        } else {
            r.dw(0, r.d[0] as u16 & 0x1F);
            r.dw(1, r.d[0] as u16);
            r.a[0] = 0x7A00;
            r.d[0] = (r.d[0] & 0xFFFF).wrapping_mul(0x50);
            m.swb(ix(r.a[0].wrapping_add(0x25), r.d[0]), 0);
        }
        r.d[0] = saved;
    } else {
        let saved = r.d[0];
        s_11a94(m, r);
        if m.srw(0x79FE) == 3 {
            r.d[0] = m.srb(0x97F0) as u32;
            r.a[0] = 0x115CA;
            let v = m.srb(ix(r.a[0], r.d[0]));
            r.db(0, v);
            m.sww(0x8D88, r.d[0] as u16);
            m.swb(0x8D85, 0);
        }
        r.d[0] = saved;
    }
    // $11854
    let v = r.d[0] as u8;
    if v == 8 {
        s_117d4(m, r);
    } else if v == 9 {
        s_11a64(m, r);
    } else {
        s_11868(m, r);
    }
}

/// $11868: stores D0.b at $97D0 + $97F2. C set when stored.
fn s_11868(m: &mut Machine, r: &mut Regs) {
    r.d[1] = m.srb(0x97F2) as u32;
    if (r.d[1] as u8) >= m.srb(0x9719) {
        r.c = false;
        return;
    }
    r.a[0] = 0x97D0;
    m.swb(ix(r.a[0], r.d[1]), r.d[0] as u8);
    r.db(1, (r.d[1] as u8).wrapping_add(1));
    if (r.d[1] as u8) != m.srb(0x9719) {
        add_b(m, 0x97F2, 1);
    }
    r.c = true;
}

/// $118D4
pub fn s_118d4(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_118d4", super::cycles::S_118D4);
    s_118d4_own(m, r);
    m.sub_leave("s_118d4", caller);
}

fn s_118d4_own(m: &mut Machine, r: &mut Regs) {
    s_11966(m, r);
    r.a[0] = 0x11946;
    s_1194a(m, r);
    r.a[0] = 0x9750;
    s_1194a(m, r);
    r.a[0] = 0x11942;
    s_1194a(m, r);
    s_11b86(m, r);
    if m.srw(0x971E) == 0 {
        return;
    }
    r.d[1] = m.srb(0x97D0) as u32;
    let v = r.d[1] as u8;
    if v == 0x2A || v == 0x23 {
        r.db(1, 2);
    } else {
        r.dw(1, r.d[1] as u16 & 0xF);
        let v = m.srb(ix(0x11938, r.d[1]));
        r.db(1, v);
    }
    m.swb(0x9B44, 1);
    r.a[0] = 0x97CF;
    if m.srb(ix(r.a[0], r.d[1])) != 0 {
        s_11aa8(m, r);
    }
}

/// $1194A: calls $13DEC with A0 and flushes $9B40.
pub fn s_1194a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_1194a", super::cycles::S_1194A);
    s_1194a_own(m, r);
    m.sub_leave("s_1194a", caller);
}

fn s_1194a_own(m: &mut Machine, r: &mut Regs) {
    call_sub(m, r, 0x13DEC);
    flush_9b40(m);
}

/// $11966: queues command $23, then copies the non-zero bytes of $97D0-$97E1 to $9759 with an $FF end.
pub fn s_11966(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11966", super::cycles::S_11966);
    s_11966_own(m, r);
    m.sub_leave("s_11966", caller);
}

fn s_11966_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x9B40);
    r.dw(0, v);
    r.a[1] = 0x9940;
    r.a[1] = ix(r.a[1], r.d[0]);
    m.sww(r.a[1], 0x23);
    r.a[1] = r.a[1].wrapping_add(2);
    let v = m.srw(0x9B40).wrapping_add(2);
    m.sww(0x9B40, v);
    flush_9b40(m);
    r.d[2] = 0;
    r.a[0] = 0x97D0;
    r.a[1] = 0x9759;
    while (r.d[2] as u8) != 0x12 {
        let v = m.srb(ix(r.a[0], r.d[2]));
        r.db(0, v);
        if v != 0 {
            m.swb(r.a[1], v);
            r.a[1] = r.a[1].wrapping_add(1);
        }
        r.db(2, (r.d[2] as u8).wrapping_add(1));
    }
    if r.a[1] == 0x9759 {
        m.swb(r.a[1], 0x20);
        r.a[1] = r.a[1].wrapping_add(1);
    }
    m.swb(r.a[1], 0xFF);
}

/// $119C8: copies $24 bytes from $9782 to $9759. No caller in the listing.
pub fn s_119c8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_119c8", super::cycles::S_119C8);
    s_119c8_own(m, r);
    m.sub_leave("s_119c8", caller);
}

fn s_119c8_own(m: &mut Machine, r: &mut Regs) {
    r.dw(2, 0x23);
    r.a[0] = 0x9782;
    r.a[1] = 0x9759;
    loop {
        let v = m.srb(r.a[0]);
        r.a[0] = r.a[0].wrapping_add(1);
        m.swb(r.a[1], v);
        r.a[1] = r.a[1].wrapping_add(1);
        if !r.dbf(2) {
            break;
        }
    }
}

/// $119E0: D0.b = position, looked up in the table at $79F6. C set: the caller's loop steps again. The values 4, 5, 2,
/// 3, 7 and 6 `bra` into the loops at $116E0, $116CC, $116F4 and $11704, so those loops' RTS returns to this routine's
/// caller, always with C clear.
pub fn s_119e0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_119e0", super::cycles::S_119E0);
    s_119e0_own(m, r);
    m.sub_leave("s_119e0", caller);
}

fn s_119e0_own(m: &mut Machine, r: &mut Regs) {
    r.d[2] = r.d[0] & 0xFF;
    r.a[0] = m.srl(0x79F6);
    let v = m.srb(ix(r.a[0], r.d[2]));
    r.db(0, v);
    let d2 = r.d[2] as u8;
    match v {
        0 => r.c = false,
        1 => {
            r.db(0, d2);
            r.c = true;
        }
        4 => {
            r.db(0, d2);
            s_116e0(m, r);
        }
        5 => {
            r.db(0, d2);
            s_116cc(m, r);
        }
        2 => {
            r.db(0, d2);
            s_116f4(m, r);
        }
        3 => {
            r.db(0, d2);
            s_11704(m, r);
        }
        7 => {
            r.db(0, d2);
            let v = m.srb(0x97F1);
            r.db(0, d2.wrapping_sub(v));
            s_116f4(m, r);
        }
        6 => {
            r.db(0, d2);
            let v = m.srb(0x97F1);
            r.db(0, d2.wrapping_add(v));
            s_11704(m, r);
        }
        _ => {
            m.swb(0x97F0, d2);
            s_11d62(m, r);
            r.c = false;
        }
    }
}

/// $11A64: calls $11A94, then removes the last byte of $97D0. C set when $97F2 was not 0.
pub fn s_11a64(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11a64", super::cycles::S_11A64);
    s_11a64_own(m, r);
    m.sub_leave("s_11a64", caller);
}

fn s_11a64_own(m: &mut Machine, r: &mut Regs) {
    s_11a94(m, r);
    let v = m.srb(0x97F2);
    r.db(0, v);
    if v == 0 {
        r.c = false;
        return;
    }
    r.d[1] = v as u32;
    r.a[0] = 0x97D0;
    let v = m.srb(ix(r.a[0], r.d[1]));
    r.db(0, v);
    if v == 0 {
        r.db(1, (r.d[1] as u8).wrapping_sub(1));
    }
    m.swb(ix(r.a[0], r.d[1]), 0);
    m.swb(0x97F2, r.d[1] as u8);
    r.c = true;
}

/// $11A94: $13E0A with D0.w = $1D. D0 is kept.
pub fn s_11a94(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11a94", super::cycles::S_11A94);
    s_11a94_own(m, r);
    m.sub_leave("s_11a94", caller);
}

fn s_11a94_own(m: &mut Machine, r: &mut Regs) {
    let d0 = r.d[0];
    r.dw(0, 0x1D);
    call_sub(m, r, 0x13E0A);
    r.d[0] = d0;
}

/// $11AA8: ends the text at $9759 and looks for it in the list at $9852; $79F4 = entry + 1, or 1. C is always clear.
pub fn s_11aa8(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11aa8", super::cycles::S_11AA8);
    s_11aa8_own(m, r);
    m.sub_leave("s_11aa8", caller);
}

fn s_11aa8_own(m: &mut Machine, r: &mut Regs) {
    r.d[2] = m.srb(0x97F2) as u32;
    r.a[0] = 0x97D0;
    if m.srb(ix(r.a[0], r.d[2])) != 0 {
        r.db(2, (r.d[2] as u8).wrapping_add(1));
    }
    r.a[0] = 0x9759;
    m.swb(ix(r.a[0], r.d[2]), 0xFF);
    r.dw(3, 0);
    loop {
        if m.srb(ix(r.a[0], r.d[3])) == 0xFF {
            m.swb(r.a[0], 0x20);
            m.swb(r.a[0].wrapping_add(1), 0xFF);
            break;
        }
        if m.srb(ix(r.a[0], r.d[3])) != 0x20 {
            break;
        }
        r.dw(3, (r.d[3] as u16).wrapping_add(1));
    }
    r.d[1] = 0;
    loop {
        r.db(0, r.d[1] as u8);
        let d1 = r.d[1];
        r.a[0] = 0x9852;
        call_sub(m, r, 0x107DC);
        let z = r.z;
        r.d[1] = d1;
        if z {
            m.swb(0x79F4, 1);
            r.c = false;
            return;
        }
        r.a[1] = 0x1E000;
        r.a[1] = ix(r.a[1], r.d[7]);
        s_11b26(m, r);
        let c = r.c;
        r.db(1, (r.d[1] as u8).wrapping_add(1));
        if !c {
            m.swb(0x79F4, r.d[1] as u8);
            r.c = false;
            return;
        }
    }
}

/// $11B26: compares the text at A1 with $9759. C clear on a match; when $971A.w is 1, a match is any byte of A1
/// (up to $FF) equal to the first byte at $9759.
pub fn s_11b26(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11b26", super::cycles::S_11B26);
    s_11b26_own(m, r);
    m.sub_leave("s_11b26", caller);
}

fn s_11b26_own(m: &mut Machine, r: &mut Regs) {
    r.dw(2, 0xFFFF);
    if m.srw(0x971A) == 1 {
        loop {
            r.dw(2, (r.d[2] as u16).wrapping_add(1));
            let v = m.srb(ix(r.a[1], r.d[2]));
            r.db(0, v);
            if v == 0xFF {
                r.c = true;
                return;
            }
            if v == m.srb(0x9759) {
                r.c = false;
                return;
            }
        }
    }
    loop {
        r.dw(2, (r.d[2] as u16).wrapping_add(1));
        let v = m.srb(ix(r.a[1], r.d[2]));
        r.db(0, v);
        r.a[0] = 0x9759;
        if v != m.srb(ix(r.a[0], r.d[2])) {
            r.c = true;
            return;
        }
        if v == 0xFF {
            r.c = false;
            return;
        }
    }
}

/// $11B50: C clear when $97F2 is 0. No caller in the listing; follows a `bra` inside $11B26.
pub fn s_11b50(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11b50", super::cycles::S_11B50);
    s_11b50_own(m, r);
    m.sub_leave("s_11b50", caller);
}

fn s_11b50_own(m: &mut Machine, r: &mut Regs) {
    r.c = m.srb(0x97F2) != 0;
}

/// $11B7A: $11B86 when the low byte of $7848 equals $97F5.
pub fn s_11b7a(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11b7a", super::cycles::S_11B7A);
    s_11b7a_own(m, r);
    m.sub_leave("s_11b7a", caller);
}

fn s_11b7a_own(m: &mut Machine, r: &mut Regs) {
    let v = m.srw(0x7848);
    r.dw(0, v);
    if (r.d[0] as u8) == m.srb(0x97F5) {
        s_11b86(m, r);
    }
}

/// $11B86: toggles $97A8 and $97F4, sends the block at $97A0, $97F5 = low byte of $7848 + $20.
pub fn s_11b86(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11b86", super::cycles::S_11B86);
    s_11b86_own(m, r);
    m.sub_leave("s_11b86", caller);
}

fn s_11b86_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x97F4) == 0 {
        r.d[0] = m.srb(0x97F2) as u32;
        r.d[0] = (r.d[0] & 0xFFFF).wrapping_mul(9);
        let v = m.srb(0x97F6);
        r.db(0, (r.d[0] as u8).wrapping_add(v));
        m.swb(0x97A5, r.d[0] as u8);
        m.swb(0x97A8, 0);
        add_b(m, 0x97F4, 1);
    } else {
        m.swb(0x97A8, 1);
        m.swb(0x97F4, 0);
    }
    r.a[0] = 0x97A0;
    s_1194a(m, r);
    let v = m.srw(0x7848);
    r.dw(0, v);
    r.db(0, (r.d[0] as u8).wrapping_add(0x20));
    m.swb(0x97F5, r.d[0] as u8);
}

/// $11BDE: $F3F8 with D0 = $F, then $D4AC.
pub fn s_11bde(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11bde", super::cycles::S_11BDE);
    s_11bde_own(m, r);
    m.sub_leave("s_11bde", caller);
}

fn s_11bde_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0xF;
    call_sub(m, r, 0xF3F8);
    call_sub(m, r, 0xD4AC);
}

/// $11BEE: $78AC = 1, $F3F8 with D0 = $10, $D4AC twice, then waits for $788C.w.
pub fn s_11bee(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11bee", super::cycles::S_11BEE);
    s_11bee_own(m, r);
    m.sub_leave("s_11bee", caller);
}

fn s_11bee_own(m: &mut Machine, r: &mut Regs) {
    m.swb(0x78AC, 1);
    r.d[0] = 0x10;
    call_sub(m, r, 0xF3F8);
    call_sub(m, r, 0xD4AC);
    call_sub(m, r, 0xD4AC);
    while m.srw(0x788C) == 0 {}
}

/// $11C10: if $78AC is set: clears it, $F3F8 with D0 = $11, $D4AC, then waits for $7892 to be 0.
pub fn s_11c10(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11c10", super::cycles::S_11C10);
    s_11c10_own(m, r);
    m.sub_leave("s_11c10", caller);
}

fn s_11c10_own(m: &mut Machine, r: &mut Regs) {
    if m.srb(0x78AC) == 0 {
        return;
    }
    m.swb(0x78AC, 0);
    r.d[0] = 0x11;
    call_sub(m, r, 0xF3F8);
    call_sub(m, r, 0xD4AC);
    while m.srb(0x7892) != 0 {}
}

/// `move.w #0,d1` then copies the bytes at A0 to A1 up to and including $FF, indexed by D1.b, working in D0.
fn copy_ff(m: &mut Machine, r: &mut Regs) {
    r.dw(1, 0);
    loop {
        let v = m.srb(ix(r.a[0], r.d[1]));
        r.db(0, v);
        m.swb(ix(r.a[1], r.d[1]), v);
        r.db(1, (r.d[1] as u8).wrapping_add(1));
        if v == 0xFF {
            break;
        }
    }
}

/// $11C30
pub fn s_11c30(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11c30", super::cycles::S_11C30);
    s_11c30_own(m, r);
    m.sub_leave("s_11c30", caller);
}

fn s_11c30_own(m: &mut Machine, r: &mut Regs) {
    r.a[0] = 0x11CA4;
    r.a[1] = 0x97A0;
    copy_ff(m, r);
    m.swb(0x97F2, 0);
    loop {
        r.d[0] = m.srb(0x97F2) as u32;
        r.d[0] = (r.d[0] & 0xFFFF).wrapping_mul(9);
        let v = m.srb(0x97F6);
        r.db(0, (r.d[0] as u8).wrapping_add(v));
        m.swb(0x97A5, r.d[0] as u8);
        m.swb(0x97A6, 0x21);
        r.a[0] = 0x97A0;
        s_1194a(m, r);
        add_b(m, 0x97F2, 1);
        let v = m.srb(0x97F2);
        r.db(0, v);
        if v >= m.srb(0x9719) {
            break;
        }
    }
    m.swb(0x97F2, 0);
    m.swb(0x97F4, 0);
    s_11b86(m, r);
}

/// $11CB0
pub fn s_11cb0(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11cb0", super::cycles::S_11CB0);
    s_11cb0_own(m, r);
    m.sub_leave("s_11cb0", caller);
}

fn s_11cb0_own(m: &mut Machine, r: &mut Regs) {
    m.swb(0x97F2, 0);
    r.a[0] = 0x11D12;
    r.a[1] = 0x9750;
    copy_ff(m, r);
    copy_b(m, 0x97F6, 0x9755);
    copy_b(m, 0x97F6, 0x977E);
    r.db(0, 0x18);
    m.swb(0x9756, 0x18);
    m.swb(0x977F, 0x18);
    r.dw(1, 0);
    r.a[0] = 0x97D0;
    loop {
        m.swb(ix(r.a[0], r.d[1]), 0);
        r.db(1, (r.d[1] as u8).wrapping_add(1));
        if (r.d[1] as u8) == 0x12 {
            break;
        }
    }
}

/// $11D62: from $97F0 and $97F1 works out a column and row and stores the positions at $8DB7, $8D67, $8DBB, $8D6B.
pub fn s_11d62(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11d62", super::cycles::S_11D62);
    s_11d62_own(m, r);
    m.sub_leave("s_11d62", caller);
}

fn s_11d62_own(m: &mut Machine, r: &mut Regs) {
    m.swb(0x8DD5, 0);
    m.sww(0x8DD8, 0);
    if m.srw(0x79FE) == 2 {
        m.sww(0x8DD8, 2);
    }
    m.swb(0x8D85, 3);
    r.dw(1, 1);
    let v = m.srb(0x97F0);
    r.db(0, v);
    loop {
        let w = m.srb(0x97F1);
        if (r.d[0] as u8) < w {
            break;
        }
        r.db(1, (r.d[1] as u8).wrapping_add(1));
        let w = m.srb(0x97F1);
        r.db(0, (r.d[0] as u8).wrapping_sub(w));
    }
    r.db(0, (r.d[0] as u8) << 3);
    let v = m.srb(0x97F7);
    r.db(0, (r.d[0] as u8).wrapping_add(v));
    m.swb(0x8DB7, r.d[0] as u8);
    m.swb(0x8D67, r.d[0] as u8);
    r.db(0, r.d[1] as u8);
    r.db(0, (r.d[0] as u8) << 3);
    let v = m.srb(0x97F8);
    r.db(0, (r.d[0] as u8).wrapping_add(v));
    m.swb(0x8DBB, r.d[0] as u8);
    m.swb(0x8D6B, r.d[0] as u8);
}

/// $11DCE
pub fn s_11dce(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11dce", super::cycles::S_11DCE);
    s_11dce_own(m, r);
    m.sub_leave("s_11dce", caller);
}

fn s_11dce_own(m: &mut Machine, r: &mut Regs) {
    if m.srw(0x79FE) >= 2 {
        m.swb(0x8DD5, 3);
        m.swb(0x8D85, 3);
        if m.srw(0x79FE) == 2 {
            s_11e56(m, r);
        } else {
            s_11c10(m, r);
        }
        call_sub(m, r, 0xD4AC);
        call_sub(m, r, 0x13D1C);
        call_sub(m, r, 0xD4AC);
        let v = m.srw(0x971A).wrapping_add(1);
        m.sww(0x971A, v);
        if m.srw(0x971A) != 2 {
            m.sww(0x971A, 0);
            m.sww(0x79FE, 0);
        }
        m.sww(0x971E, 0);
        m.sww(0x9718, 0);
    } else {
        r.d[0] = if m.srb(0x7893) != 0 { 0x13 } else { 0xE };
        call_sub(m, r, 0xF3F8);
        call_sub(m, r, 0xD4AC);
        while m.srb(0x7892) != 0 {}
        m.sww(0x971E, 0);
        m.sww(0x9718, 0);
    }
}

/// $11E56: $F3F8 with D0 = $FE, then $D4AC.
pub fn s_11e56(m: &mut Machine, r: &mut Regs) {
    let caller = m.sub_enter("s_11e56", super::cycles::S_11E56);
    s_11e56_own(m, r);
    m.sub_leave("s_11e56", caller);
}

fn s_11e56_own(m: &mut Machine, r: &mut Regs) {
    r.d[0] = 0xFE;
    call_sub(m, r, 0xF3F8);
    call_sub(m, r, 0xD4AC);
}

pub const TABLE: &[Native] = &[
    Native { pc: 0x10CBE, name: "s_10cbe", f: s_10cbe, flags: 0, blocking: true },
    Native { pc: 0x10E5A, name: "s_10e5a", f: s_10e5a, flags: 0, blocking: true },
    Native { pc: 0x10F3C, name: "s_10f3c", f: s_10f3c, flags: 0, blocking: false },
    Native { pc: 0x10F5C, name: "s_10f5c", f: s_10f5c, flags: 0, blocking: true },
    Native { pc: 0x10F62, name: "s_10f62", f: s_10f62, flags: 0, blocking: true },
    Native { pc: 0x10F84, name: "s_10f84", f: s_10f84, flags: Z, blocking: false },
    Native { pc: 0x10F90, name: "s_10f90", f: s_10f90, flags: 0, blocking: true },
    Native { pc: 0x11004, name: "s_11004", f: s_11004, flags: 0, blocking: true },
    Native { pc: 0x11078, name: "s_11078", f: s_11078, flags: 0, blocking: true },
    Native { pc: 0x110B0, name: "s_110b0", f: s_110b0, flags: 0, blocking: false },
    Native { pc: 0x11150, name: "s_11150", f: s_11150, flags: 0, blocking: true },
    Native { pc: 0x112B2, name: "s_112b2", f: s_112b2, flags: 0, blocking: true },
    Native { pc: 0x1130A, name: "s_1130a", f: s_1130a, flags: 0, blocking: true },
    Native { pc: 0x113A0, name: "s_113a0", f: s_113a0, flags: 0, blocking: true },
    Native { pc: 0x1144A, name: "s_1144a", f: s_1144a, flags: 0, blocking: true },
    Native { pc: 0x11496, name: "s_11496", f: s_11496, flags: 0, blocking: true },
    Native { pc: 0x11684, name: "s_11684", f: s_11684, flags: 0, blocking: true },
    Native { pc: 0x11808, name: "s_11808", f: s_11808, flags: C, blocking: true },
    Native { pc: 0x118D4, name: "s_118d4", f: s_118d4, flags: 0, blocking: true },
    Native { pc: 0x1194A, name: "s_1194a", f: s_1194a, flags: 0, blocking: true },
    Native { pc: 0x11966, name: "s_11966", f: s_11966, flags: 0, blocking: true },
    Native { pc: 0x119C8, name: "s_119c8", f: s_119c8, flags: 0, blocking: false },
    Native { pc: 0x119E0, name: "s_119e0", f: s_119e0, flags: C, blocking: false },
    Native { pc: 0x11A64, name: "s_11a64", f: s_11a64, flags: C, blocking: true },
    Native { pc: 0x11A94, name: "s_11a94", f: s_11a94, flags: 0, blocking: true },
    Native { pc: 0x11AA8, name: "s_11aa8", f: s_11aa8, flags: C, blocking: false },
    Native { pc: 0x11B26, name: "s_11b26", f: s_11b26, flags: C, blocking: false },
    Native { pc: 0x11B50, name: "s_11b50", f: s_11b50, flags: C, blocking: false },
    Native { pc: 0x11B7A, name: "s_11b7a", f: s_11b7a, flags: 0, blocking: true },
    Native { pc: 0x11B86, name: "s_11b86", f: s_11b86, flags: 0, blocking: true },
    Native { pc: 0x11BDE, name: "s_11bde", f: s_11bde, flags: 0, blocking: true },
    Native { pc: 0x11BEE, name: "s_11bee", f: s_11bee, flags: 0, blocking: true },
    Native { pc: 0x11C10, name: "s_11c10", f: s_11c10, flags: 0, blocking: true },
    Native { pc: 0x11C30, name: "s_11c30", f: s_11c30, flags: 0, blocking: true },
    Native { pc: 0x11CB0, name: "s_11cb0", f: s_11cb0, flags: 0, blocking: false },
    Native { pc: 0x11D62, name: "s_11d62", f: s_11d62, flags: 0, blocking: false },
    Native { pc: 0x11DCE, name: "s_11dce", f: s_11dce, flags: 0, blocking: true },
    Native { pc: 0x11E56, name: "s_11e56", f: s_11e56, flags: 0, blocking: true },
];

#[cfg(test)]
mod auto_save_tests {
    use super::auto_save_due;

    #[test]
    fn saves_every_ten_minutes_of_play_and_not_on_first_arriving() {
        let mut last = None;
        assert!(!auto_save_due(&mut last, 1000), "just loaded");
        assert!(!auto_save_due(&mut last, 1599));
        assert!(auto_save_due(&mut last, 1600));
        assert!(!auto_save_due(&mut last, 1601));
        assert!(auto_save_due(&mut last, 2200));
    }

    #[test]
    fn an_earlier_save_loaded_starts_the_wait_again() {
        let mut last = Some(5000);
        assert!(!auto_save_due(&mut last, 1000));
        assert!(!auto_save_due(&mut last, 1599));
        assert!(auto_save_due(&mut last, 1600));
    }
}

#[cfg(test)]
mod hint_item_tests {
    use super::*;

    /// A menu of `items`, top-level or not, and what `hint_item` makes of it: the items after, and who the added one's for.
    fn menu(items: &[&str], top: bool) -> (Vec<String>, Option<u8>) {
        let (words, added) = menu_with(items, top, false);
        (words, added.last().copied())
    }

    /// The same, with or without a save to load, and what each added item's for.
    fn menu_with(items: &[&str], top: bool, load: bool) -> (Vec<String>, Vec<u8>) {
        let mut m = Machine::new(None);
        for (i, t) in items.iter().enumerate() {
            let off = 0x100 * i as u32;
            for (k, b) in t.bytes().chain([0xFF]).enumerate() {
                m.swb(0x1E000 + off + k as u32, b);
            }
            m.sww(0x9854 + 2 * i as u32, off as u16);
        }
        m.swb(0x9853, items.len() as u8);
        m.swb(0x9893, if top { 0 } else { 1 });
        m.hint_menus = true;
        m.load_menu = load;
        hint_item(&mut m);
        let n = m.srb(0x9853) as usize;
        let words = (0..n)
            .map(|i| {
                let at = ix(0x1E000, m.srw(0x9854 + 2 * i as u32) as u32);
                (0..24).map(|k| m.srb(at + k)).take_while(|&b| b != 0xFF).map(|b| b as char).collect()
            })
            .collect();
        (words, m.hint_item.iter().map(|h| h.1).collect())
    }

    #[test]
    fn load_comes_before_hint_in_metal_gears_menu() {
        let (items, what) = menu_with(&["VIDEOPHONE", "SAVE"], false, true);
        assert_eq!(items, ["VIDEOPHONE", "SAVE", "LOAD", "HINT"]);
        assert_eq!(what, [HINT_LOAD, HINT_METAL_GEAR]);
        // never LOAD where he isn't
        let (items, what) = menu_with(&["MOVE", "LOOK"], true, true);
        assert_eq!(items.last().map(String::as_str), Some("THINK"));
        assert_eq!(what, [HINT_GILLIAN]);
        // only up to seven
        let (items, _) = menu_with(&["VIDEOPHONE", "SAVE", "A", "B", "C", "D"], false, true);
        assert_eq!(items.len(), 7);
        assert_eq!(items[6], "LOAD");
    }

    #[test]
    fn think_takes_the_place_of_use_metal_gear() {
        let (with, who) = menu(&["MOVE", "LOOK", "INVESTIGATE", "ASK", "POSSESSIONS", "USE METAL GEAR"], true);
        assert_eq!(with.len(), 6);
        assert_eq!(who, None);
        let (without, who) = menu(&["MOVE", "LOOK", "INVESTIGATE", "ASK", "POSSESSIONS"], true);
        assert_eq!(without.last().map(String::as_str), Some("THINK"));
        assert_eq!(who, Some(HINT_GILLIAN));
        // a command's own choices aren't a place's commands
        assert_eq!(menu(&["CHIEF", "MONITOR", "WINDOW"], true).1, None);
        assert_eq!(menu(&["MOVE", "LOOK"], false).1, None);
    }

    #[test]
    fn hint_is_in_metal_gears_menu_and_neither_in_the_questions() {
        let (items, who) = menu(&["VIDEOPHONE", "SAVE"], false);
        assert_eq!(items.last().map(String::as_str), Some("HINT"));
        assert_eq!(who, Some(HINT_METAL_GEAR));
        assert_eq!(menu(&["SAVE", "DON'T SAVE"], true).1, None);
        assert_eq!(menu(&["CONTINUE GAME", "FINISH"], true).1, None);
    }
}
