//! LOAD in Metal Gear's menu: the four save slots, laid out as the game lays out its menus, to choose one to load or
//! back out. Loading it is `quick_load`'s.

use crate::textlog::Font;

/// The game's menu: a row every 9 pixels from row 144, at x 16, the chosen one on a blue bar to x 239.
const TOP: usize = 144;
const ROW_H: usize = 9;
const LEFT: usize = 16;
const BAR_RIGHT: usize = 240;
const TEXT_TOP: usize = 136;
const BAR: u32 = crate::hw::vdp_render::cram_rgb(0x0E42, 0);
const CYAN: u32 = 0x0000_FFFF;
const WHITE: u32 = 0x00FF_FFFF;
const GREY: u32 = 0x0060_6060;

/// What Metal Gear says when LOAD is chosen, before the files come up: one after another, so it doesn't repeat.
pub const METAL_GEAR_SAYS: [&str; 6] = [
    "Going back to an earlier file, Gillian? Very well. Just remember that whatever we have done since then will be erased.",
    "Shall I retrieve an Investigation File, Gillian? Please be aware that anything you have not saved will be lost.",
    "Understood, Gillian. I will bring up the Investigation Files. Remember, anything since your last save will not be kept.",
    "Gillian, I can restore one of your Investigation Files. Any progress made since it was saved will be lost. Which one would you like?",
    "Which Investigation File, Gillian? Unsaved progress will be lost.",
    "Turning back the clock, Gillian? I will pull up the files, but our recent work will not come with us.",
];

/// The `n`th time LOAD's been chosen, what Metal Gear says.
pub fn metal_gear_says(n: usize) -> &'static str {
    METAL_GEAR_SAYS[n % METAL_GEAR_SAYS.len()]
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    Back,
    /// load this slot, 0 to 3
    Load(usize),
}

pub struct LoadMenu {
    /// each slot's words, and whether there's a save in it
    rows: [(String, bool); 4],
    pub cursor: usize,
}

impl LoadMenu {
    /// `saves`: whether each slot has a save, and the script file it was made in when that's known.
    pub fn new(saves: [(bool, Option<u16>); 4]) -> LoadMenu {
        let rows = std::array::from_fn(|i| {
            let (there, sp) = saves[i];
            let place = sp.and_then(crate::save_screen::place).map(|p| p.0.to_uppercase());
            let words = match (there, place) {
                (false, _) => format!("FILE {}  EMPTY", i + 1),
                (true, Some(p)) => format!("FILE {}  {p}", i + 1),
                (true, None) => format!("FILE {}", i + 1),
            };
            (words, there)
        });
        let cursor = (0..4).find(|&i| saves[i].0).unwrap_or(0);
        LoadMenu { rows, cursor }
    }

    /// Up or Down: to the next slot with a save, round the ends.
    pub fn step(&mut self, down: bool) {
        for k in 1..4 {
            let i = if down { (self.cursor + k) % 4 } else { (self.cursor + 4 - k) % 4 };
            if self.rows[i].1 {
                self.cursor = i;
                return;
            }
        }
    }

    /// Choosing where the cursor is.
    pub fn choose(&self) -> Outcome {
        if self.rows[self.cursor].1 { Outcome::Load(self.cursor) } else { Outcome::Stay }
    }

    /// The slot with a save under the pointer at `at` (screen x, y).
    pub fn row_at(&self, at: (u8, u8)) -> Option<usize> {
        let (x, y) = (at.0 as usize, at.1 as usize);
        if !(LEFT..BAR_RIGHT).contains(&x) || y + 1 < TOP {
            return None;
        }
        let i = (y + 1 - TOP) / ROW_H;
        (i < 4 && self.rows[i].1).then_some(i)
    }

    /// Over the game's picture (packed, `w` x `h`): the text area cleared and the slots in it.
    pub fn draw(&self, frame: &mut [u32], w: usize, h: usize, font: &Font) {
        if w < BAR_RIGHT || h < TOP + 4 * ROW_H {
            return;
        }
        frame[TEXT_TOP * w..h * w].fill(0);
        for (i, (words, there)) in self.rows.iter().enumerate() {
            let y = TOP + i * ROW_H;
            let colour = if i == self.cursor {
                for r in y - 1..y - 1 + ROW_H {
                    frame[r * w + LEFT..r * w + BAR_RIGHT].fill(BAR);
                }
                WHITE
            } else if *there {
                CYAN
            } else {
                GREY
            };
            font.text_on(frame, w, h, LEFT, y, words, colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> LoadMenu {
        LoadMenu::new([(false, None), (true, Some(6)), (false, None), (true, None)])
    }

    #[test]
    fn the_cursor_keeps_to_slots_with_saves() {
        let mut m = menu();
        assert_eq!(m.cursor, 1);
        assert_eq!(m.rows[1].0, "FILE 2  JUNKER HQ");
        assert_eq!(m.rows[3].0, "FILE 4");
        m.step(true);
        assert_eq!(m.cursor, 3);
        m.step(true);
        assert_eq!(m.cursor, 1);
        m.step(false);
        assert_eq!(m.cursor, 3);
        assert_eq!(m.choose(), Outcome::Load(3));
        // an empty slot can't be pointed at
        assert_eq!(m.row_at((40, (TOP + ROW_H * 2) as u8)), None);
        assert_eq!(m.row_at((40, (TOP + ROW_H) as u8)), Some(1));
        assert_eq!(m.row_at((250, (TOP + ROW_H) as u8)), None);
    }

    #[test]
    fn metal_gear_puts_it_differently_each_time() {
        assert_ne!(metal_gear_says(0), metal_gear_says(1));
        assert_eq!(metal_gear_says(METAL_GEAR_SAYS.len()), metal_gear_says(0));
    }

    #[test]
    fn it_draws_as_the_games_menu() {
        let m = menu();
        let font = Font::for_tests(6);
        let mut f = vec![0x0012_3456u32; 256 * 224];
        m.draw(&mut f, 256, 224, &font);
        assert_eq!(f[100 * 256 + 50], 0x0012_3456);
        // the chosen row on the bar, its words white
        assert_eq!(f[(TOP + ROW_H - 1) * 256 + 200], BAR);
        assert_eq!(f[(TOP + ROW_H) * 256 + LEFT], WHITE);
        assert_eq!(f[TOP * 256 + LEFT], GREY);
        assert_eq!(f[(TOP + 3 * ROW_H) * 256 + LEFT], CYAN);
    }
}
