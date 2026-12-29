//! Draws the stage on the GPU, off screen, and hands the finished 256 x 224 picture back.
//!
//! One shader draws everything: for each pixel it looks up both layers and the sprites, by the same rules as
//! `stage::paint`. What changes partway down the screen is given line by line; art changing there splits the drawing.

use crate::stage::{H, LEVELS, Picture, W};
use glow::HasContext;

const VERTEX: &str = "
void main() {
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
";

const FRAGMENT: &str = "
uniform usampler2D art, colours, lines, sprites;
out vec4 result;

uint art8(int at) { return texelFetch(art, ivec2(at & 255, (at >> 8) & 255), 0).r; }
int art16(int at) { return int(art8(at) << 8 | art8(at + 1)); }
int line_at(int i, int y) { return int(texelFetch(lines, ivec2(i, y), 0).r); }

// a tile's pixel: colour number with its set of 16, 0 if clear
int tile(int attr, int x, int y, int number) {
    if ((attr & 0x800) != 0) x = 7 - x;
    if ((attr & 0x1000) != 0) y = 7 - y;
    int b = int(art8((number & 0x7FF) * 32 + y * 4 + x / 2));
    int c = (x & 1) == 0 ? b >> 4 : b & 15;
    return c == 0 ? 0 : ((attr >> 9) & 0x30) | c;
}

int layer(int map, ivec2 size, int lift, int slide, ivec2 at, out bool front) {
    int sy = (at.y + lift) & (size.y * 8 - 1), sx = (at.x - slide) & (size.x * 8 - 1);
    int e = art16(map + (sy / 8 * size.x + sx / 8) * 2);
    front = (e & 0x8000) != 0;
    return tile(e, sx & 7, sy & 7, e);
}

int spr16(int i, int part, int set) {
    return int(texelFetch(sprites, ivec2(i * 8 + part, set), 0).r << 8 | texelFetch(sprites, ivec2(i * 8 + part + 1, set), 0).r);
}

// at most 16 on a line and 256 pixels across, the first in the list on top
int sprite(ivec2 at, int set, out bool front) {
    int i = 0, on_line = 0, dots = 0;
    bool seen = false;
    front = false;
    for (int n = 0; n < 64; n++) {
        int top = spr16(i, 0, set) & 0x3FF, size = spr16(i, 2, set);
        int cw = (size >> 10 & 3) + 1, ch = (size >> 8 & 3) + 1, sy = at.y + 128 - top;
        if (sy >= 0 && sy < ch * 8) {
            if (++on_line > 16) return 0;
            if ((size & 0x8000) == 0) {
                int attr = spr16(i, 4, set), left = spr16(i, 6, set) & 0x1FF;
                if (left == 0 && seen) return 0;
                seen = true;
                int cx = at.x + 128 - left;
                if (cx >= 0 && cx < cw * 8 && dots + cx < 256) {
                    int row = (attr & 0x1000) != 0 ? ch - 1 - sy / 8 : sy / 8, col = (attr & 0x800) != 0 ? cw - 1 - cx / 8 : cx / 8;
                    int c = tile(attr, cx & 7, sy & 7, (attr & 0x7FF) + col * ch + row);
                    if (c != 0) {
                        front = (attr & 0x8000) != 0;
                        return c;
                    }
                }
                dots += cw * 8;
                if (dots >= 256) return 0;
            }
        }
        i = size & 0x7F;
        if (i == 0 || i >= 64) return 0;
    }
    return 0;
}

void main() {
    ivec2 at = ivec2(gl_FragCoord.xy);
    int c = 0, look = line_at(4, at.y);
    if ((look & 1) != 0) {
        ivec2 size = ivec2(line_at(6, at.y), line_at(7, at.y));
        bool bf, ff, sf;
        int b = layer(line_at(5, at.y), size, line_at(1, at.y), line_at(3, at.y), at, bf);
        int f = layer(0xE000, size, line_at(0, at.y), line_at(2, at.y), at, ff);
        int s = sprite(at, look >> 1, sf);
        c = s != 0 && sf ? s : f != 0 && ff ? f : b != 0 && bf ? b : s != 0 ? s : f != 0 ? f : b;
    }
    int v = int(texelFetch(colours, ivec2(c, at.y), 0).r);
    int level[8] = int[8](LEVELS);
    result = vec4(float(level[v >> 1 & 7]), float(level[v >> 5 & 7]), float(level[v >> 9 & 7]), 255.0) / 255.0;
}
";

pub struct StageGl {
    gl: glow::Context,
    program: glow::Program,
    textures: [glow::Texture; 4],
    sprite_sets: usize,
    bytes: Vec<u8>,
}

unsafe fn compile(gl: &glow::Context) -> Result<glow::Program, String> {
    unsafe {
        let head = if gl.version().is_embedded { "#version 300 es\nprecision highp float;\nprecision highp int;\nprecision highp usampler2D;\n" } else { "#version 330\n" };
        let levels = LEVELS.map(|l| l.to_string()).join(", ");
        let program = gl.create_program()?;
        for (kind, source) in [(glow::VERTEX_SHADER, VERTEX.to_string()), (glow::FRAGMENT_SHADER, FRAGMENT.replace("LEVELS", &levels))] {
            let s = gl.create_shader(kind)?;
            gl.shader_source(s, &format!("{head}{source}"));
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                return Err(gl.get_shader_info_log(s));
            }
            gl.attach_shader(program, s);
            gl.delete_shader(s);
        }
        gl.link_program(program);
        if gl.get_program_link_status(program) { Ok(program) } else { Err(gl.get_program_info_log(program)) }
    }
}

impl StageGl {
    /// With OpenGL of its own on this thread, on a window that never shows.
    #[cfg(windows)]
    pub fn off_screen() -> Result<StageGl, String> {
        StageGl::new(wgl::context()?)
    }

    #[cfg(not(windows))]
    pub fn off_screen() -> Result<StageGl, String> {
        Err("not made for this system yet".into())
    }

    /// The GPU's name.
    pub fn name(&self) -> String {
        unsafe { self.gl.get_parameter_string(glow::RENDERER) }
    }

    /// The context must be current on this thread, and stay so.
    pub fn new(gl: glow::Context) -> Result<StageGl, String> {
        unsafe {
            let program = compile(&gl)?;
            gl.use_program(Some(program));
            for (i, n) in ["art", "colours", "lines", "sprites"].iter().enumerate() {
                gl.uniform_1_i32(gl.get_uniform_location(program, n).as_ref(), i as i32);
            }
            let vao = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(vao));
            let texture = |unit: u32, format: u32, w: usize, h: usize| -> Result<glow::Texture, String> {
                let t = gl.create_texture()?;
                gl.active_texture(glow::TEXTURE0 + unit);
                gl.bind_texture(glow::TEXTURE_2D, Some(t));
                gl.tex_storage_2d(glow::TEXTURE_2D, 1, format, w as i32, h as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
                Ok(t)
            };
            // the sprites can't change more often than once a line
            let textures = [texture(0, glow::R8UI, 256, 256)?, texture(1, glow::R16UI, 64, H)?, texture(2, glow::R16UI, 8, H)?, texture(3, glow::R8UI, 512, H)?];
            let target = texture(4, glow::RGBA8, W, H)?;
            let fbo = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(target), 0);
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                return Err("can't draw off screen".into());
            }
            gl.viewport(0, 0, W as i32, H as i32);
            gl.disable(glow::BLEND);
            gl.disable(glow::DITHER);
            gl.enable(glow::SCISSOR_TEST);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            match gl.get_error() {
                glow::NO_ERROR => Ok(StageGl { gl, program, textures, sprite_sets: H, bytes: vec![0; W * H * 4] }),
                e => Err(format!("OpenGL error {e:#x}")),
            }
        }
    }

    unsafe fn send(&self, unit: usize, y: usize, w: usize, h: usize, kind: u32, data: &[u8]) {
        unsafe {
            self.gl.active_texture(glow::TEXTURE0 + unit as u32);
            self.gl.bind_texture(glow::TEXTURE_2D, Some(self.textures[unit]));
            self.gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, y as i32, w as i32, h as i32, glow::RED_INTEGER, kind, glow::PixelUnpackData::Slice(Some(data)));
        }
    }

    /// Draws the frame into `out`, 0x00RRGGBB. False if the GPU didn't, as after its driver restarted.
    pub fn draw(&mut self, p: &Picture, out: &mut [u32]) -> bool {
        let mut colours = Vec::with_capacity(H * 128);
        let mut lines = Vec::with_capacity(H * 16);
        for (y, (l, shape, back_map)) in p.lines.iter().enumerate() {
            let set = p.sprites.iter().rposition(|s| s.0 <= y).unwrap_or(0).min(self.sprite_sets - 1);
            let (w, h) = shape.tiles();
            let look = l.shown as u16 | (set as u16) << 1;
            for v in [l.lift[0], l.lift[1], l.slide[0], l.slide[1], look, *back_map as u16, w as u16, h as u16] {
                lines.extend_from_slice(&v.to_ne_bytes());
            }
            for c in l.colours {
                colours.extend_from_slice(&c.to_ne_bytes());
            }
        }
        unsafe {
            self.gl.use_program(Some(self.program));
            self.send(1, 0, 64, p.lines.len(), glow::UNSIGNED_SHORT, &colours);
            self.send(2, 0, 8, p.lines.len(), glow::UNSIGNED_SHORT, &lines);
            for (i, (_, s)) in p.sprites.iter().take(self.sprite_sets).enumerate() {
                self.send(3, i, 512, 1, glow::UNSIGNED_BYTE, s);
            }
            let mut drawn = 0;
            for (from, piece, data) in &p.art {
                if *from > drawn {
                    self.rows(drawn, *from);
                    drawn = *from;
                }
                self.send(0, *piece as usize, 256, 1, glow::UNSIGNED_BYTE, data);
            }
            self.rows(drawn, H);
            // the shader makes every pixel solid, so one that isn't was never drawn
            self.bytes.fill(0);
            self.gl.read_pixels(0, 0, W as i32, H as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut self.bytes)));
        }
        // nor is the picture right if anything sent to the GPU was refused
        if unsafe { self.gl.get_error() } != glow::NO_ERROR || self.bytes.chunks_exact(4).any(|b| b[3] != 255) {
            return false;
        }
        for (o, b) in out.iter_mut().zip(self.bytes.chunks_exact(4)) {
            *o = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        }
        true
    }

    unsafe fn rows(&self, from: usize, to: usize) {
        unsafe {
            self.gl.scissor(0, from as i32, W as i32, (to - from) as i32);
            self.gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }
}

#[cfg(windows)]
mod wgl {
    use glow::HasContext;
    use std::ffi::{CStr, c_char, c_void};
    use std::ptr::null_mut;
    type Handle = *mut c_void;

    /// PIXELFORMATDESCRIPTOR
    #[repr(C)]
    struct Format {
        size: u16,
        version: u16,
        flags: u32,
        kind: u8,
        colour_bits: u8,
        rest: [u8; 30],
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowExA(ex: u32, class: *const c_char, name: *const c_char, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Handle, menu: Handle, instance: Handle, param: Handle) -> Handle;
        fn GetDC(window: Handle) -> Handle;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn ChoosePixelFormat(dc: Handle, f: *const Format) -> i32;
        fn SetPixelFormat(dc: Handle, n: i32, f: *const Format) -> i32;
    }
    #[link(name = "opengl32")]
    unsafe extern "system" {
        fn wglCreateContext(dc: Handle) -> Handle;
        fn wglMakeCurrent(dc: Handle, context: Handle) -> i32;
        fn wglGetProcAddress(name: *const c_char) -> *const c_void;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleA(name: *const c_char) -> Handle;
        fn GetProcAddress(module: Handle, name: *const c_char) -> *const c_void;
    }

    /// Kept until the program ends, as the game's thread is.
    pub fn context() -> Result<glow::Context, String> {
        unsafe {
            // HWND_MESSAGE: no place on the desktop, and no messages from other programs to answer
            let window = CreateWindowExA(0, c"STATIC".as_ptr(), c"".as_ptr(), 0, 0, 0, 1, 1, -3isize as Handle, null_mut(), null_mut(), null_mut());
            let dc = if window.is_null() { null_mut() } else { GetDC(window) };
            if dc.is_null() {
                return Err("no window to draw with".into());
            }
            // PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL
            let f = Format { size: 40, version: 1, flags: 0x24, kind: 0, colour_bits: 32, rest: [0; 30] };
            let n = ChoosePixelFormat(dc, &f);
            if n == 0 || SetPixelFormat(dc, n, &f) == 0 {
                return Err("no pixel format".into());
            }
            let context = wglCreateContext(dc);
            if context.is_null() || wglMakeCurrent(dc, context) == 0 {
                return Err("no OpenGL".into());
            }
            let old = GetModuleHandleA(c"opengl32.dll".as_ptr());
            let gl = glow::Context::from_loader_function_cstr(|s: &CStr| {
                let p = wglGetProcAddress(s.as_ptr());
                // the oldest functions come from the DLL itself; the driver answers with a small number for those
                if (-1..=3).contains(&(p as isize)) { GetProcAddress(old, s.as_ptr()) } else { p }
            });
            let v = gl.version();
            if (v.major, v.minor) < (4, 2) { Err(format!("OpenGL {}.{}", v.major, v.minor)) } else { Ok(gl) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{BACK_MAP, FRONT_MAP, Shape, SpritePatch, Stage};

    /// Pictures full of what the game seldom or never does: crowded and hidden sprites, every layer shape, changes on
    /// any line.
    #[test]
    fn gpu_and_painter_agree() {
        let mut gpu = match StageGl::off_screen() {
            Ok(g) => g,
            Err(e) => return println!("not tested, {e}"),
        };
        let mut seed = 1u64;
        let mut rnd = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let mut s = Stage::new();
        let (mut art, mut a, mut b) = (vec![0; 0x10000], vec![0; W * H], vec![0; W * H]);
        for round in 0..300 {
            for _ in 0..if round == 0 { 0x10000 } else { 2000 } {
                s.put(rnd(0x10000) as usize, rnd(256) as u8);
            }
            s.shape = [Shape::Big, Shape::Tall, Shape::Wide][rnd(3) as usize];
            s.back_map = [BACK_MAP, FRONT_MAP][rnd(2) as usize];
            s.line_slides = rnd(2) == 0;
            for l in s.slides.iter_mut() {
                *l = [rnd(1024) as u16, rnd(1024) as u16];
            }
            let mut p = Picture::default();
            for y in 0..H {
                if y == 0 || rnd(40) == 0 {
                    s.shown = rnd(8) != 0;
                    s.lift = [rnd(2048) as u16, rnd(2048) as u16];
                    s.colours[rnd(64) as usize] = rnd(0x1000) as u16 & 0xEEE;
                    s.put(rnd(0x10000) as usize, rnd(256) as u8);
                }
                if y == 0 || rnd(100) == 0 {
                    for i in 0..64 {
                        let left = if rnd(12) == 0 { 0 } else { rnd(512) };
                        let e = [rnd(400), rnd(16) << 8 | if rnd(30) == 0 { rnd(128) } else { (i + 1) % 64 }, rnd(0x10000), left];
                        for (k, v) in e.iter().enumerate() {
                            s.sprites[i as usize * 8 + k * 2..][..2].copy_from_slice(&(*v as u16).to_be_bytes());
                        }
                    }
                    let attr = |s: &Stage, i: usize| u16::from_be_bytes([s.sprites[i * 8 + 4], s.sprites[i * 8 + 5]]);
                    let patch = SpritePatch { hide: attr(&s, 1), remap: [(attr(&s, 2), 5), (attr(&s, 3), 0x8806), (attr(&s, 4), 0x3007)] };
                    s.sprite_patch = (rnd(2) == 0).then_some(patch);
                    s.sprites_new = true;
                }
                p.add_line(&mut s);
            }
            assert!(gpu.draw(&p, &mut a));
            p.paint(&mut art, &mut b);
            assert!(a == b, "round {round}, line {}", a.iter().zip(&b).position(|(x, y)| x != y).unwrap() / W);
        }
    }
}
