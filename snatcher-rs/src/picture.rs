//! Puts the console's picture on the window: scaling, filters, brightness.

use crate::settings::{Filter, Scale};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

/// Where the picture goes in a `dw` x `dh` window. The console's picture is 4:3 whatever its width in pixels.
pub fn layout(scale: Scale, dw: usize, dh: usize, w: usize, h: usize) -> Rect {
    let (sw, sh) = match scale {
        Scale::Stretch => (dw, dh),
        Scale::Fit => {
            let sh = dh.min(dw * 3 / 4);
            (sh * 4 / 3, sh)
        }
        Scale::Sharp => {
            // whole numbers in both directions: as tall as fits, then as near 4:3 as the width allows
            let n = (dh / h).max(1);
            let k = (((h * n * 4 / 3) as f64 / w as f64).round() as usize).min(dw / w).max(1);
            ((w * k).min(dw), (h * n).min(dh))
        }
    };
    Rect { x: (dw - sw) / 2, y: (dh - sh) / 2, w: sw, h: sh }
}

/// Where a point of the window falls on a 256 x 224 picture drawn at `r`, kept to the picture's edges.
pub fn window_to_game(r: Rect, x: f64, y: f64) -> (u8, u8) {
    let along = |p: f64, start: usize, len: usize, size: f64| ((p - start as f64) / len.max(1) as f64 * size).clamp(0.0, size - 1.0) as u8;
    (along(x, r.x, r.w, 256.0), along(y, r.y, r.h, 224.0))
}

#[inline]
fn lerp(a: u32, b: u32, t: u32) -> u32 {
    // red and blue together, then green
    let rb = ((a & 0xFF00FF) * (256 - t) + (b & 0xFF00FF) * t) >> 8;
    let g = ((a & 0x00FF00) * (256 - t) + (b & 0x00FF00) * t) >> 8;
    (rb & 0xFF00FF) | (g & 0x00FF00)
}

#[inline]
fn dim(p: u32, t: u32) -> u32 {
    let rb = ((p & 0xFF00FF) * t) >> 8;
    let g = ((p & 0x00FF00) * t) >> 8;
    (rb & 0xFF00FF) | (g & 0x00FF00)
}

/// How a CRT's picture differs from flat pixels with lines ruled over them: the electron beam is a soft spot that
/// swells on bright pixels until the lines nearly touch and shrinks on dark ones, the phosphor stripes break every
/// row into red, green and blue, the light spreads in the glass, and the glass is curved.
struct Crt {
    /// beam strength in 1/256ths, by distance from the line's centre in 1/32nds of a line and by brightness
    beam: Box<[[u16; 64]; 33]>,
    /// the picture blurred, for the glow
    glow: Vec<u32>,
    /// for each column: across the tube from -1 to 1, how far a row bends there, and the stripe and edge shading
    cols: Vec<CrtCol>,
    /// lines this small can't show the beam's shape
    show_lines: bool,
}

struct CrtCol {
    dx: f32,
    bend_y: f32,
    mask: [u32; 3],
}

const CRT_BEND_X: f32 = 0.028;
const CRT_BEND_Y: f32 = 0.040;
/// how much of the blurred picture is added back, in 1/256ths
const CRT_GLOW: u32 = 28;

fn crt_edge_shade(d: f32) -> f32 {
    1.0 - 0.14 * d * d * d * d
}

impl Crt {
    fn new(src: &[u32], w: usize, h: usize, r: Rect) -> Crt {
        let mut beam = Box::new([[0u16; 64]; 33]);
        for (q, row) in beam.iter_mut().enumerate() {
            let d = q as f32 / 32.0;
            for (l, v) in row.iter_mut().enumerate() {
                let sigma = 0.40 + 0.16 * (l as f32 / 63.0);
                *v = (256.0 * (-(d / sigma) * (d / sigma)).exp()) as u16;
            }
        }
        // stripes one pixel wide, wider on a screen so fine they'd vanish
        let stripe = (r.h / 1000).max(1);
        let cols = (0..r.w)
            .map(|x| {
                let dx = (2 * x + 1) as f32 / r.w as f32 - 1.0;
                let shade = crt_edge_shade(dx);
                let lit = (x / stripe) % 3;
                let mut mask = [0u32; 3];
                for (c, m) in mask.iter_mut().enumerate() {
                    let f = if c == lit { 1.32 } else { 0.84 };
                    *m = (256.0 * f * shade) as u32;
                }
                CrtCol { dx, bend_y: 1.0 + CRT_BEND_Y * dx * dx, mask }
            })
            .collect();
        Crt { beam, glow: blur(src, w, h), cols, show_lines: r.h / h >= 2 }
    }
}

/// A box blur, across and then down, through a smaller copy's worth of neighbours.
fn blur(src: &[u32], w: usize, h: usize) -> Vec<u32> {
    const R: usize = 3;
    let n = (2 * R + 1) as u32;
    let mut across = vec![0u32; w * h];
    let mut out = vec![0u32; w * h];
    let split = |p: u32| [(p >> 16) & 255, (p >> 8) & 255, p & 255];
    let join = |s: [u32; 3]| (s[0] / n) << 16 | (s[1] / n) << 8 | (s[2] / n);
    for y in 0..h {
        let row = &src[y * w..y * w + w];
        let mut sum = [0u32; 3];
        for i in 0..2 * R + 1 {
            let p = split(row[i.saturating_sub(R).min(w - 1)]);
            for c in 0..3 {
                sum[c] += p[c];
            }
        }
        for x in 0..w {
            across[y * w + x] = join(sum);
            let (a, b) = (split(row[x.saturating_sub(R)]), split(row[(x + R + 1).min(w - 1)]));
            for c in 0..3 {
                sum[c] = sum[c] + b[c] - a[c];
            }
        }
    }
    for x in 0..w {
        let mut sum = [0u32; 3];
        for i in 0..2 * R + 1 {
            let p = split(across[i.saturating_sub(R).min(h - 1) * w + x]);
            for c in 0..3 {
                sum[c] += p[c];
            }
        }
        for y in 0..h {
            out[y * w + x] = join(sum);
            let (a, b) = (split(across[y.saturating_sub(R) * w + x]), split(across[(y + R + 1).min(h - 1) * w + x]));
            for c in 0..3 {
                sum[c] = sum[c] + b[c] - a[c];
            }
        }
    }
    out
}

fn draw_crt_row(j: &Job, crt: &Crt, y: usize, out: &mut [u32]) {
    let (w, h) = (j.w, j.h);
    let dy = (2 * y + 1) as f32 / j.r.h as f32 - 1.0;
    let bend_x = 1.0 + CRT_BEND_X * dy * dy;
    let (half_w, half_h) = (w as f32 / 2.0, h as f32 / 2.0);
    let shade_y = (crt_edge_shade(dy) * 256.0) as u32;
    for (p, col) in out.iter_mut().zip(&crt.cols) {
        let sx = half_w + col.dx * half_w * bend_x;
        let sy = half_h + dy * half_h * col.bend_y;
        if sx < 0.0 || sy < 0.0 || sx >= w as f32 || sy >= h as f32 {
            // past the edge of the curved picture: the tube's black border
            *p = 0;
            continue;
        }
        let (sx, sy) = ((sx - 0.5).max(0.0), sy - 0.5);
        let x0 = sx as usize;
        let x1 = (x0 + 1).min(w - 1);
        let fx = ((sx - x0 as f32) * 256.0) as u32;
        let (line, ft) = if sy < 0.0 { (0, 0.0) } else { (sy as usize, sy.fract()) };
        let l0 = line;
        let l1 = (line + 1).min(h - 1);
        let a = lerp(j.src[l0 * w + x0], j.src[l0 * w + x1], fx);
        let b = lerp(j.src[l1 * w + x0], j.src[l1 * w + x1], fx);
        let bright = |c: u32| (((c >> 16) & 255) + 2 * ((c >> 8) & 255) + (c & 255)) >> 4;
        let (wa, wb) = if crt.show_lines {
            let q = (ft * 32.0) as usize;
            (crt.beam[q][bright(a) as usize] as u32, crt.beam[32 - q][bright(b) as usize] as u32)
        } else {
            (256 - (ft * 256.0) as u32, (ft * 256.0) as u32)
        };
        let g = crt.glow[l0 * w + x0];
        let mut v = 0u32;
        for (i, shift) in [16u32, 8, 0].into_iter().enumerate() {
            let c = ((a >> shift) & 255) * wa + ((b >> shift) & 255) * wb;
            let lit = ((c >> 8) * col.mask[i]) >> 8;
            let glow = (((g >> shift) & 255) * CRT_GLOW) >> 8;
            let c = (((lit + glow) * shade_y) >> 8).min(255);
            v |= c << shift;
        }
        *p = v;
    }
}

struct Job<'a> {
    src: &'a [u32],
    w: usize,
    h: usize,
    r: Rect,
    filter: Filter,
    xmap: &'a [(u32, u32)],
    /// when set, every channel of the finished row goes through this
    lut: Option<&'a [u8; 256]>,
    crt: Option<&'a Crt>,
    /// what's left of a line's brightness in the gap below it, in 1/256ths
    scan_gap: u32,
}

fn draw_row(j: &Job, y: usize, out: &mut [u32]) {
    let (w, h, sh) = (j.w, j.h, j.r.h);
    let at = (y * h) as u64 * 256 / sh as u64;
    let sy = ((at >> 8) as usize).min(h - 1);
    let row = &j.src[sy * w..sy * w + w];
    match j.filter {
        Filter::None => {
            for (p, &(sx, _)) in out.iter_mut().zip(j.xmap) {
                *p = row[sx as usize];
            }
        }
        Filter::Smooth => {
            // centred on the source pixels
            let c = ((y * h * 2 + h) as u64 * 128 / sh as u64).saturating_sub(128);
            let (y0, t) = (((c >> 8) as usize).min(h - 1), (c & 255) as u32);
            let y1 = (y0 + 1).min(h - 1);
            let (r0, r1) = (&j.src[y0 * w..y0 * w + w], &j.src[y1 * w..y1 * w + w]);
            for (p, &(x0, f)) in out.iter_mut().zip(j.xmap) {
                let (x0, x1) = (x0 as usize, (x0 as usize + 1).min(w - 1));
                *p = lerp(lerp(r0[x0], r0[x1], f), lerp(r1[x0], r1[x1], f), t);
            }
        }
        Filter::Scanlines => {
            // the lower part of each source line is the gap between the beam's lines
            let phase = at & 255;
            let t = if sh / h >= 2 && phase >= 160 { j.scan_gap } else { 256 };
            for (p, &(sx, _)) in out.iter_mut().zip(j.xmap) {
                *p = dim(row[sx as usize], t);
            }
        }
        Filter::Crt => draw_crt_row(j, j.crt.expect("set for this filter"), y, out),
    }
    if let Some(l) = j.lut {
        for p in out.iter_mut() {
            let v = *p;
            *p = (l[((v >> 16) & 255) as usize] as u32) << 16 | (l[((v >> 8) & 255) as usize] as u32) << 8 | l[(v & 255) as usize] as u32;
        }
    }
}

/// Draws the picture into a `dw` x `dh` buffer.
pub fn render(buf: &mut [u32], dw: usize, dh: usize, src: &[u32], w: usize, h: usize, scale: Scale, filter: Filter, brightness: u32, scanlines: u32) {
    buf.fill(0);
    if w == 0 || h == 0 || dw == 0 || dh == 0 || src.len() < w * h {
        return;
    }
    let r = layout(scale, dw, dh, w, h);
    let xmap: Vec<(u32, u32)> = (0..r.w)
        .map(|x| {
            if filter != Filter::Smooth {
                ((x * w / r.w) as u32, 0)
            } else {
                let c = ((x * w * 2 + w) as u64 * 128 / r.w as u64).saturating_sub(128);
                ((c >> 8) as u32, (c & 255) as u32)
            }
        })
        .collect();
    let lut = (brightness != 100).then(|| {
        let mut l = [0u8; 256];
        for (i, v) in l.iter_mut().enumerate() {
            *v = (i as u32 * brightness / 100).min(255) as u8;
        }
        l
    });
    let crt = (filter == Filter::Crt).then(|| Crt::new(src, w, h, r));
    let job = Job { src, w, h, r, filter, xmap: &xmap, lut: lut.as_ref(), crt: crt.as_ref(), scan_gap: 256 * (100 - scanlines.min(100)) / 100 };
    let body = &mut buf[r.y * dw..(r.y + r.h) * dw];
    // the rows don't depend on each other, and a 4K window with a filter is a lot of pixels for one core
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
    let per = (r.h / threads).max(1) * dw;
    std::thread::scope(|sc| {
        for (t, chunk) in body.chunks_mut(per).enumerate() {
            let job = &job;
            sc.spawn(move || {
                for (i, row) in chunk.chunks_mut(dw).enumerate() {
                    draw_row(job, t * per / dw + i, &mut row[job.r.x..job.r.x + job.r.w]);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: usize, h: usize) -> Vec<u32> {
        (0..w * h).map(|i| (((i % w) * 255 / (w - 1)) as u32) << 16 | (((i / w) * 255 / (h - 1)) as u32) << 8).collect()
    }

    #[test]
    fn the_mouse_maps_onto_the_picture_wherever_it_is_in_the_window() {
        let r = layout(Scale::Fit, 3840, 2160, 256, 224);
        assert_eq!(window_to_game(r, 480.0, 0.0), (0, 0));
        assert_eq!(window_to_game(r, 480.0 + 1440.0, 1080.0), (128, 112));
        assert_eq!(window_to_game(r, 480.0 + 2879.0, 2159.0), (255, 223));
        // over the black bars: the nearest edge
        assert_eq!(window_to_game(r, 0.0, 1080.0), (0, 112));
        assert_eq!(window_to_game(r, 3839.0, 1080.0), (255, 112));
        // and off the window altogether
        assert_eq!(window_to_game(r, -50.0, 99999.0), (0, 223));
    }

    #[test]
    fn layouts() {
        assert_eq!(layout(Scale::Fit, 3840, 2160, 256, 224), Rect { x: 480, y: 0, w: 2880, h: 2160 });
        assert_eq!(layout(Scale::Fit, 960, 672, 320, 224), Rect { x: 32, y: 0, w: 896, h: 672 });
        assert_eq!(layout(Scale::Stretch, 1920, 1080, 256, 224), Rect { x: 0, y: 0, w: 1920, h: 1080 });
        // 1080 / 224 = 4 rows per line; 896 * 4/3 / 256 = 5 columns per pixel
        assert_eq!(layout(Scale::Sharp, 1920, 1080, 256, 224), Rect { x: 320, y: 92, w: 1280, h: 896 });
        // 320 wide: 896 * 4/3 / 320 = 4
        assert_eq!(layout(Scale::Sharp, 1920, 1080, 320, 224), Rect { x: 320, y: 92, w: 1280, h: 896 });
        // too narrow for the ideal width: stays tall rather than shrinking, a little off 4:3
        assert_eq!(layout(Scale::Sharp, 960, 720, 256, 224), Rect { x: 96, y: 24, w: 768, h: 672 });
        // a window too small still draws something that fits
        let r = layout(Scale::Sharp, 200, 100, 256, 224);
        assert!(r.w <= 200 && r.h <= 100);
    }

    #[test]
    fn every_mode_stays_inside_and_handles_odd_sizes() {
        let src = gradient(256, 224);
        for scale in [Scale::Fit, Scale::Sharp, Scale::Stretch] {
            for filter in [Filter::None, Filter::Smooth, Filter::Scanlines, Filter::Crt] {
                for (dw, dh) in [(1, 1), (7, 3), (255, 223), (256, 224), (1000, 200), (200, 1000), (1921, 1081)] {
                    let mut buf = vec![0xFFFF_FFFFu32; dw * dh];
                    render(&mut buf, dw, dh, &src, 256, 224, scale, filter, 130, 55);
                    let r = layout(scale, dw, dh, 256, 224);
                    for y in 0..dh {
                        for x in 0..dw {
                            if !(r.x..r.x + r.w).contains(&x) || !(r.y..r.y + r.h).contains(&y) {
                                assert_eq!(buf[y * dw + x], 0, "{:?} {:?} {}x{} at {},{}", scale, filter, dw, dh, x, y);
                            }
                        }
                    }
                }
            }
        }
        // nothing to draw yet
        let mut buf = vec![1u32; 100];
        render(&mut buf, 10, 10, &[], 0, 0, Scale::Fit, Filter::Crt, 100, 55);
        assert!(buf.iter().all(|&p| p == 0));
    }

    #[test]
    fn plain_scaling_is_exact_and_corners_land_on_corners() {
        let src: Vec<u32> = (0..4).map(|i| 0x10101 * (i + 1) * 40).collect();
        let mut buf = vec![0u32; 8 * 8];
        render(&mut buf, 8, 8, &src, 2, 2, Scale::Stretch, Filter::None, 100, 55);
        assert_eq!(buf[0], src[0]);
        assert_eq!(buf[3], src[0]);
        assert_eq!(buf[4], src[1]);
        assert_eq!(buf[63], src[3]);
    }

    #[test]
    fn brightness_scales_and_clips() {
        let src = vec![0x00646464u32; 4];
        let mut buf = vec![0u32; 4];
        render(&mut buf, 2, 2, &src, 2, 2, Scale::Stretch, Filter::None, 150, 55);
        assert_eq!(buf[0], 0x00969696);
        let src = vec![0x00C8C8C8u32; 4];
        render(&mut buf, 2, 2, &src, 2, 2, Scale::Stretch, Filter::None, 150, 55);
        assert_eq!(buf[0], 0x00FFFFFF);
    }

    #[test]
    fn smooth_blends_and_scanlines_darken_only_the_gaps() {
        let src = vec![0u32, 0x00FFFFFF];
        let mut buf = vec![0u32; 8];
        render(&mut buf, 8, 1, &src, 2, 1, Scale::Stretch, Filter::Smooth, 100, 55);
        assert!((buf[3] & 255) > 40 && (buf[3] & 255) < 215, "{:x}", buf[3]);
        assert_eq!(buf[0] & 255, 0);
        assert!(buf[7] & 255 >= 250);

        let src = vec![0x00FFFFFFu32; 16];
        let mut buf = vec![0u32; 16 * 16];
        render(&mut buf, 16, 16, &src, 4, 4, Scale::Stretch, Filter::Scanlines, 100, 55);
        assert_eq!(buf[0], 0x00FFFFFF);
        assert!(buf[3 * 16] & 255 < 0x80);
    }

    fn mean(buf: &[u32]) -> f64 {
        buf.iter().map(|p| (((p >> 16) & 255) + ((p >> 8) & 255) + (p & 255)) as f64 / 3.0).sum::<f64>() / buf.len() as f64
    }

    #[test]
    fn crt_keeps_its_brightness_where_it_counts_and_isnt_just_dark_scanlines() {
        let (w, h) = (64, 64);
        let (dw, dh) = (64 * 6, 64 * 6);
        let draw = |c: u32, f: Filter| {
            let src = vec![c; w * h];
            let mut buf = vec![0u32; dw * dh];
            render(&mut buf, dw, dh, &src, w, h, Scale::Stretch, f, 100, 55);
            buf
        };
        // the middle of the screen, away from the shaded edges
        let middle = |b: &[u32]| b[(dh / 2 - 30) * dw + dw / 2 - 30..(dh / 2 + 30) * dw + dw / 2 + 30].to_vec();
        for c in [0x808080u32, 0xC0C0C0] {
            let plain = mean(&middle(&draw(c, Filter::None)));
            let crt = mean(&middle(&draw(c, Filter::Crt)));
            let lines = mean(&middle(&draw(c, Filter::Scanlines)));
            assert!(crt > plain * 0.9, "{:x}: crt {:.0} plain {:.0}", c, crt, plain);
            assert!(crt > lines, "{:x}: crt {:.0} scanlines {:.0}", c, crt, lines);
        }

        // the beam swells on bright pixels: bright lines close their gaps much more than dark ones
        let gap_depth = |c: u32| {
            let b = draw(c, Filter::Crt);
            let x = dw / 2 + (0..3).find(|i| (dw / 2 + i) % 3 == 1).unwrap();
            let col: Vec<u32> = (dh / 2 - 12..dh / 2 + 12).map(|y| (b[y * dw + x] >> 8) & 255).collect();
            *col.iter().min().unwrap() as f64 / *col.iter().max().unwrap() as f64
        };
        assert!(gap_depth(0x404040) < 0.75, "dark gaps {:.2}", gap_depth(0x404040));
        assert!(gap_depth(0xC0C0C0) > gap_depth(0x404040) + 0.15, "bright {:.2} dark {:.2}", gap_depth(0xC0C0C0), gap_depth(0x404040));

        // phosphor stripes: neighbouring columns of a grey row are different colours
        let b = draw(0x808080, Filter::Crt);
        let row = dh / 2 * dw + dw / 2;
        let (p, q) = (b[row], b[row + 1]);
        assert_ne!(p, q);
        assert_ne!((p >> 16) & 255, p & 255, "{:x}", p);

        // and the glass is curved: the corners are off the picture while the edges' middles aren't
        assert_eq!(b[0], 0);
        assert_eq!(b[dw * dh - 1], 0);
        assert_ne!(b[dh / 2 * dw + 1], 0);
        assert_ne!(b[dw / 2], 0);
    }

    #[test]
    fn crt_glow_spreads_past_a_bright_pixel() {
        let (w, h) = (32, 32);
        let mut src = vec![0u32; w * h];
        src[16 * w + 16] = 0xFFFFFF;
        src[16 * w + 17] = 0xFFFFFF;
        src[17 * w + 16] = 0xFFFFFF;
        src[17 * w + 17] = 0xFFFFFF;
        let mut buf = vec![0u32; 256 * 256];
        render(&mut buf, 256, 256, &src, w, h, Scale::Stretch, Filter::Crt, 100, 55);
        // two source pixels clear of the block, in black
        assert!(buf[(16 * 8 + 4) * 256 + 19 * 8 + 4] != 0);
        // and far away, nothing
        assert_eq!(buf[40 * 256 + 40] & 0xFFFFFF, 0);
    }

    #[test]
    fn scanline_strength_sets_how_dark_the_gaps_are() {
        let src = vec![0x00FFFFFFu32; 16];
        let gap = |strength: u32| {
            let mut buf = vec![0u32; 16 * 16];
            render(&mut buf, 16, 16, &src, 4, 4, Scale::Stretch, Filter::Scanlines, 100, strength);
            // the lines themselves are never touched
            assert_eq!(buf[0], 0x00FFFFFF);
            buf[3 * 16] & 255
        };
        assert_eq!(gap(0), 255);
        assert_eq!(gap(100), 0);
        assert!(gap(25) > gap(50) && gap(50) > gap(75), "{} {} {}", gap(25), gap(50), gap(75));
    }

    #[test]
    fn fast_enough_at_4k() {
        let src = gradient(256, 224);
        let mut buf = vec![0u32; 3840 * 2160];
        for filter in [Filter::None, Filter::Smooth, Filter::Scanlines, Filter::Crt] {
            let t = std::time::Instant::now();
            for _ in 0..10 {
                render(&mut buf, 3840, 2160, &src, 256, 224, Scale::Fit, filter, 110, 55);
            }
            let ms = t.elapsed().as_secs_f64() * 100.0;
            println!("4K {:?}: {:.1} ms", filter, ms);
            // the CRT here is only what's left when the real one can't run, on a machine with no OpenGL 3.3
            let limit = if filter == Filter::Crt { 33.0 } else { 16.0 };
            assert!(ms < limit, "{:?} took {:.1} ms", filter, ms);
        }
    }
}
