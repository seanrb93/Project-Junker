//! Plays the game with no window and saves pictures as the window would show them, with replacement backgrounds.
//! usage: art_shots <disc> <frames> <art folder> <out folder> <every nth> <window width> <window height> [script] [save]
use snatcher::art::{self, Art, Painter, Shown};
use snatcher::disc::Disc;
use snatcher::hw::Machine;
use snatcher::sched::{self, Host};
use snatcher::settings::{Border, Filter, Scale};
use snatcher::{picture, subtitles};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

struct Out {
    frame: usize,
    frames: usize,
    arts: Vec<Arc<Art>>,
    folder: String,
    every: usize,
    size: (usize, usize),
    script: Vec<(usize, u16, usize)>,
    numbers: Vec<u8>,
    shown: Option<Shown>,
    painter: Painter,
    changes: Vec<(usize, bool)>,
    finding: f64,
    painting: (f64, usize),
}

impl Host for Out {
    fn wants_numbers(&self) -> bool {
        true
    }
    fn numbers(&mut self, n: &[u8], colours: &[u32; 64]) {
        let t = Instant::now();
        self.numbers = n.to_vec();
        let last = self.shown.take().map(|s| s.art);
        let was = last.is_some();
        self.shown = art::find(&self.arts, last.as_ref(), n, colours).map(|(a, up)| Shown { fade: a.fade(colours), art: a, up, raised: 0, tear: None });
        self.finding += t.elapsed().as_secs_f64();
        if was != self.shown.is_some() {
            self.changes.push((self.frame + 1, !was));
        }
    }
    fn frame(&mut self, px: &[u32], w: usize, h: usize, stride: usize) {
        self.frame += 1;
        if self.frame % self.every == 0 {
            if let Some(s) = &mut self.shown {
                let mut f: Vec<u32> = (0..h).flat_map(|y| px[y * stride..y * stride + w].to_vec()).collect();
                s.art.mark(&self.numbers, s.up, &mut f);
                s.raised = subtitles::raise_picture(&mut f, w, h);
                let mut plain = f.clone();
                art::unmark(&mut plain);
                let (dw, dh) = self.size;
                let mut buf = vec![0; dw * dh];
                let r = picture::layout(Scale::Fit, Border::Off, dw, dh);
                picture::render(&mut buf, dw, dh, &plain, w, h, r, Filter::None, 100, 0);
                let t = Instant::now();
                self.painter.paint(&mut buf, dw, r, &f, s, 100);
                self.painting = (self.painting.0 + t.elapsed().as_secs_f64(), self.painting.1 + 1);
                let mut e = png::Encoder::new(std::fs::File::create(format!("{}/{:06}.png", self.folder, self.frame)).unwrap(), dw as u32, dh as u32);
                e.set_color(png::ColorType::Rgb);
                e.set_compression(png::Compression::Fast);
                e.write_header().unwrap().write_image_data(&buf.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect::<Vec<_>>()).unwrap();
            }
        }
        if self.frame >= self.frames {
            println!("comes and goes at {:?}\nfinding {:.3} ms a frame, painting {:.3} ms", self.changes, self.finding * 1e3 / self.frame as f64, self.painting.0 * 1e3 / self.painting.1.max(1) as f64);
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
    if let Some(p) = a.get(8).filter(|p| *p != "-") {
        for l in std::fs::read_to_string(p).unwrap().lines() {
            let t: Vec<&str> = l.split_whitespace().collect();
            if t.len() < 2 { continue; }
            let b = ["up", "down", "left", "right", "b", "c", "a", "start"].iter().position(|n| *n == t[1]).map_or(0, |i| 1 << i);
            script.push((t[0].parse().unwrap(), b, t.get(2).map_or(6, |v| v.parse().unwrap())));
        }
    }
    let mut m = Machine::new(Some(Disc::open(Path::new(&a[1])).unwrap()));
    m.skip_options = true;
    if let Some(p) = a.get(9) {
        m.brm.load_bytes(&std::fs::read(p).unwrap());
    }
    let n = |i: usize| a[i].parse().unwrap();
    std::fs::create_dir_all(&a[4]).unwrap();
    let arts = art::load(Path::new(&a[3]));
    println!("{} pictures", arts.len());
    sched::run(m, Box::new(Out { frame: 0, frames: n(2), arts, folder: a[4].clone(), every: n(5), size: (n(6), n(7)), script, numbers: Vec::new(), shown: None, painter: Painter::default(), changes: Vec::new(), finding: 0.0, painting: (0.0, 0) }));
}
