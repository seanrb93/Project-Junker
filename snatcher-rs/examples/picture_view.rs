//! Dev tool: puts a PPM from the headless runner through the picture code, to look at a filter.
//! usage: picture_view <in.ppm> <out.ppm> <width> <height> <none|smooth|scanlines|crt> [brightness]

use snatcher::picture::render;
use snatcher::settings::{Filter, Scale};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let d = std::fs::read(&a[1]).unwrap();
    let mut fields = Vec::new();
    let mut i = 0;
    while fields.len() < 4 {
        let s = i;
        while !d[i].is_ascii_whitespace() {
            i += 1;
        }
        fields.push(String::from_utf8_lossy(&d[s..i]).to_string());
        i += 1;
    }
    let (w, h): (usize, usize) = (fields[1].parse().unwrap(), fields[2].parse().unwrap());
    let src: Vec<u32> = d[i..].chunks(3).map(|c| (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32).collect();
    let (dw, dh): (usize, usize) = (a[3].parse().unwrap(), a[4].parse().unwrap());
    let filter = match a[5].as_str() {
        "smooth" => Filter::Smooth,
        "scanlines" => Filter::Scanlines,
        "crt" => Filter::Crt,
        _ => Filter::None,
    };
    let mut buf = vec![0u32; dw * dh];
    render(&mut buf, dw, dh, &src, w, h, Scale::Fit, filter, a.get(6).and_then(|v| v.parse().ok()).unwrap_or(100), a.get(7).and_then(|v| v.parse().ok()).unwrap_or(55));
    let mut out = format!("P6\n{} {}\n255\n", dw, dh).into_bytes();
    for p in buf {
        out.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
    }
    std::fs::write(&a[2], out).unwrap();
}
