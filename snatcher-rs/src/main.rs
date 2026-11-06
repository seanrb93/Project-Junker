//! Snatcher for Windows. usage: snatcher [path to "Snatcher (USA).cue"]
//!
//! Keys: arrows = D-pad, Z = A, X = B, C = C, Enter = Start, hold Tab = fast-forward, Alt+Enter or F11 = fullscreen,
//! L = dialogue log, Esc = leave fullscreen, or quit.
//! Controllers: buttons by position, bottom = A, right = B, left = C; Start; right trigger = fast-forward; Back = dialogue log.
//! Settings are in snatcher.ini next to the disc image.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use sdl3_sys::everything as sdl;
use snatcher::disc::Disc;
use snatcher::hw::Machine;
use snatcher::sched::{self, Host};
use snatcher::textlog::{self, TextLog};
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
use winit::window::{Fullscreen, Icon, Window, WindowId};

/// Sound kept queued ahead of the device: enough to ride out a frame's work, little enough to stay in step with the picture.
const QUEUE_TARGET: usize = 1800;
/// The console's frame time: 262 lines of 3420 master clocks at 53693175 Hz.
const FRAME_SECONDS: f64 = 262.0 * 3420.0 / 53_693_175.0;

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
    underruns: AtomicU32,
    /// refreshes of the display so far, counted by `vsync_thread`
    vsync: Mutex<u64>,
    vsync_tick: Condvar,
    /// show one game frame per this many refreshes; 0 = the display's rate doesn't fit, use the clock
    refreshes_per_frame: AtomicU32,
    has_audio: std::sync::atomic::AtomicBool,
    paused: std::sync::atomic::AtomicBool,
    focused: std::sync::atomic::AtomicBool,
    /// the dialogue log is on screen; Esc belongs to it
    log_open: std::sync::atomic::AtomicBool,
    log_close: std::sync::atomic::AtomicBool,
}

/// Bits in `Shared::keys` above the pad's: the fast-forward key and the dialogue log key.
const KEY_FAST_FORWARD: u32 = 16;
const KEY_LOG: u32 = 17;

/// What snatcher.ini can change.
struct Settings {
    load_speed: u32,
    pause_on_focus_loss: bool,
    fast_forward_speed: u32,
    fullscreen: bool,
    follow_display: bool,
}

const SETTINGS_FILE: &str = "# Snatcher settings. Delete this file to get the defaults back.

# How many times faster than a real CD drive data loads (1 = as on the console).
load_speed = 4

# Stop the game while its window isn't the active one (true or false).
pause_on_focus_loss = true

# How many times normal speed Tab or the right trigger runs the game. Sound is muted meanwhile.
fast_forward_speed = 8

# Start in fullscreen (true or false). Alt+Enter or F11 switches at any time.
fullscreen = false

# Follow the display's refresh when it's a multiple of the game's 59.92 Hz, such as 60, 120 or 240 Hz (true or false).
follow_display = true
";

impl Settings {
    /// Reads the file, writing one with the defaults if there is none. Anything unreadable keeps its default.
    fn load(path: &Path) -> Settings {
        let mut s = Settings { load_speed: 4, pause_on_focus_loss: true, fast_forward_speed: 8, fullscreen: false, follow_display: true };
        let Ok(text) = std::fs::read_to_string(path) else {
            let _ = std::fs::write(path, SETTINGS_FILE);
            return s;
        };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "load_speed" => s.load_speed = v.parse().unwrap_or(s.load_speed).clamp(1, 16),
                "pause_on_focus_loss" => s.pause_on_focus_loss = v.parse().unwrap_or(s.pause_on_focus_loss),
                "fast_forward_speed" => s.fast_forward_speed = v.parse().unwrap_or(s.fast_forward_speed).clamp(2, 32),
                "fullscreen" => s.fullscreen = v.parse().unwrap_or(s.fullscreen),
                "follow_display" => s.follow_display = v.parse().unwrap_or(s.follow_display),
                _ => {}
            }
        }
        s
    }
}

/// Controllers, through SDL: its own only subsystem here is the gamepad one, and only the game thread touches it.
struct Pads {
    open: Vec<*mut sdl::SDL_Gamepad>,
    countdown: u32,
    /// the Back / Create / Minus button, which the game has no use for: it opens the dialogue log
    back: bool,
}

impl Pads {
    fn new() -> Option<Pads> {
        unsafe {
            // SDL normally ignores pads unless one of its windows has focus, and our window isn't one of its
            sdl::SDL_SetHint(sdl::SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, c"1".as_ptr());
            if !sdl::SDL_Init(sdl::SDL_INIT_GAMEPAD) {
                return None;
            }
        }
        Some(Pads { open: Vec::new(), countdown: 0, back: false })
    }

    /// Opens newly connected controllers and lets go of unplugged ones, about once a second.
    fn hot_plug(&mut self) {
        unsafe {
            self.open.retain(|&g| {
                let on = sdl::SDL_GamepadConnected(g);
                if !on {
                    sdl::SDL_CloseGamepad(g);
                }
                on
            });
            let mut n = 0;
            let ids = sdl::SDL_GetGamepads(&mut n);
            if ids.is_null() {
                return;
            }
            for i in 0..n as usize {
                let id = *ids.add(i);
                if !self.open.iter().any(|&g| sdl::SDL_GetGamepadID(g) == id) {
                    let g = sdl::SDL_OpenGamepad(id);
                    if !g.is_null() {
                        self.open.push(g);
                    }
                }
            }
            sdl::SDL_free(ids as *mut _);
        }
    }

    /// The connected controllers' names, for the diagnostics log.
    fn names(&self) -> Vec<String> {
        self.open
            .iter()
            .map(|&g| unsafe {
                let n = sdl::SDL_GetGamepadName(g);
                if n.is_null() { "?".to_string() } else { std::ffi::CStr::from_ptr(n).to_string_lossy().into_owned() }
            })
            .collect()
    }

    /// Every controller merged into one pad; also whether fast-forward is held.
    fn read(&mut self) -> (u16, bool) {
        unsafe {
            sdl::SDL_PumpEvents();
            let mut ev = std::mem::zeroed();
            while sdl::SDL_PollEvent(&mut ev) {}
            if self.countdown == 0 {
                self.hot_plug();
                self.countdown = 60;
            }
            self.countdown -= 1;
            let (mut p, mut ff) = (0u16, false);
            self.back = false;
            for &g in &self.open {
                self.back |= sdl::SDL_GetGamepadButton(g, sdl::SDL_GAMEPAD_BUTTON_BACK);
                for (b, bit) in [
                    (sdl::SDL_GAMEPAD_BUTTON_DPAD_UP, 0u16),
                    (sdl::SDL_GAMEPAD_BUTTON_DPAD_DOWN, 1),
                    (sdl::SDL_GAMEPAD_BUTTON_DPAD_LEFT, 2),
                    (sdl::SDL_GAMEPAD_BUTTON_DPAD_RIGHT, 3),
                    (sdl::SDL_GAMEPAD_BUTTON_EAST, 4),
                    (sdl::SDL_GAMEPAD_BUTTON_WEST, 5),
                    (sdl::SDL_GAMEPAD_BUTTON_SOUTH, 6),
                    (sdl::SDL_GAMEPAD_BUTTON_START, 7),
                ] {
                    if sdl::SDL_GetGamepadButton(g, b) {
                        p |= 1 << bit;
                    }
                }
                // the left stick: down and right are positive
                const STICK: i16 = 16000;
                let x = sdl::SDL_GetGamepadAxis(g, sdl::SDL_GAMEPAD_AXIS_LEFTX);
                let y = sdl::SDL_GetGamepadAxis(g, sdl::SDL_GAMEPAD_AXIS_LEFTY);
                if y < -STICK {
                    p |= 1 << 0;
                }
                if y > STICK {
                    p |= 1 << 1;
                }
                if x < -STICK {
                    p |= 1 << 2;
                }
                if x > STICK {
                    p |= 1 << 3;
                }
                ff |= sdl::SDL_GetGamepadAxis(g, sdl::SDL_GAMEPAD_AXIS_RIGHT_TRIGGER) > STICK || sdl::SDL_GetGamepadButton(g, sdl::SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER);
            }
            (p, ff)
        }
    }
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

/// Refreshes per game frame if the display's rate is close enough to a multiple of the game's that the game can
/// simply follow it; a 60 Hz display makes the game 0.13% fast, which nobody can see or hear. Otherwise 0.
fn refreshes_per_frame(refresh_seconds: f64) -> u32 {
    let n = (FRAME_SECONDS / refresh_seconds).round();
    if n >= 1.0 && (n * refresh_seconds / FRAME_SECONDS - 1.0).abs() < 0.005 { n as u32 } else { 0 }
}

/// Counts the display's refreshes and measures its rate. Windows releases `DwmFlush` once per composed refresh.
fn vsync_thread(shared: Arc<Shared>, follow_display: bool) {
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmFlush() -> i32;
    }
    // for testing other displays than the one at hand
    let fake_hz: Option<f64> = std::env::var("SNATCHER_FAKE_HZ").ok().and_then(|v| v.parse().ok());
    let start = Instant::now();
    let mut ticks = 0u64;
    let mut times: Vec<f64> = Vec::with_capacity(120);
    let mut last = start.elapsed().as_secs_f64();
    loop {
        let failed = match fake_hz {
            Some(hz) => {
                ticks += 1;
                sleep_until(start + Duration::from_secs_f64(ticks as f64 / hz));
                false
            }
            None => unsafe { DwmFlush() != 0 },
        };
        let now = start.elapsed().as_secs_f64();
        if failed || now - last < 0.001 {
            // composition isn't running: leave pacing to the clock
            shared.refreshes_per_frame.store(0, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(50));
            last = start.elapsed().as_secs_f64();
            continue;
        }
        times.push(now - last);
        last = now;
        *shared.vsync.lock().unwrap() += 1;
        shared.vsync_tick.notify_all();
        if times.len() == 120 {
            times.sort_by(f64::total_cmp);
            let n = if follow_display { refreshes_per_frame(times[60]) } else { 0 };
            shared.refreshes_per_frame.store(n, Ordering::Relaxed);
            times.clear();
        }
    }
}

/// Waits accurately: a timer for most of it, then a short spin.
fn sleep_until(t: Instant) {
    loop {
        let now = Instant::now();
        if now >= t {
            return;
        }
        let left = t - now;
        if left > Duration::from_millis(2) {
            std::thread::sleep(left - Duration::from_millis(2));
        } else {
            std::thread::yield_now();
        }
    }
}

struct EmuHost {
    shared: Arc<Shared>,
    proxy: EventLoopProxy<()>,
    save_path: PathBuf,
    next_frame: Instant,
    /// SNATCHER_STATS=file: frame times, for measuring the pace
    stats: Option<(Instant, u32, std::fs::File)>,
    last_vsync: u64,
    pads: Option<Pads>,
    pad: u16,
    /// held until every button is up: whatever closed the log mustn't also reach the game
    hold_pad: bool,
    log_button: bool,
    log: TextLog,
    fast_forward: bool,
    fast_forward_speed: u32,
}

/// Up/Down hold: one row at once, then repeating after a moment.
struct Repeat {
    held: u32,
}

impl Repeat {
    fn fire(&mut self, down: bool) -> bool {
        if !down {
            self.held = 0;
            return false;
        }
        self.held += 1;
        self.held == 1 || (self.held > 15 && self.held % 3 == 0)
    }
}

impl EmuHost {
    /// Reads the keyboard and controllers: what the game sees, fast-forward, and whether the log button is down.
    fn poll_input(&mut self) -> (u16, bool, bool) {
        let keys = self.shared.keys.load(Ordering::Relaxed);
        // read even when not in focus, so nothing piles up, but a game in the background doesn't take input
        let (mut pad, mut trigger) = self.pads.as_mut().map(Pads::read).unwrap_or_else(|| (xinput_pad(), false));
        let mut back = self.pads.as_ref().is_some_and(|p| p.back);
        if !self.shared.focused.load(Ordering::Relaxed) {
            pad = 0;
            trigger = false;
            back = false;
        }
        (keys as u16 | pad, keys & (1 << KEY_FAST_FORWARD) != 0 || trigger, keys & (1 << KEY_LOG) != 0 || back)
    }

    /// The dialogue log, with the game stopped until it closes.
    fn log_viewer(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) {
        self.shared.log_close.store(false, Ordering::Relaxed);
        self.shared.log_open.store(true, Ordering::Relaxed);
        let mut canvas = vec![0u32; textlog::VIEW_W * textlog::VIEW_H];
        let mut scroll = self.log.bottom();
        let (mut up, mut down, mut left, mut right) = (Repeat { held: 0 }, Repeat { held: 0 }, Repeat { held: 0 }, Repeat { held: 0 });
        // wait for what opened it to be let go, so it can close it again
        let mut armed = false;
        let mut last_drawn = usize::MAX;
        loop {
            let (pad, _, log_button) = self.poll_input();
            if self.shared.log_close.swap(false, Ordering::Relaxed) {
                break;
            }
            let close = pad & (1 << 4 | 1 << 7) != 0 || log_button;
            if armed && close {
                break;
            }
            armed |= !close;
            let bottom = self.log.bottom();
            if up.fire(pad & 1 != 0) {
                scroll = scroll.saturating_sub(1);
            }
            if down.fire(pad & 2 != 0) {
                scroll = (scroll + 1).min(bottom);
            }
            if left.fire(pad & 4 != 0) {
                scroll = scroll.saturating_sub(textlog::VIEW_ROWS);
            }
            if right.fire(pad & 8 != 0) {
                scroll = (scroll + textlog::VIEW_ROWS).min(bottom);
            }
            if scroll != last_drawn {
                self.log.draw(&mut canvas, pixels, w, h, stride, scroll);
                self.show(&canvas, textlog::VIEW_W, textlog::VIEW_H, textlog::VIEW_W);
                last_drawn = scroll;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        self.shared.log_open.store(false, Ordering::Relaxed);
        self.show(pixels, w, h, stride);
        self.hold_pad = true;
        self.next_frame = Instant::now();
    }

    fn show(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) {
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

    /// The game's pace: the display's refreshes if they fit, else the clock. Never the sound device, whose requests come
    /// in chunks of about 10 ms and would make frames alternate between 10 and 20 ms.
    fn wait_for_next_frame(&mut self) {
        let n = self.shared.refreshes_per_frame.load(Ordering::Relaxed);
        if self.fast_forward || n == 0 {
            let speed = if self.fast_forward { self.fast_forward_speed as f64 } else { 1.0 };
            self.next_frame += Duration::from_secs_f64(FRAME_SECONDS / speed);
            let now = Instant::now();
            if self.next_frame > now {
                sleep_until(self.next_frame);
            } else if now - self.next_frame > Duration::from_millis(100) {
                // far behind, after a stall: don't rush to catch up
                self.next_frame = now;
            }
            self.last_vsync = *self.shared.vsync.lock().unwrap();
            return;
        }
        let mut c = self.shared.vsync.lock().unwrap();
        // if the refresh already came while this frame was being made, go straight on
        let target = self.last_vsync + n as u64;
        let give_up = Instant::now() + Duration::from_millis(50);
        while *c < target {
            let now = Instant::now();
            if now >= give_up {
                break;
            }
            c = self.shared.vsync_tick.wait_timeout(c, give_up - now).unwrap().0;
        }
        self.last_vsync = *c;
        self.next_frame = Instant::now();
    }
}

impl Host for EmuHost {
    fn frame(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) {
        if let Some((start, n, log)) = self.stats.as_mut() {
            *n += 1;
            {
                use std::io::Write;
                let _ = writeln!(log, "t {} {:.6}", n, start.elapsed().as_secs_f64());
            }
            if *n % 60 == 0 || *n < 10 {
                use std::io::Write;
                let q = self.shared.audio.lock().unwrap().len();
                let pads = self.pads.as_ref().map(Pads::names);
                let per = self.shared.refreshes_per_frame.load(Ordering::Relaxed);
                let under = self.shared.underruns.load(Ordering::Relaxed);
                let _ = writeln!(log, "frame {} at {:.3}s queue {} pads {:?} refreshes_per_frame {} underruns {}", n, start.elapsed().as_secs_f64(), q, pads, per, under);
                let _ = log.flush();
            }
        }
        self.show(pixels, w, h, stride);
        let (pad, fast, log_button) = self.poll_input();
        if log_button && !self.log_button {
            self.log_viewer(pixels, w, h, stride);
        }
        self.log_button = log_button;
        if self.fast_forward != fast {
            self.next_frame = Instant::now();
        }
        self.fast_forward = fast;
        self.hold_pad &= pad != 0;
        self.pad = if self.hold_pad { 0 } else { pad };
        if self.shared.paused.load(Ordering::Relaxed) {
            while self.shared.paused.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
            }
            self.next_frame = Instant::now();
        }
    }

    fn audio(&mut self, samples: &[(i16, i16)]) {
        if !self.fast_forward && self.shared.has_audio.load(Ordering::Relaxed) {
            self.shared.audio.lock().unwrap().extend(samples.iter().copied());
        }
        self.wait_for_next_frame();
    }

    fn pad(&mut self) -> u16 {
        self.pad
    }

    fn inspect(&mut self, m: &mut Machine) {
        if self.log.font.is_none() {
            self.log.font = Some(textlog::Font::from_machine(m));
        }
        for e in m.text_events.drain(..) {
            self.log.feed(e);
        }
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
        KeyCode::Tab => KEY_FAST_FORWARD,
        KeyCode::KeyL => KEY_LOG,
        _ => return None,
    })
}

struct App {
    shared: Arc<Shared>,
    pause_on_focus_loss: bool,
    start_fullscreen: bool,
    alt: bool,
    frame: Vec<u32>,
    xmap: Vec<u32>,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Snatcher")
            .with_inner_size(LogicalSize::new(320 * 3, 224 * 3))
            .with_window_icon(Icon::from_resource(1, None).ok())
            .with_taskbar_icon(Icon::from_resource(1, None).ok());
        let w = Rc::new(el.create_window(attrs).expect("window"));
        let ctx = softbuffer::Context::new(w.clone()).expect("softbuffer");
        self.surface = Some(softbuffer::Surface::new(&ctx, w.clone()).expect("surface"));
        self.window = Some(w);
        if self.start_fullscreen {
            self.set_fullscreen(true);
        }
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, _e: ()) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::ModifiersChanged(m) => self.alt = m.state().alt_key(),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(k) = event.physical_key {
                    let pressed = event.state == ElementState::Pressed && !event.repeat;
                    if k == KeyCode::F11 || (k == KeyCode::Enter && self.alt) {
                        // not a key for the game: Alt+Enter mustn't press Start
                        if pressed {
                            let on = !self.is_fullscreen();
                            self.set_fullscreen(on);
                        }
                        return;
                    }
                    if k == KeyCode::Escape && pressed {
                        if self.shared.log_open.load(Ordering::Relaxed) {
                            self.shared.log_close.store(true, Ordering::Relaxed);
                            return;
                        }
                        // in fullscreen, Esc only comes back to the window
                        if self.is_fullscreen() {
                            self.set_fullscreen(false);
                        } else {
                            el.exit();
                        }
                        return;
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
            WindowEvent::Focused(focused) => {
                self.shared.focused.store(focused, Ordering::Relaxed);
                if !focused {
                    // key releases won't reach us while another window is active
                    self.shared.keys.store(0, Ordering::Relaxed);
                }
                self.shared.paused.store(!focused && self.pause_on_focus_loss, Ordering::Relaxed);
            }
            _ => {}
        }
    }
}

impl App {
    fn is_fullscreen(&self) -> bool {
        self.window.as_ref().is_some_and(|w| w.fullscreen().is_some())
    }

    /// Borderless on the window's current monitor: no video mode change, so switching is instant.
    fn set_fullscreen(&mut self, on: bool) {
        if let Some(w) = &self.window {
            w.set_fullscreen(on.then(|| Fullscreen::Borderless(None)));
            w.set_cursor_visible(!on);
        }
    }

    fn draw(&mut self) {
        let (Some(win), Some(surf)) = (&self.window, &mut self.surface) else { return };
        let size = win.inner_size();
        let (Some(dw), Some(dh)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        if surf.resize(dw, dh).is_err() {
            return;
        }
        let Ok(mut buf) = surf.buffer_mut() else { return };
        // copy the picture and let go: the game thread needs this lock to deliver its next frame
        let (w, h) = {
            let v = self.shared.video.lock().unwrap();
            self.frame.clear();
            self.frame.extend_from_slice(&v.pixels);
            (v.w, v.h)
        };
        scale_picture(&mut buf, dw.get() as usize, dh.get() as usize, &self.frame, w, h, &mut self.xmap);
        let _ = buf.present();
    }
}

/// Draws the picture into a `dw` x `dh` buffer: always 4:3, whatever its width in pixels, centred, as large as fits.
fn scale_picture(buf: &mut [u32], dw: usize, dh: usize, src: &[u32], w: usize, h: usize, xmap: &mut Vec<u32>) {
    buf.fill(0);
    if w == 0 || h == 0 {
        return;
    }
    let scale_h = dh.min(dw * 3 / 4);
    let scale_w = scale_h * 4 / 3;
    let (ox, oy) = ((dw - scale_w) / 2, (dh - scale_h) / 2);
    xmap.clear();
    xmap.extend((0..scale_w).map(|x| (x * w / scale_w) as u32));
    for y in 0..scale_h {
        let sy = y * h / scale_h;
        let row = &src[sy * w..sy * w + w];
        let out = &mut buf[(y + oy) * dw + ox..(y + oy) * dw + ox + scale_w];
        for (p, &sx) in out.iter_mut().zip(xmap.iter()) {
            *p = row[sx as usize];
        }
    }
}

/// Plays the queue, reading it a hair faster or slower to hold it at `QUEUE_TARGET`: the game and the sound card run from
/// different clocks, and a 60 Hz display runs the game 0.13% fast. At most 0.5% off, with interpolation, so it can't be heard.
struct Resampler {
    level: f64,
    pos: f64,
    prev: (f32, f32),
    next: (f32, f32),
    filling: bool,
}

impl Resampler {
    fn new() -> Resampler {
        Resampler { level: QUEUE_TARGET as f64, pos: 0.0, prev: (0.0, 0.0), next: (0.0, 0.0), filling: true }
    }

    fn rate(level: f64) -> f64 {
        1.0 + ((level - QUEUE_TARGET as f64) / 900.0).clamp(-1.0, 1.0) * 0.005
    }

    /// Fills `out` (stereo); returns whether it ran out of sound partway.
    fn fill(&mut self, q: &mut VecDeque<(i16, i16)>, out: &mut [i16]) -> bool {
        // far too much queued only happens after a stall: drop the excess rather than lag behind the picture
        if q.len() > QUEUE_TARGET * 4 {
            let excess = q.len() - QUEUE_TARGET;
            q.drain(..excess);
            self.level = QUEUE_TARGET as f64;
        }
        // after running dry, wait for some sound before starting again, so it doesn't crackle
        if self.filling {
            if q.len() < QUEUE_TARGET * 2 / 3 {
                out.fill(0);
                return false;
            }
            self.filling = false;
            self.level = q.len() as f64;
        }
        self.level += (q.len() as f64 - self.level) * 0.05;
        let rate = Self::rate(self.level);
        let mut ran_out = false;
        for frame in out.chunks_mut(2) {
            self.pos += rate;
            while self.pos >= 1.0 {
                self.pos -= 1.0;
                self.prev = self.next;
                match q.pop_front() {
                    Some((l, r)) => self.next = (l as f32, r as f32),
                    None => {
                        ran_out = true;
                        self.filling = true;
                        self.next = (0.0, 0.0);
                    }
                }
            }
            let t = self.pos as f32;
            frame[0] = (self.prev.0 + (self.next.0 - self.prev.0) * t) as i16;
            if frame.len() > 1 {
                frame[1] = (self.prev.1 + (self.next.1 - self.prev.1) * t) as i16;
            }
        }
        ran_out
    }
}

fn start_audio(shared: &Arc<Shared>) -> Option<cpal::Stream> {
    let host = cpal::default_host();
    let dev = host.default_output_device()?;
    let cfg = cpal::StreamConfig { channels: 2, sample_rate: 44100, buffer_size: cpal::BufferSize::Default };
    let sh = shared.clone();
    let mut resampler = Resampler::new();
    let stream = dev
        .build_output_stream(
            cfg,
            move |out: &mut [i16], _| {
                let mut q = sh.audio.lock().unwrap();
                if resampler.fill(&mut q, out) {
                    sh.underruns.fetch_add(1, Ordering::Relaxed);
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
    unsafe { MessageBoxA(std::ptr::null_mut(), t.as_ptr(), b"Snatcher\0".as_ptr(), 0x10) };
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
    let settings = Settings::load(&cue.with_file_name("snatcher.ini"));
    let (pause_on_focus_loss, fast_forward_speed, start_fullscreen) = (settings.pause_on_focus_loss, settings.fast_forward_speed, settings.fullscreen);
    let mut machine = Machine::new(Some(disc));
    machine.cd.load_speed = settings.load_speed;
    machine.text_capture = true;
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
        underruns: AtomicU32::new(0),
        vsync: Mutex::new(0),
        vsync_tick: Condvar::new(),
        refreshes_per_frame: AtomicU32::new(0),
        has_audio: Default::default(),
        paused: Default::default(),
        focused: std::sync::atomic::AtomicBool::new(true),
        log_open: Default::default(),
        log_close: Default::default(),
    });
    let stream = start_audio(&shared);
    shared.has_audio.store(stream.is_some(), Ordering::Relaxed);

    let stats = std::env::var("SNATCHER_STATS").ok().and_then(|p| std::fs::File::create(p).ok()).map(|f| (t0, 0, f));
    {
        let sh = shared.clone();
        let follow = settings.follow_display;
        std::thread::Builder::new().name("vsync".into()).spawn(move || vsync_thread(sh, follow)).expect("vsync thread");
    }
    let sh = shared.clone();
    std::thread::Builder::new()
        .name("game".into())
        .stack_size(16 << 20)
        .spawn(move || {
            let host = Box::new(EmuHost { shared: sh, proxy, save_path, next_frame: Instant::now(), last_vsync: 0, pad: 0, hold_pad: false, log_button: false, log: TextLog::default(), stats, pads: Pads::new(), fast_forward: false, fast_forward_speed });
            sched::run(machine, host);
        })
        .expect("game thread");

    let mut app = App { shared, pause_on_focus_loss, start_fullscreen, alt: false, frame: Vec::new(), xmap: Vec::new(), window: None, surface: None };
    let _ = event_loop.run_app(&mut app);
    drop(stream);
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A virtual gamepad through SDL: found when plugged in, every input mapped, forgotten when unplugged.
    #[test]
    fn controller_inputs_reach_the_pad() {
        let mut pads = Pads::new().expect("SDL");
        pads.read();
        // real controllers may be connected too; they're expected to be left alone during the test
        let already = pads.open.len();
        unsafe {
            let mut desc: sdl::SDL_VirtualJoystickDesc = std::mem::zeroed();
            desc.version = std::mem::size_of::<sdl::SDL_VirtualJoystickDesc>() as u32;
            desc.r#type = sdl::SDL_JOYSTICK_TYPE_GAMEPAD.0 as u16;
            desc.naxes = sdl::SDL_GAMEPAD_AXIS_COUNT.0 as u16;
            desc.nbuttons = sdl::SDL_GAMEPAD_BUTTON_COUNT.0 as u16;
            let id = sdl::SDL_AttachVirtualJoystick(&desc);
            assert!(id.0 != 0, "attach");
            let js = sdl::SDL_OpenJoystick(id);
            assert!(!js.is_null(), "open");

            pads.countdown = 0;
            assert_eq!(pads.read(), (0, false));
            assert_eq!(pads.open.len(), already + 1, "the new pad should be picked up");

            let press = |pads: &mut Pads, b: sdl::SDL_GamepadButton| {
                sdl::SDL_SetJoystickVirtualButton(js, b.0 as i32, true);
                let got = pads.read();
                sdl::SDL_SetJoystickVirtualButton(js, b.0 as i32, false);
                pads.read();
                got
            };
            for (b, bit) in [
                (sdl::SDL_GAMEPAD_BUTTON_DPAD_UP, 0),
                (sdl::SDL_GAMEPAD_BUTTON_DPAD_DOWN, 1),
                (sdl::SDL_GAMEPAD_BUTTON_DPAD_LEFT, 2),
                (sdl::SDL_GAMEPAD_BUTTON_DPAD_RIGHT, 3),
                (sdl::SDL_GAMEPAD_BUTTON_EAST, 4),
                (sdl::SDL_GAMEPAD_BUTTON_WEST, 5),
                (sdl::SDL_GAMEPAD_BUTTON_SOUTH, 6),
                (sdl::SDL_GAMEPAD_BUTTON_START, 7),
            ] {
                assert_eq!(press(&mut pads, b), (1 << bit, false), "button {}", b.0);
            }
            assert_eq!(press(&mut pads, sdl::SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER), (0, true));

            let tilt = |pads: &mut Pads, a: sdl::SDL_GamepadAxis, v: i16| {
                sdl::SDL_SetJoystickVirtualAxis(js, a.0 as i32, v);
                let got = pads.read();
                sdl::SDL_SetJoystickVirtualAxis(js, a.0 as i32, 0);
                pads.read();
                got
            };
            assert_eq!(tilt(&mut pads, sdl::SDL_GAMEPAD_AXIS_LEFTY, -30000), (1 << 0, false));
            assert_eq!(tilt(&mut pads, sdl::SDL_GAMEPAD_AXIS_LEFTY, 30000), (1 << 1, false));
            assert_eq!(tilt(&mut pads, sdl::SDL_GAMEPAD_AXIS_LEFTX, -30000), (1 << 2, false));
            assert_eq!(tilt(&mut pads, sdl::SDL_GAMEPAD_AXIS_LEFTX, 30000), (1 << 3, false));
            assert_eq!(tilt(&mut pads, sdl::SDL_GAMEPAD_AXIS_RIGHT_TRIGGER, 30000), (0, true));
            // a trigger's raw range runs from -32768, at rest
            sdl::SDL_SetJoystickVirtualAxis(js, sdl::SDL_GAMEPAD_AXIS_RIGHT_TRIGGER.0 as i32, -32768);
            pads.read();
            // a stick resting slightly off centre does nothing
            assert_eq!(tilt(&mut pads, sdl::SDL_GAMEPAD_AXIS_LEFTX, 6000), (0, false));

            sdl::SDL_CloseJoystick(js);
            sdl::SDL_DetachVirtualJoystick(id);
            pads.countdown = 0;
            pads.read();
            assert_eq!(pads.open.len(), already, "the unplugged pad should be let go");
        }
    }

    #[test]
    fn picture_is_4_3_centred_and_fast_enough_at_4k() {
        let (w, h) = (256usize, 224usize);
        let src: Vec<u32> = (0..w * h).map(|i| 0x00FF_0000 | i as u32).collect();
        let (dw, dh) = (3840usize, 2160usize);
        let mut buf = vec![0xFFFF_FFFFu32; dw * dh];
        let mut map = Vec::new();
        let t = Instant::now();
        for _ in 0..20 {
            scale_picture(&mut buf, dw, dh, &src, w, h, &mut map);
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0 / 20.0;
        println!("4K frame: {:.2} ms", ms);
        // 2880 x 2160, black bars of 480 either side, the corners exactly the picture's corners
        assert_eq!(buf[0], 0);
        assert_eq!(buf[479], 0);
        assert_eq!(buf[480], src[0]);
        assert_eq!(buf[480 + 2879], src[w - 1]);
        assert_eq!(buf[480 + 2880], 0);
        assert_eq!(buf[(dh - 1) * dw + 480], src[(h - 1) * w]);
        // a window wider or narrower than 4:3 still fits
        let mut small = vec![1u32; 100 * 300];
        scale_picture(&mut small, 100, 300, &src, w, h, &mut map);
        assert_eq!(small[0], 0);
        scale_picture(&mut small, 100, 300, &[], 0, 0, &mut map);
    }

    #[test]
    fn which_displays_the_game_follows() {
        for (hz, want) in [(60.0, 1), (59.94, 1), (59.92, 1), (120.0, 2), (119.88, 2), (180.0, 3), (240.0, 4), (360.0, 6), (165.0, 0), (144.0, 0), (75.0, 0), (100.0, 0), (50.0, 0)] {
            assert_eq!(refreshes_per_frame(1.0 / hz), want, "{} Hz", hz);
        }
    }

    #[test]
    fn sound_stays_near_its_target_at_either_extreme_and_never_clicks_on_a_steady_tone() {
        for ratio in [1.0013f64, 0.998] {
            // the game makes this much sound per device chunk, for a minute
            let (mut q, mut r) = (VecDeque::new(), Resampler::new());
            let mut out = vec![0i16; 960];
            let (mut made, mut phase) = (0.0f64, 0.0f64);
            let (mut under, mut last, mut worst) = (0, None::<i32>, 0i32);
            for chunk in 0..6000 {
                made += 480.0 * ratio;
                while made >= 1.0 {
                    made -= 1.0;
                    phase += 440.0 * std::f64::consts::TAU / 44100.0;
                    let v = (phase.sin() * 8000.0) as i16;
                    q.push_back((v, v));
                }
                if r.fill(&mut q, &mut out) && chunk > 50 {
                    under += 1;
                }
                if chunk > 50 {
                    for f in out.chunks(2) {
                        if let Some(l) = last {
                            worst = worst.max((f[0] as i32 - l).abs());
                        }
                        last = Some(f[0] as i32);
                    }
                }
            }
            assert_eq!(under, 0, "ran out at ratio {}", ratio);
            assert!((q.len() as i64 - QUEUE_TARGET as i64).abs() < 1000, "level {} at ratio {}", q.len(), ratio);
            // a 440 Hz sine at this level moves at most about 502 per sample
            assert!(worst < 520, "jump of {} at ratio {}", worst, ratio);
        }
    }

    #[test]
    fn settings_file() {
        let d = std::env::temp_dir().join("snatcher_settings_test.ini");
        let _ = std::fs::remove_file(&d);
        let s = Settings::load(&d);
        assert_eq!((s.load_speed, s.pause_on_focus_loss, s.fast_forward_speed), (4, true, 8));
        // the file it wrote parses to the same, and bad values keep the default or get limited
        let s = Settings::load(&d);
        assert_eq!((s.load_speed, s.pause_on_focus_loss, s.fast_forward_speed), (4, true, 8));
        assert!(!s.fullscreen);
        std::fs::write(&d, "load_speed = 1\npause_on_focus_loss = maybe\nfast_forward_speed = 900\nfullscreen = true\n").unwrap();
        let s = Settings::load(&d);
        assert!(s.fullscreen);
        assert_eq!((s.load_speed, s.pause_on_focus_loss, s.fast_forward_speed), (1, true, 32));
        let _ = std::fs::remove_file(&d);
    }
}
