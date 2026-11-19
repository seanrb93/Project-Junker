//! Compares two images of the disc, such as a `.cue`/`.bin` and a `.chd` made from it: their track lists, and every
//! sector as the game would read it.
//!
//! usage: disc_check <image> <other image>

use snatcher::disc::Disc;
use std::path::Path;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() != 3 {
        eprintln!("usage: disc_check <image> <other image>");
        std::process::exit(2);
    }
    let open = |p: &str| Disc::open(Path::new(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
    let (x, y) = (open(&a[1]), open(&a[2]));
    let mut bad = 0;
    println!("{:>5} {:>9} {:>9} {:>9}   (track, INDEX 00, INDEX 01, audio)", "", "", "", "");
    for (i, (s, t)) in x.tracks.iter().zip(&y.tracks).enumerate() {
        let same = s.number == t.number && s.is_audio == t.is_audio && s.start_lba == t.start_lba && s.pregap_lba == t.pregap_lba;
        println!("{:>5} {:>9?} {:>9} {:>5}   {}", s.number, s.pregap_lba, s.start_lba, s.is_audio, if same { "same".to_string() } else { format!("DIFFERS: {:?}", y.tracks[i]) });
        bad += !same as u32;
    }
    if x.tracks.len() != y.tracks.len() {
        println!("track count {} against {}", x.tracks.len(), y.tracks.len());
        bad += 1;
    }
    if x.total_sectors != y.total_sectors {
        println!("sectors {} against {}", x.total_sectors, y.total_sectors);
        bad += 1;
    }
    let mut differing = 0u32;
    for lba in 0..x.total_sectors.min(y.total_sectors) {
        let (s, t) = (x.read_raw_sector(lba), y.read_raw_sector(lba));
        // a data sector's header and error correction aren't the game's business: its 2048 bytes are compared there
        let audio = x.tracks.iter().rev().find(|tr| tr.pregap_lba.unwrap_or(tr.start_lba) <= lba).is_some_and(|tr| tr.is_audio);
        let same = match (&s, &t) {
            (Some(s), Some(t)) if audio => s == t,
            (Some(s), Some(t)) => s[16..16 + 2048] == t[16..16 + 2048],
            _ => false,
        };
        if !same {
            if differing < 10 {
                println!("sector {lba} ({}) differs", if audio { "audio" } else { "data" });
            }
            differing += 1;
        }
    }
    println!("{} of {} sectors differ", differing, x.total_sectors.min(y.total_sectors));
    bad += (differing > 0) as u32;
    println!("{}", if bad == 0 { "the images match" } else { "the images DIFFER" });
    std::process::exit(if bad == 0 { 0 } else { 1 });
}
