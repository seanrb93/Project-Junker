//! Subtitles for the voice clips, from a transcript: `subtitles.tsv` next to the disc image, or else the one built into
//! releases (build.rs; it isn't in the repository). The disc has no text for most of its speech, so this isn't the game's.
//!
//! The transcript is tab-separated with a header row: the clip number first, its length in seconds second, and the
//! line itself in the last column. Clip numbers are the entries of the voice table PCMLT_01.BIN.
//!
//! A spoken clip is started by $154F8, which writes its number to $7F84C and sets bit 0 of $1511E; once the stream is
//! running ($15674) bit 0 is cleared and bit 1 set. Bit 1 stays set after the clip ends, so the subtitle is shown for
//! the clip's length from the transcript, and goes when another clip is started or the stream is stopped.
//!
//! Speech in the CD audio tracks (the intro and other scenes) is timed by the drive model's play position: each line has
//! its track number, and its start and end in seconds from the start of the track.
//!
//! Both kinds can be in the one file, with columns headed `source` (voice or cd), `number` (clip or track), `from`, `to`
//! (seconds: 0 and the clip's length for a voice clip) and `text`. The older separate files still work: `subtitles.tsv`
//! with clip and seconds first, and `subtitles_cd.tsv` with track, start and end first.
//!
//! The line goes in the lower part of the screen where the game prints its own text. It's only drawn where that part is
//! empty, or empty apart from a portrait on one side: when the game has text or a menu there, the subtitle stays away.

use crate::textlog::Font;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The files' names, in the folder of the disc image.
pub const FILE_NAME: &str = "subtitles.tsv";
pub const CD_FILE_NAME: &str = "subtitles_cd.tsv";

/// What's used where there's no file: empty in a program built without (build.rs).
pub const BUILT_IN: &str = include_str!(concat!(env!("OUT_DIR"), "/subtitles.tsv"));

/// One clip's line.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub seconds: f32,
    pub text: String,
}

/// A line being spoken now: its text, how far through it is (0 to 1), and what tells it apart from any other time a line
/// is spoken, so the dialogue log takes it once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spoken<'a> {
    pub text: &'a str,
    pub progress: f32,
    pub key: (u8, u32, u64),
}

#[derive(Default, Clone, Debug)]
pub struct Transcript {
    lines: HashMap<u16, Line>,
}

/// Which column holds the line: the one headed `text`, else the last. Spreadsheets can add empty columns after it.
fn text_column(header: Option<&str>) -> Option<usize> {
    header?.split('\t').position(|c| c.trim().eq_ignore_ascii_case("text"))
}

/// The one file for both kinds of line: columns headed `source` (voice or cd), `number` (the clip, or the CD track),
/// `from` and `to` (seconds: 0 and the clip's length for a voice clip, or the time into the CD track) and `text`; and for
/// CD lines, if it's there, `words`. Gives the rows of the given source as (number, from, to, text, words).
fn combined<'a>(s: &'a str, source: &str) -> Option<Vec<(u32, f32, f32, &'a str, &'a str)>> {
    let head: Vec<String> = s.lines().next()?.split('\t').map(|c| c.trim().to_ascii_lowercase()).collect();
    let col = |name: &str| head.iter().position(|c| c == name);
    let (src, num, from, to, text) = (col("source")?, col("number")?, col("from")?, col("to")?, col("text")?);
    let words = col("words").unwrap_or(usize::MAX);
    let mut rows = Vec::new();
    for row in s.lines().skip(1) {
        let c: Vec<&str> = row.split('\t').collect();
        let get = |i: usize| c.get(i).map_or("", |v| v.trim());
        if !get(src).eq_ignore_ascii_case(source) {
            continue;
        }
        let (Ok(n), Ok(t)) = (get(num).parse::<u32>(), get(to).parse::<f32>()) else { continue };
        let f = get(from).parse::<f32>().unwrap_or(0.0);
        rows.push((n, f, t, c.get(text).copied().unwrap_or(""), get(words)));
    }
    Some(rows)
}

impl Transcript {
    pub fn parse(s: &str) -> Transcript {
        let mut lines = HashMap::new();
        if let Some(rows) = combined(s, "voice") {
            for (n, from, to, text, _) in rows {
                let text = clean(text);
                if let (Ok(clip), false, true) = (u16::try_from(n), text.is_empty(), to > from) {
                    lines.insert(clip, Line { seconds: to - from, text });
                }
            }
            return Transcript { lines };
        }
        let at = text_column(s.lines().next());
        for row in s.lines().skip(1) {
            let cols: Vec<&str> = row.split('\t').collect();
            if cols.len() < 3 {
                continue;
            }
            let (Ok(clip), Ok(seconds)) = (cols[0].trim().parse::<u16>(), cols[1].trim().parse::<f32>()) else {
                continue;
            };
            let text = clean(cols.get(at.unwrap_or(cols.len() - 1)).copied().unwrap_or(""));
            if !text.is_empty() && seconds > 0.0 {
                lines.insert(clip, Line { seconds, text });
            }
        }
        Transcript { lines }
    }

    pub fn get(&self, clip: u16) -> Option<&Line> {
        self.lines.get(&clip)
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// One line of a CD track.
#[derive(Clone, Debug, PartialEq)]
struct CdLine {
    start: f32,
    end: f32,
    text: String,
    /// when each word is said, in seconds from `start`; empty if that's not known
    words: Vec<f32>,
}

impl CdLine {
    /// How much of the text has been said at `pos`, 0 to 1: by the words' own times, else evenly. Pages of a long line
    /// turn by this.
    fn said(&self, pos: f32) -> f32 {
        let at = pos - self.start;
        if self.words.is_empty() {
            return (at / (self.end - self.start)).clamp(0.0, 1.0);
        }
        let now = self.words.iter().rposition(|&t| t <= at).unwrap_or(0);
        // each word with the space after it, as `page` counts them; the half is to be surely within the word
        let letters = |n: usize| self.text.split(' ').take(n).map(|w| w.len() + 1).sum::<usize>() as f32;
        (letters(now) + 0.5) / letters(self.words.len())
    }
}

/// Lines for the CD audio tracks, by track, each with its start and end in seconds.
#[derive(Default, Clone, Debug)]
pub struct CdTranscript {
    tracks: HashMap<u8, Vec<CdLine>>,
}

impl CdTranscript {
    pub fn parse(s: &str) -> CdTranscript {
        let mut tracks: HashMap<u8, Vec<CdLine>> = HashMap::new();
        let at = text_column(s.lines().next());
        let rows: Vec<(u32, f32, f32, &str, &str)> = match combined(s, "cd") {
            Some(r) => r,
            None => s
                .lines()
                .skip(1)
                .filter_map(|row| {
                    let cols: Vec<&str> = row.split('\t').collect();
                    if cols.len() < 4 {
                        return None;
                    }
                    let (Ok(track), Ok(start), Ok(end)) = (cols[0].trim().parse::<u32>(), cols[1].trim().parse::<f32>(), cols[2].trim().parse::<f32>()) else {
                        return None;
                    };
                    Some((track, start, end, cols.get(at.unwrap_or(cols.len() - 1)).copied().unwrap_or(""), ""))
                })
                .collect(),
        };
        for (track, start, end, text, words) in rows {
            let text = clean(text);
            // a line whose words have been changed since goes back to an even pace
            // none so late that the last page couldn't be read
            let latest = (end - start - LAST_PAGE).max(0.0);
            let words: Vec<f32> = words.split(' ').map_while(|t| t.parse::<f32>().ok()).map(|t| t.min(latest)).collect();
            let words = if words.len() == text.split(' ').count() { words } else { Vec::new() };
            if let (Ok(track), false, true) = (u8::try_from(track), text.is_empty(), end > start) {
                tracks.entry(track).or_default().push(CdLine { start, end, text, words });
            }
        }
        for v in tracks.values_mut() {
            v.sort_by(|a, b| a.start.total_cmp(&b.start));
        }
        CdTranscript { tracks }
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    /// The line at `pos` seconds into `track`.
    pub fn at(&self, track: u8, pos: f32) -> Option<Spoken<'_>> {
        let lines = self.tracks.get(&track)?;
        let linger = LINGER_FRAMES as f32 / 60.0;
        let (i, l) = lines.iter().enumerate().rev().find(|(_, l)| l.start <= pos && pos < l.end + linger)?;
        Some(Spoken {
            text: &l.text,
            progress: l.said(pos),
            key: (1, track as u32, i as u64),
        })
    }
}

/// The CD audio track playing and how far into it, in seconds; nothing while the drive isn't playing.
pub fn cd_position(cd: &crate::hw::cd::Cd) -> Option<(u8, f32)> {
    (cd.mode == crate::hw::cd::DriveMode::Playing).then(|| (cd.track_no, cd.play_lba.saturating_sub(cd.track_start) as f32 / 75.0))
}

/// A transcript as read from its file.
pub trait Load: Sized {
    fn load(s: &str) -> Option<Self>;
}
impl Load for Transcript {
    fn load(s: &str) -> Option<Self> {
        Some(Transcript::parse(s)).filter(|t| !t.is_empty())
    }
}
impl Load for CdTranscript {
    fn load(s: &str) -> Option<Self> {
        Some(CdTranscript::parse(s)).filter(|t| !t.is_empty())
    }
}

/// The game's font has the printable ASCII characters only.
fn clean(s: &str) -> String {
    let s = s.trim().replace('\u{2026}', "...").replace(['\u{2018}', '\u{2019}'], "'").replace(['\u{201C}', '\u{201D}'], "\"");
    let s: String = s.chars().map(|c| if (' '..='~').contains(&c) { c } else { ' ' }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The transcript file, read again whenever it changes, so edits show without restarting; the built-in one while there's
/// no file.
pub struct TranscriptFile<T = Transcript> {
    path: PathBuf,
    /// the file's, or that there was none, when it was last read
    stamp: Option<Option<SystemTime>>,
    pub transcript: Option<T>,
}

impl<T: Load> TranscriptFile<T> {
    pub fn new(path: &Path) -> TranscriptFile<T> {
        let mut f = TranscriptFile { path: path.to_path_buf(), stamp: None, transcript: None };
        f.refresh();
        f
    }

    pub fn refresh(&mut self) {
        let stamp = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        if self.stamp == Some(stamp) {
            return;
        }
        self.stamp = Some(stamp);
        self.transcript = if stamp.is_some() { std::fs::read_to_string(&self.path).ok().and_then(|s| T::load(s.trim_start_matches('\u{feff}'))) } else { T::load(BUILT_IN) };
    }
}

/// Follows the sound driver: which clip is playing and for how many frames.
#[derive(Default, Clone, Debug)]
pub struct Tracker {
    queued: bool,
    now: Option<(u16, u32)>,
    /// counts the clips started, to tell one playing of a clip from the next
    started: u64,
}

/// The last page of a line shows for at least this long, in seconds, if the line does.
const LAST_PAGE: f32 = 0.5;
/// Shown this much longer than the clip, to finish reading.
const LINGER_FRAMES: u32 = 20;

impl Tracker {
    /// Once a frame, with the sub CPU's memory.
    pub fn observe(&mut self, prg: &[u8]) {
        let driver = prg[0x1511E];
        if let Some((_, f)) = &mut self.now {
            *f += 1;
        }
        if driver & 1 != 0 {
            // a clip is being started: whatever was playing has been cut off
            self.queued = true;
            self.now = None;
        } else if driver & 2 != 0 {
            if self.queued {
                self.queued = false;
                self.now = Some((u16::from_be_bytes([prg[0x7F84C], prg[0x7F84D]]), 0));
                self.started += 1;
            }
        } else {
            self.queued = false;
            self.now = None;
        }
    }

    /// The line to show.
    pub fn current<'a>(&self, t: &'a Transcript) -> Option<Spoken<'a>> {
        let (clip, f) = self.now?;
        let line = t.get(clip)?;
        let frames = (line.seconds * 60.0).max(1.0);
        if f as f32 >= frames + LINGER_FRAMES as f32 {
            return None;
        }
        Some(Spoken { text: &line.text, progress: (f as f32 / frames).min(1.0), key: (0, clip as u32, self.started) })
    }
}

const BAND_TOP: usize = 140;
/// The text area ends here.
const BAND_BOTTOM: usize = 213;
const FIRST_Y: usize = 150;
const ROW_H: usize = 10;
const MAX_ROWS: usize = 4;
/// How far portraits are lifted into the black gap under the main picture, to leave two rows beneath them.
const LIFT: usize = 12;

/// Where the line goes: from `left` to `right`, `rows` rows from `top`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    left: usize,
    right: usize,
    top: usize,
    rows: usize,
}
const MIN_WIDTH: usize = 96;
const WHITE: u32 = 0x00FF_FFFF;

/// A column this full of picture belongs to a portrait; text never fills one like that.
const PORTRAIT_FILL: usize = 40;
/// Columns this close to a portrait's are its edge, however little they hold.
const PORTRAIT_EDGE: usize = 3;
/// Portraits are 64 columns wide: a narrower run of full columns is something else, such as the first letters of a long
/// menu with the cursor's bar across them.
const PORTRAIT_MIN_WIDTH: usize = 24;

fn lit(p: u32) -> bool {
    p & 0x00FF_FFFF != 0
}

/// Lit pixels per column of the text area.
fn fills(pixels: &[u32], w: usize, h: usize, stride: usize) -> Vec<usize> {
    let mut fill = vec![0usize; w];
    for y in BAND_TOP..BAND_BOTTOM.min(h) {
        for (x, p) in pixels[y * stride..y * stride + w].iter().enumerate() {
            if lit(*p) {
                fill[x] += 1;
            }
        }
    }
    fill
}

/// The portraits in the text area, as runs of columns, their faint edges included.
fn portraits(fill: &[usize]) -> Vec<(usize, usize)> {
    let w = fill.len();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for x in 0..w {
        let near = (x.saturating_sub(PORTRAIT_EDGE)..(x + PORTRAIT_EDGE + 1).min(w)).any(|i| fill[i] >= PORTRAIT_FILL);
        if near && fill[x] != 0 {
            match runs.last_mut() {
                Some(r) if r.1 + 1 == x => r.1 = x,
                _ => runs.push((x, x)),
            }
        }
    }
    runs.retain(|&(a, b)| b + 1 - a >= PORTRAIT_MIN_WIDTH);
    runs
}

/// How far the main picture is raised into the black border above it, to keep a gap over the lifted portraits.
const RAISE: usize = 4;

/// Moves the main picture (everything above the text area) up into the black border at the top, on the picture being
/// shown. Only when that border and the gap under the picture are both black, so nothing is cut off or torn. Gives how
/// far it moved.
pub fn raise_picture(frame: &mut [u32], w: usize, h: usize) -> usize {
    let end = BAND_TOP.min(h);
    let black = |rows: std::ops::Range<usize>| rows.into_iter().all(|y| frame[y * w..(y + 1) * w].iter().all(|&p| !lit(p)));
    if end < RAISE + 4 || !black(0..RAISE) || !black(end - RAISE..end) {
        return 0;
    }
    frame.copy_within(RAISE * w..end * w, 0);
    frame[(end - RAISE) * w..end * w].fill(0);
    RAISE
}

/// Moves each portrait up into the black rows above it, on the picture being shown (packed, `w` x `h`). Only where those
/// rows are black, so the game's own picture is never covered. The game's memory isn't touched.
pub fn lift_portraits(frame: &mut [u32], w: usize, h: usize) {
    let fill = fills(frame, w, h, w);
    for (a, b) in portraits(&fill) {
        let rows: Vec<usize> = (BAND_TOP..h).filter(|&y| frame[y * w + a..=y * w + b].iter().any(|&p| lit(p))).collect();
        let (Some(&top), Some(&bottom)) = (rows.first(), rows.last()) else { continue };
        if top < BAND_TOP + 2 {
            continue;
        }
        // the rows it moves into, and the one above them, must be empty
        let clear = (top - LIFT - 1..top).all(|y| frame[y * w + a..=y * w + b].iter().all(|&p| !lit(p)));
        if !clear {
            continue;
        }
        for y in top..=bottom {
            frame.copy_within(y * w + a..=y * w + b, (y - LIFT) * w + a);
        }
        for y in (bottom + 1 - LIFT).max(top)..=bottom {
            frame[y * w + a..=y * w + b].fill(0);
        }
    }
}

/// The widest free stretch of the text area, left to right, or nothing when the game is using it. Portraits (solid
/// blocks of picture) are stepped round; anything else there, such as the game's text or a menu, keeps the subtitle out.
fn free_area(pixels: &[u32], w: usize, h: usize, stride: usize) -> Option<Area> {
    let fill = fills(pixels, w, h, stride);
    let mut covered = vec![false; w];
    for (a, b) in portraits(&fill) {
        covered[a..=b].fill(true);
    }
    if (0..w).any(|x| fill[x] != 0 && !covered[x]) {
        return None;
    }
    // the widest run of empty columns, kept away from the screen's edges and the portraits
    let (mut best, mut start) = ((0, 0), None);
    for x in 0..=w {
        let empty = x < w && fill[x] == 0;
        match (empty, start) {
            (true, None) => start = Some(x),
            (false, Some(s)) => {
                if x - s > best.1 - best.0 {
                    best = (s, x);
                }
                start = None;
            }
            _ => {}
        }
    }
    let left = if best.0 == 0 { 16 } else { best.0 + 8 };
    let right = if best.1 == w { w.saturating_sub(16) } else { best.1.saturating_sub(8) };
    if right > left + MIN_WIDTH {
        return Some(Area { left, right, top: FIRST_Y, rows: MAX_ROWS });
    }
    // too narrow between portraits: full-width rows under them, as many as the empty space below takes
    let lowest = (BAND_TOP..h).rev().find(|&y| pixels[y * stride..y * stride + w].iter().any(|&p| lit(p)))?;
    // two pixels clear of what's above; the last row needs only the 8 of a glyph, not the full 10
    let top = lowest + 3;
    let rows = (h.saturating_sub(top) + ROW_H - 8) / ROW_H;
    (rows > 0).then_some(Area { left: 16, right: w.saturating_sub(16), top, rows: rows.min(MAX_ROWS) })
}

/// The text broken into rows no wider than `width`, at `scale`.
fn wrap(font: &Font, text: &str, width: usize, scale: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let mut row = String::new();
    for word in text.split(' ') {
        let try_row = if row.is_empty() { word.to_string() } else { format!("{} {}", row, word) };
        if font.width(&try_row) * scale <= width || row.is_empty() {
            row = try_row;
        } else {
            rows.push(std::mem::take(&mut row));
            row = word.to_string();
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows
}

/// The page of rows for this point in the clip, each page given time by its share of the letters.
fn page(rows: &[String], per_page: usize, progress: f32) -> &[String] {
    let pages: Vec<&[String]> = rows.chunks(per_page.max(1)).collect();
    let total: usize = rows.iter().map(|r| r.len() + 1).sum();
    let mut used = 0;
    for p in &pages {
        used += p.iter().map(|r| r.len() + 1).sum::<usize>();
        if progress * (total as f32) < used as f32 {
            return p;
        }
    }
    pages.last().copied().unwrap_or(&[])
}

/// How subtitles look: the size of the letters (1 or 2), and a dark box behind them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub scale: usize,
    pub boxed: bool,
}

impl Default for Style {
    fn default() -> Style {
        Style { scale: 1, boxed: false }
    }
}

/// Writes the line's current page into `a`.
fn put(frame: &mut [u32], w: usize, h: usize, font: &Font, line: &Spoken, style: &Style, a: Area) {
    let scale = style.scale.max(1);
    let row_h = ROW_H * scale;
    // the area's rows were counted at the normal size
    let room = a.rows * ROW_H;
    let per_page = ((room + row_h - 8 * scale) / row_h).max(1);
    let rows = wrap(font, line.text, a.right - a.left, scale);
    let shown = page(&rows, per_page, line.progress);
    if style.boxed {
        let wide = shown.iter().map(|r| font.width(r) * scale).max().unwrap_or(0);
        let (x0, x1) = (a.left.saturating_sub(3), (a.left + wide + 3).min(w));
        let (y0, y1) = (a.top.saturating_sub(2), (a.top + (shown.len() - 1) * row_h + 8 * scale + 2).min(h));
        for y in y0..y1 {
            frame[y * w + x0..y * w + x1].fill(0);
        }
    }
    for (i, row) in shown.iter().enumerate() {
        font.text_scaled(frame, w, h, a.left, a.top + i * row_h, row, WHITE, scale);
    }
}

/// Draws the line on the picture being shown (packed, `w` x `h`) where it's free. Call `lift_portraits` first.
pub fn draw(frame: &mut [u32], w: usize, h: usize, font: &Font, line: &Spoken, style: &Style) -> bool {
    let Some(a) = free_area(frame, w, h, w) else {
        return false;
    };
    put(frame, w, h, font, line, style, a);
    true
}

/// For the CD tracks' speech, where the game puts up no text of its own: the free part of the text area if there is
/// one, else the rows below the picture, else one row on a black strip along the bottom.
pub fn draw_anywhere(frame: &mut [u32], w: usize, h: usize, font: &Font, line: &Spoken, style: &Style) -> bool {
    if draw(frame, w, h, font, line, style) {
        return true;
    }
    let scale = style.scale.max(1);
    let lowest = (0..h).rev().find(|&y| frame[y * w..(y + 1) * w].iter().any(|&p| lit(p))).unwrap_or(0);
    let top = lowest + 3;
    let rows = (h.saturating_sub(top) + ROW_H - 8) / ROW_H;
    let a = if top + 8 * scale <= h && rows > 0 {
        Area { left: 16, right: w.saturating_sub(16), top, rows: rows.min(MAX_ROWS) }
    } else {
        let top = h.saturating_sub(8 * scale + 2);
        frame[top.saturating_sub(1) * w..].fill(0);
        Area { left: 16, right: w.saturating_sub(16), top, rows: 1 }
    };
    put(frame, w, h, font, line, style, a);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prg() -> Vec<u8> {
        vec![0; 0x80000]
    }

    #[test]
    fn transcript_reads_clip_seconds_and_last_column() {
        let t = Transcript::parse("clip\tseconds\tx\ttext\r\n608\t4.2\t-0.1\tLine one \u{2026}\r\nbad\t1\t\tno\r\n609\t1.4\t\t\r\n");
        assert_eq!(t.len(), 1);
        assert_eq!(t.get(608), Some(&Line { seconds: 4.2, text: "Line one ...".into() }));
        assert_eq!(t.get(609), None);
    }

    #[test]
    fn cd_lines_by_track_and_time() {
        let t = CdTranscript::parse("track\tstart\tend\tx\ttext\n4\t10\t12\t-0.1\tLine two, here.\n4\t2\t4\t\tFirst\n3\t0\t1\t\tOther\n");
        let at = |tr: u8, p: f32| t.at(tr, p).map(|l| (l.text, l.progress));
        assert_eq!(at(4, 1.0), None);
        assert_eq!(at(4, 3.0), Some(("First", 0.5)));
        assert_eq!(at(4, 11.0), Some(("Line two, here.", 0.5)));
        assert_eq!(at(4, 12.2).map(|l| l.0), Some("Line two, here."));
        assert_eq!(at(4, 13.0), None);
        assert_eq!(at(5, 3.0), None);
        // each line is told apart from the others
        assert_ne!(t.at(4, 3.0).unwrap().key, t.at(4, 11.0).unwrap().key);
    }

    #[test]
    fn text_column_found_by_name_with_extra_columns_after() {
        let t = CdTranscript::parse("track\tstart\tend\tx\ttext\t  \r\n4\t1\t3\t-0.1\tLine three!\t\r\n");
        assert_eq!(t.at(4, 2.0).map(|l| (l.text, l.progress)), Some(("Line three!", 0.5)));
        let v = Transcript::parse("clip\tseconds\tx\ttext\textra\r\n608\t2\t-0.1\tHello\t\r\n");
        assert_eq!(v.get(608).map(|l| l.text.as_str()), Some("Hello"));
        // no header naming it: the last column, as before
        let v = Transcript::parse("a\tb\tc\r\n608\t2\tHello\r\n");
        assert_eq!(v.get(608).map(|l| l.text.as_str()), Some("Hello"));
    }

    #[test]
    fn one_file_holds_both_kinds() {
        let s = "source\tnumber\tfrom\tto\twhere\ttext\t\r\ncd\t3\t34.3\t42.6\tintro\tLine four.\t\r\nvoice\t77\t0\t3.5\tSP06:0x033b\tLine five.\t\r\nvoice\t78\t\t3.3\t\tLine six.\r\ncd\t3\t43\t53\t\t\r\n";
        let v = Transcript::parse(s);
        assert_eq!(v.len(), 2);
        assert_eq!(v.get(77), Some(&Line { seconds: 3.5, text: "Line five.".into() }));
        assert_eq!(v.get(78).map(|l| l.seconds), Some(3.3));
        let c = CdTranscript::parse(s);
        assert_eq!(c.at(3, 40.0).map(|l| l.text), Some("Line four."));
        assert_eq!(c.at(3, 45.0), None);
        assert_eq!(c.at(77, 1.0), None);
    }

    #[test]
    fn pages_turn_as_the_words_are_said() {
        let head = "source\tnumber\tfrom\tto\ttext\twords\n";
        let shown = |words: &str, pos: f32| {
            let t = CdTranscript::parse(&format!("{head}cd\t3\t10\t20\tone two three four\t{words}\n"));
            let rows = ["one two".to_string(), "three four".to_string()];
            page(&rows, 1, t.at(3, pos).unwrap().progress)[0].clone()
        };
        // a long wait before the second page
        assert_eq!(shown("0 0.5 8 9", 17.9), "one two");
        assert_eq!(shown("0 0.5 8 9", 18.0), "three four");
        assert_eq!(shown("0 0.5 8 9", 20.1), "three four");
        // a last word timed too late still gets its page, before the next line can start
        assert_eq!(shown("0 0.5 10 11", 19.4), "one two");
        assert_eq!(shown("0 0.5 10 11", 19.6), "three four");
        // no times, or not one for each word: by the share of the letters
        for words in ["", "0 0.5 8", "0 0.5 8 x", "0 0.5 8 9 9.5"] {
            assert_eq!(shown(words, 14.0), "one two");
            assert_eq!(shown(words, 15.0), "three four");
        }
    }

    #[test]
    fn tracker_follows_the_driver() {
        let t = Transcript::parse("clip\tseconds\ttext\n608\t1\tHello\n609\t1\tAgain\n");
        let mut tr = Tracker::default();
        let mut m = prg();
        m[0x7F84C..0x7F84E].copy_from_slice(&608u16.to_be_bytes());
        m[0x1511E] = 1;
        tr.observe(&m);
        assert_eq!(tr.current(&t), None);
        m[0x1511E] = 2;
        tr.observe(&m);
        let cur = |tr: &Tracker| tr.current(&t).map(|l| (l.text, l.progress));
        assert_eq!(cur(&tr), Some(("Hello", 0.0)));
        let first = tr.current(&t).unwrap().key;
        for _ in 0..30 {
            tr.observe(&m);
        }
        assert_eq!(cur(&tr), Some(("Hello", 0.5)));
        // the driver keeps bit 1 after the end: the line goes by its length
        for _ in 0..60 {
            tr.observe(&m);
        }
        assert_eq!(tr.current(&t), None);
        // the same clip again
        m[0x1511E] = 1;
        tr.observe(&m);
        m[0x1511E] = 2;
        tr.observe(&m);
        assert_eq!(tr.current(&t).map(|c| c.text), Some("Hello"));
        // a second playing of the same clip is a different line for the log
        assert_ne!(tr.current(&t).unwrap().key, first);
        // cut off by the next one
        m[0x7F84C..0x7F84E].copy_from_slice(&609u16.to_be_bytes());
        m[0x1511E] = 1;
        tr.observe(&m);
        assert_eq!(tr.current(&t), None);
        m[0x1511E] = 2;
        tr.observe(&m);
        assert_eq!(tr.current(&t).map(|c| c.text), Some("Again"));
        // stopped
        m[0x1511E] = 0;
        tr.observe(&m);
        assert_eq!(tr.current(&t), None);
    }

    #[test]
    fn pages_go_by_share_of_letters() {
        let rows: Vec<String> = (0..6).map(|i| format!("row {}", i)).collect();
        assert_eq!(page(&rows, 4, 0.0)[0], "row 0");
        assert_eq!(page(&rows, 4, 0.5)[0], "row 0");
        assert_eq!(page(&rows, 4, 0.7)[0], "row 4");
        assert_eq!(page(&rows, 4, 1.0)[0], "row 4");
        assert_eq!(page(&rows, 1, 0.4), ["row 2"]);
    }

    #[test]
    fn free_area_avoids_the_games_text() {
        let (w, h) = (256, 224);
        let mut px = vec![0u32; w * h];
        assert_eq!(free_area(&px, w, h, w), Some(Area { left: 16, right: 240, top: FIRST_Y, rows: MAX_ROWS }));
        // a portrait on the right
        for y in 149..213 {
            px[y * w + 168..y * w + 232].fill(0xFF);
        }
        assert_eq!(free_area(&px, w, h, w), Some(Area { left: 16, right: 160, top: FIRST_Y, rows: MAX_ROWS }));
        // and one on the left, not lifted: too narrow between them, one row underneath
        for y in 149..213 {
            px[y * w + 24..y * w + 88].fill(0xFF);
        }
        assert_eq!(free_area(&px, w, h, w), Some(Area { left: 16, right: 240, top: 215, rows: 1 }));
        // text: a few pixels in a column, not a solid block
        let mut px = vec![0u32; w * h];
        for x in [20, 24, 30] {
            px[160 * w + x] = 0xFFFFFF;
        }
        assert_eq!(free_area(&px, w, h, w), None);
    }

    #[test]
    fn picture_rises_only_into_black() {
        let (w, h) = (256, 224);
        let mut px = vec![0u32; w * h];
        for y in 8..136 {
            px[y * w + 30..y * w + 226].fill(0x10);
        }
        raise_picture(&mut px, w, h);
        assert!(px[4 * w + 30] == 0x10 && px[131 * w + 30] == 0x10 && px[132 * w + 30] == 0 && px[3 * w + 30] == 0);
        // a picture reaching the top stays
        let mut px = vec![0u32; w * h];
        for y in 0..136 {
            px[y * w + 30] = 0x10;
        }
        let before = px.clone();
        raise_picture(&mut px, w, h);
        assert!(px == before);
    }

    #[test]
    fn portraits_lift_into_the_black_and_leave_two_rows() {
        let (w, h) = (256, 224);
        let mut px = vec![0u32; w * h];
        // the main picture down to row 135, two portraits at 149..212
        for y in 8..136 {
            px[y * w + 30..y * w + 226].fill(0x10);
        }
        for y in 149..213 {
            px[y * w + 24..y * w + 88].fill(0xFF);
            px[y * w + 168..y * w + 232].fill(0xFF);
        }
        lift_portraits(&mut px, w, h);
        assert!(px[137 * w + 30] == 0xFF && px[200 * w + 200] == 0xFF);
        assert!(px[201 * w + 30] == 0 && px[212 * w + 200] == 0);
        // the picture above is as it was
        assert!(px[135 * w + 30] == 0x10 && px[136 * w + 30] == 0);
        assert_eq!(free_area(&px, w, h, w), Some(Area { left: 16, right: 240, top: 203, rows: 2 }));
        // with no black above, nothing moves
        let mut px2 = vec![0u32; w * h];
        for y in 130..213 {
            px2[y * w + 24..y * w + 88].fill(0xFF);
        }
        let before = px2.clone();
        lift_portraits(&mut px2, w, h);
        assert!(px2 == before);
    }

    #[test]
    fn a_long_menus_first_letters_arent_a_portrait() {
        let (w, h) = (256, 224);
        let mut px = vec![0u32; w * h];
        // eight columns lit down most of the text area, black above: the first letters of a menu, and the cursor's bar
        for y in 151..205 {
            px[y * w + 16..y * w + 24].fill(0x00FF_FF);
        }
        let before = px.clone();
        lift_portraits(&mut px, w, h);
        assert!(px == before);
        // and it keeps the subtitles out, as text does
        assert_eq!(free_area(&px, w, h, w), None);
    }

    #[test]
    fn a_file_is_used_before_whats_built_in() {
        let dir = std::env::temp_dir().join(format!("snatcher_built_in_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        let built_in = !BUILT_IN.is_empty();
        let mut f: TranscriptFile = TranscriptFile::new(&path);
        let cd: TranscriptFile<CdTranscript> = TranscriptFile::new(&path);
        // built in, it's whole
        assert_eq!((f.transcript.as_ref().is_some_and(|t| t.lines.len() > 500), cd.transcript.is_some()), (built_in, built_in));
        std::fs::write(&path, "\u{feff}source\tnumber\tfrom\tto\ttext\nvoice\t608\t0\t2\tA line.\n").unwrap();
        f.refresh();
        assert_eq!(f.transcript.as_ref().unwrap().lines.len(), 1);
        std::fs::remove_file(&path).unwrap();
        f.refresh();
        assert_eq!(f.transcript.is_some(), built_in);
        assert_eq!(crate::hints::there(&dir), built_in);
        std::fs::write(dir.join(crate::hints::FILE), "").unwrap();
        assert!(crate::hints::there(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
