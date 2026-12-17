//! VDP scanline renderer (planes A/B, window, sprites, priorities, shadow/highlight).

use super::vdp::Vdp;

pub const MAX_W: usize = 320;
pub const MAX_H: usize = 240;

/// Converts a CRAM entry (0000BBB0GGG0RRR0) to 0x00RRGGBB.
/// `mode`: 0 = normal, 1 = shadow, 2 = highlight.
pub fn cram_rgb(c: u16, mode: u8) -> u32 {
    let ch = |v: u16| -> u32 {
        let v = (v & 7) as u32;
        let mut x = v * 255 / 7;
        match mode {
            1 => x /= 2,
            2 => x = 127 + x / 2,
            _ => {}
        }
        x
    };
    (ch(c >> 1) << 16) | (ch(c >> 5) << 8) | ch(c >> 9)
}

#[derive(Clone, Copy, Default)]
struct Px {
    // palette index (line*16+idx) with priority bit + source tag, 0 = transparent
    col: u8, // pal line*16 + color index
    pri: bool,
}

impl Vdp {
    pub fn screen_size(&self) -> (usize, usize) {
        (if self.h40() { 320 } else { 256 }, if self.v30() { 240 } else { 224 })
    }

    fn plane_dims(&self) -> (usize, usize) {
        let w = match self.reg[16] & 3 {
            0 => 32,
            1 => 64,
            3 => 128,
            _ => 32,
        };
        let h = match (self.reg[16] >> 4) & 3 {
            0 => 32,
            1 => 64,
            3 => 128,
            _ => 32,
        };
        (w, h)
    }

    #[inline]
    fn vram16(&self, a: usize) -> u16 {
        let a = a & 0xFFFE;
        ((self.vram[a] as u16) << 8) | self.vram[a + 1] as u16
    }

    #[inline]
    fn tile_pixel(&self, pat: usize, x: usize, y: usize, hflip: bool, vflip: bool) -> u8 {
        let yy = if vflip { 7 - y } else { y };
        let xx = if hflip { 7 - x } else { x };
        let b = self.vram[(pat * 32 + yy * 4 + xx / 2) & 0xFFFF];
        if xx & 1 == 0 {
            b >> 4
        } else {
            b & 15
        }
    }

    /// Renders one active scanline into `out` (width = screen width). Returns the line as 0x00RRGGBB.
    pub fn render_line(&self, y: usize, out: &mut [u32]) {
        let (w, _h) = self.screen_size();
        let sh = self.reg[12] & 0x08 != 0;
        let bg_idx = (self.reg[7] & 0x3F) as usize;
        let backdrop = self.cram[bg_idx & 0x3F];
        if !self.display_enabled() {
            let c = match &self.palette_override {
                Some(p) => p[0][bg_idx],
                None => cram_rgb(backdrop, 0),
            };
            for px in out.iter_mut().take(w) {
                *px = c;
            }
            return;
        }
        let mut plane_b = [Px::default(); MAX_W];
        let mut plane_a = [Px::default(); MAX_W];
        let mut spr = [Px::default(); MAX_W];
        let mut spr_shadow_mask = [0u8; MAX_W]; // 1 = sprite op (pal3 idx14 -> highlight, idx15 -> shadow)
        self.render_plane(false, y, w, &mut plane_b);
        self.render_plane(true, y, w, &mut plane_a);
        self.render_sprites(y, w, &mut spr, &mut spr_shadow_mask);

        for x in 0..w {
            let b = plane_b[x];
            let a = plane_a[x];
            let s = spr[x];
            // layer order, low -> high: backdrop, B low, A low, S low, B high, A high, S high
            let mut col = bg_idx as u8;
            let mut pri_top = false; // any high-priority layer won (affects shadow)
            let mut sprite_won = false;
            let mut sprite_idx = 0u8;
            if b.col & 15 != 0 && !b.pri {
                col = b.col;
            }
            if a.col & 15 != 0 && !a.pri {
                col = a.col;
            }
            if s.col & 15 != 0 && !s.pri {
                col = s.col;
                sprite_won = true;
                sprite_idx = s.col;
            }
            if b.col & 15 != 0 && b.pri {
                col = b.col;
                pri_top = true;
                sprite_won = false;
            }
            if a.col & 15 != 0 && a.pri {
                col = a.col;
                pri_top = true;
                sprite_won = false;
            }
            if s.col & 15 != 0 && s.pri {
                col = s.col;
                sprite_won = true;
                sprite_idx = s.col;
                pri_top = true;
            }
            let mut mode = 0u8;
            if sh {
                // normal state is shadow unless a priority layer is on top
                let any_pri = pri_top;
                mode = if any_pri { 0 } else { 1 };
                if sprite_won {
                    // palette 3 index 14/15 are operators, not colours
                    let pal3 = sprite_idx >> 4 == 3;
                    let ci = sprite_idx & 15;
                    if pal3 && ci == 14 {
                        // highlight operator: result colour comes from lower layers, brightened
                        mode = if mode == 1 { 0 } else { 2 };
                        sprite_won = false;
                        // fall back to underlying plane colour
                        col = bg_idx as u8;
                        let (bl, al) = (b, a);
                        if bl.col & 15 != 0 {
                            col = bl.col;
                        }
                        if al.col & 15 != 0 {
                            col = al.col;
                        }
                    } else if pal3 && ci == 15 {
                        mode = 1;
                        sprite_won = false;
                        col = bg_idx as u8;
                        let (bl, al) = (b, a);
                        if bl.col & 15 != 0 {
                            col = bl.col;
                        }
                        if al.col & 15 != 0 {
                            col = al.col;
                        }
                    } else if !any_pri || true {
                        // normal sprite pixel keeps normal intensity
                        if !(pri_top && !s.pri) {
                            mode = if s.pri { 0 } else { mode };
                        }
                        if !s.pri && mode == 1 {
                            // low priority sprite over shadow
                            mode = 1;
                        }
                        // sprites with palette index 14 (pal 0-2) are never shadowed/highlighted specially
                        let _ = sprite_won;
                    }
                }
            }
            let _ = spr_shadow_mask;
            out[x] = match &self.palette_override {
                Some(p) => p[mode as usize][(col & 0x3F) as usize],
                None => cram_rgb(self.cram[(col & 0x3F) as usize], mode),
            };
        }
    }

    /// Planes A and B's horizontal scroll on line `y`, from the table in VRAM.
    pub fn line_hscroll(&self, y: usize) -> [u16; 2] {
        let hs_base = ((self.reg[13] & 0x3F) as usize) << 10;
        let line_off = match self.reg[11] & 3 {
            2 => (y & !7) * 4,
            3 => y * 4,
            _ => 0,
        };
        [self.vram16(hs_base + line_off) & 0x3FF, self.vram16(hs_base + line_off + 2) & 0x3FF]
    }

    fn scroll_values(&self, plane_a: bool, y: usize, x_col: usize) -> (usize, usize) {
        if let Some(o) = self.hscroll_override {
            let vmode = self.reg[11] & 4 != 0;
            let vs_idx = if vmode { (x_col / 2) * 2 + if plane_a { 0 } else { 1 } } else if plane_a { 0 } else { 1 };
            return ((o[if plane_a { 0 } else { 1 }] & 0x3FF) as usize, (self.vsram[vs_idx.min(39)] & 0x3FF) as usize);
        }
        // horizontal scroll
        let hs_base = ((self.reg[13] & 0x3F) as usize) << 10;
        let hmode = self.reg[11] & 3;
        let line_off = match hmode {
            0 => 0,
            2 => (y & !7) * 4,
            3 => y * 4,
            _ => 0,
        };
        let hs_addr = hs_base + line_off + if plane_a { 0 } else { 2 };
        let hs = (self.vram16(hs_addr) & 0x3FF) as usize;
        // vertical scroll
        let vmode = self.reg[11] & 4 != 0;
        let vs_idx = if vmode { (x_col / 2 & !0) * 2 + if plane_a { 0 } else { 1 } } else if plane_a { 0 } else { 1 };
        let vs = (self.vsram[vs_idx.min(39)] & 0x3FF) as usize;
        (hs, vs)
    }

    fn render_plane(&self, plane_a: bool, y: usize, w: usize, line: &mut [Px; MAX_W]) {
        let (pw, ph) = self.plane_dims();
        let base = if plane_a { ((self.reg[2] & 0x38) as usize) << 10 } else { ((self.reg[4] & 0x07) as usize) << 13 };
        let h40 = self.h40();
        // window
        let win_base = if h40 { ((self.reg[3] & 0x3C) as usize) << 10 } else { ((self.reg[3] & 0x3E) as usize) << 10 };
        let win_w = if h40 { 64 } else { 32 };
        let wh = (self.reg[17] & 0x1F) as usize * 2; // in cells
        let wright = self.reg[17] & 0x80 != 0;
        let wv = (self.reg[18] & 0x1F) as usize;
        let wdown = self.reg[18] & 0x80 != 0;
        let cell_row = y / 8;
        let in_window_v = if wdown { cell_row >= wv } else { cell_row < wv };

        for x in 0..w {
            let cell_col = x / 8;
            if plane_a {
                let in_window_h = if wright { cell_col >= wh } else { cell_col < wh };
                let in_window = in_window_v || in_window_h;
                if in_window {
                    let ty = y / 8;
                    let tx = cell_col;
                    let ent = self.vram16(win_base + (ty * win_w + tx) * 2);
                    let px = self.entry_pixel(ent, x % 8, y % 8);
                    line[x] = px;
                    continue;
                }
            }
            let (hs, vs) = self.scroll_values(plane_a, y, cell_col);
            let sx = (x + pw * 8 * 8 - (hs % (pw * 8))) % (pw * 8);
            let sy = (y + vs) % (ph * 8);
            let tx = sx / 8;
            let ty = sy / 8;
            let ent = self.vram16(base + (ty * pw + tx) * 2);
            line[x] = self.entry_pixel(ent, sx % 8, sy % 8);
        }
    }

    #[inline]
    fn entry_pixel(&self, ent: u16, px: usize, py: usize) -> Px {
        let pat = (ent & 0x7FF) as usize;
        let c = self.tile_pixel(pat, px, py, ent & 0x800 != 0, ent & 0x1000 != 0);
        Px { col: (((ent >> 13) & 3) as u8) * 16 + c, pri: ent & 0x8000 != 0 }
    }

    fn render_sprites(&self, y: usize, w: usize, line: &mut [Px; MAX_W], _ops: &mut [u8; MAX_W]) {
        let h40 = self.h40();
        let max_spr = if h40 { 80 } else { 64 };
        let max_line = if h40 { 20 } else { 16 };
        let max_px = if h40 { 320 } else { 256 };
        let sat = if h40 { ((self.reg[5] & 0x7E) as usize) << 9 } else { ((self.reg[5] & 0x7F) as usize) << 9 };
        // collect sprites on this line in link order
        let mut list: Vec<usize> = Vec::new();
        let mut idx = 0usize;
        let mut count = 0;
        let ly = y as i32 + 128;
        loop {
            let a = sat + idx * 8;
            let y0 = (self.vram16(a) & 0x3FF) as i32;
            let sz = self.vram16(a + 2);
            let hcells = ((sz >> 10) & 3) as i32 + 1;
            let vcells = ((sz >> 8) & 3) as i32 + 1;
            let link = (sz & 0x7F) as usize;
            if ly >= y0 && ly < y0 + vcells * 8 {
                if list.len() < max_line {
                    list.push(idx);
                }
            }
            let _ = hcells;
            count += 1;
            if link == 0 || link >= max_spr || count >= max_spr {
                break;
            }
            idx = link;
        }
        let mut filled = [false; MAX_W];
        let mut dots = 0;
        let mut found_any = false;
        'outer: for &i in &list {
            let a = sat + i * 8;
            let y0 = (self.vram16(a) & 0x3FF) as i32;
            let sz = self.vram16(a + 2);
            let hcells = ((sz >> 10) & 3) as usize + 1;
            let vcells = ((sz >> 8) & 3) as usize + 1;
            let mut attr = self.vram16(a + 4);
            if let Some(p) = &self.sprite_patch {
                if attr == p.hide {
                    continue;
                }
                if let Some(r) = p.remap.iter().find(|r| r.0 == attr) {
                    attr = r.1;
                }
            }
            let x0 = (self.vram16(a + 6) & 0x1FF) as i32;
            if x0 == 0 && found_any {
                break;
            }
            found_any = true;
            let sy = (ly - y0) as usize;
            let vflip = attr & 0x1000 != 0;
            let hflip = attr & 0x800 != 0;
            let pat0 = (attr & 0x7FF) as usize;
            let row_cell = if vflip { vcells - 1 - sy / 8 } else { sy / 8 };
            for cx in 0..hcells * 8 {
                if dots >= max_px {
                    break 'outer;
                }
                dots += 1;
                let sx = x0 - 128 + cx as i32;
                if sx < 0 || sx >= w as i32 {
                    continue;
                }
                let col_cell = if hflip { hcells - 1 - cx / 8 } else { cx / 8 };
                let pat = pat0 + col_cell * vcells + row_cell;
                let c = self.tile_pixel(pat & 0x7FF, cx % 8, sy % 8, hflip, vflip);
                if c == 0 || filled[sx as usize] {
                    continue;
                }
                filled[sx as usize] = true;
                line[sx as usize] = Px { col: (((attr >> 13) & 3) as u8) * 16 + c, pri: attr & 0x8000 != 0 };
            }
        }
    }

    /// Renders a full frame, honouring the current VDP state for every line.
    pub fn render_frame(&self, out: &mut Vec<u32>) -> (usize, usize) {
        let (w, h) = self.screen_size();
        out.resize(w * h, 0);
        let mut line = vec![0u32; w];
        for y in 0..h {
            self.render_line(y, &mut line);
            out[y * w..(y + 1) * w].copy_from_slice(&line);
        }
        (w, h)
    }
}
