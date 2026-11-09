//! Dims the command menu's items that have nothing new to say. Snatcher often wants the same command chosen again and
//! again before the story moves on; once an item gives back exactly the text it gave last time, and leaves the player at
//! the same menu, it's shown dimmed. An item that opens a submenu is dimmed when everything in that submenu is.
//!
//! Only what's drawn changes: the game's memory isn't touched. What it reads:
//! - the menu runs while `$7A25` is 0, with `$9853` items whose text is at `$1E000` + the words at `$9854`;
//! - `$79F4` takes the chosen item, from 1, when one is chosen (`$11150`); a submenu replaces the items without the menu
//!   closing, and the script carries on, printing its reply, once `$7A25` goes to 3;
//! - the script file in use is `$980C`;
//! - the printer's glyphs ([`TextEvent`]) give where each item is drawn: x as is, y from the top of the text area, which
//!   is screen row 144. Menu items are drawn in colour 4, the one under the cursor again in 1.

use crate::hw::TextEvent;
use crate::textlog::Font;
use std::collections::{HashMap, HashSet};

/// Screen row of the text area's top.
const TEXT_TOP: usize = 144;

type Key = u64;

/// A choice, waiting to see what it leads to.
#[derive(Clone, Copy, Debug)]
struct Pending {
    menu: Key,
    item: usize,
    /// the menu the player started from, before any submenus
    root: Key,
    /// the reply's text, hashed as it's printed
    text: u64,
    any_text: bool,
    /// the menu has closed and the script is replying
    left_menu: bool,
}

#[derive(Default)]
pub struct MenuHints {
    /// the menu on screen now, and its items' text
    menu: Option<Key>,
    items: Vec<String>,
    root: Option<Key>,
    pending: Option<Pending>,
    last_choice: u8,
    /// the last reply each item gave
    replies: HashMap<(Key, usize), u64>,
    /// items whose last two replies were the same
    same: HashSet<(Key, usize)>,
    /// items that open a submenu: which, and how many items it has
    links: HashMap<(Key, usize), (Key, usize)>,
    /// glyphs drawn since the text area was last cleared: (x, y, code, colour)
    glyphs: Vec<(u8, u8, u8, u8)>,
    /// the dialogue printer is on a page: its glyphs are a reply, where a menu's are drawn without it
    printing: bool,
}

fn fnv(h: u64, b: u8) -> u64 {
    (h ^ b as u64).wrapping_mul(0x100_0000_01B3)
}
const FNV_START: u64 = 0xCBF2_9CE4_8422_2325;

impl MenuHints {
    /// Once a frame, before that frame's text events, with the sub CPU's memory.
    pub fn observe(&mut self, prg: &[u8]) {
        let n = prg[0x9853] as usize;
        let open = prg[0x7A25] == 0 && n > 0 && n <= 16;
        let key = open.then(|| {
            let mut h = fnv(fnv(FNV_START, prg[0x980C]), prg[0x980D]);
            for b in &prg[0x9854..0x9854 + 2 * n] {
                h = fnv(h, *b);
            }
            h
        });
        let choice = if open { prg[0x79F4] } else { 0 };
        if key != self.menu {
            self.menu_changed(key);
            self.menu = key;
            self.items = if open { (0..n).map(|i| item_text(prg, i)).collect() } else { Vec::new() };
            // a submenu's size is only known once it's on screen
            if let Some(k) = key {
                for v in self.links.values_mut() {
                    if v.0 == k {
                        v.1 = n;
                    }
                }
            }
        }
        if let Some(k) = key {
            if choice != self.last_choice && (1..=n).contains(&(choice as usize)) {
                self.pending = Some(Pending { menu: k, item: choice as usize - 1, root: self.root.unwrap_or(k), text: FNV_START, any_text: false, left_menu: false });
            }
        }
        self.last_choice = choice;
    }

    fn menu_changed(&mut self, key: Option<Key>) {
        match (key, self.pending) {
            // the menu closed: the script replies
            (None, Some(mut p)) => {
                p.left_menu = true;
                self.pending = Some(p);
            }
            (None, None) => {}
            // a submenu: the choice led straight to another menu, with nothing said
            (Some(k), Some(p)) if !p.any_text => {
                if k != p.menu {
                    let n = self.links.get(&(p.menu, p.item)).filter(|v| v.0 == k).map_or(0, |v| v.1);
                    self.links.insert((p.menu, p.item), (k, n));
                }
                self.pending = None;
            }
            // back at a menu after a reply
            (Some(k), Some(p)) => {
                let item = (p.menu, p.item);
                let back = k == p.root || k == p.menu;
                if back && p.any_text && self.replies.get(&item) == Some(&p.text) {
                    self.same.insert(item);
                } else {
                    self.same.remove(&item);
                }
                self.replies.insert(item, p.text);
                self.pending = None;
                self.root = Some(k);
            }
            (Some(k), None) => {
                if self.menu.is_none() {
                    self.root = Some(k);
                }
            }
        }
    }

    pub fn feed(&mut self, e: &TextEvent) {
        match *e {
            TextEvent::Clear => {
                self.glyphs.clear();
                self.printing = false;
            }
            TextEvent::Start(_) => self.printing = true,
            TextEvent::Glyph { code, x, y, colour } => {
                self.glyphs.push((x, y, code, colour));
                if let Some(p) = self.pending.as_mut().filter(|p| p.left_menu && self.printing) {
                    p.text = fnv(fnv(p.text, code), y);
                    p.any_text = true;
                }
            }
        }
    }

    /// What it's keeping track of, for the headless runner's log.
    pub fn describe(&self) -> String {
        let reply = |k: &(Key, usize)| format!("{:04x}/{}={:04x}", k.0 & 0xFFFF, k.1, self.replies[k] & 0xFFFF);
        let mut r: Vec<_> = self.replies.keys().map(reply).collect();
        r.sort();
        format!(
            "menu {:?} items {:?} root {:?} pending {:?} links {} same {} replies {:?}",
            self.menu.map(|k| k & 0xFFFF),
            self.items,
            self.root.map(|k| k & 0xFFFF),
            self.pending.map(|p| (p.menu & 0xFFFF, p.item, p.left_menu, p.any_text, p.text & 0xFFFF)),
            self.links.len(),
            self.same.len(),
            r
        )
    }

    fn dim(&self, key: Key, item: usize, depth: usize) -> bool {
        if self.same.contains(&(key, item)) {
            return true;
        }
        match self.links.get(&(key, item)) {
            Some(&(sub, n)) if depth < 4 && n > 0 => (0..n).all(|i| self.dim(sub, i, depth + 1)),
            _ => false,
        }
    }

    /// Whether a command menu is on screen.
    pub fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// The menu's rows as drawn, top first: screen row of the top of the letters, and the columns they span.
    pub fn rows(&self, font: &Font) -> Vec<(usize, usize, usize)> {
        if self.menu.is_none() {
            return Vec::new();
        }
        self.runs(font).into_iter().map(|r| (TEXT_TOP + r.0 as usize, r.1, r.2)).collect()
    }

    /// The menu's rows as drawn: runs of glyphs on one line, split where there's a gap. Line, first column, end column,
    /// text.
    fn runs(&self, font: &Font) -> Vec<(u8, usize, usize, String)> {
        let mut runs: Vec<(u8, usize, usize, String)> = Vec::new();
        // each place once: an item is drawn again where it was when the cursor moves onto it
        let mut at = std::collections::BTreeMap::new();
        for &(x, y, code, colour) in &self.glyphs {
            if colour == 4 || colour == 1 {
                at.insert((y, x), code);
            }
        }
        for (&(y, x), &code) in &at {
            let x = x as usize;
            let gw = font.width(&(code as char).to_string());
            match runs.last_mut() {
                Some(r) if r.0 == y && x <= r.2 + 12 && x >= r.1 => {
                    r.2 = r.2.max(x + gw);
                    r.3.push(code as char);
                }
                _ => runs.push((y, x, x + gw, (code as char).to_string())),
            }
        }
        runs
    }

    /// Greys out the dimmed items on the picture being shown (packed, `w` x `h`).
    pub fn draw(&self, frame: &mut [u32], w: usize, h: usize, font: &Font) {
        let Some(key) = self.menu else { return };
        let runs = self.runs(font);
        for (i, text) in self.items.iter().enumerate() {
            if !self.dim(key, i, 0) {
                continue;
            }
            let Some(r) = runs.iter().find(|r| r.3.trim_end() == text.trim_end()) else { continue };
            let y0 = TEXT_TOP + r.0 as usize;
            for y in y0..(y0 + 8).min(h) {
                for x in r.1..r.2.min(w) {
                    let p = &mut frame[y * w + x];
                    // the letters (cyan, or white under the cursor) go grey; the cursor's blue bar stays
                    if (*p >> 8) & 0xFF > 0x60 {
                        *p = if *p & 0xFF_0000 > 0x80_0000 { 0x00A0_A0A0 } else { 0x0068_6868 };
                    }
                }
            }
        }
    }
}

/// The game's pad bits that a click becomes.
const PAD_UP: u16 = 1;
const PAD_DOWN: u16 = 2;
const PAD_LEFT: u16 = 4;
const PAD_RIGHT: u16 = 8;
const PAD_B: u16 = 0x10;
const PAD_C: u16 = 0x20;
/// The right end of the cursor's bar.
const MENU_RIGHT: usize = 240;

/// The pad states, one a frame, for a click at `at` (screen x, y) on a menu with these `rows` and the cursor on row
/// `cursor`: Up or Down to the row clicked, then C to choose it, each press held for two frames and let go for two, as a
/// player would. None when the click isn't on a row.
pub fn click_presses(rows: &[(usize, usize, usize)], cursor: usize, at: (u8, u8)) -> Option<Vec<u16>> {
    let mut out = move_presses(cursor, hovered_row(rows, at)?);
    out.extend([PAD_C, PAD_C, 0, 0]);
    Some(out)
}

/// The pad states that take the cursor from row `cursor` to row `row`: Up or Down, each held two frames and let go for
/// two. The pointer moving onto a row takes the cursor there, as the buttons would.
pub fn move_presses(cursor: usize, row: usize) -> Vec<u16> {
    let mut out = Vec::new();
    for _ in row..cursor {
        out.extend([PAD_UP, PAD_UP, 0, 0]);
    }
    for _ in cursor..row {
        out.extend([PAD_DOWN, PAD_DOWN, 0, 0]);
    }
    out
}

/// The row of `rows` under the pointer at `at` (screen x, y). The rows are 9 apart: from a pixel above the letters to
/// the next row, and across the cursor's bar, which runs from just before the letters to the text area's right edge.
pub fn hovered_row(rows: &[(usize, usize, usize)], at: (u8, u8)) -> Option<usize> {
    let (x, y) = (at.0 as usize, at.1 as usize);
    rows.iter().position(|&(top, x0, _)| y + 1 >= top && y < top + 8 && x + 8 >= x0 && x < MENU_RIGHT)
}

/// The pad states for a click while the text waits for a press at the end of a page ($137E8): C, as a player would.
pub fn advance_presses() -> Vec<u16> {
    vec![PAD_C, PAD_C, 0, 0]
}

/// The pad states for the other button: B, back out of a submenu.
pub fn back_presses() -> Vec<u16> {
    vec![PAD_B, PAD_B, 0, 0]
}

/// The game's grid of keys (`$79FE` 2 or 3: the videophone's number pad, and the like): cells 8 pixels square, `cols`
/// across (`$97F1`), the first at (`$97F7`, `$97F8` + 9) on screen; the key in each cell from the list at `$79F6`, blank
/// cells between the keys; the cursor on cell `$97F0`. Up and Down move it a row at a time and Left and Right a cell, each
/// skipping blank cells; C enters the key, B takes the last one back ($11684).
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub cols: usize,
    pub left: usize,
    pub top: usize,
    pub cursor: usize,
    pub keys: Vec<u8>,
}

impl Grid {
    /// The grid on screen, read from the sub CPU's memory, if there is one.
    pub fn read(prg: &[u8]) -> Option<Grid> {
        let mode = u16::from_be_bytes([prg[0x79FE], prg[0x79FF]]);
        let cols = prg[0x97F1] as usize;
        if !(2..=3).contains(&mode) || cols == 0 || prg[0x7A25] == 0 {
            return None;
        }
        let at = u32::from_be_bytes([prg[0x79F6], prg[0x79F7], prg[0x79F8], prg[0x79F9]]) as usize & 0xF_FFFF;
        let keys = prg.get(at..at + cols * 16)?.to_vec();
        Some(Grid { cols, left: prg[0x97F7] as usize, top: prg[0x97F8] as usize + 9, cursor: prg[0x97F0] as usize, keys })
    }

    /// The cell with a key under the pointer at `at` (screen x, y).
    pub fn key_at(&self, at: (u8, u8)) -> Option<usize> {
        let (x, y) = (at.0 as usize, at.1 as usize);
        if x < self.left || y < self.top {
            return None;
        }
        let (c, r) = ((x - self.left) / 8, (y - self.top) / 8);
        let i = r * self.cols + c;
        (c < self.cols && self.keys.get(i).is_some_and(|&k| (0x21..0x7F).contains(&k))).then_some(i)
    }

    /// How far the cursor is from cell `to`, in rows and cells.
    pub fn distance(&self, to: usize) -> usize {
        let (cr, cc) = (self.cursor / self.cols, self.cursor % self.cols);
        let (tr, tc) = (to / self.cols, to % self.cols);
        cr.abs_diff(tr) + cc.abs_diff(tc)
    }

    /// The pad states for one step of the cursor towards cell `to`: a row first, then across; none when it's there.
    pub fn step_presses(&self, to: usize) -> Vec<u16> {
        let (cr, cc) = (self.cursor / self.cols, self.cursor % self.cols);
        let (tr, tc) = (to / self.cols, to % self.cols);
        let b = if tr < cr {
            PAD_UP
        } else if tr > cr {
            PAD_DOWN
        } else if tc < cc {
            PAD_LEFT
        } else if tc > cc {
            PAD_RIGHT
        } else {
            return Vec::new();
        };
        vec![b, b, 0, 0]
    }
}

/// C, to enter the key the cursor is on; B, to take the last back.
pub fn grid_enter_presses() -> Vec<u16> {
    vec![PAD_C, PAD_C, 0, 0]
}
pub fn grid_back_presses() -> Vec<u16> {
    vec![PAD_B, PAD_B, 0, 0]
}

fn item_text(prg: &[u8], i: usize) -> String {
    let off = u16::from_be_bytes([prg[0x9854 + 2 * i], prg[0x9855 + 2 * i]]) as i16 as isize;
    prg.get((0x1E000 + off) as usize..).unwrap_or(&[]).iter().take_while(|&&b| b != 0xFF).take(40).filter(|b| (0x20..0x7F).contains(*b)).map(|&b| b as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_videophones_keys_are_found_under_the_pointer() {
        // as the game sets the pad up: 6 cells across from (192, 144), keys in every other cell from row 1, column 1
        let mut keys = vec![0x20u8; 96];
        for (i, k) in b"123456789*0#".iter().enumerate() {
            keys[(1 + 2 * (i / 3)) * 6 + 1 + 2 * (i % 3)] = *k;
        }
        let g = Grid { cols: 6, left: 192, top: 144, cursor: 45, keys };
        // the 1 drawn at (201, 152), the # at (233, 200)
        assert_eq!(g.key_at((203, 154)), Some(7));
        assert_eq!(g.key_at((235, 202)), Some(47));
        // between the keys, and off the grid: nothing
        assert_eq!(g.key_at((211, 154)), None);
        assert_eq!(g.key_at((100, 154)), None);
        // from the 0 to the 1: Up first, then Left
        assert_eq!(g.step_presses(7), vec![PAD_UP, PAD_UP, 0, 0]);
        assert_eq!(Grid { cursor: 9, ..g.clone() }.step_presses(7), vec![PAD_LEFT, PAD_LEFT, 0, 0]);
        assert!(Grid { cursor: 7, ..g.clone() }.step_presses(7).is_empty());
        assert_eq!(g.distance(7), 6 + 2);
    }

    #[test]
    fn pointing_at_a_row_moves_the_cursor_there() {
        assert_eq!(hovered_row(&[(144, 16, 80), (153, 16, 40)], (100, 155)), Some(1));
        assert_eq!(move_presses(0, 2), vec![2, 2, 0, 0, 2, 2, 0, 0]);
        assert_eq!(move_presses(3, 2), vec![1, 1, 0, 0]);
        assert!(move_presses(1, 1).is_empty());
    }

    #[test]
    fn a_click_on_a_row_moves_the_cursor_there_and_chooses_it() {
        // three rows, 9 apart, from screen row 152
        let rows = [(152, 16, 80), (161, 16, 96), (170, 16, 64)];
        // the cursor on the first row, a click on the third: Down twice, then C
        let p = click_presses(&rows, 0, (40, 172)).unwrap();
        assert_eq!(p, vec![2, 2, 0, 0, 2, 2, 0, 0, 0x20, 0x20, 0, 0]);
        // on the row the cursor is on: just C; above it: Up
        assert_eq!(click_presses(&rows, 1, (20, 162)).unwrap(), vec![0x20, 0x20, 0, 0]);
        assert_eq!(click_presses(&rows, 2, (20, 152)).unwrap()[..4], [1, 1, 0, 0]);
        // anywhere along the cursor's bar counts; off the rows, nothing
        assert!(click_presses(&rows, 0, (200, 152)).is_some());
        assert_eq!(click_presses(&rows, 0, (245, 152)), None);
        assert_eq!(click_presses(&rows, 0, (2, 152)), None);
        assert_eq!(click_presses(&rows, 0, (40, 100)), None);
        assert_eq!(click_presses(&[], 0, (40, 152)), None);
    }

    struct Game {
        prg: Vec<u8>,
        hints: MenuHints,
    }

    impl Game {
        fn new() -> Game {
            Game { prg: vec![0; 0x80000], hints: MenuHints::default() }
        }
        /// A menu of these items at offsets from `at`, open.
        fn menu(&mut self, at: u16, items: &[&str]) {
            self.prg[0x7A25] = 0;
            self.prg[0x79F4] = 0;
            self.prg[0x9853] = items.len() as u8;
            let mut off = at;
            for (i, s) in items.iter().enumerate() {
                self.prg[0x9854 + 2 * i..0x9856 + 2 * i].copy_from_slice(&off.to_be_bytes());
                let p = 0x1E000 + off as usize;
                self.prg[p..p + s.len()].copy_from_slice(s.as_bytes());
                self.prg[p + s.len()] = 0xFF;
                off += 0x40;
            }
            self.hints.observe(&self.prg);
        }
        fn choose(&mut self, n: u8) {
            self.prg[0x79F4] = n;
            self.hints.observe(&self.prg);
            // the menu closes for a moment, and redraws without the printer
            self.prg[0x7A25] = 3;
            self.hints.observe(&self.prg);
            self.hints.feed(&TextEvent::Clear);
            self.hints.feed(&TextEvent::Glyph { code: b'X', x: 16, y: 0, colour: 4 });
            self.prg[0x7A25] = 0;
        }
        /// The menu closes and the script prints this.
        fn reply(&mut self, text: &str) {
            self.prg[0x7A25] = 3;
            self.prg[0x9853] = 0;
            self.hints.observe(&self.prg);
            self.hints.feed(&TextEvent::Clear);
            self.hints.feed(&TextEvent::Start(0x9750));
            for (i, c) in text.bytes().enumerate() {
                self.hints.feed(&TextEvent::Glyph { code: c, x: 24 + i as u8, y: 9, colour: 1 });
            }
        }
        fn dim(&self, item: usize) -> bool {
            self.hints.dim(self.hints.menu.unwrap(), item, 0)
        }
    }

    #[test]
    fn an_item_is_dimmed_once_it_says_the_same_again() {
        let mut g = Game::new();
        g.menu(0, &["LOOK", "TALK"]);
        g.choose(2);
        g.reply("Hello.");
        g.menu(0, &["LOOK", "TALK"]);
        assert!(!g.dim(1));
        g.choose(2);
        g.reply("Something new.");
        g.menu(0, &["LOOK", "TALK"]);
        assert!(!g.dim(1), "a new reply isn't nothing new");
        g.choose(2);
        g.reply("Something new.");
        g.menu(0, &["LOOK", "TALK"]);
        assert!(g.dim(1));
        assert!(!g.dim(0));
        // and back again if it ever says something else
        g.choose(2);
        g.reply("At last.");
        g.menu(0, &["LOOK", "TALK"]);
        assert!(!g.dim(1));
    }

    #[test]
    fn a_submenu_item_dims_its_parent_once_all_are_dim() {
        let mut g = Game::new();
        for _ in 0..2 {
            g.menu(0, &["LOOK", "TALK"]);
            g.choose(1);
            g.menu(0x200, &["BARKER", "AREA"]);
            g.choose(1);
            g.reply("A barker.");
        }
        g.menu(0, &["LOOK", "TALK"]);
        assert!(!g.dim(0), "AREA is still untried");
        for _ in 0..2 {
            g.choose(1);
            g.menu(0x200, &["BARKER", "AREA"]);
            g.choose(2);
            g.reply("The area.");
            g.menu(0, &["LOOK", "TALK"]);
        }
        assert!(g.dim(0));
    }

    #[test]
    fn going_somewhere_else_is_never_nothing_new() {
        let mut g = Game::new();
        for _ in 0..3 {
            g.menu(0, &["MOVE", "LOOK"]);
            g.choose(1);
            g.reply("You arrive.");
            g.menu(0x400, &["LEAVE"]);
            g.choose(1);
            g.reply("Back.");
        }
        g.menu(0, &["MOVE", "LOOK"]);
        assert!(!g.dim(0));
    }
}
