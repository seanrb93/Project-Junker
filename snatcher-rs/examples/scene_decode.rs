//! Decodes scene pictures straight from the disc (see `snatcher::scenes`).
//!
//! usage: scene_decode <cue> <DATA_xx.BIN> <scene#> <out.ppm>   (the window's 192 x 128, sprites that start visible)
//!        scene_decode <cue> --all <dir>                         (every scene that loads a plane map)

use snatcher::disc::Disc;
use snatcher::scenes::{parse_scene, picture, scene_table, WINDOW};

fn write_ppm(path: &str, px: &[u32], w: usize, h: usize) {
    let mut f = format!("P6
{} {}
255
", w, h).into_bytes();
    for &p in px {
        f.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
    }
    std::fs::write(path, f).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let disc = Disc::open(std::path::Path::new(&a[1])).expect("disc");
    let (w, h) = (WINDOW.2, WINDOW.3);
    if a[2] == "--all" {
        std::fs::create_dir_all(&a[3]).unwrap();
        let mut n = 0;
        // the DATA files with scene tables; files that aren't on the disc are skipped
        let mut names: Vec<String> = ["A0", "B0", "D0", "D1", "D2", "F0", "F4", "G0", "I0", "J0", "K1", "M0", "O0", "P0", "Q3", "Q5", "Q8", "S0", "S1", "S2", "T0", "U0"].iter().map(|n| format!("DATA_{n}.BIN")).collect();
        names.extend((0..16).map(|n| format!("DATA_H{n:02}.BIN")));
        names.extend((0..17).map(|n| format!("DATA_Y{n:02}.BIN")));
        for name in names {
            let Some(file) = disc.read_file(&name) else { continue };
            for (i, &rec) in scene_table(&file).iter().enumerate() {
                // only records that load a picture (a plane map)
                if !parse_scene(&file, rec).is_some_and(|s| s.loads.iter().any(|&(_, d)| d == 0xC000)) {
                    continue;
                }
                if let Some(px) = picture(&disc, &name, i) {
                    write_ppm(&format!("{}/{}_{:02}.ppm", a[3], name.trim_end_matches(".BIN"), i), &px, w, h);
                    n += 1;
                }
            }
        }
        println!("{n} pictures");
        return;
    }
    let px = picture(&disc, &a[2], a[3].parse().unwrap()).expect("scene");
    write_ppm(&a[4], &px, w, h);
}

