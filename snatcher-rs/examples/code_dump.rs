//! Writes the game's code images from the disc, for coverage tracing: code_dump <image> <outdir>
//! ip.bin (loads at $FF0000), sp.bin ($6000), subcode.bin ($D400), DATA_D0/D1/D2/Y16 ($28000), and entries.txt:
//! every translated routine as `cpu image entry name`.

use snatcher::disc::Disc;
use snatcher::game::{main_tables, sub_o, sub_tables};
use std::path::Path;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let disc = Disc::open(Path::new(&a[1])).expect("disc");
    let out = Path::new(&a[2]);
    std::fs::create_dir_all(out).unwrap();
    let sys = disc.system_area();
    std::fs::write(out.join("ip.bin"), &sys[0x200..0x6800]).unwrap();
    // the main overlay, copied to $FFE100 (720 bytes from system area 0x7B00)
    std::fs::write(out.join("overlay.bin"), &sys[0x7B00..0x7B00 + 720]).unwrap();
    std::fs::write(out.join("sp.bin"), &sys[0x6800..0x8000]).unwrap();
    std::fs::write(out.join("subcode.bin"), disc.read_file("SUBCODE.BIN").unwrap()).unwrap();
    for n in ["DATA_D0", "DATA_D1", "DATA_D2", "DATA_Y16"] {
        std::fs::write(out.join(format!("{}.bin", n)), disc.read_file(&format!("{}.BIN", n)).unwrap()).unwrap();
    }
    let mut e = String::new();
    for t in main_tables() {
        for n in t {
            e += &format!("main main {:06x} {} {}\n", n.pc, n.name, n.blocking);
        }
    }
    for t in sub_tables() {
        for n in t {
            e += &format!("sub sub {:06x} {} {}\n", n.pc, n.name, n.blocking);
        }
    }
    for (name, t) in sub_o::OVERLAYS {
        let img = String::from_utf8_lossy(name).trim_end_matches("_BIN").to_string();
        for n in *t {
            e += &format!("sub {} {:06x} {} {}\n", img, n.pc, n.name, n.blocking);
        }
    }
    std::fs::write(out.join("entries.txt"), e).unwrap();
}
