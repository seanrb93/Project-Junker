//! Dev tool: runs the game headless with a scripted pad and dumps video memory at chosen frames, to find where
//! screens that aren't scene records get their graphics.
//! usage: vram_dump <cue> <frames,...> <out dir> [pad script] (script lines: `frame button [hold]`)
//! env SAV=<file> loads a save first; SKIP_OPTIONS=1 as in `headless`.
//! Per frame f: `vram<f>.bin` (64 KiB), `cram<f>.bin` (64 words, big-endian), `vsram<f>.bin`, `reg<f>.bin` (32
//! registers), `frame<f>.ppm`, and `mem<f>.bin` (sub CPU program RAM).

use snatcher::disc::Disc;
use snatcher::hw::Machine;
use snatcher::sched::{self, Host};
use std::path::Path;

struct Out {
    frame: u32,
    at: Vec<u32>,
    dir: String,
    script: Vec<(u32, u16, u32)>,
    last: Vec<u32>,
}

impl Host for Out {
    fn frame(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) {
        self.frame += 1;
        if self.at.contains(&self.frame) {
            let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
            for y in 0..h {
                for p in &pixels[y * stride..y * stride + w] {
                    ppm.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
                }
            }
            std::fs::write(format!("{}/frame{}.ppm", self.dir, self.frame), ppm).unwrap();
        }
    }
    fn audio(&mut self, _s: &[(i16, i16)]) {}
    fn pad(&mut self) -> u16 {
        self.script.iter().filter(|(f, _, h)| self.frame >= *f && self.frame < *f + *h).fold(0, |a, (_, b, _)| a | b)
    }
    fn save(&mut self, _d: &[u8]) {}
    fn inspect(&mut self, m: &mut Machine) {
        if self.at.contains(&self.frame) {
            let f = self.frame;
            let d = &self.dir;
            std::fs::write(format!("{d}/vram{f}.bin"), &m.vdp.vram).unwrap();
            std::fs::write(format!("{d}/cram{f}.bin"), m.vdp.cram.iter().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>()).unwrap();
            std::fs::write(format!("{d}/vsram{f}.bin"), m.vdp.vsram.iter().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>()).unwrap();
            std::fs::write(format!("{d}/reg{f}.bin"), m.vdp.reg).unwrap();
            std::fs::write(format!("{d}/mem{f}.bin"), &m.prg_ram).unwrap();
        }
        if self.frame >= *self.last.last().unwrap() {
            std::process::exit(0);
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let at: Vec<u32> = a[2].split(',').filter_map(|v| v.parse().ok()).collect();
    let mut last = at.clone();
    last.sort();
    let dir = a[3].clone();
    std::fs::create_dir_all(&dir).unwrap();
    let mut script = Vec::new();
    if let Some(p) = a.get(4) {
        for l in std::fs::read_to_string(p).unwrap().lines() {
            let t: Vec<&str> = l.split_whitespace().collect();
            if t.len() >= 2 {
                let b = match t[1] {
                    "up" => 1,
                    "down" => 2,
                    "left" => 4,
                    "right" => 8,
                    "b" => 16,
                    "c" => 32,
                    "a" => 64,
                    "start" => 128,
                    _ => 0,
                };
                script.push((t[0].parse().unwrap(), b, t.get(2).map(|v| v.parse().unwrap()).unwrap_or(6)));
            }
        }
    }
    let mut m = Machine::new(Some(Disc::open(Path::new(&a[1])).unwrap()));
    m.skip_options = std::env::var("SKIP_OPTIONS").is_ok();
    if let Ok(p) = std::env::var("SAV") {
        m.brm.load_bytes(&std::fs::read(p).unwrap());
    }
    sched::run(m, Box::new(Out { frame: 0, at, dir, script, last }));
}
