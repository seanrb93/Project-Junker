//! Puts the picture on the window through OpenGL, which is what lets the CRT filter be Lola Retro: a chain of eight
//! shaders simulating the console's video encoder, the cable, the TV's decoder, the beam, the phosphor mask and the
//! glass, far too much work for the processor. The shaders are the pack's OpenGL 3.3 port for Kodi, unchanged, in
//! `shaders/lola-retro`, with the values of its Mega Drive preset. See the LICENSE there.
//!
//! Everything goes through here once there is a context, as a window can't reliably mix OpenGL with the other way of
//! drawing: the other filters are still drawn by `picture.rs` and the result shown as a texture.

use glow::{HasContext, PixelPackData, PixelUnpackData};
use glutin::config::{Config, ConfigTemplateBuilder};
use glutin::context::{ContextApi, ContextAttributesBuilder, GlProfile, NotCurrentGlContext, PossiblyCurrentContext, PossiblyCurrentGlContext, Version};
use glutin::display::{GetGlDisplay, GlDisplay};
use glutin::surface::{GlSurface, Surface, SwapInterval, WindowSurface};
use glutin_winit::{ApiPreference, DisplayBuilder, GlWindow};
use std::collections::HashMap;
use std::ffi::CString;
use std::num::NonZeroU32;
use std::rc::Rc;
use winit::event_loop::ActiveEventLoop;
use winit::raw_window_handle::HasWindowHandle;
use winit::window::{Window, WindowAttributes};

use crate::picture::Rect;

#[derive(Clone, Copy)]
enum Size {
    Source(f32),
    Absolute(u32),
    Viewport,
}

struct PassDef {
    name: &'static str,
    source: &'static str,
    x: Size,
    y: Size,
    /// how this pass reads its input
    linear: bool,
    border: bool,
    float: bool,
}

/// `shaders/lola-retro/mega-drive-genesis.slangp`, which RetroArch's rules make this:
/// a texture is read with the filter and wrap mode of the pass after the one that drew it.
const PASSES: [PassDef; 8] = [
    PassDef { name: "native", source: include_str!("../shaders/lola-retro/native.glsl"), x: Size::Source(1.0), y: Size::Source(1.0), linear: false, border: false, float: true },
    PassDef { name: "encode", source: include_str!("../shaders/lola-retro/encode.glsl"), x: Size::Absolute(1280), y: Size::Source(1.0), linear: false, border: true, float: true },
    PassDef { name: "decode", source: include_str!("../shaders/lola-retro/decode.glsl"), x: Size::Source(1.0), y: Size::Source(1.0), linear: true, border: true, float: true },
    PassDef { name: "glow-h", source: include_str!("../shaders/lola-retro/glow-h.glsl"), x: Size::Source(0.125), y: Size::Source(0.5), linear: true, border: false, float: true },
    PassDef { name: "glow-v", source: include_str!("../shaders/lola-retro/glow-v.glsl"), x: Size::Source(1.0), y: Size::Source(1.0), linear: true, border: false, float: true },
    PassDef { name: "beam", source: include_str!("../shaders/lola-retro/beam.glsl"), x: Size::Absolute(2048), y: Size::Source(2.05), linear: true, border: false, float: true },
    PassDef { name: "crt", source: include_str!("../shaders/lola-retro/crt.glsl"), x: Size::Viewport, y: Size::Viewport, linear: true, border: false, float: true },
    PassDef { name: "present", source: include_str!("../shaders/lola-retro/present.glsl"), x: Size::Viewport, y: Size::Viewport, linear: false, border: false, float: false },
];
const PRESET: &str = include_str!("../shaders/lola-retro/mega-drive-genesis.slangp");
const DECODE: usize = 2;
const GLOW_V: usize = 4;

const IDENTITY_MVP: [f32; 16] = [2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, -1.0, -1.0, 0.0, 1.0];

/// The console setting by the frame's width: the pack's numbers 3 for H32 and 2 for H40, which differ in pixel clock
/// and so in how the composite signal's colour fringes fall.
pub fn console_for_width(w: usize) -> f32 {
    if w <= 256 { 3.0 } else { 2.0 }
}

/// Each parameter's value: the shader's default, unless the preset says otherwise.
pub fn parameters() -> HashMap<String, f32> {
    let mut v = HashMap::new();
    for p in &PASSES {
        for line in p.source.lines() {
            let Some(rest) = line.strip_prefix("#pragma parameter ") else { continue };
            let Some((name, rest)) = rest.split_once(' ') else { continue };
            // after the description in quotes: default, lowest, highest, step
            let Some(end) = rest.rfind('"') else { continue };
            if let Some(d) = rest[end + 1..].split_whitespace().next().and_then(|d| d.parse().ok()) {
                v.entry(name.to_string()).or_insert(d);
            }
        }
    }
    for line in PRESET.lines() {
        if !line.starts_with("LR_") {
            continue;
        }
        if let Some((k, val)) = line.split_once('=') {
            if let Ok(val) = val.trim().parse() {
                v.insert(k.trim().to_string(), val);
            }
        }
    }
    // The preset runs the picture 5% past the glass, as a TV did. Here all of it stays on the tube, curve and corners too:
    // the settings and the log draw right up to the edges, and the port's own text would be cut.
    v.insert("LR_OVERSCAN".to_string(), -0.02);
    v
}

/// Output sizes of all the passes, from RetroArch's rule for them.
fn pass_sizes(w: usize, h: usize, view_w: usize, view_h: usize) -> [(i32, i32); 8] {
    let mut out = [(0, 0); 8];
    let (mut sw, mut sh) = (w as f32, h as f32);
    for (i, p) in PASSES.iter().enumerate() {
        let one = |s: Size, source: f32, view: usize| -> f32 {
            match s {
                Size::Source(k) => (source * k).round(),
                Size::Absolute(n) => n as f32,
                Size::Viewport => view as f32,
            }
        };
        let (ow, oh) = (one(p.x, sw, view_w).max(1.0), one(p.y, sh, view_h).max(1.0));
        out[i] = (ow as i32, oh as i32);
        (sw, sh) = (ow, oh);
    }
    out
}

struct Prog {
    program: glow::Program,
    locations: HashMap<&'static str, glow::UniformLocation>,
}

/// A shader's text with its settings' values written in, in place of the uniforms they arrive as: the compiler then
/// leaves out everything this TV and cable don't use, which is most of it.
fn with_values(source: &str, value: impl Fn(&str) -> Option<f32>) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        match line.strip_prefix("uniform float ").and_then(|l| l.strip_suffix(';')).and_then(|n| Some((n, value(n)?))) {
            Some((name, v)) => out.push_str(&format!("const float {name} = {v:?};")),
            None => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

unsafe fn compile(gl: &glow::Context, name: &str, source: &str) -> Result<glow::Program, String> {
    unsafe {
        // the version line has to stay first; OpenGL ES (Android) has its own numbers
        let (_, rest) = source.split_once('\n').ok_or("empty shader")?;
        let version = if gl.version().is_embedded { "#version 300 es" } else { "#version 330" };
        let program = gl.create_program()?;
        let mut shaders = Vec::new();
        for (kind, define) in [(glow::VERTEX_SHADER, "VERTEX"), (glow::FRAGMENT_SHADER, "FRAGMENT")] {
            let s = gl.create_shader(kind)?;
            gl.shader_source(s, &format!("{}\n#define {}\n#line 2\n{}", version, define, rest));
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                return Err(format!("{} {}: {}", name, define, gl.get_shader_info_log(s)));
            }
            gl.attach_shader(program, s);
            shaders.push(s);
        }
        gl.bind_attrib_location(program, 0, "VertexCoord");
        gl.bind_attrib_location(program, 1, "TexCoord");
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(format!("{} link: {}", name, gl.get_program_info_log(program)));
        }
        for s in shaders {
            gl.detach_shader(program, s);
            gl.delete_shader(s);
        }
        Ok(program)
    }
}

const COMMON_UNIFORMS: [&str; 9] = ["MVPMatrix", "Texture", "OrigTexture", "LR_DecodedTexture", "LR_GlowTexture", "TextureSize", "OrigTextureSize", "OutputSize", "FrameCount"];

struct Chain {
    /// the passes, built for each console and cable as they're first wanted
    progs: HashMap<(u32, u32), Vec<Prog>>,
    params: HashMap<String, f32>,
    frame_tex: glow::Texture,
    textures: Vec<glow::Texture>,
    fbos: Vec<glow::Framebuffer>,
    /// frame width and height, picture width and height, for which the textures are sized
    built_for: (usize, usize, usize, usize),
    sizes: [(i32, i32); 8],
    frame_count: i32,
}

unsafe fn set_sampling(gl: &glow::Context, linear: bool, border: bool) {
    // before OpenGL ES 3.2 a border is an extra; without it the picture's edge, black anyway, does
    let v = gl.version();
    let border = border && (!v.is_embedded || (v.major, v.minor) >= (3, 2) || gl.supported_extensions().contains("GL_EXT_texture_border_clamp") || gl.supported_extensions().contains("GL_OES_texture_border_clamp"));
    unsafe {
        let f = if linear { glow::LINEAR } else { glow::NEAREST } as i32;
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, f);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, f);
        let wrap = if border { glow::CLAMP_TO_BORDER } else { glow::CLAMP_TO_EDGE } as i32;
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, wrap);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, wrap);
    }
}

/// Makes the bound texture `w` x `h`, for pixels as 0x00RRGGBB: OpenGL ES has no name for that order, so they go in as
/// red first and the texture swaps red and blue when read.
unsafe fn size_for_pixels(gl: &glow::Context, w: usize, h: usize) {
    unsafe {
        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w as i32, h as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, PixelUnpackData::Slice(None));
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_SWIZZLE_R, glow::BLUE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_SWIZZLE_B, glow::RED as i32);
    }
}

unsafe fn send_pixels(gl: &glow::Context, pixels: &[u32], w: usize, h: usize) {
    unsafe {
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, PixelUnpackData::Slice(Some(as_bytes(&pixels[..w * h]))));
    }
}

impl Chain {
    unsafe fn new(gl: &glow::Context) -> Result<Chain, String> {
        unsafe {
            let mut textures = Vec::new();
            let mut fbos = Vec::new();
            for _ in 0..PASSES.len() {
                textures.push(gl.create_texture()?);
                fbos.push(gl.create_framebuffer()?);
            }
            let frame_tex = gl.create_texture()?;
            Ok(Chain { progs: HashMap::new(), params: parameters(), frame_tex, textures, fbos, built_for: (0, 0, 0, 0), sizes: [(0, 0); 8], frame_count: 0 })
        }
    }

    /// Builds the passes for this console and cable, if they aren't yet.
    unsafe fn build(&mut self, gl: &glow::Context, console: f32, cable: f32) -> Result<(), String> {
        let key = (console.to_bits(), cable.to_bits());
        if self.progs.contains_key(&key) {
            return Ok(());
        }
        let mut progs = Vec::new();
        for p in &PASSES {
            let source = with_values(p.source, |name| match name {
                "LR_CONSOLE" => Some(console),
                "LR_CABLE" => Some(cable),
                _ => self.params.get(name).copied(),
            });
            // SAFETY: the caller's context is current
            unsafe {
                let program = compile(gl, p.name, &source)?;
                let locations = COMMON_UNIFORMS.iter().filter_map(|&n| Some((n, gl.get_uniform_location(program, n)?))).collect();
                progs.push(Prog { program, locations });
            }
        }
        self.progs.insert(key, progs);
        Ok(())
    }

    unsafe fn size_for(&mut self, gl: &glow::Context, w: usize, h: usize, view_w: usize, view_h: usize) -> Result<(), String> {
        unsafe {
            if self.built_for == (w, h, view_w, view_h) {
                return Ok(());
            }
            self.sizes = pass_sizes(w, h, view_w, view_h);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.frame_tex));
            size_for_pixels(gl, w, h);
            set_sampling(gl, PASSES[0].linear, PASSES[0].border);
            for i in 0..PASSES.len() {
                let (ow, oh) = self.sizes[i];
                gl.bind_texture(glow::TEXTURE_2D, Some(self.textures[i]));
                if PASSES[i].float {
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, ow, oh, 0, glow::RGBA, glow::FLOAT, PixelUnpackData::Slice(None));
                } else {
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, ow, oh, 0, glow::RGBA, glow::UNSIGNED_BYTE, PixelUnpackData::Slice(None));
                }
                // read as the pass after this one says; the last is only copied to the window, at its own size
                match PASSES.get(i + 1) {
                    Some(next) => set_sampling(gl, next.linear, next.border),
                    None => set_sampling(gl, false, false),
                }
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbos[i]));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.textures[i]), 0);
                let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
                if status != glow::FRAMEBUFFER_COMPLETE {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                    return Err(format!("{} can't be drawn to: {:x}", PASSES[i].name, status));
                }
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            self.built_for = (w, h, view_w, view_h);
            Ok(())
        }
    }

    /// Runs the chain on a frame. Rows go top first in all of its textures, as the pack expects.
    unsafe fn run(&mut self, gl: &glow::Context, frame: &[u32], w: usize, h: usize, view_w: usize, view_h: usize, cable: f32) -> Result<(), String> {
        unsafe {
            self.size_for(gl, w, h, view_w, view_h)?;
            let console = console_for_width(w);
            self.build(gl, console, cable)?;
            let progs = &self.progs[&(console.to_bits(), cable.to_bits())];
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.frame_tex));
            send_pixels(gl, frame, w, h);
            self.frame_count = self.frame_count.wrapping_add(1);
            for i in 0..PASSES.len() {
                let (ow, oh) = self.sizes[i];
                let (src_tex, src_size) = if i == 0 { (self.frame_tex, (w as i32, h as i32)) } else { (self.textures[i - 1], self.sizes[i - 1]) };
                let prog = &progs[i];
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbos[i]));
                gl.viewport(0, 0, ow, oh);
                gl.use_program(Some(prog.program));
                for (unit, tex) in [(0u32, src_tex), (1, self.frame_tex), (2, self.textures[DECODE]), (3, self.textures[GLOW_V])] {
                    gl.active_texture(glow::TEXTURE0 + unit);
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                }
                let loc = |n: &str| prog.locations.get(n);
                gl.uniform_matrix_4_f32_slice(loc("MVPMatrix"), false, &IDENTITY_MVP);
                gl.uniform_1_i32(loc("Texture"), 0);
                gl.uniform_1_i32(loc("OrigTexture"), 1);
                gl.uniform_1_i32(loc("LR_DecodedTexture"), 2);
                gl.uniform_1_i32(loc("LR_GlowTexture"), 3);
                gl.uniform_2_f32(loc("TextureSize"), src_size.0 as f32, src_size.1 as f32);
                gl.uniform_2_f32(loc("OrigTextureSize"), w as f32, h as f32);
                gl.uniform_2_f32(loc("OutputSize"), ow as f32, oh as f32);
                gl.uniform_1_i32(loc("FrameCount"), self.frame_count);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            Ok(())
        }
    }
}

fn as_bytes(v: &[u32]) -> &[u8] {
    // SAFETY: any u32 is four valid bytes, and the length is exact
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 4) }
}

const BLIT: &str = "#version 330
#ifdef GL_ES
precision highp float;
#endif
#if defined(VERTEX)
in vec2 VertexCoord;
in vec2 TexCoord;
out vec2 uv;
void main() {
    // the window's rows count from the bottom, the textures' from the top
    gl_Position = vec4(VertexCoord.x * 2.0 - 1.0, 1.0 - VertexCoord.y * 2.0, 0.0, 1.0);
    uv = TexCoord;
}
#elif defined(FRAGMENT)
in vec2 uv;
out vec4 FragColor;
uniform sampler2D picture;
uniform float brightness;
void main() {
    FragColor = vec4(texture(picture, uv).rgb * brightness, 1.0);
}
#endif
";

/// The window's OpenGL.
pub struct GlPresenter {
    pub gl: glow::Context,
    context: PossiblyCurrentContext,
    surface: Surface<WindowSurface>,
    size: (u32, u32),
    blit: glow::Program,
    blit_brightness: Option<glow::UniformLocation>,
    window_tex: glow::Texture,
    window_tex_size: (usize, usize),
    /// what's shown round the CRT picture, and the size it was last sent at
    back_tex: glow::Texture,
    back_size: (usize, usize),
    chain: Option<Chain>,
    /// why the chain can't run, if it can't: then the CRT filter falls back on the one in `picture.rs`
    pub crt_error: Option<String>,
    /// the cable, as the shaders number them
    pub cable: f32,
}

/// A window with the way to draw on it: OpenGL, or if there's none, softbuffer.
pub struct Screen {
    pub gl: Option<GlPresenter>,
    pub surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    pub window: Rc<Window>,
    /// why there's no OpenGL
    pub problem: Option<String>,
}

impl Screen {
    pub fn open(el: &ActiveEventLoop, attrs: WindowAttributes) -> Screen {
        match GlPresenter::create(el, attrs.clone(), cfg!(target_os = "android")) {
            Ok((w, gl)) => Screen { gl: Some(gl), surface: None, window: Rc::new(w), problem: None },
            Err(e) => {
                let window = Rc::new(el.create_window(attrs).expect("window"));
                let ctx = softbuffer::Context::new(window.clone()).expect("softbuffer");
                let surface = softbuffer::Surface::new(&ctx, window.clone()).expect("surface");
                Screen { gl: None, surface: Some(surface), window, problem: Some(e) }
            }
        }
    }

    /// Shows what `draw` makes at the window's size.
    pub fn show(&mut self, draw: impl FnOnce(&mut [u32], usize, usize)) {
        let size = self.window.inner_size();
        let (Some(dw), Some(dh)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        let (w, h) = (size.width as usize, size.height as usize);
        if let Some(gl) = &mut self.gl {
            let mut buf = vec![0; w * h];
            draw(&mut buf, w, h);
            gl.show_buffer(Some(&buf), w, h);
        } else if let Some(s) = &mut self.surface {
            if s.resize(dw, dh).is_ok() {
                if let Ok(mut buf) = s.buffer_mut() {
                    draw(&mut buf, w, h);
                    let _ = buf.present();
                }
            }
        }
    }
}

impl Drop for GlPresenter {
    /// A context still in use keeps hold of the window, which Android wants back when the app goes to the background.
    fn drop(&mut self) {
        let _ = self.context.make_not_current_in_place();
    }
}

impl GlPresenter {
    /// Makes the window, with OpenGL 3.3 on it, or OpenGL ES 3 (what Android has) if `es`.
    pub fn create(el: &ActiveEventLoop, attrs: WindowAttributes, es: bool) -> Result<(Window, GlPresenter), String> {
        let template = ConfigTemplateBuilder::new();
        let pick = |mut configs: Box<dyn Iterator<Item = Config> + '_>| configs.next().expect("a pixel format");
        let (window, config) = DisplayBuilder::new().with_preference(if es { ApiPreference::PreferEgl } else { ApiPreference::default() }).with_window_attributes(Some(attrs)).build(el, template, pick).map_err(|e| e.to_string())?;
        let window = window.ok_or("no window")?;
        let handle = window.window_handle().map_err(|e| e.to_string())?.as_raw();
        let display = config.display();
        let wanted = ContextAttributesBuilder::new();
        let wanted = if es {
            wanted.with_context_api(ContextApi::Gles(Some(Version::new(3, 0))))
        } else {
            wanted.with_context_api(ContextApi::OpenGl(Some(Version::new(3, 3)))).with_profile(GlProfile::Core)
        }
        .build(Some(handle));
        // SAFETY: the handle is the window's, and the window outlives the context in the caller
        let context = unsafe { display.create_context(&config, &wanted) }.map_err(|e| e.to_string())?;
        let surface_attrs = window.build_surface_attributes(Default::default()).map_err(|e| e.to_string())?;
        // SAFETY: as above
        let surface = unsafe { display.create_window_surface(&config, &surface_attrs) }.map_err(|e| e.to_string())?;
        let context = context.make_current(&surface).map_err(|e| e.to_string())?;
        // never tear: the game keeps its own time on another thread, so this wait only costs this thread
        let _ = surface.set_swap_interval(&context, SwapInterval::Wait(NonZeroU32::MIN));
        // SAFETY: the context is current on this thread, and stays so
        let gl = unsafe {
            glow::Context::from_loader_function_cstr(|s| {
                let s: &std::ffi::CStr = s;
                let owned = CString::from(s);
                display.get_proc_address(&owned)
            })
        };
        // SAFETY: the same; everything made here belongs to this context
        unsafe {
            let vao = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(vao));
            let vbo = gl.create_buffer()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let quad: [f32; 16] = [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0];
            let bytes = std::slice::from_raw_parts(quad.as_ptr() as *const u8, 64);
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 16, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, 16, 8);
            gl.disable(glow::BLEND);
            gl.disable(glow::DEPTH_TEST);
            if !es {
                gl.disable(glow::FRAMEBUFFER_SRGB);
            }
            let blit = compile(&gl, "blit", BLIT)?;
            let blit_brightness = gl.get_uniform_location(blit, "brightness");
            gl.use_program(Some(blit));
            gl.uniform_1_i32(gl.get_uniform_location(blit, "picture").as_ref(), 0);
            let window_tex = gl.create_texture()?;
            let back_tex = gl.create_texture()?;
            Ok((window, GlPresenter { gl, context, surface, size: (0, 0), blit, blit_brightness, window_tex, window_tex_size: (0, 0), back_tex, back_size: (0, 0), chain: None, crt_error: None, cable: 1.0 }))
        }
    }

    /// Whether the CRT chain is ready, making it the first time it's wanted.
    pub fn crt_ready(&mut self) -> bool {
        if self.chain.is_some() {
            return true;
        }
        if self.crt_error.is_some() {
            return false;
        }
        // SAFETY: the context is current on this thread
        match unsafe { Chain::new(&self.gl) } {
            Ok(c) => {
                self.chain = Some(c);
                true
            }
            Err(e) => {
                self.crt_error = Some(e);
                false
            }
        }
    }

    fn resize(&mut self, dw: u32, dh: u32) {
        if self.size != (dw, dh) {
            if let (Some(w), Some(h)) = (NonZeroU32::new(dw), NonZeroU32::new(dh)) {
                self.surface.resize(&self.context, w, h);
            }
            self.size = (dw, dh);
        }
    }

    /// Shows a picture already drawn at the window's size; the one it was last given, if there's no new one.
    pub fn show_buffer(&mut self, buf: Option<&[u32]>, dw: usize, dh: usize) {
        self.resize(dw as u32, dh as u32);
        let gl = &self.gl;
        // SAFETY: the context is current on this thread; the slice is exactly dw x dh
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.window_tex));
            if self.window_tex_size != (dw, dh) {
                size_for_pixels(gl, dw, dh);
                set_sampling(gl, false, false);
                self.window_tex_size = (dw, dh);
            }
            if let Some(buf) = buf {
                send_pixels(gl, buf, dw, dh);
            }
            gl.viewport(0, 0, dw as i32, dh as i32);
            gl.use_program(Some(self.blit));
            gl.uniform_1_f32(self.blit_brightness.as_ref(), 1.0);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
        let _ = self.surface.swap_buffers(&self.context);
    }

    /// Shows a frame through the CRT chain, in that part of the window, on black or on `back` (drawn at the window's
    /// size, and sent again when `changed`). If the frame isn't `fresh`, it's the last one again and the chain's result
    /// still stands: most of this game is still pictures. False if the chain failed.
    #[allow(clippy::too_many_arguments)]
    pub fn show_crt(&mut self, frame: &[u32], fresh: bool, w: usize, h: usize, r: Rect, dw: usize, dh: usize, brightness: u32, back: Option<(&[u32], bool)>) -> bool {
        self.resize(dw as u32, dh as u32);
        if (fresh || self.chain.is_none()) && !self.run_crt(frame, w, h, r.w, r.h) {
            return false;
        }
        let gl = &self.gl;
        let chain = self.chain.as_ref().expect("just ran");
        // SAFETY: the context is current on this thread
        unsafe {
            gl.viewport(0, 0, dw as i32, dh as i32);
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            if let Some((b, changed)) = back.filter(|(b, _)| b.len() >= dw * dh) {
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.back_tex));
                if changed || self.back_size != (dw, dh) {
                    size_for_pixels(gl, dw, dh);
                    send_pixels(gl, b, dw, dh);
                    set_sampling(gl, false, false);
                    self.back_size = (dw, dh);
                }
                gl.use_program(Some(self.blit));
                gl.uniform_1_f32(self.blit_brightness.as_ref(), 1.0);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            gl.viewport(r.x as i32, (dh - r.y - r.h) as i32, r.w as i32, r.h as i32);
            gl.use_program(Some(self.blit));
            gl.uniform_1_f32(self.blit_brightness.as_ref(), brightness as f32 / 100.0);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(chain.textures[PASSES.len() - 1]));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
        let _ = self.surface.swap_buffers(&self.context);
        true
    }

    /// Runs the chain without showing it.
    pub fn run_crt(&mut self, frame: &[u32], w: usize, h: usize, view_w: usize, view_h: usize) -> bool {
        if view_w == 0 || view_h == 0 || w == 0 || h == 0 || !self.crt_ready() {
            return self.crt_error.is_none();
        }
        let chain = self.chain.as_mut().expect("ready");
        // SAFETY: the context is current on this thread
        match unsafe { chain.run(&self.gl, frame, w, h, view_w, view_h, self.cable) } {
            Ok(()) => true,
            Err(e) => {
                self.crt_error = Some(e);
                self.chain = None;
                false
            }
        }
    }

    /// The chain's last result, as 0xRRGGBB, top row first: for checking it.
    pub fn read_crt(&mut self) -> Option<(Vec<u32>, usize, usize)> {
        let chain = self.chain.as_ref()?;
        let (w, h) = chain.sizes[PASSES.len() - 1];
        let mut bytes = vec![0u8; w as usize * h as usize * 4];
        // SAFETY: the context is current on this thread, and the buffer is the size asked for
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(chain.fbos[PASSES.len() - 1]));
            self.gl.read_pixels(0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, PixelPackData::Slice(Some(&mut bytes)));
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        let pixels = bytes.chunks(4).map(|c| (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32).collect();
        Some((pixels, w as usize, h as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preset_reaches_the_parameters() {
        let p = parameters();
        // set by the preset, against the shader's default
        assert_eq!(p["LR_CABLE"], 1.0);
        assert_eq!(p["LR_MASK_STR"], 0.5);
        assert_eq!(p["LR_CURV_Y"], 0.06);
        assert_eq!(p["LR_OVERSCAN"], -0.02, "the whole picture shows");
        // in no preset line: the shader's own
        assert!(p.contains_key("LR_HIRES"), "{:?}", p.keys().collect::<Vec<_>>());
    }

    #[test]
    fn pass_sizes_follow_the_preset() {
        let s = pass_sizes(256, 224, 1280, 960);
        assert_eq!(s[0], (256, 224));
        assert_eq!(s[1], (1280, 224));
        assert_eq!(s[2], (1280, 224));
        assert_eq!(s[3], (160, 112));
        assert_eq!(s[4], (160, 112));
        assert_eq!(s[5], (2048, 230));
        assert_eq!(s[6], (1280, 960));
        assert_eq!(s[7], (1280, 960));
    }

    #[test]
    fn the_console_follows_the_width() {
        assert_eq!(console_for_width(256), 3.0);
        assert_eq!(console_for_width(320), 2.0);
    }
}
