//! Runs the real game build's scheduler with no window: dumps frames and audio, and plays a scripted pad.
//!
//! usage: headless <cue> <frames> <outdir> [snap_every] [script]
//! script: lines of `frame button [hold]` (button: start a b c up down left right)
//! env SNAPS=first:last: also dump every frame in that range; HASHES=1: write hashes.txt, one line per frame

use snatcher::disc::Disc;
use snatcher::hw::Machine;
use snatcher::sched::{self, Host};
use std::path::Path;

struct Out {
    frame: u32,
    frames: u32,
    snap: u32,
    dir: String,
    wav: Vec<u8>,
    script: Vec<(u32, u16, u32)>,
    started: std::time::Instant,
    snaps: Option<(u32, u32)>,
    hashes: Option<Vec<u8>>,
    prev: [Vec<u32>; 2],
    log: snatcher::textlog::TextLog,
    log_view: Option<u32>,
    cdlog: bool,
    backlog: [usize; 4],
    pace: bool,
    pace_prev: Vec<u32>,
    ymlog: Option<std::io::BufWriter<std::fs::File>>,
}

impl Host for Out {
    fn frame(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) {
        self.frame += 1;
        if let Some(h) = self.hashes.as_mut() {
            let n = stride * 224.min(pixels.len() / stride);
            let d1 = pixels[..n].iter().zip(&self.prev[0]).filter(|(x, y)| x != y).count();
            let d2 = pixels[..n].iter().zip(&self.prev[1]).filter(|(x, y)| x != y).count();
            let line = format!("{} {} {}
", self.frame, d1, d2);
            h.extend_from_slice(line.as_bytes());
            self.prev.swap(0, 1);
            self.prev[0].clear();
            self.prev[0].extend_from_slice(&pixels[..n]);
        }
        if self.pace {
            let rows = &pixels[140 * stride..200 * stride];
            if rows != &self.pace_prev[..] {
                println!("textchange {}", self.frame);
                self.pace_prev.clear();
                self.pace_prev.extend_from_slice(rows);
            }
        }
        if self.log_view == Some(self.frame) {
            // a picture of the log viewer at this frame, and the same again scrolled back one screen
            let (vw, vh) = (snatcher::textlog::VIEW_W, snatcher::textlog::VIEW_H);
            let mut canvas = vec![0u32; vw * vh];
            let bottom = self.log.bottom();
            for (name, scroll) in [("log_end", bottom), ("log_back", bottom.saturating_sub(snatcher::textlog::VIEW_ROWS))] {
                self.log.draw(&mut canvas, pixels, w, h, stride, scroll);
                let mut ppm = format!("P6\n{} {}\n255\n", vw, vh).into_bytes();
                for p in &canvas {
                    ppm.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
                }
                std::fs::write(format!("{}/{}.ppm", self.dir, name), ppm).unwrap();
            }
            let rows: Vec<String> = self.log.rows().iter().map(|r| r.map(|l| l.text()).unwrap_or_default()).collect();
            std::fs::write(format!("{}/log.txt", self.dir), rows.join("\n")).unwrap();
        }
        let in_range = self.snaps.is_some_and(|(a, b)| self.frame >= a && self.frame <= b);
        if in_range || (self.snap > 0 && self.frame % self.snap == 0) {
            let mut ppm = format!("P6\n{} {}\n255\n", w, h).into_bytes();
            for y in 0..h {
                for p in &pixels[y * stride..y * stride + w] {
                    ppm.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
                }
            }
            std::fs::write(format!("{}/f{:05}.ppm", self.dir, self.frame), ppm).unwrap();
        }
        if self.frame >= self.frames {
            let mut hdr = Vec::new();
            hdr.extend_from_slice(b"RIFF");
            hdr.extend_from_slice(&(36 + self.wav.len() as u32).to_le_bytes());
            hdr.extend_from_slice(b"WAVEfmt ");
            hdr.extend_from_slice(&16u32.to_le_bytes());
            hdr.extend_from_slice(&1u16.to_le_bytes());
            hdr.extend_from_slice(&2u16.to_le_bytes());
            hdr.extend_from_slice(&44100u32.to_le_bytes());
            hdr.extend_from_slice(&(44100u32 * 4).to_le_bytes());
            hdr.extend_from_slice(&4u16.to_le_bytes());
            hdr.extend_from_slice(&16u16.to_le_bytes());
            hdr.extend_from_slice(b"data");
            hdr.extend_from_slice(&(self.wav.len() as u32).to_le_bytes());
            hdr.extend_from_slice(&self.wav);
            std::fs::write(format!("{}/out.wav", self.dir), hdr).unwrap();
            if let Some(l) = self.ymlog.as_mut() {
                use std::io::Write;
                let _ = l.flush();
            }
            if let Some(h) = &self.hashes {
                std::fs::write(format!("{}/hashes.txt", self.dir), h).unwrap();
            }
            println!("{} frames in {:.1}s", self.frame, self.started.elapsed().as_secs_f64());
            std::process::exit(0);
        }
    }
    fn audio(&mut self, samples: &[(i16, i16)]) {
        for (l, r) in samples {
            self.wav.extend_from_slice(&l.to_le_bytes());
            self.wav.extend_from_slice(&r.to_le_bytes());
        }
    }
    fn inspect(&mut self, m: &mut Machine) {
        if self.cdlog && self.frame % 30 == 0 {
            let w = |m: &Machine, a: usize| u16::from_be_bytes([m.prg_ram[a], m.prg_ram[a + 1]]);
            let l = |m: &Machine, a: usize| u32::from_be_bytes([m.prg_ram[a], m.prg_ram[a + 1], m.prg_ram[a + 2], m.prg_ram[a + 3]]);
            println!("f{} cd {:04x} track {} left {} q {} | 7856={:04x} 784e={:04x} 1511e={:02x} 15120={:04x} 7f80d={:02x} 7f80f={:02x} 7f900={:02x} pcm on {:02x} ctrl {:02x} ch0 {:x}/{:x}/{:x}", self.frame, m.cd.status_word(), m.cd.track_no, m.cd.left, m.cd.queue.len(), w(m, 0x7856), w(m, 0x784E), m.prg_ram[0x1511E], w(m, 0x15120), m.prg_ram[0x7F80D], m.prg_ram[0x7F80F], m.prg_ram[0x7F900], m.pcm.onoff, m.pcm.ctrl, m.pcm.ch[0].addr >> 11, m.pcm.ch[0].ls, m.pcm.ch[0].fd);
            println!("   ch0 stop {:04x} pos {:04x} active {:02x} | ch1 stop {:04x} pos {:04x} active {:02x}", w(m, 0x7F912), w(m, 0x7F910), m.prg_ram[0x7F914], w(m, 0x7F952), w(m, 0x7F950), m.prg_ram[0x7F954]);
            let _ = l;
        }
        if std::env::var("TEXTLOG").is_ok() {
            m.text_capture = true;
            let f = self.frame;
            for e in m.text_events.drain(..) {
                println!("{} {:?}", f, e);
                self.log.feed(e);
            }
            if self.log.font.is_none() {
                self.log.font = Some(snatcher::textlog::Font::from_machine(m));
            }
        }
        let b = m.audio.backlog();
        for i in 0..4 {
            self.backlog[i] = self.backlog[i].max(b[i]);
        }
        if self.frame + 1 == self.frames {
            println!("largest sound backlog (FM, PSG, PCM, CD), samples: {:?}", self.backlog);
        }
        if self.ymlog.is_some() {
            m.ym.log_writes = true;
            let f = self.frame;
            let l = self.ymlog.as_mut().unwrap();
            for (b, r, v) in m.ym.log.drain(..) {
                use std::io::Write;
                let _ = writeln!(l, "{} {} {:02x} {:02x}", f, b, r, v);
            }
        }
    }
    fn pad(&mut self) -> u16 {
        self.script.iter().filter(|(f, _, h)| self.frame >= *f && self.frame < *f + *h).fold(0, |a, (_, b, _)| a | b)
    }
    fn save(&mut self, data: &[u8]) {
        std::fs::write(format!("{}/save.sav", self.dir), data).unwrap();
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = a[3].clone();
    std::fs::create_dir_all(&dir).unwrap();
    let mut script = Vec::new();
    if let Some(p) = a.get(5) {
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
    let out = Out { frame: 0, frames: a[2].parse().unwrap(), snap: a.get(4).and_then(|v| v.parse().ok()).unwrap_or(0), dir, wav: Vec::new(), script, started: std::time::Instant::now(), snaps: std::env::var("SNAPS").ok().and_then(|v| { let (a, b) = v.split_once(':')?; Some((a.parse().ok()?, b.parse().ok()?)) }), hashes: std::env::var("HASHES").ok().map(|_| Vec::new()), prev: [vec![0; 320 * 224], vec![0; 320 * 224]], log: Default::default(), log_view: std::env::var("LOG_VIEW").ok().and_then(|v| v.parse().ok()), backlog: [0; 4], cdlog: std::env::var("CDLOG").is_ok(), pace: std::env::var("PACE").is_ok(), pace_prev: Vec::new(), ymlog: std::env::var("YMLOG").ok().map(|p| std::io::BufWriter::new(std::fs::File::create(p).unwrap())) };
    let mut m = Machine::new(Some(Disc::open(Path::new(&a[1])).unwrap()));
    if let Some(v) = std::env::var("LOAD_SPEED").ok().and_then(|v| v.parse().ok()) {
        m.cd.load_speed = v;
    }
    if let Ok(p) = std::env::var("SAV") {
        m.brm.load_bytes(&std::fs::read(p).unwrap());
    }
    sched::run(m, Box::new(out));
}
