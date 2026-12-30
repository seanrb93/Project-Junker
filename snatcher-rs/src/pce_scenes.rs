//! Pictures from the PC Engine version, read from the player's disc of it.
//!
//! The disc has a table of its files: each scene file starts with the addresses of its scenes, and a scene is a list of
//! records like the Sega CD version's (see `scenes`): 0 names palettes, 1 the packed tiles and tile map.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::art::{Art, OUTSIDE};
use crate::disc::{self, Disc};
use crate::pce_music::PceMusic;
use crate::pce_sprites::Frame;
use crate::scenes::{self, WINDOW};

/// The main program: its first sector in the data track, and where it's loaded.
const PROGRAM: (u32, usize) = (22, 0x4000);
/// The part of the disc's file table for scene files: eight bytes each, with the first sector in the first three, the
/// bank in the fifth and the length in sectors in the seventh.
const SCENE_FILES: usize = 0x566D;
/// How many words a video memory of 64 KB has.
const WORDS: usize = 0x8000;

/// The scenes both versions have, drawn alike: the game's file and scene, then the PC Engine's.
#[rustfmt::skip]
const PAIRS: &[(&str, &[(u8, u8, u8)])] = &[
    ("A0", &[(0, 38, 0)]),
    ("B0", &[(0, 60, 0), (1, 60, 0), (2, 60, 1)]),
    ("F0", &[(0, 62, 0), (2, 62, 1), (3, 62, 2), (5, 63, 0), (6, 14, 4), (7, 64, 0)]),
    ("F4", &[(1, 15, 5), (3, 66, 2), (5, 15, 1), (7, 67, 2), (9, 67, 3)]),
    ("G0", &[(0, 34, 0), (8, 35, 0), (10, 35, 1), (11, 36, 0)]),
    ("H00", &[(0, 5, 0), (1, 5, 1)]),
    ("H01", &[(0, 6, 0)]),
    ("H03", &[(0, 8, 0), (1, 8, 1)]),
    ("H04", &[(0, 9, 0)]),
    ("H05", &[(0, 10, 0), (1, 10, 1)]),
    ("H06", &[(0, 11, 0), (1, 11, 1), (2, 11, 2)]),
    ("H07", &[(0, 12, 0), (1, 12, 1)]),
    ("H08", &[(3, 13, 3)]),
    ("H09", &[(5, 41, 0), (11, 15, 3)]),
    ("H11", &[(1, 16, 1)]),
    ("H12", &[(0, 17, 0), (1, 17, 1)]),
    ("H13", &[(0, 18, 0)]),
    ("H14", &[(0, 19, 0), (1, 19, 1), (2, 19, 2), (4, 19, 4)]),
    ("I0", &[(0, 44, 0), (3, 45, 1), (5, 46, 1), (7, 47, 0), (8, 47, 1)]),
    ("K1", &[(2, 24, 0), (7, 23, 0), (8, 23, 1), (9, 25, 0), (14, 26, 0)]),
    ("O0", &[(0, 40, 0), (3, 42, 0), (5, 43, 0)]),
    ("P0", &[(0, 31, 0), (1, 31, 1), (5, 32, 0)]),
    ("Q3", &[(1, 53, 1), (4, 50, 0), (5, 50, 1), (7, 50, 3), (11, 52, 0), (12, 52, 1), (14, 54, 1)]),
    ("Q5", &[(0, 55, 0), (1, 55, 1), (7, 57, 4)]),
    ("Q8", &[(0, 58, 0), (1, 58, 1), (2, 58, 2), (3, 58, 3), (4, 58, 4), (6, 58, 6)]),
    ("S0", &[(0, 27, 0), (1, 27, 1), (2, 27, 2), (3, 27, 3)]),
    ("S2", &[(1, 29, 1), (2, 29, 2)]),
    ("T0", &[(0, 69, 0), (1, 69, 1)]),
    ("U0", &[(1, 61, 1), (3, 61, 3), (4, 61, 4), (5, 61, 5)]),
    ("Y00", &[(0, 72, 0), (1, 74, 1), (2, 72, 1), (3, 73, 1), (4, 70, 0), (7, 71, 0), (9, 72, 2)]),
    ("Y01", &[(0, 75, 0), (1, 73, 0), (6, 76, 0), (11, 77, 0), (12, 77, 3)]),
    ("Y03", &[(0, 78, 0), (2, 79, 0)]),
    ("Y04", &[(0, 77, 5), (1, 72, 4), (2, 81, 0), (3, 80, 0)]),
    ("Y06", &[(1, 83, 0), (2, 84, 0), (3, 87, 0), (4, 85, 0), (6, 77, 2)]),
    ("Y07", &[(0, 90, 0), (1, 92, 1), (2, 88, 0), (3, 84, 1), (4, 89, 0), (5, 89, 2)]),
    ("Y08", &[(0, 97, 0), (1, 91, 0), (2, 92, 0), (6, 89, 1)]),
    ("Y09", &[(0, 93, 0)]),
    ("Y11", &[(0, 95, 0), (1, 88, 1)]),
    ("Y12", &[(0, 101, 0)]),
    ("Y13", &[(0, 98, 1), (2, 99, 0)]),
    ("Y14", &[(3, 99, 1)]),
    ("Y16", &[(2, 102, 4), (6, 102, 7)]),
];

/// Scenes that are the same drawing as one of those, in a light the PC Engine's picture can't be shown in: they stay as
/// they are.
const OWN: [(&str, u8); 2] = [("H04", 3), ("Q8", 16)];

/// The title screen, in the front plane: the game's file and scene, then the PC Engine's file and scene, and where in its
/// planes the screen is.
const TITLE: (&str, usize, usize, usize, (usize, usize)) = ("D2", 0, 4, 0, (256, 8));

/// The advertisement behind the Junker building, which moves apart from the street in front: the game's file (H08 has
/// the same view), where it is
/// in the back plane, and its colours, which the program sets and not the scene.
const SIGN: (&str, usize, usize, usize, usize) = ("H15", 168, 64, 48, 32);
const SIGN_COLOURS: [u16; 16] = [0, 0xEEE, 0xEE, 0xC, 0xEE0, 0xE44, 0x600, 0, 0xAEE, 0x4CE, 0x8E, 0x4E, 0xC, 0x8, 0x6, 0x4];
/// The PC Engine's file and scene. It's part of two 32x32 sprites there, side by side, that start 16 pixels to its left.
const PCE_SIGN: (usize, usize, [usize; 2]) = (20, 0, [0x168 * 64, 0x178 * 64]);
const PCE_SIGN_COLOURS: [u16; 16] = [0, 0x56, 0xB, 0x38, 0x30, 0x20, 0x8, 0x1FF, 0x1FD, 0x1BA, 0x139, 0xB9, 0x70, 0x60, 0x18, 0x10];

/// The player's PC Engine disc, if there's one beside the game's image, and its music.
pub fn find(game: &Path) -> Option<(Disc, PceMusic)> {
    let folder = game.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let images: Vec<PathBuf> = disc::find_images(folder);
    images.iter().filter(|i| i.file_name() != game.file_name()).find_map(|i| {
        let d = Disc::open_tracks(i).ok()?;
        let m = PceMusic::load(&d)?;
        Some((d, m))
    })
}

/// The PC Engine's backgrounds, each to go in place of the game's own.
pub fn backgrounds(game: &Disc, pce: &Disc) -> Vec<Arc<Art>> {
    let (x, y, w, h) = WINDOW;
    let mut files: Vec<Option<Option<File>>> = (0..=u8::MAX).map(|_| None).collect();
    let mut all = Vec::new();
    let mut add = |numbers: Vec<u8>, colours, new| {
        // the screen, with nothing to replace outside the window
        let mut screen = vec![0xFF; 256 * 224];
        for (i, row) in numbers.chunks_exact(w).enumerate() {
            let at = (y + i) * 256 + x;
            screen[at..at + w].copy_from_slice(row);
        }
        // the new picture is for what's replaced, and the range's is a little narrower
        let new: Vec<u32> = new;
        let across = new.len() / h;
        all.extend(Art::new(screen, colours, new, across, h).map(Arc::new));
    };
    for (name, pairs) in PAIRS {
        let Some(own) = game.read_file(&format!("DATA_{name}.BIN")) else { continue };
        for &(n, file, scene) in *pairs {
            let theirs = files[file as usize].get_or_insert_with(|| File::read(pce, file as usize));
            let Some(mut new) = theirs.as_ref().and_then(|f| f.picture(scene as usize, WINDOW)) else { continue };
            let Some((mut numbers, colours)) = scenes::background(&own, n as usize) else { continue };
            if (*name, n as usize) == scenes::RANGE {
                numbers.iter_mut().enumerate().filter(|(i, _)| scenes::meters(i % w, i / w)).for_each(|(_, c)| *c = OUTSIDE);
                new = new.chunks_exact(w).flat_map(|row| &row[1..w - 1]).copied().collect();
            }
            add(numbers, colours, new);
        }
    }
    for (name, n) in OWN {
        if let Some((numbers, colours)) = game.read_file(&format!("DATA_{name}.BIN")).and_then(|f| scenes::background(&f, n as usize)) {
            let same = numbers.iter().map(|&n| colours[n as usize]).collect();
            add(numbers, colours, same);
        }
    }
    all.extend(title(game, pce).unwrap_or_default().into_iter().map(Arc::new));
    all
}

/// The title screen: its halves on their way to each other, and then the whole at each step of the shine it opens with,
/// from where it comes to rest. Both versions move its eleven golds along a ramp of them, up to the brightest, back down
/// and round to where they were.
fn title(game: &Disc, pce: &Disc) -> Option<Vec<Art>> {
    let (name, n, file, scene, (x, y)) = TITLE;
    let own = game.read_file(&format!("DATA_{name}.BIN"))?;
    let original = scenes::plane(&own, n, true)?[..256 * 224].to_vec();
    let (_, colours) = scenes::background(&own, n)?;
    let theirs = File::read(pce, file)?;
    let (_, golds) = theirs.video(scene)?;
    let golds: Vec<u32> = golds[1..12].iter().map(|&c| colour(c)).collect();
    let new = theirs.picture(scene, (x, y, 256, 224))?;
    let mut all = Vec::new();
    for apart in [48, 16] {
        // where on the whole picture a pixel is from, or none between the halves
        let from = |i: usize| match i / 256 {
            line if line < 112 - apart => Some(i + apart * 256),
            line if line >= 112 + apart => Some(i - apart * 256),
            _ => None,
        };
        let halves = (0..256 * 224).map(|i| from(i).map_or(OUTSIDE, |i| original[i])).collect();
        all.push(Art::new(halves, colours, (0..256 * 224).map(|i| from(i).map_or(0, |i| new[i])).collect(), 256, 224)?);
    }
    // which gold each pixel is
    let numbers: Vec<Option<usize>> = new.iter().map(|c| golds.iter().position(|g| g == c)).collect();
    let rest = Art::new(original, colours, new.clone(), 256, 224)?;
    all.extend((0..22).map(|step| {
        let gold = |i: usize| match (i + step) % 22 {
            up @ 0..=10 => up,
            down => 20usize.saturating_sub(down),
        };
        let (mut game, mut pce) = (colours, golds.clone());
        if (1..10).contains(&step) {
            // on the way up, one of them is a little yellower
            (game[6], pce[5]) = (0xFFAC00, colour(0x179));
        }
        let ramp = game;
        (0..11).for_each(|i| game[i + 1] = ramp[gold(i) + 1]);
        rest.step(game, new.iter().zip(&numbers).map(|(&c, n)| n.map_or(c, |i| pce[gold(i)])).collect())
    }));
    Some(all)
}

/// One of the PC Engine's colours, three bits each of green, red and blue, as 0xRRGGBB.
fn colour(c: u16) -> u32 {
    let level = |v: u16| (v as u32 & 7) * 255 / 7;
    level(c >> 3) << 16 | level(c >> 6) << 8 | level(c)
}

/// The sign, in place of the game's, and the street in front, which tells where it is.
pub struct Sign {
    street: Arc<Art>,
    sign: Arc<Art>,
}

impl Sign {
    pub fn load(game: &Disc, pce: &Disc) -> Option<Sign> {
        let (name, x0, y0, w, h) = SIGN;
        let own = game.read_file(&format!("DATA_{name}.BIN"))?;
        let street = scenes::plane(&own, 0, true)?[..256 * 224].to_vec();
        let back = scenes::plane(&own, 0, false)?;
        let inside = |i: usize| (x0..x0 + w).contains(&(i % 256)) && (y0..y0 + h).contains(&(i / 256));
        let original = (0..256 * 224).map(|i| if inside(i) && back[i] < 16 { back[i] } else { 0xFF }).collect();
        let mut colours = [0; 64];
        colours.iter_mut().zip(SIGN_COLOURS).for_each(|(o, c)| *o = crate::stage::rgb(c));
        let (file, scene, sprites) = PCE_SIGN;
        let (video, _) = File::read(pce, file)?.video(scene)?;
        let new = (0..w * h).map(|i| {
            let (x, y) = (i % w + 16, i / w);
            let line = sprites[x / 32] + (y / 16 * 2 + x / 16 % 2) * 64 + y % 16;
            let c = (0..4).fold(0, |c, p| c | (video[line + p * 16] >> (15 - x % 16) & 1) << p);
            colour(PCE_SIGN_COLOURS[c as usize])
        });
        Some(Sign { street: Art::new(street, [0; 64], vec![0], 1, 1)?.into(), sign: Art::new(original, colours, new.collect(), w, h)?.into() })
    }

    /// The sign and how many lines higher it is than in its plane, if it's on show.
    pub fn find(&self, numbers: &[u8]) -> Option<(Arc<Art>, isize)> {
        // the caption's black counts too once it's there, and is over a third of what there is
        let (_, _, street) = self.street.place(numbers, -60..=100, true).filter(|&(same, all, _)| all > 50 && same * 3 > all)?;
        // what's behind moves about five lines for the street's eight
        let near = street * 5 / 8;
        let (_, _, up) = self.sign.place(numbers, near - 4..=near + 4, false).filter(|p| p.0 > 10)?;
        Some((self.sign.clone(), up))
    }
}

/// The factory, whose clouds drift, each line of them by itself: the game's file and scene, and the PC Engine's.
const FACTORY: (&str, usize, usize, usize) = ("K1", 5, 14, 0);

/// The PC Engine's sky over the factory, drifting as the game's does. Both go round every 256 pixels.
pub struct Sky {
    original: Vec<u8>,
    colours: [u32; 64],
    new: Vec<u32>,
    made: RefCell<Option<(Vec<usize>, Arc<Art>)>>,
}

impl Sky {
    pub fn load(game: &Disc, pce: &Disc) -> Option<Sky> {
        let (name, n, file, scene) = FACTORY;
        let own = game.read_file(&format!("DATA_{name}.BIN"))?;
        let (_, y, _, h) = WINDOW;
        let original = scenes::plane(&own, n, false)?.get(y * 256..(y + h) * 256)?.to_vec();
        let (_, colours) = scenes::background(&own, n)?;
        Some(Sky { original, colours, new: File::read(pce, file)?.picture(scene, (0, y, 256, h))?, made: RefCell::new(None) })
    }

    /// The picture, if it's on show, when the game has moved each line of the back layer this far right.
    pub fn find(&self, numbers: &[u8], slides: &[u16]) -> Option<(Arc<Art>, isize)> {
        let (x0, y0, w, h) = WINDOW;
        let slides: Vec<usize> = slides.get(y0..y0 + h)?.iter().map(|&s| s as usize % 256).collect();
        // which pixel of the plane is at one of the window
        let from = |i: usize| i / w * 256 + (x0 + i % w + 256 - slides[i / w]) % 256;
        let (same, all) = (0..w * h).step_by(7).fold((0, 0), |(same, all), i| match numbers.get((y0 + i / w) * 256 + x0 + i % w) {
            Some(&n) if n < 64 && n % 16 != 0 => (same + (n == self.original[from(i)]) as u32, all + 1),
            _ => (same, all),
        });
        if all < 100 || same * 10 < all * 9 {
            return None;
        }
        let mut made = self.made.borrow_mut();
        if made.as_ref().is_none_or(|m| m.0 != slides) {
            let mut screen = vec![OUTSIDE; 256 * 224];
            (0..w * h).for_each(|i| screen[(y0 + i / w) * 256 + x0 + i % w] = self.original[from(i)]);
            let new = (0..w * h).map(|i| self.new[from(i)]).collect();
            *made = Some((slides.clone(), Art::new(screen, self.colours, new, w, h)?.into()));
        }
        made.as_ref().map(|m| (m.1.clone(), 0))
    }
}

/// A scene file, and the bank it's loaded at.
pub struct File {
    data: Vec<u8>,
    bank: usize,
}

impl File {
    pub fn read(disc: &Disc, n: usize) -> Option<File> {
        let track = disc.tracks.iter().find(|t| !t.is_audio)?.start_lba;
        let at = SCENE_FILES - PROGRAM.1 + n * 8;
        // an entry can go on in the next sector
        let mut table = disc.read_data_sector(track + PROGRAM.0 + (at / 2048) as u32)?.to_vec();
        table.extend_from_slice(&disc.read_data_sector(track + PROGRAM.0 + (at / 2048) as u32 + 1)?);
        let e = table.get(at % 2048..at % 2048 + 8)?;
        let first = (e[0] as u32) << 16 | (e[2] as u32) << 8 | e[1] as u32;
        let mut data = Vec::with_capacity(e[6] as usize * 2048);
        for i in 0..e[6] as u32 {
            data.extend_from_slice(&disc.read_data_sector(track + first + i)?);
        }
        Some(File { data, bank: e[4] as usize })
    }

    fn byte(&self, at: usize) -> Option<u8> {
        self.data.get(at).copied()
    }

    fn word(&self, at: usize) -> Option<usize> {
        Some(self.byte(at)? as usize | (self.byte(at + 1)? as usize) << 8)
    }

    /// The place in the file of an address in the window at $8000 with `bank` mapped there.
    fn place(&self, bank: u8, address: usize) -> Option<usize> {
        ((bank as usize).checked_sub(self.bank)? * 0x2000 + address).checked_sub(0x8000)
    }

    /// Where scene `n` starts. The scenes' addresses are at $C000, where the file's first bank is while they're read.
    fn scene(&self, n: usize) -> Option<usize> {
        self.word(n * 2)?.checked_sub(0xC000)
    }

    /// Unpacks from `at`: runs, copies, and both with zeroes between, up to the end mark.
    fn unpack(&self, mut at: usize) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let count = |n: u8| if n == 0 { 256 } else { n as usize };
        loop {
            // more than the video memory holds: this isn't packed data
            if out.len() > WORDS * 2 {
                return None;
            }
            let c = self.byte(at)?;
            at += 1;
            match c {
                0 => {
                    let (n, high) = (count(self.byte(at)?), self.byte(at + 1)?);
                    for &low in self.data.get(at + 2..at + 2 + n)? {
                        out.extend([high, low]);
                    }
                    at += 2 + n;
                }
                1 => {
                    out.resize(out.len() + self.word(at)?, self.byte(at + 2)?);
                    at += 3;
                }
                2 | 0xFE => {
                    let n = if c == 2 { 2 } else { 4 };
                    let unit = self.data.get(at + 1..at + 1 + n)?;
                    (0..count(self.byte(at)?)).for_each(|_| out.extend(unit));
                    at += 1 + n;
                }
                0x03..=0x3F => {
                    out.resize(out.len() + c as usize, self.byte(at)?);
                    at += 1;
                }
                0x40..=0x7F => out.resize(out.len() + count(c & 63), 0),
                0x80 => {
                    let n = self.word(at)?;
                    out.extend(self.data.get(at + 2..at + 2 + n)?);
                    at += 2 + n;
                }
                0xFF => return Some(out),
                0x81..=0xBF => {
                    let n = c as usize & 63;
                    out.extend(self.data.get(at..at + n)?);
                    at += n;
                }
                _ => {
                    let n = c as usize & 63;
                    self.data.get(at..at + n)?.iter().for_each(|&v| out.extend([0, v]));
                    at += n;
                }
            }
        }
    }

    /// Part of scene `n`'s background: from the left, from the top, width and height. `WINDOW` is the game's picture.
    pub fn picture(&self, n: usize, (left, top, w, h): (usize, usize, usize, usize)) -> Option<Vec<u32>> {
        let (video, colours) = self.video(n)?;
        let mut out = Vec::with_capacity(w * h);
        for y in top..top + h {
            for x in left..left + w {
                let e = video[y / 8 * 64 + x / 8];
                let tile = (e as usize & 0xFFF) * 16 + y % 8;
                let (p, q) = (video.get(tile).copied().unwrap_or(0), video.get(tile + 8).copied().unwrap_or(0));
                let bit = |v: u16, at: usize| v >> at & 1;
                let i = 7 - x % 8;
                let c = bit(p, i) | bit(p, i + 8) << 1 | bit(q, i) << 2 | bit(q, i + 8) << 3;
                out.push(colour(colours[if c == 0 { 0 } else { ((e >> 12) << 4 | c) as usize }]));
            }
        }
        Some(out)
    }

    /// What scene `n` puts in the video memory, and its colours: 256 for the background, 256 for sprites.
    pub fn video(&self, n: usize) -> Option<(Vec<u16>, [u16; 512])> {
        let mut video = vec![0u16; WORDS];
        let mut colours = [0u16; 512];
        let mut at = self.scene(n)?;
        while let Some(kind @ 0..=0x7F) = self.byte(at) {
            let length = self.byte(at + 1)? as usize;
            if length < 2 {
                break;
            }
            let end = at + length;
            // the palettes of a scene that fades in have a byte less before them; other kinds make lights blink
            let (first, size) = match (kind, self.byte(at + 2)?) {
                (0, 1) => (5, 5),
                (0, 3 | 6) => (4, 5),
                (1, _) => (5, 6),
                _ => (length, 1),
            };
            for e in (at + first..end).step_by(size) {
                if e + size > end || self.byte(e)? == 0xFF {
                    break;
                }
                if kind == 0 {
                    self.palette(&mut colours, self.word(e)?, self.place(self.byte(e + 4)?, self.word(e + 2)?)?)?;
                } else {
                    self.load(&mut video, self.byte(e + 1)?, self.word(e + 2)?, self.place(self.byte(e)?, self.word(e + 4)?)?)?;
                }
            }
            at = end;
        }
        Some((video, colours))
    }

    /// Frame `k` of an object's table, drawn, and where it goes from the object. A frame is how many sprites, then for each
    /// its size and way round, down, right, the low part of its number, and a byte of the rest of it and its colours.
    pub fn frame(&self, (video, colours): &(Vec<u16>, [u16; 512]), table: usize, k: usize) -> Option<(i32, i32, Frame)> {
        let at = table.checked_add_signed(self.word(table + k * 2)? as i16 as isize)?;
        let sprites: Vec<&[u8]> = self.data.get(at + 1..at + 1 + self.byte(at)? as usize * 5)?.chunks_exact(5).collect();
        if sprites.is_empty() {
            return None;
        }
        // from -128 to 127; but a big one can go further right or down
        let near = |i: usize| {
            let span = |wrap: bool| sprites.iter().map(|s| if wrap { s[i] as i8 as i32 } else { s[i] as i32 }).fold((i32::MAX, i32::MIN), |(a, b), v| (a.min(v), b.max(v)));
            let ((a, b), (c, d)) = (span(true), span(false));
            b - a <= d - c
        };
        let wrap = [near(1), near(2)];
        let place = |s: &[u8], i: usize| if wrap[i - 1] { s[i] as i8 as i32 } else { s[i] as i32 };
        let size = |s: &[u8]| (16 << (s[0] & 1) as i32, [16, 32, 64, 64][(s[0] >> 4 & 3) as usize]);
        let (left, top) = (sprites.iter().map(|s| place(s, 2)).min()?, sprites.iter().map(|s| place(s, 1)).min()?);
        let w = sprites.iter().map(|s| place(s, 2) + size(s).0).max()? - left;
        let h = sprites.iter().map(|s| place(s, 1) + size(s).1).max()? - top;
        let mut pixels = vec![0; (w * h) as usize];
        // the first is on top
        for s in sprites.iter().rev() {
            let (sw, sh) = size(s);
            // big ones start at a whole number of their own size
            let first = (s[3] as usize | (s[4] as usize >> 4 & 3) << 8) >> 1 & !((sw / 16 - 1) as usize) & !((sh / 8 - 2) as usize);
            for y in 0..sh {
                for x in 0..sw {
                    let (fx, fy) = (if s[0] & 8 != 0 { sw - 1 - x } else { x }, if s[0] & 0x80 != 0 { sh - 1 - y } else { y });
                    let line = (first + (fy / 16 * 2 + fx / 16) as usize) * 64 + fy as usize % 16;
                    let c = (0..4).fold(0, |c, p| c | (video.get(line + p * 16).copied().unwrap_or(0) >> (15 - fx % 16) & 1) << p) as usize;
                    if c != 0 {
                        pixels[((place(s, 1) + y - top) * w + place(s, 2) + x - left) as usize] = 0xFF << 24 | colour(colours[256 + (s[4] as usize & 15) * 16 + c]);
                    }
                }
            }
        }
        Some((left, top, Frame { w: w as usize, h: h as usize, pixels }))
    }

    /// Palettes: how many eights of colours, less one, then for each eight their ninth bits and their other eight.
    fn palette(&self, colours: &mut [u16; 512], first: usize, at: usize) -> Option<()> {
        for eight in 0..=self.byte(at)? as usize {
            let p = at + 1 + eight * 9;
            for i in 0..8 {
                let v = self.byte(p + 1 + i)? as u16 | (self.byte(p)? as u16 >> (7 - i) & 1) << 8;
                if let Some(c) = colours.get_mut(first + eight * 8 + i) {
                    *c = v;
                }
            }
        }
        Some(())
    }

    /// Something for the video memory: a tile map (kinds 4 and 8), or tiles, with the colours they use if not all.
    fn load(&self, video: &mut [u16], kind: u8, to: usize, at: usize) -> Option<()> {
        let head = self.byte(at)?;
        let word = |b: &[u8]| b[0] as u16 | (b[1] as u16) << 8;
        if kind & 0x0C != 0 {
            let width = self.byte(at + 1)? as usize;
            let (across, down) = if head & 0x20 != 0 { (64, 1) } else { (1, 64) };
            for (y, row) in self.unpack(at + 2)?.chunks_exact(width.max(2)).enumerate() {
                for (x, v) in row.chunks_exact(2).enumerate() {
                    if let Some(p) = video.get_mut(to + y * down + x * across) {
                        *p = word(v);
                    }
                }
            }
            return Some(());
        }
        let uses = head as usize & 0x7F;
        if head & 0x80 == 0 {
            // sprites: 16x16, a plane after another, each a word a line
            let given = self.data.get(at + 1..at + 1 + uses)?;
            for (t, sprite) in self.unpack(at + 1 + uses)?.chunks(128).enumerate() {
                for y in 0..16 {
                    let mut planes: [u16; 4] = std::array::from_fn(|p| sprite.get((p * 16 + y) * 2..(p * 16 + y) * 2 + 2).map_or(0, word));
                    if uses > 0 {
                        let old = std::mem::take(&mut planes);
                        for i in 0..16 {
                            let c = (0..4).fold(0, |c, p| c | (old[p] >> i & 1) << p);
                            let c = given.get(c as usize).map_or(0, |&v| v as u16 >> 4);
                            (0..4).for_each(|p| planes[p] |= (c >> p & 1) << i);
                        }
                    }
                    for (p, v) in planes.iter().enumerate().filter(|(p, _)| (p * 16 + y) * 2 < sprite.len()) {
                        if let Some(o) = video.get_mut(to + t * 64 + p * 16 + y) {
                            *o = *v;
                        }
                    }
                }
            }
            return Some(());
        }
        let given = self.data.get(at + 1..at + 1 + uses)?;
        for (t, tile) in self.unpack(at + 1 + uses)?.chunks_exact(32).enumerate() {
            for y in 0..8 {
                let (mut p, mut q) = (word(&tile[y * 2..]), word(&tile[16 + y * 2..]));
                if uses > 0 {
                    let (a, b) = (p, q);
                    (p, q) = (0, 0);
                    for i in 0..8 {
                        let c = a >> i & 1 | (a >> (i + 8) & 1) << 1 | (b >> i & 1) << 2 | (b >> (i + 8) & 1) << 3;
                        let c = given.get(c as usize).map_or(0, |&v| v as u16 >> 4);
                        p |= (c & 1 | (c >> 1 & 1) << 8) << i;
                        q |= (c >> 2 & 1 | (c >> 3 & 1) << 8) << i;
                    }
                }
                if kind & 1 != 0 {
                    let turned = |v: u16| (v as u8).reverse_bits() as u16 | ((v >> 8) as u8).reverse_bits() as u16 * 256;
                    (p, q) = (turned(p), turned(q));
                }
                let line = if kind & 2 != 0 { 7 - y } else { y };
                for (o, v) in [(line, p), (line + 8, q)] {
                    if let Some(w) = video.get_mut(to + t * 16 + o) {
                        *w = v;
                    }
                }
            }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(data: Vec<u8>) -> File {
        File { data, bank: 5 }
    }

    #[test]
    fn every_kind_of_packing_comes_out() {
        let packed = [
            0, 2, 9, 1, 2, // 9 before each of 2 bytes
            1, 3, 0, 7, // 3 of 7
            2, 2, 5, 6, // 5, 6 twice
            4, 8, // 4 of 8
            0x42, // 2 zeroes
            0x80, 1, 0, 3, // 1 byte as it is
            0x82, 4, 5, // 2 bytes as they are
            0xC1, 6, // 0, 6
            0xFE, 1, 1, 2, 3, 4, // four bytes once
            0xFF,
        ];
        let out = [9, 1, 9, 2, 7, 7, 7, 5, 6, 5, 6, 8, 8, 8, 8, 0, 0, 3, 4, 5, 0, 6, 1, 2, 3, 4];
        assert_eq!(file(packed.to_vec()).unpack(0).unwrap(), out);
        // cut short, or without an end, it's refused
        for n in 0..packed.len() {
            assert!(file(packed[..n].to_vec()).unpack(0).is_none());
        }
        assert!(file([1, 0xFF, 0xFF, 0].repeat(9)).unpack(0).is_none());
    }

    #[test]
    fn a_damaged_scene_is_refused() {
        let mut seed = 1u32;
        for _ in 0..2000 {
            let data = (0..300)
                .map(|_| {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                    (seed >> 16) as u8 & if seed & 0x4000 == 0 { 7 } else { 0xFF }
                })
                .collect();
            let mut f = file(data);
            f.data[1] = 0xC0;
            f.picture(0, WINDOW);
        }
    }

    #[test]
    fn no_scene_is_listed_twice() {
        let mut all: Vec<_> = PAIRS.iter().flat_map(|(f, p)| p.iter().map(move |s| (*f, s.0))).collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), n);
    }

    #[test]
    fn the_sky_drifts_line_by_line() {
        let (x0, y0, w, h) = WINDOW;
        let mix = |i: usize| (i.wrapping_mul(2654435761) >> 7) as u8;
        let original: Vec<u8> = (0..256 * h).map(|i| 1 + mix(i) % 15).collect();
        let sky = Sky { original: original.clone(), colours: [0xFFFFFF; 64], new: (0..256 * h as u32).collect(), made: RefCell::new(None) };
        let slides: Vec<u16> = (0..224).map(|y| if y < 40 { 1000 - y } else { 0 }).collect();
        let mut screen = vec![0; 256 * 224];
        for (y, x) in (0..h).flat_map(|y| (0..256).map(move |x| (y, x))) {
            screen[(y0 + y) * 256 + (x + slides[y0 + y] as usize) % 256] = original[y * 256 + x];
        }
        let (art, up) = sky.find(&screen, &slides).unwrap();
        assert_eq!(up, 0);
        for i in (0..w * h).step_by(31) {
            assert_eq!(original[art.new[i] as usize], screen[(y0 + i / w) * 256 + x0 + i % w]);
        }
        assert!(Arc::ptr_eq(&art, &sky.find(&screen, &slides).unwrap().0));
        assert!(sky.find(&screen, &[0; 224]).is_none() && sky.find(&screen, &[]).is_none() && sky.find(&[], &slides).is_none());
    }
}
