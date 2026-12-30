//! Scene pictures decoded straight from the disc, without running the game: the illustrated pictures shown in the
//! window above the text. Used for the border round the picture.
//!
//! How a scene gets on screen (traced in the game):
//! - The sub CPU loads DATA_xx.BIN to $28000. Its header long at +4 points at the scene table: words, each an offset
//!   from the table to a scene record ($F68E/$F69C).
//! - A scene record is a list of `type, length, data[length]` entries ending with a byte >= $80 ($F6A6):
//!   0 = palette script started in a $9000 slot ($E41A): `kind, delay, offset, count-1`, then longs pointing at
//!       palette data (`count` CRAM words each) up to $FFFF. `offset` is a byte offset into the palette buffer at
//!       $B6100 (main $FFEB80, DMA'd to CRAM); bit 7 selects the second buffer ($FFEC00, streamed to CRAM below
//!       line $88: the text area). Kinds: 1 copies the entries in turn, 6 cycles them, 2/4/9 fade towards the first.
//!   1 = graphics list ($7880, run by $E34E): 8-byte entries `long src, word delay, word VRAM address`, $FFFF ends.
//!       src points at a word (unpacked length) followed by an LZ stream ($F32C/$F348); the result goes to
//!       $B8000 (Word RAM) and the main CPU DMAs it to the VRAM address. $C000 is plane B, $E000 plane A.
//!   2 = sprite objects ($F708, see `parse_obj`); they are animated by their scripts ($F8C0) and the sprite table is
//!       built by $ED28/$EDA0. Others: object links and small settings.
//! - The picture is plane B (and plane A when the record loads one), 32x32 cells, H32 mode, no scroll; the
//!   window above the text shows screen x 32..223, y 8..135.

use crate::disc::Disc;
use crate::stage::rgb;

const BASE: usize = 0x28000;

fn be16(d: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([d[o], d[o + 1]])
}
fn be32(d: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

/// The game's LZ format ($F348 on the sub CPU, $FF1996 on the main CPU: the same algorithm). Returns the output and
/// the number of source bytes used. Control bits LSB first, a byte per 8 tokens; 0 = literal byte; 1 = code byte:
/// $00-$7F long match (offset = (code & $60) << 3 | next byte, length = (code & $1F) + 3; $1F ends),
/// $80-$BF short match (offset = code & $F, length = (code >> 4) - 6), $C0-$FF literal run of (code - $B8) bytes.
pub fn lz_unpack(src: &[u8]) -> Option<(Vec<u8>, usize)> {
    let mut out = Vec::new();
    let (mut p, mut bits, mut n) = (0usize, 0u8, 0u8);
    loop {
        if n == 0 {
            bits = *src.get(p)?;
            p += 1;
            n = 8;
        }
        let bit = bits & 1 != 0;
        bits >>= 1;
        n -= 1;
        let c = *src.get(p)?;
        p += 1;
        if !bit {
            out.push(c);
            continue;
        }
        let (off, len) = if c < 0x80 {
            if c == 0x1F {
                return Some((out, p));
            }
            let lo = *src.get(p)?;
            p += 1;
            ((((c as usize) << 3) & 0xFF00) | lo as usize, (c as usize & 0x1F) + 3)
        } else if c < 0xC0 {
            (c as usize & 0xF, (c as usize >> 4) - 6)
        } else {
            let k = c as usize - 0xB8;
            out.extend_from_slice(src.get(p..p + k)?);
            p += k;
            continue;
        };
        // an offset of 0 or beyond the start would read memory the stream never wrote; never seen on the disc
        if off == 0 || off > out.len() {
            return None;
        }
        for _ in 0..len {
            out.push(out[out.len() - off]);
        }
    }
}

/// $F32C: a length word, then an LZ stream. `off` is a file offset.
pub fn unpack_block(file: &[u8], off: usize) -> Option<Vec<u8>> {
    let len = be16(file.get(off..off + 2)?, 0) as usize;
    let (mut v, _) = lz_unpack(file.get(off + 2..)?)?;
    v.truncate(len);
    Some(v)
}

/// Offsets (in the file) of every record of the scene table at header long +4.
pub fn scene_table(file: &[u8]) -> Vec<usize> {
    if file.len() < 8 {
        return Vec::new();
    }
    let t = (be32(file, 4) as usize).wrapping_sub(BASE);
    if t >= file.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut first = usize::MAX;
    let mut i = 0;
    while t + 2 * i < first.min(file.len() - 1) {
        let o = be16(file, t + 2 * i) as usize;
        first = first.min(t + o);
        out.push(t + o);
        i += 1;
    }
    out
}

#[derive(Default, Debug)]
pub struct PalScript {
    pub kind: u8,
    /// byte offset into the palette buffers ($FFEB80, bit 7 = $FFEC00)
    pub offset: u8,
    pub count: usize,
    /// file offsets of each palette entry
    pub entries: Vec<usize>,
}

#[derive(Default, Debug)]
pub struct Scene {
    pub palettes: Vec<PalScript>,
    /// (file offset of the length word, VRAM address)
    pub loads: Vec<(usize, u16)>,
    pub objects: Vec<Obj>,
}

/// A sprite object from a type 2 record ($F708), as it starts: its first animation frame.
#[derive(Debug)]
pub struct Obj {
    pub slot: u8,
    /// byte $25 of the object; bit 1 hides it until its script first runs
    pub flags: u8,
    pub x: i16,
    pub y: i16,
    /// file offset of the first frame: word count-1, then per sprite `y, size<<8, tile attributes, x` (words)
    pub frame: Option<usize>,
    /// byte $16: with bit 7, bits 0-1 replace the palette line of every sprite
    pub pal: u8,
}

/// $F708: one object entry is `slot, flags, x.w, y.w, animation table.l, script offset.w` (12 bytes). The first
/// script entry (4 bytes) gives the first frame number unless it is $A1/$A7 (palette override, frame at +4).
fn parse_obj(file: &[u8], e: usize) -> Option<Obj> {
    let table = (be32(file, e + 6) as usize & 0xFF_FFFF).checked_sub(BASE)?;
    let script = (e + 12).wrapping_add(be16(file, e + 10) as i16 as isize as usize);
    let mut o = Obj { slot: file[e], flags: file[e + 1], x: be16(file, e + 2) as i16, y: be16(file, e + 4) as i16, frame: None, pal: 0 };
    let mut c = *file.get(script)?;
    for _ in 0..2 {
        if c < 0x80 {
            let w = file.get(table + 2 * c as usize..table + 2 * c as usize + 2)?;
            o.frame = Some(table.wrapping_add(be16(w, 0) as i16 as isize as usize));
            break;
        }
        if c != 0xA1 && c != 0xA7 {
            break;
        }
        o.pal = *file.get(script + 1)?;
        c = *file.get(script + 4)?;
    }
    Some(o)
}

pub fn parse_scene(file: &[u8], mut p: usize) -> Option<Scene> {
    let mut s = Scene::default();
    while *file.get(p)? < 0x80 {
        let (ty, len) = (file[p], *file.get(p + 1)? as usize);
        let body = file.get(p + 2..p + 2 + len)?;
        match ty {
            0 if body.len() >= 4 => {
                let mut ps = PalScript { kind: body[0], offset: body[2], count: body[3] as usize + 1, entries: Vec::new() };
                let mut q = 4;
                while q + 4 <= body.len() && be16(body, q) != 0xFFFF {
                    ps.entries.push((be32(body, q) as usize & 0xFF_FFFF).checked_sub(BASE)?);
                    q += 4;
                }
                s.palettes.push(ps);
            }
            1 => {
                let mut q = 0;
                while q + 8 <= body.len() && be16(body, q) != 0xFFFF {
                    let src = (be32(body, q) as usize & 0xFF_FFFF).checked_sub(BASE)?;
                    s.loads.push((src, be16(body, q + 6)));
                    q += 8;
                }
            }
            2 => {
                for e in (p + 2..p + 2 + len).step_by(12) {
                    if e + 12 <= p + 2 + len {
                        s.objects.extend(parse_obj(file, e));
                    }
                }
            }
            _ => {}
        }
        p += 2 + len;
    }
    Some(s)
}

/// VRAM and the main palette as the scene leaves them (from cleared memory), and which planes it loaded.
pub fn build(file: &[u8], s: &Scene) -> Option<(Vec<u8>, [u16; 64], bool, bool)> {
    let mut vram = vec![0u8; 0x10000];
    let (mut a, mut b) = (false, false);
    for &(src, dst) in &s.loads {
        let v = unpack_block(file, src)?;
        let d = dst as usize;
        let n = v.len().min(0x10000 - d);
        vram[d..d + n].copy_from_slice(&v[..n]);
        a |= d == 0xE000;
        b |= d == 0xC000;
    }
    Some((vram, colours(file, s, false), a, b))
}

/// The colours a scene settles on: the main ones, or those used below line $88.
pub fn colours(file: &[u8], s: &Scene, lower: bool) -> [u16; 64] {
    let mut cram = [0u16; 64];
    for ps in &s.palettes {
        if (ps.offset & 0x80 != 0) != lower || ps.entries.is_empty() {
            continue;
        }
        // the colours a picture settles on: the last entry of a one-shot sequence, else the first (fade target,
        // or the start of a cycle)
        let e = if ps.kind == 1 { ps.entries[ps.entries.len() - 1] } else { ps.entries[0] };
        if matches!(ps.kind, 3 | 5 | 10) {
            continue; // fades out
        }
        for i in 0..ps.count {
            let c = (ps.offset & 0x7F) as usize / 2 + i;
            if c < 64 && e + 2 * i + 2 <= file.len() {
                cram[c] = be16(file, e + 2 * i);
            }
        }
    }
    cram
}

/// Frame `k` of an object's table: each of its sprites' top, left, size and attributes.
pub fn frame(file: &[u8], table: usize, k: usize) -> Option<Vec<(i32, i32, u16, u16)>> {
    let word = |at: usize| file.get(at..at + 2).map(|w| be16(w, 0));
    let at = table.checked_add_signed(word(table + k * 2)? as i16 as isize)?;
    let count = word(at)? as usize + 1;
    if count > 64 {
        return None;
    }
    (0..count).map(|i| at + 2 + i * 8).map(|e| Some((word(e)? as i16 as i32, word(e + 6)? as i16 as i32, word(e + 2)?, word(e + 4)?))).collect()
}

/// The objects' first frames as a sprite list: (x, y, size, attributes), screen coordinates, first = on top.
pub fn sprites(file: &[u8], s: &Scene, hidden: bool) -> Vec<(i32, i32, u8, u16)> {
    let mut objs: Vec<&Obj> = s.objects.iter().collect();
    objs.sort_by_key(|o| o.slot); // $ED28 walks the slots at $7A00 upwards
    let mut out = Vec::new();
    for o in objs {
        let Some(f) = o.frame else { continue };
        if o.flags & 2 != 0 && !hidden {
            continue; // hidden until its script shows it
        }
        // a few records point outside their file (data the game had loaded elsewhere): skip those objects
        let Some(n) = file.get(f..f + 2).map(|w| be16(w, 0) as usize + 1) else { continue };
        if f + 2 + n * 8 > file.len() {
            continue;
        }
        for k in 0..n {
            let e = f + 2 + k * 8;
            let mut attr = be16(file, e + 4);
            if o.pal & 0x80 != 0 {
                attr = (attr & 0x9FFF) | ((o.pal as u16 & 3) << 13);
            }
            let y = be16(file, e) as i16 as i32 + o.y as i32;
            let x = be16(file, e + 6) as i16 as i32 + o.x as i32;
            out.push((x, y, file[e + 2], attr));
        }
    }
    out.truncate(64); // $EDA0 stops at $40 sprites
    out
}

/// Which layers `render_layer` draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    PlaneB,
    PlaneA,
    Sprites,
    /// plane A and the sprites without plane B: characters and props over the background
    Front,
    /// all three, as `render` composites them
    All,
}

/// Pixel (tx, ty) of the cell a plane or sprite entry `e` names: palette line * 16 + colour, 0 if clear.
fn tile_px(vram: &[u8], e: u16, mut tx: usize, mut ty: usize) -> u8 {
    if e & 0x0800 != 0 {
        tx = 7 - tx;
    }
    if e & 0x1000 != 0 {
        ty = 7 - ty;
    }
    let b = vram[(e as usize & 0x7FF) * 32 + ty * 4 + tx / 2];
    let c = if tx & 1 == 0 { b >> 4 } else { b & 15 };
    if c == 0 { 0 } else { ((e >> 13) & 3) as u8 * 16 + c }
}

/// Colour indexes (palette line * 16 + colour, 0 = nothing drawn) of the chosen layers, 256x256, with the console's
/// priority order (B low, A low, sprites low, B high, A high, sprites high).
fn indexes(vram: &[u8], plane_a: bool, plane_b: bool, spr: &[(i32, i32, u8, u16)], layer: Layer) -> Vec<u8> {
    let tile = |e: u16, tx: usize, ty: usize| tile_px(vram, e, tx, ty);
    let sprite_px = |x: i32, y: i32| -> (u8, bool) {
        for &(sx, sy, size, attr) in spr {
            let (w, h) = (((size >> 2) & 3) as i32 + 1, (size & 3) as i32 + 1);
            let (dx, dy) = (x - sx, y - sy);
            if dx < 0 || dy < 0 || dx >= w * 8 || dy >= h * 8 {
                continue;
            }
            let (mut cx, mut cy) = (dx / 8, dy / 8);
            if attr & 0x0800 != 0 {
                cx = w - 1 - cx;
            }
            if attr & 0x1000 != 0 {
                cy = h - 1 - cy;
            }
            let t = (attr & 0xF800) | ((attr & 0x7FF) + (cx * h + cy) as u16) & 0x7FF;
            let c = tile(t, (dx % 8) as usize, (dy % 8) as usize);
            if c != 0 {
                return (c, attr & 0x8000 != 0);
            }
        }
        (0, false)
    };
    let all = layer == Layer::All;
    let mut out = vec![0u8; 256 * 256];
    for y in 0..256 {
        for x in 0..256 {
            let mut layers = Vec::with_capacity(3);
            if plane_b && (all || layer == Layer::PlaneB) {
                let e = be16(vram, 0xC000 + ((y / 8) * 32 + x / 8) * 2);
                layers.push((tile(e, x % 8, y % 8), e & 0x8000 != 0));
            }
            if plane_a && (all || matches!(layer, Layer::PlaneA | Layer::Front)) {
                let e = be16(vram, 0xE000 + ((y / 8) * 32 + x / 8) * 2);
                layers.push((tile(e, x % 8, y % 8), e & 0x8000 != 0));
            }
            if all || matches!(layer, Layer::Sprites | Layer::Front) {
                layers.push(sprite_px(x as i32, y as i32));
            }
            let mut col = 0u8;
            for want_pri in [false, true] {
                for &(c, p) in &layers {
                    if p == want_pri && c != 0 {
                        col = c;
                    }
                }
            }
            out[y * 256 + x] = col;
        }
    }
    out
}

/// Planes B then A, 256x256, with the console's priority order (B low, A low, sprites low, B high, A high, sprites
/// high); colour 0 is transparent.
pub fn render(vram: &[u8], cram: &[u16; 64], plane_a: bool, plane_b: bool, spr: &[(i32, i32, u8, u16)]) -> Vec<u32> {
    indexes(vram, plane_a, plane_b, spr, Layer::All).into_iter().map(|c| rgb(cram[c as usize])).collect()
}

/// `render` of one layer, or all, over transparency: 256x256, 0xAARRGGBB, alpha 0 where nothing is drawn (where
/// the console shows the backdrop colour).
pub fn render_layer(vram: &[u8], cram: &[u16; 64], plane_a: bool, plane_b: bool, spr: &[(i32, i32, u8, u16)], layer: Layer) -> Vec<u32> {
    indexes(vram, plane_a, plane_b, spr, layer)
        .into_iter()
        .map(|c| if c == 0 { 0 } else { 0xFF00_0000 | rgb(cram[c as usize]) })
        .collect()
}

/// A plane map of `w` x `h` cells at VRAM address `map`, over transparency: (w * 8) x (h * 8), 0xAARRGGBB. For
/// screens built by code rather than scene records (the Konami logo, the Investigation File panel), whose blocks
/// are put in place with `unpack_block`.
pub fn plane_rgba(vram: &[u8], cram: &[u16; 64], map: usize, w: usize, h: usize) -> Vec<u32> {
    let mut out = vec![0u32; w * 8 * h * 8];
    for y in 0..h * 8 {
        for x in 0..w * 8 {
            let c = tile_px(vram, be16(vram, map + ((y / 8) * w + x / 8) * 2), x % 8, y % 8);
            if c != 0 {
                out[y * w * 8 + x] = 0xFF00_0000 | rgb(cram[c as usize]);
            }
        }
    }
    out
}

/// Scene `n` of a DATA file's bytes as 256x256 0xAARRGGBB layers, the whole planes, in the order plane B, plane A,
/// sprites, front (A and sprites), all. With `hidden`, objects that start hidden are drawn too (characters often
/// are), in their first frame.
pub fn layers(file: &[u8], n: usize, hidden: bool) -> Option<[Vec<u32>; 5]> {
    let s = parse_scene(file, *scene_table(file).get(n)?)?;
    let (vram, cram, a, b) = build(file, &s)?;
    let spr = sprites(file, &s, hidden);
    Some([Layer::PlaneB, Layer::PlaneA, Layer::Sprites, Layer::Front, Layer::All].map(|l| render_layer(&vram, &cram, a, b, &spr, l)))
}

/// Scene `n`'s background, its planes without sprites: every pixel of `WINDOW`'s colour number, and the colours.
pub fn background(file: &[u8], n: usize) -> Option<(Vec<u8>, [u32; 64])> {
    let s = parse_scene(file, *scene_table(file).get(n)?)?;
    let (vram, cram, a, b) = build(file, &s)?;
    let (x, y, w, h) = WINDOW;
    let all = indexes(&vram, a, b, &[], Layer::All);
    Some(((y..y + h).flat_map(|y| all[y * 256 + x..y * 256 + x + w].iter().copied()).collect(), cram.map(rgb)))
}

/// Scene `n`'s front or back plane alone, whole: the colour number of every pixel, 256x256.
pub fn plane(file: &[u8], n: usize, front: bool) -> Option<Vec<u8>> {
    let (vram, _, a, b) = build(file, &parse_scene(file, *scene_table(file).get(n)?)?)?;
    Some(indexes(&vram, a, b, &[], if front { Layer::PlaneA } else { Layer::PlaneB }))
}

/// The window above the text, in the planes: x, y, width, height.
pub const WINDOW: (usize, usize, usize, usize) = (32, 8, 192, 128);

/// The shooting range's file and scene.
pub const RANGE: (&str, usize) = ("H06", 0);

/// Whether a place in the window is one of the range's meters, or the signs below them, that its sprites are drawn for.
pub fn meters(x: usize, y: usize) -> bool {
    !(1..191).contains(&x) || y >= 103 && !(8..184).contains(&x)
}

/// Scene `n` of `file` (such as "DATA_S0.BIN") as the window above the text shows it when it opens, with the sprites
/// that start visible: 192 x 128, 0xRRGGBB, top row first.
pub fn picture(disc: &Disc, file: &str, n: usize) -> Option<Vec<u32>> {
    let data = disc.read_file(file)?;
    let s = parse_scene(&data, *scene_table(&data).get(n)?)?;
    let (vram, cram, a, b) = build(&data, &s)?;
    let img = render(&vram, &cram, a, b, &sprites(&data, &s, false));
    let (x0, y0, w, h) = WINDOW;
    Some((y0..y0 + h).flat_map(|y| img[y * 256 + x0..y * 256 + x0 + w].iter().copied()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_cut_short_has_no_scenes() {
        assert!((0..12).all(|n| scene_table(&vec![0; n]).is_empty()));
    }

    #[test]
    fn unpacks_literals_runs_and_matches() {
        // control bits, lowest first: three literals, then codes: a short match 3 back for 2, and the end
        let (out, used) = lz_unpack(&[0b0001_1000, b'a', b'b', b'c', 0x83, 0x1F]).unwrap();
        assert_eq!(out, b"abcab");
        assert_eq!(used, 6);
        // a code of $C0 or more is a run of that less $B8 literal bytes
        let (out, _) = lz_unpack(&[0b11, 0xC0, b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', 0x1F]).unwrap();
        assert_eq!(out, b"12345678");
    }
}
