//! Everything the player can change, kept in snatcher.ini next to the disc image.

use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scale {
    /// 4:3, as large as fits
    Fit,
    /// fills the screen whatever its shape
    Stretch,
}

/// What fills the window beside a 4:3 picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Border {
    /// black
    Off,
    /// the Snatcher blueprint with the logo; these are all from the disc: see `borders`
    Blueprint,
    /// Jamie and Gillian in the intro
    Jamie,
    /// Mika
    Mika,
    /// Katrina
    Katrina,
    /// Metal Gear Mk-II
    MetalGear,
}

/// Which version of the game something comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Version {
    SegaCd,
    PcEngine,
    /// its graphics only
    Saturn,
}

/// What the CRT filter's console is plugged into the TV with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cable {
    Rf,
    Composite,
    SVideo,
    Rgb,
    /// the game as seen on a TV programme, from a studio through the antenna
    TvShow,
}

impl Cable {
    /// The number the shaders know it by.
    pub fn shader_value(self) -> f32 {
        match self {
            Cable::Rf => 0.0,
            Cable::Composite => 1.0,
            Cable::SVideo => 2.0,
            Cable::Rgb => 3.0,
            Cable::TvShow => 4.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    None,
    Smooth,
    Scanlines,
    Crt,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextSpeed {
    Slow,
    Normal,
    Fast,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AutoAdvance {
    Off,
    Slow,
    Normal,
    Fast,
}

/// What can be bound. The first eight bits are the console pad's, in the game's order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    /// the pad's B
    Cancel,
    /// the pad's C
    Select,
    /// the pad's A
    Blaster,
    Start,
    Log,
    FastForward,
    Settings,
    Pause,
    Hints,
}

/// How many actions there are.
pub const N_ACTIONS: usize = 13;

pub const ACTIONS: [Action; N_ACTIONS] =
    [Action::Up, Action::Down, Action::Left, Action::Right, Action::Select, Action::Cancel, Action::Blaster, Action::Start, Action::Pause, Action::Log, Action::Hints, Action::FastForward, Action::Settings];

impl Action {
    pub fn index(self) -> usize {
        self as usize
    }
    pub fn bit(self) -> u32 {
        1 << self as u32
    }
    pub fn label(self) -> &'static str {
        match self {
            Action::Up => "Up",
            Action::Down => "Down",
            Action::Left => "Left",
            Action::Right => "Right",
            Action::Cancel => "Cancel",
            Action::Select => "Select / shoot",
            Action::Blaster => "Draw blaster",
            Action::Start => "Start",
            Action::Log => "Dialogue log",
            Action::FastForward => "Fast-forward",
            Action::Settings => "Settings",
            Action::Pause => "Pause",
            Action::Hints => "Hints",
        }
    }
    fn ini_name(self) -> &'static str {
        match self {
            Action::Up => "up",
            Action::Down => "down",
            Action::Left => "left",
            Action::Right => "right",
            Action::Cancel => "cancel",
            Action::Select => "select",
            Action::Blaster => "blaster",
            Action::Start => "start",
            Action::Log => "log",
            Action::FastForward => "fast_forward",
            Action::Settings => "settings",
            Action::Pause => "pause",
            Action::Hints => "hints",
        }
    }
}

/// In `Action` order.
pub const DEFAULT_KEYS: [&str; N_ACTIONS] = ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "KeyX", "KeyC", "KeyZ", "Enter", "KeyL", "Tab", "F1", "KeyP", "KeyH"];
pub const DEFAULT_PADS: [&str; N_ACTIONS] = ["DpadUp", "DpadDown", "DpadLeft", "DpadRight", "East", "South", "West", "Start", "LeftShoulder", "RightTrigger", "Back", "Start", "RightShoulder"];
/// The defaults before `pad_layout = 2`. A file with exactly these, and no `pad_layout`, never chose them, so it gets the new ones.
/// (Hints came later: its default is there for the comparison.)
const FIRST_DEFAULT_PADS: [&str; N_ACTIONS] = ["DpadUp", "DpadDown", "DpadLeft", "DpadRight", "East", "West", "South", "Start", "Back", "RightTrigger", "None", "Start", "RightShoulder"];

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    // set in the file only
    pub load_speed: u32,
    pub pause_on_focus_loss: bool,
    pub fast_forward_speed: u32,
    pub follow_display: bool,
    // picture
    pub scale: Scale,
    /// what goes in place of black bars round the picture
    pub border: Border,
    pub filter: Filter,
    /// percent
    pub brightness: u32,
    /// percent: how dark the gaps between the Scanlines filter's lines are
    pub scanlines: u32,
    pub cable: Cable,
    /// draw what lies between the steps of the game's fades
    pub smooth_fades: bool,
    pub replacement_art: bool,
    /// the PC Engine's need the player's disc of it
    pub graphics: Version,
    pub music: Version,
    pub fullscreen: bool,
    // sound, 0 to 10
    pub master: u32,
    pub cd_music: u32,
    pub fm_psg: u32,
    pub pcm: u32,
    pub output_filter: bool,
    pub mono: bool,
    pub mute_in_background: bool,
    // game
    pub text_speed: TextSpeed,
    /// shooting sections by the mouse, as with the light gun
    pub auto_advance: AutoAdvance,
    /// 1 to 4, or 0 for the last one free
    pub auto_save_slot: u32,
    pub mouse_aim: bool,
    pub rumble: bool,
    /// lines for the voices, from subtitles.tsv beside the disc image
    pub subtitles: bool,
    /// subtitles at twice the size
    pub large_subtitles: bool,
    /// a dark box behind them
    pub subtitle_box: bool,
    /// menu items that have nothing new to say are dimmed
    pub dim_used_commands: bool,
    // controls, in `Action` order
    pub keys: [String; N_ACTIONS],
    pub pads: [String; N_ACTIONS],
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            load_speed: 4,
            pause_on_focus_loss: true,
            fast_forward_speed: 8,
            follow_display: true,
            scale: Scale::Fit,
            border: Border::Off,
            filter: Filter::None,
            brightness: 100,
            scanlines: 55,
            cable: Cable::Composite,
            smooth_fades: false,
            replacement_art: true,
            graphics: Version::SegaCd,
            music: Version::SegaCd,
            fullscreen: false,
            master: 10,
            cd_music: 10,
            fm_psg: 10,
            pcm: 10,
            output_filter: true,
            mono: false,
            mute_in_background: false,
            text_speed: TextSpeed::Normal,
            auto_advance: AutoAdvance::Off,
            auto_save_slot: 0,
            mouse_aim: false,
            rumble: true,
            // on where they're built in
            subtitles: !crate::subtitles::BUILT_IN.is_empty(),
            large_subtitles: false,
            subtitle_box: false,
            dim_used_commands: true,
            keys: DEFAULT_KEYS.map(String::from),
            pads: DEFAULT_PADS.map(String::from),
        }
    }
}

fn border_name(b: Border) -> &'static str {
    match b {
        Border::Off => "off",
        Border::Blueprint => "blueprint",
        Border::Jamie => "jamie",
        Border::Mika => "mika",
        Border::Katrina => "katrina",
        Border::MetalGear => "metal_gear",
    }
}

fn scale_name(s: Scale) -> &'static str {
    match s {
        Scale::Fit => "fit",
        Scale::Stretch => "stretch",
    }
}
fn version_name(v: Version) -> &'static str {
    match v {
        Version::SegaCd => "sega-cd",
        Version::PcEngine => "pc-engine",
        Version::Saturn => "saturn",
    }
}
fn cable_name(c: Cable) -> &'static str {
    match c {
        Cable::Rf => "rf",
        Cable::Composite => "composite",
        Cable::SVideo => "s-video",
        Cable::Rgb => "rgb",
        Cable::TvShow => "tv-show",
    }
}
fn filter_name(f: Filter) -> &'static str {
    match f {
        Filter::None => "none",
        Filter::Smooth => "smooth",
        Filter::Scanlines => "scanlines",
        Filter::Crt => "crt",
    }
}
fn auto_name(a: AutoAdvance) -> &'static str {
    match a {
        AutoAdvance::Off => "off",
        AutoAdvance::Slow => "slow",
        AutoAdvance::Normal => "normal",
        AutoAdvance::Fast => "fast",
    }
}
fn text_name(t: TextSpeed) -> &'static str {
    match t {
        TextSpeed::Slow => "slow",
        TextSpeed::Normal => "normal",
        TextSpeed::Fast => "fast",
    }
}

impl Settings {
    /// Anything missing or unreadable keeps its default.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        let mut pad_layout = 1;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let num = |cur: u32, lo: u32, hi: u32| v.parse().unwrap_or(cur).clamp(lo, hi);
            match k {
                "pad_layout" => pad_layout = v.parse().unwrap_or(pad_layout),
                "load_speed" => s.load_speed = num(s.load_speed, 1, 16),
                "pause_on_focus_loss" => s.pause_on_focus_loss = v.parse().unwrap_or(s.pause_on_focus_loss),
                "fast_forward_speed" => s.fast_forward_speed = num(s.fast_forward_speed, 2, 32),
                "follow_display" => s.follow_display = v.parse().unwrap_or(s.follow_display),
                "border" => {
                    s.border = match v {
                        "blueprint" => Border::Blueprint,
                        "jamie" => Border::Jamie,
                        "mika" => Border::Mika,
                        "katrina" => Border::Katrina,
                        "metal_gear" => Border::MetalGear,
                        _ => Border::Off,
                    }
                }
                "scale" => {
                    s.scale = match v {
                        "stretch" => Scale::Stretch,
                        // there was a sharp once, which was never quite 4:3
                        "fit" | "sharp" => Scale::Fit,
                        _ => s.scale,
                    }
                }
                "filter" => {
                    s.filter = match v {
                        // there was a pixel art filter once, smooth with the edges rounded off first
                        "smooth" | "pixel_art" => Filter::Smooth,
                        "scanlines" => Filter::Scanlines,
                        "crt" => Filter::Crt,
                        "none" => Filter::None,
                        _ => s.filter,
                    }
                }
                "brightness" => s.brightness = num(s.brightness, 50, 150),
                "scanlines" => s.scanlines = num(s.scanlines, 0, 100),
                "cable" => {
                    s.cable = match v {
                        "rf" => Cable::Rf,
                        "composite" => Cable::Composite,
                        "s-video" => Cable::SVideo,
                        "rgb" => Cable::Rgb,
                        "tv-show" => Cable::TvShow,
                        _ => s.cable,
                    }
                }
                "smooth_fades" => s.smooth_fades = v.parse().unwrap_or(s.smooth_fades),
                "replacement_art" => s.replacement_art = v.parse().unwrap_or(s.replacement_art),
                "graphics" | "music" => {
                    let version = match v {
                        "sega-cd" => Version::SegaCd,
                        "pc-engine" => Version::PcEngine,
                        "saturn" if k == "graphics" => Version::Saturn,
                        _ => continue,
                    };
                    *if k == "music" { &mut s.music } else { &mut s.graphics } = version;
                }
                "fullscreen" => s.fullscreen = v.parse().unwrap_or(s.fullscreen),
                "volume_master" => s.master = num(s.master, 0, 10),
                "volume_cd_music" => s.cd_music = num(s.cd_music, 0, 10),
                "volume_fm_psg" => s.fm_psg = num(s.fm_psg, 0, 10),
                "volume_pcm" => s.pcm = num(s.pcm, 0, 10),
                "output_filter" => s.output_filter = v.parse().unwrap_or(s.output_filter),
                "mono" => s.mono = v.parse().unwrap_or(s.mono),
                "mute_in_background" => s.mute_in_background = v.parse().unwrap_or(s.mute_in_background),
                "mouse_aim" => s.mouse_aim = v.parse().unwrap_or(s.mouse_aim),
                "auto_save_slot" => s.auto_save_slot = num(s.auto_save_slot, 0, 4),
                "rumble" => s.rumble = v.parse().unwrap_or(s.rumble),
                "subtitles" => s.subtitles = v.parse().unwrap_or(s.subtitles),
                "large_subtitles" => s.large_subtitles = v.parse().unwrap_or(s.large_subtitles),
                "subtitle_box" => s.subtitle_box = v.parse().unwrap_or(s.subtitle_box),
                "dim_used_commands" => s.dim_used_commands = v.parse().unwrap_or(s.dim_used_commands),
                "auto_advance" => {
                    s.auto_advance = match v {
                        "off" => AutoAdvance::Off,
                        "slow" => AutoAdvance::Slow,
                        "normal" => AutoAdvance::Normal,
                        "fast" => AutoAdvance::Fast,
                        _ => s.auto_advance,
                    }
                }
                "text_speed" => {
                    s.text_speed = match v {
                        "slow" => TextSpeed::Slow,
                        // there was an instant once: fast is the nearest there is now
                        "fast" | "instant" => TextSpeed::Fast,
                        "normal" => TextSpeed::Normal,
                        _ => s.text_speed,
                    }
                }
                _ => {
                    for a in ACTIONS {
                        if k.strip_prefix("key.") == Some(a.ini_name()) {
                            s.keys[a.index()] = v.to_string();
                        }
                        if k.strip_prefix("pad.") == Some(a.ini_name()) {
                            s.pads[a.index()] = v.to_string();
                        }
                    }
                }
            }
        }
        // the first default for pausing, for a short while
        if pad_layout < 3 && s.pads[Action::Pause.index()] == "RightShoulder" {
            s.pads[Action::Pause.index()] = "Start".to_string();
        }
        if pad_layout < 2 && s.pads == FIRST_DEFAULT_PADS {
            s.pads = DEFAULT_PADS.map(String::from);
        }
        s
    }

    pub fn to_text(&self) -> String {
        let mut o = String::from("# Project Junker settings. Most of these are on the settings screen (F1, or the controller's Back button, which is Create on PlayStation and Minus on Switch).\n# Delete this file to get the defaults back.\n\n");
        o += "# How many times faster than a real CD drive data loads (1 = as on the console).\n";
        o += &format!("load_speed = {}\n", self.load_speed);
        o += "# Stop the game while its window isn't the active one.\n";
        o += &format!("pause_on_focus_loss = {}\n", self.pause_on_focus_loss);
        o += "# How many times normal speed fast-forward runs. Sound is muted meanwhile.\n";
        o += &format!("fast_forward_speed = {}\n", self.fast_forward_speed);
        o += "# Follow the display's refresh when it's a multiple of the game's 59.92 Hz, such as 60, 120 or 240 Hz.\n";
        o += &format!("follow_display = {}\n\n", self.follow_display);
        o += &format!("scale = {}\nborder = {}\nfilter = {}\nbrightness = {}\nscanlines = {}\ncable = {}\nsmooth_fades = {}\nreplacement_art = {}\ngraphics = {}\nfullscreen = {}\n\n", scale_name(self.scale), border_name(self.border), filter_name(self.filter), self.brightness, self.scanlines, cable_name(self.cable), self.smooth_fades, self.replacement_art, version_name(self.graphics), self.fullscreen);
        o += &format!("music = {}\n", version_name(self.music));
        o += &format!("volume_master = {}\nvolume_cd_music = {}\nvolume_fm_psg = {}\nvolume_pcm = {}\n", self.master, self.cd_music, self.fm_psg, self.pcm);
        o += &format!("output_filter = {}\nmono = {}\nmute_in_background = {}\n\n", self.output_filter, self.mono, self.mute_in_background);
        o += &format!("text_speed = {}\nauto_advance = {}\nauto_save_slot = {}\nmouse_aim = {}\nrumble = {}\nsubtitles = {}\nlarge_subtitles = {}\nsubtitle_box = {}\ndim_used_commands = {}\n\n", text_name(self.text_speed), auto_name(self.auto_advance), self.auto_save_slot, self.mouse_aim, self.rumble, self.subtitles, self.large_subtitles, self.subtitle_box, self.dim_used_commands);
        for a in ACTIONS {
            o += &format!("key.{} = {}\n", a.ini_name(), self.keys[a.index()]);
        }
        o += "\npad_layout = 3\n";
        for a in ACTIONS {
            o += &format!("pad.{} = {}\n", a.ini_name(), self.pads[a.index()]);
        }
        o
    }

    /// Reads the file, writing one with the defaults if there is none. A file with settings no longer used (an older
    /// version's) is written again without them.
    pub fn load(path: &Path) -> Settings {
        match std::fs::read_to_string(path) {
            Ok(t) => {
                let s = Settings::parse(&t);
                if !Settings::stale_keys(&t).is_empty() {
                    s.save(path);
                }
                s
            }
            Err(_) => {
                let s = Settings::default();
                s.save(path);
                s
            }
        }
    }

    /// The keys in the text that this version doesn't write.
    fn stale_keys(text: &str) -> Vec<String> {
        let key = |l: &str| l.split_once('=').map(|(k, _)| k.trim().to_string()).filter(|_| !l.trim_start().starts_with('#'));
        let known: Vec<String> = Settings::default().to_text().lines().filter_map(key).collect();
        text.lines().filter_map(key).filter(|k| !known.contains(k)).collect()
    }

    pub fn save(&self, path: &Path) {
        let _ = std::fs::write(path, self.to_text());
    }

    /// Sound gain for a 0 to 10 setting: 10 is unchanged, and steps sound roughly even.
    pub fn gain(v: u32) -> f32 {
        let x = v as f32 / 10.0;
        x * x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_survives_a_round_trip() {
        let mut s = Settings::default();
        s.scale = Scale::Stretch;
        s.filter = Filter::Crt;
        s.brightness = 120;
        s.fullscreen = true;
        s.smooth_fades = true;
        s.replacement_art = false;
        s.graphics = Version::Saturn;
        s.music = Version::PcEngine;
        s.master = 7;
        s.cd_music = 0;
        s.fm_psg = 3;
        s.pcm = 9;
        s.output_filter = false;
        s.mono = true;
        s.mute_in_background = true;
        s.text_speed = TextSpeed::Slow;
        s.load_speed = 2;
        s.keys[Action::Log.index()] = "KeyJ".into();
        s.pads[Action::Blaster.index()] = "North".into();
        assert_eq!(Settings::parse(&s.to_text()), s);
    }

    #[test]
    fn an_old_file_keeps_what_it_has_and_defaults_the_rest() {
        let s = Settings::parse("# comment\nload_speed = 1\npause_on_focus_loss = false\nfast_forward_speed = 900\nfullscreen = maybe\nbrightness = 5\nnonsense\n");
        assert_eq!(s.load_speed, 1);
        assert!(!s.pause_on_focus_loss);
        assert_eq!(s.fast_forward_speed, 32);
        assert!(!s.fullscreen);
        assert_eq!(s.brightness, 50);
        assert_eq!(s.master, 10);
        assert_eq!(s.keys[Action::Up.index()], "ArrowUp");
    }

    #[test]
    fn actions_line_up_with_the_console_pad() {
        // the game reads these bits: up, down, left, right, B, C, A, start
        assert_eq!(Action::Up.bit(), 1);
        assert_eq!(Action::Right.bit(), 8);
        assert_eq!(Action::Cancel.bit(), 16);
        assert_eq!(Action::Select.bit(), 32);
        assert_eq!(Action::Blaster.bit(), 64);
        assert_eq!(Action::Start.bit(), 128);
        assert_eq!(DEFAULT_KEYS[Action::Blaster.index()], "KeyZ");
        assert_eq!(DEFAULT_PADS[Action::Cancel.index()], "East");
        assert_eq!(DEFAULT_PADS[Action::Select.index()], "South");
        assert_eq!(DEFAULT_PADS[Action::Blaster.index()], "West");
        assert_eq!(DEFAULT_PADS[Action::Log.index()], "LeftShoulder");
        assert_eq!(DEFAULT_PADS[Action::Settings.index()], "Back");
        assert_eq!(Settings::gain(10), 1.0);
    }

    #[test]
    fn settings_no_longer_used_are_found() {
        let current = Settings::default().to_text();
        assert!(Settings::stale_keys(&current).is_empty());
        let old = format!("{current}# a comment = with an equals sign\nframe_rate = display\n");
        assert_eq!(Settings::stale_keys(&old), vec!["frame_rate".to_string()]);
    }

    #[test]
    fn a_file_with_the_old_default_buttons_gets_the_new_ones_but_a_choice_stays() {
        let file = |layout: &str, blaster: &str| {
            let mut t = String::from(layout);
            for a in ACTIONS {
                t += &format!("pad.{} = {}\n", a.ini_name(), if a == Action::Blaster { blaster } else { FIRST_DEFAULT_PADS[a.index()] });
            }
            Settings::parse(&t)
        };
        // never touched: moved on
        assert_eq!(file("", "South").pads, DEFAULT_PADS.map(String::from));
        // one button changed by hand: all left alone
        let kept = file("", "North");
        assert_eq!(kept.pads[Action::Blaster.index()], "North");
        assert_eq!(kept.pads[Action::Log.index()], "Back");
        // the old layout picked since: left alone, and still so after saving and loading
        let picked = file("pad_layout = 2\n", "South");
        assert_eq!(picked.pads, FIRST_DEFAULT_PADS.map(String::from));
        assert_eq!(Settings::parse(&picked.to_text()).pads, FIRST_DEFAULT_PADS.map(String::from));
    }

}
