//! What the game shows, as the game means it: art, colours, two layers, sprites and where they're scrolled to.
//!
//! This stands in place of the console's graphics chip. The game's routines say what they want here directly, instead
//! of writing commands to the chip's ports. The disc's own scripts place art by its address in the console's 64 KB of
//! picture memory, so `art` keeps those addresses.
//!
//! Every call takes the time the original's writes took (`Machine::spend`), as the game's two halves and its
//! mid-screen effects are timed against each other.

use crate::hw::{Machine, WordOwner};
use crate::pce_sprites::Swap;

pub const W: usize = 256;
pub const H: usize = 224;

/// The console's output for each of a channel's 8 steps, as measured on hardware: not evenly spaced, but lighter than a
/// straight line in the dark steps and a little darker in the bright ones.
pub const LEVELS: [u8; 8] = [0, 52, 87, 116, 144, 172, 206, 255];

/// A colour as the game stores it (0000BBB0GGG0RRR0) as 0x00RRGGBB.
pub const fn rgb(c: u16) -> u32 {
    let l = &LEVELS;
    ((l[((c >> 1) & 7) as usize] as u32) << 16) | ((l[((c >> 5) & 7) as usize] as u32) << 8) | l[((c >> 9) & 7) as usize] as u32
}

/// The two layers' size in 8 x 8 tiles. Their maps are in `art`, at `back_map` and `FRONT_MAP`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// 64 x 64: the boot screens
    Big,
    /// 32 x 64: nearly all of the game
    Tall,
    /// 64 x 32
    Wide,
}

impl Shape {
    pub fn tiles(self) -> (usize, usize) {
        match self {
            Shape::Big => (64, 64),
            Shape::Tall => (32, 64),
            Shape::Wide => (64, 32),
        }
    }
}

pub const BACK_MAP: usize = 0xC000;
pub const FRONT_MAP: usize = 0xE000;

/// A change to what the sprites draw, not to the game's own list. Off unless the port's title menu asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpritePatch {
    /// sprites with exactly this attribute word aren't drawn
    pub hide: u16,
    /// attribute words drawn as others
    pub remap: [(u16, u16); 3],
}

/// 64 sprites of 8 bytes, as the game writes them: top, size and next, attributes, left.
pub type Sprites = [u8; 512];

/// A step of one of the game's fades, as one colour took it. The game fades in up to 8 steps, some of them nearly a
/// second long.
#[derive(Clone, Copy, Default)]
struct Step {
    /// each has its own number, so that none counts twice
    id: u32,
    old: u16,
    new: u16,
    /// frames until the next
    every: u16,
}

/// The game keeps two sets of 64 colours, the second for the lower part of the screen. How one of them is shown: it
/// glides to the game's colour over the length of the step, so it's there when the next one comes.
#[derive(Clone, Copy, Default)]
struct Shade {
    /// the game's colour
    raw: u16,
    /// the last step seen
    seen: u32,
    from: u32,
    age: u16,
    every: u16,
}

impl Shade {
    fn set(&mut self, raw: u16, step: Step, smooth: bool) {
        // where the game hasn't changed the colour, it goes on as it was
        if raw != self.raw || !smooth {
            let from = if self.raw == step.old { self.lit() } else { rgb(step.old) };
            // a colour the step didn't make isn't part of a fade
            let faded = smooth && step.id != self.seen && step.new == raw;
            (self.raw, self.from, self.age, self.every) = (raw, from, 0, if faded { step.every } else { 0 });
        }
        self.seen = step.id;
    }

    fn lit(&self) -> u32 {
        let to = rgb(self.raw);
        if self.age >= self.every {
            return to;
        }
        let (done, all) = (self.age as u32, self.every as u32);
        [16, 8, 0].iter().fold(0, |c, s| c | (((self.from >> s & 255) * (all - done) + (to >> s & 255) * done + all / 2) / all) << s)
    }
}

/// Where a colour not from either set comes from.
const NO_SET: u8 = 255;

/// Everything about one line of the picture that can differ from the next line's, but for `art` and the sprites.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub shown: bool,
    /// how far up the front and back layers are moved
    pub lift: [u16; 2],
    /// how far right the front and back layers are moved
    pub slide: [u16; 2],
    /// 0x00RRGGBB
    pub colours: [u32; 64],
}

#[derive(Clone)]
pub struct Stage {
    /// 2048 tiles of 32 bytes (two pixels a byte), and the layers' maps among them
    pub art: Vec<u8>,
    pub colours: [u16; 64],
    pub sprites: Sprites,
    pub sprite_patch: Option<SpritePatch>,
    pub shape: Shape,
    /// where in `art` the back layer's map is: `BACK_MAP`, or `FRONT_MAP` to show the same as the front's
    pub back_map: usize,
    pub lift: [u16; 2],
    /// by line if `line_slides`, else the first is every line's
    pub slides: [[u16; 2]; 256],
    pub line_slides: bool,
    /// nothing but the first colour shows while this is off
    pub shown: bool,
    /// the game's frame and line interrupts
    pub frame_calls: bool,
    pub line_calls: bool,
    /// lines between two line interrupts, less one
    pub line_gap: u8,
    /// past the last visible line
    pub between_frames: bool,
    /// what's left of the time the chip would have been busy with the last clear or load
    pub busy: u32,
    /// the player's choice: draw what lies between the steps of the game's fades
    pub smooth_fades: bool,
    /// `colours` as shown, and where each is from in the game's two sets
    lit: [u32; 64],
    source: [u8; 64],
    shades: [Shade; 128],
    /// the last step each of the two sets' colours took, and the same for the ones the sub CPU is making
    steps: [Step; 128],
    next_steps: [Step; 128],
    /// the step the sub CPU is taking
    pass: Step,
    step_count: u32,
    /// which 256-byte pieces of `art` changed since they were last taken
    pub touched: [bool; 256],
    pub(crate) sprites_new: bool,
}

impl Default for Stage {
    fn default() -> Self {
        Self::new()
    }
}

impl Stage {
    pub fn new() -> Stage {
        Stage {
            art: vec![0; 0x10000],
            colours: [0; 64],
            sprites: [0; 512],
            sprite_patch: None,
            shape: Shape::Big,
            back_map: BACK_MAP,
            lift: [0; 2],
            slides: [[0; 2]; 256],
            line_slides: false,
            shown: false,
            frame_calls: false,
            line_calls: false,
            line_gap: 0,
            between_frames: false,
            busy: 0,
            touched: [true; 256],
            sprites_new: true,
            smooth_fades: false,
            lit: [0; 64],
            source: [NO_SET; 64],
            shades: [Shade::default(); 128],
            steps: [Step::default(); 128],
            next_steps: [Step::default(); 128],
            pass: Step::default(),
            step_count: 0,
        }
    }

    pub(crate) fn put(&mut self, at: usize, v: u8) {
        self.art[at & 0xFFFF] = v;
        self.touched[(at >> 8) & 0xFF] = true;
    }

    fn step(&mut self, every: u16) -> Step {
        self.step_count += 1;
        Step { id: self.step_count, every, ..Step::default() }
    }

    /// Colour `i` is now `c`, from the game's sets at `source`, or from neither.
    pub(crate) fn set_colour(&mut self, i: usize, c: u16, source: usize) {
        self.colours[i] = c;
        if source >= 128 {
            self.source[i] = NO_SET;
            self.lit[i] = rgb(c);
            return;
        }
        self.source[i] = source as u8;
        let s = &mut self.shades[source];
        s.set(c, self.steps[source], self.smooth_fades);
        self.lit[i] = s.lit();
    }

    /// The fades move on by a frame.
    fn next_frame(&mut self) {
        for s in self.shades.iter_mut() {
            s.age = s.age.saturating_add(1);
            if !self.smooth_fades {
                s.every = 0;
            }
        }
        for i in 0..64 {
            if let Some(s) = self.shades.get(self.source[i] as usize) {
                self.lit[i] = s.lit();
            }
        }
    }

    pub fn line(&self, y: usize) -> Line {
        Line { shown: self.shown, lift: self.lift, slide: self.slides[if self.line_slides { y } else { 0 }], colours: self.lit }
    }

    /// The sprites as they're drawn: the patch applied, a hidden one marked by the top bit of its size.
    pub fn sprites_to_draw(&self) -> Sprites {
        let mut s = self.sprites;
        if let Some(p) = &self.sprite_patch {
            for e in s.chunks_exact_mut(8) {
                let a = u16::from_be_bytes([e[4], e[5]]);
                e[2] &= 0x0F;
                if a == p.hide {
                    e[2] |= 0x80;
                } else if let Some(r) = p.remap.iter().find(|r| r.0 == a) {
                    e[4..6].copy_from_slice(&r.1.to_be_bytes());
                }
            }
        } else {
            for e in s.chunks_exact_mut(8) {
                e[2] &= 0x0F;
            }
        }
        s
    }
}

/// One frame, as each line was when its time came: all that's needed to draw it, by `paint` or on the GPU.
#[derive(Default)]
pub struct Picture {
    /// each line, with the layers' shape and the back one's map
    pub lines: Vec<(Line, Shape, usize)>,
    /// the sprites, each set from the line given
    pub sprites: Vec<(usize, Sprites)>,
    /// pieces of art that changed before the line given: which 256 bytes, and what they are now
    pub art: Vec<(usize, u8, [u8; 256])>,
}

impl Picture {
    /// Adds the next line.
    pub fn add_line(&mut self, s: &mut Stage) {
        let y = self.lines.len();
        if y == 0 {
            s.next_frame();
        }
        for i in 0..256 {
            if std::mem::take(&mut s.touched[i]) {
                self.art.push((y, i as u8, s.art[i * 256..][..256].try_into().unwrap()));
            }
        }
        if std::mem::take(&mut s.sprites_new) || y == 0 {
            self.sprites.push((y, s.sprites_to_draw()));
        }
        self.lines.push((s.line(y), s.shape, s.back_map));
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.sprites.clear();
        self.art.clear();
    }

    /// Draws it without the GPU. `art` is as the last frame left it.
    pub fn paint(&self, art: &mut [u8], out: &mut [u32]) {
        let mut changes = self.art.iter().peekable();
        for (y, (l, shape, back_map)) in self.lines.iter().enumerate() {
            while let Some((_, i, d)) = changes.next_if(|c| c.0 <= y) {
                art[*i as usize * 256..][..256].copy_from_slice(d);
            }
            let sprites = &self.sprites.iter().rfind(|s| s.0 <= y).expect("the first line has some").1;
            paint(art, *shape, *back_map, sprites, l, y, &mut out[y * W..(y + 1) * W], None);
        }
    }

    /// Every pixel's colour number, or `art::SPRITE` where a sprite is, and the picture itself with what `find` gives drawn in
    /// place of the game's own. Brings `art` up to date as it goes. True if there was anything to put in place.
    pub fn numbers(&self, art: &mut [u8], out: &mut [u8], painted: &mut [u32], mut find: impl FnMut(&Sprites, &[u8], &[(Line, Shape, usize)]) -> Vec<Swap>) -> bool {
        let mut changes = self.art.iter().peekable();
        let (mut swaps, mut any) = (Vec::new(), false);
        for (y, (l, shape, back_map)) in self.lines.iter().enumerate() {
            while let Some((_, i, d)) = changes.next_if(|c| c.0 <= y) {
                art[*i as usize * 256..][..256].copy_from_slice(d);
            }
            let (from, sprites) = self.sprites.iter().rfind(|s| s.0 <= y).expect("the first line has some");
            if *from == y {
                swaps = find(sprites, art, &self.lines);
                any |= !swaps.is_empty();
            }
            let rows = y * W..(y + 1) * W;
            paint(art, *shape, *back_map, sprites, l, y, &mut painted[rows.clone()], Some((&mut out[rows], &swaps)));
        }
        any
    }

    /// Brings `art` up to date without drawing.
    pub fn keep_art(&self, art: &mut [u8]) {
        for (_, i, d) in &self.art {
            art[*i as usize * 256..][..256].copy_from_slice(d);
        }
    }
}

fn word(b: &[u8], at: usize) -> usize {
    (b[at & 0xFFFF] as usize) << 8 | b[(at + 1) & 0xFFFF] as usize
}

/// A tile's pixel: colour number with its set of 16, 0 if clear.
fn tile(art: &[u8], attr: usize, mut x: usize, mut y: usize, number: usize) -> u8 {
    if attr & 0x800 != 0 {
        x = 7 - x;
    }
    if attr & 0x1000 != 0 {
        y = 7 - y;
    }
    let b = art[((number & 0x7FF) * 32 + y * 4 + x / 2) & 0xFFFF];
    let c = if x & 1 == 0 { b >> 4 } else { b & 15 };
    if c == 0 { 0 } else { ((attr >> 9) & 0x30) as u8 | c }
}

/// Draws one line, and if asked says which colour each pixel is, and puts other pictures in place of some sprites.
fn paint(art: &[u8], shape: Shape, back_map: usize, sprites: &Sprites, l: &Line, y: usize, out: &mut [u32], more: Option<(&mut [u8], &[Swap])>) {
    if !l.shown {
        out[..W].fill(l.colours[0]);
        if let Some((n, _)) = more {
            n.fill(0);
        }
        return;
    }
    // each pixel's colour, by layer: behind and in front
    let mut px = [[0u8; W]; 6]; // back, front, sprites; then the same with priority
    let (tw, th) = shape.tiles();
    for (n, map, i) in [(0, back_map, 1), (1, FRONT_MAP, 0)] {
        let sy = (y + l.lift[i] as usize) % (th * 8);
        for x in 0..W {
            let sx = (x + tw * 64 - l.slide[i] as usize % (tw * 8)) % (tw * 8);
            let e = word(art, map + (sy / 8 * tw + sx / 8) * 2);
            px[n + if e & 0x8000 != 0 { 3 } else { 0 }][x] = tile(art, e, sx % 8, sy % 8, e);
        }
    }
    // sprites: at most 16 on a line and 256 pixels across, the first in the list on top
    let (mut i, mut on_line, mut dots, mut seen) = (0, 0, 0, false);
    let mut taken = [false; W];
    let swaps: &[Swap] = more.as_ref().map_or(&[], |m| m.1);
    let mut other = [0u32; W];
    for place in 0..64 {
        let s = &sprites[i * 8..i * 8 + 8];
        let (top, size, attr, left) = (word(s, 0) & 0x3FF, word(s, 2), word(s, 4), word(s, 6) & 0x1FF);
        let (cw, ch) = ((size >> 10 & 3) + 1, (size >> 8 & 3) + 1);
        let swap = swaps.iter().find(|s| (s.first..s.first + s.count).contains(&place));
        if let Some(s) = swap.filter(|s| place == s.first) {
            for x in 0..W {
                if let (false, Some(c)) = (taken[x], s.pixel(x, y)) {
                    (taken[x], other[x]) = (true, c);
                    px[if s.front { 5 } else { 2 }][x] = crate::art::SPRITE;
                }
            }
        }
        // what's put in place of a sprite counts as it does, as to how many a line can have
        if y + 128 >= top && y + 128 < top + ch * 8 {
            on_line += 1;
            if on_line > 16 {
                break;
            }
            if size & 0x8000 == 0 {
                // one at the far left hides the rest of the list on this line
                if left == 0 && seen {
                    break;
                }
                seen = true;
                let sy = y + 128 - top;
                let row = if attr & 0x1000 != 0 { ch - 1 - sy / 8 } else { sy / 8 };
                for cx in 0..cw * 8 {
                    if dots >= W {
                        break;
                    }
                    dots += 1;
                    let x = (left + cx).wrapping_sub(128);
                    if x >= W || taken[x] || swap.is_some() {
                        continue;
                    }
                    let col = if attr & 0x800 != 0 { cw - 1 - cx / 8 } else { cx / 8 };
                    let c = tile(art, attr, cx % 8, sy % 8, (attr & 0x7FF) + col * ch + row);
                    if c != 0 {
                        taken[x] = true;
                        px[if attr & 0x8000 != 0 { 5 } else { 2 }][x] = c;
                    }
                }
            }
        }
        i = size & 0x7F;
        if i == 0 || i >= 64 {
            break;
        }
    }
    for x in 0..W {
        let c = px.iter().rev().map(|p| p[x]).find(|&c| c != 0).unwrap_or(0);
        out[x] = if c == crate::art::SPRITE { other[x] } else { l.colours[c as usize] };
    }
    if let Some((n, _)) = more {
        for x in 0..W {
            n[x] = px.iter().enumerate().rev().find(|(_, p)| p[x] != 0).map_or(0, |(i, p)| if i % 3 == 2 { crate::art::SPRITE } else { p[x] });
        }
    }
}

impl Step {
    fn go(&mut self, step: Step, old: u16, new: u16) {
        if (old ^ new) & 0xEEE != 0 {
            *self = Step { old: old & 0xEEE, new: new & 0xEEE, ..step };
        }
    }
}

/// Which of the game's 128 colours is at the main CPU's address `at`, if any.
fn colour_place(at: u32) -> usize {
    ((at & 0xFF_FFFF) as usize).checked_sub(0xFF_EB80).map_or(128, |n| n / 2)
}

/// What the game's routines call. Numbers of words are the original's writes, which is what the time goes by.
impl Machine {
    /// Lets the time of `n` of the current routine's memory accesses pass.
    pub fn spend(&mut self, n: u32) {
        for _ in 0..n {
            self.main_ops += self.main_cost as u64;
            self.main_accesses += 1;
            if self.main_ops >= self.main_ops_next {
                if let Some(h) = self.time_hook {
                    h(self);
                }
            }
        }
    }

    /// Whether the chip would still be busy with a clear or load. Asking brought its end nearer, as the original's
    /// timing was modelled.
    pub fn busy(&mut self) -> bool {
        self.spend(1);
        let left = self.stage.busy;
        self.stage.busy = left.saturating_sub(64);
        left > 0
    }

    /// Whether the picture is past its last line.
    pub fn between_frames(&mut self) -> bool {
        self.busy();
        self.stage.between_frames
    }

    /// The game's first settings word: line interrupts.
    pub fn set_line_calls(&mut self, setting: u16) {
        self.spend(1);
        self.stage.line_calls = setting & 0x10 != 0;
    }

    pub fn set_line_gap(&mut self, gap: u8) {
        self.spend(1);
        self.stage.line_gap = gap;
    }

    /// The game's second settings word: the picture and the frame interrupt.
    pub fn set_shown(&mut self, setting: u16) {
        self.spend(1);
        self.stage.shown = setting & 0x40 != 0;
        self.stage.frame_calls = setting & 0x20 != 0;
    }

    /// The game's third settings word: whether each line has its own slide.
    pub fn set_line_slides(&mut self, setting: u16) {
        self.spend(1);
        self.stage.line_slides = setting & 3 == 3;
    }

    pub fn set_shape(&mut self, shape: Shape) {
        self.spend(1);
        self.stage.shape = shape;
        self.stage.back_map = BACK_MAP;
    }

    pub fn set_back_map(&mut self, at: usize) {
        self.spend(1);
        self.stage.back_map = at;
    }

    pub fn put_colour(&mut self, i: usize, c: u16) {
        self.put_colour_from(i, c, 0);
    }

    /// As `put_colour`, with the colour from the main CPU's address `from`.
    pub fn put_colour_from(&mut self, i: usize, c: u16, from: u32) {
        self.spend(1);
        self.stage.set_colour(i & 63, c & 0x0EEE, colour_place(from));
    }

    /// The main CPU has copied the colours the sub CPU made, `set` 0 or 1.
    pub fn take_fades(&mut self, set: usize) {
        let r = set * 64..set * 64 + 64;
        self.stage.steps[r.clone()].copy_from_slice(&self.stage.next_steps[r]);
    }

    /// The sub CPU takes the next step of the fade in its slot at `slot`, whose delay has just been set again.
    pub fn fade_pass(&mut self, slot: u32) {
        let every = self.prg_ram[slot as usize + 1] as u16 + 1;
        self.stage.pass = self.stage.step(every);
    }

    /// That step takes the colour at the sub CPU's address `at` from `old` to `new`.
    pub fn fade_step(&mut self, at: u32, old: u16, new: u16) {
        if (0xB_6100..0xB_6200).contains(&at) {
            self.stage.next_steps[(at as usize - 0xB_6100) / 2].go(self.stage.pass, old, new);
        }
    }

    /// A step of a fade the main CPU makes itself, in its set of colours at `at`; the next is `every` frames later.
    pub fn main_fade_step(&mut self, at: u32, old: u16, new: u16, every: u16) {
        let step = self.stage.step(every);
        if let Some(s) = self.stage.steps.get_mut(colour_place(at)) {
            s.go(step, old, new);
        }
    }

    pub fn put_lift(&mut self, layer: usize, v: u16) {
        self.spend(1);
        self.stage.lift[layer] = v & 0x7FF;
    }

    /// Both layers' lift, the front's in the high word.
    pub fn put_lifts(&mut self, v: u32) {
        self.put_lift(0, (v >> 16) as u16);
        self.put_lift(1, v as u16);
    }

    pub fn put_slide(&mut self, line: usize, layer: usize, v: u16) {
        self.spend(1);
        self.stage.slides[line & 255][layer] = v & 0x3FF;
    }

    /// Both layers' slide, the front's in the high word.
    pub fn put_slides(&mut self, v: u32) {
        self.put_slide(0, 0, (v >> 16) as u16);
        self.put_slide(0, 1, v as u16);
    }

    pub fn put_art(&mut self, at: usize, v: u16) {
        self.spend(1);
        self.stage.put(at, (v >> 8) as u8);
        self.stage.put(at + 1, v as u8);
    }

    pub fn clear_art(&mut self, at: usize, len: usize) {
        self.spend(1);
        for i in at..at + len {
            self.stage.put(i, 0);
        }
        self.stage.busy = (len as u32 - 1).min(0x1000);
    }

    /// Waits as long as the original's clear took.
    pub fn wait_for_clear(&mut self) {
        while self.busy() {}
    }

    /// A byte from the console's main or shared RAM, with no time taken.
    fn art_source(&self, a: u32) -> u8 {
        let a = a & 0xFF_FFFF;
        if a >= 0xFF_0000 {
            self.main_ram[a as usize & 0xFFFF]
        } else if (0x20_0000..0x24_0000).contains(&a) && !self.ga.mode_1m && self.ga.owner == WordOwner::Main {
            self.word_ram[a as usize - 0x20_0000]
        } else {
            0
        }
    }

    pub fn load_art(&mut self, from: u32, at: usize, words: usize) {
        self.spend(1);
        for i in 0..words * 2 {
            let b = self.art_source(from.wrapping_add(i as u32));
            self.stage.put(at + i, b);
        }
        self.stage.busy = (words as u32).min(0x1000);
    }

    pub fn load_colours(&mut self, from: u32) {
        self.spend(1);
        for i in 0..64 {
            let at = from + i as u32 * 2;
            let c = u16::from_be_bytes([self.art_source(at), self.art_source(at + 1)]) & 0x0EEE;
            self.stage.set_colour(i, c, colour_place(at));
        }
        self.stage.busy = 64;
    }

    pub fn load_sprites(&mut self, from: u32) {
        self.spend(1);
        for i in 0..512 {
            self.stage.sprites[i] = self.art_source(from + i as u32);
        }
        self.stage.busy = 256;
        self.stage.sprites_new = true;
    }

    /// Empties the first sprite, which ends the list there.
    pub fn clear_first_sprite(&mut self) {
        self.spend(2);
        self.stage.sprites[..4].fill(0);
        self.stage.sprites_new = true;
    }

    pub fn clear_slides(&mut self) {
        self.spend(1);
        self.stage.slides[..128].fill([0; 2]);
        self.stage.busy = 0x1FF;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fades colour 5 from black to white in the game's way, a level every 4 frames, `stop` steps of it, and then holds
    /// it. Gives what's shown on each frame, and the game's own colours.
    fn fade(smooth: bool, stop: usize) -> (Vec<u32>, Vec<u32>) {
        let mut s = Stage::new();
        s.smooth_fades = smooth;
        let (mut c, mut shown, mut own) = (0u16, Vec::new(), Vec::new());
        for n in 0..60 {
            if n % 4 == 0 && n / 4 < stop {
                let new = if c == 0xEEE { c } else { c + 0x222 };
                let step = s.step(4);
                s.steps[5].go(step, c, new);
                c = new;
                s.set_colour(5, c, 5);
            }
            s.next_frame();
            shown.push(s.line(0).colours[5]);
            own.push(rgb(c));
        }
        (shown, own)
    }

    #[test]
    fn smooth_fades_go_a_little_every_frame_and_end_on_the_games_colour() {
        let (off, own) = fade(false, 8);
        assert_eq!(off, own);
        let (on, own) = fade(true, 8);
        assert!(on[..28].windows(2).all(|w| w[1] > w[0] && (w[1] & 255) - (w[0] & 255) <= 14));
        // there by the end of each step
        assert!((3..60).step_by(4).all(|n| on[n] == own[n]));
        assert_eq!(on[27..], own[27..]);
    }

    #[test]
    fn a_fade_left_halfway_stays_on_the_games_colour() {
        let (on, own) = fade(true, 3);
        assert_eq!(on[11..], own[11..]);
    }

    #[test]
    fn turning_it_off_partway_shows_the_games_colour_at_once() {
        let mut s = Stage::new();
        s.smooth_fades = true;
        let step = s.step(4);
        s.steps[5].go(step, 0, 0x222);
        s.set_colour(5, 0x222, 5);
        s.next_frame();
        assert_ne!(s.line(0).colours[5], rgb(0x222));
        s.smooth_fades = false;
        s.next_frame();
        assert_eq!(s.line(0).colours[5], rgb(0x222));
    }

    #[test]
    fn a_step_counts_once_and_only_for_the_colour_it_made() {
        let mut s = Stage::new();
        s.smooth_fades = true;
        let step = s.step(4);
        s.steps[5].go(step, 0, 0x222);
        s.set_colour(5, 0x0E0, 5);
        assert_eq!(s.line(0).colours[5], rgb(0x0E0));
        s.set_colour(5, 0x222, 5);
        assert_eq!(s.line(0).colours[5], rgb(0x222));
    }
}
