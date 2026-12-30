//! Snatcher for Windows. usage: snatcher [path to "Snatcher (USA).cue"]
//!
//! Keys: arrows = D-pad, Z = A, X = B, C = C, Enter = Start, hold Tab = fast-forward, L = dialogue log, F1 = settings,
//! Alt+Enter or F11 = fullscreen, Esc = leave fullscreen, or quit.
//! Controllers: buttons by position, left = A, right = B, bottom = C; Start; right trigger = fast-forward;
//! Left shoulder = dialogue log, Back = settings. All of this can be changed on the settings screen.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use sdl3_sys::everything as sdl;
use snatcher::art;
use snatcher::disc::Disc;
use snatcher::hw::Machine;
use snatcher::picture;
use snatcher::sched::{self, Host};
use snatcher::pce_music::PceMusic;
use snatcher::pce_scenes::{Sign, Sky};
use snatcher::pce_sprites::{Moving, Swap};
use snatcher::saturn::{Saturn, Street};
use snatcher::stage::{Line, Shape, Sprites};
use snatcher::settings::{ACTIONS, Action, Settings, TextSpeed, Version};
use snatcher::settings_screen::{PadStyle, Press, SettingsScreen};
use snatcher::gl_present::{GlPresenter, Screen};
use snatcher::no_disc::NoDisc;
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
use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
use winit::window::{Fullscreen, Icon, Window, WindowAttributes, WindowId};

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
    /// the background replaced in it
    art: Option<art::Shown>,
    w: usize,
    h: usize,
}

struct Shared {
    video: Mutex<Video>,
    /// bindable actions held on the keyboard, one bit per `Action`
    keys: AtomicU32,
    /// where the mouse is on the picture, x and y a byte each
    mouse_at: AtomicU32,
    /// bit 0 left button, bit 1 right
    mouse_buttons: AtomicU32,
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
const PAD_BUTTONS: [(&str, sdl::SDL_GamepadButton); 15] = [
    ("South", sdl::SDL_GAMEPAD_BUTTON_SOUTH),
    ("East", sdl::SDL_GAMEPAD_BUTTON_EAST),
    ("West", sdl::SDL_GAMEPAD_BUTTON_WEST),
    ("North", sdl::SDL_GAMEPAD_BUTTON_NORTH),
    ("Back", sdl::SDL_GAMEPAD_BUTTON_BACK),
    ("Guide", sdl::SDL_GAMEPAD_BUTTON_GUIDE),
    ("Start", sdl::SDL_GAMEPAD_BUTTON_START),
    ("LeftStick", sdl::SDL_GAMEPAD_BUTTON_LEFT_STICK),
    ("RightStick", sdl::SDL_GAMEPAD_BUTTON_RIGHT_STICK),
    ("LeftShoulder", sdl::SDL_GAMEPAD_BUTTON_LEFT_SHOULDER),
    ("RightShoulder", sdl::SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER),
    ("DpadUp", sdl::SDL_GAMEPAD_BUTTON_DPAD_UP),
    ("DpadDown", sdl::SDL_GAMEPAD_BUTTON_DPAD_DOWN),
    ("DpadLeft", sdl::SDL_GAMEPAD_BUTTON_DPAD_LEFT),
    ("DpadRight", sdl::SDL_GAMEPAD_BUTTON_DPAD_RIGHT),
];
const LEFT_TRIGGER: u32 = 1 << 15;
const RIGHT_TRIGGER: u32 = 1 << 16;

fn pad_button_bit(name: &str) -> u32 {
    match name {
        "LeftTrigger" => LEFT_TRIGGER,
        "RightTrigger" => RIGHT_TRIGGER,
        n => PAD_BUTTONS.iter().position(|b| b.0 == n).map(|i| 1 << i).unwrap_or(0),
    }
}

fn pad_button_name(bit_index: u32) -> &'static str {
    match 1u32 << bit_index {
        LEFT_TRIGGER => "LeftTrigger",
        RIGHT_TRIGGER => "RightTrigger",
        _ => PAD_BUTTONS[bit_index as usize].0,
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

/// Controllers, through SDL: its own only subsystem here is the gamepad one, and only one thread touches it:
/// the window's until there's a game (`Stages`), and then the game's.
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

impl Drop for Pads {
    /// SDL's gamepads are let go of altogether, so that another thread can start them again.
    fn drop(&mut self) {
        // SAFETY: open controllers, on the thread that opened them
        unsafe {
            for &g in &self.open {
                sdl::SDL_CloseGamepad(g);
            }
            sdl::SDL_QuitSubSystem(sdl::SDL_INIT_GAMEPAD);
        }
    }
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
                for (i, b) in PAD_BUTTONS.iter().enumerate() {
                    if sdl::SDL_GetGamepadButton(g, b.1) {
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

/// How far the game has got ahead of its time, and behind it, by following the display; in seconds. A display can change
/// its rate at any moment, and it takes a second or two to measure the new one.
#[derive(Clone, Copy, Default)]
struct Drift {
    ahead: f64,
    behind: f64,
}

impl Drift {
    /// After a frame that took `took` seconds: whether the display no longer fits. The 1% is more than
    /// `refreshes_per_frame` lets through, so a display that fits never adds up to anything.
    fn too_far(&mut self, took: f64) -> bool {
        self.ahead = (self.ahead + FRAME_SECONDS * 0.99 - took).max(-FRAME_SECONDS);
        self.behind = (self.behind + took - FRAME_SECONDS * 1.01).max(-FRAME_SECONDS);
        self.ahead > FRAME_SECONDS * 2.0 || self.behind > FRAME_SECONDS * 4.0
    }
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

/// What the player's PC Engine disc has for the game: its music, its backgrounds, a sign, and what moves.
type PceParts = (PceMusic, Vec<Arc<art::Art>>, Option<Sign>, Option<Sky>, Moving);

struct EmuHost {
    /// the replacement backgrounds there are, and the one on show
    arts: Vec<Arc<art::Art>>,
    /// the PC Engine version's music and backgrounds, if its disc is there, once they're loaded
    pce_loading: Option<std::sync::mpsc::Receiver<PceParts>>,
    pce_arts: Vec<Arc<art::Art>>,
    pce_sign: Option<Sign>,
    pce_sky: Option<Sky>,
    /// how far right each line of the back layer is
    slides: Vec<u16>,
    pce_moving: Moving,
    /// and the Saturn version's backgrounds and what moves
    saturn_loading: Option<std::sync::mpsc::Receiver<(Vec<Arc<art::Art>>, Option<Street>, Moving)>>,
    saturn_arts: Vec<Arc<art::Art>>,
    saturn_street: Option<Street>,
    saturn_moving: Moving,
    shown_art: Option<art::Shown>,
    /// the colour number of every pixel of the frame, while there are any
    numbers: Vec<u8>,
    shared: Arc<Shared>,
    proxy: EventLoopProxy<()>,
    save_path: PathBuf,
    next_frame: Instant,
    /// SNATCHER_STATS=file: frame times, for measuring the pace
    stats: Option<(Instant, u32, std::fs::File)>,
    last_vsync: u64,
    drift: Drift,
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
    /// the script file in use, the last that's a place rather than a passing screen, and by file how far through
    /// its steps the hints have gone, with the story as it was at the last one
    script_file: Option<u16>,
    last_place: Option<u16>,
    hints_shown: std::collections::HashMap<u16, (usize, Vec<u8>)>,
    /// the steps given, by file, with the story as it was then: in a file with `done` conditions, a step without one
    /// is done once given and the story has moved on
    hints_given: std::collections::HashMap<(u16, usize), Vec<u8>>,
    /// the script's record of the story (see `hints`)
    story_bits: Vec<u8>,
    hints_button: bool,
    /// how many hints have been asked for, to vary how they're asked
    hints_asked: usize,
    /// the hint's lines still to show, while the game runs on beneath (so its sound and music go on) with no input; and
    /// whether what asked for it has been let go, and the mouse's buttons last frame
    hint_lines: std::collections::VecDeque<(&'static str, String)>,
    /// how many letters of the hint's line have printed, in sixths of a letter
    hint_printed: usize,
    /// for how many frames the menu has been sliding away for it, and is still to slide back after it
    hint_out: usize,
    hint_back: usize,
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
            let buttons = if self.shared.focused.load(Ordering::Relaxed) { self.shared.mouse_buttons.load(Ordering::Relaxed) } else { 0 };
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
        let buttons = if self.shared.focused.load(Ordering::Relaxed) { self.shared.mouse_buttons.load(Ordering::Relaxed) } else { 0 };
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
        let buttons = if in_menu { 0 } else { self.shared.mouse_buttons.load(Ordering::Relaxed) };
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
        let buttons = if self.shared.focused.load(Ordering::Relaxed) { self.shared.mouse_buttons.load(Ordering::Relaxed) } else { 0 };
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
                // the game's menu slides back, which ends it
                self.load_menu = None;
                self.hint_mouse_prev = buttons;
                self.hint_step(0, pixels, w, h, stride);
            }
            Outcome::Load(slot) => {
                self.load_menu = None;
                self.hint_out = 0;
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
            self.mouse_prev = self.shared.mouse_buttons.load(Ordering::Relaxed);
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

    fn open_settings(&mut self) {
        self.settings = self.shared.settings.lock().unwrap().clone();
        let mut screen = SettingsScreen::new();
        screen.art = !self.arts.is_empty();
        screen.pce = !self.pce_arts.is_empty();
        screen.saturn = !self.saturn_arts.is_empty();
        self.screen = Some(screen);
        self.shared.overlay_open.store(true, Ordering::Relaxed);
        self.nav_prev = u32::MAX;
    }

    /// The next hint for where the player is (see `hints`), as the game would put a line: Metal Gear saying it, or Gillian
    /// thinking it. The game waits until a button or a click.
    fn give_hint(&mut self, who: u8, pixels: &[u32], w: usize, h: usize, stride: usize) {
        let Some(font) = self.log.font.clone() else { return };
        // read each time, so that edits show
        let hints = snatcher::hints::load(self.cue.parent().unwrap_or(std::path::Path::new(".")));
        let file = self.script_file.filter(|&f| hints.for_file(f).is_some()).or(self.last_place);
        // the first step not done yet; with no conditions, the next one, but only once the story has moved on since
        // the last, so asking again and again can't run ahead of it
        let hint = file.and_then(|f| {
            let asked = match self.hints_shown.get(&f) {
                Some((i, bits)) if *bits == self.story_bits => *i,
                Some((i, _)) => i + 1,
                None => 0,
            };
            self.hints_shown.insert(f, (asked, self.story_bits.clone()));
            let i = hints.next(f, &self.story_bits, |i| self.hints_given.get(&(f, i)).is_some_and(|b| *b != self.story_bits), asked)?;
            self.hints_given.entry((f, i)).or_insert_with(|| self.story_bits.clone());
            Some(hints.for_file(f)?[i].clone())
        });
        self.hints_asked += 1;
        let _ = font;
        self.hint_lines = snatcher::hints::conversation(who, self.hints_asked - 1, hint.as_ref()).into();
        self.hint_armed = false;
        self.hint_printed = 0;
        (self.hint_out, self.hint_back) = (0, snatcher::hints::SLIDE);
        self.hint_mouse_prev = u32::MAX;
        self.shared.log_close.store(false, Ordering::Relaxed);
        self.shared.log_open.store(true, Ordering::Relaxed);
        let _ = (pixels, w, h, stride);
    }

    /// A frame of the hint being shown: its line over the game's picture, and on to the next line once whatever asked for
    /// it has been let go and then a button or a click comes (Esc ends it). The game runs on beneath with no input.
    fn hint_step(&mut self, actions: u32, pixels: &[u32], w: usize, h: usize, stride: usize) {
        let buttons = if self.shared.focused.load(Ordering::Relaxed) { self.shared.mouse_buttons.load(Ordering::Relaxed) } else { 0 };
        let clicked = if self.hint_mouse_prev == u32::MAX { 0 } else { buttons & !self.hint_mouse_prev };
        self.hint_mouse_prev = buttons;
        if self.shared.log_close.swap(false, Ordering::Relaxed) {
            self.hint_lines.clear();
            // back from where it got to, unless it's on its way already
            self.hint_back = self.hint_back.min(self.hint_out);
            self.load_after_talk = false;
        } else if self.hint_out < snatcher::hints::SLIDE && !self.hint_lines.is_empty() {
            // the menu goes first, as it does for the game's own
            let mut frame = self.picture(pixels, w, h, stride, false);
            snatcher::hints::slide(&mut frame, w, h, self.hint_out);
            self.hint_out += 1;
            self.show(&frame, w, h, w);
            self.title_frame = frame;
            return;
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
            _ if self.hint_back > 0 => {
                self.hint_lines.clear();
                let mut frame = self.picture(pixels, w, h, stride, false);
                snatcher::hints::slide(&mut frame, w, h, self.hint_back);
                self.hint_back -= 1;
                self.show(&frame, w, h, w);
                self.title_frame = frame;
            }
            _ => {
                self.hint_lines.clear();
                self.hint_out = 0;
                self.shared.log_open.store(false, Ordering::Relaxed);
                self.show_game(pixels, w, h, stride);
                self.hold_pad = true;
                self.mouse_prev = buttons;
                // the press that ended it is no new one
                self.pause_button = actions & Action::Pause.bit() != 0;
                self.hints_button = actions & Action::Hints.bit() != 0;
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
        if let Some(s) = &mut self.shown_art {
            s.raised = 0;
            match &s.tear {
                Some(t) => s.art.mark_torn(&self.numbers, t, &mut frame),
                None => s.art.mark(&self.numbers, s.up, &mut frame),
            }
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
            let raised = subtitles::raise_picture(&mut frame, w, h);
            if let Some(s) = &mut self.shown_art {
                s.raised = raised;
            }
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
        let saved = self.saved_until.is_some_and(|t| Instant::now() < t);
        let mut frame = self.picture(pixels, w, h, stride, true);
        if let (true, Some(font)) = (saved, &self.log.font) {
            textlog::draw_saved(&mut frame, w, h, font);
        } else if let (Some((text, until)), Some(font)) = (&self.notice, &self.log.font) {
            if Instant::now() < *until {
                textlog::draw_notice(&mut frame, w, h, font, text);
            }
        }
        self.show(&frame, w, h, w);
        self.title_frame = frame;
    }

    fn show(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) {
        {
            let mut v = self.shared.video.lock().unwrap();
            v.w = w;
            v.h = h;
            v.art = self.shown_art.clone();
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
            self.drift = Drift::default();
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
        let now = Instant::now();
        let took = (now - self.next_frame).as_secs_f64();
        self.next_frame = now;
        if self.drift.too_far(took) {
            // the display has changed its rate: keep to the clock until the new one is known
            self.shared.refreshes_per_frame.store(0, Ordering::Relaxed);
        }
    }
}

impl Host for EmuHost {
    fn gpu(&self) -> bool {
        std::env::var("SNATCHER_GPU").as_deref() != Ok("0")
    }

    fn wants_numbers(&self) -> bool {
        let s = self.shared.settings.lock().unwrap();
        !self.arts.is_empty() && s.replacement_art || (!self.pce_arts.is_empty() || !self.pce_moving.is_empty()) && s.graphics == Version::PcEngine || !self.saturn_arts.is_empty() && s.graphics == Version::Saturn
    }

    fn swaps(&mut self, sprites: &Sprites, art: &[u8], lines: &[(Line, Shape, usize)]) -> Vec<Swap> {
        let version = self.shared.settings.lock().unwrap().graphics;
        self.slides.clear();
        self.slides.extend(lines.iter().map(|l| l.0.slide[1]));
        let moving = match version {
            Version::SegaCd => return Vec::new(),
            Version::PcEngine => &mut self.pce_moving,
            Version::Saturn => &mut self.saturn_moving,
        };
        // the background as it was last time, as this one's isn't known yet, in this one's light
        let now = &lines[70].0.colours;
        let behind = self.shown_art.as_ref().filter(|s| !s.art.same && !self.arts.iter().any(|a| Arc::ptr_eq(a, &s.art))).filter(|s| s.art.fits(now)).map(|s| s.art.fade(now));
        moving.find(sprites, art, lines, behind)
    }

    fn numbers(&mut self, numbers: &[u8], colours: &[u32; 64]) {
        self.numbers.clear();
        self.numbers.extend_from_slice(numbers);
        let last = self.shown_art.take().map(|s| s.art);
        let (own, version) = {
            let s = self.shared.settings.lock().unwrap();
            (s.replacement_art, s.graphics)
        };
        let theirs = match version {
            Version::SegaCd => None,
            Version::PcEngine => Some(&self.pce_arts),
            Version::Saturn => Some(&self.saturn_arts),
        };
        let scrolls = || match version {
            Version::SegaCd => None,
            Version::PcEngine => {
                let sign = self.pce_sign.as_ref().and_then(|s| s.find(numbers));
                sign.or_else(|| self.pce_sky.as_ref()?.find(numbers, &self.slides))
            }
            Version::Saturn => self.saturn_street.as_ref()?.find(numbers),
        };
        let last_in = |all: &[Arc<art::Art>]| last.clone().filter(|l| all.iter().any(|a| Arc::ptr_eq(a, l)));
        let found = Some(&self.arts).filter(|_| own).and_then(|all| art::find(all, last_in(all).as_ref(), numbers, colours));
        // the other version's own colours can't be told for a scene in quite others, such as the greys of a memory
        let found = found.or_else(|| theirs.and_then(|all| art::find(all, last_in(all).as_ref(), numbers, colours)).or_else(scrolls).filter(|(a, _)| a.fits(colours)));
        self.shown_art = found.map(|(a, up)| art::Shown { fade: a.fade(colours), art: a, up, raised: 0, tear: None }).or_else(|| {
            let (a, tear) = art::find_torn(theirs?, numbers, colours)?;
            Some(art::Shown { fade: a.fade(colours), art: a, up: 0, raised: 0, tear: Some(tear) })
        });
    }

    fn drawn_by(&mut self, who: Result<String, String>) {
        if let Some((_, _, f)) = &mut self.stats {
            let _ = std::io::Write::write_fmt(f, format_args!("drawn by {}\n", who.unwrap_or_else(|e| format!("the processor: {e}"))));
        }
    }

    fn frame(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) {
        if !self.wants_numbers() {
            self.shown_art = None;
        }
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
            (self.hint_out, self.hint_back) = (0, snatcher::hints::SLIDE);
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
        if !self.hint_lines.is_empty() || self.hint_out > 0 {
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

    fn inspect(&mut self, m: &mut Machine) {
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
            self.hint_out = 0;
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
        self.story_bits.clear();
        self.story_bits.extend_from_slice(&m.prg_ram[snatcher::hints::BITS_AT..][..snatcher::hints::BITS_LEN]);
        // HINT and THINK in the menus, once there are hints to give
        m.hint_menus = self.cue.parent().is_some_and(snatcher::hints::there);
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
        if !self.in_play {
            // the title screen, a load, or one of the script's overlay scenes: hints start again from the first step
            self.hints_shown.clear();
            self.hints_given.clear();
        }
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
        m.stage.smooth_fades = s.smooth_fades;
        if let Some((music, arts, sign, sky, moving)) = self.pce_loading.as_ref().and_then(|l| l.try_recv().ok()) {
            m.audio.pce = Some(Box::new(music));
            self.pce_arts = arts;
            self.pce_sign = sign;
            self.pce_sky = sky;
            self.pce_moving = moving;
            self.pce_loading = None;
        }
        if let Some((arts, street, moving)) = self.saturn_loading.as_ref().and_then(|l| l.try_recv().ok()) {
            self.saturn_arts = arts;
            self.saturn_street = street;
            self.saturn_moving = moving;
            self.saturn_loading = None;
        }
        m.audio.pce_on = s.music == Version::PcEngine;
        // asked here rather than remembered from the last attempt: the settings can say at once what a slot will do
        self.auto_save_no_slot = m.brm.auto_save_slot(m.auto_save_slot).is_none();
        self.auto_save_overwrites = m.brm.auto_save_overwrites(m.auto_save_slot);
        let muted = s.mute_in_background && !self.shared.focused.load(Ordering::Relaxed);
        m.audio.mix.master = if muted { 0.0 } else { Settings::gain(s.master) };
        // what isn't played needn't be converted
        m.audio.discard = self.fast_forward || self.quick.is_some();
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

/// Everything but the frame that a shown picture depends on: the frame's size and the window's, and the settings.
type Look = (usize, usize, usize, usize, snatcher::settings::Scale, snatcher::settings::Filter, u32, u32, snatcher::settings::Cable, snatcher::settings::Border);

struct App {
    shared: Arc<Shared>,
    pause_on_focus_loss: bool,
    start_fullscreen: bool,
    /// whether the window's been told to show the pointer
    cursor_shown: bool,
    /// where the pointer was last seen, and when it last did anything
    pointer_at: (f64, f64),
    pointer_active: Instant,
    alt: bool,
    frame: Vec<u32>,
    /// the frame before, and how it was shown: when nothing's changed, OpenGL has the result already
    last_frame: Vec<u32>,
    /// the replaced background in each
    art: Option<art::Shown>,
    last_art: Option<art::Shown>,
    art_painter: art::Painter,
    /// the picture without the marks, and with the background in it for the filters that work from its lines
    plain: Vec<u32>,
    shown: Option<Look>,
    window: Option<Rc<Window>>,
    /// the way to draw, if OpenGL is there (3.3, or ES 3 on Android); `surface` otherwise
    gl: Option<GlPresenter>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    window_buffer: Vec<u32>,
    /// the border, drawn for this window size, picture placement and style, and whether it's new since last shown
    border_buffer: Vec<u32>,
    border_size: (usize, usize, picture::Rect, snatcher::settings::Border),
    border_new: bool,
    /// the disc, for the border's art, opened once it's wanted; and the art last wanted, None if the disc wouldn't give it
    cue: PathBuf,
    border_disc: Option<Disc>,
    border_art: Option<(snatcher::settings::Border, Option<snatcher::borders::Art>)>,
    told_crt_error: bool,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_none() {
            self.take_screen(Screen::open(el, window_attributes()));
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
            // a key that was already down as the window got the focus, such as the Enter that closed a file dialog
            WindowEvent::KeyboardInput { event, is_synthetic: true, .. } if event.state == ElementState::Pressed => {}
            WindowEvent::KeyboardInput { event, .. } => {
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
                        if !event.repeat {
                            self.shared.nav_keys.fetch_or(nav, Ordering::Relaxed);
                        }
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
                let r = {
                    let s = self.shared.settings.lock().unwrap();
                    picture::layout(s.scale, s.border, size.width as usize, size.height as usize)
                };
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
                } else {
                    self.shared.mouse_buttons.fetch_and(!bit, Ordering::Relaxed);
                }
            }
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::Focused(focused) => self.focus(focused),
            _ => {}
        }
    }
}

fn window_attributes() -> WindowAttributes {
    let attrs = Window::default_attributes().with_title("Project Junker").with_inner_size(LogicalSize::new(320 * 3, 224 * 3));
    // Windows takes the icon from the exe's resources; elsewhere it's the picture built in
    #[cfg(windows)]
    let attrs = attrs.with_window_icon(Icon::from_resource(1, None).ok()).with_taskbar_icon(Icon::from_resource(1, None).ok());
    attrs
}

impl App {
    fn focus(&mut self, focused: bool) {
        self.shared.focused.store(focused, Ordering::Relaxed);
        if !focused {
            // key releases won't reach us while another window is active
            self.shared.keys.store(0, Ordering::Relaxed);
            self.shared.nav_keys.store(0, Ordering::Relaxed);
            self.shared.mouse_buttons.store(0, Ordering::Relaxed);
        }
        self.shared.paused.store(!focused && self.pause_on_focus_loss, Ordering::Relaxed);
    }

    /// The player may have gone to another window while the disc was copied: it's for the game to wait then, as if
    /// they'd left it.
    fn look_for_focus(&mut self) {
        if self.window.as_ref().is_some_and(|w| !w.has_focus()) {
            self.focus(false);
        }
    }

    /// The window to play in from now on.
    fn take_screen(&mut self, s: Screen) {
        if let Some(e) = &s.problem {
            self.report_gl_problem(&format!("no OpenGL: {}", e));
        }
        (self.gl, self.surface, self.window) = (s.gl, s.surface, Some(s.window));
        if self.start_fullscreen {
            self.set_fullscreen(true);
        }
    }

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
        let Some(win) = &self.window else { return };
        let size = win.inner_size();
        let (Some(dw), Some(dh)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        // copy the picture and let go: the game thread needs this lock to deliver its next frame
        let (w, h) = {
            let v = self.shared.video.lock().unwrap();
            std::mem::swap(&mut self.frame, &mut self.last_frame);
            self.frame.clear();
            self.frame.extend_from_slice(&v.pixels);
            std::mem::swap(&mut self.art, &mut self.last_art);
            self.art = v.art.clone();
            (v.w, v.h)
        };
        let (scale, filter, brightness, scanlines, cable, style) = {
            let s = self.shared.settings.lock().unwrap();
            (s.scale, s.filter, s.brightness, s.scanlines, s.cable, s.border)
        };
        let by_lines = matches!(filter, snatcher::settings::Filter::Crt | snatcher::settings::Filter::Scanlines);
        self.plain.clear();
        self.plain.extend_from_slice(&self.frame);
        if let Some(a) = &self.art {
            if by_lines && (w, h) == (snatcher::stage::W, snatcher::stage::H) {
                self.art_painter.paint_small(&mut self.plain, a);
            }
            art::unmark(&mut self.plain);
        }
        let art = self.art.as_ref().filter(|_| !by_lines);
        let (dw_u, dh_u) = (dw.get() as usize, dh.get() as usize);
        let around = picture::layout(scale, style, dw_u, dh_u);
        let bordered = style != snatcher::settings::Border::Off && (around.w < dw_u || around.h < dh_u);
        if bordered && self.border_size != (dw_u, dh_u, around, style) {
            if self.border_art.as_ref().is_none_or(|a| a.0 != style) {
                if self.border_disc.is_none() {
                    self.border_disc = Disc::open(&self.cue).ok();
                }
                self.border_art = Some((style, self.border_disc.as_ref().and_then(|d| snatcher::borders::Art::from_disc(d, style))));
            }
            self.border_buffer.clear();
            self.border_buffer.resize(dw_u * dh_u, 0);
            if let Some((_, Some(art))) = &self.border_art {
                art.draw(&mut self.border_buffer, dw_u, dh_u, around);
            }
            self.border_size = (dw_u, dh_u, around, style);
            self.border_new = true;
        }
        if let Some(gl) = &mut self.gl {
            let look = (w, h, dw_u, dh_u, scale, filter, brightness, scanlines, cable, style);
            // the aerial cable's picture is never still, whatever it shows
            let unsteady = filter == snatcher::settings::Filter::Crt && cable == snatcher::settings::Cable::Rf;
            let fresh = unsteady || self.shown != Some(look) || self.frame != self.last_frame || self.art != self.last_art;
            self.shown = Some(look);
            gl.cable = cable.shader_value();
            let crt_drawn = filter == snatcher::settings::Filter::Crt && w > 0 && h > 0 && around.w > 0 && around.h > 0 && gl.crt_ready() && gl.show_crt(&self.plain, fresh, w, h, around, dw_u, dh_u, brightness, bordered.then_some((&self.border_buffer[..], self.border_new)));
            // what's drawn without the CRT's shaders doesn't give them the new border
            self.border_new &= !(crt_drawn && bordered);
            if !crt_drawn {
                if fresh {
                    self.window_buffer.resize(dw_u * dh_u, 0);
                    picture::render(&mut self.window_buffer, dw_u, dh_u, &self.plain, w, h, around, filter, brightness, scanlines);
                    if let Some(a) = art {
                        self.art_painter.paint(&mut self.window_buffer, dw_u, around, &self.frame, a, brightness);
                    }
                    if bordered {
                        copy_border(&mut self.window_buffer, &self.border_buffer, dw_u, around);
                    }
                }
                gl.show_buffer(fresh.then_some(&self.window_buffer[..]), dw_u, dh_u);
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
        picture::render(&mut buf, dw_u, dh_u, &self.plain, w, h, around, filter, brightness, scanlines);
        if let Some(a) = art {
            self.art_painter.paint(&mut buf, dw_u, around, &self.frame, a, brightness);
        }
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

/// The program's own folder, and the disc images to try: the one given, or those there or in the current folder.
fn find_images() -> (PathBuf, Vec<PathBuf>) {
    let dir = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_path_buf())).unwrap_or_else(|| PathBuf::from("."));
    let images = match std::env::args_os().nth(1) {
        Some(a) => vec![PathBuf::from(a)],
        None => [Path::new("."), &dir].iter().flat_map(|d| snatcher::disc::find_images(d)).collect(),
    };
    (dir, images)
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
    let event_loop = EventLoop::<()>::with_user_event().build().expect("event loop");
    let (dir, images) = find_images();
    start(images, dir, event_loop, Box::new(snatcher::no_disc::ask_with_dialog));
}

/// What the window is for: asking for the disc, until there's one, and then the game.
struct Stages {
    no_disc: Option<NoDisc>,
    game: Option<(App, Option<cpal::Stream>)>,
    /// for as long as there's no game, and what was held on them
    pads: Option<Pads>,
    held: u32,
    proxy: EventLoopProxy<()>,
}

impl Stages {
    fn now(&mut self) -> &mut dyn ApplicationHandler {
        match &mut self.game {
            Some((app, _)) => app,
            None => self.no_disc.as_mut().expect("one or the other"),
        }
    }
}

impl ApplicationHandler for Stages {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        self.now().resumed(el);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, e: ()) {
        self.now().user_event(el, e);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, ev: WindowEvent) {
        self.now().window_event(el, id, ev);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.now().about_to_wait(el);
        if let (Some(n), Some(p)) = (&mut self.no_disc, &mut self.pads) {
            let nav = pad_nav(p.read());
            let new = nav & !std::mem::replace(&mut self.held, nav);
            if new & NAV_CONFIRM != 0 {
                n.pad_confirm();
            }
            el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(16)));
        }
        // on Android it waits for the app to be back on the screen
        let Some(n) = self.no_disc.as_mut().filter(|n| n.screen.is_some()) else { return };
        let Some(image) = n.ready.take() else { return };
        match Disc::open(&image) {
            Ok(disc) => {
                let screen = n.screen.take().expect("just looked");
                self.no_disc = None;
                self.pads = None;
                let (mut app, stream) = begin(image, disc, self.proxy.clone());
                el.set_control_flow(ControlFlow::Wait);
                app.take_screen(screen);
                app.look_for_focus();
                self.game = Some((app, stream));
            }
            Err(e) => n.problem(format!("CAN'T READ {}: {e}", image.display())),
        }
    }
}

/// The game from the first of `images` that opens and is the right disc, in a window of `event_loop`'s, until the window
/// closes. If none is, the player is asked for one with `ask`, to go in `dir`.
pub fn start(images: Vec<PathBuf>, dir: PathBuf, event_loop: EventLoop<()>, ask: Box<dyn Fn()>) {
    let proxy = event_loop.create_proxy();
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut stages = Stages { no_disc: None, game: None, pads: None, held: u32::MAX, proxy: proxy.clone() };
    snatcher::no_disc::clear_up(&dir);
    // one that can't be read is likelier to be what the player needs to know of than another version's
    let (mut unread, mut other) = (None, None);
    let not_usa = |image: &Path| format!("{} ISN'T THE USA VERSION OF SNATCHER.", image.display());
    for image in images {
        match Disc::open(&image) {
            Ok(disc) if !disc.is_snatcher_usa() => other = Some(not_usa(&image)),
            Ok(disc) => {
                stages.game = Some(begin(image, disc, proxy));
                break;
            }
            // the PC Engine's has no files that can be listed
            Err(_) if Disc::open_tracks(&image).is_ok_and(|d| snatcher::pce_music::PceMusic::load(&d).is_some()) => other = Some(not_usa(&image)),
            Err(e) => unread = unread.or(Some(format!("CAN'T READ {}: {e}", image.display()))),
        }
    }
    if stages.game.is_none() {
        let problem = unread.or(other).unwrap_or("NO DISC IMAGE FOUND.".into());
        stages.no_disc = Some(NoDisc::new(dir, problem, window_attributes(), ask));
        stages.pads = Pads::new();
    }
    let _ = event_loop.run_app(&mut stages);
    // the sound stops here; the window and its OpenGL go with the process, as the display they belong to is gone already
    if let Some((_, stream)) = &mut stages.game {
        drop(stream.take());
    }
    std::process::exit(0);
}

/// Starts the game from the disc at `cue`: its threads, and what shows it and takes the player's input. The sound plays
/// for as long as the stream is kept.
fn begin(cue: PathBuf, disc: Disc, proxy: EventLoopProxy<()>) -> (App, Option<cpal::Stream>) {
    let t0 = Instant::now();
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

    let shared = Arc::new(Shared {
        video: Mutex::new(Video::default()),
        keys: AtomicU32::new(0),
        mouse_at: AtomicU32::new(0),
        mouse_buttons: AtomicU32::new(0),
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
    let (send, pce_loading) = std::sync::mpsc::channel();
    let game = cue.clone();
    // a second or so: not worth holding up the start for
    std::thread::spawn(move || {
        if let (Some((pce, music)), Ok(own)) = (snatcher::pce_scenes::find(&game), Disc::open(&game)) {
            let _ = send.send((music, snatcher::pce_scenes::backgrounds(&own, &pce), Sign::load(&own, &pce), Sky::load(&own, &pce), Moving::load(&own, &pce)));
        }
    });
    let (send, saturn_loading) = std::sync::mpsc::channel();
    let game = cue.clone();
    std::thread::spawn(move || {
        if let (Some(saturn), Ok(own)) = (Saturn::find(&game), Disc::open(&game)) {
            let _ = send.send((saturn.backgrounds(&own), saturn.street(&own), saturn.moving(&own)));
        }
    });
    std::thread::Builder::new()
        .name("game".into())
        .stack_size(16 << 20)
        .spawn(move || {
            let host = Box::new(EmuHost { shared: sh, proxy, save_path, next_frame: Instant::now(), last_vsync: 0, drift: Drift::default(), arts: art::load(&cue_for_host.with_file_name("art")), shown_art: None, pce_loading: Some(pce_loading), pce_arts: Vec::new(), pce_sign: None, pce_sky: None, slides: Vec::new(), pce_moving: Moving::default(), saturn_loading: Some(saturn_loading), saturn_arts: Vec::new(), saturn_street: None, saturn_moving: Moving::default(), numbers: Vec::new(), pad: 0, hold_pad: false, log_button: false, settings_button: false, pause_button: false, pause_after_start: false, in_play: false, log: TextLog::default(), settings: settings_for_host, screen: None, nav_prev: 0, pad_prev: 0, nav_repeat: [Repeat { held: 0 }, Repeat { held: 0 }, Repeat { held: 0 }, Repeat { held: 0 }], title: TitleMenu::default(), title_frame: Vec::new(), stats, pads: Pads::new(), fast_forward: false, shots: 0, shake: 0, auto_save_no_slot: false, auto_save_overwrites: false, auto_mark_seen: None, saved_until: None, notice: None, quick: None, quick_frames: 0, load_menu: None, load_asked: false, load_after_talk: false, load_talks: 0, save_files: [(false, None); 4], load_armed: false, load_prev: (0, 0), load_pointer: (0, 0), subs, subs_cd, cd_pos: None, sub_tracker: Tracker::default(), sub_check: 0, last_spoken: None, hints: MenuHints::default(), save_places: [None; 4], blaster_out: false, fast_forward_speed, clicks: VecDeque::new(), mouse_prev: 0, menu_cursor: 0, menu_list: false, save_screen: None, save_target: None, pointer_seen: (0, 0), text_waiting: false, grid: None, grid_target: None, script_file: None, last_place: None, hints_shown: Default::default(), hints_given: Default::default(), story_bits: Vec::new(), hints_button: false, hints_asked: 0, hint_lines: Default::default(), hint_printed: 0, hint_out: 0, hint_back: 0, spinner: Default::default(), spin_t: 0, hint_armed: false, hint_mouse_prev: u32::MAX, hint_asked: None, metal_gear_here: true, cue: cue_for_host });
            sched::run(machine, host);
        })
        .expect("game thread");

    let app = App { shared, pause_on_focus_loss, start_fullscreen, cursor_shown: true, pointer_at: (0.0, 0.0), pointer_active: Instant::now(), alt: false, frame: Vec::new(), last_frame: Vec::new(), art: None, last_art: None, art_painter: Default::default(), plain: Vec::new(), shown: None, window: None, gl: None, surface: None, window_buffer: Vec::new(), border_buffer: Vec::new(), border_size: (0, 0, picture::Rect { x: 0, y: 0, w: 0, h: 0 }, snatcher::settings::Border::Off), border_new: false, cue: cue.clone(), border_disc: None, border_art: None, told_crt_error: false };
    (app, stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A virtual gamepad through SDL: found when plugged in, every input mapped, forgotten when unplugged.
    #[test]
    fn controller_inputs_reach_the_pad() {
        // as the window's thread does while there's no game, before the game's own
        std::thread::spawn(|| Pads::new().expect("SDL").read()).join().unwrap();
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
    fn a_display_that_changes_its_rate_is_noticed_and_one_that_fits_never_is() {
        let run = |took: &dyn Fn(u32) -> f64, frames| {
            let mut d = Drift::default();
            (0..frames).find(|&n| d.too_far(took(n)))
        };
        // 60 Hz, steady, and with every other frame late by most of a refresh
        assert_eq!(run(&|_| 1.0 / 60.0, 200_000), None);
        assert_eq!(run(&|n| if n % 2 == 0 { 0.030 } else { 0.0034 }, 200_000), None);
        // to 165 Hz, and from 120 Hz to 60
        assert!(run(&|_| 1.0 / 165.0, 100).is_some_and(|n| n < 6));
        assert!(run(&|_| 1.0 / 30.0, 100).is_some_and(|n| n < 7));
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
