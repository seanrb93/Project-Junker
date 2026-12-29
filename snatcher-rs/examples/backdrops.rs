//! Plays the game with no window and saves the backgrounds it shows, as the `.original.png` files `art` goes by.
//! usage: backdrops <disc> <frames> <folder> [script] [save]   (script: lines of `frame button [hold]`)
//! A character standing in front is filled in from other frames where they've moved.
use snatcher::art::{OUTSIDE, SPRITE};
use snatcher::disc::Disc;
use snatcher::hw::Machine;
use snatcher::sched::{self, Host};
use std::path::{Path, PathBuf};

const W: usize = 256;
const H: usize = 224;
/// the game's text is below this
const END: usize = 142;

struct Seen {
    numbers: Vec<u8>,
    /// the colours it was shown in, and for how many frames each
    colours: std::collections::HashMap<[u32; 64], u32>,
    frames: u32,
    first: u32,
}

struct Out {
    frame: u32,
    frames: u32,
    folder: PathBuf,
    script: Vec<(u32, u16, u32)>,
    seen: Vec<Seen>,
}

impl Out {
    fn save_all(&self) {
        std::fs::create_dir_all(&self.folder).unwrap();
        for s in self.seen.iter().filter(|s| s.frames >= 10) {
            // as it is most of the time: not in a fade, or a flash
            let Some((palette, _)) = s.colours.iter().max_by_key(|c| (c.1, c.0)) else { continue };
            let lit: Vec<usize> = (0..W * END).filter(|&i| s.numbers[i] < 64 && palette[s.numbers[i] as usize] != 0).collect();
            if lit.is_empty() {
                continue;
            }
            let (x0, x1) = (lit.iter().map(|i| i % W).min().unwrap(), lit.iter().map(|i| i % W).max().unwrap());
            let (y0, y1) = (lit[0] / W, lit[lit.len() - 1] / W);
            let numbers: Vec<u8> = (0..W * H).map(|i| if (x0..=x1).contains(&(i % W)) && (y0..=y1).contains(&(i / W)) && s.numbers[i] != SPRITE { s.numbers[i] } else { OUTSIDE }).collect();
            let mut colours: Vec<u8> = palette.iter().flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8]).collect();
            colours.resize(256 * 3, 0);
            let name = self.folder.join(format!("{:06}.original.png", s.first));
            let mut e = png::Encoder::new(std::fs::File::create(&name).unwrap(), W as u32, H as u32);
            e.set_color(png::ColorType::Indexed);
            e.set_depth(png::BitDepth::Eight);
            e.set_palette(colours);
            e.write_header().unwrap().write_image_data(&numbers).unwrap();
            println!("{} seen in {} frames, {} x {} at {x0},{y0}", name.display(), s.frames, x1 - x0 + 1, y1 - y0 + 1);
        }
    }
}

impl Host for Out {
    fn wants_numbers(&self) -> bool {
        true
    }
    fn numbers(&mut self, n: &[u8], colours: &[u32; 64]) {
        let n = &n[..W * END];
        if n.iter().filter(|&&n| n != SPRITE && n & 15 != 0).count() < W * END / 4 {
            return;
        }
        let light: u32 = n.iter().filter(|&&n| n != SPRITE).map(|&n| colours[n as usize]).map(|c| (c >> 16 & 255) + (c >> 8 & 255) + (c & 255)).sum();
        let like = |s: &Seen| {
            let both = s.numbers.iter().zip(n).filter(|&(&a, &b)| a != SPRITE && b != SPRITE && (a & 15 != 0 || b & 15 != 0));
            let (same, all) = both.fold((0, 0), |(s, n), (a, b)| (s + (a == b) as usize, n + 1));
            // enough of both has to be on show to tell
            let lit = |n: &[u8]| n.iter().filter(|&&n| n != SPRITE && n & 15 != 0).count();
            same * 100 >= all * 95 && all * 2 > lit(&s.numbers).max(lit(n))
        };
        if let Some(s) = self.seen.iter_mut().rev().find(|s| like(s)) {
            s.frames += 1;
            s.numbers.iter_mut().zip(n).filter(|(a, _)| **a == SPRITE).for_each(|(a, b)| *a = *b);
            if light > 0 {
                *s.colours.entry(*colours).or_default() += 1;
            }
        } else {
            let colours = if light > 0 { [(*colours, 1)].into() } else { Default::default() };
            self.seen.push(Seen { numbers: n.to_vec(), colours, frames: 1, first: self.frame });
        }
    }
    fn frame(&mut self, _: &[u32], _: usize, _: usize, _: usize) {
        self.frame += 1;
        if self.frame >= self.frames {
            self.save_all();
            std::process::exit(0);
        }
    }
    fn audio(&mut self, _: &[(i16, i16)]) {}
    fn pad(&mut self) -> u16 {
        self.script.iter().filter(|(f, _, n)| self.frame >= *f && self.frame < f + n).fold(0, |a, s| a | s.1)
    }
    fn save(&mut self, _: &[u8]) {}
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut script = Vec::new();
    if let Some(p) = a.get(4).filter(|p| *p != "-") {
        for l in std::fs::read_to_string(p).unwrap().lines() {
            let t: Vec<&str> = l.split_whitespace().collect();
            if t.len() < 2 { continue; }
            let b = ["up", "down", "left", "right", "b", "c", "a", "start"].iter().position(|n| *n == t[1]).map_or(0, |i| 1 << i);
            script.push((t[0].parse().unwrap(), b, t.get(2).map_or(6, |v| v.parse().unwrap())));
        }
    }
    let mut m = Machine::new(Some(Disc::open(Path::new(&a[1])).unwrap()));
    m.skip_options = true;
    if let Some(p) = a.get(5) {
        m.brm.load_bytes(&std::fs::read(p).unwrap());
    }
    sched::run(m, Box::new(Out { frame: 0, frames: a[2].parse().unwrap(), folder: a[3].clone().into(), script, seen: Vec::new() }));
}
