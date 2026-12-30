//! Hints: what to do where you are, one step at a time, given in the game's own way: HINT in Metal Gear's menu, THINK
//! where he isn't (see `game::sub_d::hint_item`), or the hints button, from `hints.tsv` next to the disc image, or
//! else the one built into releases (build.rs; it isn't in the repository). Tab-separated, with columns headed `file` (the script file the hint belongs to: SPnn, as a number),
//! `metal` (the hint as Metal Gear tells Gillian) and `gillian` (as Gillian thinks it to himself); a file's hints in the
//! order they're needed. A single `hint` column does for both. Other columns are ignored.
//!
//! An optional `done` column says when a step has been done, from the script's own record of the story: the bits at
//! `$9C60`, counted from the top bit of its first byte. `606` is done once bit 606 is set; `716-719>=3` once bits 716 to
//! 719, read as a number (716 the top bit), reach 3; `=` and `!=` work the same way, and `&` joins conditions that must
//! all hold. A hint then always gives the first step not yet done, so asking again doesn't give away what comes later.
//! A step with no `done` in such a file counts as done once it's been given and the story has moved on since. A file
//! with no `done` at all gives its steps one after another, round again once they've all been given.
//!
//! Where you are is the script file in use, `$980C` (SP00 is file `$39`). Some files are only passed through, such as
//! the turbocycle's and the videophone's; with no hints of their own, the last place's stay up.

use crate::textlog::Font;
use std::collections::HashMap;

pub const FILE: &str = "hints.tsv";

/// What's used where there's no file: empty in a program built without (build.rs).
const BUILT_IN: &str = include_str!(concat!(env!("OUT_DIR"), "/hints.tsv"));

/// The hints for a game whose disc image is in `dir`: the file there, or else the built-in ones.
pub fn load(dir: &std::path::Path) -> Hints {
    std::fs::read_to_string(dir.join(FILE)).map_or_else(|_| Hints::parse(BUILT_IN), |t| Hints::parse(t.trim_start_matches('\u{feff}')))
}

/// Whether there are any to load.
pub fn there(dir: &std::path::Path) -> bool {
    !BUILT_IN.is_empty() || dir.join(FILE).exists()
}

/// One step, as each of them says it.
#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    pub metal: String,
    pub gillian: String,
    pub done: Vec<Cond>,
}

/// One condition of a `done`: the script bits `first..=last`, read as a number, against `value`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cond {
    first: u16,
    last: u16,
    op: Op,
    value: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Eq,
    Ne,
    AtLeast,
}

impl Cond {
    /// `606`, `716-719>=3`, `498-499=2`, `501!=0`
    fn parse(s: &str) -> Option<Cond> {
        let s = s.trim();
        let (bits, op, value) = if let Some((b, v)) = s.split_once(">=") {
            (b, Op::AtLeast, v.trim().parse().ok()?)
        } else if let Some((b, v)) = s.split_once("!=") {
            (b, Op::Ne, v.trim().parse().ok()?)
        } else if let Some((b, v)) = s.split_once('=') {
            (b, Op::Eq, v.trim().parse().ok()?)
        } else {
            (s, Op::Ne, 0)
        };
        let (first, last) = match bits.split_once('-') {
            Some((a, b)) => (a.trim().parse().ok()?, b.trim().parse().ok()?),
            None => {
                let b = bits.trim().parse().ok()?;
                (b, b)
            }
        };
        (first <= last && last - first < 32).then_some(Cond { first, last, op, value })
    }

    /// Whether it holds for the script bits `bits` (from `$9C60`).
    pub fn holds(&self, bits: &[u8]) -> bool {
        let v = (self.first..=self.last).fold(0u32, |v, b| {
            let byte = bits.get(b as usize / 8).copied().unwrap_or(0);
            v << 1 | (byte >> (7 - b % 8) & 1) as u32
        });
        match self.op {
            Op::Eq => v == self.value,
            Op::Ne => v != self.value,
            Op::AtLeast => v >= self.value,
        }
    }
}

/// Where the script's bits are in the sub CPU's memory, and how many bytes of them: up to `$9DBF`, where the game's
/// saves stop.
pub const BITS_AT: usize = 0x9C60;
pub const BITS_LEN: usize = 0x160;

#[derive(Default)]
pub struct Hints {
    by_file: HashMap<u16, Vec<Hint>>,
}

impl Hints {
    pub fn parse(text: &str) -> Hints {
        let mut lines = text.lines();
        let head: Vec<&str> = lines.next().unwrap_or("").split('\t').map(str::trim).collect();
        let col = |name: &str| head.iter().position(|h| h.eq_ignore_ascii_case(name));
        let Some(fc) = col("file") else { return Hints::default() };
        let (mc, gc) = (col("metal").or(col("hint")), col("gillian").or(col("hint")));
        let dc = col("done");
        if mc.is_none() && gc.is_none() {
            return Hints::default();
        }
        let mut by_file: HashMap<u16, Vec<Hint>> = HashMap::new();
        for line in lines {
            let cells: Vec<&str> = line.split('\t').collect();
            let cell = |c: Option<usize>| c.and_then(|c| cells.get(c)).map(|s| s.trim().to_string()).unwrap_or_default();
            let (metal, gillian) = (cell(mc), cell(gc));
            if metal.is_empty() && gillian.is_empty() {
                continue;
            }
            // a condition that can't be read is left out rather than leaving the step never done
            let done = cell(dc).split('&').filter(|c| !c.trim().is_empty()).filter_map(Cond::parse).collect();
            // either one does for both, when the other's missing
            let hint = Hint { metal: if metal.is_empty() { gillian.clone() } else { metal.clone() }, gillian: if gillian.is_empty() { metal } else { gillian }, done };
            let f = cell(Some(fc));
            let f = f.trim_start_matches(|c: char| c.eq_ignore_ascii_case(&'s') || c.eq_ignore_ascii_case(&'p'));
            if let Ok(f) = f.parse::<u16>() {
                by_file.entry(f).or_default().push(hint);
            }
        }
        Hints { by_file }
    }

    pub fn for_file(&self, sp: u16) -> Option<&[Hint]> {
        self.by_file.get(&sp).map(|v| &v[..])
    }

    /// Which of file `sp`'s steps to give (an index into `for_file`), with the script bits `bits` and `given(i)` saying
    /// whether step `i` has been given before; `asked` is how many times hints have been asked for in this file.
    pub fn next(&self, sp: u16, bits: &[u8], given: impl Fn(usize) -> bool, asked: usize) -> Option<usize> {
        let steps = self.for_file(sp)?;
        if steps.iter().all(|h| h.done.is_empty()) {
            return Some(asked % steps.len());
        }
        let done = |i: usize| {
            let h = &steps[i];
            if h.done.is_empty() { given(i) } else { h.done.iter().all(|c| c.holds(bits)) }
        };
        // all done: the last step, the way on
        Some((0..steps.len()).find(|&i| !done(i)).unwrap_or(steps.len() - 1))
    }

    pub fn is_empty(&self) -> bool {
        self.by_file.is_empty()
    }
}

/// The script file in use, SPnn, from the sub CPU's memory.
pub fn script_file(prg: &[u8]) -> Option<u16> {
    u16::from_be_bytes([prg[0x980C], prg[0x980D]]).checked_sub(0x39).filter(|&n| n <= 38)
}

/// `s` broken into lines no wider than `width` pixels, at spaces.
pub fn wrap(font: &Font, s: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    for word in s.split(' ') {
        let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if font.width(&candidate) > width && !line.is_empty() {
            out.push(std::mem::take(&mut line));
            line = word.to_string();
        } else {
            line = candidate;
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

const WHITE: u32 = 0x00FF_FFFF;
const YELLOW: u32 = 0x00FF_FF00;
/// The text area, and where the game puts a speaker's name and their words in it, a row every 9 pixels (as measured
/// from the game's own lines).
const TEXT_TOP: usize = 136;
const NAME_X: usize = 16;
const WORDS_X: usize = 24;
const NAME_Y: usize = 144;
const ROW_H: usize = 9;

/// Where the game spins its mark for "press to go on", and how many frames it takes to go round.
pub const SPIN_X: usize = 230;
pub const SPIN_Y: usize = 190;
pub const SPIN_W: usize = 14;
pub const SPIN_H: usize = 17;
pub const SPIN_FRAMES: usize = 44;

/// The game's spinning mark, learnt from the screen while the game itself waits for a press: a frame at a time, once a
/// whole turn of it has been seen in a row.
#[derive(Default)]
pub struct Spinner {
    frames: Vec<Vec<u32>>,
}

impl Spinner {
    /// One frame of the game's picture (`stride` wide), `waiting` if the game's waiting for a press.
    pub fn learn(&mut self, pixels: &[u32], stride: usize, h: usize, waiting: bool) {
        if self.frames.len() >= SPIN_FRAMES {
            return;
        }
        if !waiting || stride < SPIN_X + SPIN_W || h < SPIN_Y + SPIN_H {
            self.frames.clear();
            return;
        }
        let patch: Vec<u32> = (0..SPIN_H).flat_map(|y| pixels[(SPIN_Y + y) * stride + SPIN_X..][..SPIN_W].iter().copied()).collect();
        // start from a frame with the mark in it, so that a turn is all mark
        if self.frames.is_empty() && patch.iter().all(|&p| p & 0x00FF_FFFF == 0) {
            return;
        }
        self.frames.push(patch);
        // a turn with nothing in it wasn't the mark
        if self.frames.len() == SPIN_FRAMES && self.frames.iter().all(|f| f.iter().all(|&p| p & 0x00FF_FFFF == 0)) {
            self.frames.clear();
        }
    }

    /// The mark as it is at frame `t`, over `frame` (`w` x `h`), if it's been learnt.
    pub fn draw(&self, frame: &mut [u32], w: usize, h: usize, t: usize) {
        if self.frames.len() < SPIN_FRAMES || w < SPIN_X + SPIN_W || h < SPIN_Y + SPIN_H {
            return;
        }
        let f = &self.frames[t % SPIN_FRAMES];
        for y in 0..SPIN_H {
            frame[(SPIN_Y + y) * w + SPIN_X..][..SPIN_W].copy_from_slice(&f[y * SPIN_W..][..SPIN_W]);
        }
    }
}

/// Who gives a hint, as `game::sub_d` has it.
pub const METAL_GEAR: u8 = 1;
pub const GILLIAN: u8 = 2;

/// What Gillian says to Metal Gear when he wants a hint: one after another, so it doesn't repeat.
const ASKS: [&str; 5] = [
    "Metal, got any ideas?",
    "What do you think we should do next, Metal?",
    "I'm stuck, Metal. Any bright ideas?",
    "Metal... where do we go from here?",
    "Any suggestions, partner?",
];
/// How Gillian starts thinking it over, likewise.
const THINKS: [&str; 4] = ["Hmm... ", "Let me think... ", "Okay, think, Gillian... ", ""];

/// The exchange for a hint, a line at a time: Gillian asking Metal Gear and Metal Gear answering, or Gillian thinking it
/// over to himself (in brackets, as thoughts). `n` is how many have been asked for, to vary how it's put.
pub fn conversation(who: u8, n: usize, hint: Option<&Hint>) -> Vec<(&'static str, String)> {
    if who == METAL_GEAR {
        let answer = hint.map_or_else(|| "Sorry, Gillian. I'm drawing a blank here.".to_string(), |h| h.metal.clone());
        vec![("Gillian", ASKS[n % ASKS.len()].to_string()), ("Metal Gear", answer)]
    } else {
        let thought = hint.map_or_else(|| "Nothing comes to mind.".to_string(), |h| h.gillian.clone());
        vec![("Gillian", format!("({}{thought})", THINKS[n % THINKS.len()]))]
    }
}

/// The line drawn over the game's picture (packed, `w` x `h`) as the game draws dialogue: the text area cleared, the
/// speaker's name in yellow, and the first `shown` letters of their words in white beneath it, laid out as the whole
/// line will be so that nothing moves as it prints.
#[allow(clippy::too_many_arguments)]
pub fn draw_line(frame: &mut [u32], w: usize, h: usize, font: &Font, name: &str, words: &str, shown: usize) {
    if w < WORDS_X + 32 || h <= TEXT_TOP {
        return;
    }
    frame[TEXT_TOP * w..h * w].fill(0);
    font.text_on(frame, w, h, NAME_X, NAME_Y, name, YELLOW);
    let mut y = NAME_Y + ROW_H;
    let mut left = shown;
    for l in wrap(font, words, w - WORDS_X - 16) {
        if y + 8 > h || left == 0 {
            break;
        }
        let n = l.len().min(left);
        font.text_on(frame, w, h, WORDS_X, y, &l[..n], WHITE);
        // and the space the wrap took
        left = left.saturating_sub(n + 1);
        y += ROW_H;
    }
}

/// For how many frames the game slides a menu off the bottom of the screen, or back up onto it.
pub const SLIDE: usize = 5;

/// The text area as it is that many frames down, with the bar gone from the menu's chosen line.
pub fn slide(frame: &mut [u32], w: usize, h: usize, frames: usize) {
    const BAR: u32 = 0x3457FF;
    let Some(area) = frame.get_mut(TEXT_TOP * w..h * w) else { return };
    area.iter_mut().filter(|p| **p & 0xFFFFFF == BAR).for_each(|p| *p = 0);
    let down = (frames * 19 * w).min(area.len());
    area.copy_within(..area.len() - down, down);
    area[..down].fill(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_slides_down_without_its_bar() {
        let (w, h) = (8, 224);
        let mut f = vec![1; w * h];
        f[TEXT_TOP * w] = 0x3457FF;
        f[TEXT_TOP * w + 1] = 7;
        let mut two = f.clone();
        slide(&mut f, w, h, 0);
        assert_eq!(f[TEXT_TOP * w..][..3], [0, 7, 1]);
        slide(&mut two, w, h, 2);
        assert_eq!((two[TEXT_TOP * w - 1], two[TEXT_TOP * w + 1], two[(TEXT_TOP + 38) * w + 1]), (1, 0, 7));
        slide(&mut two, w, h, SLIDE);
        assert!(two[TEXT_TOP * w..].iter().all(|p| *p == 0));
        slide(&mut two[..9], w, h, 1);
    }

    #[test]
    fn hints_are_read_by_file_in_order() {
        let h = Hints::parse("note\tfile\tmetal\tgillian\nx\t6\tLet's go.\tI should go.\n\t7\tElsewhere.\t\n\tSP06\tSecond.\tAnd then.\n\tbad\tSkipped.\tx\n\t8\t \t \n");
        let six = h.for_file(6).unwrap();
        assert_eq!(six.len(), 2);
        assert_eq!((six[0].metal.as_str(), six[0].gillian.as_str()), ("Let's go.", "I should go."));
        // a missing voice takes the other's words
        assert_eq!(h.for_file(7).unwrap()[0].gillian, "Elsewhere.");
        assert!(h.for_file(8).is_none());
        assert!(Hints::parse("no header here\n6\tx").is_empty());
        // one hint column does for both
        let one = Hints::parse("file\thint\n6\tGo.\n");
        assert_eq!(one.for_file(6).unwrap()[0], Hint { metal: "Go.".into(), gillian: "Go.".into(), done: vec![] });
    }

    #[test]
    fn the_first_step_not_done_is_given() {
        let h = Hints::parse("file\thint\tdone\n6\tA\t3\n6\tB\t\n6\tC\t8-11>=2 & 12=0\n6\tD\t8-11>=5\n7\tX\t\n7\tY\t\n");
        let mut bits = vec![0u8; BITS_LEN];
        let nothing = |_: usize| false;
        // asking again doesn't move on: nothing's been done
        assert_eq!(h.next(6, &bits, nothing, 0), Some(0));
        assert_eq!(h.next(6, &bits, nothing, 5), Some(0));
        bits[0] = 0x10; // bit 3
        assert_eq!(h.next(6, &bits, nothing, 1), Some(1));
        // a step with no condition is done once given (and the story has moved on)
        assert_eq!(h.next(6, &bits, |i| i == 1, 2), Some(2));
        bits[1] = 0x20; // bits 8-11 = 2
        assert_eq!(h.next(6, &bits, |i| i == 1, 3), Some(3));
        bits[1] = 0x28; // and bit 12 set: C isn't done after all
        assert_eq!(h.next(6, &bits, |i| i == 1, 3), Some(2));
        bits[1] = 0x50; // 5, bit 12 clear: all done, the last stays
        assert_eq!(h.next(6, &bits, |i| i == 1, 4), Some(3));
        // a file with no conditions goes round
        assert_eq!(h.next(7, &bits, nothing, 3), Some(1));
        assert_eq!(h.next(9, &bits, nothing, 0), None);
        assert_eq!(Cond::parse("4-3"), None);
        assert_eq!(Cond::parse("x"), None);
    }

    #[test]
    fn the_script_file_comes_from_the_save_word() {
        let mut prg = vec![0u8; 0x10000];
        prg[0x980C..0x980E].copy_from_slice(&0x3Fu16.to_be_bytes());
        assert_eq!(script_file(&prg), Some(6));
        prg[0x980C..0x980E].copy_from_slice(&0x10u16.to_be_bytes());
        assert_eq!(script_file(&prg), None);
    }

    #[test]
    fn gillian_asks_metal_gear_or_thinks_it_over() {
        let h = Hint { metal: "Let's go, Gillian.".into(), gillian: "I should go.".into(), done: vec![] };
        let talk = conversation(METAL_GEAR, 0, Some(&h));
        assert_eq!(talk.len(), 2);
        assert_eq!(talk[0], ("Gillian", ASKS[0].to_string()));
        assert_eq!(talk[1], ("Metal Gear", "Let's go, Gillian.".to_string()));
        // asked again, put differently
        assert_ne!(conversation(METAL_GEAR, 1, Some(&h))[0], talk[0]);
        assert_eq!(conversation(GILLIAN, 0, Some(&h)), vec![("Gillian", "(Hmm... I should go.)".to_string())]);
        assert_eq!(conversation(GILLIAN, 3, None), vec![("Gillian", "(Nothing comes to mind.)".to_string())]);
        let font = Font::for_tests(6);
        let mut f = vec![0x0012_3456u32; 256 * 224];
        draw_line(&mut f, 256, 224, &font, "Metal Gear", "one two three", usize::MAX);
        // the picture above stays; the text area is cleared and written
        assert_eq!(f[100 * 256 + 50], 0x0012_3456);
        assert!(f[NAME_Y * 256 + NAME_X] == YELLOW);
        assert!(f[(NAME_Y + ROW_H) * 256 + WORDS_X] == WHITE);
        assert_eq!(f[220 * 256 + 250], 0);
        // printed a letter at a time
        let mut f = vec![0u32; 256 * 224];
        draw_line(&mut f, 256, 224, &font, "Metal Gear", "one two", 2);
        let lit = |f: &[u32], x: usize| (0..8).any(|r| f[(NAME_Y + ROW_H + r) * 256 + x] == WHITE);
        assert!(lit(&f, WORDS_X + 6) && !lit(&f, WORDS_X + 15));
    }

    #[test]
    fn the_mark_is_learnt_from_a_whole_turn_of_waiting() {
        let (w, h) = (256, 224);
        let mut s = Spinner::default();
        let lit = |t: usize| {
            let mut f = vec![0u32; w * h];
            f[(SPIN_Y + 1) * w + SPIN_X + 1] = 0x00FF_FFFF - t as u32;
            f
        };
        for t in 0..10 {
            s.learn(&lit(t), w, h, true);
        }
        // the wait ended before a turn was seen: start again
        s.learn(&lit(0), w, h, false);
        let mut out = vec![0u32; w * h];
        s.draw(&mut out, w, h, 0);
        assert!(out.iter().all(|&p| p == 0));
        for t in 0..SPIN_FRAMES + 5 {
            s.learn(&lit(t), w, h, true);
        }
        s.draw(&mut out, w, h, SPIN_FRAMES + 3);
        assert_eq!(out[(SPIN_Y + 1) * w + SPIN_X + 1], 0x00FF_FFFF - 3);
        // nothing there isn't the mark
        let mut s = Spinner::default();
        for _ in 0..SPIN_FRAMES {
            s.learn(&vec![0u32; w * h], w, h, true);
        }
        assert!(s.frames.is_empty());
    }

    #[test]
    fn long_hints_wrap_at_spaces() {
        let font = Font::for_tests(6);
        let lines = wrap(&font, "one two three four five", 60);
        assert_eq!(lines, vec!["one two", "three four", "five"]);
        assert!(lines.iter().all(|l| font.width(l) <= 60));
    }
}
