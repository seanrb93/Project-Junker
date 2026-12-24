//! Snatcher for Windows. usage: snatcher [path to "Snatcher (USA).cue"]
//!
//! Keys: arrows = D-pad, Z = A, X = B, C = C, Enter = Start, Esc = quit. An XInput pad works too (A, B, X = A, B, C).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use snatcher::disc::Disc;
use snatcher::hw::Machine;
use snatcher::sched::{self, Host};
use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
use winit::window::{Icon, Window, WindowId};

/// Sound queued ahead of the device: enough to ride out one frame's work, little enough to stay in step with the picture.
const QUEUE_LIMIT: usize = 1800;

#[derive(Default)]
struct Video {
    pixels: Vec<u32>,
    w: usize,
    h: usize,
}

struct Shared {
    video: Mutex<Video>,
    keys: AtomicU32,
    audio: Mutex<VecDeque<(i16, i16)>>,
    audio_room: Condvar,
    has_audio: std::sync::atomic::AtomicBool,
}

#[repr(C)]
#[derive(Default)]
struct XInputState {
    packet: u32,
    buttons: u16,
    lt: u8,
    rt: u8,
    lx: i16,
    ly: i16,
    rx: i16,
    ry: i16,
}

#[link(name = "xinput")]
unsafe extern "system" {
    fn XInputGetState(user: u32, state: *mut XInputState) -> u32;
}

fn xinput_pad() -> u16 {
    let mut st = XInputState::default();
    if unsafe { XInputGetState(0, &mut st) } != 0 {
        return 0;
    }
    let b = st.buttons;
    let mut p = 0u16;
    for (x, bit) in [(0x0001u16, 0u16), (0x0002, 1), (0x0004, 2), (0x0008, 3), (0x2000, 4), (0x4000, 5), (0x1000, 6), (0x0010, 7)] {
        if b & x != 0 {
            p |= 1 << bit;
        }
    }
    if st.lx < -16000 {
        p |= 1 << 2;
    }
    if st.lx > 16000 {
        p |= 1 << 3;
    }
    if st.ly > 16000 {
        p |= 1 << 0;
    }
    if st.ly < -16000 {
        p |= 1 << 1;
    }
    p
}

struct EmuHost {
    shared: Arc<Shared>,
    proxy: EventLoopProxy<()>,
    save_path: PathBuf,
    next_frame: Instant,
    /// SNATCHER_STATS=file: frame times, for measuring the pace
    stats: Option<(Instant, u32, std::fs::File)>,
}

impl Host for EmuHost {
    fn frame(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) {
        if let Some((start, n, log)) = self.stats.as_mut() {
            *n += 1;
            if *n % 60 == 0 || *n < 10 {
                use std::io::Write;
                let q = self.shared.audio.lock().unwrap().len();
                let _ = writeln!(log, "frame {} at {:.3}s queue {}", n, start.elapsed().as_secs_f64(), q);
                let _ = log.flush();
            }
        }
        {
            let mut v = self.shared.video.lock().unwrap();
            v.w = w;
            v.h = h;
            v.pixels.clear();
            for y in 0..h {
                v.pixels.extend_from_slice(&pixels[y * stride..y * stride + w]);
            }
        }
        let _ = self.proxy.send_event(());
    }

    fn audio(&mut self, samples: &[(i16, i16)]) {
        if self.shared.has_audio.load(Ordering::Relaxed) {
            let mut q = self.shared.audio.lock().unwrap();
            q.extend(samples.iter().copied());
            while q.len() > QUEUE_LIMIT {
                q = self.shared.audio_room.wait(q).unwrap();
            }
        } else {
            // no sound device: pace by the clock at 59.92 Hz
            self.next_frame += Duration::from_nanos(16_688_000);
            let now = Instant::now();
            if self.next_frame > now {
                std::thread::sleep(self.next_frame - now);
            } else {
                self.next_frame = now;
            }
        }
    }

    fn pad(&mut self) -> u16 {
        self.shared.keys.load(Ordering::Relaxed) as u16 | xinput_pad()
    }

    fn save(&mut self, data: &[u8]) {
        let tmp = self.save_path.with_extension("tmp");
        if std::fs::write(&tmp, data).is_ok() {
            let _ = std::fs::rename(&tmp, &self.save_path);
        }
    }
}

fn key_bit(k: KeyCode) -> Option<u32> {
    Some(match k {
        KeyCode::ArrowUp => 0,
        KeyCode::ArrowDown => 1,
        KeyCode::ArrowLeft => 2,
        KeyCode::ArrowRight => 3,
        KeyCode::KeyX => 4,
        KeyCode::KeyC => 5,
        KeyCode::KeyZ => 6,
        KeyCode::Enter => 7,
        _ => return None,
    })
}

struct App {
    shared: Arc<Shared>,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Project Junker")
            .with_inner_size(LogicalSize::new(320 * 3, 224 * 3))
            .with_window_icon(Icon::from_resource(1, None).ok())
            .with_taskbar_icon(Icon::from_resource(1, None).ok());
        let w = Rc::new(el.create_window(attrs).expect("window"));
        let ctx = softbuffer::Context::new(w.clone()).expect("softbuffer");
        self.surface = Some(softbuffer::Surface::new(&ctx, w.clone()).expect("surface"));
        self.window = Some(w);
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, _e: ()) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(k) = event.physical_key {
                    if k == KeyCode::Escape {
                        el.exit();
                    }
                    if let Some(b) = key_bit(k) {
                        if event.state == ElementState::Pressed {
                            self.shared.keys.fetch_or(1 << b, Ordering::Relaxed);
                        } else {
                            self.shared.keys.fetch_and(!(1 << b), Ordering::Relaxed);
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => self.draw(),
            _ => {}
        }
    }
}

impl App {
    fn draw(&mut self) {
        let (Some(win), Some(surf)) = (&self.window, &mut self.surface) else { return };
        let size = win.inner_size();
        let (Some(dw), Some(dh)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        if surf.resize(dw, dh).is_err() {
            return;
        }
        let Ok(mut buf) = surf.buffer_mut() else { return };
        let v = self.shared.video.lock().unwrap();
        let (dw, dh) = (dw.get() as usize, dh.get() as usize);
        buf.fill(0);
        if v.w > 0 && v.h > 0 {
            // the picture is always 4:3, whatever its width in pixels; keep the aspect, centred
            let scale_h = dh.min(dw * 3 / 4);
            let scale_w = scale_h * 4 / 3;
            let (ox, oy) = ((dw - scale_w) / 2, (dh - scale_h) / 2);
            for y in 0..scale_h {
                let sy = y * v.h / scale_h;
                let row = &v.pixels[sy * v.w..sy * v.w + v.w];
                let out = &mut buf[(y + oy) * dw + ox..(y + oy) * dw + ox + scale_w];
                for (x, p) in out.iter_mut().enumerate() {
                    *p = row[x * v.w / scale_w];
                }
            }
        }
        drop(v);
        let _ = buf.present();
    }
}

fn start_audio(shared: &Arc<Shared>) -> Option<cpal::Stream> {
    let host = cpal::default_host();
    let dev = host.default_output_device()?;
    let cfg = cpal::StreamConfig { channels: 2, sample_rate: 44100, buffer_size: cpal::BufferSize::Default };
    let sh = shared.clone();
    let stream = dev
        .build_output_stream(
            cfg,
            move |out: &mut [i16], _| {
                let mut q = sh.audio.lock().unwrap();
                for frame in out.chunks_mut(2) {
                    let (l, r) = q.pop_front().unwrap_or((0, 0));
                    frame[0] = l;
                    frame[1] = r;
                }
                if q.len() <= QUEUE_LIMIT {
                    sh.audio_room.notify_all();
                }
            },
            |_| {},
            None,
        )
        .ok()?;
    stream.play().ok()?;
    Some(stream)
}

fn find_cue() -> Option<PathBuf> {
    if let Some(a) = std::env::args().nth(1) {
        return Some(PathBuf::from(a));
    }
    let mut dirs = vec![PathBuf::from(".")];
    if let Ok(e) = std::env::current_exe() {
        if let Some(d) = e.parent() {
            dirs.push(d.to_path_buf());
        }
    }
    for d in dirs {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for f in rd.flatten() {
                let p = f.path();
                if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("cue")) {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn message(text: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxA(hwnd: *mut std::ffi::c_void, text: *const u8, caption: *const u8, kind: u32) -> i32;
    }
    let t = format!("{}\0", text);
    unsafe { MessageBoxA(std::ptr::null_mut(), t.as_ptr(), b"Project Junker\0".as_ptr(), 0x10) };
}

fn main() {
    let t0 = Instant::now();
    let Some(cue) = find_cue() else {
        message("Put this next to \"Snatcher (USA).cue\", or give the path to the .cue file as the argument.");
        return;
    };
    let disc = match Disc::open(Path::new(&cue)) {
        Ok(d) => d,
        Err(e) => {
            message(&format!("Can't read {}: {}", cue.display(), e));
            return;
        }
    };
    // no console in the release build: leave a report where the player can find it
    let crash_path = cue.with_extension("crash.txt");
    std::panic::set_hook(Box::new(move |info| {
        let text = format!("{}

{}", info, std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(&crash_path, &text);
        message(&format!("The game stopped: {}

Details are in {}", info, crash_path.display()));
    }));
    let save_path = cue.with_extension("sav");
    let mut machine = Machine::new(Some(disc));
    if let Ok(d) = std::fs::read(&save_path) {
        machine.brm.load_bytes(&d);
    }

    let event_loop = EventLoop::<()>::with_user_event().build().expect("event loop");
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = event_loop.create_proxy();
    let shared = Arc::new(Shared {
        video: Mutex::new(Video::default()),
        keys: AtomicU32::new(0),
        audio: Mutex::new(VecDeque::new()),
        audio_room: Condvar::new(),
        has_audio: Default::default(),
    });
    let stream = start_audio(&shared);
    shared.has_audio.store(stream.is_some(), Ordering::Relaxed);

    let stats = std::env::var("SNATCHER_STATS").ok().and_then(|p| std::fs::File::create(p).ok()).map(|f| (t0, 0, f));
    let sh = shared.clone();
    std::thread::Builder::new()
        .name("game".into())
        .stack_size(16 << 20)
        .spawn(move || {
            let host = Box::new(EmuHost { shared: sh, proxy, save_path, next_frame: Instant::now(), stats });
            sched::run(machine, host);
        })
        .expect("game thread");

    let mut app = App { shared, window: None, surface: None };
    let _ = event_loop.run_app(&mut app);
    drop(stream);
    std::process::exit(0);
}
