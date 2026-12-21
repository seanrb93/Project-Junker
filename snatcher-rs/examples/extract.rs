//! Writes SUBCODE.BIN and the script files SP00..SP99 (with or without .BIN) to a folder. usage: extract <image> <outdir>
fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 3 {
        eprintln!("usage: extract <image> <outdir>");
        std::process::exit(1);
    }
    let d = snatcher::disc::Disc::open(std::path::Path::new(&a[1])).unwrap();
    std::fs::create_dir_all(&a[2]).unwrap();
    let names = ["SUBCODE.BIN".to_string()].into_iter().chain((0..100).flat_map(|i| [format!("SP{i:02}"), format!("SP{i:02}.BIN")]));
    for n in names {
        if let Some(b) = d.read_file(&n) {
            std::fs::write(format!("{}/{}", a[2], n), b).unwrap();
        }
    }
}
