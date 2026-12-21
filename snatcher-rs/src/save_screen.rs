//! On the Investigation File screen, where saves are loaded and made, each slot's TOTAL SAVES count gives way to where
//! the save was made. Only what's drawn changes.
//!
//! A save holds the script file in use at `$980C`, as the word at offset 12 of its data (`$14F12` packs it). Saving is
//! only offered where Metal Gear's menu is, so that file is where the player was. The screen is told by the TOTAL SAVES
//! label itself: its pixels are the same in all four slots, 32 rows apart. The panel opens and closes by growing and
//! shrinking from the top, so each slot is matched on its own, row by row, and only the rows showing are changed.

use crate::hw::vdp_render::cram_rgb;
use crate::hw::brm::BrmStore;
use crate::textlog::Font;

/// The label's top row in the first slot, and its left edge.
const LABEL_TOP: usize = 72;
const LABEL_LEFT: usize = 140;
const SLOT_PITCH: usize = 32;
/// The label's pixels in the game's label blue, a row of bits per screen row from one above its top.
const LABEL: [u32; 13] = [0x0, 0x17777, 0x15252, 0x17252, 0x15252, 0x75272, 0x0, 0x7757_7000, 0x1155_1000, 0x7757_7000, 0x4155_4000, 0x7725_7000, 0x0];
const LABEL_BLUE: u32 = cram_rgb(0x0C80, 0);
/// The slot's background, and the stretch of it the label and count take, with what's free left of them after the
/// play time (which ends by x 125).
const SLOT_GREEN: u32 = cram_rgb(0x0040, 0);
const FREE_LEFT: usize = 128;
const FREE_RIGHT: usize = 198;
const WHITE: u32 = cram_rgb(0x0EEE, 0);

/// Each script file's place, by its number (SPnn), as the game's own text names them; a shorter form where the longer
/// doesn't fit the slot.
pub fn place(sp: u16) -> Option<(&'static str, &'static str)> {
    Some(match sp {
        3 | 28 => ("Gillian's Apartment", "Apartment"),
        6 | 8 | 21 | 22 | 33 | 36 => ("Junker HQ", "Junker HQ"),
        7 => ("Abandoned Factory", "Factory"),
        9 | 25 => ("Gibson's House", "Gibson's"),
        10 | 23 => ("Alton Plaza", "Alton Plaza"),
        11 => ("Plato's Cavern", "Plato's"),
        12 | 13 | 27 => ("Outer Heaven", "Outer Heaven"),
        14 => ("Ivan's Apartment", "Ivan's Apt."),
        15 | 16 => ("Freddy's Apartment", "Freddy's Apt."),
        17 | 29 | 34 => ("Turbocycle", "Turbocycle"),
        18 | 35 => ("Videophone", "Videophone"),
        24 => ("Oleen Hospital", "Oleen Hosp."),
        26 | 30 | 31 => ("Queens Hospital", "Queens Hosp."),
        32 => ("Tube-Liner", "Tube-Liner"),
        37 => ("The Church", "Church"),
        38 => ("The Kremlin", "Kremlin"),
        _ => return None,
    })
}

/// The script file each save slot was made in, slots 1 to 4.
pub fn places(brm: &BrmStore) -> [Option<u16>; 4] {
    let mut out = [None; 4];
    for (i, o) in out.iter_mut().enumerate() {
        let name = format!("SNATCHER_0{}", i + 1);
        *o = brm.files.iter().find(|f| f.name == name.as_bytes()).and_then(|f| {
            let id = u16::from_be_bytes([*f.data.get(12)?, *f.data.get(13)?]);
            // SP00 is file $39
            id.checked_sub(0x39).filter(|&n| n <= 38)
        });
    }
    out
}

/// How many of a slot's label rows are showing, from the top; none unless at least its first row of letters is.
fn rows_showing(frame: &[u32], w: usize, slot: usize) -> usize {
    let n = LABEL
        .iter()
        .enumerate()
        .take_while(|(dy, bits)| {
            let y = LABEL_TOP + slot * SLOT_PITCH + dy - 1;
            (0..32).all(|dx| {
                let p = frame[y * w + LABEL_LEFT + dx] & 0xFF_FFFF;
                p == if *bits >> dx & 1 != 0 { LABEL_BLUE } else { SLOT_GREEN }
            })
        })
        .count();
    if n >= 2 { n } else { 0 }
}

/// The screen is up, the panel all the way open. `w` is the frame's row length.
pub fn is_the_screen(frame: &[u32], w: usize, h: usize) -> bool {
    w >= FREE_RIGHT + 2 && h >= LABEL_TOP + 3 * SLOT_PITCH + 12 && (0..4).all(|s| rows_showing(frame, w, s) == LABEL.len())
}

/// Each slot's frame: its left and right columns, and its top row in the first slot; it's `FRAME_H` rows tall, and the
/// frame of the slot under the cursor is yellow.
const FRAME_LEFT: usize = 56;
const FRAME_RIGHT: usize = 200;
const FRAME_TOP: usize = 59;
const FRAME_H: usize = 28;
const CURSOR_YELLOW: u32 = cram_rgb(0x06EE, 0);

/// The slot the game's cursor is on, by its yellow frame.
pub fn cursor(frame: &[u32], w: usize) -> Option<usize> {
    (0..4).find(|s| frame.get((FRAME_TOP + s * SLOT_PITCH + 5) * w + FRAME_LEFT).is_some_and(|&p| p & 0xFF_FFFF == CURSOR_YELLOW))
}

/// The slot under the pointer at `at` (screen x, y).
pub fn hovered_slot(at: (u8, u8)) -> Option<usize> {
    let (x, y) = (at.0 as usize, at.1 as usize);
    if !(FRAME_LEFT..=FRAME_RIGHT).contains(&x) || y < FRAME_TOP {
        return None;
    }
    let s = (y - FRAME_TOP) / SLOT_PITCH;
    (s < 4 && (y - FRAME_TOP) % SLOT_PITCH < FRAME_H).then_some(s)
}

/// The pad states, one a frame, for one step of the cursor from slot `from` towards slot `to`: Up or Down, held two
/// frames and let go for two (held longer, it repeats). One step at a time, looking where the cursor went after each
/// and going on only while it gets closer: when loading it skips the empty slots. Only Start, from `choose_presses`,
/// chooses, once the cursor is seen on the slot clicked.
pub fn step_presses(from: usize, to: usize) -> Vec<u16> {
    const UP: u16 = 1;
    const DOWN: u16 = 2;
    let b = if to < from { UP } else { DOWN };
    vec![b, b, 0, 0]
}


/// B, to leave the screen without choosing.
pub fn back_presses() -> Vec<u16> {
    vec![0x10, 0x10, 0, 0]
}

/// Start, to choose the slot the cursor is on.
pub fn choose_presses() -> Vec<u16> {
    vec![0x80, 0x80, 0, 0]
}

/// A glyph a little smaller than the font's: one row that repeats the one above it goes, and one column that repeats
/// its neighbour, so the shape holds and the gap after it stays. The baseline stays where it was; a space is 3 wide.
fn smaller(rows: [u8; 8], advance: usize) -> ([u8; 8], usize) {
    let mut g = rows;
    if let Some(r) = (1..7).rev().find(|&r| g[r] != 0 && g[r] == g[r - 1]) {
        g.copy_within(0..r, 1);
        g[0] = 0;
    }
    let col = |g: &[u8; 8], c: usize| g.iter().map(|b| b >> (7 - c) & 1).fold(0u8, |a, b| a << 1 | b);
    if g == [0; 8] {
        return (g, advance.min(3));
    }
    if advance >= 6 {
        if let Some(c) = (1..7).find(|&c| col(&g, c) != 0 && col(&g, c) == col(&g, c - 1)) {
            for b in g.iter_mut() {
                let keep = *b & !(0xFFu8 >> c);
                *b = keep | (*b << 1 & (0xFFu8 >> c));
            }
            return (g, advance - 1);
        }
    }
    (g, advance)
}

/// How wide `s` comes out drawn smaller, the gap after its last letter included.
fn small_width(font: &Font, s: &str) -> usize {
    s.chars().filter_map(|c| font.bitmap(c)).map(|(g, a)| smaller(g, a).1).sum()
}

/// The longer name if it fits the slot, else the shorter.
fn fit<'a>(font: &Font, names: (&'a str, &'a str), room: usize) -> Option<&'a str> {
    [names.0, names.1].into_iter().find(|n| small_width(font, n) <= room)
}

/// On the Investigation File screen, swaps each slot's TOTAL SAVES for where the save was made. Nothing otherwise.
pub fn draw(frame: &mut [u32], w: usize, h: usize, font: &Font, places: &[Option<u16>; 4]) -> bool {
    if w < FREE_RIGHT + 2 || h < LABEL_TOP + 3 * SLOT_PITCH + 12 {
        return false;
    }
    let mut any = false;
    for (slot, sp) in places.iter().enumerate() {
        let shown = rows_showing(frame, w, slot);
        if shown == 0 {
            continue;
        }
        any = true;
        let top = LABEL_TOP + slot * SLOT_PITCH;
        let (first, last) = (top - 1, top - 1 + LABEL.len());
        // what lies below the panel's edge, put back once the place is drawn
        let below: Vec<u32> = frame[(first + shown) * w..last * w].to_vec();
        for y in first..last {
            frame[y * w + FREE_LEFT..y * w + FREE_RIGHT].fill(SLOT_GREEN);
        }
        if let Some(name) = sp.and_then(place).and_then(|n| fit(font, n, FREE_RIGHT - FREE_LEFT - 1)) {
            // right-aligned, as the count was
            let mut x = FREE_RIGHT - small_width(font, name);
            for (g, advance) in name.chars().filter_map(|c| font.bitmap(c)).map(|(g, a)| smaller(g, a)) {
                for (row, bits) in g.iter().enumerate() {
                    for c in 0..8 {
                        if bits & (0x80 >> c) != 0 && x + c < w {
                            frame[(top + 2 + row) * w + x + c] = WHITE;
                        }
                    }
                }
                x += advance;
            }
        }
        frame[(first + shown) * w..last * w].copy_from_slice(&below);
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hw::brm::BrmFile;

    #[test]
    fn slots_are_clicked_and_marked_where_their_frames_are() {
        assert_eq!(hovered_slot((100, 59)), Some(0));
        assert_eq!(hovered_slot((100, 86)), Some(0));
        // the gap between two slots, and off to the side
        assert_eq!(hovered_slot((100, 89)), None);
        assert_eq!(hovered_slot((100, 91)), Some(1));
        assert_eq!(hovered_slot((100, 182)), Some(3));
        assert_eq!(hovered_slot((100, 190)), None);
        assert_eq!(hovered_slot((30, 70)), None);
        // towards a slot below, Down; above, Up
        assert_eq!(step_presses(0, 2), vec![2, 2, 0, 0]);
        assert_eq!(step_presses(3, 2), vec![1, 1, 0, 0]);
        assert_eq!(choose_presses(), vec![0x80, 0x80, 0, 0]);
        // the cursor is the slot with the yellow frame
        let (w, h) = (256, 224);
        let mut f = vec![0u32; w * h];
        f[(FRAME_TOP + 2 * SLOT_PITCH + 5) * w + FRAME_LEFT] = CURSOR_YELLOW;
        assert_eq!(cursor(&f, w), Some(2));
        let _ = h;
    }

    fn screen() -> Vec<u32> {
        let (w, h) = (256, 224);
        let mut f = vec![SLOT_GREEN; w * h];
        for slot in 0..4 {
            for (dy, bits) in LABEL.iter().enumerate() {
                let y = LABEL_TOP + slot * SLOT_PITCH + dy - 1;
                for dx in 0..32 {
                    if bits >> dx & 1 != 0 {
                        f[y * w + LABEL_LEFT + dx] = LABEL_BLUE;
                    }
                }
            }
        }
        f
    }

    #[test]
    fn the_screen_is_told_by_its_labels() {
        let f = screen();
        assert!(is_the_screen(&f, 256, 224));
        let mut g = f.clone();
        g[(LABEL_TOP + 2 * SLOT_PITCH) * 256 + LABEL_LEFT] = 0;
        assert!(!is_the_screen(&g, 256, 224));
        assert!(!is_the_screen(&vec![0; 256 * 224], 256, 224));
    }

    #[test]
    fn slots_give_their_script_file() {
        let mut brm = BrmStore { files: Vec::new(), free: 100, auto_mark: None };
        let mut data = vec![0u8; 0x1C0];
        data[12..14].copy_from_slice(&0x54u16.to_be_bytes());
        brm.files.push(BrmFile { name: *b"SNATCHER_04", flag: 0, start: 0, blocks: 14, data });
        assert_eq!(places(&brm), [None, None, None, Some(27)]);
        assert_eq!(place(27).map(|p| p.0), Some("Outer Heaven"));
    }

    #[test]
    fn the_label_goes_and_the_place_takes_its_room() {
        let font = Font::for_tests(6);
        let mut f = screen();
        assert!(draw(&mut f, 256, 224, &font, &[Some(27), None, None, None]));
        // no label left in any slot
        assert!(!f.iter().any(|&p| p == LABEL_BLUE));
        // a panel still opening: the first slot half shown, the rest not yet
        let mut g = screen();
        let edge = LABEL_TOP + 6;
        for p in &mut g[edge * 256..] {
            *p = 0x0011_2233;
        }
        assert!(draw(&mut g, 256, 224, &font, &[Some(27), None, None, None]));
        assert!(!g.iter().any(|&p| p == LABEL_BLUE));
        assert!(g[edge * 256..].iter().all(|&p| p == 0x0011_2233));
        // and the long names give way to short ones
        assert_eq!(fit(&font, ("Freddy's Apartment", "Freddy's Apt."), 69), Some("Freddy's Apt."));
    }

    #[test]
    fn smaller_glyphs_drop_a_repeated_row_and_column() {
        // an H: posts, a bar, posts
        let h = [0, 0b1000_0100, 0b1000_0100, 0b1111_1100, 0b1000_0100, 0b1000_0100, 0b1000_0100, 0];
        let (g, a) = smaller(h, 8);
        assert_eq!(a, 7);
        assert_eq!(g, [0, 0, 0b1000_1000, 0b1000_1000, 0b1111_1000, 0b1000_1000, 0b1000_1000, 0]);
    }
}
