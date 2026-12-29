//! Runs the game with no window and writes one line per frame: a hash of the picture, of the sound and of the RAM.
//! usage: fingerprint <disc> <frames> <out.txt> [script] [save]   (script: lines of `frame button [hold]`)
//! SHOTS=<n>: also writes every nth picture as <out>.<frame>.ppm
use snatcher::disc::Disc;
use snatcher::hw::Machine;
use snatcher::sched::{self, Host};
use std::io::Write;
use std::path::Path;

fn fnv(h: u64, b: impl Iterator<Item = u64>) -> u64 {
    b.fold(h, |h, x| (h ^ x).wrapping_mul(0x100000001b3))
}

struct Out {
    frame: u32,
    frames: u32,
    out: std::io::BufWriter<std::fs::File>,
    path: String,
    shots: u32,
    script: Vec<(u32, u16, u32)>,
    ram: u64,
    sound: u64,
}

impl Host for Out {
    fn gpu(&self) -> bool {
        std::env::var_os("GPU").is_some()
    }
    fn drawn_by(&mut self, who: Result<String, String>) {
        println!("drawn by {who:?}");
    }
    fn inspect(&mut self, m: &mut Machine) {
        m.stage.smooth_fades = std::env::var_os("FADES").is_some();
        // RESET=<n>: restarts the game every nth frame, as quick load does
        if let Some(n) = std::env::var("RESET").ok().and_then(|n| n.parse::<u32>().ok()) {
            if self.frame % n == n - 1 {
                self.frame += 1;
                m.bios_reset.unwrap()(m);
            }
        }
        let h = fnv(0xcbf29ce484222325, m.main_ram.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())));
        self.ram = if self.frame % 16 == 0 { fnv(h, m.prg_ram.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap()))) } else { h };
    }
    fn frame(&mut self, px: &[u32], w: usize, h: usize, stride: usize) {
        self.frame += 1;
        let p = (0..h).fold(0xcbf29ce484222325, |a, y| fnv(a, px[y * stride..y * stride + w].iter().map(|&v| v as u64)));
        writeln!(self.out, "{} {w}x{h} {p:016x} {:016x} {:016x}", self.frame, self.sound, self.ram).unwrap();
        if self.shots > 0 && self.frame % self.shots == 0 {
            let mut f = format!("P6\n{w} {h}\n255\n").into_bytes();
            for y in 0..h {
                f.extend(px[y * stride..y * stride + w].iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
            }
            std::fs::write(format!("{}.{:06}.ppm", self.path, self.frame), f).unwrap();
        }
    }
    fn audio(&mut self, s: &[(i16, i16)]) {
        self.sound = fnv(self.sound, s.iter().map(|&(l, r)| (l as u16 as u64) << 16 | r as u16 as u64));
        if self.frame >= self.frames {
            self.out.flush().unwrap();
            std::process::exit(0);
        }
    }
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
    let out = std::io::BufWriter::new(std::fs::File::create(&a[3]).unwrap());
    let shots = std::env::var("SHOTS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    sched::run(m, Box::new(Out { frame: 0, frames: a[2].parse().unwrap(), out, path: a[3].clone(), shots, script, ram: 0, sound: 0 }));
}
