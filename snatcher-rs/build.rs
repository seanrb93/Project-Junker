//! Puts the subtitles and hints in the program: subtitles.tsv and hints.tsv from the folder SNATCHER_TEXTS names, seen from
//! this one, or nothing if it isn't set. They aren't in the repository.
//!
//! Embeds assets/snatcher.ico in the game's exe as resource 1. Writes the compiled resource file directly, so no
//! resource compiler is needed; the MSVC linker takes a .res file as it is.

use std::path::PathBuf;

fn u16le(o: &mut Vec<u8>, v: u16) {
    o.extend_from_slice(&v.to_le_bytes());
}
fn u32le(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_le_bytes());
}

/// One entry of a .res file: a header, with numeric type and name, then the data padded to 4 bytes.
fn resource(o: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    u32le(o, data.len() as u32);
    u32le(o, 32); // header size
    u16le(o, 0xFFFF);
    u16le(o, kind);
    u16le(o, 0xFFFF);
    u16le(o, name);
    u32le(o, 0); // data version
    u16le(o, 0x1030); // memory flags: moveable, pure, discardable
    u16le(o, 0x0409); // language
    u32le(o, 0); // version
    u32le(o, 0); // characteristics
    o.extend_from_slice(data);
    while o.len() % 4 != 0 {
        o.push(0);
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=SNATCHER_TEXTS");
    for name in ["subtitles.tsv", "hints.tsv"] {
        let text = std::env::var("SNATCHER_TEXTS").map_or(String::new(), |folder| {
            let file = PathBuf::from(folder).join(name);
            println!("cargo:rerun-if-changed={}", file.display());
            std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
        });
        std::fs::write(PathBuf::from(std::env::var("OUT_DIR").unwrap()).join(name), text.trim_start_matches('\u{feff}')).expect("write text");
    }
    const ICO: &str = "assets/snatcher.ico";
    println!("cargo:rerun-if-changed={ICO}");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let ico = std::fs::read(ICO).expect("icon file");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut res = Vec::new();
    // a .res file starts with an empty entry
    resource(&mut res, 0, 0, &[]);
    res[16..32].fill(0);

    let mut group = Vec::new();
    u16le(&mut group, 0);
    u16le(&mut group, 1);
    u16le(&mut group, count as u16);
    for i in 0..count {
        // the file's directory entry: the same fields as the resource's, except the last, which is an offset there
        let e = &ico[6 + i * 16..6 + (i + 1) * 16];
        let size = u32::from_le_bytes(e[8..12].try_into().unwrap()) as usize;
        let at = u32::from_le_bytes(e[12..16].try_into().unwrap()) as usize;
        resource(&mut res, 3, i as u16 + 1, &ico[at..at + size]); // RT_ICON
        group.extend_from_slice(&e[..12]);
        u16le(&mut group, i as u16 + 1);
    }
    resource(&mut res, 14, 1, &group); // RT_GROUP_ICON

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("snatcher.res");
    std::fs::write(&out, res).expect("write resource");
    println!("cargo:rustc-link-arg-bin=snatcher={}", out.display());
}
