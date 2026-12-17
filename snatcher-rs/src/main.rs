//! Snatcher for Windows and Linux (and, through snatcher-android, Android). usage: snatcher [path to "Snatcher (USA).cue"]
//!
//! Keys: arrows = D-pad, Z = A, X = B, C = C, Enter = Start, hold Tab = fast-forward, L = dialogue log, F1 = settings,
//! Alt+Enter or F11 = fullscreen, Esc = leave fullscreen, or quit.
//! Controllers: buttons by position, left = A, right = B, bottom = C; Start; right trigger = fast-forward;
//! Left shoulder = dialogue log, Back = settings. All of this can be changed on the settings screen.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use sdl3_sys::everything as sdl;
use snatcher::disc::Disc;
use snatcher::hw::Machine;
use snatcher::picture;
use snatcher::sched::{self, Host};
use snatcher::settings::{ACTIONS, Action, Settings, TextSpeed};
use snatcher::settings_screen::{PadStyle, Press, SettingsScreen};
use snatcher::gl_present::GlPresenter;
use snatcher::menu_hints::MenuHints;
use snatcher::subtitles::{self, CdTranscript, Style, Tracker, TranscriptFile};
use snatcher::textlog::{self, TextLog};
use snatcher::title_menu::TitleMenu;
use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
#[cfg(windows)]
use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
use winit::window::{Fullscreen, Icon, Window, WindowId};

/// Sound kept queued ahead of the device: enough to ride out a frame's work, little enough to stay in step with the picture.
const QUEUE_TARGET: usize = 1800;
/// The console's frame time: 262 lines of 3420 master clocks at 53693175 Hz.
const FRAME_SECONDS: f64 = 262.0 * 3420.0 / 53_693_175.0;

const NAV_UP: u32 = 1;
const NAV_DOWN: u32 = 2;
const NAV_LEFT: u32 = 4;
const NAV_RIGHT: u32 = 8;
const NAV_CONFIRM: u32 = 16;
const NAV_BACK: u32 = 32;

#[derive(Default)]
struct Video {
    pixels: Vec<u32>,
    w: usize,
    h: usize,
    /// the scroll's in-between steps on the way to `pixels`, oldest first, and when they were handed over
    between: Vec<Vec<u32>>,
    at_refresh: u64,
    /// when the frame is due on screen: its start, plus how long frames have lately taken to make
    due: Option<Instant>,
    /// the frame before, kept on screen until this one is due: its pixels, size, steps and when it was due
    prev_pixels: Vec<u32>,
    prev_size: (usize, usize),
    prev_between: Vec<Vec<u32>>,
    prev_due: Option<Instant>,
    /// counts the frames handed over
    count: u64,
}

struct Shared {
    video: Mutex<Video>,
    /// bindable actions held on the keyboard, one bit per `Action`
    keys: AtomicU32,
    /// where the mouse is on the picture, x and y a byte each
    mouse_at: AtomicU32,
    /// bit 0 left button, bit 1 right
    mouse_buttons: AtomicU32,
    /// buttons pressed since the game last looked, so that a tap over between two frames still counts
    mouse_tapped: AtomicU32,
    /// keys the settings screen always answers to, whatever is bound: see `NAV_*`
    nav_keys: AtomicU32,
    settings: Mutex<Settings>,
    ini_path: PathBuf,
    /// the settings screen is waiting for a key: the window thread hands it over here
    capturing: std::sync::atomic::AtomicBool,
    captured_key: Mutex<Option<String>>,
    overlay_open: std::sync::atomic::AtomicBool,
    /// 1 = make fullscreen, 2 = back to a window
    fullscreen_want: AtomicU32,
    audio: Mutex<VecDeque<(i16, i16)>>,
    underruns: AtomicU32,
    /// refreshes of the display so far, counted by `vsync_thread`
    vsync: Mutex<u64>,
    vsync_tick: Condvar,
    /// show one game frame per this many refreshes; 0 = the display's rate doesn't fit, use the clock
    refreshes_per_frame: AtomicU32,
    /// the display's rate in millihertz, 0 when unknown: the desktop's, as `vsync_thread` counts it, and the window's
    /// screen's, when Windows says
    refresh_mhz: AtomicU32,
    screen_mhz: AtomicU32,
    /// the window can show in-between frames: it draws through OpenGL, which waits for each refresh, and the display
    /// is fast enough to gain from them
    smooth_ok: std::sync::atomic::AtomicBool,
    has_audio: std::sync::atomic::AtomicBool,
    paused: std::sync::atomic::AtomicBool,
    focused: std::sync::atomic::AtomicBool,
    /// the dialogue log is on screen; Esc belongs to it
    log_open: std::sync::atomic::AtomicBool,
    /// the mouse is aiming the blaster right now
    aiming: std::sync::atomic::AtomicBool,
    log_close: std::sync::atomic::AtomicBool,
}

/// What a controller is doing: one bit per entry of `PAD_BUTTONS`, and the left stick as pad directions.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct PadState {
    buttons: u32,
    stick: u32,
}

/// Button names as they are in snatcher.ini. The triggers are analogue, and count as buttons here.
const PAD_BUTTONS: [&str; 15] = ["South", "East", "West", "North", "Back", "Guide", "Start", "LeftStick", "RightStick", "LeftShoulder", "RightShoulder", "DpadUp", "DpadDown", "DpadLeft", "DpadRight"];
/// SDL's buttons, in the order of `PAD_BUTTONS`.
const SDL_BUTTONS: [sdl::SDL_GamepadButton; 15] = [sdl::SDL_GAMEPAD_BUTTON_SOUTH, sdl::SDL_GAMEPAD_BUTTON_EAST, sdl::SDL_GAMEPAD_BUTTON_WEST, sdl::SDL_GAMEPAD_BUTTON_NORTH, sdl::SDL_GAMEPAD_BUTTON_BACK, sdl::SDL_GAMEPAD_BUTTON_GUIDE, sdl::SDL_GAMEPAD_BUTTON_START, sdl::SDL_GAMEPAD_BUTTON_LEFT_STICK, sdl::SDL_GAMEPAD_BUTTON_RIGHT_STICK, sdl::SDL_GAMEPAD_BUTTON_LEFT_SHOULDER, sdl::SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER, sdl::SDL_GAMEPAD_BUTTON_DPAD_UP, sdl::SDL_GAMEPAD_BUTTON_DPAD_DOWN, sdl::SDL_GAMEPAD_BUTTON_DPAD_LEFT, sdl::SDL_GAMEPAD_BUTTON_DPAD_RIGHT];
const LEFT_TRIGGER: u32 = 1 << 15;
const RIGHT_TRIGGER: u32 = 1 << 16;

fn pad_button_bit(name: &str) -> u32 {
    match name {
        "LeftTrigger" => LEFT_TRIGGER,
        "RightTrigger" => RIGHT_TRIGGER,
        n => PAD_BUTTONS.iter().position(|&b| b == n).map(|i| 1 << i).unwrap_or(0),
    }
}

fn pad_button_name(bit_index: u32) -> &'static str {
    match 1u32 << bit_index {
        LEFT_TRIGGER => "LeftTrigger",
        RIGHT_TRIGGER => "RightTrigger",
        _ => PAD_BUTTONS[bit_index as usize],
    }
}

/// The action bits this controller state means under these bindings. The stick is always the D-pad.
fn pad_actions(st: PadState, s: &Settings) -> u32 {
    let mut a = st.stick;
    for act in ACTIONS {
        if st.buttons & pad_button_bit(&s.pads[act.index()]) != 0 {
            a |= act.bit();
        }
    }
    a
}

/// What the settings screen answers to, whatever is bound.
fn pad_nav(st: PadState) -> u32 {
    let b = |n: &str| st.buttons & pad_button_bit(n) != 0;
    let mut v = 0;
    if b("DpadUp") || st.stick & Action::Up.bit() != 0 {
        v |= NAV_UP;
    }
    if b("DpadDown") || st.stick & Action::Down.bit() != 0 {
        v |= NAV_DOWN;
    }
    if b("DpadLeft") || st.stick & Action::Left.bit() != 0 {
        v |= NAV_LEFT;
    }
    if b("DpadRight") || st.stick & Action::Right.bit() != 0 {
        v |= NAV_RIGHT;
    }
    if b("South") {
        v |= NAV_CONFIRM;
    }
    if b("East") {
        v |= NAV_BACK;
    }
    v
}

/// Controllers, through SDL: its own only subsystem here is the gamepad one, and only the game thread touches it.
struct Pads {
    open: Vec<*mut sdl::SDL_Gamepad>,
    countdown: u32,
    /// the one a button was last pressed on, whose names the settings show
    last_used: Option<*mut sdl::SDL_Gamepad>,
}

fn pad_style_of(t: sdl::SDL_GamepadType) -> PadStyle {
    match t {
        sdl::SDL_GAMEPAD_TYPE_XBOX360 => PadStyle::Xbox360,
        sdl::SDL_GAMEPAD_TYPE_XBOXONE | sdl::SDL_GAMEPAD_TYPE_STEAM => PadStyle::XboxOne,
        sdl::SDL_GAMEPAD_TYPE_PS3 => PadStyle::Ps3,
        sdl::SDL_GAMEPAD_TYPE_PS4 => PadStyle::Ps4,
        sdl::SDL_GAMEPAD_TYPE_PS5 => PadStyle::Ps5,
        sdl::SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_PRO
        | sdl::SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_LEFT
        | sdl::SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_RIGHT
        | sdl::SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_PAIR => PadStyle::Switch,
        sdl::SDL_GAMEPAD_TYPE_GAMECUBE => PadStyle::GameCube,
        _ => PadStyle::Generic,
    }
}

impl Pads {
    fn new() -> Option<Pads> {
        unsafe {
            // SDL normally ignores pads unless one of its windows has focus, and our window isn't one of its
            sdl::SDL_SetHint(sdl::SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, c"1".as_ptr());
            // on Android, pads come through the system's own input (SnatcherActivity.java). SDL's direct USB access
            // would ask the player's permission for each one; it stays off anyway, as the activity never starts
            // its Java side (HIDDeviceManager), but this says so
            #[cfg(target_os = "android")]
            sdl::SDL_SetHint(sdl::SDL_HINT_JOYSTICK_HIDAPI, c"0".as_ptr());
            if !sdl::SDL_Init(sdl::SDL_INIT_GAMEPAD) {
                return None;
            }
        }
        Some(Pads { open: Vec::new(), countdown: 0, last_used: None })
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

    /// Whose button names to show: the controller last used, or else the first connected.
    fn style(&self) -> PadStyle {
        let g = self.last_used.filter(|g| self.open.contains(g)).or(self.open.first().copied());
        // SAFETY: an open controller
        g.map_or(PadStyle::Generic, |g| pad_style_of(unsafe { sdl::SDL_GetGamepadType(g) }))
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

    /// A buzz on the controller in use, at these motor strengths; `ms` = 0 stops one early.
    fn rumble(&self, low: u16, high: u16, ms: u32) {
        let g = self.last_used.filter(|g| self.open.contains(g)).or(self.open.first().copied());
        if let Some(g) = g {
            // SAFETY: an open controller
            unsafe { sdl::SDL_RumbleGamepad(g, low, high, ms) };
        }
    }

    /// Every controller merged into one.
    fn read(&mut self) -> PadState {
        unsafe {
            sdl::SDL_PumpEvents();
            let mut ev = std::mem::zeroed();
            while sdl::SDL_PollEvent(&mut ev) {}
            if self.countdown == 0 {
                self.hot_plug();
                self.countdown = 60;
            }
            self.countdown -= 1;
            let mut st = PadState::default();
            for &g in &self.open {
                for (i, &b) in SDL_BUTTONS.iter().enumerate() {
                    if sdl::SDL_GetGamepadButton(g, b) {
                        st.buttons |= 1 << i;
                        self.last_used = Some(g);
                    }
                }
                // the left stick: down and right are positive
                const STICK: i16 = 16000;
                let x = sdl::SDL_GetGamepadAxis(g, sdl::SDL_GAMEPAD_AXIS_LEFTX);
                let y = sdl::SDL_GetGamepadAxis(g, sdl::SDL_GAMEPAD_AXIS_LEFTY);
                if y < -STICK {
                    st.stick |= Action::Up.bit();
                }
                if y > STICK {
                    st.stick |= Action::Down.bit();
                }
                if x < -STICK {
                    st.stick |= Action::Left.bit();
                }
                if x > STICK {
                    st.stick |= Action::Right.bit();
                }
                if sdl::SDL_GetGamepadAxis(g, sdl::SDL_GAMEPAD_AXIS_LEFT_TRIGGER) > STICK {
                    st.buttons |= LEFT_TRIGGER;
                }
                if sdl::SDL_GetGamepadAxis(g, sdl::SDL_GAMEPAD_AXIS_RIGHT_TRIGGER) > STICK {
                    st.buttons |= RIGHT_TRIGGER;
                }
            }
            st
        }
    }
}

/// Refreshes per game frame if the display's rate is close enough to a multiple of the game's that the game can
/// simply follow it; a 60 Hz display makes the game 0.13% fast, which nobody can see or hear. Otherwise 0.
fn refreshes_per_frame(refresh_seconds: f64) -> u32 {
    let n = (FRAME_SECONDS / refresh_seconds).round();
    if n >= 1.0 && (n * refresh_seconds / FRAME_SECONDS - 1.0).abs() < 0.005 { n as u32 } else { 0 }
}

/// The icon, from the PNG built into the game.
#[cfg(not(windows))]
fn built_in_icon() -> Option<Icon> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(&include_bytes!("../assets/snatcher_icon.png")[..])).read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
        png::ColorType::Rgb => buf[..info.buffer_size()].chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        _ => return None,
    };
    Icon::from_rgba(rgba, info.width, info.height).ok()
}

/// Elsewhere than Windows the game keeps its own pace by the clock, as it does on Windows when the display's rate
/// doesn't suit it.
#[cfg(not(windows))]
fn vsync_thread(shared: Arc<Shared>, _follow_display: bool) {
    shared.refreshes_per_frame.store(0, Ordering::Relaxed);
}

/// Counts the display's refreshes and measures its rate. Windows releases `DwmFlush` once per composed refresh.
#[cfg(windows)]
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
            shared.refresh_mhz.store(0, Ordering::Relaxed);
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
            shared.refresh_mhz.store((1000.0 / times[60]) as u32, Ordering::Relaxed);
            times.clear();
        }
    }
}

/// The display's refreshes per game frame: exactly so many when the game follows the display, else as measured,
/// from the window's own screen if known.
fn refreshes_per_game_frame(shared: &Shared) -> f64 {
    let n = shared.refreshes_per_frame.load(Ordering::Relaxed);
    if n > 0 {
        return n as f64;
    }
    let screen = shared.screen_mhz.load(Ordering::Relaxed);
    let mhz = if screen > 0 { screen } else { shared.refresh_mhz.load(Ordering::Relaxed) };
    let r = mhz as f64 / 1000.0 * FRAME_SECONDS;
    // a 120 Hz screen is 2.003 refreshes a frame: two, as far as showing steps goes
    if (r / r.round() - 1.0).abs() < 0.005 { r.round() } else { r }
}

/// What to draw now: whether it's the frame before, still, and which of that frame's steps (1 to its `k`, `k` being
/// the frame itself). The new frame has `k` steps and came `since` refreshes ago; `since_due` seconds ago it was due
/// (negative if it's early); the frame before had `k_prev` steps (0 if it can't be shown) and was due `since_prev_due`
/// seconds ago. When a frame lasts a whole number of refreshes, one step each from its hand-over. Otherwise (144 Hz)
/// refreshes don't line up with frames, so the step is the one for the time, the frame before staying until the new
/// one is due, to keep motion even.
fn step_to_show(k: usize, k_prev: usize, per_frame: f64, since: u64, since_due: f64, since_prev_due: f64) -> (bool, usize) {
    let step = |k: usize, part: f64| ((part.max(0.0) * k as f64) as usize + 1).min(k);
    if per_frame <= 1.0 || (k == 1 && k_prev <= 1) {
        // nothing to step through
        (false, k)
    } else if per_frame.fract() == 0.0 && (per_frame as usize == k || k == 1) {
        (false, step(k, since as f64 / per_frame))
    } else if since_due < 0.0 && k_prev > 0 {
        (true, step(k_prev, since_prev_due / FRAME_SECONDS))
    } else {
        (false, step(k, since_due / FRAME_SECONDS))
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
    /// held until every button is up: whatever closed a screen mustn't also reach the game
    hold_pad: bool,
    log_button: bool,
    settings_button: bool,
    pause_button: bool,
    /// the pause button was also the game's Start: pause once the game has seen it
    pause_after_start: bool,
    /// past the title and the intro: the game's state word at $7842 is 5
    in_play: bool,
    log: TextLog,
    settings: Settings,
    screen: Option<SettingsScreen>,
    /// the settings screen: what was held last time it looked, to see new presses
    nav_prev: u32,
    pad_prev: u32,
    nav_repeat: [Repeat; 4],
    title: TitleMenu,
    title_frame: Vec<u32>,
    /// this frame's in-between frames from the game, and then as shown, with subtitles and the rest
    between_raw: Vec<Vec<u32>>,
    between_ready: Vec<Vec<u32>>,
    /// about the longest a frame has lately taken to make, in seconds
    making: f64,
    fast_forward: bool,
    /// the game's count of the player's shots, as last seen
    shots: u16,
    /// and $78F8, likewise
    shake: u16,
    auto_save_no_slot: bool,
    auto_save_overwrites: bool,
    /// the mark of the last auto-save, once it's been looked at
    auto_mark_seen: Option<Option<u64>>,
    /// the Saved notice is up until then
    saved_until: Option<Instant>,
    /// a notice for a moment, as Saved is
    notice: Option<(String, Instant)>,
    /// a save being loaded, from LOAD in Metal Gear's menu; frames shown meanwhile
    quick: Option<snatcher::quick_load::QuickLoad>,
    quick_frames: u32,
    /// the slots LOAD offers, while they're up; LOAD chosen; each slot's save, if any, and where it was made; whether
    /// what chose LOAD has been let go; the buttons and the pointer last frame
    load_menu: Option<snatcher::load_menu::LoadMenu>,
    load_asked: bool,
    /// Metal Gear's line before the files is up: the files follow it, unless Esc ends it
    load_after_talk: bool,
    /// how many times LOAD's been chosen, to vary what Metal Gear says
    load_talks: usize,
    save_files: [(bool, Option<u16>); 4],
    load_armed: bool,
    load_prev: (u32, u32),
    load_pointer: (u8, u8),
    /// mouse buttons pressed since the frame before (`buttons_now`)
    taps: u32,
    /// the player's transcript for the voices, and which clip is playing
    subs: TranscriptFile,
    subs_cd: TranscriptFile<CdTranscript>,
    /// the CD audio track playing, and how far into it
    cd_pos: Option<(u8, f32)>,
    sub_tracker: Tracker,
    sub_check: u32,
    /// the line last put in the dialogue log, so each is put in once
    last_spoken: Option<(u8, u32, u64)>,
    /// command menu items with nothing new to say
    hints: MenuHints,
    /// where each save slot was made, for the Investigation File screen
    save_places: [Option<u16>; 4],
    /// the blaster is drawn: the picture mustn't move, or aiming with the mouse would be off
    blaster_out: bool,
    fast_forward_speed: u32,
    /// the pad states a click on a menu command became, fed to the game one a frame
    clicks: VecDeque<u16>,
    /// the mouse buttons as last seen, to see new presses
    mouse_prev: u32,
    /// the menu's cursor row ($9710), and whether the menu is the usual list of commands (`$79FE` below 2)
    menu_cursor: usize,
    menu_list: bool,
    /// the Investigation File screen is up, all the way open, and the slot its cursor is on
    save_screen: Option<usize>,
    /// a slot pointed at or clicked, for the cursor to be taken to
    save_target: Option<SaveTarget>,
    /// where the pointer was, to see it move
    pointer_seen: (u8, u8),
    /// the printer is waiting for a press at the end of a page (state 5, `$9740`)
    text_waiting: bool,
    /// the game's grid of keys, when it's up (the videophone's), and a key pointed at or clicked
    grid: Option<snatcher::menu_hints::Grid>,
    /// the script file in use, the last that's a place rather than a passing screen, and how many hints each has had shown
    script_file: Option<u16>,
    last_place: Option<u16>,
    hints_shown: std::collections::HashMap<u16, usize>,
    hints_button: bool,
    /// how many hints have been asked for, to vary how they're asked
    hints_asked: usize,
    /// the hint's lines still to show, while the game runs on beneath (so its sound and music go on) with no input; and
    /// whether what asked for it has been let go, and the mouse's buttons last frame
    hint_lines: std::collections::VecDeque<(&'static str, String)>,
    /// how many letters of the hint's line have printed, in sixths of a letter
    hint_printed: usize,
    /// the game's "press to go on" mark, to show when a hint's line has printed; and the frames it's been showing
    spinner: snatcher::hints::Spinner,
    spin_t: usize,
    hint_armed: bool,
    hint_mouse_prev: u32,
    /// a hint asked for in the game's menu, by whom; and whether Metal Gear is with Gillian here (the place's menu
    /// offers USE METAL GEAR), for the hints button
    hint_asked: Option<u8>,
    metal_gear_here: bool,
    cue: PathBuf,
    grid_target: Option<GridTarget>,
}

/// A key of the game's grid the cursor's being taken to, how far off it was, and whether to enter it there.
#[derive(Clone, Copy)]
struct GridTarget {
    cell: usize,
    gap: usize,
    enter: bool,
}

/// A slot of the Investigation File the cursor's being taken to, how far off it was, and whether to choose it there.
#[derive(Clone, Copy)]
struct SaveTarget {
    slot: usize,
    gap: usize,
    choose: bool,
}

/// Up/Down hold: one row at once, then repeating after a moment.
struct Repeat {
    held: u32,
}

/// A button going down: true once for each press, however long it's held. The log's button can close the log too, and
/// is then still down when the game carries on, which this doesn't count as a new press.
fn pressed(prev: &mut bool, down: bool) -> bool {
    let fresh = down && !*prev;
    *prev = down;
    fresh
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
    /// Reads the keyboard and controllers: the action bits held, and the controller's raw state.
    fn poll_input(&mut self) -> (u32, PadState) {
        // read even when not in focus, so nothing piles up, but a game in the background doesn't take input
        let mut st = self.pads.as_mut().map(Pads::read).unwrap_or_default();
        if !self.shared.focused.load(Ordering::Relaxed) {
            st = PadState::default();
        }
        (self.shared.keys.load(Ordering::Relaxed) | pad_actions(st, &self.settings), st)
    }

    /// One step of the settings screen, once a game frame. The game runs on behind it with no buttons reaching it, so
    /// that its music and voices carry on and changes to the volumes can be heard.
    fn settings_step(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) {
        let mut canvas = vec![0u32; textlog::VIEW_W * textlog::VIEW_H];
        let (actions, st) = self.poll_input();
        let settings_pressed = pressed(&mut self.settings_button, actions & Action::Settings.bit() != 0);
        let Some(mut screen) = self.screen.take() else { return };
        // read here rather than when it opened: a controller can be plugged in, or picked up, with it open
        screen.pad_style = self.pads.as_ref().map_or(PadStyle::Generic, Pads::style);
        screen.auto_save_no_slot = self.auto_save_no_slot;
        screen.auto_save_overwrites = self.auto_save_overwrites;
        screen.subtitles_missing = self.subs.transcript.is_none() && self.subs_cd.transcript.is_none();
        let nav = self.shared.nav_keys.load(Ordering::Relaxed) | pad_nav(st);
        let mut changed = false;
        let mut closed = false;
        if screen.capturing.is_some() {
            self.shared.capturing.store(true, Ordering::Relaxed);
            let key = self.shared.captured_key.lock().unwrap().take();
            let fresh = st.buttons & !self.pad_prev;
            if let Some(k) = key {
                if k == "Escape" {
                    screen.capturing = None;
                } else {
                    changed = screen.captured_key(&k, &mut self.settings);
                }
            } else if fresh != 0 {
                changed = screen.captured_pad(pad_button_name(fresh.trailing_zeros()), &mut self.settings);
            }
            if screen.capturing.is_none() {
                self.shared.capturing.store(false, Ordering::Relaxed);
                // what was just bound is still down: it mustn't count as a press on the screen
                self.nav_prev = u32::MAX;
            }
        } else {
            // the mouse: the cursor follows it when it moves, a click is Confirm (the right button, Left)
            let at = self.shared.mouse_at.load(Ordering::Relaxed);
            let at = ((at >> 8) as u8, at as u8);
            let buttons = if self.shared.focused.load(Ordering::Relaxed) { self.buttons_now() } else { 0 };
            let clicked = buttons & !self.mouse_prev;
            self.mouse_prev = buttons;
            if at != self.pointer_seen {
                self.pointer_seen = at;
                screen.point(&self.settings, at);
            }
            if clicked & 3 != 0 {
                let o = screen.click(&mut self.settings, at, clicked & 1 == 0);
                changed |= o.changed;
                closed |= o.closed;
            }
            let fresh = nav & !self.nav_prev;
            let mut presses = Vec::new();
            if settings_pressed {
                presses.push(Press::Back);
            }
            for (i, (bit, p)) in [(NAV_UP, Press::Up), (NAV_DOWN, Press::Down), (NAV_LEFT, Press::Left), (NAV_RIGHT, Press::Right)].into_iter().enumerate() {
                if self.nav_repeat[i].fire(nav & bit != 0 && (self.nav_prev != u32::MAX)) {
                    presses.push(p);
                }
            }
            if self.nav_prev != u32::MAX && fresh & NAV_CONFIRM != 0 {
                presses.push(Press::Confirm);
            }
            if self.nav_prev != u32::MAX && fresh & NAV_BACK != 0 {
                presses.push(Press::Back);
            }
            for p in presses {
                let o = screen.press(p, &mut self.settings);
                changed |= o.changed;
                closed |= o.closed;
            }
        }
        self.nav_prev = if self.nav_prev == u32::MAX && nav != 0 { u32::MAX } else { nav };
        self.pad_prev = st.buttons;
        if changed {
            let mut s = self.shared.settings.lock().unwrap();
            if s.fullscreen != self.settings.fullscreen {
                self.shared.fullscreen_want.store(if self.settings.fullscreen { 1 } else { 2 }, Ordering::Relaxed);
            }
            *s = self.settings.clone();
        }
        if closed {
            self.settings.save(&self.shared.ini_path);
            self.shared.overlay_open.store(false, Ordering::Relaxed);
            self.hold_pad = true;
            self.next_frame = Instant::now();
            self.show_game(pixels, w, h, stride);
            return;
        }
        // the picture behind is laid out as in play: the title menu's extra line, and the picture raised for subtitles
        let frame = self.picture(pixels, w, h, stride, false);
        if let Some(font) = &self.log.font {
            screen.draw(&mut canvas, &frame, w, h, w, &self.settings, font);
            self.show(&canvas, textlog::VIEW_W, textlog::VIEW_H, textlog::VIEW_W);
        }
        self.title_frame = frame;
        self.screen = Some(screen);
    }

    /// A click on a command in the game's menu, a line of the title menu or a slot of the Investigation File moves the
    /// cursor to it and chooses it, and the other button backs out of a submenu: they become the pad presses a player
    /// would make, one state a frame, in place of the pad's.
    fn menu_clicks(&mut self) -> Option<u16> {
        let buttons = if self.shared.focused.load(Ordering::Relaxed) { self.buttons_now() } else { 0 };
        let fresh = buttons & !self.mouse_prev;
        self.mouse_prev = buttons;
        let at = self.shared.mouse_at.load(Ordering::Relaxed);
        let at = ((at >> 8) as u8, at as u8);
        // the mouse moved: the cursor goes where it points, as the buttons would take it
        let moved = at != self.pointer_seen;
        // a slot pointed at or clicked: the cursor a step at a time towards it while each step brings it closer (when
        // loading it skips the empty slots), then, for a click, chosen once it's there
        if self.clicks.is_empty() {
            if let (Some(t), Some(now)) = (self.save_target.take(), self.save_screen) {
                let gap = now.abs_diff(t.slot);
                if gap == 0 {
                    if t.choose {
                        self.clicks.extend(snatcher::save_screen::choose_presses());
                    }
                } else if gap < t.gap {
                    self.clicks.extend(snatcher::save_screen::step_presses(now, t.slot));
                    self.save_target = Some(SaveTarget { gap, ..t });
                }
            }
        }
        // likewise a key of the grid: the cursor a step at a time while it gets closer, then the key entered for a click
        if self.clicks.is_empty() {
            if let (Some(t), Some(g)) = (self.grid_target.take(), &self.grid) {
                let gap = g.distance(t.cell);
                if gap == 0 {
                    if t.enter {
                        self.clicks.extend(snatcher::menu_hints::grid_enter_presses());
                    }
                } else if gap < t.gap {
                    self.clicks.extend(g.step_presses(t.cell));
                    self.grid_target = Some(GridTarget { gap, ..t });
                }
            }
        }
        if let Some(g) = &self.grid {
            if self.clicks.is_empty() && fresh & 2 != 0 {
                // the other button takes the last key back, as B does
                self.grid_target = None;
                self.clicks.extend(snatcher::menu_hints::grid_back_presses());
            } else if self.clicks.is_empty() && (fresh & 1 != 0 || moved) {
                if let Some(cell) = g.key_at(at) {
                    self.grid_target = Some(GridTarget { cell, gap: usize::MAX, enter: fresh & 1 != 0 });
                }
            }
        } else if self.save_screen.is_some() {
            if self.clicks.is_empty() && fresh & 2 != 0 {
                // the other button leaves the screen, as B does
                self.save_target = None;
                self.clicks.extend(snatcher::save_screen::back_presses());
            } else if self.clicks.is_empty() && (fresh & 1 != 0 || moved) {
                if let Some(slot) = snatcher::save_screen::hovered_slot(at) {
                    self.save_target = Some(SaveTarget { slot, gap: usize::MAX, choose: fresh & 1 != 0 });
                }
            }
        } else if self.clicks.is_empty() && self.title.active {
            if fresh & 1 != 0 {
                if let Some(p) = self.title.click_presses(at) {
                    self.clicks.extend(p);
                }
            } else if moved {
                if let Some(line) = self.title.hovered_line(at) {
                    self.clicks.extend(self.title.move_presses(line));
                }
            }
        } else if self.clicks.is_empty() && fresh & 1 != 0 && self.in_play && self.text_waiting {
            // the text waiting for a press at the end of a page: a click is that press
            self.clicks.extend(snatcher::menu_hints::advance_presses());
        } else if self.clicks.is_empty() && self.in_play && self.menu_list && self.hints.menu_open() {
            if let Some(font) = &self.log.font {
                let rows = self.hints.rows(font);
                if fresh & 1 != 0 {
                    if let Some(p) = snatcher::menu_hints::click_presses(&rows, self.menu_cursor, at) {
                        self.clicks.extend(p);
                    }
                } else if fresh & 2 != 0 {
                    self.clicks.extend(snatcher::menu_hints::back_presses());
                } else if moved {
                    if let Some(row) = snatcher::menu_hints::hovered_row(&rows, at) {
                        self.clicks.extend(snatcher::menu_hints::move_presses(self.menu_cursor, row));
                    }
                }
            }
        }
        // only once the cursor has caught up does a move count as seen
        if self.clicks.is_empty() {
            self.pointer_seen = at;
        }
        self.clicks.pop_front()
    }

    /// The light gun's whereabouts and buttons, and whether the game is to use it. It stays plugged in either way, so the
    /// setting can change mid-game: the game looks for one only at certain moments.
    fn update_gun(&self, m: &mut Machine, on: bool) {
        // the game's device setting, and no calibration: the mouse knows just where it is
        m.prg_ram[0x78B8] = 0;
        m.prg_ram[0x78B9] = on as u8;
        if on {
            m.prg_ram[0x7988] = 0;
            m.prg_ram[0x7989] = 0;
        }
        let at = self.shared.mouse_at.load(Ordering::Relaxed);
        let in_menu = self.screen.is_some() || self.shared.log_open.load(Ordering::Relaxed);
        let buttons = if in_menu { 0 } else { self.buttons_now() };
        // the buttons bound to shooting and to the blaster work too, aimed with the mouse
        let pad = self.pad as u32;
        m.gun = Some(snatcher::hw::LightGun {
            x: (at >> 8) as u8,
            y: at as u8,
            trigger: buttons & 1 != 0 || pad & Action::Select.bit() != 0,
            second: buttons & 2 != 0 || pad & Action::Blaster.bit() != 0,
        });
    }

    /// Stops the game for as long as the window's lost focus, if that's what's wanted.
    fn wait_while_paused(&mut self) {
        if self.shared.paused.load(Ordering::Relaxed) {
            // SDL only ends a buzz while it's being polled
            if let Some(p) = &self.pads {
                p.rumble(0, 0, 0);
            }
            while self.shared.paused.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
            }
            self.next_frame = Instant::now();
        }
    }

    /// A frame of LOAD's slots, over the game as it runs on: Up and Down, or the pointer, move the cursor; Select or
    /// Start, or a click, loads; Cancel, the other button or Esc backs out. Nothing reaches the game until what chose
    /// LOAD has been let go.
    fn load_step(&mut self, actions: u32, pixels: &[u32], w: usize, h: usize, stride: usize) {
        use snatcher::load_menu::Outcome;
        let buttons = if self.shared.focused.load(Ordering::Relaxed) { self.buttons_now() } else { 0 };
        let at = self.shared.mouse_at.load(Ordering::Relaxed);
        let at = ((at >> 8) as u8, at as u8);
        let (fresh, clicked) = (actions & !self.load_prev.0, buttons & !self.load_prev.1);
        self.load_prev = (actions, buttons);
        let Some(menu) = self.load_menu.as_mut() else { return };
        let mut outcome = Outcome::Stay;
        if self.shared.log_close.swap(false, Ordering::Relaxed) {
            outcome = Outcome::Back;
        } else if !self.load_armed {
            self.load_armed = actions & 0xFF == 0 && buttons == 0;
            self.load_pointer = at;
        } else {
            if fresh & Action::Up.bit() != 0 {
                menu.step(false);
            }
            if fresh & Action::Down.bit() != 0 {
                menu.step(true);
            }
            if at != self.load_pointer {
                self.load_pointer = at;
                if let Some(i) = menu.row_at(at) {
                    menu.cursor = i;
                }
            }
            if fresh & (Action::Select.bit() | Action::Start.bit()) != 0 {
                outcome = menu.choose();
            } else if clicked & 1 != 0 {
                if let Some(i) = menu.row_at(at) {
                    menu.cursor = i;
                    outcome = menu.choose();
                }
            } else if fresh & Action::Cancel.bit() != 0 || clicked & 2 != 0 {
                outcome = Outcome::Back;
            }
        }
        match outcome {
            Outcome::Stay => {
                let shown = self.load_menu.take();
                if let (Some(font), Some(list)) = (self.log.font.clone(), &shown) {
                    let mut frame = self.picture(pixels, w, h, stride, false);
                    list.draw(&mut frame, w, h, &font);
                    self.show(&frame, w, h, w);
                    self.title_frame = frame;
                }
                self.load_menu = shown;
            }
            Outcome::Back => {
                self.load_menu = None;
                self.shared.log_open.store(false, Ordering::Relaxed);
                self.hold_pad = true;
                self.mouse_prev = buttons;
                self.show_game(pixels, w, h, stride);
            }
            Outcome::Load(slot) => {
                self.load_menu = None;
                self.shared.log_open.store(false, Ordering::Relaxed);
                self.quick = Some(snatcher::quick_load::QuickLoad::new(slot));
                self.quick_frames = 0;
                self.shared.audio.lock().unwrap().clear();
            }
        }
    }

    /// A frame of a quick load: the next press towards the save, nothing of the player's, and Loading on the screen.
    fn quick_step(&mut self, w: usize, h: usize) {
        use snatcher::quick_load::{Seen, Step};
        let Some(q) = self.quick.as_mut() else { return };
        let slot = q.slot;
        let seen = Seen { title: &self.title, file_cursor: self.save_screen, in_play: self.in_play, idle: self.clicks.is_empty() };
        let end = match q.step(&seen) {
            Step::Press(p) => {
                self.clicks.extend(p);
                None
            }
            Step::Wait => None,
            Step::Done => Some(format!("Loaded slot {}", slot + 1)),
            Step::Failed => Some(format!("Couldn't load slot {}", slot + 1)),
        };
        let p = self.clicks.pop_front().unwrap_or(0);
        self.pad = self.title.filter(p).0;
        self.fast_forward = false;
        if let Some(text) = end {
            self.quick = None;
            self.clicks.clear();
            self.hold_pad = true;
            self.mouse_prev = self.buttons_now();
            self.notice = Some((text, Instant::now() + Duration::from_secs(2)));
            self.next_frame = Instant::now();
            return;
        }
        // now and then, not every one of its very quick frames
        if self.quick_frames % 8 == 0 {
            if let Some(font) = self.log.font.clone() {
                let mut frame = vec![0u32; w * h];
                textlog::draw_notice(&mut frame, w, h, &font, &format!("Loading slot {}", slot + 1));
                self.show(&frame, w, h, w);
            }
        }
        self.quick_frames += 1;
    }

    /// The mouse's buttons (or a finger's) as the game sees them this frame: those held, and any pressed and let go
    /// since the last.
    fn buttons_now(&self) -> u32 {
        self.shared.mouse_buttons.load(Ordering::Relaxed) | self.taps
    }

    fn open_settings(&mut self) {
        self.settings = self.shared.settings.lock().unwrap().clone();
        self.screen = Some(SettingsScreen::new());
        self.shared.overlay_open.store(true, Ordering::Relaxed);
        self.nav_prev = u32::MAX;
    }

    /// The next hint for where the player is (see `hints`), as the game would put a line: Metal Gear saying it, or Gillian
    /// thinking it. The game waits until a button or a click.
    fn give_hint(&mut self, who: u8, pixels: &[u32], w: usize, h: usize, stride: usize) {
        let Some(font) = self.log.font.clone() else { return };
        // read each time, so that edits show
        let path = self.cue.parent().unwrap_or(std::path::Path::new(".")).join(snatcher::hints::FILE);
        let hints = std::fs::read_to_string(&path).map(|t| snatcher::hints::Hints::parse(&t)).unwrap_or_default();
        let file = self.script_file.filter(|&f| hints.for_file(f).is_some()).or(self.last_place);
        // the next one each time, round again once they've all been given
        let hint = file.and_then(|f| {
            let steps = hints.for_file(f)?;
            let given = self.hints_shown.entry(f).or_insert(0);
            let s = steps[*given % steps.len()].clone();
            *given += 1;
            Some(s)
        });
        self.hints_asked += 1;
        let _ = font;
        self.hint_lines = snatcher::hints::conversation(who, self.hints_asked - 1, hint.as_ref()).into();
        self.hint_armed = false;
        self.hint_printed = 0;
        self.hint_mouse_prev = u32::MAX;
        self.shared.log_close.store(false, Ordering::Relaxed);
        self.shared.log_open.store(true, Ordering::Relaxed);
        let _ = (pixels, w, h, stride);
    }

    /// A frame of the hint being shown: its line over the game's picture, and on to the next line once whatever asked for
    /// it has been let go and then a button or a click comes (Esc ends it). The game runs on beneath with no input.
    fn hint_step(&mut self, actions: u32, pixels: &[u32], w: usize, h: usize, stride: usize) {
        let buttons = if self.shared.focused.load(Ordering::Relaxed) { self.buttons_now() } else { 0 };
        let clicked = if self.hint_mouse_prev == u32::MAX { 0 } else { buttons & !self.hint_mouse_prev };
        self.hint_mouse_prev = buttons;
        if self.shared.log_close.swap(false, Ordering::Relaxed) {
            self.hint_lines.clear();
            self.load_after_talk = false;
        } else {
            let down = actions & 0xFF != 0 || actions & Action::Hints.bit() != 0 || buttons != 0;
            let length = self.hint_lines.front().map_or(0, |l| l.1.len() * 6);
            if self.hint_armed && (down || clicked != 0) {
                // as the game's own lines: a press while it prints shows it all, then the next
                if self.hint_printed < length {
                    self.hint_printed = length;
                } else {
                    self.hint_lines.pop_front();
                    self.hint_printed = 0;
                    self.spin_t = 0;
                }
                self.hint_armed = false;
            } else {
                self.hint_armed |= !down;
                // the game's pace: a letter a frame, half that slow, a few at a time fast
                self.hint_printed += match self.shared.settings.lock().unwrap().text_speed {
                    TextSpeed::Slow => 3,
                    TextSpeed::Normal => 6,
                    TextSpeed::Fast => 24,
                };
            }
        }
        match (self.hint_lines.front().cloned(), self.log.font.clone()) {
            (Some((name, words)), Some(font)) => {
                let mut frame = self.picture(pixels, w, h, stride, false);
                snatcher::hints::draw_line(&mut frame, w, h, &font, name, &words, self.hint_printed / 6);
                if self.hint_printed >= words.len() * 6 {
                    self.spinner.draw(&mut frame, w, h, self.spin_t);
                    self.spin_t += 1;
                }
                self.show(&frame, w, h, w);
                self.title_frame = frame;
            }
            _ if std::mem::take(&mut self.load_after_talk) => {
                // straight on to the files, which wait for this press to be let go
                self.hint_lines.clear();
                self.load_menu = Some(snatcher::load_menu::LoadMenu::new(self.save_files));
                self.load_armed = false;
            }
            _ => {
                self.hint_lines.clear();
                self.shared.log_open.store(false, Ordering::Relaxed);
                self.show_game(pixels, w, h, stride);
                self.hold_pad = true;
                self.mouse_prev = buttons;
            }
        }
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
        let picture = self.picture(pixels, w, h, stride, false);
        loop {
            let (actions, _) = self.poll_input();
            let pad = actions & 0xFF;
            if self.shared.log_close.swap(false, Ordering::Relaxed) {
                break;
            }
            let close = pad & (Action::Cancel.bit() | Action::Start.bit()) != 0 || actions & Action::Log.bit() != 0;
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
                self.log.draw(&mut canvas, &picture, w, h, w, scroll);
                self.show(&canvas, textlog::VIEW_W, textlog::VIEW_H, textlog::VIEW_W);
                last_drawn = scroll;
            }
            // nothing else wakes the window while the game's stopped, and an idle pointer is its to hide
            let _ = self.proxy.send_event(());
            std::thread::sleep(Duration::from_millis(16));
        }
        self.shared.log_open.store(false, Ordering::Relaxed);
        self.show_game(pixels, w, h, stride);
        self.hold_pad = true;
        self.next_frame = Instant::now();
    }

    /// The game stopped where it stands until the pause button again, or Esc. The sound runs out, and carries on after.
    fn pause_screen(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) {
        if let Some(p) = &self.pads {
            p.rumble(0, 0, 0);
        }
        // Esc comes through the same door as for the log: it closes this rather than the game
        self.shared.log_close.store(false, Ordering::Relaxed);
        self.shared.log_open.store(true, Ordering::Relaxed);
        let mut frame = self.picture(pixels, w, h, stride, true);
        if let Some(font) = &self.log.font {
            textlog::draw_paused(&mut frame, w, h, font);
        }
        self.show(&frame, w, h, w);
        loop {
            let (actions, _) = self.poll_input();
            if pressed(&mut self.pause_button, actions & Action::Pause.bit() != 0) || self.shared.log_close.swap(false, Ordering::Relaxed) {
                break;
            }
            let _ = self.proxy.send_event(());
            std::thread::sleep(Duration::from_millis(16));
        }
        self.shared.log_open.store(false, Ordering::Relaxed);
        self.show_game(pixels, w, h, stride);
        self.hold_pad = true;
        self.next_frame = Instant::now();
    }

    /// The game's picture as the player sees it: the title menu's extra line when it's there, and with subtitles on the
    /// picture and portraits raised, the same behind the settings, the log and the pause as in play. With `subtitle`, the
    /// line being spoken as well.
    fn picture(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize, subtitle: bool) -> Vec<u32> {
        // with subtitles on, the portraits always sit a little higher, so they don't jump with each line
        let (subs_on, style, hints_on) = {
            let s = self.shared.settings.lock().unwrap();
            let style = Style { scale: if s.large_subtitles { 2 } else { 1 }, boxed: s.subtitle_box };
            ((self.subs.transcript.is_some() || self.subs_cd.transcript.is_some()) && s.subtitles, style, s.dim_used_commands)
        };
        let mut frame = std::mem::take(&mut self.title_frame);
        frame.clear();
        for y in 0..h {
            frame.extend_from_slice(&pixels[y * stride..y * stride + w]);
        }
        if let Some(font) = &self.log.font {
            snatcher::save_screen::draw(&mut frame, w, h, font, &self.save_places);
        }
        if self.title.active {
            self.title.draw(&mut frame, w, h);
            return frame;
        }
        if let (true, Some(font)) = (hints_on, &self.log.font) {
            self.hints.draw(&mut frame, w, h, font);
        }
        if !subs_on {
            return frame;
        }
        if !self.blaster_out {
            subtitles::raise_picture(&mut frame, w, h);
        }
        subtitles::lift_portraits(&mut frame, w, h);
        if !subtitle {
            return frame;
        }
        // a voice clip's line, else the CD track's (true: no text of the game's to keep clear of)
        // a voice clip's line, else the CD track's (the CD's: no text of the game's to keep clear of)
        let clip = self.subs.transcript.as_ref().and_then(|t| self.sub_tracker.current(t)).map(|l| (l, false));
        let cd = match (&self.subs_cd.transcript, self.cd_pos) {
            (Some(t), Some((track, pos))) => t.at(track, pos).map(|l| (l, true)),
            _ => None,
        };
        if let (Some((line, anywhere)), Some(font)) = (clip.or(cd), &self.log.font) {
            if anywhere {
                subtitles::draw_anywhere(&mut frame, w, h, font, &line, &style);
            } else {
                subtitles::draw(&mut frame, w, h, font, &line, &style);
            }
        }
        frame
    }

    /// The picture, with the title menu's extra line, the subtitles and the Saved notice when they're there.
    fn show_game(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) {
        let raw = std::mem::take(&mut self.between_raw);
        self.between_ready = raw.iter().map(|f| self.game_picture(f, w, h, 320)).collect();
        self.between_raw = raw;
        let frame = self.game_picture(pixels, w, h, stride);
        self.show(&frame, w, h, w);
        self.title_frame = frame;
    }

    fn game_picture(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) -> Vec<u32> {
        let saved = self.saved_until.is_some_and(|t| Instant::now() < t);
        let mut frame = self.picture(pixels, w, h, stride, true);
        if let (true, Some(font)) = (saved, &self.log.font) {
            textlog::draw_saved(&mut frame, w, h, font);
        } else if let (Some((text, until)), Some(font)) = (&self.notice, &self.log.font) {
            if Instant::now() < *until {
                textlog::draw_notice(&mut frame, w, h, font, text);
            }
        }
        frame
    }

    fn show(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) {
        {
            let mut v = self.shared.video.lock().unwrap();
            let v = &mut *v;
            std::mem::swap(&mut v.pixels, &mut v.prev_pixels);
            std::mem::swap(&mut v.between, &mut v.prev_between);
            (v.prev_size, v.prev_due) = ((v.w, v.h), v.due);
            v.w = w;
            v.h = h;
            // only a game frame shown by `show_game` has these
            v.between = std::mem::take(&mut self.between_ready);
            v.at_refresh = *self.shared.vsync.lock().unwrap();
            // `next_frame` is when this one started; it's due once the slowest of late would have been made, so frames
            // are due evenly however long each took (the longest forgotten at 0.6 ms a second, slowly enough not to jolt)
            // (half a frame or more isn't making but a start that's out of date, after a pause, a menu or a stall)
            let took = Instant::now().saturating_duration_since(self.next_frame).as_secs_f64();
            self.making = if took < FRAME_SECONDS / 2.0 { took.max(self.making - 0.00001) } else { self.making };
            v.due = Some(self.next_frame + Duration::from_secs_f64(self.making));
            v.count += 1;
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
        self.save_screen = if snatcher::save_screen::is_the_screen(pixels, stride, h) { snatcher::save_screen::cursor(pixels, stride) } else { None };
        if self.screen.is_some() {
            self.settings_step(pixels, w, h, stride);
            self.pad = 0;
            self.fast_forward = false;
            if self.screen.is_some() {
                self.wait_while_paused();
                return;
            }
        }
        let (actions, _) = self.poll_input();
        if self.quick.is_some() {
            self.quick_step(w, h);
            return;
        }
        // LOAD: Metal Gear says what it means first, then the files
        if std::mem::take(&mut self.load_asked) {
            self.hint_lines = [("Metal Gear", snatcher::load_menu::metal_gear_says(self.load_talks).to_string())].into();
            self.load_talks += 1;
            self.hint_armed = false;
            self.hint_printed = 0;
            self.spin_t = 0;
            self.hint_mouse_prev = u32::MAX;
            self.load_after_talk = true;
            self.shared.log_close.store(false, Ordering::Relaxed);
            self.shared.log_open.store(true, Ordering::Relaxed);
        }
        if self.load_menu.is_some() {
            self.load_step(actions, pixels, w, h, stride);
            self.pad = 0;
            self.fast_forward = false;
            self.wait_while_paused();
            return;
        }
        self.spinner.learn(pixels, stride, h, self.text_waiting && self.hint_lines.is_empty());
        // a hint being shown: the game goes on beneath it, sound and all, with no input until it's done
        if !self.hint_lines.is_empty() {
            self.hint_step(actions, pixels, w, h, stride);
            self.pad = 0;
            self.fast_forward = false;
            self.wait_while_paused();
            return;
        }
        self.show_game(pixels, w, h, stride);
        if pressed(&mut self.log_button, actions & Action::Log.bit() != 0) {
            self.log_viewer(pixels, w, h, stride);
        }
        let who = if self.metal_gear_here { snatcher::hints::METAL_GEAR } else { snatcher::hints::GILLIAN };
        if pressed(&mut self.hints_button, actions & Action::Hints.bit() != 0) && self.in_play {
            self.hint_asked = Some(who);
        }
        if let Some(who) = self.hint_asked.take() {
            self.give_hint(who, pixels, w, h, stride);
            self.hint_step(actions, pixels, w, h, stride);
            self.pad = 0;
            self.wait_while_paused();
            return;
        }
        // only once the game is under way: at start-up and on the title, the settings are the title menu's SETTINGS line
        if pressed(&mut self.settings_button, actions & Action::Settings.bit() != 0) && self.in_play && !self.title.active {
            self.open_settings();
        }
        // The button can be the game's Start as well. In the title and the intro it's only that, as it is there that the game
        // needs it most. In play it's a pause, and the game sees the press first: a script can be waiting for Start ($105FE).
        if self.pause_after_start {
            self.pause_after_start = false;
            self.pause_screen(pixels, w, h, stride);
        } else if pressed(&mut self.pause_button, actions & Action::Pause.bit() != 0) {
            if actions & Action::Start.bit() == 0 {
                self.pause_screen(pixels, w, h, stride);
            } else if self.in_play {
                self.pause_after_start = true;
            }
        }
        let fast = actions & Action::FastForward.bit() != 0;
        if self.fast_forward != fast {
            self.next_frame = Instant::now();
        }
        self.fast_forward = fast;
        let pad = (actions & 0xFF) as u16;
        self.hold_pad &= pad != 0;
        let pad = if self.hold_pad { 0 } else { pad };
        let pad = self.menu_clicks().unwrap_or(pad);
        let (pad, open) = self.title.filter(pad);
        self.pad = pad;
        if open {
            self.open_settings();
        }
        self.wait_while_paused();
    }

    fn audio(&mut self, samples: &[(i16, i16)]) {
        if self.quick.is_some() {
            return;
        }
        if !self.fast_forward && self.shared.has_audio.load(Ordering::Relaxed) {
            self.shared.audio.lock().unwrap().extend(samples.iter().copied());
        }
        self.wait_for_next_frame();
    }

    fn pad(&mut self) -> u16 {
        self.pad
    }

    fn wants_between(&self) -> u32 {
        let rate = self.shared.settings.lock().unwrap().frame_rate;
        if self.fast_forward || !self.shared.smooth_ok.load(Ordering::Relaxed) || rate == 60 {
            return 0;
        }
        // steps of a frame: one a refresh when a frame is a whole number of them, or fewer if the chosen rate is below
        // the display's; else (144 Hz: 2.4) twice as many as refreshes, for the window to pick the nearest by time
        let per_frame = refreshes_per_game_frame(&self.shared);
        let steps = if per_frame.fract() == 0.0 { per_frame as u32 } else { (2.0 * per_frame.ceil()).min(12.0) as u32 };
        if rate == 0 { steps } else { steps.min(rate / 60) }
    }

    fn between(&mut self, frames: &[Vec<u32>]) {
        self.between_raw.clear();
        self.between_raw.extend_from_slice(frames);
    }

    fn inspect(&mut self, m: &mut Machine) {
        // presses since last frame count as held for this one
        self.taps = self.shared.mouse_tapped.swap(0, Ordering::Relaxed);
        // LOAD in Metal Gear's menu while there's something to load
        let places = snatcher::save_screen::places(&m.brm);
        self.save_files = std::array::from_fn(|i| (m.brm.files.iter().any(|f| f.name == *format!("SNATCHER_0{}", i + 1).as_bytes()), places[i]));
        m.load_menu = self.save_files.iter().any(|s| s.0);
        if let Some(q) = self.quick.as_mut().filter(|q| q.wants_reset()) {
            q.reset_done();
            self.clicks.clear();
            self.save_target = None;
            self.grid_target = None;
            self.hint_lines.clear();
            self.hint_asked = None;
            self.shared.log_open.store(false, Ordering::Relaxed);
            // started again from the beginning: this call doesn't come back
            if let Some(f) = m.bios_reset {
                f(m);
            }
        }
        if self.log.font.is_none() {
            self.log.font = Some(textlog::Font::from_machine(m));
        }
        self.hints.observe(&m.prg_ram);
        self.menu_cursor = m.prg_ram[0x9710] as usize;
        self.text_waiting = m.prg_ram[0x9740] == 5;
        self.grid = snatcher::menu_hints::Grid::read(&m.prg_ram);
        let file = snatcher::hints::script_file(&m.prg_ram);
        if file != self.script_file {
            self.metal_gear_here = true;
        }
        self.script_file = file;
        // HINT and THINK in the menus, once there are hints to give
        m.hint_menus = self.cue.parent().is_some_and(|d| d.join(snatcher::hints::FILE).exists());
        match m.hint_request.take() {
            Some(snatcher::game::sub_d::HINT_LOAD) => self.load_asked = true,
            Some(who) => self.hint_asked = Some(who),
            None => {}
        }
        let n = m.prg_ram[0x9853] as usize;
        if m.prg_ram[0x7A25] == 0 && m.prg_ram[0x9893] == 0 && (1..8).contains(&n) {
            self.metal_gear_here = (0..n).any(|i| {
                let off = u16::from_be_bytes([m.prg_ram[0x9854 + 2 * i], m.prg_ram[0x9855 + 2 * i]]) as i16 as isize;
                m.prg_ram.get((0x1E000 + off) as usize..(0x1E000 + off) as usize + 15) == Some(b"USE METAL GEAR\xFF".as_slice())
            });
        }
        // the turbocycle, the videophone, the shooting range and the files every place shares are passed through
        if let Some(f) = self.script_file.filter(|f| ![4, 5, 17, 18, 19, 20, 34, 35].contains(f)) {
            self.last_place = Some(f);
        }
        self.menu_list = u16::from_be_bytes([m.prg_ram[0x79FE], m.prg_ram[0x79FF]]) < 2;
        self.save_places = snatcher::save_screen::places(&m.brm);
        for e in m.text_events.drain(..) {
            self.hints.feed(&e);
            self.log.feed(e);
        }
        self.title.observe(m);
        self.in_play = u16::from_be_bytes([m.prg_ram[0x7842], m.prg_ram[0x7843]]) == 5;
        self.sub_tracker.observe(&m.prg_ram);
        self.cd_pos = subtitles::cd_position(&m.cd);
        // each spoken line goes in the dialogue log as it starts, while subtitles are on
        let subs_on = self.shared.settings.lock().unwrap().subtitles;
        if subs_on {
            let clip = self.subs.transcript.as_ref().and_then(|t| self.sub_tracker.current(t));
            let cd = match (&self.subs_cd.transcript, self.cd_pos) {
                (Some(t), Some((track, pos))) => t.at(track, pos),
                _ => None,
            };
            if let Some(line) = clip.or(cd) {
                if self.last_spoken != Some(line.key) {
                    let text = line.text.to_string();
                    self.last_spoken = Some(line.key);
                    self.log.add_spoken(&text);
                }
            }
        }
        // about once a second: edits to the transcript show up while playing
        self.sub_check += 1;
        if self.sub_check >= 60 {
            self.sub_check = 0;
            self.subs.refresh();
            self.subs_cd.refresh();
        }
        // the game's own control presets stay on the first: A, B and C as they come. Rebinding happens here, before the game.
        m.prg_ram[0x78BA] = 0;
        m.prg_ram[0x78BB] = 0;
        let s = self.shared.settings.lock().unwrap();
        self.update_gun(m, s.mouse_aim);
        // $7908 counts the player's shots, going up by one in the routine that fires ($1263C)
        let shots = u16::from_be_bytes([m.prg_ram[0x7908], m.prg_ram[0x7909]]);
        // and $78F8 jumps by $38 when the player's hit ($12E40), then counts down by 2 while the picture shakes
        let shake = u16::from_be_bytes([m.prg_ram[0x78F8], m.prg_ram[0x78F9]]);
        let hit = shake >= self.shake.wrapping_add(0x30) && shake < 0x100;
        if s.rumble {
            if let Some(p) = &self.pads {
                if hit {
                    p.rumble(0xFFFF, 0xFFFF, 400);
                } else if shots == self.shots.wrapping_add(1) {
                    p.rumble(0x9000, 0xC000, 120);
                }
            }
        }
        self.shots = shots;
        self.shake = shake;
        // not while the settings are up: pages shouldn't turn behind them
        m.auto_advance = if self.screen.is_some() { 0 } else { s.auto_advance as u8 };
        // a new auto-save shows for a moment, but not the one found already there on starting up
        let mark = m.brm.auto_mark.as_ref().map(|x| x.1);
        if self.auto_mark_seen.is_some_and(|seen| seen != mark) {
            self.saved_until = Some(Instant::now() + Duration::from_secs(2));
        }
        self.auto_mark_seen = Some(mark);
        // aiming with the mouse, the pointer is the only crosshair: it mustn't go away while it's held still
        let blaster_out = m.prg_ram[0x78F9] & 1 != 0 && u16::from_be_bytes([m.prg_ram[0x78E8], m.prg_ram[0x78E9]]) < 4;
        self.blaster_out = blaster_out;
        self.shared.aiming.store(s.mouse_aim && self.in_play && blaster_out, Ordering::Relaxed);
        // not with the settings up: going past a slot on the way to another mustn't save there
        m.auto_save = self.screen.is_none();
        m.auto_save_slot = s.auto_save_slot as u8;
        // asked here rather than remembered from the last attempt: the settings can say at once what a slot will do
        self.auto_save_no_slot = m.brm.auto_save_slot(m.auto_save_slot).is_none();
        self.auto_save_overwrites = m.brm.auto_save_overwrites(m.auto_save_slot);
        let muted = s.mute_in_background && !self.shared.focused.load(Ordering::Relaxed);
        m.audio.mix.master = if muted { 0.0 } else { Settings::gain(s.master) };
        m.audio.mix.cd = Settings::gain(s.cd_music);
        m.audio.mix.fm_psg = Settings::gain(s.fm_psg);
        m.audio.mix.pcm = Settings::gain(s.pcm);
        m.audio.mix.output_filter = s.output_filter;
        m.audio.mix.mono = s.mono;
        m.text_speed = match s.text_speed {
            TextSpeed::Normal => 0,
            TextSpeed::Fast => 1,
            TextSpeed::Slow => 2,
        };
    }

    fn save(&mut self, data: &[u8]) {
        let tmp = self.save_path.with_extension("tmp");
        if std::fs::write(&tmp, data).is_ok() {
            let _ = std::fs::rename(&tmp, &self.save_path);
        }
    }
}

/// Keys the settings screen always answers to, so that no rebinding can lock anyone out of it.
fn nav_bit(k: KeyCode) -> u32 {
    match k {
        KeyCode::ArrowUp => NAV_UP,
        KeyCode::ArrowDown => NAV_DOWN,
        KeyCode::ArrowLeft => NAV_LEFT,
        KeyCode::ArrowRight => NAV_RIGHT,
        KeyCode::Enter | KeyCode::Space | KeyCode::KeyZ | KeyCode::KeyC => NAV_CONFIRM,
        KeyCode::Escape | KeyCode::KeyX | KeyCode::Backspace => NAV_BACK,
        _ => 0,
    }
}

struct App {
    shared: Arc<Shared>,
    pause_on_focus_loss: bool,
    start_fullscreen: bool,
    /// whether the window's been told to show the pointer
    cursor_shown: bool,
    /// where the pointer was last seen, and when it last did anything
    pointer_at: (f64, f64),
    /// fingers on a touchscreen, by id: the first is the pointer and its left button, a second is the right button
    touches: Vec<u64>,
    pointer_active: Instant,
    alt: bool,
    frame: Vec<u32>,
    /// an in-between frame is on screen: draw again at the next refresh
    animating: bool,
    /// the frame handed over last time, and draws since, each a refresh as the drawing waits for one
    shown_count: u64,
    draws_since: u64,
    /// when the window's screen's rate was last asked
    screen_asked: Option<Instant>,
    window: Option<Rc<Window>>,
    /// the way to draw, if OpenGL 3.3 is there; `surface` otherwise
    gl: Option<GlPresenter>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    window_buffer: Vec<u32>,
    /// the border, drawn for this window size, picture placement and style, and whether it's new since last shown
    border_buffer: Vec<u32>,
    border_size: (usize, usize, picture::Rect, snatcher::settings::Border),
    border_new: bool,
    /// the disc, for the border's art, and that art once decoded
    cue: PathBuf,
    blueprint: Option<Option<snatcher::borders::Blueprint>>,
    cover: Option<Option<snatcher::borders::Cover>>,
    characters: Option<Option<snatcher::borders::Cover>>,
    jamie: Option<Option<snatcher::borders::Pair>>,
    mika: Option<Option<snatcher::borders::Pair>>,
    katrina: Option<Option<snatcher::borders::Pair>>,
    poster: Option<Option<snatcher::borders::Cover>>,
    metal_gear: Option<Option<snatcher::borders::Pair>>,
    told_crt_error: bool,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes().with_title("Snatcher").with_inner_size(LogicalSize::new(320 * 3, 224 * 3));
        // Windows takes the icon from the exe's resources; elsewhere it's the picture built in
        #[cfg(windows)]
        let attrs = attrs.with_window_icon(Icon::from_resource(1, None).ok()).with_taskbar_icon(Icon::from_resource(1, None).ok());
        #[cfg(not(windows))]
        let attrs = attrs.with_window_icon(built_in_icon());
        // Android has OpenGL ES, not the desktop OpenGL 3.3 the CRT shaders are written for: the picture is drawn
        // without them, as it is on a computer whose OpenGL is too old
        #[cfg(target_os = "android")]
        let gl: Result<(Window, GlPresenter), String> = Err(String::new());
        #[cfg(not(target_os = "android"))]
        let gl = GlPresenter::create(el, attrs.clone());
        let w = match gl {
            Ok((w, gl)) => {
                self.gl = Some(gl);
                Rc::new(w)
            }
            Err(e) => {
                if !cfg!(target_os = "android") {
                    self.report_gl_problem(&format!("no OpenGL 3.3: {}", e));
                }
                let w = Rc::new(el.create_window(attrs).expect("window"));
                let ctx = softbuffer::Context::new(w.clone()).expect("softbuffer");
                self.surface = Some(softbuffer::Surface::new(&ctx, w.clone()).expect("surface"));
                w
            }
        };
        self.window = Some(w);
        if self.start_fullscreen {
            self.set_fullscreen(true);
        }
        // back from the background (Android): the game carries on
        if cfg!(target_os = "android") {
            self.shared.paused.store(false, Ordering::Relaxed);
        }
    }

    /// Android takes the window's surface away while the app is in the background: the picture's ways of drawing go
    /// with it, to be made again on `resumed`, and the game waits.
    fn suspended(&mut self, _el: &ActiveEventLoop) {
        if cfg!(target_os = "android") {
            self.shared.paused.store(true, Ordering::Relaxed);
            self.gl = None;
            self.surface = None;
            self.window = None;
        }
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, _e: ()) {
        match self.shared.fullscreen_want.swap(0, Ordering::Relaxed) {
            1 => self.set_fullscreen(true),
            2 => self.set_fullscreen(false),
            _ => {}
        }
        self.sync_cursor();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::ModifiersChanged(m) => self.alt = m.state().alt_key(),
            WindowEvent::KeyboardInput { event, .. } => {
                // Android's Back is the right button: it backs out, as Cancel does
                #[cfg(target_os = "android")]
                if event.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::BrowserBack) {
                    if event.state == ElementState::Pressed {
                        self.shared.mouse_buttons.fetch_or(2, Ordering::Relaxed);
                        self.shared.mouse_tapped.fetch_or(2, Ordering::Relaxed);
                    } else {
                        self.shared.mouse_buttons.fetch_and(!2, Ordering::Relaxed);
                    }
                    return;
                }
                if let PhysicalKey::Code(k) = event.physical_key {
                    let pressed = event.state == ElementState::Pressed && !event.repeat;
                    // the settings screen is waiting for a key to bind
                    if self.shared.capturing.load(Ordering::Relaxed) {
                        if pressed {
                            *self.shared.captured_key.lock().unwrap() = Some(format!("{:?}", k));
                            self.shared.capturing.store(false, Ordering::Relaxed);
                        }
                        // the release still has to clear what was held before the capture started
                        if event.state == ElementState::Pressed {
                            return;
                        }
                    }
                    if k == KeyCode::F11 || (k == KeyCode::Enter && self.alt) {
                        // not a key for the game: Alt+Enter mustn't press Start
                        if pressed {
                            let on = !self.is_fullscreen();
                            self.set_fullscreen(on);
                            let mut s = self.shared.settings.lock().unwrap();
                            s.fullscreen = on;
                            s.save(&self.shared.ini_path);
                        }
                        return;
                    }
                    let nav = nav_bit(k);
                    if event.state == ElementState::Pressed {
                        self.shared.nav_keys.fetch_or(nav, Ordering::Relaxed);
                    } else {
                        self.shared.nav_keys.fetch_and(!nav, Ordering::Relaxed);
                    }
                    // Esc on the settings screen is its Back
                    if k == KeyCode::Escape && self.shared.overlay_open.load(Ordering::Relaxed) {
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
                    let name = format!("{:?}", k);
                    let mut bits = 0;
                    {
                        let s = self.shared.settings.lock().unwrap();
                        for a in ACTIONS {
                            if s.keys[a.index()] == name {
                                bits |= a.bit();
                            }
                        }
                    }
                    if event.state == ElementState::Pressed {
                        self.shared.keys.fetch_or(bits, Ordering::Relaxed);
                    } else {
                        // anything this key could have been holding, in case the bindings changed meanwhile
                        self.shared.keys.fetch_and(!bits, Ordering::Relaxed);
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                // Windows also reports the pointer "moving" when a window changes under it: only real movement counts
                if (position.x, position.y) != self.pointer_at {
                    self.pointer_at = (position.x, position.y);
                    self.pointer_active = Instant::now();
                    self.sync_cursor();
                }
                let Some(win) = &self.window else { return };
                let size = win.inner_size();
                let scale = self.shared.settings.lock().unwrap().scale;
                let r = picture::layout(scale, size.width as usize, size.height as usize);
                let (x, y) = picture::window_to_game(r, position.x, position.y);
                self.shared.mouse_at.store((x as u32) << 8 | y as u32, Ordering::Relaxed);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.pointer_active = Instant::now();
                self.sync_cursor();
                let bit = match button {
                    MouseButton::Left => 1,
                    MouseButton::Right => 2,
                    _ => 0,
                };
                if state == ElementState::Pressed {
                    self.shared.mouse_buttons.fetch_or(bit, Ordering::Relaxed);
                    self.shared.mouse_tapped.fetch_or(bit, Ordering::Relaxed);
                } else {
                    self.shared.mouse_buttons.fetch_and(!bit, Ordering::Relaxed);
                }
            }
            // a finger is the mouse: where it touches is the pointer, touching is the left button, and a second finger
            // is the right one, which backs out
            WindowEvent::Touch(t) => {
                use winit::event::TouchPhase;
                match t.phase {
                    TouchPhase::Started => self.touches.push(t.id),
                    TouchPhase::Ended | TouchPhase::Cancelled => self.touches.retain(|&i| i != t.id),
                    TouchPhase::Moved => {}
                }
                if self.touches.first() == Some(&t.id) {
                    if let Some(win) = &self.window {
                        let size = win.inner_size();
                        let scale = self.shared.settings.lock().unwrap().scale;
                        let r = picture::layout(scale, size.width as usize, size.height as usize);
                        let (x, y) = picture::window_to_game(r, t.location.x, t.location.y);
                        self.shared.mouse_at.store((x as u32) << 8 | y as u32, Ordering::Relaxed);
                    }
                }
                let buttons = match self.touches.len() {
                    0 => 0,
                    1 => 1,
                    _ => 2,
                };
                self.shared.mouse_buttons.store(buttons, Ordering::Relaxed);
                self.shared.mouse_tapped.fetch_or(buttons, Ordering::Relaxed);
            }
            WindowEvent::RedrawRequested => {
                self.draw();
                if self.animating && self.gl.is_some() {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::Focused(focused) => {
                self.shared.focused.store(focused, Ordering::Relaxed);
                if !focused {
                    // key releases won't reach us while another window is active
                    self.shared.keys.store(0, Ordering::Relaxed);
                    self.shared.nav_keys.store(0, Ordering::Relaxed);
                    self.shared.mouse_buttons.store(0, Ordering::Relaxed);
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
        }
        self.sync_cursor();
    }

    /// The pointer goes away a moment after it stops moving, unless it's the crosshair. In fullscreen it stays away unless
    /// it's what the player is aiming with.
    fn sync_cursor(&mut self) {
        const IDLE: Duration = Duration::from_secs(3);
        let awake = self.pointer_active.elapsed() < IDLE || self.shared.aiming.load(Ordering::Relaxed);
        let want = awake && (!self.is_fullscreen() || self.shared.settings.lock().unwrap().mouse_aim);
        if want != self.cursor_shown {
            if let Some(w) = &self.window {
                w.set_cursor_visible(want);
                self.cursor_shown = want;
            }
        }
    }

    /// There's no console to say it on: left beside the settings, where it can be asked for.
    fn report_gl_problem(&self, text: &str) {
        let _ = std::fs::write(self.shared.ini_path.with_file_name("snatcher_crt_error.txt"), text);
    }

    fn draw(&mut self) {
        self.animating = false;
        let Some(win) = &self.window else { return };
        let size = win.inner_size();
        let (Some(dw), Some(dh)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            // minimised: nothing to show in-between frames on
            self.shared.smooth_ok.store(false, Ordering::Relaxed);
            return;
        };
        // copy the picture and let go: the game thread needs this lock to deliver its next frame
        if self.screen_asked.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            self.screen_asked = Some(Instant::now());
            let mhz = win.current_monitor().and_then(|m| m.refresh_rate_millihertz()).unwrap_or(0);
            self.shared.screen_mhz.store(mhz, Ordering::Relaxed);
        }
        // worth it with two refreshes or more a frame
        let per_frame = refreshes_per_game_frame(&self.shared);
        self.shared.smooth_ok.store(self.gl.as_ref().is_some_and(|g| g.waits_for_refresh) && per_frame >= 1.99, Ordering::Relaxed);
        let (w, h) = {
            let v = self.shared.video.lock().unwrap();
            // the in-between steps spread over the frame's refreshes, counted from the one it came after; what's drawn
            // now shows at the next
            if v.count != self.shown_count {
                self.shown_count = v.count;
                self.draws_since = 0;
            } else {
                self.draws_since += 1;
            }
            // refreshes since: this window's draws, or the desktop's count if that's further on (a draw missed)
            let since = self.draws_since.max(self.shared.vsync.lock().unwrap().saturating_sub(v.at_refresh));
            let now = Instant::now();
            let after = |d: Option<Instant>| d.map_or(0.0, |d| if now >= d { (now - d).as_secs_f64() } else { -(d - now).as_secs_f64() });
            let k = v.between.len() + 1;
            let k_prev = if v.prev_due.is_some() && v.prev_size == (v.w, v.h) { v.prev_between.len() + 1 } else { 0 };
            let (prev, j) = step_to_show(k, k_prev, per_frame, since, after(v.due), after(v.prev_due));
            let (pixels, between, k) = if prev { (&v.prev_pixels, &v.prev_between, k_prev) } else { (&v.pixels, &v.between, k) };
            self.animating = j < k || prev;
            self.frame.clear();
            self.frame.extend_from_slice(if j < k { &between[j - 1] } else { pixels });
            (v.w, v.h)
        };
        let (scale, filter, brightness, scanlines, cable, style) = {
            let s = self.shared.settings.lock().unwrap();
            (s.scale, s.filter, s.brightness, s.scanlines, s.cable, s.border)
        };
        let (dw_u, dh_u) = (dw.get() as usize, dh.get() as usize);
        let around = picture::layout(scale, dw_u, dh_u);
        let mut bordered = style != snatcher::settings::Border::Off && (around.w < dw_u || around.h < dh_u);
        if bordered && self.border_size != (dw_u, dh_u, around, style) {
            // the art is read the first time it's wanted; without it, the bars stay black
            let cue = &self.cue;
            self.border_buffer.clear();
            self.border_buffer.resize(dw_u * dh_u, 0);
            match style {
                snatcher::settings::Border::Blueprint => {
                    let art = self.blueprint.get_or_insert_with(|| cue.parent().map(|d| d.join(snatcher::borders::FOLDER)).and_then(|d| snatcher::borders::blueprint(&d)));
                    if let Some(art) = art {
                        snatcher::borders::draw(&mut self.border_buffer, dw_u, dh_u, around, art);
                    }
                }
                snatcher::settings::Border::Cover => {
                    let art = self.cover.get_or_insert_with(|| cue.parent().map(|d| d.join(snatcher::borders::FOLDER)).and_then(|d| snatcher::borders::cover(&d)));
                    if let Some(art) = art {
                        snatcher::borders::draw_cover(&mut self.border_buffer, dw_u, dh_u, around, art);
                    }
                }
                snatcher::settings::Border::Characters => {
                    let art = self.characters.get_or_insert_with(|| cue.parent().map(|d| d.join(snatcher::borders::FOLDER)).and_then(|d| snatcher::borders::characters(&d)));
                    if let Some(art) = art {
                        snatcher::borders::draw_cover(&mut self.border_buffer, dw_u, dh_u, around, art);
                    }
                }
                snatcher::settings::Border::Jamie => {
                    let art = self.jamie.get_or_insert_with(|| cue.parent().map(|d| d.join(snatcher::borders::FOLDER)).and_then(|d| snatcher::borders::jamie(&d)));
                    if let Some(art) = art {
                        snatcher::borders::draw_pair(&mut self.border_buffer, dw_u, dh_u, around, art);
                    }
                }
                snatcher::settings::Border::Mika => {
                    let art = self.mika.get_or_insert_with(|| cue.parent().map(|d| d.join(snatcher::borders::FOLDER)).and_then(|d| snatcher::borders::mika(&d)));
                    if let Some(art) = art {
                        snatcher::borders::draw_pair(&mut self.border_buffer, dw_u, dh_u, around, art);
                    }
                }
                snatcher::settings::Border::Katrina => {
                    let art = self.katrina.get_or_insert_with(|| cue.parent().map(|d| d.join(snatcher::borders::FOLDER)).and_then(|d| snatcher::borders::katrina(&d)));
                    if let Some(art) = art {
                        snatcher::borders::draw_pair(&mut self.border_buffer, dw_u, dh_u, around, art);
                    }
                }
                snatcher::settings::Border::Poster => {
                    let art = self.poster.get_or_insert_with(|| cue.parent().map(|d| d.join(snatcher::borders::FOLDER)).and_then(|d| snatcher::borders::poster(&d)));
                    if let Some(art) = art {
                        snatcher::borders::draw_cover(&mut self.border_buffer, dw_u, dh_u, around, art);
                    }
                }
                snatcher::settings::Border::MetalGear => {
                    let art = self.metal_gear.get_or_insert_with(|| cue.parent().map(|d| d.join(snatcher::borders::FOLDER)).and_then(|d| snatcher::borders::metal_gear(&d)));
                    if let Some(art) = art {
                        snatcher::borders::draw_pair(&mut self.border_buffer, dw_u, dh_u, around, art);
                    }
                }
                snatcher::settings::Border::Off => {}
            }
            self.border_size = (dw_u, dh_u, around, style);
            self.border_new = true;
        }
        bordered &= match style {
            snatcher::settings::Border::Blueprint => self.blueprint.as_ref().is_some_and(|a| a.is_some()),
            snatcher::settings::Border::Cover => self.cover.as_ref().is_some_and(|a| a.is_some()),
            snatcher::settings::Border::Characters => self.characters.as_ref().is_some_and(|a| a.is_some()),
            snatcher::settings::Border::Jamie => self.jamie.as_ref().is_some_and(|a| a.is_some()),
            snatcher::settings::Border::Mika => self.mika.as_ref().is_some_and(|a| a.is_some()),
            snatcher::settings::Border::Katrina => self.katrina.as_ref().is_some_and(|a| a.is_some()),
            snatcher::settings::Border::Poster => self.poster.as_ref().is_some_and(|a| a.is_some()),
            snatcher::settings::Border::MetalGear => self.metal_gear.as_ref().is_some_and(|a| a.is_some()),
            snatcher::settings::Border::Off => false,
        };
        if let Some(gl) = &mut self.gl {
            let r = picture::layout(scale, dw_u, dh_u);
            gl.cable = cable.shader_value();
            let crt_drawn = filter == snatcher::settings::Filter::Crt && w > 0 && h > 0 && r.w > 0 && r.h > 0 && gl.crt_ready() && gl.show_crt(&self.frame, w, h, r, dw_u, dh_u, brightness, bordered.then_some((&self.border_buffer[..], self.border_new)));
            self.border_new = false;
            if !crt_drawn {
                self.window_buffer.resize(dw_u * dh_u, 0);
                picture::render(&mut self.window_buffer, dw_u, dh_u, &self.frame, w, h, scale, filter, brightness, scanlines);
                if bordered {
                    copy_border(&mut self.window_buffer, &self.border_buffer, dw_u, around);
                }
                gl.show_buffer(&self.window_buffer, dw_u, dh_u);
            }
            if let Some(e) = gl.crt_error.clone() {
                if !self.told_crt_error {
                    self.told_crt_error = true;
                    self.report_gl_problem(&e);
                }
            }
            return;
        }
        let Some(surf) = &mut self.surface else { return };
        if surf.resize(dw, dh).is_err() {
            return;
        }
        let Ok(mut buf) = surf.buffer_mut() else { return };
        picture::render(&mut buf, dw_u, dh_u, &self.frame, w, h, scale, filter, brightness, scanlines);
        if bordered {
            copy_border(&mut buf, &self.border_buffer, dw_u, around);
        }
        self.border_new = false;
        let _ = buf.present();
    }
}

/// Copies the border drawn beforehand into everything outside the picture at `r`.
fn copy_border(buf: &mut [u32], border: &[u32], dw: usize, r: picture::Rect) {
    let n = buf.len().min(border.len());
    if dw == 0 {
        return;
    }
    for (y, (row, from)) in buf[..n].chunks_mut(dw).zip(border[..n].chunks(dw)).enumerate() {
        if (r.y..r.y + r.h).contains(&y) {
            row[..r.x].copy_from_slice(&from[..r.x]);
            row[r.x + r.w..].copy_from_slice(&from[r.x + r.w..]);
        } else {
            row.copy_from_slice(from);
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
    dirs.iter().find_map(|d| snatcher::disc::find_image(d))
}

#[cfg(not(any(windows, target_os = "android")))]
fn message(text: &str) {
    eprintln!("Snatcher: {text}");
}

/// Android's log, which `adb logcat` shows.
#[cfg(target_os = "android")]
fn message(text: &str) {
    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(prio: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
    }
    let t = std::ffi::CString::new(text.replace(' ', " ")).unwrap_or_default();
    // 6 = error
    unsafe { __android_log_write(6, c"Snatcher".as_ptr(), t.as_ptr()) };
}

#[cfg(windows)]
fn message(text: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxA(hwnd: *mut std::ffi::c_void, text: *const u8, caption: *const u8, kind: u32) -> i32;
    }
    let t = format!("{}\0", text);
    unsafe { MessageBoxA(std::ptr::null_mut(), t.as_ptr(), b"Snatcher\0".as_ptr(), 0x10) };
}

#[allow(dead_code)]
fn main() {
    let Some(cue) = find_cue() else {
        message("Put this next to \"Snatcher (USA).cue\" or \"Snatcher (USA).chd\", or give the path to the .cue or .chd file as the argument.");
        return;
    };
    let event_loop = EventLoop::<()>::with_user_event().build().expect("event loop");
    run(cue, event_loop);
}

/// The game from the `.cue` at `cue`, in a window of `event_loop`'s, until the window closes.
pub fn run(cue: PathBuf, event_loop: EventLoop<()>) {
    let t0 = Instant::now();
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
    let ini_path = cue.with_file_name("snatcher.ini");
    let subs = TranscriptFile::new(&cue.with_file_name(subtitles::FILE_NAME));
    // the CD lines are in subtitles.tsv too, unless the older separate file is still there
    let cd_path = cue.with_file_name(subtitles::CD_FILE_NAME);
    let subs_cd = TranscriptFile::new(&if cd_path.exists() { cd_path } else { cue.with_file_name(subtitles::FILE_NAME) });
    let settings = Settings::load(&ini_path);
    let (pause_on_focus_loss, fast_forward_speed, start_fullscreen) = (settings.pause_on_focus_loss, settings.fast_forward_speed, settings.fullscreen);
    let settings_for_host = settings.clone();
    let mut machine = Machine::new(Some(disc));
    machine.cd.load_speed = settings.load_speed;
    machine.text_capture = true;
    // the settings screen has what the game's options screen asked: Start goes straight into the game
    machine.skip_options = true;
    // plugged in from the start: the game first looks for one while booting
    machine.gun = Some(Default::default());
    if let Ok(d) = std::fs::read(&save_path) {
        machine.brm.load_bytes(&d);
    }

    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = event_loop.create_proxy();
    let shared = Arc::new(Shared {
        video: Mutex::new(Video::default()),
        keys: AtomicU32::new(0),
        mouse_at: AtomicU32::new(0),
        mouse_buttons: AtomicU32::new(0),
        mouse_tapped: AtomicU32::new(0),
        nav_keys: AtomicU32::new(0),
        settings: Mutex::new(settings.clone()),
        ini_path: ini_path.clone(),
        capturing: Default::default(),
        captured_key: Mutex::new(None),
        overlay_open: Default::default(),
        fullscreen_want: AtomicU32::new(0),
        audio: Mutex::new(VecDeque::new()),
        underruns: AtomicU32::new(0),
        vsync: Mutex::new(0),
        vsync_tick: Condvar::new(),
        refreshes_per_frame: AtomicU32::new(0),
        refresh_mhz: AtomicU32::new(0),
        screen_mhz: AtomicU32::new(0),
        smooth_ok: std::sync::atomic::AtomicBool::new(false),
        has_audio: Default::default(),
        paused: Default::default(),
        focused: std::sync::atomic::AtomicBool::new(true),
        log_open: Default::default(),
        aiming: Default::default(),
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
    let cue_for_host = cue.clone();
    std::thread::Builder::new()
        .name("game".into())
        .stack_size(16 << 20)
        .spawn(move || {
            let host = Box::new(EmuHost { shared: sh, proxy, save_path, next_frame: Instant::now(), last_vsync: 0, pad: 0, hold_pad: false, log_button: false, settings_button: false, pause_button: false, pause_after_start: false, in_play: false, log: TextLog::default(), settings: settings_for_host, screen: None, nav_prev: 0, pad_prev: 0, nav_repeat: [Repeat { held: 0 }, Repeat { held: 0 }, Repeat { held: 0 }, Repeat { held: 0 }], title: TitleMenu::default(), title_frame: Vec::new(), between_raw: Vec::new(), between_ready: Vec::new(), making: 0.0, stats, pads: Pads::new(), fast_forward: false, shots: 0, shake: 0, auto_save_no_slot: false, auto_save_overwrites: false, auto_mark_seen: None, saved_until: None, notice: None, quick: None, quick_frames: 0, load_menu: None, load_asked: false, load_after_talk: false, load_talks: 0, save_files: [(false, None); 4], load_armed: false, load_prev: (0, 0), load_pointer: (0, 0), taps: 0, subs, subs_cd, cd_pos: None, sub_tracker: Tracker::default(), sub_check: 0, last_spoken: None, hints: MenuHints::default(), save_places: [None; 4], blaster_out: false, fast_forward_speed, clicks: VecDeque::new(), mouse_prev: 0, menu_cursor: 0, menu_list: false, save_screen: None, save_target: None, pointer_seen: (0, 0), text_waiting: false, grid: None, grid_target: None, script_file: None, last_place: None, hints_shown: Default::default(), hints_button: false, hints_asked: 0, hint_lines: Default::default(), hint_printed: 0, spinner: Default::default(), spin_t: 0, hint_armed: false, hint_mouse_prev: u32::MAX, hint_asked: None, metal_gear_here: true, cue: cue_for_host });
            sched::run(machine, host);
        })
        .expect("game thread");

    let mut app = App { shared, pause_on_focus_loss, start_fullscreen, cursor_shown: true, pointer_at: (0.0, 0.0), touches: Vec::new(), pointer_active: Instant::now(), alt: false, frame: Vec::new(), animating: false, shown_count: 0, draws_since: 0, screen_asked: None, window: None, gl: None, surface: None, window_buffer: Vec::new(), border_buffer: Vec::new(), border_size: (0, 0, picture::Rect { x: 0, y: 0, w: 0, h: 0 }, snatcher::settings::Border::Off), border_new: false, cue: cue.clone(), blueprint: None, cover: None, characters: None, jamie: None, mika: None, katrina: None, poster: None, metal_gear: None, told_crt_error: false };
    let _ = event_loop.run_app(&mut app);
    drop(stream);
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    /// How far the picture moves at each refresh, in frames, over 600 refreshes at `hz`, with frames taking 0.5-2.5
    /// ms to make (about 1 ms, measured), picked as the window does.
    fn moves_per_refresh(hz: f64, k: usize) -> Vec<f64> {
        let (frame, refresh) = (super::FRAME_SECONDS, 1.0 / hz);
        let per_frame = frame / refresh;
        let per_frame = if (per_frame / per_frame.round() - 1.0).abs() < 0.005 { per_frame.round() } else { per_frame };
        let (mut making, mut frames) = (0.0f64, Vec::new());
        for n in 0..400 {
            let start = n as f64 * frame;
            let took = 0.0005 + 0.002 * ((n * 7919 % 13) as f64 / 12.0);
            making = took.max(making - 0.00001);
            // (made at, due at, the refresh it was made after)
            frames.push((start + took, start + making, ((start + took) / refresh).floor() as u64));
        }
        let mut shown = Vec::new();
        for r in 1..600u64 {
            // drawn just after the refresh, before a frame started then is made
            let at = r as f64 * refresh + 0.0002;
            // the window sees the newest frame made, and the one before
            let n = frames.iter().rposition(|f| f.0 <= at).unwrap();
            let (_, due, after) = frames[n];
            let prev_due = if n > 0 { frames[n - 1].1 } else { due };
            let (prev, j) = super::step_to_show(k, if n > 0 { k } else { 0 }, per_frame, r.saturating_sub(after + 1), at - due, at - prev_due);
            shown.push(n as f64 - 1.0 - prev as u8 as f64 + j as f64 / k as f64);
        }
        shown.windows(2).skip(60).map(|w| w[1] - w[0]).collect()
    }

    #[test]
    fn in_between_steps_keep_an_even_pace() {
        // 144 Hz: 2.4 refreshes a frame, six steps to pick from; each refresh moves 1/2.4 of a frame, give or take a
        // step (and 165 Hz: 2.75)
        for hz in [144.0, 165.0] {
            let moves = moves_per_refresh(hz, 6);
            let pace = 1.0 / (hz * super::FRAME_SECONDS);
            assert!(moves.iter().all(|&d| (d - pace).abs() <= 1.0 / 6.0 + 1e-9), "{hz}: {moves:?}");
        }
        // 120 and 240 Hz, the game following the display: exactly one step a refresh
        for k in [2, 4] {
            for d in moves_per_refresh(k as f64 / super::FRAME_SECONDS, k) {
                assert!((d - 1.0 / k as f64).abs() < 1e-9, "{k}: {d}");
            }
        }
    }

    use super::*;

    /// A virtual gamepad through SDL: found when plugged in, every input mapped, forgotten when unplugged.
    #[cfg(not(target_os = "android"))]
    #[test]
    fn controller_inputs_reach_the_pad() {
        let mut pads = Pads::new().expect("SDL");
        let binds = Settings::default();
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
            pads.read();
            assert_eq!(pads.open.len(), already + 1, "the new pad should be picked up");

            let press = |pads: &mut Pads, b: sdl::SDL_GamepadButton| {
                sdl::SDL_SetJoystickVirtualButton(js, b.0 as i32, true);
                let got = pad_actions(pads.read(), &binds);
                sdl::SDL_SetJoystickVirtualButton(js, b.0 as i32, false);
                pads.read();
                got
            };
            assert_eq!(press(&mut pads, sdl::SDL_GAMEPAD_BUTTON_START), Action::Start.bit() | Action::Pause.bit());
            for (b, bit) in [
                (sdl::SDL_GAMEPAD_BUTTON_DPAD_UP, 0),
                (sdl::SDL_GAMEPAD_BUTTON_DPAD_DOWN, 1),
                (sdl::SDL_GAMEPAD_BUTTON_DPAD_LEFT, 2),
                (sdl::SDL_GAMEPAD_BUTTON_DPAD_RIGHT, 3),
                (sdl::SDL_GAMEPAD_BUTTON_EAST, 4),
                (sdl::SDL_GAMEPAD_BUTTON_SOUTH, 5),
                (sdl::SDL_GAMEPAD_BUTTON_WEST, 6),
            ] {
                assert_eq!(press(&mut pads, b), 1 << bit, "button {}", b.0);
            }
            assert_eq!(press(&mut pads, sdl::SDL_GAMEPAD_BUTTON_LEFT_SHOULDER), Action::Log.bit());
            assert_eq!(press(&mut pads, sdl::SDL_GAMEPAD_BUTTON_BACK), Action::Settings.bit());
            assert_eq!(press(&mut pads, sdl::SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER), Action::Hints.bit());
            assert_eq!(press(&mut pads, sdl::SDL_GAMEPAD_BUTTON_NORTH), 0, "nothing is bound to it");

            let tilt = |pads: &mut Pads, a: sdl::SDL_GamepadAxis, v: i16| {
                sdl::SDL_SetJoystickVirtualAxis(js, a.0 as i32, v);
                let got = pad_actions(pads.read(), &binds);
                sdl::SDL_SetJoystickVirtualAxis(js, a.0 as i32, 0);
                pads.read();
                got
            };
            assert_eq!(tilt(&mut pads, sdl::SDL_GAMEPAD_AXIS_LEFTY, -30000), 1 << 0);
            assert_eq!(tilt(&mut pads, sdl::SDL_GAMEPAD_AXIS_LEFTY, 30000), 1 << 1);
            assert_eq!(tilt(&mut pads, sdl::SDL_GAMEPAD_AXIS_LEFTX, -30000), 1 << 2);
            assert_eq!(tilt(&mut pads, sdl::SDL_GAMEPAD_AXIS_LEFTX, 30000), 1 << 3);
            assert_eq!(tilt(&mut pads, sdl::SDL_GAMEPAD_AXIS_RIGHT_TRIGGER, 30000), Action::FastForward.bit());
            // a trigger's raw range runs from -32768, at rest
            sdl::SDL_SetJoystickVirtualAxis(js, sdl::SDL_GAMEPAD_AXIS_RIGHT_TRIGGER.0 as i32, -32768);
            pads.read();
            // a stick resting slightly off centre does nothing
            assert_eq!(tilt(&mut pads, sdl::SDL_GAMEPAD_AXIS_LEFTX, 6000), 0);

            sdl::SDL_CloseJoystick(js);
            sdl::SDL_DetachVirtualJoystick(id);
            pads.countdown = 0;
            pads.read();
            assert_eq!(pads.open.len(), already, "the unplugged pad should be let go");
        }
    }

    #[test]
    fn each_controller_type_gets_its_names() {
        assert_eq!(pad_style_of(sdl::SDL_GAMEPAD_TYPE_PS5), PadStyle::Ps5);
        assert_eq!(pad_style_of(sdl::SDL_GAMEPAD_TYPE_XBOXONE), PadStyle::XboxOne);
        assert_eq!(pad_style_of(sdl::SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_PAIR), PadStyle::Switch);
        assert_eq!(pad_style_of(sdl::SDL_GAMEPAD_TYPE_STANDARD), PadStyle::Generic);
        assert_eq!(pad_style_of(sdl::SDL_GAMEPAD_TYPE_UNKNOWN), PadStyle::Generic);
    }

    #[test]
    fn a_press_counts_once_and_closing_the_log_with_its_button_stays_closed() {
        let mut prev = false;
        // opens on the way down, once, however long it's held
        assert!(pressed(&mut prev, true));
        assert!(!pressed(&mut prev, true));
        assert!(!pressed(&mut prev, false));
        // the log's own loop saw the press that closes it; carrying on with it still down opens nothing
        prev = true;
        assert!(!pressed(&mut prev, true));
        assert!(!pressed(&mut prev, false));
        // and the next press is an ordinary one
        assert!(pressed(&mut prev, true));
    }

    #[test]
    fn rebinding_a_pad_button_moves_the_action() {
        let mut s = Settings::default();
        let south = PadState { buttons: pad_button_bit("South"), stick: 0 };
        let north = PadState { buttons: pad_button_bit("North"), stick: 0 };
        assert_eq!(pad_actions(south, &s), Action::Select.bit());
        assert_eq!(pad_actions(north, &s), 0);
        s.pads[Action::Select.index()] = "North".into();
        assert_eq!(pad_actions(south, &s), 0);
        assert_eq!(pad_actions(north, &s), Action::Select.bit());
        // the screen's own controls don't move
        assert_eq!(pad_nav(south), NAV_CONFIRM);
        // names round trip, triggers included
        for i in 0..17 {
            assert_eq!(pad_button_bit(pad_button_name(i)), 1 << i);
        }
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
}
