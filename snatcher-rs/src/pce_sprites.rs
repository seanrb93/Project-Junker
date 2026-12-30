//! The PC Engine version's characters and other moving things, drawn in place of the game's own.
//!
//! Both versions animate the same way: an object has a table of frames, each a few sprites that make up one picture. Which
//! frame there is which here is in `pce_sprites.txt`, a line for frames that are apart by the same amount: the game's file,
//! scene and table (hexadecimal); the PC Engine's; how far right and down its picture goes; then the frames by number, with
//! the other version's after a colon if it's another.
//!
//! The game runs as it always does. Its frames are known by what's in the list of sprites when it's drawn.

use crate::art::{self, Fade};
use crate::disc::Disc;
use crate::pce_scenes::File;
use crate::scenes;
use crate::stage::{H, Line, Shape, Sprites};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

const TABLE: &str = include_str!("pce_sprites.txt");
/// Where the game's colours change to those of what's below its main picture.
const LOWER: usize = 0x88;
/// How far the game's colours can be from those of its scene in another light.
const LIMIT: f32 = 0.1;

/// Pictures without clear parts that are as well by themselves, such as a door or a map: the file and table.
const ALONE: [(usize, usize); 17] = [(3, 0x2118c), (8, 0xc0a2), (11, 0x7d13), (13, 0x10749), (15, 0x10ff1), (15, 0x11309), (23, 0xbcc9), (25, 0xef24), (31, 0xb6c1), (32, 0x10d8c), (36, 0x7091), (40, 0x5731), (56, 0xa7c7), (62, 0xdb9f), (75, 0x9b28), (75, 0x9b56), (76, 0x7442)];

/// Those that only go with their own background: a sign with some of the wall, and a car's door.
const WITHIN: [(usize, usize); 2] = [(27, 0x10cae), (50, 0x977c)];

/// One of the PC Engine's pictures. A pixel's top byte is 0 where it's clear, and `GONE` where there's to be nothing in place
/// of the game's.
#[derive(PartialEq, Eq, Hash)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<u32>,
}

const GONE: u32 = 1;

/// One of the game's sprites in a frame: down and right from the object, its size, and its attributes.
pub(crate) type Part = (i32, i32, u16, u16);

/// A frame of the game's, and what goes in its place.
struct Known {
    parts: Vec<Part>,
    looks: Vec<u64>,
    /// its colour numbers with how many pixels have each, and what those colours are in its scene, above and below `LOWER`
    uses: Vec<(usize, u32)>,
    colours: [[u32; 64]; 2],
    /// from the object to the new picture
    x: i32,
    y: i32,
    new: Arc<Frame>,
    /// hardly any of it, or of the game's, is clear: most likely it's a piece of what's behind it, such as the eyes of a face
    piece: bool,
    /// it isn't, though: it's in `ALONE`
    alone: bool,
    /// it's in `WITHIN`
    within: bool,
    /// it's to be left out, in any light
    gone: bool,
    /// the scenes it's in. The same thing can be in others in other colours
    scenes: Vec<usize>,
}

/// Something of the game's to draw another picture for.
#[derive(Clone)]
pub struct Swap {
    /// which sprites it's instead of, by their places in the list as it's drawn
    pub first: usize,
    pub count: usize,
    pub x: i32,
    pub y: i32,
    pub turned: (bool, bool),
    /// in front of the layers that have priority
    pub front: bool,
    pub new: Arc<Frame>,
    pub light: Box<Fade>,
}

impl Swap {
    /// The colour at a place on the screen.
    pub fn pixel(&self, x: usize, y: usize) -> Option<u32> {
        let (w, h) = (self.new.w as i32, self.new.h as i32);
        let (mut x, mut y) = (x as i32 - self.x, y as i32 - self.y);
        if !(0..w).contains(&x) || !(0..h).contains(&y) {
            return None;
        }
        if self.turned.0 {
            x = w - 1 - x;
        }
        if self.turned.1 {
            y = h - 1 - y;
        }
        let p = self.new.pixels[(y * w + x) as usize];
        (p >> 24 > GONE).then(|| art::through(p, &self.light))
    }
}

#[derive(Default)]
pub struct Moving {
    /// by what their first sprite looks like
    known: HashMap<u64, Vec<Known>>,
    /// the scene most was from last time
    last: usize,
    /// what was swapped last time
    kept: Vec<Kept>,
    /// the colours there were last time
    colours: Option<[u32; 64]>,
}

/// Something that was swapped: what its sprites look like, where the first was, and for how many frames it has been kept
/// without being told again.
struct Kept {
    looks: Vec<u64>,
    at: (i32, i32),
    swap: Swap,
    age: u32,
}

/// For how many frames something stays swapped when its colours are suddenly none it can have. The game can have others'
/// there for a frame as it changes what's on the screen.
const KEEP: u32 = 2;

/// A frame that the sprites from one place in the list on are.
struct Match<'a> {
    known: &'a Known,
    first: usize,
    x: i32,
    y: i32,
    turned: (bool, bool),
    front: bool,
    /// below `LOWER`
    lower: bool,
    /// each colour as it was and is, and how many pixels have it
    colours: Vec<(u32, u32, u32)>,
    /// how far they are from being those in another light
    off: f32,
    /// the game has turned all of it black
    dark: bool,
}

impl Match<'_> {
    /// Left, top, right and bottom.
    fn edges(&self) -> (i32, i32, i32, i32) {
        (self.x, self.y, self.x + self.known.new.w as i32, self.y + self.known.new.h as i32)
    }

    fn swap(&self, light: &Fade) -> Swap {
        Swap { first: self.first, count: self.known.parts.len(), x: self.x, y: self.y, turned: self.turned, front: self.front, new: self.known.new.clone(), light: Box::new(*light) }
    }
}

/// The light on these, the same for red, green and blue when that's as near.
fn light(of: &[Match]) -> Fade {
    let all: Vec<_> = of.iter().flat_map(|m| m.colours.iter().copied()).collect();
    let light = art::fade_of(&all);
    let grey = [std::array::from_fn(|i| ((light[0][i] as u32 + light[1][i] as u32 + light[2][i] as u32) / 3) as u8); 3];
    if art::misfit_of(&all, &grey) <= art::misfit_of(&all, &light) + 0.02 { grey } else { light }
}

/// Tiles across and down.
fn tiles(size: u16) -> (usize, usize) {
    ((size >> 10 & 3) as usize + 1, (size >> 8 & 3) as usize + 1)
}

/// What a sprite looks like, whatever its colours, place and way round.
fn look(art: &[u8], size: u16, attr: u16) -> u64 {
    let (w, h) = tiles(size);
    let mut s = DefaultHasher::new();
    (w, h).hash(&mut s);
    (0..w * h).for_each(|t| {
        let at = (attr as usize + t & 0x7FF) * 32;
        art[at..at + 32].hash(&mut s);
    });
    s.finish()
}

/// The colour number at a place in a sprite that isn't turned.
fn number(art: &[u8], size: u16, attr: u16, x: usize, y: usize) -> usize {
    let b = art[(attr as usize + x / 8 * tiles(size).1 + y / 8 & 0x7FF) * 32 + y % 8 * 4 + x % 8 / 2];
    let c = if x & 1 == 0 { b >> 4 } else { b & 15 };
    if c == 0 { 0 } else { (attr >> 9 & 0x30) as usize | c as usize }
}

impl Moving {
    pub fn load(game: &Disc, pce: &Disc) -> Moving {
        let mut m = Moving::default();
        let (mut own_files, mut files) = (HashMap::new(), HashMap::new());
        let (mut own_scenes, mut scenes_there) = (HashMap::new(), HashMap::new());
        let (mut pictures, mut names) = (HashMap::new(), HashMap::new());
        // many are the same in several scenes
        let mut shared: HashSet<Arc<Frame>> = HashSet::new();
        for line in TABLE.lines() {
            let mut words = line.split(' ');
            let mut next = |radix| words.next().and_then(|w| i64::from_str_radix(w, radix).ok()).unwrap_or(0);
            let name = line.split(' ').next().unwrap_or("");
            next(10);
            let (scene, table) = (next(10) as usize, next(16) as usize);
            let (file, there, table_there) = (next(10) as usize, next(10) as usize, next(16) as usize);
            let (dx, dy) = (next(10) as i32, next(10) as i32);
            let Some(own) = own_files.entry(name).or_insert_with(|| game.read_file(&format!("DATA_{name}.BIN"))) else { continue };
            let Some(other) = files.entry(file).or_insert_with(|| File::read(pce, file)) else { continue };
            let Some((art, colours)) = own_scenes.entry((name, scene)).or_insert_with(|| {
                let s = scenes::parse_scene(own, *scenes::scene_table(own).get(scene)?)?;
                let light = |lower| scenes::colours(own, &s, lower).map(crate::stage::rgb);
                Some((scenes::build(own, &s)?.0, [light(false), light(true)]))
            }) else {
                continue;
            };
            let Some(video) = scenes_there.entry((file, there)).or_insert_with(|| other.video(there)) else { continue };
            for pair in line.split(' ').skip(8) {
                let (k, q) = pair.split_once(':').unwrap_or((pair, pair));
                let (Ok(k), Ok(q)) = (k.parse::<usize>(), q.parse::<usize>()) else { continue };
                let picture = pictures.entry((file, there, table_there, q)).or_insert_with(|| {
                    let (x, y, f) = other.frame(video, table_there, q)?;
                    let f = shared.get(&f).cloned().unwrap_or_else(|| Arc::new(f));
                    shared.insert(f.clone());
                    Some((x, y, f))
                });
                let (Some(parts), Some((x, y, new))) = (scenes::frame(own, table, k), picture) else { continue };
                let next = names.len();
                let id = *names.entry((name, scene)).or_insert(next + 1);
                m.add(art, parts, colours, (*x + dx, *y + dy, new.clone()), id, [&ALONE[..], &WITHIN].map(|l| l.contains(&(file, table_there))));
            }
        }
        m
    }

    pub fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    /// What to put in place of a frame to leave it out, given its scene's colours: its own colours tell the light.
    pub(crate) fn nothing(art: &[u8], parts: &[Part], colours: &[u32; 64]) -> Option<(i32, i32, Arc<Frame>)> {
        let edge = |of: &dyn Fn(&Part) -> i32| parts.iter().map(of).min();
        let (x, y) = (edge(&|p| p.1)?, edge(&|p| p.0)?);
        let (w, h) = (-edge(&|p| -p.1 - tiles(p.2).0 as i32 * 8)? - x, -edge(&|p| -p.0 - tiles(p.2).1 as i32 * 8)? - y);
        if w > 1024 || h > 1024 {
            return None;
        }
        let (w, h) = (w as usize, h as usize);
        let mut pixels = vec![0; w * h];
        for &(py, px, size, attr) in parts {
            let (tw, th) = (tiles(size).0 * 8, tiles(size).1 * 8);
            for (cy, cx) in (0..th).flat_map(|cy| (0..tw).map(move |cx| (cy, cx))) {
                let c = number(art, size, attr, cx, cy);
                let across = (px - x) as usize + if attr & 0x800 != 0 { tw - 1 - cx } else { cx };
                let down = (py - y) as usize + if attr & 0x1000 != 0 { th - 1 - cy } else { cy };
                if c != 0 {
                    pixels[down * w + across] = GONE << 24 | colours[c];
                }
            }
        }
        Some((x, y, Arc::new(Frame { w, h, pixels })))
    }

    pub(crate) fn add(&mut self, art: &[u8], parts: Vec<Part>, colours: &[[u32; 64]; 2], (x, y, new): (i32, i32, Arc<Frame>), scene: usize, [alone, within]: [bool; 2]) {
        // for each colour number: how many pixels, and the new picture's colours there
        let mut sums = [[0u32; 4]; 64];
        let (mut full, mut size_was) = (0, 0);
        for &(py, px, size, attr) in &parts {
            let (w, h) = tiles(size);
            for i in 0..w * h * 64 {
                let (cx, cy) = (i % (w * 8), i / (w * 8));
                let c = number(art, size, attr, cx, cy);
                (full, size_was) = (full + (c != 0) as usize, size_was + 1);
                let across = px + if attr & 0x800 != 0 { w * 8 - 1 - cx } else { cx } as i32 - x;
                let down = py + if attr & 0x1000 != 0 { h * 8 - 1 - cy } else { cy } as i32 - y;
                if c != 0 && (0..new.w as i32).contains(&across) && (0..new.h as i32).contains(&down) {
                    let p = new.pixels[down as usize * new.w + across as usize];
                    if p >> 24 != 0 {
                        (0..3).for_each(|i| sums[c][i] += p >> (16 - 8 * i) & 255);
                        sums[c][3] += 1;
                    }
                }
            }
        }
        let uses: Vec<(usize, u32)> = (1..64).filter(|&c| sums[c][3] > 0).map(|c| (c, sums[c][3])).collect();
        // the scene's data doesn't always have the colours the game shows it in. Where it has none, or quite others, they're
        // taken to be about the new picture's
        let there: Vec<(usize, u32)> = uses.iter().map(|&(c, n)| (c, (0..3).fold(0, |o, i| o << 8 | sums[c][i] / n))).collect();
        let max = |c: u32| (c & 255).max(c >> 8 & 255).max(c >> 16 & 255);
        let fill = |mut own: [u32; 64], all: bool| {
            let own_as_it_is = own;
            for &(c, new) in &there {
                // a set can have a black or two, but not many
                let set: Vec<u32> = uses.iter().filter(|u| u.0 / 16 == c / 16).map(|u| own_as_it_is[u.0]).collect();
                let black = set.iter().filter(|&&c| c == 0).count();
                let unset = black == set.len() || black > 1 && black * 4 > set.len() && own[c] == 0 && max(new) > 0x40;
                if all || unset {
                    own[c] = new;
                }
            }
            own
        };
        let far = |own: &[u32; 64]| {
            let apart = |a: u32, b: u32| (0..3).map(|i| (a >> (8 * i) & 255).abs_diff(b >> (8 * i) & 255)).sum::<u32>() / 3;
            let (sum, n) = uses.iter().zip(&there).fold((0, 0), |(s, n), (u, t)| (s + apart(own[u.0], t.1) * u.1, n + u.1));
            sum > n * 33
        };
        let mut kinds = vec![colours.map(|own| fill(own, false))];
        if kinds[0].iter().any(far) {
            kinds.push(colours.map(|own| fill(own, true)));
        }
        let looks: Vec<u64> = parts.iter().map(|p| look(art, p.2, p.3)).collect();
        let Some(&first) = looks.first() else { return };
        let solid = |full: usize, of: usize| (of - full) * 5 <= of;
        let piece = solid(full, size_was) || solid(new.pixels.iter().filter(|&p| p >> 24 != 0).count(), new.pixels.len());
        let gone = new.pixels.iter().all(|p| p >> 24 <= GONE);
        let all = self.known.entry(first).or_default();
        for colours in kinds {
            match all.iter_mut().find(|k| (&k.parts, &k.looks, &k.colours, k.x, k.y, &k.new) == (&parts, &looks, &colours, x, y, &new)) {
                Some(k) => k.scenes.push(scene),
                None => all.push(Known { parts: parts.clone(), looks: looks.clone(), uses: uses.clone(), colours, x, y, new: new.clone(), piece, alone, within, gone, scenes: vec![scene] }),
            }
        }
    }

    /// Which of the game's things to draw others for, given the light on the background if that's another too.
    pub fn find(&mut self, sprites: &Sprites, art: &[u8], lines: &[(Line, Shape, usize)], behind: Option<Fade>) -> Vec<Swap> {
        // the list in the order it's drawn: down, right, size and attributes
        let mut list: Vec<Part> = Vec::with_capacity(64);
        let mut i = 0;
        for _ in 0..64 {
            let word = |o: usize| u16::from_be_bytes([sprites[i * 8 + o], sprites[i * 8 + o + 1]]);
            list.push(((word(0) & 0x3FF) as i32 - 128, (word(6) & 0x1FF) as i32 - 128, word(2) & 0x8F00, word(4)));
            i = (word(2) & 0x7F) as usize;
            if i == 0 || i >= 64 {
                break;
            }
        }
        let looks: Vec<u64> = list.iter().map(|p| look(art, p.2, p.3)).collect();
        // all that each could be, the longest only
        let matches: Vec<Vec<Match>> = (0..list.len()).map(|at| self.known.get(&looks[at]).map_or(Vec::new(), |k| matches(k, at, &list, &looks, lines))).collect();
        // what's on the screen together is from one scene: the one that has the most of it, in the nearest colours
        let mut scenes: HashMap<usize, f32> = HashMap::new();
        for all in &matches {
            let mut best: HashMap<usize, f32> = HashMap::new();
            for m in all {
                let v = m.known.parts.len() as f32 * (1.0 - m.off).max(0.0);
                for &scene in &m.known.scenes {
                    best.entry(scene).and_modify(|b| *b = b.max(v)).or_insert(v);
                }
            }
            best.iter().for_each(|(&s, v)| *scenes.entry(s).or_default() += v);
        }
        if let Some(v) = scenes.get_mut(&self.last) {
            *v += 0.5;
        }
        // the lowest number of those that have as much
        let mut order: Vec<(usize, f32)> = scenes.into_iter().collect();
        order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        // in black they could be any scene's
        let lit = matches.iter().flatten().any(|m| !m.dark && !m.known.gone);
        self.last = order.first().filter(|_| lit).map_or(0, |o| o.0);
        let rank = |m: &Match| order.iter().position(|o| m.known.scenes.contains(&o.0)).unwrap_or(usize::MAX);
        let mut found: Vec<(usize, Match)> = Vec::new();
        let mut next = 0;
        for (at, all) in matches.into_iter().enumerate() {
            let mut all: Vec<(usize, Match)> = all.into_iter().map(|m| (rank(&m), m)).collect();
            all.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.off.total_cmp(&b.1.off)));
            // when it's far from its colours in that scene but not in another's, it's as in the other's
            let far = all.first().is_some_and(|m| m.1.off >= LIMIT / 2.0);
            let i = all.iter().position(|m| far && m.1.off < LIMIT / 4.0).unwrap_or(0);
            if at >= next && i < all.len() {
                next = at + all[i].1.known.parts.len();
                found.push(all.swap_remove(i));
            }
        }
        found.retain(|m| !m.1.known.within || behind.is_some());
        // what's black stays black
        let mut swaps: Vec<Swap> = found.extract_if(.., |m| m.1.dark).map(|m| m.1.swap(&[[0; 256]; 3])).collect();
        // a piece goes with what it's a piece of: another of these, or the background
        let whole: Vec<(i32, i32, i32, i32)> = found.iter().filter(|m| !m.1.known.piece || m.1.lower).map(|m| m.1.edges()).collect();
        let apart = found.extract_if(.., |(_, m)| {
            let (l, t, r, b) = m.edges();
            m.known.piece && !m.lower && (behind.is_some() || !m.known.alone) && !whole.iter().any(|w| w.0 <= l && w.1 <= t && w.2 >= r && w.3 >= b)
        });
        for (_, m) in apart {
            // when only the piece changes colour it's by itself, and can't be told
            let lit = |l: &Fade| m.colours.iter().any(|c| (0..3).any(|i| (art::through(c.0, l) >> (8 * i) & 255).abs_diff(c.0 >> (8 * i) & 255) > 8));
            if let Some(light) = behind.filter(|l| lit(l) || art::misfit_of(&m.colours, l) < LIMIT) {
                swaps.push(m.swap(&light));
            }
        }
        // and it's all in one light. What isn't, such as something that flashes, stays as it is, as it can't be told what
        // the other's colours would be
        while let Some(&(scene, Match { lower, .. })) = found.first() {
            let mut same: Vec<Match> = found.extract_if(.., |m| (m.0, m.1.lower) == (scene, lower)).map(|m| m.1).collect();
            let first = light(&same);
            let odd: Vec<Match> = same.extract_if(.., |m| art::misfit_of(&m.colours, &first) >= LIMIT).collect();
            let common = light(&same);
            for m in same.iter().chain(&odd) {
                if art::misfit_of(&m.colours, &common) < LIMIT {
                    swaps.push(m.swap(&common));
                } else if m.off < LIMIT / 2.0 {
                    // one that comes up as another goes has a light of its own
                    swaps.push(m.swap(&light(std::slice::from_ref(m))));
                }
            }
        }
        let free = |swaps: &[Swap], from: usize, n: usize| swaps.iter().all(|s| s.first + s.count <= from || s.first >= from + n);
        // when the rest changes too it's the light that did, as in lightning
        let now = lines.get(70).map(|l| l.0.colours);
        let steady = |list: &[Part]| {
            let own = |c: usize| list.iter().any(|p| (p.3 >> 13 & 3) as usize == c / 16);
            now.zip(self.colours).is_some_and(|(a, b)| (0..64).all(|c| a[c] == b[c] || own(c)))
        };
        let mut still = Vec::new();
        for k in std::mem::take(&mut self.kept).into_iter().filter(|k| k.age < KEEP) {
            let n = k.looks.len();
            let near = |p: &Part| (p.1 - k.at.0).abs() <= 8 && (p.0 - k.at.1).abs() <= 8;
            if let Some(first) = (0..(list.len() + 1).saturating_sub(n)).find(|&i| looks[i..i + n] == k.looks && near(&list[i]) && free(&swaps, i, n) && steady(&list[i..i + n])) {
                let at = (list[first].1, list[first].0);
                let swap = Swap { first, x: k.swap.x + at.0 - k.at.0, y: k.swap.y + at.1 - k.at.1, ..k.swap };
                swaps.push(swap.clone());
                still.push(Kept { at, swap, age: k.age + 1, ..k });
            }
        }
        let told = swaps.len() - still.len();
        self.colours = now;
        // black is no light to show it in once there's one
        self.kept = swaps[..told].iter().filter(|s| *s.light != [[0; 256]; 3]).map(|s| Kept { looks: looks[s.first..s.first + s.count].to_vec(), at: (list[s.first].1, list[s.first].0), swap: s.clone(), age: 0 }).chain(still).collect();
        swaps
    }
}

/// The frames that the sprites from `at` on are, of those with the most of them.
fn matches<'a>(known: &'a [Known], at: usize, list: &[Part], looks: &[u64], lines: &[(Line, Shape, usize)]) -> Vec<Match<'a>> {
    let (list, looks) = (&list[at..], &looks[at..]);
    let mut found: Vec<Match> = Vec::new();
    for k in known {
        let n = k.parts.len();
        if n > list.len() || k.looks != looks[..n] || found.first().is_some_and(|f| f.known.parts.len() > n) {
            continue;
        }
        // the whole object can be turned, and with it each sprite and where it is
        let turn = (list[0].3 ^ k.parts[0].3) & 0x1800;
        let turned = (turn & 0x800 != 0, turn & 0x1000 != 0);
        let place = |&(y, x, size, _): &Part| {
            let (w, h) = tiles(size);
            (if turned.1 { -y - h as i32 * 8 } else { y }, if turned.0 { -x - w as i32 * 8 } else { x })
        };
        let (y, x) = place(&k.parts[0]);
        let (oy, ox) = (list[0].0 - y, list[0].1 - x);
        let same = k.parts.iter().zip(list).all(|(p, s)| {
            let (y, x) = place(p);
            (s.0, s.1, s.2) == (oy + y, ox + x, p.2) && (s.3 ^ p.3) & 0x1800 == turn
        });
        if !same {
            continue;
        }
        // the game can have put its colours in another set of 16
        let mut sets = [0, 1, 2, 3];
        k.parts.iter().zip(list).for_each(|(p, s)| sets[(p.3 >> 13 & 3) as usize] = (s.3 >> 13 & 3) as usize);
        let (w, h) = (k.new.w as i32, k.new.h as i32);
        let y = oy + if turned.1 { -k.y - h } else { k.y };
        let x = ox + if turned.0 { -k.x - w } else { k.x };
        let middle = (y + h / 2).clamp(0, H as i32 - 1) as usize;
        let Some((line, ..)) = lines.get(middle) else { continue };
        let lower = middle >= LOWER;
        let mut colours: Vec<(u32, u32, u32)> = k.uses.iter().map(|&(c, n)| (k.colours[lower as usize][c], line.colours[sets[c / 16] * 16 + c % 16], n)).collect();
        let dark = colours.iter().all(|c| c.1 == 0);
        // one or two that the game changes by itself, such as a lamp's, say nothing of the light. Nor does black that's
        // still black
        let changed = colours.iter().filter(|c| c.0 != c.1).count();
        if k.gone {
            colours.clear();
        } else if changed * 4 <= colours.iter().filter(|c| c.0 != 0).count() {
            colours.retain(|c| c.0 == c.1);
        }
        let off = if dark || colours.iter().all(|c| c.0 == c.1) { 0.0 } else { art::misfit_of(&colours, &art::fade_of(&colours)) };
        if found.first().is_some_and(|f| f.known.parts.len() < n) {
            found.clear();
        }
        found.push(Match { known: k, first: at, x, y, turned, front: list[0].3 & 0x8000 != 0, lower, colours, off, dark });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::W;

    /// Two sprites side by side, 8x8 and 16x8, in the second set of colours, and a picture for them that's clear on the left
    /// and below a line.
    fn moving(art: &mut [u8], to: usize) -> Moving {
        for (i, b) in art[32..32 * 4].iter_mut().enumerate() {
            // clear below that line, too
            *b = if i % 32 / 4 >= to { 0 } else { [0x12, 0x33, 0x21, 0x13][i % 4] + (i / 32) as u8 };
        }
        let mut colours = [0; 64];
        (0..16).for_each(|c| colours[16 + c] = 0x101010 * c as u32);
        let mut m = Moving::default();
        let pixels = (0..24 * 8).map(|i| if i % 24 == 0 || i / 24 >= to as u32 { 0 } else { 0xFF000000 | i }).collect();
        m.add(art, vec![(-4, -12, 0, 0x2001), (-4, -4, 0x400, 0x2002)], &[colours; 2], (-12, -4, Arc::new(Frame { w: 24, h: 8, pixels })), 1, [false; 2]);
        m
    }

    fn list(sprites: &[(u16, u16, u16, u16)]) -> Sprites {
        let mut s = [0u8; std::mem::size_of::<Sprites>()];
        for (i, &(y, size, attr, x)) in sprites.iter().enumerate() {
            let link = if i + 1 < sprites.len() { i as u16 + 1 } else { 0 };
            for (j, w) in [y + 128, size << 8 | link, attr, x + 128].iter().enumerate() {
                s[i * 8 + j * 2..][..2].copy_from_slice(&w.to_be_bytes());
            }
        }
        s
    }

    fn lines(dim: u32) -> Vec<(Line, Shape, usize)> {
        let mut line = Line { shown: true, lift: [0; 2], slide: [0; 2], colours: [0; 64] };
        (0..16).for_each(|c| line.colours[16 + c] = 0x101010 * (c as u32 * dim / 4));
        vec![(line, Shape::Tall, 0); H]
    }

    #[test]
    fn a_frame_is_known_wherever_it_is_and_whichever_way_round() {
        let mut art = vec![0; 0x10000];
        let mut m = moving(&mut art, 5);
        // another sprite in front, then the two
        let found = m.find(&list(&[(9, 0, 0x2005, 9), (46, 0, 0x2001, 88), (46, 4, 0x2002, 96)]), &art, &lines(4), None);
        assert_eq!(found.iter().map(|s| (s.first, s.count, s.x, s.y)).collect::<Vec<_>>(), [(1, 2, 88, 46)]);
        assert_eq!((found[0].pixel(88, 46), found[0].pixel(89, 46), found[0].pixel(89, 54)), (None, Some(1), None));
        // turned, the first is on the right
        let found = m.find(&list(&[(46, 0, 0x2801, 104), (46, 4, 0x2802, 88)]), &art, &lines(4), None);
        assert_eq!((found[0].x, found[0].turned, found[0].pixel(110, 46), found[0].pixel(111, 46)), (88, (true, false), Some(1), None));
        // apart, or one of them gone, it's something else
        assert!(m.find(&list(&[(46, 0, 0x2001, 88), (46, 4, 0x2002, 97)]), &art, &lines(4), None).is_empty());
        assert!(m.find(&list(&[(46, 0, 0x2001, 88)]), &art, &lines(4), None).is_empty());
        // as it is when its art isn't there
        art[32..64].fill(0);
        assert!(m.find(&list(&[(46, 0, 0x2001, 88), (46, 4, 0x2002, 96)]), &art, &lines(4), None).is_empty());
    }

    #[test]
    fn a_piece_of_the_background_goes_with_it() {
        let mut art = vec![0; 0x10000];
        let mut m = moving(&mut art, 8);
        let sprites = list(&[(46, 0, 0x2001, 88), (46, 4, 0x2002, 96)]);
        assert!(m.find(&sprites, &art, &lines(4), None).is_empty());
        let mut light: Fade = [std::array::from_fn(|i| i as u8); 3];
        assert_eq!(m.find(&sprites, &art, &lines(4), Some(light))[0].pixel(89, 46), Some(1));
        // changing by itself, it's the game's after a moment; with the background, it's in the same light
        (0..KEEP).for_each(|_| assert_eq!(m.find(&sprites, &art, &lines(1), Some(light)).len(), 1));
        assert!(m.find(&sprites, &art, &lines(1), Some(light)).is_empty());
        light = light.map(|l| l.map(|v| v / 4));
        assert_eq!(m.find(&sprites, &art, &lines(1), Some(light))[0].pixel(100, 46), Some(3));
    }

    #[test]
    fn a_frame_in_other_colours_does_not_show_the_games_own() {
        let mut art = vec![0; 0x10000];
        let mut m = moving(&mut art, 5);
        let at = |x| list(&[(46, 0, 0x2001, x), (46, 4, 0x2002, x + 8)]);
        let mut wrong = lines(4);
        wrong.iter_mut().for_each(|l| (17..32).for_each(|c| l.0.colours[c] = if c % 2 == 0 { 0xFF0000 } else { 0x00FF00 }));
        // nothing to keep yet
        assert!(m.find(&at(88), &art, &wrong, None).is_empty());
        m.find(&at(88), &art, &lines(4), None);
        // it goes with the sprites, but not to others further off, and not for long
        let kept = m.find(&at(90), &art, &wrong, None);
        assert_eq!(kept.iter().map(|s| (s.first, s.count, s.x, s.y)).collect::<Vec<_>>(), [(0, 2, 90, 46)]);
        assert_eq!(kept[0].pixel(91, 46), Some(1));
        assert_eq!(m.find(&at(90), &art, &wrong, None).len(), 1);
        assert!(m.find(&at(90), &art, &wrong, None).is_empty());
        m.find(&at(88), &art, &lines(4), None);
        assert!(m.find(&at(120), &art, &wrong, None).is_empty());
        // nor when the rest changes with it, as it does in lightning
        m.find(&at(88), &art, &lines(4), None);
        wrong.iter_mut().for_each(|l| l.0.colours[40] = 0x123456);
        assert!(m.find(&at(88), &art, &wrong, None).is_empty());
        // nor when it was only black
        m.find(&at(88), &art, &lines(0), None);
        let mut lit = lines(0);
        lit.iter_mut().for_each(|l| (17..32).for_each(|c| l.0.colours[c] = if c % 2 == 0 { 0xFF0000 } else { 0x00FF00 }));
        assert!(m.find(&at(88), &art, &lit, None).is_empty());
    }

    #[test]
    fn the_new_picture_fades_with_the_game() {
        let mut art = vec![0; 0x10000];
        let mut m = moving(&mut art, 5);
        let sprites = list(&[(46, 0, 0x2001, 88), (46, 4, 0x2002, 96)]);
        let black = m.find(&sprites, &art, &lines(0), None);
        assert_eq!(black[0].pixel(89, 46), Some(0));
    }

    #[test]
    fn it_is_black_when_the_game_is_though_the_scene_has_none_of_its_colours() {
        let mut art = vec![0; 0x10000];
        moving(&mut art, 5);
        // the data has only one, which isn't one of the sprites'
        let mut colours = [0; 64];
        colours[31] = 0x242424;
        let mut m = Moving::default();
        let new = Frame { w: 24, h: 8, pixels: (0..24 * 8).map(|i| if i % 3 == 0 { 0 } else { 0xFFC0A080 }).collect() };
        m.add(&art, vec![(0, 0, 0, 0x2001), (0, 8, 0x400, 0x2002)], &[colours; 2], (0, 0, Arc::new(new)), 1, [false; 2]);
        let sprites = list(&[(46, 0, 0x2001, 88), (46, 4, 0x2002, 96)]);
        assert_eq!(m.find(&sprites, &art, &lines(0), None)[0].pixel(89, 46), Some(0));
        let mut lit = lines(4);
        lit.iter_mut().for_each(|l| l.0.colours[17..32].fill(0xC0A080));
        assert_eq!(m.find(&sprites, &art, &lit, None)[0].pixel(89, 46), Some(0xC0A080));
    }

    #[test]
    fn it_is_drawn_in_its_own_place_among_the_sprites() {
        let mut art = vec![0; 0x10000];
        let mut m = moving(&mut art, 5);
        // a solid sprite of the game's own is in front of the picture's left part
        art[5 * 32..6 * 32].fill(0x11);
        let sprites = list(&[(46, 0, 0x2005, 88), (46, 0, 0x2001, 88), (46, 4, 0x2002, 96)]);
        let mut p = crate::stage::Picture::default();
        p.lines = lines(4);
        p.sprites.push((0, sprites));
        let (mut numbers, mut painted) = (vec![0; W * H], vec![0; W * H]);
        assert!(p.numbers(&mut art.clone(), &mut numbers, &mut painted, |s, a, l| m.find(s, a, l, None)));
        let at = |x| 46 * W + x;
        assert_eq!((painted[at(90)], painted[at(96)], painted[at(111)]), (0x101010, 8, 23));
        assert!(numbers[at(88)..at(112)].iter().all(|&n| n == art::SPRITE));
        // with nothing to put in place, it's as the game has it
        assert!(!p.numbers(&mut art.clone(), &mut numbers, &mut painted, |_, _, _| Vec::new()));
        let mut plain = vec![0; W * H];
        p.paint(&mut art.clone(), &mut plain);
        assert!(plain == painted);
    }

    #[test]
    fn every_line_of_the_table_can_be_read() {
        for line in TABLE.lines() {
            let w: Vec<&str> = line.split(' ').collect();
            assert!(w.len() > 8 && [1, 3, 4, 6, 7].iter().all(|&i| w[i].parse::<i32>().is_ok()) && [2, 5].iter().all(|&i| usize::from_str_radix(w[i], 16).is_ok()), "{line}");
            assert!(w[8..].iter().all(|f| f.split(':').all(|n| n.parse::<usize>().is_ok())), "{line}");
        }
    }
}
