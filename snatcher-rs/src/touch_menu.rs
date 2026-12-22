//! The menu three fingers bring up, for what a touchscreen has no other way to: the game stops behind it. Its rows are
//! tall enough for a finger.

use crate::textlog::{backdrop, Font, VIEW_H, VIEW_W};

const TOP: usize = 56;
const ROW_H: usize = 36;
const LEFT: usize = 16;
const BAR: u32 = 0x0024_48C0;
const WHITE: u32 = 0x00FF_FFFF;
const YELLOW: u32 = 0x00FF_FF00;
const GREY: u32 = 0x0060_6060;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Resume,
    Log,
    FastForward,
    Settings,
}

const ITEMS: [Item; 4] = [Item::Resume, Item::Log, Item::FastForward, Item::Settings];

pub struct TouchMenu {
    pub cursor: usize,
    fast: bool,
    settings: bool,
}

impl TouchMenu {
    /// `fast`: fast-forward is on. `settings`: they can be opened from here.
    pub fn new(fast: bool, settings: bool) -> TouchMenu {
        TouchMenu { cursor: 0, fast, settings }
    }

    /// Up or Down, round the ends.
    pub fn step(&mut self, down: bool) {
        let n = if self.settings { ITEMS.len() } else { ITEMS.len() - 1 };
        self.cursor = (self.cursor + if down { 1 } else { n - 1 }) % n;
    }

    /// The row that can be chosen at `at` (screen x, y).
    pub fn row_at(&self, at: (u8, u8)) -> Option<usize> {
        let i = (at.1 as usize).checked_sub(TOP)? / ROW_H;
        (i < ITEMS.len() && (self.settings || ITEMS[i] != Item::Settings)).then_some(i)
    }

    pub fn item(&self) -> Item {
        ITEMS[self.cursor]
    }

    /// On a canvas of `VIEW_W` x `VIEW_H`, over a dimmed copy of the game's picture.
    pub fn draw(&self, canvas: &mut [u32], picture: &[u32], w: usize, h: usize, font: &Font) {
        backdrop(canvas, picture, w, h, w);
        font.text_scaled(canvas, VIEW_W, VIEW_H, LEFT, 24, "PAUSED", YELLOW, 2);
        for (i, item) in ITEMS.into_iter().enumerate() {
            let y = TOP + i * ROW_H;
            if i == self.cursor {
                canvas[y * VIEW_W..(y + ROW_H) * VIEW_W].fill(BAR);
            }
            let words = match item {
                Item::Resume => "Resume",
                Item::Log => "Dialogue log",
                Item::FastForward if self.fast => "Fast-forward: on",
                Item::FastForward => "Fast-forward: off",
                Item::Settings => "Settings",
            };
            let colour = if item == Item::Settings && !self.settings { GREY } else { WHITE };
            font.text_scaled(canvas, VIEW_W, VIEW_H, LEFT, y + (ROW_H - 16) / 2, words, colour, 2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finger_finds_the_row_it_is_drawn_on() {
        let (mut m, font) = (TouchMenu::new(false, true), Font::for_tests(6));
        for i in 0..ITEMS.len() {
            m.cursor = i;
            let mut canvas = vec![0; VIEW_W * VIEW_H];
            m.draw(&mut canvas, &[0; 4], 2, 2, &font);
            for y in 0..VIEW_H {
                assert_eq!(m.row_at((250, y as u8)) == Some(i), canvas[y * VIEW_W + 250] == BAR);
            }
        }
    }

    #[test]
    fn settings_cant_be_chosen_where_they_cant_be_opened() {
        let mut m = TouchMenu::new(false, false);
        assert_eq!(m.row_at((100, (TOP + 3 * ROW_H) as u8)), None);
        m.step(false);
        assert_eq!(m.item(), Item::FastForward);
        m.step(true);
        assert_eq!(m.item(), Item::Resume);
    }
}
