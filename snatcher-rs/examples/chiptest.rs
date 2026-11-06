//! Plays a register list through the port's sound chips (see tools/chip_test.py).
//! usage: chiptest <table.json> <out.raw>   table.json: [[port, reg, val] | ["wait", ms], ...]; out: 44100 Hz stereo s16

use snatcher::hw::{LINE_MCLK, MASTER_CLOCK, Machine, SUB_CLOCK};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&a[1]).unwrap();
    // minimal parse of a list of lists
    let mut items: Vec<Vec<String>> = Vec::new();
    for part in text.trim().trim_start_matches('[').trim_end_matches(']').split("], [") {
        items.push(part.trim_matches(|c| c == '[' || c == ']').split(", ").map(|s| s.trim_matches('"').to_string()).collect());
    }
    let mut m = Machine::new(None);
    m.audio.enabled = true;
    m.pcm.capture = true;
    let mut out = Vec::new();
    let mut acc = 0u64;
    for it in items {
        if it[0] == "wait" {
            let ms: u64 = it[1].parse().unwrap();
            let lines = ms * MASTER_CLOCK / 1000 / LINE_MCLK;
            for _ in 0..lines {
                acc += LINE_MCLK * SUB_CLOCK;
                m.pcm.run((acc / (MASTER_CLOCK * 384)) as u32);
                acc %= MASTER_CLOCK * 384;
                m.audio_line();
                for (l, r) in m.audio.out.drain(..) {
                    out.extend_from_slice(&l.to_le_bytes());
                    out.extend_from_slice(&r.to_le_bytes());
                }
            }
        } else {
            let (p, r, v): (u8, u8, u8) = (it[0].parse().unwrap(), it[1].parse().unwrap(), it[2].parse().unwrap());
            if p == 4 {
                m.psg.write(r);
            } else {
                m.ym.write(p, r);
                m.ym.write(p + 1, v);
            }
        }
    }
    std::fs::write(&a[2], out).unwrap();
}
