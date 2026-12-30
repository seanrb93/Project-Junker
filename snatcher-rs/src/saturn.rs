//! Backgrounds, characters and other moving things from the Saturn version, read from the player's disc of it.
//!
//! The main program has a table of the files packed into `DATA.BIN`. One for a picture unpacks to a list of parts: 256
//! colours a pixel for a background, sets of colours, and sprites with the frames they make up. The Saturn's pictures are
//! 240 pixels across for the game's 192, and otherwise drawn to the same plan.

use crate::art::{Art, OUTSIDE};
use crate::disc::{self, Disc};
use crate::pce_sprites::{Frame, Moving};
use crate::scenes::{self, WINDOW};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;
use std::path::Path;
use std::sync::Arc;

/// The table in the main program: where, and how many.
const FILES: (usize, usize) = (0x362F4, 639);
/// A background's size. A few files have one twice as wide and high, of which this is the top left.
const SIZE: (usize, usize) = (240, 128);
/// A file's length unpacked is never near this: its data is bad.
const MOST: usize = 1 << 20;
/// Nor has a file this many frames, or a frame this many sprites.
const FRAMES_MOST: usize = 1024;
const SPRITES_MOST: usize = 256;

/// The scenes both versions have, drawn alike: the game's file and scene, then the Saturn's file, which of its sets of
/// colours, and the frames that are part of the game's background.
#[rustfmt::skip]
const PAIRS: &[(&str, &[(u8, u16, u8, &[u8])])] = &[
    ("B0", &[(2, 358, 0, &[])]),
    ("F0", &[(0, 424, 0, &[]), (1, 424, 0, &[]), (2, 425, 0, &[]), (3, 426, 0, &[]), (4, 426, 0, &[]), (5, 427, 0, &[]), (6, 428, 0, &[])]),
    ("F4", &[(0, 427, 0, &[]), (1, 434, 0, &[3]), (2, 434, 0, &[3]), (3, 435, 0, &[]), (5, 437, 0, &[]), (6, 437, 0, &[]), (7, 438, 0, &[]), (8, 438, 0, &[])]),
    ("G0", &[(9, 448, 0, &[]), (0, 443, 0, &[]), (1, 443, 0, &[]), (2, 443, 0, &[]), (3, 443, 0, &[]), (4, 444, 0, &[]), (5, 444, 0, &[]), (6, 444, 0, &[]), (7, 444, 0, &[]), (8, 445, 0, &[]), (10, 446, 0, &[]), (11, 447, 0, &[]), (12, 447, 0, &[]), (13, 447, 0, &[])]),
    ("H00", &[(0, 458, 0, &[]), (1, 459, 0, &[]), (2, 458, 0, &[])]),
    ("H01", &[(0, 460, 0, &[]), (2, 460, 0, &[])]),
    ("H03", &[(0, 466, 0, &[]), (1, 483, 0, &[]), (2, 466, 0, &[])]),
    ("H04", &[(0, 465, 0, &[]), (3, 482, 0, &[]), (4, 465, 0, &[])]),
    ("H05", &[(0, 464, 0, &[]), (1, 481, 0, &[])]),
    ("H06", &[(1, 463, 0, &[]), (2, 480, 0, &[])]),
    ("H07", &[(0, 467, 0, &[10]), (1, 468, 0, &[]), (2, 466, 0, &[]), (3, 239, 0, &[]), (4, 466, 0, &[])]),
    ("H08", &[(1, 458, 0, &[]), (2, 459, 0, &[]), (3, 485, 0, &[])]),
    ("H09", &[(1, 509, 0, &[]), (2, 485, 0, &[]), (4, 428, 0, &[]), (6, 485, 0, &[]), (7, 485, 0, &[]), (9, 485, 0, &[]), (11, 493, 0, &[4]), (15, 434, 0, &[3]), (16, 437, 0, &[]), (17, 485, 0, &[])]),
    ("H11", &[(0, 458, 0, &[]), (1, 476, 0, &[])]),
    ("H12", &[(0, 470, 0, &[0]), (1, 471, 0, &[]), (2, 470, 0, &[0])]),
    ("H13", &[(0, 472, 1, &[12])]),
    ("H14", &[(0, 473, 0, &[]), (1, 474, 0, &[]), (2, 475, 0, &[]), (3, 484, 0, &[0]), (6, 484, 0, &[0])]),
    ("I0", &[(0, 490, 0, &[]), (1, 490, 0, &[]), (2, 491, 0, &[]), (3, 492, 0, &[]), (4, 493, 0, &[4]), (5, 494, 0, &[]), (7, 495, 0, &[]), (8, 496, 0, &[])]),
    ("J0", &[(0, 497, 0, &[]), (1, 497, 0, &[])]),
    ("K1", &[(2, 506, 0, &[]), (3, 506, 0, &[]), (7, 504, 0, &[]), (8, 505, 0, &[]), (9, 507, 0, &[]), (10, 509, 0, &[]), (14, 511, 0, &[])]),
    ("O0", &[(0, 576, 0, &[2, 19, 18, 26, 30]), (1, 576, 0, &[2, 19, 18, 26, 30]), (3, 582, 0, &[]), (4, 582, 0, &[]), (5, 584, 0, &[])]),
    ("P0", &[(0, 585, 0, &[]), (1, 586, 0, &[]), (2, 585, 0, &[]), (4, 586, 0, &[])]),
    ("Q3", &[(1, 606, 0, &[]), (4, 596, 0, &[]), (5, 602, 0, &[]), (6, 596, 0, &[]), (7, 597, 0, &[]), (8, 597, 0, &[]), (9, 602, 0, &[]), (10, 599, 0, &[]), (11, 598, 0, &[]), (12, 603, 0, &[]), (14, 601, 0, &[])]),
    ("Q5", &[(0, 608, 0, &[]), (1, 607, 0, &[]), (2, 607, 0, &[])]),
    ("Q8", &[(0, 405, 0, &[]), (1, 409, 0, &[]), (2, 410, 0, &[]), (4, 422, 0, &[]), (5, 422, 0, &[]), (6, 408, 0, &[]), (7, 405, 0, &[]), (8, 405, 0, &[]), (9, 409, 0, &[]), (10, 409, 0, &[]), (11, 410, 0, &[]), (12, 422, 0, &[])]),
    ("S0", &[(0, 620, 0, &[0]), (1, 620, 1, &[0]), (2, 619, 0, &[])]),
    ("T0", &[(0, 622, 0, &[]), (1, 623, 0, &[])]),
    ("U0", &[(1, 339, 0, &[]), (4, 627, 0, &[])]),
    ("Y00", &[(0, 215, 0, &[]), (1, 209, 0, &[]), (3, 210, 0, &[]), (4, 207, 0, &[]), (5, 207, 0, &[]), (7, 139, 0, &[]), (9, 208, 0, &[])]),
    ("Y01", &[(0, 218, 0, &[]), (1, 216, 0, &[]), (2, 220, 0, &[]), (3, 219, 0, &[]), (5, 210, 0, &[]), (7, 207, 0, &[]), (10, 208, 0, &[]), (11, 222, 0, &[]), (12, 223, 0, &[]), (13, 222, 0, &[]), (14, 223, 0, &[]), (15, 222, 0, &[])]),
    ("Y03", &[(0, 100, 0, &[]), (2, 103, 1, &[]), (3, 103, 1, &[])]),
    ("Y04", &[(3, 105, 0, &[]), (4, 105, 0, &[])]),
    ("Y05", &[(0, 105, 0, &[]), (1, 102, 0, &[]), (2, 111, 2, &[])]),
    ("Y06", &[(1, 115, 0, &[]), (3, 123, 0, &[]), (4, 118, 0, &[])]),
    ("Y07", &[(0, 128, 0, &[]), (1, 126, 0, &[4, 1]), (2, 124, 0, &[]), (5, 129, 0, &[3])]),
    ("Y08", &[(1, 130, 0, &[]), (2, 131, 0, &[]), (3, 133, 0, &[3]), (5, 118, 0, &[]), (6, 129, 0, &[3])]),
    ("Y09", &[(0, 137, 0, &[]), (1, 136, 0, &[3]), (2, 134, 0, &[])]),
    ("Y10", &[(1, 141, 0, &[0]), (2, 115, 0, &[]), (5, 129, 0, &[3])]),
    ("Y11", &[(1, 142, 0, &[3]), (2, 142, 0, &[3]), (4, 129, 0, &[3])]),
    ("Y12", &[(2, 146, 0, &[6]), (4, 149, 0, &[3, 4])]),
    ("Y13", &[(2, 156, 0, &[0]), (5, 142, 0, &[3])]),
    ("Y14", &[(3, 157, 0, &[]), (4, 156, 0, &[0]), (7, 100, 0, &[])]),
];

/// The scene the game shows with interference: a call on the videophone.
const TORN: (&str, u8) = ("H07", 3);

/// The shooting range, which fills more of the screen than a scene: the Saturn's file, and where in its picture the game's is. The Saturn has no meters at the sides, nor the signs below them: those stay the game's.
const RANGE: (usize, (i32, i32)) = (284, (40, 16));

/// Colours that show half of the background behind them, by file: which frames, their set, and the first and last colour. The
/// game's scripts say which. The lobby's door (458) is solid there in red light (476), and see-through here to match.
type Glass = (RangeInclusive<usize>, usize, RangeInclusive<u8>);
const GLASS: &[(usize, &[Glass])] = &[
    (149, &[(4..=4, 2, 0..=31)]),
    (458, &[(0..=4, 1, 255..=255), (0..=4, 2, 255..=255), (5..=5, 2, 1..=255)]),
    (476, &[(0..=4, 2, 255..=255), (5..=5, 2, 1..=255)]),
];

/// The game's animations and the Saturn's frames for them, a line for frames that are apart by the same amount: the game's
/// file, its scenes and table (hexadecimal); the Saturn's file; how far right and down of the object its pictures are from
/// where they have themselves; then the frames by number, with the Saturn's after a colon if it's another. After that, `@`
/// and a number is a set of colours to use instead of its own, and `-` and a frame leaves only what's different from
/// that: eyes, say, when the Saturn has whole heads. `#` and a place in the game's file (hexadecimal) are the 15 colours it shows it
/// in when they aren't the scene's. A line with just a `-` has frames to leave out: a part of a face that
/// would be over the Saturn's.
const SPRITES: &str = include_str!("saturn_sprites.txt");

/// The Saturn version's disc.
pub struct Saturn {
    /// where each file is, and how long
    table: Vec<(usize, usize)>,
    data: Vec<u8>,
}

/// A sprite in a frame: where, its size, set of colours, and where in the graphics it is.
struct Part {
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    set: usize,
    from: usize,
}

/// A file with a picture.
#[derive(Default)]
struct File {
    background: Vec<u8>,
    colours: Vec<u32>,
    graphics: Vec<u8>,
    frames: Vec<Vec<Part>>,
    /// each animation's frames in turn, and for how long each stays
    turns: Vec<Vec<(usize, usize)>>,
    glass: &'static [Glass],
}

fn word(d: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes(d.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn long(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// Unpacks a file: its length, how many longs of bits and how many words there are, those, and then bytes. A 0 bit is a
/// byte as it is, 1 and 1 a short copy from a byte back, and 1 and 0 a word with how far back a longer one is from.
fn unpack(d: &[u8]) -> Option<Vec<u8>> {
    let (size, longs, words) = (long(d, 0)?, word(d, 4)?, word(d, 6)?);
    if size > MOST {
        return None;
    }
    let (mut bit, mut copy, mut next) = (0, 8 + longs * 4, 8 + longs * 4 + words * 2);
    let mut bits = || {
        let b = long(d, 8 + bit / 32 * 4)? >> (bit % 32) & 1;
        bit += 1;
        Some(b)
    };
    let mut byte = || {
        next += 1;
        d.get(next - 1).copied()
    };
    let mut out = Vec::with_capacity(size);
    while out.len() <= size {
        if bits()? == 0 {
            out.push(byte()?);
            continue;
        }
        let (n, back) = if bits()? == 1 {
            let n = bits()? * 2 + bits()? + 2;
            (n, byte()? as usize + 1)
        } else {
            let w = word(d, copy)?;
            copy += 2;
            match w & 15 {
                _ if w == 0 => return (out.len() == size).then_some(out),
                0 => (byte()? as usize, w >> 4),
                n => (n + 2, (w >> 4) + 1),
            }
        };
        let from = out.len().checked_sub(back)?;
        (from..from + n).for_each(|i| out.push(out[i]));
    }
    None
}

/// 0 is black: the top byte says whether a pixel is clear.
fn colour(w: usize) -> u32 {
    (0..3).fold(0, |c, i| c << 8 | (w >> (5 * i) & 31) as u32 * 255 / 31)
}

impl File {
    fn read(d: &[u8]) -> Option<File> {
        let mut parts = Vec::new();
        let mut at = 0;
        while *d.get(at)? != 0xFF {
            parts.push((d[at], long(d, at + 4)?));
            at += 8;
        }
        at += 8;
        let mut file = File::default();
        for (kind, len) in parts {
            let part = d.get(at..at.checked_add(len)?)?;
            at += len;
            match kind {
                0 if file.background.is_empty() && [1, 4].map(|n| n * SIZE.0 * SIZE.1).contains(&len) => file.background = part.to_vec(),
                1 => file.colours.extend((0..len / 512 * 256).filter_map(|i| word(part, i * 2)).map(colour)),
                2 if file.frames.is_empty() => (file.frames, file.turns) = (frames(part)?, turns(part)),
                3 if file.graphics.is_empty() => file.graphics = part.to_vec(),
                _ => {}
            }
        }
        Some(file)
    }

    /// Frame `n`, in another set of colours if there's one: where it is on a background, and its pixels with clear ones 0.
    fn frame(&self, n: usize, other: Option<usize>) -> Option<(i32, i32, Frame)> {
        let parts = self.frames.get(n)?;
        let edge = |of: &dyn Fn(&Part) -> i32| parts.iter().map(of).min();
        let (x, y) = (edge(&|p| p.x)?, edge(&|p| p.y)?);
        let (w, h) = (-edge(&|p| -p.x - p.w as i32)? - x, -edge(&|p| -p.y - p.h as i32)? - y);
        if w < 1 || h < 1 || w > 1024 || h > 512 {
            return None;
        }
        let mut pixels = vec![0; (w * h) as usize];
        for p in parts {
            // a set that isn't there is the last
            let set = other.unwrap_or(p.set).min((self.colours.len() / 256).checked_sub(1)?) * 256;
            let from = self.graphics.get(p.from..p.from + p.w * p.h)?;
            for (i, &c) in from.iter().enumerate().filter(|c| *c.1 != 0) {
                let (across, down) = ((p.x - x) as usize + i % p.w, (p.y - y) as usize + i / p.w);
                let mut colour = self.colours[set + c as usize];
                if self.glass.iter().any(|(of, there, colours)| of.contains(&n) && there * 256 == set && colours.contains(&c)) {
                    let behind = self.behind(x + across as i32, y + down as i32).map_or(colour, |b| self.colours[b as usize]);
                    colour = (colour & 0xFEFEFE) / 2 + (behind & 0xFEFEFE) / 2;
                }
                pixels[down * w as usize + across] = 0xFF000000 | colour;
            }
        }
        Some((x, y, Frame { w: w as usize, h: h as usize, pixels }))
    }

    /// The background's colour number at a place: it's in squares of 16, each of four of 8.
    fn behind(&self, x: i32, y: i32) -> Option<u8> {
        let across = SIZE.0 / if self.background.len() > SIZE.0 * SIZE.1 { 8 } else { 16 };
        let (x, y) = (usize::try_from(x).ok().filter(|x| *x < across * 16)?, usize::try_from(y).ok()?);
        self.background.get((y / 16 * across + x / 16) * 256 + (y / 8 % 2 * 2 + x / 8 % 2) * 64 + y % 8 * 8 + x % 8).copied()
    }

    /// The background from a place on, in one of its sets of colours, with these frames on it.
    fn picture(&self, set: usize, with: &[u8], (left, top): (i32, i32)) -> Option<Vec<u32>> {
        let colours = self.colours.get(set * 256..set * 256 + 256)?;
        let (w, h) = SIZE;
        let mut out = (0..w * h).map(|i| self.behind(left + (i % w) as i32, top + (i / w) as i32).map(|c| colours[c as usize])).collect::<Option<Vec<u32>>>()?;
        for &n in with {
            let (x, y, f) = self.frame(n as usize, None)?;
            draw(&mut out, &f, x - left, y - top);
        }
        Some(out)
    }
}

/// The street in front of the Junker building, in the game's front plane, which moves apart from the skyline in the back
/// one: the game's file (H08 has the same view), where in it the colours are that its program sets, and how many lines
/// further down everything is in the Saturn's front picture.
const STREET: (&str, usize, usize) = ("H15", 0x729C, 32);
/// The Saturn's skyline, the file with the street (which frame), and the one before that, whose graphics it goes on from.
/// Its animations up to `SIGNS` are the street's neon signs, each over the whole picture.
const STREET_FILES: (usize, usize, usize, usize) = (457, 453, 92, 452);
const SIGNS: usize = 20;
/// As many lines up as puts all of the street out of sight.
const NO_STREET: isize = -400;

/// The Saturn's street, put together for where the game has scrolled to.
pub struct Street {
    front: Art,
    back: Art,
    colours: [u32; 64],
    street: Frame,
    skyline: Vec<u32>,
    /// for each sign, its frames in turn and for how long each stays
    signs: Vec<Vec<(Placed, usize)>>,
    /// for how many frames it has been on show
    clock: Cell<usize>,
    made: RefCell<Option<(Place, Arc<Art>)>>,
}

/// How many lines higher the street and the skyline are than in their planes, and the step of each sign.
type Place = (isize, isize, Vec<usize>);
/// Where a frame is, and it.
type Placed = (i32, i32, Arc<Frame>);

impl Street {
    /// The picture, if the street is on show.
    pub fn find(&self, numbers: &[u8]) -> Option<(Arc<Art>, isize)> {
        let street = self.front.place(numbers, -60..=100, true).filter(|&(same, all, _)| all > 50 && same * 3 > all);
        let (front, back) = if let Some((_, _, front)) = street {
            // what's behind moves about five lines for the street's eight
            let near = front * 5 / 8;
            (front, self.back.place(numbers, near - 4..=near + 4, false).filter(|p| p.0 > 10)?.2)
        } else {
            // the skyline is there a frame before the street
            self.back.place(numbers, 0..=0, true).filter(|&(same, all, _)| all > 100 && same * 10 > all * 9)?;
            (NO_STREET, 0)
        };
        let clock = self.clock.replace(self.clock.get() + 1);
        let step = |sign: &Vec<(Placed, usize)>| {
            let mut at = clock % sign.iter().map(|s| s.1).sum::<usize>().max(1);
            sign.iter().position(|s| at < s.1 || { at -= s.1; false }).unwrap_or(0)
        };
        let place = (front, back, self.signs.iter().map(step).collect());
        let mut made = self.made.borrow_mut();
        if made.as_ref().is_none_or(|m| m.0 != place) {
            *made = Some((place.clone(), self.make(&place)?.into()));
        }
        made.as_ref().map(|m| (m.1.clone(), 0))
    }

    fn make(&self, (front, back, steps): &Place) -> Option<Art> {
        let (x0, y0, w, h) = WINDOW;
        let mut numbers = vec![OUTSIDE; 256 * 224];
        for (y, x) in (y0..y0 + h).flat_map(|y| (x0..x0 + w).map(move |x| (y, x))) {
            let of = |a: &Art, up: isize| y.checked_add_signed(up).filter(|y| *y < 224).map_or(0, |y| a.number(y * 256 + x)) % 64;
            numbers[y * 256 + x] = Some(of(&self.front, *front)).filter(|n| n % 16 != 0).unwrap_or_else(|| of(&self.back, *back));
        }
        // the line at the top of each
        let (top, behind) = (y0 as i32 + *front as i32 + STREET.2 as i32, y0 as i32 + *back as i32);
        let mut new: Vec<u32> = (0..SIZE.0 * SIZE.1).map(|i| usize::try_from(behind + (i / SIZE.0) as i32).ok().and_then(|y| self.skyline.get(y * SIZE.0 + i % SIZE.0)).copied().unwrap_or(0)).collect();
        draw(&mut new, &self.street, 0, STREET.2 as i32 - top);
        for (sign, &step) in self.signs.iter().zip(steps) {
            let ((x, y, f), _) = sign.get(step)?;
            draw(&mut new, f, *x, y - top);
        }
        Art::new(numbers, self.colours, new, SIZE.0, SIZE.1).map(|mut a| {
            a.even = true;
            a
        })
    }
}

/// Puts a frame on a picture of `SIZE`.
fn draw(out: &mut [u32], f: &Frame, x: i32, y: i32) {
    for (i, &p) in f.pixels.iter().enumerate().filter(|p| *p.1 != 0) {
        let (x, y) = (x + (i % f.w) as i32, y + (i / f.w) as i32);
        if (0..SIZE.0 as i32).contains(&x) && (0..SIZE.1 as i32).contains(&y) {
            out[y as usize * SIZE.0 + x as usize] = p & 0xFFFFFF;
        }
    }
}

/// How many animations and frames there are, 16 bytes a time where each is, and at each frame how many sprites, and those.
fn frames(d: &[u8]) -> Option<Vec<Vec<Part>>> {
    let (animations, count) = (word(d, 0)?, word(d, 2)?);
    if count > FRAMES_MOST {
        return None;
    }
    let list = 16 + (animations * 4).next_multiple_of(16);
    let signed = |at| Some(word(d, at)? as u16 as i16 as i32);
    let part = |at: usize| {
        let size = word(d, at + 2)?;
        Some(Part { x: signed(at + 8)?, y: signed(at + 10)?, w: size >> 8, h: size & 255, set: word(d, at + 4)? >> 8, from: word(d, at + 6)? * 8 })
    };
    (0..count).map(|k| long(d, list + k * 4)).map(|at| at.and_then(|at| (0..word(d, at).filter(|&n| n <= SPRITES_MOST)?).map(|i| part(at + 8 + i * 12)).collect())).collect()
}

/// Each animation: how many steps, and for each a frame and for how long.
fn turns(d: &[u8]) -> Vec<Vec<(usize, usize)>> {
    let turn = |k: usize| {
        let at = long(d, 16 + k * 4)?;
        (0..word(d, at)?).map(|i| Some((word(d, at + 2 + i * 4)?, word(d, at + 4 + i * 4)?))).collect::<Option<Vec<_>>>()
    };
    (0..word(d, 0).unwrap_or(0)).map_while(turn).collect()
}

/// Frames as in the list: the game's, the Saturn's, a set of colours if it's not its own, one to leave out what's in, and
/// where the game's colours for it are.
type Pair = (usize, usize, Option<usize>, Option<usize>, Option<usize>);
fn pair(p: &str) -> Option<Pair> {
    let (p, at) = p.split_once('#').map_or((p, None), |(p, at)| (p, usize::from_str_radix(at, 16).ok()));
    let (k, rest) = p.split_once(':').unwrap_or((p, p));
    let (rest, less) = rest.split_once('-').map_or((rest, None), |(r, less)| (r, less.parse().ok()));
    let (q, set) = rest.split_once('@').map_or((rest, None), |(q, set)| (q, set.parse().ok()));
    Some((k.parse().ok()?, q.parse().ok()?, set, less, at))
}

/// For the game's pixels, four for every five.
fn narrow(f: &Frame) -> Frame {
    let w = ((f.w * 8 + 5) / 10).max(1);
    let mut pixels = Vec::with_capacity(w * f.h);
    for row in f.pixels.chunks_exact(f.w) {
        for x in 0..w {
            // each pixel is `w` across, and this one `f.w`
            let (from, to) = (x * f.w, (x + 1) * f.w);
            let mut sum = [0; 4];
            for (i, &p) in row.iter().enumerate().take(to.div_ceil(w)).skip(from / w).filter(|p| *p.1 != 0) {
                let part = ((i + 1) * w).min(to) - (i * w).max(from);
                (0..3).for_each(|c| sum[c] += (p >> (16 - 8 * c) & 255) as usize * part);
                sum[3] += part;
            }
            pixels.push(if sum[3] * 2 > f.w { (0..3).fold(0xFF, |o, c| o << 8 | (sum[c] / sum[3]) as u32) } else { 0 });
        }
    }
    Frame { w, h: f.h, pixels }
}

impl Saturn {
    /// The Saturn version's disc, from the images next to the game's.
    pub fn find(game: &Path) -> Option<Saturn> {
        let folder = game.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        disc::find_images(folder).iter().filter(|i| i.file_name() != game.file_name()).find_map(|i| Saturn::load(&Disc::open(i).ok()?))
    }

    fn load(disc: &Disc) -> Option<Saturn> {
        let header = disc.read_data_sector(0)?;
        if !header.starts_with(b"SEGA SEGASATURN") || !header[0x20..].starts_with(b"T-9508G") {
            return None;
        }
        let program = disc.read_file("MAIN_L.BIN")?;
        let table = (0..FILES.1).map(|i| FILES.0 + i * 4).map(|at| Some((word(&program, at)? * 2048, word(&program, at + 2)? * 2))).collect::<Option<_>>()?;
        Some(Saturn { table, data: disc.read_file("DATA.BIN")? })
    }

    fn file(&self, n: usize) -> Option<File> {
        let &(at, len) = self.table.get(n)?;
        let glass = GLASS.iter().find(|g| g.0 == n).map_or(&[][..], |g| g.1);
        let mut file = File { glass, ..File::read(&unpack(self.data.get(at..at + len)?)?)? };
        if n == STREET_FILES.1 {
            file.graphics.splice(0..0, self.file(STREET_FILES.3)?.graphics);
        }
        Some(file)
    }

    /// The street, for when it's on show.
    pub fn street(&self, game: &Disc) -> Option<Street> {
        let own = game.read_file(&format!("DATA_{}.BIN", STREET.0))?;
        let plane = |front| Some(Art::new(scenes::plane(&own, 0, front)?[..256 * 224].to_vec(), [0; 64], vec![0], 1, 1)?);
        let mut colours = [0; 64];
        let set = own.get(STREET.1..STREET.1 + 128)?.chunks_exact(2);
        colours.iter_mut().zip(set).for_each(|(o, c)| *o = crate::stage::rgb(u16::from_be_bytes([c[0], c[1]])));
        let (skyline, file) = (self.file(STREET_FILES.0)?, self.file(STREET_FILES.1)?);
        let placed = |n| file.frame(n, None).map(|(x, y, f)| (x, y, Arc::new(f)));
        let signs = file.turns.get(..SIGNS)?.iter().map(|t| t.iter().map(|&(n, stays)| Some((placed(n)?, stays))).collect()).collect::<Option<_>>()?;
        Some(Street {
            front: plane(true)?,
            back: plane(false)?,
            colours,
            street: file.frame(STREET_FILES.2, None)?.2,
            skyline: [0, SIZE.1 as i32].into_iter().map(|top| skyline.picture(0, &[], (0, top))).collect::<Option<Vec<_>>>()?.concat(),
            signs,
            clock: Cell::new(0),
            made: RefCell::new(None),
        })
    }

    /// The Saturn's backgrounds, each to go in place of the game's own.
    pub fn backgrounds(&self, game: &Disc) -> Vec<Arc<Art>> {
        let (x, y, w, _) = WINDOW;
        let mut files = HashMap::new();
        let mut all = Vec::new();
        for (name, pairs) in PAIRS {
            let Some(own) = game.read_file(&format!("DATA_{name}.BIN")) else { continue };
            let mut seen: Vec<(Vec<u8>, [u32; 64])> = Vec::new();
            for &(n, file, set, with) in *pairs {
                let theirs: &Option<File> = files.entry(file).or_insert_with(|| self.file(file as usize));
                let Some(new) = theirs.as_ref().and_then(|f| f.picture(set as usize, with, (0, 0))) else { continue };
                let Some((numbers, colours)) = scenes::background(&own, n as usize) else { continue };
                // several scenes can have the very same
                if seen.iter().any(|s| s.0 == numbers && s.1 == colours) {
                    continue;
                }
                let mut screen = vec![OUTSIDE; 256 * 224];
                for (i, row) in numbers.chunks_exact(w).enumerate() {
                    screen[(y + i) * 256 + x..][..w].copy_from_slice(row);
                }
                all.extend(Art::new(screen, colours, new, SIZE.0, SIZE.1).map(|mut a| {
                    a.tears = (*name, n) == TORN;
                    Arc::new(a)
                }));
                seen.push((numbers, colours));
            }
        }
        all.extend(self.range(game).map(Arc::new));
        all
    }

    fn range(&self, game: &Disc) -> Option<Art> {
        let ((name, n), (file, at)) = (scenes::RANGE, RANGE);
        let (left, top, w, _) = WINDOW;
        let new = self.file(file)?.picture(0, &[], at)?;
        let (numbers, colours) = scenes::background(&game.read_file(&format!("DATA_{name}.BIN"))?, n)?;
        let mut screen = vec![OUTSIDE; 256 * 224];
        for (i, &c) in numbers.iter().enumerate() {
            let (x, y) = (i % w, i / w);
            if !scenes::meters(x, y) {
                screen[(top + y) * 256 + left + x] = c;
            }
        }
        // the new picture is for what's replaced, from its first column to its last
        let (from, to) = (SIZE.0 / w, SIZE.0 - SIZE.0 / w);
        let new = new.chunks_exact(SIZE.0).flat_map(|row| &row[from..to]).copied().collect();
        Art::new(screen, colours, new, to - from, SIZE.1)
    }

    /// What moves on them, and who's speaking.
    pub fn moving(&self, game: &Disc) -> Moving {
        let mut m = Moving::default();
        let (mut own_files, mut files, mut pictures, mut names) = (HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
        let mut own_scenes = HashMap::new();
        let mut shared: HashSet<Arc<Frame>> = HashSet::new();
        for line in SPRITES.lines() {
            let mut words = line.split(' ');
            let mut next = || words.next().unwrap_or("");
            let (name, scenes, table, file) = (next(), next(), usize::from_str_radix(next(), 16).unwrap_or(0), next());
            // none for those to leave out
            let theirs = file.parse::<usize>().ok().map(|n| (n, next().parse().unwrap_or(0), next().parse().unwrap_or(0)));
            let pairs: Vec<_> = words.filter_map(pair).collect();
            let Some(own) = own_files.entry(name).or_insert_with(|| game.read_file(&format!("DATA_{name}.BIN"))) else { continue };
            for scene in scenes.split(',').filter_map(|s| s.parse::<usize>().ok()) {
                let Some((art, colours)) = own_scenes.entry((name, scene)).or_insert_with(|| {
                    let s = scenes::parse_scene(own, *scenes::scene_table(own).get(scene)?)?;
                    let light = |lower| scenes::colours(own, &s, lower).map(crate::stage::rgb);
                    Some((scenes::build(own, &s)?.0, [light(false), light(true)]))
                }) else {
                    continue;
                };
                let next = names.len() + 1;
                let id = *names.entry((name, scene)).or_insert(next);
                for &(k, q, set, less, at) in &pairs {
                    let Some(parts) = scenes::frame(own, table, k) else { continue };
                    let new = match theirs {
                        None => Moving::nothing(art, &parts, &colours[0]),
                        Some((n, dx, dy)) => {
                            let of: &Option<File> = files.entry(n).or_insert_with(|| self.file(n));
                            let picture = pictures.entry((n, q, set, less)).or_insert_with(|| {
                                let (x, y, mut f) = of.as_ref()?.frame(q, set)?;
                                if let Some(less) = less {
                                    let (lx, ly, l) = of.as_ref()?.frame(less, set)?;
                                    if (lx, ly, l.w, l.h) != (x, y, f.w, f.h) {
                                        return None;
                                    }
                                    f.pixels.iter_mut().zip(&l.pixels).filter(|(a, b)| a == b).for_each(|(a, _)| *a = 0);
                                }
                                let f = Arc::new(narrow(&f));
                                let f = shared.get(&f).cloned().unwrap_or(f);
                                shared.insert(f.clone());
                                Some(((x * 8 + 5).div_euclid(10), y, f))
                            });
                            picture.as_ref().map(|(x, y, f)| (x + dx, y + dy, f.clone()))
                        }
                    };
                    if let Some(new) = new {
                        if let Some(set) = at.and_then(|at| own.get(at..at + 30)) {
                            // it can still be in the scene's for a frame, so they're known as well
                            let mut colours = *colours;
                            for (i, c) in set.chunks_exact(2).enumerate() {
                                let c = crate::stage::rgb(u16::from_be_bytes([c[0], c[1]]));
                                parts.iter().for_each(|p| colours.iter_mut().for_each(|l| l[(p.3 >> 9 & 0x30) as usize + 1 + i] = c));
                            }
                            m.add(art, parts.clone(), &colours, new.clone(), id, [false; 2]);
                        }
                        m.add(art, parts, colours, new, id, [false; 2]);
                    }
                }
            }
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_bytes_and_copies() {
        // two bytes, a short copy of 3 from 2 back, a long one of 4 from 1 back, and the end
        let bits = [0, 0, 1, 1, 0, 1, 1, 0, 1, 0u32].iter().enumerate().fold(0, |b, (i, v)| b | v << i);
        let mut d = [0, 0, 0, 9, 0, 1, 0, 2].to_vec();
        d.extend(bits.to_be_bytes());
        d.extend([0, 2, 0, 0, b'a', b'b', 1]);
        assert_eq!(unpack(&d).unwrap(), b"ababaaaaa");
        // cut short, or the wrong length
        assert!((0..d.len()).all(|n| unpack(&d[..n]).is_none()));
        for size in [8, 10] {
            d[3] = size;
            assert!(unpack(&d).is_none());
        }
        // a copy from before the start
        d[8..12].copy_from_slice(&3u32.to_be_bytes());
        assert!(unpack(&d).is_none());
    }

    /// A file with a background of colour 1, and one frame: a sprite 8 across and 1 down in the second set of colours.
    fn file() -> Vec<u8> {
        let mut layout = vec![0, 0, 0, 1];
        layout.resize(16, 0);
        layout.extend([0, 0, 0, 20, 0, 1, 0, 0, 0, 0, 0, 0]);
        layout.extend([0, 0, 8, 1, 1, 0, 0, 0, 0, 10, 0, 3]);
        let mut colours = vec![0; 1024];
        colours[3] = 31;
        colours[512 + 4] = 0x7C;
        let parts = [(0, vec![1; SIZE.0 * SIZE.1]), (1, colours), (2, layout), (3, vec![2, 2, 2, 2, 2, 2, 2, 0])];
        let mut d: Vec<u8> = parts.iter().flat_map(|(kind, part)| [&[*kind, 0, 0, 0], &(part.len() as u32).to_be_bytes()[..]].concat()).collect();
        d.extend([0xFF; 8]);
        d.extend(parts.into_iter().flat_map(|p| p.1));
        d
    }

    #[test]
    fn reads_a_picture_and_a_frame() {
        let d = file();
        let f = File::read(&d).unwrap();
        let (x, y, sprite) = f.frame(0, None).unwrap();
        assert_eq!((x, y, sprite.w, sprite.h), (10, 3, 8, 1));
        assert_eq!((sprite.pixels[0], sprite.pixels[7]), (0xFF0000FF, 0));
        let p = f.picture(0, &[0], (0, 0)).unwrap();
        assert_eq!((p[0], p[3 * SIZE.0 + 10], p[3 * SIZE.0 + 17]), (0xFF0000, 0xFF, 0xFF0000));
        assert!(f.frame(1, None).is_none() && f.picture(2, &[], (0, 0)).is_none() && f.picture(0, &[], (1, 0)).is_none());
        assert_eq!(pair("3"), Some((3, 3, None, None, None)));
        assert_eq!(pair("3:5@1-4"), Some((3, 5, Some(1), Some(4), None)));
        assert_eq!(pair("3:5#6f"), Some((3, 5, None, None, Some(0x6F))));
        assert_eq!(pair("3:5-4"), Some((3, 5, None, Some(4), None)));
        assert!(pair("a").is_none() && pair("3:").is_none());
        // seen through, but only in its own frame and set of colours
        let through = |glass| File { glass, ..File::read(&d).unwrap() }.frame(0, None).unwrap().2.pixels;
        assert_eq!((through(&[(0..=0, 1, 2..=3)])[0], through(&[(0..=0, 1, 2..=3)])[7]), (0xFF7F007F, 0));
        assert_eq!(through(&[(0..=0, 0, 2..=3), (0..=0, 1, 3..=9), (1..=1, 1, 2..=3)])[0], 0xFF0000FF);
        // a sprite of no width
        let mut none = d.clone();
        let at = 40 + SIZE.0 * SIZE.1 + 1024 + 16 + 12 + 2;
        assert_eq!(none[at], 8);
        none[at] = 0;
        assert!(File::read(&none).unwrap().frame(0, None).is_none());
        assert!((0..d.len()).step_by(97).all(|n| File::read(&d[..n]).is_none()));
    }

    #[test]
    fn puts_the_street_together_where_it_has_scrolled_to() {
        let mix = |i: usize| (i.wrapping_mul(2654435761) >> 7) as u8;
        // the street is on the left, and what's behind shows on the right
        let front: Vec<u8> = (0..256 * 224).map(|i| if i % 256 < 128 { 17 + mix(i) % 15 } else { 0 }).collect();
        let back: Vec<u8> = (0..256 * 224).map(|i| 1 + mix(i + 99) % 15).collect();
        let art = |numbers: &Vec<u8>| Art::new(numbers.clone(), [0; 64], vec![0], 1, 1).unwrap();
        let line = |w: usize, h: usize, light: u32| (0..w * h).map(|i| 0xFF000000 | light | (i / w) as u32).collect::<Vec<u32>>();
        let sign = |light: u32| (0, STREET.2 as i32 + 30, Arc::new(Frame { w: 1, h: 1, pixels: vec![0xFF000000 | light] }));
        let street = Street {
            front: art(&front),
            back: art(&back),
            colours: [0xFFFFFF; 64],
            street: Frame { w: 120, h: 224, pixels: line(120, 224, 0x100) },
            skyline: line(SIZE.0, 256, 0x200),
            signs: vec![vec![(sign(0xAA), 2), (sign(0xBB), 1)]],
            clock: Cell::new(0),
            made: RefCell::new(None),
        };
        let screen = |up: usize, behind: usize| -> Vec<u8> {
            (0..256 * 224).map(|i| match front.get(i + up * 256) {
                Some(&n) if n != 0 => n,
                _ => back.get(i + behind * 256).copied().unwrap_or(0),
            }).collect()
        };
        let (one, up) = street.find(&screen(16, 10)).unwrap();
        // the top of the window is line 8
        let at = |a: &Art, x: usize, y: usize| a.new[y * SIZE.0 + x] & 0xFFFFFF;
        assert_eq!((up, at(&one, 5, 0), at(&one, 200, 0), at(&one, 0, 6)), (0, 0x100 + 24, 0x200 + 18, 0xAA));
        assert!(Arc::ptr_eq(&one, &street.find(&screen(16, 10)).unwrap().0));
        let (two, _) = street.find(&screen(16, 10)).unwrap();
        assert_eq!(at(&two, 0, 6), 0xBB);
        let (three, _) = street.find(&screen(24, 15)).unwrap();
        assert_eq!((at(&three, 5, 0), at(&three, 200, 0)), (0x100 + 32, 0x200 + 23));
        let (none, _) = street.find(&back).unwrap();
        assert_eq!((at(&none, 5, 0), at(&none, 200, 0), at(&none, 0, 6)), (0x200 + 8, 0x200 + 8, 0x200 + 14));
        assert!(street.find(&vec![5; 256 * 224]).is_none());
    }

    #[test]
    fn reads_what_each_animation_shows() {
        let d = [0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 20, 0, 2, 0, 68, 0, 36, 0, 69, 0, 9];
        assert_eq!(turns(&d), [[(68, 36), (69, 9)]]);
        assert!(turns(&d[..28]).is_empty());
    }

    #[test]
    fn narrows_to_four_for_five() {
        let red = 0xFFFF0000;
        let f = narrow(&Frame { w: 10, h: 1, pixels: vec![red, red, red, red, red, 0, 0, 0, 0, 0] });
        assert_eq!(f.pixels, [red, red, red, red, 0, 0, 0, 0]);
    }

    #[test]
    fn the_lists_make_sense() {
        for l in SPRITES.lines() {
            let w: Vec<&str> = l.split(' ').collect();
            assert!(w[1].split(',').all(|s| s.parse::<u8>().is_ok()) && usize::from_str_radix(w[2], 16).is_ok(), "{l}");
            let frames = if w[3] == "-" { 4 } else { 6 };
            assert!(w[3] == "-" || w[3..6].iter().all(|n| n.parse::<i32>().is_ok()), "{l}");
            assert!(w.len() > frames && w[frames..].iter().all(|p| pair(p).is_some()), "{l}");
        }
    }
}
