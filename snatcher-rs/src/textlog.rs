//! The dialogue log: what the game's text printer has shown, kept to read again, drawn in the game's own font.
//!
//! Dialogue is told apart from menus by how it's printed: a page of dialogue goes through the printer's start routine
//! ($13DD0), once per line, after the text area is cleared. Menus are drawn without it.

use crate::hw::{Machine, TextEvent};
use std::collections::VecDeque;

/// Kept this many pages; the oldest go first.
const MAX_PAGES: usize = 2000;

/// The canvas the viewer draws on.
pub const VIEW_W: usize = 256;
pub const VIEW_H: usize = 224;
pub const ROW_H: usize = 9;
const FIRST_ROW_Y: usize = 16;
/// Rows of text that fit between the title and the help line.
pub const VIEW_ROWS: usize = 20;
const LEFT: i32 = 4;

// the game's text colours, as they appear on screen: text, speakers, key words
const WHITE: u32 = 0x00FF_FFFF;
const YELLOW: u32 = 0x00FF_FF00;
const PINK: u32 = crate::hw::vdp_render::cram_rgb(0x086E, 0);
const GREY: u32 = 0x0088_8888;
/// lines that were spoken rather than printed, from the subtitles
const SPOKEN: u32 = 0x0080_C8FF;

/// The game's font: 96 glyphs of 8 bytes from code $20 (table at $14B7C), and their widths (table at $14EAC).
#[derive(Clone)]
pub struct Font {
    bitmaps: Vec<u8>,
    widths: Vec<u8>,
}

impl Font {
    pub fn from_machine(m: &Machine) -> Font {
        Font { bitmaps: m.prg_ram[0x14B7C..0x14B7C + 96 * 8].to_vec(), widths: m.prg_ram[0x14EAC..0x14EAC + 96].to_vec() }
    }

    fn glyph(&self, canvas: &mut [u32], x: i32, y: usize, code: u8, colour: u32) {
        self.glyph_on(canvas, VIEW_W, VIEW_H, x, y, code, colour);
    }

    fn glyph_on(&self, canvas: &mut [u32], bw: usize, bh: usize, x: i32, y: usize, code: u8, colour: u32) {
        if !(0x20..0x80).contains(&code) {
            return;
        }
        let g = &self.bitmaps[(code as usize - 0x20) * 8..][..8];
        for (row, bits) in g.iter().enumerate() {
            let py = y + row;
            if py >= bh {
                return;
            }
            for col in 0..8 {
                let px = x + col;
                if bits & (0x80 >> col) != 0 && (0..bw as i32).contains(&px) {
                    canvas[py * bw + px as usize] = colour;
                }
            }
        }
    }

    /// Text at (x, y) on any buffer, one pixel of shadow behind it left to the caller.
    pub fn text_on(&self, canvas: &mut [u32], bw: usize, bh: usize, mut x: usize, y: usize, s: &str, colour: u32) {
        for b in s.bytes() {
            self.glyph_on(canvas, bw, bh, x as i32, y, b, colour);
            x += self.widths[(b.wrapping_sub(0x20) as usize).min(95)] as usize;
        }
    }

    /// Text at (x, y) on any buffer, each glyph pixel drawn as a `scale` x `scale` block.
    #[allow(clippy::too_many_arguments)]
    pub fn text_scaled(&self, canvas: &mut [u32], bw: usize, bh: usize, mut x: usize, y: usize, s: &str, colour: u32, scale: usize) {
        if scale <= 1 {
            self.text_on(canvas, bw, bh, x, y, s, colour);
            return;
        }
        for b in s.bytes() {
            if (0x20..0x80).contains(&b) {
                let g = &self.bitmaps[(b as usize - 0x20) * 8..][..8];
                for (row, bits) in g.iter().enumerate() {
                    for col in 0..8 {
                        if bits & (0x80 >> col) == 0 {
                            continue;
                        }
                        for dy in 0..scale {
                            for dx in 0..scale {
                                let (px, py) = (x + col * scale + dx, y + row * scale + dy);
                                if px < bw && py < bh {
                                    canvas[py * bw + px] = colour;
                                }
                            }
                        }
                    }
                }
            }
            x += self.widths[(b.wrapping_sub(0x20) as usize).min(95)] as usize * scale;
        }
    }

    /// A character's 8 rows of pixels (leftmost the top bit) and how far it advances.
    pub fn bitmap(&self, c: char) -> Option<([u8; 8], usize)> {
        let i = (c as usize).checked_sub(0x20).filter(|&i| i < 96)?;
        Some((self.bitmaps[i * 8..i * 8 + 8].try_into().ok()?, self.widths[i] as usize))
    }

    /// Every character's 8 rows of pixels, from code $20 on.
    pub fn bitmaps(&self) -> &[u8] {
        &self.bitmaps
    }

    /// A blank font of fixed widths, for tests elsewhere.
    pub fn for_tests(width: u8) -> Font {
        Font { bitmaps: vec![0xFF; 96 * 8], widths: vec![width; 96] }
    }

    /// How wide `s` is drawn, in pixels.
    pub fn width(&self, s: &str) -> usize {
        s.bytes().map(|b| self.widths[(b.wrapping_sub(0x20) as usize).min(95)] as usize).sum()
    }

    fn text(&self, canvas: &mut [u32], mut x: i32, y: usize, s: &str, colour: u32) {
        for b in s.bytes() {
            self.glyph(canvas, x, y, b, colour);
            x += self.widths[(b.wrapping_sub(0x20) as usize).min(95)] as i32;
        }
    }
}

/// A word on a dark strip, near the top of a picture of `w` x `h` pixels.
fn draw_strip(frame: &mut [u32], w: usize, h: usize, font: &Font, left: usize, strip_w: usize, text: &str) {
    const TOP: usize = 6;
    const STRIP_H: usize = 12;
    let strip_w = strip_w.min(w.saturating_sub(left));
    for y in TOP..(TOP + STRIP_H).min(h) {
        let row = y * w + left;
        frame[row..row + strip_w].fill(0);
    }
    font.text_on(frame, w, h, left + 8, TOP + 2, text, WHITE);
}

/// A short notice, in the top right corner as Saved is.
pub fn draw_notice(frame: &mut [u32], w: usize, h: usize, font: &Font, text: &str) {
    const MARGIN: usize = 8;
    let strip_w = font.width(text) + 16;
    draw_strip(frame, w, h, font, w.saturating_sub(strip_w + MARGIN), strip_w, text);
}

/// PAUSED, across the middle.
pub fn draw_paused(frame: &mut [u32], w: usize, h: usize, font: &Font) {
    const STRIP_W: usize = 64;
    draw_strip(frame, w, h, font, w.saturating_sub(STRIP_W) / 2, STRIP_W, "PAUSED");
}

/// Saved, in the top right corner.
pub fn draw_saved(frame: &mut [u32], w: usize, h: usize, font: &Font) {
    const STRIP_W: usize = 52;
    const MARGIN: usize = 8;
    draw_strip(frame, w, h, font, w.saturating_sub(STRIP_W + MARGIN), STRIP_W, "Saved");
}

/// A dimmed copy of a picture of `w` x `h`, filling a `VIEW_W` x `VIEW_H` canvas, for a screen to be drawn over.
pub fn backdrop(canvas: &mut [u32], picture: &[u32], w: usize, h: usize, stride: usize) {
    for y in 0..VIEW_H {
        for x in 0..VIEW_W {
            canvas[y * VIEW_W + x] = if w > 0 && h > 0 {
                let p = picture[(y * h / VIEW_H) * stride + x * w / VIEW_W];
                (p >> 3) & 0x001F_1F1F
            } else {
                0
            };
        }
    }
}

/// One row of a page, with each glyph where the game put it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub y: u8,
    pub colour: u8,
    pub glyphs: Vec<(u8, u8)>,
}

impl Line {
    pub fn text(&self) -> String {
        self.glyphs.iter().map(|g| g.0 as char).collect()
    }
}

#[derive(Default)]
pub struct TextLog {
    pages: VecDeque<Vec<Line>>,
    /// the page the printer is on, if it's a page of dialogue
    current: Option<Vec<Line>>,
    /// how many pages have ever been added
    added: usize,
    pub font: Option<Font>,
}

impl TextLog {
    pub fn feed(&mut self, e: TextEvent) {
        match e {
            TextEvent::Clear => self.finish_page(),
            TextEvent::Start(_) => {
                if self.current.is_none() {
                    self.current = Some(Vec::new());
                }
            }
            TextEvent::Glyph { code, x, y, colour } => {
                if let Some(page) = self.current.as_mut() {
                    match page.iter_mut().find(|l| l.y == y) {
                        Some(l) => l.glyphs.push((code, x)),
                        None => page.push(Line { y, colour, glyphs: vec![(code, x)] }),
                    }
                }
            }
        }
    }

    fn finish_page(&mut self) {
        if let Some(mut page) = self.current.take() {
            page.sort_by_key(|l| l.y);
            // the same page again straight after itself (asking twice) reads no better for being there twice
            if !page.is_empty() && self.pages.back() != Some(&page) {
                self.add(page);
            }
        }
    }

    /// A line that was spoken, from the subtitles, as a page of its own, set out as the game sets out its own pages' text
    /// (from x 24) in a colour of its own.
    pub fn add_spoken(&mut self, text: &str) {
        let Some(font) = &self.font else { return };
        let place = |s: &str, x0: usize| {
            let mut x = x0;
            s.bytes()
                .map(|b| {
                    let at = x.min(255) as u8;
                    x += font.widths[(b.wrapping_sub(0x20) as usize).min(95)] as usize;
                    (b, at)
                })
                .collect::<Vec<_>>()
        };
        let mut page = Vec::new();
        let mut y = 0u8;
        let width = VIEW_W - 24 - 2 * LEFT as usize;
        let mut row = String::new();
        let mut rows = Vec::new();
        for word in text.split_whitespace() {
            let next = if row.is_empty() { word.to_string() } else { format!("{} {}", row, word) };
            if font.width(&next) > width && !row.is_empty() {
                rows.push(std::mem::replace(&mut row, word.to_string()));
            } else {
                row = next;
            }
        }
        if !row.is_empty() {
            rows.push(row);
        }
        for r in rows {
            page.push(Line { y, colour: 5, glyphs: place(&r, 24) });
            y = y.saturating_add(9);
        }
        if page.is_empty() {
            return;
        }
        self.add(page);
    }

    fn add(&mut self, page: Vec<Line>) {
        self.pages.push_back(page);
        self.added += 1;
        if self.pages.len() > MAX_PAGES {
            self.pages.pop_front();
        }
    }

    pub fn added(&self) -> usize {
        self.added
    }

    /// The newest `n` pages, or as many as are kept, oldest first.
    pub fn last_pages(&self, n: usize) -> impl Iterator<Item = &[Line]> {
        self.pages.iter().skip(self.pages.len().saturating_sub(n)).map(|p| &p[..])
    }

    /// The page being printed.
    pub fn current_page(&self) -> Option<&[Line]> {
        self.current.as_deref()
    }

    /// Everything to show, oldest first: each page's rows, then an empty row. `None` is an empty row.
    pub fn rows(&self) -> Vec<Option<&Line>> {
        let mut rows = Vec::new();
        let current = self.current.iter().filter(|p| !p.is_empty());
        for page in self.pages.iter().chain(current) {
            if !rows.is_empty() {
                rows.push(None);
            }
            let mut lines: Vec<&Line> = page.iter().collect();
            lines.sort_by_key(|l| l.y);
            rows.extend(lines.into_iter().map(Some));
        }
        rows
    }

    /// Draws the log over a dimmed copy of the game's picture. `scroll` is the row at the top of the view; `touch`, that
    /// it's being read on a touchscreen.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, canvas: &mut [u32], picture: &[u32], w: usize, h: usize, stride: usize, scroll: usize, touch: bool) {
        backdrop(canvas, picture, w, h, stride);
        let Some(font) = &self.font else { return };
        font.text(canvas, LEFT, 2, "DIALOGUE LOG", GREY);
        let rows = self.rows();
        if rows.is_empty() {
            font.text(canvas, LEFT, FIRST_ROW_Y, "Nothing has been said yet.", WHITE);
        }
        for (i, row) in rows.iter().skip(scroll).take(VIEW_ROWS).enumerate() {
            if let Some(line) = row {
                let colour = match line.colour {
                    2 => YELLOW,
                    3 => PINK,
                    5 => SPOKEN,
                    _ => WHITE,
                };
                for &(code, x) in &line.glyphs {
                    font.glyph(canvas, x as i32 + LEFT, FIRST_ROW_Y + i * ROW_H, code, colour);
                }
            }
        }
        font.text(canvas, LEFT, VIEW_H - 10, if touch { "Drag: scroll  Two fingers: close" } else { "Up/Down: scroll  Left/Right: page" }, GREY);
    }

    /// The row to start from so that the end of the log is showing.
    pub fn bottom(&self) -> usize {
        self.rows().len().saturating_sub(VIEW_ROWS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(log: &mut TextLog, speaker: &str, lines: &[&str]) {
        log.feed(TextEvent::Clear);
        let mut y = 0;
        let mut put = |log: &mut TextLog, s: &str, colour: u8| {
            log.feed(TextEvent::Start(0x9750));
            for (i, c) in s.bytes().enumerate() {
                log.feed(TextEvent::Glyph { code: c, x: i as u8 * 8, y, colour });
            }
            y += 9;
        };
        put(log, speaker, 2);
        for l in lines {
            put(log, l, 1);
        }
    }

    fn menu(log: &mut TextLog, items: &[&str]) {
        log.feed(TextEvent::Clear);
        for (n, s) in items.iter().enumerate() {
            for (i, c) in s.bytes().enumerate() {
                log.feed(TextEvent::Glyph { code: c, x: i as u8 * 8, y: n as u8 * 9, colour: 4 });
            }
        }
    }

    fn texts(log: &TextLog) -> Vec<String> {
        log.rows().iter().map(|r| r.map(|l| l.text()).unwrap_or_default()).collect()
    }

    #[test]
    fn dialogue_is_kept_and_menus_are_not() {
        let mut log = TextLog::default();
        menu(&mut log, &["ENTER TURBOCYCLE", "LOOK"]);
        say(&mut log, "Metal Gear", &["We've arrived at the abandoned", "factory."]);
        menu(&mut log, &["EXIT TURBOCYCLE"]);
        say(&mut log, "Gillian", &["...you really going in there?"]);
        assert_eq!(texts(&log), ["Metal Gear", "We've arrived at the abandoned", "factory.", "", "Gillian", "...you really going in there?"]);
        assert_eq!(log.rows()[0].unwrap().colour, 2);
        assert_eq!(log.rows()[1].unwrap().colour, 1);
    }

    #[test]
    fn spoken_lines_go_in_as_pages_of_their_own() {
        let mut log = TextLog { font: Some(Font { bitmaps: vec![0; 96 * 8], widths: vec![6; 96] }), ..Default::default() };
        say(&mut log, "A", &["Printed."]);
        log.feed(TextEvent::Clear);
        log.add_spoken("Spoken out loud.");
        log.add_spoken("Another.");
        assert_eq!(texts(&log), ["A", "Printed.", "", "Spoken out loud.", "", "Another."]);
        let rows = log.rows();
        assert_eq!((rows[3].unwrap().colour, rows[3].unwrap().glyphs[0].1), (5, 24));
        // long lines wrap within the view
        log.add_spoken(&"word ".repeat(40));
        assert!(log.rows().len() > 9);
    }

    #[test]
    fn a_page_being_typed_shows_as_far_as_it_has_got() {
        let mut log = TextLog::default();
        log.feed(TextEvent::Clear);
        log.feed(TextEvent::Start(0));
        log.feed(TextEvent::Glyph { code: b'H', x: 0, y: 9, colour: 1 });
        log.feed(TextEvent::Glyph { code: b'i', x: 8, y: 9, colour: 1 });
        assert_eq!(texts(&log), ["Hi"]);
    }

    #[test]
    fn saying_the_same_page_twice_in_a_row_is_kept_once() {
        let mut log = TextLog::default();
        say(&mut log, "Chief", &["Well."]);
        menu(&mut log, &["ASK"]);
        say(&mut log, "Chief", &["Well."]);
        menu(&mut log, &["ASK"]);
        say(&mut log, "Mika", &["Hello."]);
        say(&mut log, "Chief", &["Well."]);
        menu(&mut log, &["ASK"]);
        assert_eq!(texts(&log), ["Chief", "Well.", "", "Mika", "Hello.", "", "Chief", "Well."]);
    }

    #[test]
    fn the_oldest_pages_go_first() {
        let mut log = TextLog::default();
        for i in 0..MAX_PAGES + 10 {
            say(&mut log, "A", &[&format!("{}", i)]);
        }
        log.feed(TextEvent::Clear);
        assert_eq!(log.pages.len(), MAX_PAGES);
        assert_eq!(log.pages[0][1].text(), "10");
    }

    #[test]
    fn bottom_shows_the_end() {
        let mut log = TextLog::default();
        assert_eq!(log.bottom(), 0);
        for i in 0..40 {
            say(&mut log, "A", &[&format!("{}", i)]);
        }
        log.feed(TextEvent::Clear);
        assert_eq!(log.bottom(), log.rows().len() - VIEW_ROWS);
    }
}
