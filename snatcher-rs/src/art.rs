//! Replacement backgrounds: pictures from the `art` folder beside the disc image, drawn at the window's own size in
//! place of the game's, beneath its characters and text.
//!
//! Each is two files. `name.original.png` says which background it's for: 256 x 224, with the game's colour numbers and
//! colours as its palette, and 255 wherever isn't part of it. `name.png` is the new picture, of any size, for the
//! smallest rectangle that holds all of the original.

use crate::picture::Rect;
use crate::stage::{H, W};
use std::path::Path;
use std::sync::Arc;

/// Where a sprite shows, among the colour numbers of a frame.
pub const SPRITE: u8 = 254;
/// Not part of the background, in an original.
pub const OUTSIDE: u8 = 255;
/// The top byte of a pixel that is the replaced background's, from here until it reaches the window. Each more than 1
/// halves the light.
const MARK: u32 = 1 << 24;

/// A pixel with its light halved `by` times, for behind a menu.
pub fn dim(p: u32, by: u32) -> u32 {
    let mark = if p < MARK { 0 } else { (p >> 24) + by };
    mark << 24 | (p & 0xFF_FFFF) >> by & (0xFF >> by) * 0x01_0101
}

pub struct Art {
    original: Arc<Vec<u8>>,
    /// some of its pixels, from all over, to tell quickly that it's not the one on show
    probes: Vec<usize>,
    colours: [u32; 64],
    /// the colours that make up a fair share of the original, and how many pixels of each
    main: Vec<(usize, u32)>,
    /// the rectangle of the game's picture that the new one covers
    area: Rect,
    pub(crate) new: Vec<u32>,
    w: usize,
    h: usize,
    /// the new picture is only the original
    pub same: bool,
    /// one step of a shine, which a fade can come to look like
    pub shines: bool,
    /// the game shows it with interference, for `find_torn`
    pub tears: bool,
    /// its red, green and blue fade as one, as some alone tell too little
    pub even: bool,
}

/// What the game has made of a background's colours, a table for each of red, green and blue.
pub type Fade = [[u8; 256]; 3];

fn channel(c: u32, i: usize) -> i32 {
    (c >> (16 - 8 * i) & 255) as i32
}

pub fn through(c: u32, fade: &Fade) -> u32 {
    (0..3).fold(0, |o, i| o << 8 | fade[i][channel(c, i) as usize] as u32)
}

fn read_png(path: &Path, indexed: bool) -> Option<(png::OutputInfo, Vec<u8>, Vec<u8>)> {
    let mut d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    d.set_transformations(if indexed { png::Transformations::IDENTITY } else { png::Transformations::normalize_to_color8() });
    let mut r = d.read_info().ok()?;
    if r.info().width.max(r.info().height) > 16384 {
        return None;
    }
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let palette = r.info().palette.as_ref().map(|p| p.to_vec()).unwrap_or_default();
    Some((info, buf, palette))
}

/// All of a folder's, those that can't be read left out.
pub fn load(folder: &Path) -> Vec<Arc<Art>> {
    let Ok(files) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut names: Vec<_> = files.flatten().filter_map(|f| f.file_name().to_str()?.strip_suffix(".original.png").map(String::from)).collect();
    names.sort();
    names.iter().filter_map(|n| read(folder, n)).map(Arc::new).collect()
}

fn read(folder: &Path, name: &str) -> Option<Art> {
    let (i, original, palette) = read_png(&folder.join(format!("{name}.original.png")), true)?;
    if (i.width as usize, i.height as usize, i.color_type, i.bit_depth) != (W, H, png::ColorType::Indexed, png::BitDepth::Eight) || palette.len() < 192 {
        return None;
    }
    let colours = std::array::from_fn(|c| (palette[c * 3] as u32) << 16 | (palette[c * 3 + 1] as u32) << 8 | palette[c * 3 + 2] as u32);
    let (i, p, _) = read_png(&folder.join(format!("{name}.png")), false)?;
    let n = i.color_type.samples();
    // one channel is grey, with or without a second for how solid it is
    let new = p.chunks_exact(n).map(|p| if n < 3 { p[0] as u32 * 0x10101 } else { (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32 }).collect();
    Art::new(original, colours, new, i.width as usize, i.height as usize)
}

impl Art {
    pub fn new(original: Vec<u8>, colours: [u32; 64], new: Vec<u32>, w: usize, h: usize) -> Option<Art> {
        let inside = |i: &usize| original[*i] < 64;
        let (mut x0, mut y0, mut x1, mut y1, mut n) = (W, H, 0, 0, 0);
        let mut uses = [0u32; 64];
        for i in (0..W * H).filter(inside) {
            (x0, y0, x1, y1, n) = (x0.min(i % W), y0.min(i / W), x1.max(i % W + 1), y1.max(i / W + 1), n + 1);
            uses[original[i] as usize] += 1;
        }
        if n == 0 || w == 0 || h == 0 || new.len() != w * h {
            return None;
        }
        // not a small lamp's, which can blink while the rest stays as it is
        let sharing = |part: u32| (1..64).filter(|&c| uses[c] * part >= n).map(|c| (c, uses[c])).collect::<Vec<_>>();
        let main = Some(sharing(50)).filter(|m| !m.is_empty()).unwrap_or_else(|| sharing(200));
        let own: Vec<usize> = (0..W * H).filter(|&i| telling(original[i])).collect();
        let probes = own.iter().copied().step_by((own.len() / 400).max(1)).collect();
        let same = (w, h) == (x1 - x0, y1 - y0) && (0..w * h).all(|i| colours.get(original[(y0 + i / w) * W + x0 + i % w] as usize) == Some(&new[i]));
        Some(Art { original: original.into(), probes, colours, main, area: Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }, new, w, h, same, shines: false, tears: false, even: false })
    }

    /// The same drawing at a step of a shine: other colours, and another new picture of the same size.
    pub fn step(&self, colours: [u32; 64], new: Vec<u32>) -> Art {
        Art { original: self.original.clone(), probes: self.probes.clone(), colours, main: self.main.clone(), area: self.area, new, w: self.w, h: self.h, same: false, shines: true, tears: false, even: false }
    }

    /// Its colour numbers with those of a frame where it's `up` lines higher.
    fn beside<'a>(&'a self, numbers: &'a [u8], up: isize) -> impl Iterator<Item = (u8, usize)> + 'a {
        let by = up * W as isize;
        self.original.iter().enumerate().filter_map(move |(i, &o)| Some((o, i.checked_add_signed(-by).filter(|&i| i < numbers.len())?)))
    }

    /// How much of the background is on show, of what no sprite covers, from 0 to 1, and in how many pixels. `numbers` has
    /// every pixel's colour number, or `SPRITE`.
    fn likeness(&self, numbers: &[u8], up: isize) -> (f32, u32) {
        alike(self.beside(numbers, up).map(|(o, i)| (o, numbers[i])))
    }

    /// Whether it could be on show, going by a few of its pixels.
    fn likely(&self, numbers: &[u8], up: isize) -> bool {
        let by = up * W as isize;
        alike(self.probes.iter().filter_map(|&i| Some((self.original[i], *numbers.get(i.checked_add_signed(-by)?)?)))).0 > 0.7
    }

    /// Where it is, of `ups`, going by all its pixels or a few: how many of them are the same there, and of how many that the
    /// frame has something at. For a picture that moves, and can be mostly hidden.
    pub fn place(&self, numbers: &[u8], ups: std::ops::RangeInclusive<isize>, few: bool) -> Option<(u32, u32, isize)> {
        ups.map(|up| {
            let by = up * W as isize;
            let count = |(same, all), i: usize| match i.checked_add_signed(-by).and_then(|i| numbers.get(i)) {
                Some(&n) if telling(n) => (same + (n == self.original[i]) as u32, all + 1),
                _ => (same, all),
            };
            let (same, all) = if few { self.probes.iter().copied().fold((0, 0), count) } else { (0..W * H).filter(|&i| telling(self.original[i])).fold((0, 0), count) };
            (same, all, up)
        }).max_by_key(|p| p.0)
    }

    /// The original's colour number at a place on the screen.
    pub fn number(&self, i: usize) -> u8 {
        self.original[i]
    }

    /// How near the game's colours are to the original's, whatever their brightness: 1 if they're the same or it's dark.
    pub fn same_light(&self, now: &[u32; 64]) -> f32 {
        self.alike(now, self.main.iter().copied())
    }

    /// How near these of the colours are, each with how much it counts.
    fn alike(&self, now: &[u32; 64], which: impl Iterator<Item = (usize, u32)>) -> f32 {
        let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
        for (c, uses) in which {
            for i in 0..3 {
                let (a, b) = (channel(self.colours[c], i) as f32, channel(now[c], i) as f32);
                (ab, aa, bb) = (ab + a * b * uses as f32, aa + a * a * uses as f32, bb + b * b * uses as f32);
            }
        }
        if bb == 0.0 { 1.0 } else if aa == 0.0 { 0.0 } else { ab / (aa * bb).sqrt() }
    }

    /// Its main colours, what they are now, and how many pixels have them.
    fn changes(&self, now: &[u32; 64]) -> Vec<(u32, u32, u32)> {
        self.main.iter().map(|&(c, uses)| (self.colours[c], now[c], uses)).collect()
    }

    pub fn misfit(&self, now: &[u32; 64], fade: &Fade) -> f32 {
        misfit_of(&self.changes(now), fade)
    }

    /// Whether the game's colours are its own at some step of a fade. Each of red, green and blue may fade by itself for this.
    pub fn fits(&self, now: &[u32; 64]) -> bool {
        let main = self.changes(now);
        misfit_of(&main, &fade_of(&main)) < 0.15
    }

    pub fn fade(&self, now: &[u32; 64]) -> Fade {
        let main = self.changes(now);
        let own = fade_of(&main);
        if self.even {
            let one = fade_of(&main.iter().flat_map(|&(a, b, n)| (0..3).map(move |i| (channel(a, i) as u32 * 0x10101, channel(b, i) as u32 * 0x10101, n))).collect::<Vec<_>>());
            if misfit_of(&main, &one) < misfit_of(&main, &own) + 0.05 {
                return one;
            }
        }
        own
    }

    /// The game's colours are the scene's, whatever their brightness, and not only the background's: two scenes can have the
    /// same background and differ in what's on it. The first few are the text's.
    fn same_scene(&self, now: &[u32; 64]) -> bool {
        self.alike(now, (7..64).map(|c| (c, 1))) > 0.98
    }

    fn torn(&self, numbers: &[u8]) -> Option<Tear> {
        let mut tear = [None; H];
        let (mut told, mut there) = (0, 0);
        for y in self.area.y..self.area.y + self.area.h {
            let (own, now) = (&self.original[y * W..][..W], &numbers[y * W..][..W]);
            let own: Vec<(usize, u8)> = (self.area.x..self.area.x + self.area.w).map(|x| (x, own[x])).filter(|p| telling(p.1)).collect();
            // too little on it to go by
            if own.len() < 24 {
                tear[y] = Some(0);
                continue;
            }
            told += 1;
            // where it is, then a little either way
            tear[y] = (0..=16i8).flat_map(|s| [s, -s]).find(|&s| {
                let pairs = || own.iter().filter_map(|&(x, o)| Some((o, *now.get(x.checked_add_signed(s as isize)?)?))).filter(|p| p.1 != SPRITE);
                let n = pairs().count();
                n >= 24 && pairs().filter(|p| p.0 == p.1).count() * 10 > n * 8
            });
            there += tear[y].is_some() as usize;
        }
        (there * 8 >= told && there >= 8 && tear[self.area.y..self.area.y + self.area.h].iter().any(|t| *t != Some(0))).then_some(tear)
    }

    /// `mark` for a torn picture.
    pub fn mark_torn(&self, numbers: &[u8], tear: &Tear, frame: &mut [u32]) {
        for y in 0..H {
            let Some(s) = tear[y] else { continue };
            for x in 0..W {
                let i = y * W + x;
                if x.checked_add_signed(-s as isize).filter(|x| *x < W).is_some_and(|x| self.original[y * W + x] == numbers[i]) {
                    frame[i] |= MARK;
                }
            }
        }
    }

    /// Marks the pixels of `frame` that are the background's.
    pub fn mark(&self, numbers: &[u8], up: isize, frame: &mut [u32]) {
        for (o, i) in self.beside(numbers, up) {
            if o == numbers[i] {
                frame[i] |= MARK;
            }
        }
    }

    /// The new picture at another size, each pixel the average of what it covers.
    fn sized(&self, w: usize, h: usize) -> Vec<u32> {
        let span = |i: usize, to: usize, from: usize| (i * from / to, ((i + 1) * from).div_ceil(to).max(i * from / to + 1).min(from));
        let mut out = vec![0; w * h];
        let line = |y: usize, out: &mut [u32]| {
            let (y0, y1) = span(y, h, self.h);
            for (x, out) in out.iter_mut().enumerate() {
                let (x0, x1) = span(x, w, self.w);
                let mut s = [0u32; 3];
                for row in self.new[y0 * self.w..y1 * self.w].chunks_exact(self.w) {
                    for &p in &row[x0..x1] {
                        (0..3).for_each(|i| s[i] += channel(p, i) as u32);
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as u32;
                *out = s.iter().fold(0, |o, v| o << 8 | (v + n / 2) / n);
            }
        };
        // one that scrolls is a new one every frame, though a small one isn't worth the threads
        let threads = if w * h < 200_000 { 1 } else { std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8) };
        let per = h.div_ceil(threads).max(1);
        std::thread::scope(|s| {
            for (t, rows) in out.chunks_mut(per * w.max(1)).enumerate() {
                let line = &line;
                s.spawn(move || rows.chunks_mut(w).enumerate().for_each(|(y, row)| line(t * per + y, row)));
            }
        });
        out
    }
}

/// How far the game's colours are from any that `fade` can make of the original's, as a share of how bright they are. A
/// fade or a red lamp is near 0; greys for a picture that has colours aren't.
pub fn misfit_of(colours: &[(u32, u32, u32)], fade: &Fade) -> f32 {
    let (mut off, mut all) = (0.0, 0.0);
    for &(was, now, uses) in colours {
        let made = through(was, fade);
        for i in 0..3 {
            let (a, b) = (channel(made, i) as f32, channel(now, i) as f32);
            (off, all) = (off + (a - b) * (a - b) * uses as f32, all + b * b * uses as f32);
        }
    }
    if all == 0.0 { 0.0 } else { (off / all).sqrt() }
}

/// The fade the game is at, or its change of light, from what has become of each of the original's colours.
pub fn fade_of(colours: &[(u32, u32, u32)]) -> Fade {
    let mut fade = [[0; 256]; 3];
    let mut tops = [0; 3];
    for i in 0..3 {
        // each brightness the original has, what the game shows for it now, and how much of the picture that is
        let mut points: Vec<(i32, f32, f32)> = colours.iter().map(|&(was, now, uses)| (channel(was, i), channel(now, i) as f32, uses as f32)).collect();
        points.sort_by_key(|p| p.0);
        points.dedup_by(|b, a| {
            let same = a.0 == b.0;
            if same {
                *a = (a.0, (a.1 * a.2 + b.1 * b.2) / (a.2 + b.2), a.2 + b.2);
            }
            same
        });
        // colours can change apart from each other, but a brighter one mustn't come out darker than a darker one
        let mut runs: Vec<(f32, f32, usize)> = Vec::new();
        for &(_, y, n) in &points {
            runs.push((y, n, 1));
            while let [.., a, b] = runs[..] && a.0 > b.0 {
                runs.truncate(runs.len() - 2);
                runs.push(((a.0 * a.1 + b.0 * b.1) / (a.1 + b.1), a.1 + b.1, a.2 + b.2));
            }
        }
        let level = runs.iter().flat_map(|r| std::iter::repeat_n(r.0, r.2));
        let mut line: Vec<(f32, f32)> = points.iter().zip(level).map(|(p, y)| (p.0 as f32, y)).collect();
        // the new picture can be darker and brighter than the original: black goes up only with its darkest, all the
        // way when that's white, and white comes down with its brightest
        let (x, y) = line.first().copied().unwrap_or((0.0, 0.0));
        if x > 0.0 {
            line.insert(0, (0.0, (y * (y - x) / (255.0 - x).max(1.0)).max(0.0)));
        }
        let (x, y) = line.last().copied().unwrap_or((0.0, 0.0));
        tops[i] = x as i32;
        if x < 255.0 {
            line.push((255.0, if y < x { 255.0 * y / x } else { 255.0 }));
        }
        for w in line.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            for v in x0 as usize..=x1 as usize {
                fade[i][v] = (y0 + (y1 - y0) * (v as f32 - x0) / (x1 - x0)).round() as u8;
            }
        }
    }
    // an original with none of a colour says nothing about it: it goes the way of the brightest
    let best = (0..3).max_by_key(|&i| tops[i]).unwrap_or(0);
    for i in (0..3).filter(|&i| tops[i] == 0) {
        fade[i] = fade[best];
    }
    fade
}

/// Clear and black are the same in every picture, so they tell nothing.
fn telling(o: u8) -> bool {
    o < 64 && o & 15 != 0
}

/// How many pairs of an original's colour number and the frame's are the same, as a share of those no sprite covers. None
/// if too few are left.
fn alike(pairs: impl Iterator<Item = (u8, u8)>) -> (f32, u32) {
    let (mut same, mut all, mut own) = (0, 0, 0);
    for (o, n) in pairs.filter(|p| telling(p.0)) {
        own += 1;
        all += (n != SPRITE) as u32;
        same += (o == n) as u32;
    }
    if all * 5 < own || all == 0 { (0.0, 0) } else { (same as f32 / all as f32, same) }
}

/// The one that's on show, and how many lines higher than the original: the most alike, the most of it if there are equals,
/// the nearest in colour of those, the one with a scene's other colours too, and `last` if that's as good. One that's half changed isn't it: the rest of the game's picture would show among the new
/// one's. The game shakes a picture by moving it one line and back.
pub fn find(all: &[Arc<Art>], last: Option<&Arc<Art>>, numbers: &[u8], colours: &[u32; 64]) -> Option<(Arc<Art>, isize)> {
    [0, 1, -1].into_iter().find_map(|up| {
        // those of one drawing come together, and are as alike as each other
        let mut known: Option<(&Arc<Vec<u8>>, (f32, u32))> = None;
        let mut score = |a| {
            let a: &Arc<Art> = a;
            let s = known.filter(|k| Arc::ptr_eq(k.0, &a.original)).map_or_else(|| if a.likely(numbers, up) { a.likeness(numbers, up) } else { (0.0, 0) }, |k| k.1);
            known = Some((&a.original, s));
            s
        };
        // the last of equals is taken
        let best = all.iter().chain(last).map(|a| (score(a), a)).filter(|a| a.0.0 > 0.85).max_by(|(a, x), (b, y)| {
            a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then_with(|| x.same_light(colours).total_cmp(&y.same_light(colours))).then_with(|| x.same_scene(colours).cmp(&y.same_scene(colours)))
        });
        // a step of a shine that's only getting darker is still that step, unless the colours are another's exactly
        let kept = |b: &Arc<Art>| last.filter(|l| l.shines && Arc::ptr_eq(&l.original, &b.original) && b.same_light(colours) < 0.9999 && l.misfit(colours, &l.fade(colours)) < 0.01);
        let best = best.map(|b| (b.0, kept(b.1).unwrap_or(b.1)));
        best.map(|a| (a.1.clone(), up))
    })
}

/// How far to the right each line of a torn picture is, or `None` for one that's all interference.
pub type Tear = [Option<i8>; H];

/// The one that's on show through a bad line, when `find` knows none: the game slides whole lines of the picture sideways,
/// and draws noise over others. At least an eighth of its lines have to be there, and some of them slid or noise.
pub fn find_torn(all: &[Arc<Art>], numbers: &[u8], colours: &[u32; 64]) -> Option<(Arc<Art>, Arc<Tear>)> {
    all.iter().filter(|a| a.tears && a.same_light(colours) > 0.995).find_map(|a| Some((a.clone(), Arc::new(a.torn(numbers)?))))
}

/// A frame's replaced background.
#[derive(Clone)]
pub struct Shown {
    pub art: Arc<Art>,
    pub fade: Fade,
    /// how many of the game's pixels higher than the original it is: by the game, and then by this program
    pub up: isize,
    pub raised: usize,
    /// only when its lines have come apart
    pub tear: Option<Arc<Tear>>,
}

impl Shown {
    /// How far line `y` of the game's picture has slid to the right.
    fn slid(&self, y: usize) -> isize {
        self.tear.as_ref().and_then(|t| *t.get(y + self.raised)?).unwrap_or(0) as isize
    }
}

impl PartialEq for Shown {
    fn eq(&self, o: &Shown) -> bool {
        Arc::ptr_eq(&self.art, &o.art) && self.fade == o.fade && self.up == o.up && self.raised == o.raised && self.tear == o.tear
    }
}

/// Draws replaced backgrounds, keeping the last one at the size it was needed.
#[derive(Default)]
pub struct Painter {
    kept: Option<(Arc<Art>, usize, usize, Vec<u32>)>,
}

impl Painter {
    fn at_size(&mut self, art: &Arc<Art>, w: usize, h: usize) -> &[u32] {
        if !self.kept.as_ref().is_some_and(|k| Arc::ptr_eq(&k.0, art) && (k.1, k.2) == (w, h)) {
            self.kept = Some((art.clone(), w, h, art.sized(w, h)));
        }
        &self.kept.as_ref().unwrap().3
    }

    /// Onto the finished window, `dw` wide, with the game's picture at `r`: wherever `frame` is marked.
    pub fn paint(&mut self, buf: &mut [u32], dw: usize, r: Rect, frame: &[u32], shown: &Shown, brightness: u32) {
        let a = shown.art.area;
        let (w, h) = ((a.w * r.w).div_ceil(W), (a.h * r.h).div_ceil(H));
        if w == 0 || h == 0 || frame.len() != W * H {
            return;
        }
        let top = a.y as isize - shown.up - shown.raised as isize;
        let light: Fade = std::array::from_fn(|i| std::array::from_fn(|v| (shown.fade[i][v] as u32 * brightness / 100).min(255) as u8));
        let new = self.at_size(&shown.art, w, h);
        // where the area starts, in the window's pixels from `r`
        let (left, top) = (a.x * r.w / W, top * r.h as isize / H as isize);
        let across: Vec<usize> = (0..r.w).map(|x| x * W / r.w).collect();
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
        let per = (r.h / threads).max(1);
        std::thread::scope(|s| {
            for (t, rows) in buf[r.y * dw..(r.y + r.h) * dw].chunks_mut(per * dw).enumerate() {
                let (across, light) = (&across, &light);
                s.spawn(move || {
                    for (y, row) in rows.chunks_mut(dw).enumerate().map(|(y, row)| (t * per + y, row)) {
                        let from = &frame[y * H / r.h * W..][..W];
                        let left = left as isize + shown.slid(y * H / r.h) * r.w as isize / W as isize;
                        let ny = (y as isize - top).clamp(0, h as isize - 1) as usize;
                        for (x, p) in row[r.x..r.x + r.w].iter_mut().enumerate() {
                            let mark = from[across[x]] >> 24;
                            if mark > 0 {
                                *p = dim(through(new[ny * w + (x as isize - left).clamp(0, w as isize - 1) as usize], light), mark - 1);
                            }
                        }
                    }
                });
            }
        });
    }

    /// Into the game's own picture, for the filters that work from its lines.
    pub fn paint_small(&mut self, frame: &mut [u32], shown: &Shown) {
        let a = shown.art.area;
        let new = self.at_size(&shown.art, a.w, a.h);
        for (i, p) in frame.iter_mut().enumerate().filter(|(_, p)| **p >= MARK) {
            let (x, y) = (((i % W) as isize - a.x as isize - shown.slid(i / W)).clamp(0, a.w as isize - 1) as usize, (i / W + shown.raised).saturating_add_signed(shown.up).saturating_sub(a.y).min(a.h - 1));
            *p = dim(through(new[y * a.w + x], &shown.fade), (*p >> 24) - 1);
        }
    }
}

/// Takes the marks off.
pub fn unmark(frame: &mut [u32]) {
    frame.iter_mut().for_each(|p| *p &= 0xFF_FFFF);
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 32, y: 8, w: 192, h: 128 };

    /// A background of colours 1 to 8 in a pattern, and a new picture for it 4 times the size, all of one colour.
    fn art() -> Arc<Art> {
        let original = (0..W * H).map(|i| if (AREA.x..AREA.x + AREA.w).contains(&(i % W)) && (AREA.y..AREA.y + AREA.h).contains(&(i / W)) { ((i * 7 + i / W * 3) % 8 + 1) as u8 } else { OUTSIDE }).collect();
        let colours = std::array::from_fn(|c| c as u32 * 0x0F0F0F);
        Arc::new(Art::new(original, colours, vec![0x804020; 768 * 512], 768, 512).unwrap())
    }

    fn numbers(a: &Art) -> Vec<u8> {
        a.original.iter().map(|&o| if o == OUTSIDE { 0 } else { o }).collect()
    }

    #[test]
    fn a_background_is_known_behind_sprites_and_not_when_it_is_another() {
        let a = art();
        let mut n = numbers(&a);
        assert!(find(&[a.clone()], None, &n, &[0; 64]).is_some());
        // half of it behind someone
        for i in 0..W * H / 3 {
            n[i] = SPRITE;
        }
        assert!(find(&[a.clone()], None, &n, &[0; 64]).is_some());
        assert!(find(&[a.clone()], None, &vec![0; W * H], &[0; 64]).is_none());
        assert!(find(&[a.clone()], None, &vec![SPRITE; W * H], &[0; 64]).is_none());
        let other: Vec<u8> = numbers(&a).iter().map(|&o| if o == 0 { 0 } else { 9 - o }).collect();
        assert!(find(&[a], None, &other, &[0; 64]).is_none());
    }

    #[test]
    fn it_fades_with_the_game_to_nothing() {
        let a = art();
        let as_it_was = a.fade(&a.colours);
        assert!((0..3).all(|i| (0..256).all(|v| as_it_was[i][v] == v as u8)));
        let black = a.fade(&[0; 64]);
        assert!(black.iter().flatten().all(|&v| v == 0));
        let half = a.fade(&std::array::from_fn(|c| (a.colours[c] & 255).saturating_sub(60) * 0x10101));
        assert!(half[0][60] == 0 && half[0][255] > 90 && half[0][255] < 160, "{} {}", half[0][60], half[0][255]);
        let white = a.fade(&[0xFFFFFF; 64]);
        assert!(white.iter().flatten().all(|&v| v == 255));
        // only the brightest colours lose light: the dark ones stay as they are
        let lamp = a.fade(&std::array::from_fn(|c| if c > 6 { 0x505050 } else { a.colours[c] }));
        assert!(lamp[0][60] == 60 && lamp[0][120] < 100 && lamp[0].is_sorted());
    }

    #[test]
    fn a_colour_the_original_lacks_fades_too() {
        let a = art();
        let red = Art::new(a.original.to_vec(), a.colours.map(|c| c & 0xFF0000), a.new.clone(), a.w, a.h).unwrap();
        assert!(red.fade(&[0; 64]).iter().flatten().all(|&v| v == 0));
        assert_eq!(red.fade(&red.colours)[2][200], 200);
    }

    #[test]
    fn the_nearest_of_two_is_taken_and_follows_a_shake() {
        let a = art();
        let mut other = a.original.to_vec();
        (0..W * H).filter(|i| i % W > 200 && a.original[*i] != OUTSIDE).for_each(|i| other[i] = 9);
        let b = Arc::new(Art::new(other, a.colours, a.new.clone(), a.w, a.h).unwrap());
        for all in [[a.clone(), b.clone()], [b.clone(), a.clone()]] {
            assert!(Arc::ptr_eq(&find(&all, Some(&b), &numbers(&a), &[0; 64]).unwrap().0, &a));
            assert!(Arc::ptr_eq(&find(&all, Some(&a), &numbers(&b), &[0; 64]).unwrap().0, &b));
        }
        let mut up = numbers(&a);
        up.rotate_left(W);
        let (found, by) = find(&[a.clone(), b.clone()], Some(&a), &up, &[0; 64]).unwrap();
        assert!(Arc::ptr_eq(&found, &a) && by == 1);
        let mut frame = vec![0; W * H];
        a.mark(&up, by, &mut frame);
        assert!(frame[(AREA.y - 1) * W + AREA.x] != 0);
        assert_eq!(frame.iter().filter(|&&p| p != 0).count(), AREA.w * AREA.h);
        up.rotate_left(W);
        assert!(find(&[a.clone(), b], Some(&a), &up, &[0; 64]).is_none());
        // the same with a part left out is as alike, but less of it
        let mut part = a.original.to_vec();
        part[..W * 60].fill(OUTSIDE);
        let part = Arc::new(Art::new(part, a.colours, a.new.clone(), a.w, a.h).unwrap());
        assert!(Arc::ptr_eq(&find(&[a.clone(), part.clone()], Some(&part), &numbers(&a), &[0; 64]).unwrap().0, &a));
    }

    #[test]
    fn it_dims_behind_a_menu_as_the_game_does() {
        assert_eq!(dim(0xFF8041, 1), 0x7F4020);
        assert_eq!(dim(dim(MARK | 0xFFFFFF, 1), 2), 4 << 24 | 0x1F1F1F);
        let a = art();
        let mut frame = vec![0; W * H];
        a.mark(&numbers(&a), 0, &mut frame);
        frame.iter_mut().for_each(|p| *p = dim(*p, 1));
        let shown = Shown { art: a.clone(), fade: a.fade(&a.colours), up: 0, raised: 0, tear: None };
        let mut buf = vec![0; W * H];
        Painter::default().paint(&mut buf, W, Rect { x: 0, y: 0, w: W, h: H }, &frame, &shown, 100);
        assert_eq!(buf[60 * W + 100], 0x402010);
        Painter::default().paint_small(&mut frame, &shown);
        assert_eq!(frame, buf);
    }

    #[test]
    fn only_marked_pixels_change_wherever_the_picture_is() {
        let a = art();
        let mut frame = vec![0x123456; W * H];
        a.mark(&numbers(&a), 0, &mut frame);
        // someone standing in front, drawn after
        frame[60 * W + 100] = 0xFFFFFF;
        for (raised, r, dw, dh) in [(0, Rect { x: 0, y: 0, w: 1024, h: 896 }, 1024, 896), (4, Rect { x: 37, y: 5, w: 1111, h: 777 }, 1200, 800), (0, Rect { x: 0, y: 0, w: 99, h: 77 }, 99, 77)] {
            let shown = Shown { art: a.clone(), fade: a.fade(&a.colours), up: 0, raised, tear: None };
            let mut buf = vec![7; dw * dh];
            Painter::default().paint(&mut buf, dw, r, &frame, &shown, 100);
            for (i, &p) in buf.iter().enumerate() {
                let (x, y) = (i % dw, i / dw);
                let marked = x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h && frame[(y - r.y) * H / r.h * W + (x - r.x) * W / r.w] >> 24 == 1;
                assert_eq!(p, if marked { 0x804020 } else { 7 }, "{x} {y}");
            }
        }
        let mut small = frame.clone();
        Painter::default().paint_small(&mut small, &Shown { art: a.clone(), fade: a.fade(&a.colours), up: 0, raised: 0, tear: None });
        assert!(small[60 * W + 100] == 0xFFFFFF && small[60 * W + 101] == 0x804020 && small[0] == 0x123456);
    }

    #[test]
    fn a_torn_picture_is_drawn_line_by_line() {
        // no two places on a line alike within reach
        let mut a = Arc::into_inner(art()).unwrap();
        let original: Vec<u8> = a.original.iter().enumerate().map(|(i, &o)| if o == OUTSIDE { o } else { (i.wrapping_mul(2654435761) >> 7) as u8 % 8 + 1 }).collect();
        a = Art::new(original, a.colours, (0..192 * 128).map(|i| i as u32 % 192 + 1).collect(), 192, 128).unwrap();
        a.tears = true;
        let a = Arc::new(a);
        let whole = numbers(&a);
        let all = [a.clone()];
        // whole, it's not for this
        assert!(find_torn(&all, &whole, &a.colours).is_none());
        let mut n = whole.clone();
        n[40 * W..60 * W].fill(0);
        for y in 60..70 {
            n[y * W..][..W].copy_from_slice(&whole[y * W..][..W]);
            n[y * W..][..W].rotate_right(5);
        }
        assert!(find(&all, None, &n, &a.colours).is_none());
        let (_, tear) = find_torn(&all, &n, &a.colours).unwrap();
        assert_eq!((tear[39], tear[40], tear[59], tear[60], tear[70]), (Some(0), None, None, Some(5), Some(0)));
        assert!(find_torn(&all, &n, &[0x123456; 64]).is_none());
        let mut frame = vec![0x777777; W * H];
        a.mark_torn(&n, &tear, &mut frame);
        let shown = Shown { art: a.clone(), fade: std::array::from_fn(|_| std::array::from_fn(|v| v as u8)), up: 0, raised: 0, tear: Some(tear) };
        let mut buf = vec![0; W * H];
        Painter::default().paint(&mut buf, W, Rect { x: 0, y: 0, w: W, h: H }, &frame, &shown, 100);
        Painter::default().paint_small(&mut frame, &shown);
        // pixel 50 of the picture: in place, slid by 5, and under noise
        for f in [&frame, &buf] {
            assert_eq!((f[39 * W + 82], f[60 * W + 87]), (51, 51));
        }
        assert_eq!(frame[50 * W + 82], 0x777777);
    }

    #[test]
    fn a_picture_keeps_its_place_at_any_size() {
        // left half dark, right half light: the edge falls in the middle of the area
        let mut a = Arc::into_inner(art()).unwrap();
        a.new = (0..768 * 512).map(|i| if i % 768 < 384 { 0x101010 } else { 0xF0F0F0 }).collect();
        let a = Arc::new(a);
        let mut frame = vec![0; W * H];
        a.mark(&numbers(&a), 0, &mut frame);
        let shown = Shown { art: a.clone(), fade: a.fade(&a.colours), up: 0, raised: 0, tear: None };
        for w in [256, 700, 1440, 2880] {
            let mut buf = vec![0; w * 224];
            Painter::default().paint(&mut buf, w, Rect { x: 0, y: 0, w, h: 224 }, &frame, &shown, 100);
            let edge = buf[70 * w..71 * w].iter().position(|&p| p & 255 > 128).unwrap();
            assert!((edge as f64 - w as f64 / 2.0).abs() <= 2.0, "{edge} of {w}");
        }
    }

    #[test]
    fn a_shine_moves_from_step_to_step_and_a_fade_keeps_the_one_it_is_at() {
        let original: Vec<u8> = (0..W * H).map(|i| 1 + (i % 5) as u8).collect();
        let ramp = [0x570000u32, 0x905700, 0xCE9000, 0xFFCE57, 0xFFFFCE];
        // at rest, and near the darkest step
        let drawing = Art::new(original.clone(), [0; 64], vec![0; W * H], W, H).unwrap();
        let step = |golds: [usize; 5]| Arc::new(drawing.step(std::array::from_fn(|i| if (1..6).contains(&i) { ramp[golds[i - 1]] } else { 0 }), vec![0; W * H]));
        let all = [step([0, 1, 2, 3, 4]), step([0, 0, 0, 1, 2])];
        for (from, to) in [(0, 1), (1, 0)] {
            assert!(Arc::ptr_eq(&find(&all, Some(&all[from]), &original, &all[to].colours).unwrap().0, &all[to]));
        }
        for by in [0x34, 0x74, 0xAC] {
            let now = all[0].colours.map(|c| (0..3).fold(0, |o, i| o << 8 | (channel(c, i) - by).max(0) as u32));
            assert!(Arc::ptr_eq(&find(&all, Some(&all[0]), &original, &now).unwrap().0, &all[0]));
        }
    }

    #[test]
    fn the_same_drawing_in_another_light_is_told_apart() {
        let original: Vec<u8> = (0..W * H).map(|i| 1 + (i % 7) as u8).collect();
        let light = |r: u32, g: u32, b: u32| std::array::from_fn(|c| (r * c as u32) << 16 | (g * c as u32) << 8 | b * c as u32);
        let art = |c| Arc::new(Art::new(original.clone(), c, vec![0; W * H], W, H).unwrap());
        let (red, blue): ([u32; 64], [u32; 64]) = (light(4, 1, 1), light(1, 1, 4));
        let all = [art(red), art(blue)];
        for (i, c) in [red, blue].iter().enumerate() {
            // at full brightness, and halfway through a fade
            for now in [*c, c.map(|c| c >> 1 & 0x7F7F7F)] {
                let a = find(&all, Some(&all[1 - i]), &original, &now).unwrap().0;
                assert!(Arc::ptr_eq(&a, &all[i]) && a.same_light(&now) > 0.98);
            }
        }
        assert!(all[0].same_light(&blue) < 0.9);
        // a fade explains the one that's dimmed, but not a grey drawing that comes out in two colours
        let misfit = |now: &[u32; 64]| all[0].misfit(now, &all[0].fade(now));
        assert!(misfit(&red.map(|c| c >> 1 & 0x7F7F7F)) < 0.05 && misfit(&[0; 64]) == 0.0);
        assert!(misfit(&std::array::from_fn(|c| if c % 2 == 0 { 0xC00000 } else { 0x0000C0 })) > 0.15);
        assert_eq!(all[0].same_light(&[0; 64]), 1.0);
    }

    #[test]
    fn scenes_with_one_background_are_told_apart_by_their_other_colours() {
        let original: Vec<u8> = (0..W * H).map(|i| 1 + (i % 7) as u8).collect();
        let colours = |other: u32| std::array::from_fn(|c| if c < 48 { c as u32 * 0x040404 } else { other });
        let all = [0xE02000, 0x0020E0].map(|o| Arc::new(Art::new(original.clone(), colours(o), vec![0; W * H], W, H).unwrap()));
        for (a, other) in all.iter().zip([0xE02000, 0x0020E0]) {
            for last in [None, Some(&all[0]), Some(&all[1])] {
                // with the text's colours, at full brightness and through a fade
                for dim in 0..3 {
                    let mut now = colours(other).map(|c: u32| c >> dim & [0xFFFFFF, 0x7F7F7F, 0x3F3F3F][dim]);
                    now[1..7].fill(0xFFFFFF);
                    assert!(Arc::ptr_eq(&find(&all, last, &original, &now).unwrap().0, a));
                }
            }
            // all black: what was on show stays
            assert!(Arc::ptr_eq(&find(&all, Some(a), &original, &[0; 64]).unwrap().0, a));
        }
    }

    /// One that's moved and half behind something else is still found, by the place that has the most of it.
    #[test]
    fn a_moving_picture_is_placed_when_partly_hidden() {
        let at = |x: usize, y: usize| ((x * 7 + y * y * y / 50) % 15 + 1) as u8;
        let inside = |i: usize| (100..140).contains(&(i % W)) && (60..90).contains(&(i / W));
        let original = (0..W * H).map(|i| if inside(i) { at(i % W, i / W) } else { OUTSIDE }).collect();
        let art = Art::new(original, [0x808080; 64], vec![0], 1, 1).unwrap();
        let frame: Vec<u8> = (0..W * H).map(|i| if i % W < 125 { 40 } else { at(i % W, i / W + 12) }).collect();
        let (same, all, up) = art.place(&frame, -30..=30, false).unwrap();
        assert_eq!((same, all, up), (15 * 30, 40 * 30, 12));
    }

    #[test]
    fn an_even_fade_is_the_same_for_each_colour() {
        // the blue here has only one brightness, which darkens less than the red's two do
        let mut colours = [0; 64];
        (colours[1], colours[2], colours[3]) = (0xE00000, 0x700000, 0x0000E0);
        let mut a = Art::new((0..W * H).map(|i| 1 + (i % 3) as u8).collect(), colours, vec![0x808080; 4], 2, 2).unwrap();
        let mut now = [0; 64];
        (now[1], now[2], now[3]) = (0x700000, 0x380000, 0x000078);
        let alike = |a: &Art| a.fade(&now).iter().all(|c| *c == a.fade(&now)[0]);
        assert!(!alike(&a) && a.fits(&now));
        a.even = true;
        assert!(alike(&a) && a.fits(&now));
        // but not when it's turning a colour
        let red = colours.map(|c| c & 0xFF0000);
        assert!(a.fits(&red) && a.misfit(&red, &a.fade(&red)) < 0.05);
    }
}
