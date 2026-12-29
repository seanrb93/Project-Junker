//! A SETTINGS line on the title menu, below the game's own.
//!
//! The game's menu is left to itself: this only looks at it, draws one more line in its lettering, and decides which
//! Up, Down and Start presses it gets to see. The word is put together from the game's own letters, read from video
//! memory, except for the S, which the game doesn't have and is drawn here to match.

use crate::hw::Machine;
use crate::stage::SpritePatch;

const LEFT: usize = 88;
/// Screen row of the menu's first line, NEW GAME.
const FIRST_LINE: usize = 160;
const ARROW_X: usize = 72;
/// Video memory tiles of the words: three sprites each, four cells wide and two high.
const CONTINUE_LIT: [usize; 3] = [0x1E, 0x26, 0x2E];
const CONTINUE_DIM: [usize; 3] = [0x5C, 0x64, 0x6C];
const NEW_GAME_LIT: [usize; 3] = [0x06, 0x0E, 0x16];
const NEW_GAME_DIM: [usize; 3] = [0x44, 0x4C, 0x54];
const ARROW: usize = 0x02;
/// The sprite attribute words the game uses: palette 1 and the tile.
const ARROW_ATTR: u16 = 0x2002;

const UP: u16 = 1;
const DOWN: u16 = 2;
const START: u16 = 128;

/// The S, in the lit word's colours: d and e are the letter; digits are its shadow.
/// Nine rows of letter and one of shadow, the same as the game's letters.
const S_LIT: [&str; 10] = [
    "...dddd6d...",
    "..ddeeedde3.",
    ".dde34.ede3.",
    ".ddde3..ee3.",
    "..edddd3..4.",
    "...eedddd.3.",
    ".d..3eeddd3.",
    ".dd3...dde3.",
    "..dddddde33.",
    "...eeeeee3..",
];

/// A word's colour indexes: 16 rows of up to 96 columns, 0 clear.
type Word = [[u8; 96]; 16];

fn word(vram: &[u8], tiles: [usize; 3]) -> Word {
    let mut w = [[0u8; 96]; 16];
    for (si, &t0) in tiles.iter().enumerate() {
        for tx in 0..4 {
            for y in 0..16 {
                let t = t0 + tx * 2 + y / 8;
                for x in 0..8 {
                    let b = vram[(t * 32 + (y % 8) * 4 + x / 2) & 0xFFFF];
                    w[y][si * 32 + tx * 8 + x] = if x % 2 == 0 { b >> 4 } else { b & 15 };
                }
            }
        }
    }
    w
}

/// Whether a colour is the face of a letter rather than its shadow, in either of the words' palettes.
fn is_face(c: u8) -> bool {
    c == 1 || c >= 12
}

/// Where the game's own words start their first letter, and the one clear column it leaves between letters' faces.
const WORD_LEFT: usize = 2;
const LETTER_GAP: usize = 1;

/// Copies one letter, given the columns of its face, to `x`, and returns where the next one goes. A letter's shadow
/// falls to its right, under the next letter's face, so faces always win and a shadow never overwrites anything.
fn put_letter(out: &mut Word, x: usize, from: &Word, first: usize, last: usize) -> usize {
    const SHADOW_REACH: usize = 3;
    for row in 0..16 {
        for col in first..=(last + SHADOW_REACH).min(95) {
            let c = from[row][col];
            let to = x + col - first;
            if c == 0 || to >= 96 {
                continue;
            }
            if col <= last && is_face(c) {
                out[row][to] = c;
            } else if !is_face(c) && out[row][to] == 0 {
                out[row][to] = c;
            }
        }
    }
    x + last - first + 1 + LETTER_GAP
}

/// The line's pixels as colour indexes, and how wide it came out. Letters are spaced as the game spaces its own: that's
/// measured between faces, as the columns they're cut from also hold bits of their neighbours' shadows.
pub fn settings_word(vram: &[u8], lit: bool) -> (Word, usize) {
    let cont = word(vram, if lit { CONTINUE_LIT } else { CONTINUE_DIM });
    let new = word(vram, if lit { NEW_GAME_LIT } else { NEW_GAME_DIM });
    let mut drawn_s = [[0u8; 96]; 16];
    for (row, line) in S_LIT.iter().enumerate() {
        for (i, ch) in line.bytes().enumerate() {
            drawn_s[row + 4][i] = match ch {
                b'.' => 0,
                b'd' => if lit { 13 } else { 12 },
                b'e' => if lit { 14 } else { 15 },
                d => d - b'0',
            };
        }
    }
    let mut out = [[0u8; 96]; 16];
    let mut x = WORD_LEFT;
    x = put_letter(&mut out, x, &drawn_s, 1, 10);
    x = put_letter(&mut out, x, &new, 14, 22); // E, of NEW
    x = put_letter(&mut out, x, &cont, 34, 42); // T
    x = put_letter(&mut out, x, &cont, 34, 42); // T
    x = put_letter(&mut out, x, &cont, 44, 48); // I
    x = put_letter(&mut out, x, &cont, 50, 60); // N
    x = put_letter(&mut out, x, &new, 44, 52); // G
    x = put_letter(&mut out, x, &drawn_s, 1, 10);
    // with room for the last shadow
    (out, (x + 3).min(96))
}

/// What the menu is doing, seen once a frame.
#[derive(Default)]
pub struct TitleMenu {
    pub active: bool,
    /// the cursor is on our line
    pub on_settings: bool,
    has_saves: bool,
    game_on_new_game: bool,
    prev: u16,
    /// presses kept from the game until they're let go, so a held button can't reach it late
    swallow: u16,
    /// pixels to put over the picture
    pixels: Vec<(u16, u16, u32)>,
}

impl TitleMenu {
    /// The game is at its title menu, waiting for a choice.
    fn at_menu(m: &Machine) -> bool {
        let w = |a: usize| u16::from_be_bytes([m.prg_ram[a], m.prg_ram[a + 1]]);
        w(0x7842) == 1 && w(0x7896) == 9 && matches!(w(0x7898), 1 | 2) && m.prg_ram[0x2800C..].starts_with(b"DATA_D2")
    }

    /// Once a frame, with the machine at hand.
    pub fn observe(&mut self, m: &mut Machine) {
        self.active = Self::at_menu(m);
        self.pixels.clear();
        if !self.active {
            self.on_settings = false;
            self.swallow = 0;
            m.stage.sprite_patch = None;
            return;
        }
        let w = |a: usize| u16::from_be_bytes([m.prg_ram[a], m.prg_ram[a + 1]]);
        // with saves the menu has two lines, and $7F78 says which; without, one
        self.has_saves = w(0x7898) == 1;
        self.game_on_new_game = !self.has_saves || w(0x7F78) == 3;
        let line_y = if self.has_saves { FIRST_LINE + 32 } else { FIRST_LINE + 16 };
        let colours = m.stage.line(0).colours;
        let shade = |c: u8| colours[16 + c as usize];
        let (word, width) = settings_word(&m.stage.art, self.on_settings);
        for (y, row) in word.iter().enumerate() {
            for (x, &c) in row.iter().enumerate().take(width + 2) {
                if c != 0 {
                    self.pixels.push(((LEFT + x) as u16, (line_y + y) as u16, shade(c)));
                }
            }
        }
        if self.on_settings {
            // the game's arrow, moved here
            for y in 0..16 {
                for tx in 0..2 {
                    let t = ARROW + tx * 2 + y / 8;
                    for x in 0..8 {
                        let b = m.stage.art[t * 32 + (y % 8) * 4 + x / 2];
                        let c = if x % 2 == 0 { b >> 4 } else { b & 15 };
                        if c != 0 {
                            self.pixels.push(((ARROW_X + tx * 8 + x) as u16, (line_y + y) as u16, shade(c)));
                        }
                    }
                }
            }
            // while it's here the game's own arrow goes, and the word it's on goes dim
            let (lit, dim) = if self.has_saves { (CONTINUE_LIT, CONTINUE_DIM) } else { (NEW_GAME_LIT, NEW_GAME_DIM) };
            let attr = |t: usize| 0x2000 | t as u16;
            m.stage.sprite_patch = Some(SpritePatch {
                hide: ARROW_ATTR,
                remap: [(attr(lit[0]), attr(dim[0])), (attr(lit[1]), attr(dim[1])), (attr(lit[2]), attr(dim[2]))],
            });
        } else {
            m.stage.sprite_patch = None;
        }
    }

    /// What the game should see of this pad, and whether Start was just pressed on our line.
    pub fn filter(&mut self, pad: u16) -> (u16, bool) {
        if !self.active {
            self.prev = pad;
            return (pad, false);
        }
        let fresh = pad & !self.prev;
        self.prev = pad;
        self.swallow &= pad;
        let mut open = false;
        if self.on_settings {
            if fresh & UP != 0 {
                // back to the line above, which is where the game's cursor already is
                self.on_settings = false;
                self.swallow |= UP;
            } else if fresh & DOWN != 0 {
                // round to the top: with two lines the game has to move its cursor, with one it's there
                self.on_settings = false;
                if !self.has_saves {
                    self.swallow |= DOWN;
                }
            } else {
                if fresh & START != 0 {
                    open = true;
                }
                // nothing else reaches the game while the cursor is here
                self.swallow |= pad;
            }
        } else if self.has_saves {
            if fresh & DOWN != 0 && !self.game_on_new_game {
                self.on_settings = true;
                self.swallow |= DOWN;
            } else if fresh & UP != 0 && self.game_on_new_game {
                // round from the top: the game's cursor has to come off NEW GAME, so it gets this press
                self.on_settings = true;
            }
        } else if fresh & (UP | DOWN) != 0 {
            self.on_settings = true;
            self.swallow |= fresh & (UP | DOWN);
        }
        (pad & !self.swallow, open)
    }

    /// The pad states, one a frame, for a click at `at` (screen x, y): Down until the cursor is on the line clicked, then
    /// Start, each held two frames and let go for two, going through `filter` as a player's would. The lines, top
    /// first, are NEW GAME, CONTINUE (with saves) and ours, 16 rows apart from row 160; Down goes down them and round
    /// to the top. None when the menu isn't up or the click isn't on a line.
    pub fn click_presses(&self, at: (u8, u8)) -> Option<Vec<u16>> {
        let mut out = self.move_presses(self.hovered_line(at)?);
        out.extend([START, START, 0, 0]);
        Some(out)
    }

    /// The line the cursor is on, from the top.
    pub fn cursor_line(&self) -> usize {
        if self.on_settings {
            self.lines() - 1
        } else if self.has_saves && !self.game_on_new_game {
            1
        } else {
            0
        }
    }

    /// The pad states, one a frame, that bring the cursor to line `to`: Down until it's there, round from the bottom,
    /// each held two frames and let go for two.
    pub fn move_presses(&self, to: usize) -> Vec<u16> {
        let n = self.lines();
        let mut out = Vec::new();
        for _ in 0..(to + n - self.cursor_line()) % n {
            out.extend([DOWN, DOWN, 0, 0]);
        }
        out
    }

    /// How many lines the menu has: NEW GAME, CONTINUE with saves, and ours.
    fn lines(&self) -> usize {
        if self.has_saves { 3 } else { 2 }
    }

    /// The line under the pointer at `at` (screen x, y), from the top, while the menu is up.
    pub fn hovered_line(&self, at: (u8, u8)) -> Option<usize> {
        let (x, y) = (at.0 as usize, at.1 as usize);
        let n = self.lines();
        (self.active && (ARROW_X..LEFT + 96).contains(&x) && (FIRST_LINE..FIRST_LINE + n * 16).contains(&y)).then(|| (y - FIRST_LINE) / 16)
    }

    /// Puts the line over a tightly packed picture.
    pub fn draw(&self, pixels: &mut [u32], w: usize, h: usize) {
        for &(x, y, c) in &self.pixels {
            if (x as usize) < w && (y as usize) < h {
                pixels[y as usize * w + x as usize] = c;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(has_saves: bool, on_new: bool) -> TitleMenu {
        TitleMenu { active: true, has_saves, game_on_new_game: on_new, ..Default::default() }
    }

    fn tap(t: &mut TitleMenu, b: u16) -> (u16, bool) {
        let r = t.filter(b);
        t.filter(0);
        r
    }

    #[test]
    fn the_drawn_s_sits_on_the_same_line_as_the_game_s_letters() {
        let has_letter = |row: &str| row.contains('d');
        assert!(has_letter(S_LIT[0]));
        assert!(has_letter(S_LIT[8]));
        assert!(!has_letter(S_LIT[9]), "the row under the letters is shadow");
        assert_eq!(S_LIT.len(), 10);
    }

    #[test]
    fn with_saves_the_cursor_goes_round_three_lines() {
        // from CONTINUE, down: onto our line, and the game sees nothing
        let mut t = menu(true, false);
        assert_eq!(tap(&mut t, DOWN), (0, false));
        assert!(t.on_settings);
        // up: back on CONTINUE, the game sees nothing and its cursor never moved
        assert_eq!(tap(&mut t, UP), (0, false));
        assert!(!t.on_settings);
        // down again, then down: round to NEW GAME, so the game does see this one
        tap(&mut t, DOWN);
        assert_eq!(tap(&mut t, DOWN), (DOWN, false));
        assert!(!t.on_settings);
        t.game_on_new_game = true;
        // from NEW GAME, up: round to our line, the game's cursor moving off to CONTINUE underneath
        assert_eq!(tap(&mut t, UP), (UP, false));
        assert!(t.on_settings);
        t.game_on_new_game = false;
        // from NEW GAME, down: the ordinary move, ours to leave alone
        let mut t = menu(true, true);
        assert_eq!(tap(&mut t, DOWN), (DOWN, false));
        assert!(!t.on_settings);
        // from CONTINUE, up: the same
        let mut t = menu(true, false);
        assert_eq!(tap(&mut t, UP), (UP, false));
        assert!(!t.on_settings);
    }

    #[test]
    fn without_saves_two_lines_and_the_game_never_notices() {
        let mut t = menu(false, true);
        assert_eq!(tap(&mut t, DOWN), (0, false));
        assert!(t.on_settings);
        assert_eq!(tap(&mut t, DOWN), (0, false));
        assert!(!t.on_settings);
        assert_eq!(tap(&mut t, UP), (0, false));
        assert!(t.on_settings);
        assert_eq!(tap(&mut t, UP), (0, false));
        assert!(!t.on_settings);
    }

    #[test]
    fn start_on_our_line_opens_and_reaches_only_us() {
        let mut t = menu(true, false);
        tap(&mut t, DOWN);
        assert_eq!(t.filter(START), (0, true));
        // held: only once
        assert_eq!(t.filter(START), (0, false));
        t.filter(0);
        // other buttons don't reach the game here either
        assert_eq!(tap(&mut t, 64), (0, false));
        // but Start elsewhere is the game's
        let mut t = menu(true, false);
        assert_eq!(t.filter(START), (START, false));
    }

    #[test]
    fn a_held_button_cant_reach_the_game_late() {
        let mut t = menu(true, false);
        assert_eq!(t.filter(DOWN), (0, false));
        assert_eq!(t.filter(DOWN), (0, false));
        assert_eq!(t.filter(0), (0, false));
        // leaving with up held: swallowed until let go
        assert_eq!(t.filter(UP), (0, false));
        assert!(!t.on_settings);
        assert_eq!(t.filter(UP), (0, false));
        assert_eq!(t.filter(0), (0, false));
        assert_eq!(tap(&mut t, UP), (UP, false));
    }

    #[test]
    fn a_click_moves_down_to_its_line_and_presses_start() {
        let tap4 = |b: u16| [b, b, 0, 0];
        // with saves, the cursor on CONTINUE: NEW GAME is round past ours, CONTINUE is where it is, ours is one down
        let t = menu(true, false);
        assert_eq!(t.click_presses((120, 165)).unwrap(), [tap4(DOWN), tap4(DOWN), tap4(START)].concat());
        assert_eq!(t.click_presses((120, 180)).unwrap(), tap4(START).to_vec());
        assert_eq!(t.click_presses((120, 200)).unwrap(), [tap4(DOWN), tap4(START)].concat());
        // without saves, two lines; below them, or off to the side, nothing
        let t = menu(false, true);
        assert_eq!(t.click_presses((120, 180)).unwrap(), [tap4(DOWN), tap4(START)].concat());
        assert_eq!(t.click_presses((120, 195)), None);
        assert_eq!(t.click_presses((20, 165)), None);
        assert_eq!(TitleMenu::default().click_presses((120, 165)), None);
        // the presses do what they say through the filter: from CONTINUE, a click on ours opens the settings
        let mut t = menu(true, false);
        let opened = t.click_presses((120, 200)).unwrap().into_iter().any(|p| t.filter(p).1);
        assert!(opened && t.on_settings);
    }

    #[test]
    fn the_cursor_is_brought_to_the_line_under_the_pointer() {
        let t = menu(true, false);
        assert_eq!(t.cursor_line(), 1);
        assert_eq!(t.hovered_line((120, 165)), Some(0));
        // to NEW GAME, round past ours; to CONTINUE, nothing; to ours, one down
        assert_eq!(t.move_presses(0), vec![DOWN, DOWN, 0, 0, DOWN, DOWN, 0, 0]);
        assert!(t.move_presses(1).is_empty());
        assert_eq!(t.move_presses(2), vec![DOWN, DOWN, 0, 0]);
        assert_eq!(menu(false, true).hovered_line((120, 200)), None);
        assert_eq!(TitleMenu::default().hovered_line((120, 165)), None);
    }

    #[test]
    fn away_from_the_menu_it_does_nothing() {
        let mut t = TitleMenu::default();
        assert_eq!(t.filter(DOWN | START), (DOWN | START, false));
    }

    #[test]
    fn words_read_tiles_column_first() {
        // the sprite hardware's order: down each column of cells, then across
        let mut vram = vec![0u8; 0x10000];
        let t = CONTINUE_LIT[0] + 2; // second column, top cell
        vram[t * 32] = 0xD0;
        let w = word(&vram, CONTINUE_LIT);
        assert_eq!(w[0][8], 0xD);
        assert_eq!(w[0][0], 0);
        let t = CONTINUE_LIT[1] + 1; // the second sprite, first column, lower cell
        vram[t * 32 + 4] = 0x0E;
        let w = word(&vram, CONTINUE_LIT);
        assert_eq!(w[9][33], 0xE);
    }

    #[test]
    fn the_word_fits_and_the_s_changes_with_it() {
        let vram = vec![0u8; 0x10000];
        let (lit, width) = settings_word(&vram, true);
        let (dim, _) = settings_word(&vram, false);
        assert!(width <= 96, "{}", width);
        assert_eq!(lit[4][4], 13);
        assert_eq!(dim[4][4], 12);
    }

    #[test]
    fn letters_are_spaced_evenly_and_start_where_the_games_words_do() {
        // every cell of the game's words solid, so each letter comes out as a block of its cut's width
        let mut vram = vec![0u8; 0x10000];
        for t0 in [CONTINUE_LIT, NEW_GAME_LIT] {
            for t in t0 {
                vram[t * 32..(t + 8) * 32].fill(0xDD);
            }
        }
        let (w, width) = settings_word(&vram, true);
        let row = &w[9];
        // the S's stem, on a row it's on, is where C and N start
        assert_eq!(w[8][3], 14);
        // one clear column after each letter, between faces of E, T, T, I, N, G and the last S
        for (first, last) in [(13, 21), (23, 31), (33, 41), (43, 47), (49, 59), (61, 69)] {
            assert!(is_face(row[first]) && is_face(row[last]), "{}..{}", first, last);
            assert!(!is_face(row[first - 1]), "before {}", first);
            assert!(!is_face(row[last + 1]), "after {}", last);
        }
        assert!(width >= 80 && width <= 96, "{}", width);
    }

    #[test]
    fn a_shadow_never_marks_the_next_letter() {
        let mut from = [[0u8; 96]; 16];
        // a face, its shadow right after, and the next letter's face inside the shadow's reach
        from[5][10] = 13;
        from[5][11] = 3;
        from[5][12] = 14;
        let mut out = [[0u8; 96]; 16];
        let next = put_letter(&mut out, 0, &from, 10, 10);
        assert_eq!(next, 2);
        assert_eq!(&out[5][..3], &[13, 3, 0]);
        // and a face already there stays
        let mut out = [[0u8; 96]; 16];
        out[5][1] = 14;
        put_letter(&mut out, 0, &from, 10, 10);
        assert_eq!(out[5][1], 14);
    }
}
