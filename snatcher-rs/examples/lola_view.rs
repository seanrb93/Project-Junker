//! Dev tool: runs a PPM from the headless runner through the real CRT chain, to look at it and time it.
//! usage: lola_view <in.ppm> <out.ppm> <width> <height> [cable: 0 RF, 1 composite, 2 S-Video, 3 RGB, 4 TV show]

use snatcher::gl_present::GlPresenter;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

struct App;

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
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
        let (vw, vh): (usize, usize) = (a[3].parse().unwrap(), a[4].parse().unwrap());
        let attrs = Window::default_attributes().with_visible(false);
        let (_window, mut gl) = GlPresenter::create(el, attrs).expect("OpenGL");
        use glow::HasContext;
        // SAFETY: the context is current here
        println!("{}", unsafe { gl.gl.get_parameter_string(glow::RENDERER) });
        let t = std::time::Instant::now();
        assert!(gl.crt_ready(), "{:?}", gl.crt_error);
        // try other values of the shader's settings: LOLA=NAME=value,NAME=value
        for kv in std::env::var("LOLA").unwrap_or_default().split(',').filter(|k| !k.is_empty()) {
            let (k, v) = kv.split_once('=').unwrap();
            gl.set_crt_param(k, v.parse().unwrap());
        }
        gl.cable = a.get(5).and_then(|v| v.parse().ok()).unwrap_or(1.0);
        println!("compiled in {:.2} s", t.elapsed().as_secs_f64());
        let mut last = 0.0;
        for n in 0..30 {
            let t = std::time::Instant::now();
            assert!(gl.run_crt(&src, w, h, vw, vh), "{:?}", gl.crt_error);
            // SAFETY: as above
            unsafe { gl.gl.finish() };
            last = t.elapsed().as_secs_f64() * 1000.0;
            if n == 0 {
                println!("first frame {:.1} ms", last);
            }
        }
        println!("frame {:.1} ms", last);
        let (p, ow, oh) = gl.read_crt().unwrap();
        let mut out = format!("P6\n{} {}\n255\n", ow, oh).into_bytes();
        for v in p {
            out.extend_from_slice(&[(v >> 16) as u8, (v >> 8) as u8, v as u8]);
        }
        std::fs::write(&a[2], out).unwrap();
        el.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

fn main() {
    EventLoop::new().unwrap().run_app(&mut App).unwrap();
}
