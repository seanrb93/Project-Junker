//! Borders round the picture, made from the player's own disc: none of their art is included.
//!
//! 1, blueprint: the Snatcher blueprint (`DATA_D1.BIN`, scene 11) fills the bars at the game's own pixel size. The
//! left bar shows the sheet's left edge with the chrome SNATCHER logo (`DATA_D0.BIN`, scene 0, plane A, off its black
//! banner) reading up it, outlined in the blueprint's own ink; the right bar shows the Snatcher drawn on the sheet, its
//! skull a third of the way in.

use crate::disc::Disc;
use crate::picture::{Rect, lerp};
use crate::scenes;
use crate::settings::Border;

/// The blueprint's darkest ink, for the logo's outline.
const INK: u32 = crate::hw::vdp_render::cram_rgb(0x0600, 0);

/// Width, height, 0xAARRGGBB.
type Image = (usize, usize, Vec<u32>);

/// A border's pictures.
pub enum Art {
    Blueprint(Blueprint),
    Pair(Pair),
}

impl Art {
    /// `border`'s pictures, decoded from the disc. None for `Off`, or if the disc doesn't have them.
    pub fn from_disc(disc: &Disc, border: Border) -> Option<Art> {
        Some(match border {
            Border::Off => return None,
            Border::Blueprint => Art::Blueprint(blueprint(disc)?),
            Border::Jamie => Art::Pair(jamie(disc)?),
            Border::Mika => Art::Pair(mika(disc)?),
            Border::Katrina => Art::Pair(katrina(disc)?),
            Border::MetalGear => Art::Pair(metal_gear(disc)?),
        })
    }

    /// Fills the bars round the picture at `r`.
    pub fn draw(&self, buf: &mut [u32], dw: usize, dh: usize, r: Rect) {
        match self {
            Art::Blueprint(art) => draw_blueprint(buf, dw, dh, r, art),
            Art::Pair(art) => draw_pair(buf, dw, dh, r, art),
        }
    }
}

pub struct Blueprint {
    /// the sheet, 0xAARRGGBB
    sheet: Image,
    /// the logo turned to read upwards and outlined
    logo: Image,
}

/// Where across the sheet the blueprint's Snatcher's skull is.
const SKULL: f32 = 0.5;

/// The sheet, 256 x 224, and the logo off its banner.
fn blueprint(disc: &Disc) -> Option<Blueprint> {
    let sheet_file = disc.read_file("DATA_D1.BIN")?;
    let all = scenes::layers(&sheet_file, 11, false)?.into_iter().nth(4)?;
    let sheet = (256, 224, all.get(..256 * 224)?.iter().map(|p| 0xFF00_0000 | p).collect());
    let logo_file = disc.read_file("DATA_D0.BIN")?;
    let plane_a = scenes::layers(&logo_file, 0, false)?.into_iter().nth(1)?;
    let logo = off_banner(&plane_a, 256, 256)?;
    Some(Blueprint { sheet, logo: outlined(&turn_up(&logo), INK) })
}

/// The logo off its banner: the black that reaches the edge of the plane goes, as does anything not drawn; cropped.
fn off_banner(plane: &[u32], w: usize, h: usize) -> Option<Image> {
    let mut px = plane.to_vec();
    let clear = |p: u32| p >> 24 == 0 || p & 0xFF_FFFF == 0;
    let mut stack: Vec<(usize, usize)> = (0..w).flat_map(|x| [(x, 0), (x, h - 1)]).chain((0..h).flat_map(|y| [(0, y), (w - 1, y)])).collect();
    let mut seen = vec![false; w * h];
    while let Some((x, y)) = stack.pop() {
        let i = y * w + x;
        if seen[i] || !clear(px[i]) {
            continue;
        }
        seen[i] = true;
        px[i] = 0;
        if x > 0 {
            stack.push((x - 1, y));
        }
        if x + 1 < w {
            stack.push((x + 1, y));
        }
        if y > 0 {
            stack.push((x, y - 1));
        }
        if y + 1 < h {
            stack.push((x, y + 1));
        }
    }
    crop_drawn(&(w, h, px))
}

/// `img` with a pixel of room all round and a one-pixel outline of `ink` where it meets what's clear.
fn outlined(img: &Image, ink: u32) -> Image {
    let (w, h, px) = img;
    let (lw, lh) = (w + 2, h + 2);
    let mut out = vec![0u32; lw * lh];
    for y in 0..*h {
        for x in 0..*w {
            if px[y * w + x] >> 24 != 0 {
                out[(y + 1) * lw + x + 1] = 0xFF00_0000 | px[y * w + x];
            }
        }
    }
    let solid = out.clone();
    for y in 0..lh {
        for x in 0..lw {
            if solid[y * lw + x] != 0 {
                continue;
            }
            let near = (y.saturating_sub(1)..(y + 2).min(lh)).any(|yy| (x.saturating_sub(1)..(x + 2).min(lw)).any(|xx| solid[yy * lw + xx] != 0));
            if near {
                out[y * lw + x] = 0xFF00_0000 | ink;
            }
        }
    }
    (lw, lh, out)
}

/// How far column `x` has gone from the left bar's art to the right's, of 256: above and below the picture at `r` the
/// two meet, and they needn't fit together, so one fades into the other over the middle half.
fn across(x: usize, r: Rect) -> u32 {
    ((x as f32 - r.x as f32) / r.w as f32 * 512.0 - 128.0).clamp(0.0, 256.0) as u32
}

/// Fills the bars round the picture at `r` with the blueprint border.
fn draw_blueprint(buf: &mut [u32], dw: usize, dh: usize, r: Rect, art: &Blueprint) {
    if buf.len() < dw * dh || r.w == 0 || r.h == 0 {
        return;
    }
    // game pixels, which aren't square
    let (bw, bh, sheet) = &art.sheet;
    let (bw, bh) = (*bw, *bh);
    if bw == 0 || bh == 0 {
        return;
    }
    // the game's pixels, which aren't square: as many to the picture's width and height as the game has
    let (sx, sy) = (r.w as f32 / 256.0, r.h as f32 / 224.0);
    let right = r.x + r.w;
    // the right bar's first column in the sheet: the Snatcher's skull a third of the way across the bar
    let skull_from = SKULL * bw as f32 - (dw - right) as f32 / 3.0 / sx;
    for y in 0..dh {
        let gy = ((y as f32 - r.y as f32) / sy).floor() as i32;
        let row = gy.rem_euclid(bh as i32) as usize * bw;
        let inside_rows = (r.y..r.y + r.h).contains(&y);
        for x in 0..dw {
            if inside_rows && (r.x..right).contains(&x) {
                continue;
            }
            let at = |gx: f32| sheet[row + (gx.floor() as i32).rem_euclid(bw as i32) as usize];
            buf[y * dw + x] = lerp(at(x as f32 / sx), at(skull_from + (x as f32 - right as f32) / sx), across(x, r));
        }
    }
    // only beside the picture: a tall window's bars above and below get the sheet alone
    if r.x < 24 {
        return;
    }
    // the logo up the middle of the left bar, keeping the game's pixel shape
    let aspect = sx / sy;
    let (lw, lh, _) = &art.logo;
    let ky = (r.x as f32 * 0.6 / (*lw as f32 * aspect)).min(dh as f32 * 0.45 / *lh as f32);
    let (pw, ph) = (*lw as f32 * ky * aspect, *lh as f32 * ky);
    let x = ((r.x as f32 - pw) / 2.0) as usize;
    let y = ((dh as f32 - ph) / 2.0).max(0.0) as usize;
    blit(buf, dw, dh, &art.logo, x, y, ky * aspect, ky);
}

/// `img` (0xAARRGGBB) drawn at (x, y), each of its pixels `kx` x `ky` window pixels; what's clear left alone.
#[allow(clippy::too_many_arguments)]
fn blit(buf: &mut [u32], dw: usize, dh: usize, img: &(usize, usize, Vec<u32>), x: usize, y: usize, kx: f32, ky: f32) {
    let (w, h, px) = img;
    if kx <= 0.0 || ky <= 0.0 {
        return;
    }
    let (pw, ph) = ((*w as f32 * kx) as usize, (*h as f32 * ky) as usize);
    for yy in 0..ph.min(dh.saturating_sub(y)) {
        let src = ((yy as f32 / ky) as usize).min(h - 1) * w;
        for xx in 0..pw.min(dw.saturating_sub(x)) {
            let p = px[src + ((xx as f32 / kx) as usize).min(w - 1)];
            if p >> 24 != 0 {
                buf[(y + yy) * dw + x + xx] = p & 0xFF_FFFF;
            }
        }
    }
}

/// What's drawn of `img` (not clear), cropped to it.
fn crop_drawn(img: &Image) -> Option<Image> {
    let (w, h, px) = img;
    let drawn = |x: usize, y: usize| px[y * w + x] >> 24 > 8;
    let xs: Vec<usize> = (0..*w).filter(|&x| (0..*h).any(|y| drawn(x, y))).collect();
    let ys: Vec<usize> = (0..*h).filter(|&y| (0..*w).any(|x| drawn(x, y))).collect();
    let (x0, x1, y0, y1) = (*xs.first()?, *xs.last()?, *ys.first()?, *ys.last()?);
    Some((x1 - x0 + 1, y1 - y0 + 1, (y0..=y1).flat_map(|y| px[y * w + x0..=y * w + x1].iter().copied()).collect()))
}

/// Turned a quarter to the left, to read upwards.
fn turn_up(img: &Image) -> Image {
    let (w, h, px) = img;
    let mut out = vec![0; w * h];
    for y in 0..*w {
        for x in 0..*h {
            out[y * h + x] = px[x * w + w - 1 - y];
        }
    }
    (*h, *w, out)
}

/// 2, the intro's car: the Neo Kobe skyline under the intro's cast list (`DATA_D0.BIN`, scene 2) fills both bars, as
/// large as fills the window's height; over it, framed in black, Jamie's close-up in the fur coat (scene 13, the first
/// of its sprites) on the left, and Gillian's (scene 13, plane A) on the right, at the game's own pixel size, each as
/// wide as its bar allows, centred on the face.
pub struct Pair {
    back: Image,
    left: Image,
    /// the right bar's close-up, if it has one
    right: Option<Image>,
    /// where across each close-up its face is
    faces: (f32, f32),
    /// where across `back` the right bar is centred; without it, the right bar shows `back`'s right edge
    back_right: Option<f32>,
    /// how far across `back` the left bar may reach, so that it doesn't show what the right bar is centred on; for a
    /// bar wider than that, `back` is enlarged until it fits, its foot cut off
    left_until: Option<f32>,
}

/// Where in `DATA_D0.BIN` the skyline's 64 colours are.
const SKYLINE_COLOURS: usize = 0x36F60;
/// Where across each close-up its face is.
const FACES: (f32, f32) = (0.58, 0.66);

/// Border 2's pictures.
fn jamie(disc: &Disc) -> Option<Pair> {
    let data = disc.read_file("DATA_D0.BIN")?;
    // the skyline: scene 2's planes, 32 cells across and 64 down, A over B, as the screen shows them (no scroll). Its
    // script loads only the first half of its 64 colours; the game has them all by the time the city shows
    let s = scenes::parse_scene(&data, *scenes::scene_table(&data).get(2)?)?;
    let (vram, mut cram, _, _) = scenes::build(&data, &s)?;
    let colours = data.get(SKYLINE_COLOURS..SKYLINE_COLOURS + 128)?;
    for (i, c) in cram.iter_mut().enumerate() {
        *c = u16::from_be_bytes([colours[2 * i], colours[2 * i + 1]]);
    }
    let back = scenes::plane_rgba(&vram, &cram, 0xC000, 32, 64);
    let front = scenes::plane_rgba(&vram, &cram, 0xE000, 32, 64);
    let street = (256, 224, (0..256 * 224).map(|i| if front[i] >> 24 != 0 { front[i] } else { 0xFF00_0000 | back[i] }).collect());
    // her panel: the sprites at the left of scene 13, hidden ones too (it starts hidden), 80 wide, which leaves out the
    // eyes and hand beside it
    let car = scenes::layers(&data, 13, true)?;
    let (w, _, px) = crop_drawn(&(256, 256, car[2].clone()))?;
    let h = px.len() / w;
    let jamie = crop_drawn(&(80.min(w), h, (0..h).flat_map(|y| px[y * w..y * w + 80.min(w)].iter().copied()).collect()))?;
    let gillian = crop_drawn(&(256, 256, car[1].clone()))?;
    Some(Pair { back: street, left: jamie, right: Some(gillian), faces: FACES, back_right: None, left_until: None })
}

/// 3, Mika: Junker HQ's reception with her in the booth (`DATA_H00.BIN`, scene 0, its sprites included) fills both bars
/// as border 2's skyline does, the doorway in the left bar and, in the right, the booth with her in it in the middle of
/// the bar; her close-up there (scene 1, plane B) is framed on the left, centred on her.
/// Where across the booth scene she sits.
const MIKA_IN_BOOTH: f32 = 0.69;

/// Border 3's pictures, each the window's part of its scene.
fn mika(disc: &Disc) -> Option<Pair> {
    let data = disc.read_file("DATA_H00.BIN")?;
    let window = |n: usize, layer: usize| -> Option<Image> {
        let px = scenes::layers(&data, n, false)?.into_iter().nth(layer)?;
        let (x0, y0, w, h) = scenes::WINDOW;
        Some((w, h, (y0..y0 + h).flat_map(|y| px[y * 256 + x0..y * 256 + x0 + w].iter().map(|p| 0xFF00_0000 | p)).collect()))
    };
    Some(Pair { back: window(0, 4)?, left: window(1, 0)?, right: None, faces: (0.47, 0.0), back_right: Some(MIKA_IN_BOOTH), left_until: None })
}

/// 4, Katrina: the Seed house's room with her standing in it (`DATA_G0.BIN`, scene 4) fills both bars as border 3's
/// reception does, her in the middle of the right bar; her talking portrait there (scene 15, the sprites it draws under
/// the picture, in the colours it gives them there) is framed on the left.
/// Where across the room she stands.
const KATRINA_IN_ROOM: f32 = 0.5;
/// Where a talking portrait is drawn, under the picture: x, y, width, height.
const PORTRAIT: (usize, usize, usize, usize) = (96, 149, 64, 64);

/// Border 4's pictures.
fn katrina(disc: &Disc) -> Option<Pair> {
    let data = disc.read_file("DATA_G0.BIN")?;
    let room = window_part(&data, 4, 0, scenes::WINDOW.2)?;
    Some(Pair { back: room, left: portrait(&data, 15)?, right: None, faces: (0.54, 0.0), back_right: Some(KATRINA_IN_ROOM), left_until: None })
}

/// Columns `from..to` of scene `n`'s picture window, everything it draws.
fn window_part(data: &[u8], n: usize, from: usize, to: usize) -> Option<Image> {
    let all = scenes::layers(data, n, false)?.into_iter().nth(4)?;
    let (x0, y0, _, h) = scenes::WINDOW;
    Some((to - from, h, (y0..y0 + h).flat_map(|y| all[y * 256 + x0 + from..y * 256 + x0 + to].iter().map(|p| 0xFF00_0000 | p)).collect()))
}

/// The talking portrait scene `n` draws under the picture, in the colours it has there (the second of the scene's
/// palette buffers).
fn portrait(data: &[u8], n: usize) -> Option<Image> {
    let mut s = scenes::parse_scene(data, *scenes::scene_table(data).get(n)?)?;
    for p in &mut s.palettes {
        p.offset &= 0x7F;
    }
    let (vram, cram, _, _) = scenes::build(data, &s)?;
    let spr = scenes::render_layer(&vram, &cram, false, false, &scenes::sprites(data, &s, true), scenes::Layer::Sprites);
    let (px, py, pw, ph) = PORTRAIT;
    Some((pw, ph, (py..py + ph).flat_map(|y| spr[y * 256 + px..y * 256 + px + pw].iter().map(|p| 0xFF00_0000 | p)).collect()))
}

/// 5, Metal Gear Mk-II: him walking down a corridor (`DATA_H07.BIN`, scene 0, the part of the window it draws) fills
/// both bars as border 3's reception does, him in the middle of the right bar and the left bar stopping short of him
/// (on a wide window, the corridor enlarged until it does); his talking portrait (`DATA_A0.BIN`, scene 17) is framed on
/// the left.
/// The columns of the window the corridor is drawn in.
const CORRIDOR: (usize, usize) = (32, 160);
/// Where across the corridor he walks, and where he begins.
const METAL_GEAR_IN_CORRIDOR: f32 = 0.47;
const METAL_GEAR_FROM: f32 = 0.25;

/// Border 5's pictures.
fn metal_gear(disc: &Disc) -> Option<Pair> {
    let corridor = window_part(&disc.read_file("DATA_H07.BIN")?, 0, CORRIDOR.0, CORRIDOR.1)?;
    let left = portrait(&disc.read_file("DATA_A0.BIN")?, 17)?;
    Some(Pair { back: corridor, left, right: None, faces: (0.5, 0.0), back_right: Some(METAL_GEAR_IN_CORRIDOR), left_until: Some(METAL_GEAR_FROM) })
}

/// Fills the bars round the picture at `r` with any border but the first.
fn draw_pair(buf: &mut [u32], dw: usize, dh: usize, r: Rect, art: &Pair) {
    if buf.len() < dw * dh || r.w == 0 || r.h == 0 || [Some(&art.back), Some(&art.left), art.right.as_ref()].iter().flatten().any(|i| i.0 == 0 || i.1 == 0) {
        return;
    }
    let (sx, sy) = (r.w as f32 / 256.0, r.h as f32 / 224.0);
    let right = r.x + r.w;
    // the background as large as fills the height, keeping the pixels' shape: its left edge in the left bar, its
    // right edge (or the part `back_right` names) in the right
    let (bw, bh, back) = &art.back;
    let mut ky = dh as f32 / *bh as f32;
    let mut kx = ky * sx / sy;
    // larger still, if need be, for the left bar to fit in the part of it allowed
    if let Some(u) = art.left_until {
        let need = r.x as f32 / (*bw as f32 * u);
        if need > kx {
            kx = need;
            ky = kx * sy / sx;
        }
    }
    let right_from = match art.back_right {
        Some(c) => (*bw as f32 * c - (dw - right) as f32 / kx / 2.0).clamp(0.0, (*bw as f32 - (dw - right) as f32 / kx).max(0.0)),
        None => *bw as f32 - (dw - right) as f32 / kx,
    };
    for y in 0..dh {
        // when it's taller than the window, cut off below
        let gy = ((y as f32 / ky) as usize).min(bh - 1);
        let inside_rows = (r.y..r.y + r.h).contains(&y);
        for x in 0..dw {
            if inside_rows && (r.x..right).contains(&x) {
                continue;
            }
            // turned back at the left edge, as the right bar's part may start close to it
            let at = |gx: f32| back[gy * bw + (gx.abs() as usize).min(bw - 1)];
            buf[y * dw + x] = lerp(at(x as f32 / kx), at(right_from + (x as f32 - right as f32) / kx), across(x, r));
        }
    }
    // the close-ups, framed, in the middle of each bar
    let margin = (18.0 * r.h as f32 / 1080.0) as usize;
    let frame = (6.0 * r.h as f32 / 1080.0).max(1.0) as usize;
    for (img, face, x0, bar) in [(Some(&art.left), art.faces.0, 0, r.x), (art.right.as_ref(), art.faces.1, right, dw - right)] {
        let Some(img) = img else { continue };
        let (w, h, px) = img;
        let width = bar.saturating_sub(2 * margin).min((*w as f32 * sx) as usize);
        let height = ((*h as f32 * sy) as usize).min(dh);
        if width < 8 {
            continue;
        }
        let from = (*w as f32 * face - width as f32 / sx / 2.0).clamp(0.0, (*w as f32 - width as f32 / sx).max(0.0));
        let (px0, py0) = (x0 + (bar - width) / 2, (dh - height) / 2);
        for y in py0.saturating_sub(frame)..(py0 + height + frame).min(dh) {
            for x in px0.saturating_sub(frame)..(px0 + width + frame).min(dw) {
                let (dx, dy) = (x as isize - px0 as isize, y as isize - py0 as isize);
                buf[y * dw + x] = if (0..width as isize).contains(&dx) && (0..height as isize).contains(&dy) {
                    let gx = ((from + dx as f32 / sx) as usize).min(w - 1);
                    let gy = ((dy as f32 / sy) as usize).min(h - 1);
                    px[gy * w + gx] & 0xFF_FFFF
                } else {
                    0
                };
            }
        }
    }
}

#[cfg(test)]
mod pair_tests {
    use super::*;

    #[test]
    fn the_street_fills_the_bars_with_the_close_ups_framed_on_it() {
        let pic = |w: usize, h: usize, c: u32| (w, h, vec![0xFF00_0000 | c; w * h]);
        let art = Pair { back: pic(500, 120, 1), left: pic(80, 180, 2), right: Some(pic(190, 128, 3)), faces: FACES, back_right: None, left_until: None };
        let (dw, dh) = (1920, 1080);
        let r = crate::picture::layout(crate::settings::Scale::Fit, Border::Mika, dw, dh);
        let mut buf = vec![0x0012_3456; dw * dh];
        draw_pair(&mut buf, dw, dh, r, &art);
        assert!((0..dh).all(|y| buf[y * dw + r.x..y * dw + r.x + r.w].iter().all(|&p| p == 0x0012_3456)));
        // the street at the top and foot of both bars, each close-up in the middle of its own, framed
        assert_eq!((buf[0], buf[(dh - 1) * dw], buf[dw - 1], buf[dh * dw - 1]), (1, 1, 1, 1));
        let mid = dh / 2 * dw;
        assert_eq!((buf[mid + r.x / 2], buf[mid + dw - (dw - r.x - r.w) / 2]), (2, 3));
        assert!(buf[mid..mid + r.x].contains(&0));
    }

    #[test]
    fn the_right_bar_can_show_the_middle_of_the_background_without_a_close_up() {
        // a background whose columns are their own numbers, plus one
        let back = (192, 128, (0..192 * 128).map(|i| 0xFF00_0000 | (i % 192 + 1) as u32).collect());
        let art = Pair { back, left: (8, 8, vec![0xFF00_0000; 64]), right: None, faces: (0.5, 0.0), back_right: Some(0.69), left_until: None };
        let (dw, dh) = (1920, 1080);
        let r = crate::picture::layout(crate::settings::Scale::Fit, Border::Mika, dw, dh);
        let mut buf = vec![0; dw * dh];
        draw_pair(&mut buf, dw, dh, r, &art);
        // the middle of the right bar shows column 132 or so, right down the bar
        let x = r.x + r.w + (dw - r.x - r.w) / 2;
        assert!((131..=134).contains(&(buf[dh / 2 * dw + x] as usize - 1)));
        assert_eq!(buf[dw + x], buf[(dh - 2) * dw + x]);
        // the left bar reaches no further than 0.25 of the way across: on a wide window, enlarged until it fits
        let (dw, r) = (2560, crate::picture::layout(crate::settings::Scale::Fit, Border::Mika, 2560, dh));
        let mut buf = vec![0; dw * dh];
        draw_pair(&mut buf, dw, dh, r, &Pair { left_until: Some(0.25), ..art });
        // a row above the close-up
        let row = dw;
        assert!(buf[row..row + r.x].iter().all(|&p| (1..=48).contains(&p)));
        assert!((buf[row + r.x - 1] as usize - 1).abs_diff(47) <= 1);
        assert_eq!(buf[row], 1);
    }
}

#[cfg(test)]
mod logo_tests {
    use super::*;

    #[test]
    fn a_logo_is_cropped_and_turned_to_read_up() {
        // a 4 x 3 picture, drawn only in its middle row: left end 1, right end 2
        let mut px = vec![0u32; 12];
        px[4] = 0xFF00_0001;
        px[7] = 0xFF00_0002;
        let c = crop_drawn(&(4, 3, px)).unwrap();
        assert_eq!((c.0, c.1), (4, 1));
        let t = turn_up(&c);
        assert_eq!((t.0, t.1), (1, 4));
        // the right end at the top
        assert_eq!(t.2[0], 0xFF00_0002);
        assert_eq!(t.2[3], 0xFF00_0001);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art() -> Blueprint {
        let sheet = (256, 224, (0..256 * 224).map(|i| if i % 256 < 128 { 0xFF11_1111 } else { 0xFF22_2222 }).collect());
        // a plane: a black banner with a white bar on it, nothing drawn round it
        let mut plane = vec![0u32; 256 * 256];
        for y in 40..80 {
            for x in 20..236 {
                plane[y * 256 + x] = 0xFF00_0000;
            }
        }
        for y in 50..70 {
            for x in 30..226 {
                plane[y * 256 + x] = 0xFFFF_FFFF;
            }
        }
        let logo = off_banner(&plane, 256, 256).unwrap();
        Blueprint { sheet, logo: outlined(&turn_up(&logo), INK) }
    }

    #[test]
    fn the_logo_comes_off_its_banner_turned_and_outlined() {
        let (w, h, px) = art().logo;
        // 196 x 20 of white, turned, with a pixel of ink round it
        assert_eq!((w, h), (22, 198));
        assert_eq!(px[0], 0xFF00_0000 | INK);
        assert_eq!(px[w + 1], 0xFFFF_FFFF);
        assert!(!px.contains(&0xFF00_0000));
    }

    #[test]
    fn the_bars_fill_from_the_sheet_and_leave_the_picture() {
        let a = art();
        let (dw, dh) = (1920, 1080);
        let r = crate::picture::layout(crate::settings::Scale::Fit, Border::Mika, dw, dh);
        let mut buf = vec![0x0012_3456; dw * dh];
        draw_blueprint(&mut buf, dw, dh, r, &a);
        assert!((0..dh).all(|y| buf[y * dw + r.x..y * dw + r.x + r.w].iter().all(|&p| p == 0x0012_3456)));
        // the sheet's left half on the left, its right half on the right
        assert_eq!(buf[dw - 1], 0x0022_2222);
        assert_eq!(buf[2], 0x0011_1111);
        // the logo up the left bar
        assert!(buf.chunks(dw).any(|row| row[..r.x].contains(&0x00FF_FFFF)));
        assert!(!buf.chunks(dw).any(|row| row[r.x + r.w..].contains(&0x00FF_FFFF)));
    }
}
