//! The settings screen, drawn over the game in its own font like the dialogue log.

use crate::art;
use crate::settings::{AutoAdvance, Border, Cable, ACTIONS, Action, DEFAULT_KEYS, DEFAULT_PADS, Filter, N_ACTIONS, Scale, Settings, TextSpeed, Version};
use crate::textlog::{Font, VIEW_H, VIEW_W};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Picture,
    Sound,
    Game,
    Controls,
}

const PAGES: [Page; 4] = [Page::Picture, Page::Sound, Page::Game, Page::Controls];

fn page_name(p: Page) -> &'static str {
    match p {
        Page::Picture => "Video",
        Page::Sound => "Audio",
        Page::Game => "Game",
        Page::Controls => "Controls",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    Page,
    Scale,
    Border,
    Filter,
    Brightness,
    Scanlines,
    Cable,
    SmoothFades,
    ReplacementArt,
    Graphics,
    Fullscreen,
    Master,
    Music,
    CdMusic,
    FmPsg,
    Pcm,
    OutputFilter,
    Mono,
    MuteBackground,
    TextSpeed,
    AutoAdvance,
    AutoSaveSlot,
    MouseAim,
    Rumble,
    Subtitles,
    SubtitleSize,
    SubtitleBox,
    DimUsedCommands,
    Bind(Action),
    Reset,
    Close,
}

/// What a press did, for the caller to act on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Press {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
}

#[derive(Default, PartialEq, Eq, Debug)]
pub struct Outcome {
    pub changed: bool,
    pub closed: bool,
}

pub struct SettingsScreen {
    pub page: Page,
    row: usize,
    /// waiting for a key or button to bind to this
    pub capturing: Option<Action>,
    /// another action already used what was just bound, and has been swapped: shown once
    note: Option<String>,
    /// whose names to show for the controller's buttons
    pub pad_style: PadStyle,
    /// no slot can be used for auto-saves: none free, or no room
    pub auto_save_no_slot: bool,
    /// the slot chosen for auto-saves holds a save of the player's, which the next auto-save will replace
    pub auto_save_overwrites: bool,
    /// subtitles are on but there's no transcript to show
    pub subtitles_missing: bool,
    /// there are replacement backgrounds to turn on and off
    pub art: bool,
    /// the player has the PC Engine version's disc too
    pub pce: bool,
    /// and the Saturn version's
    pub saturn: bool,
}

/// The rows of a page as they stand now.
fn rows(p: Page, s: &Settings, art: bool, pce: bool, saturn: bool) -> Vec<Item> {
    items(p, s.filter, s.subtitles, art, pce, saturn)
}

/// The rows of a page. The Filter row comes before the rows that depend on it, so changing it doesn't move the cursor;
/// the subtitle options show only with subtitles on, and come last, for the same reason.
fn items(p: Page, filter: Filter, subtitles: bool, art: bool, pce: bool, saturn: bool) -> Vec<Item> {
    let mut v = vec![Item::Page];
    match p {
        Page::Picture => {
            v.extend([Item::Scale, Item::Border, Item::Filter]);
            match filter {
                Filter::Scanlines => v.push(Item::Scanlines),
                Filter::Crt => v.push(Item::Cable),
                _ => {}
            }
            v.extend([Item::Brightness, Item::SmoothFades]);
            if art {
                v.push(Item::ReplacementArt);
            }
            if pce || saturn {
                v.push(Item::Graphics);
            }
            v.push(Item::Fullscreen);
        },
        Page::Sound => {
            v.extend([Item::Master, Item::CdMusic, Item::FmPsg, Item::Pcm]);
            if pce {
                v.push(Item::Music);
            }
            v.extend([Item::OutputFilter, Item::Mono, Item::MuteBackground]);
        }
        Page::Game => {
            v.extend([Item::TextSpeed, Item::AutoAdvance, Item::AutoSaveSlot, Item::MouseAim, Item::Rumble, Item::DimUsedCommands, Item::Subtitles]);
            if subtitles {
                v.extend([Item::SubtitleSize, Item::SubtitleBox]);
            }
        }
        Page::Controls => v.extend(ACTIONS.map(Item::Bind)),
    }
    v.extend([Item::Reset, Item::Close]);
    v
}

/// Where the rows start, and the column the values start in.
const ROWS_TOP: usize = 18;
const VALUE_X: usize = 128;

/// The rows' spacing: closer when there are many.
fn row_height(n: usize) -> usize {
    if n > 12 { 11 } else { 13 }
}

fn cycle<T: Copy + PartialEq>(list: &[T], cur: T, dir: i32) -> T {
    let i = list.iter().position(|&x| x == cur).unwrap_or(0) as i32;
    list[(i + dir).rem_euclid(list.len() as i32) as usize]
}

/// How a key's name reads on screen: "KeyZ" is Z, "ArrowUp" is Arrow Up.
pub fn key_label(name: &str) -> String {
    if let Some(k) = name.strip_prefix("Key") {
        return k.to_string();
    }
    if let Some(k) = name.strip_prefix("Digit") {
        return k.to_string();
    }
    match name {
        "ArrowUp" => "Up arrow".into(),
        "ArrowDown" => "Down arrow".into(),
        "ArrowLeft" => "Left arrow".into(),
        "ArrowRight" => "Right arrow".into(),
        "None" => "-".into(),
        n => n.to_string(),
    }
}

/// Whose names the controller's buttons go by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PadStyle {
    /// no controller, or one that doesn't say what it is: buttons by where they are
    #[default]
    Generic,
    Xbox360,
    XboxOne,
    Ps3,
    Ps4,
    Ps5,
    Switch,
    GameCube,
}

/// A button's name as it's printed on this kind of controller. The face buttons follow SDL's table of them
/// (`SDL_GetGamepadButtonLabelForFaceStyle`): the names in snatcher.ini are positions, and A isn't in the same one on all.
pub fn pad_label(name: &str, style: PadStyle) -> String {
    use PadStyle::*;
    let sony = matches!(style, Ps3 | Ps4 | Ps5);
    let xbox = matches!(style, Xbox360 | XboxOne);
    let label = match name {
        "South" => match style {
            Generic => "Bottom",
            Switch => "B",
            Ps3 | Ps4 | Ps5 => "Cross",
            _ => "A",
        },
        "East" => match style {
            Generic => "Right",
            Switch => "A",
            GameCube => "X",
            Ps3 | Ps4 | Ps5 => "Circle",
            _ => "B",
        },
        "West" => match style {
            Generic => "Left",
            Switch => "Y",
            GameCube => "B",
            Ps3 | Ps4 | Ps5 => "Square",
            _ => "X",
        },
        "North" => match style {
            Generic => "Top",
            Switch => "X",
            Ps3 | Ps4 | Ps5 => "Triangle",
            _ => "Y",
        },
        "Back" => match style {
            Xbox360 => "Back",
            XboxOne => "View",
            Ps3 => "Select",
            Ps4 => "Share",
            Ps5 => "Create",
            Switch => "Minus",
            _ => "Back",
        },
        "Start" => match style {
            XboxOne => "Menu",
            Ps4 | Ps5 => "Options",
            Switch => "Plus",
            _ => "Start",
        },
        "Guide" => match style {
            _ if sony => "PS",
            _ if xbox => "Xbox",
            Switch => "Home",
            _ => "Guide",
        },
        "DpadUp" => "D-up",
        "DpadDown" => "D-down",
        "DpadLeft" => "D-left",
        "DpadRight" => "D-right",
        "LeftShoulder" => match style {
            _ if xbox => "LB",
            Switch => "L",
            GameCube => "L button",
            _ => "L1",
        },
        "RightShoulder" => match style {
            _ if xbox => "RB",
            Switch => "R",
            GameCube => "Z",
            _ => "R1",
        },
        "LeftTrigger" => match style {
            _ if xbox => "LT",
            Switch => "ZL",
            GameCube => "L",
            _ => "L2",
        },
        "RightTrigger" => match style {
            _ if xbox => "RT",
            Switch => "ZR",
            GameCube => "R",
            _ => "R2",
        },
        "LeftStick" => match style {
            _ if xbox => "LS",
            Switch => "L stick",
            _ => "L3",
        },
        "RightStick" => match style {
            _ if xbox => "RS",
            Switch => "R stick",
            _ => "R3",
        },
        "None" => "-",
        n => n,
    };
    label.to_string()
}

impl Default for SettingsScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl SettingsScreen {
    pub fn new() -> SettingsScreen {
        SettingsScreen { page: Page::Picture, row: 0, capturing: None, note: None, pad_style: PadStyle::default(), auto_save_no_slot: false, auto_save_overwrites: false, subtitles_missing: false, art: false, pce: false, saturn: false }
    }

    /// The row under the pointer at screen (x, y), as `draw` lays the rows out.
    fn row_at(&self, s: &Settings, at: (u8, u8)) -> Option<usize> {
        let (x, y) = (at.0 as usize, at.1 as usize);
        let n = rows(self.page, s, self.art, self.pce, self.saturn).len();
        let (top, rh) = (ROWS_TOP, row_height(n));
        if !(4..VIEW_W - 4).contains(&x) || y + 2 < top {
            return None;
        }
        let i = (y + 2 - top) / rh;
        (i < n).then_some(i)
    }

    /// The pointer moved to `at`: the cursor goes to the row under it. Not while waiting for a key to bind.
    pub fn point(&mut self, s: &Settings, at: (u8, u8)) {
        if self.capturing.is_none() {
            if let Some(i) = self.row_at(s, at) {
                self.row = i;
            }
        }
    }

    /// A click at `at`: with the left button as Confirm on the row under it, with the right as Left (the value back a
    /// step). On the page row, the left button on its `<` goes back a page.
    pub fn click(&mut self, s: &mut Settings, at: (u8, u8), right: bool) -> Outcome {
        if self.capturing.is_some() {
            return Outcome::default();
        }
        let Some(i) = self.row_at(s, at) else { return Outcome::default() };
        self.row = i;
        let back = right || (self.item(s) == Item::Page && (at.0 as usize) < VALUE_X + 8);
        self.press(if back { Press::Left } else { Press::Confirm }, s)
    }

    fn item(&self, s: &Settings) -> Item {
        let list = rows(self.page, s, self.art, self.pce, self.saturn);
        list[self.row.min(list.len() - 1)]
    }

    pub fn press(&mut self, p: Press, s: &mut Settings) -> Outcome {
        let mut o = Outcome::default();
        self.note = None;
        let n = rows(self.page, s, self.art, self.pce, self.saturn).len();
        match p {
            Press::Up => self.row = (self.row + n - 1) % n,
            Press::Down => self.row = (self.row + 1) % n,
            Press::Back => o.closed = true,
            Press::Left | Press::Right => {
                let dir = if p == Press::Left { -1 } else { 1 };
                o.changed = self.adjust(dir, s);
            }
            Press::Confirm => match self.item(s) {
                Item::Close => o.closed = true,
                Item::Reset => {
                    self.reset(s);
                    // the page may have lost a row: stay on this one
                    self.row = rows(self.page, s, self.art, self.pce, self.saturn).iter().position(|&x| x == Item::Reset).unwrap_or(0);
                    o.changed = true;
                }
                Item::Bind(a) => self.capturing = Some(a),
                Item::Page => {
                    self.adjust(1, s);
                }
                _ => o.changed = self.adjust(1, s),
            },
        }
        o
    }

    fn adjust(&mut self, dir: i32, s: &mut Settings) -> bool {
        let step = |v: &mut u32| {
            let nv = (*v as i32 + dir).clamp(0, 10) as u32;
            let ch = nv != *v;
            *v = nv;
            ch
        };
        match self.item(s) {
            Item::Page => {
                self.page = cycle(&PAGES, self.page, dir);
                self.row = 0;
                false
            }
            Item::Scale => {
                s.scale = cycle(&[Scale::Fit, Scale::Stretch], s.scale, dir);
                true
            }
            Item::Border => {
                s.border = cycle(&[Border::Off, Border::Blueprint, Border::Jamie, Border::Mika, Border::Katrina, Border::MetalGear], s.border, dir);
                true
            }
            Item::Filter => {
                s.filter = cycle(&[Filter::None, Filter::Smooth, Filter::Scanlines, Filter::Crt], s.filter, dir);
                true
            }
            Item::Brightness => {
                let nv = (s.brightness as i32 + dir * 10).clamp(50, 150) as u32;
                let ch = nv != s.brightness;
                s.brightness = nv;
                ch
            }
            Item::Cable => {
                s.cable = cycle(&[Cable::Rf, Cable::Composite, Cable::SVideo, Cable::Rgb, Cable::TvShow], s.cable, dir);
                true
            }
            Item::Scanlines => {
                let nv = (s.scanlines as i32 + dir * 5).clamp(0, 100) as u32;
                let ch = nv != s.scanlines;
                s.scanlines = nv;
                ch
            }
            Item::SmoothFades => {
                s.smooth_fades = !s.smooth_fades;
                true
            }
            Item::ReplacementArt => {
                s.replacement_art = !s.replacement_art;
                true
            }
            Item::Graphics => {
                s.graphics = cycle(&self.versions(), self.graphics(s), dir);
                true
            }
            Item::Music => {
                s.music = cycle(&[Version::SegaCd, Version::PcEngine], s.music, dir);
                true
            }
            Item::Fullscreen => {
                s.fullscreen = !s.fullscreen;
                true
            }
            Item::Master => step(&mut s.master),
            Item::CdMusic => step(&mut s.cd_music),
            Item::FmPsg => step(&mut s.fm_psg),
            Item::Pcm => step(&mut s.pcm),
            Item::OutputFilter => {
                s.output_filter = !s.output_filter;
                true
            }
            Item::Mono => {
                s.mono = !s.mono;
                true
            }
            Item::MuteBackground => {
                s.mute_in_background = !s.mute_in_background;
                true
            }
            Item::TextSpeed => {
                s.text_speed = cycle(&[TextSpeed::Slow, TextSpeed::Normal, TextSpeed::Fast], s.text_speed, dir);
                true
            }
            Item::AutoAdvance => {
                s.auto_advance = cycle(&[AutoAdvance::Off, AutoAdvance::Slow, AutoAdvance::Normal, AutoAdvance::Fast], s.auto_advance, dir);
                true
            }
            Item::AutoSaveSlot => {
                s.auto_save_slot = cycle(&[0, 1, 2, 3, 4], s.auto_save_slot, dir);
                true
            }
            Item::MouseAim => {
                s.mouse_aim = !s.mouse_aim;
                true
            }
            Item::Rumble => {
                s.rumble = !s.rumble;
                true
            }
            Item::Subtitles => {
                s.subtitles = !s.subtitles;
                true
            }
            Item::SubtitleSize => {
                s.large_subtitles = !s.large_subtitles;
                true
            }
            Item::SubtitleBox => {
                s.subtitle_box = !s.subtitle_box;
                true
            }
            Item::DimUsedCommands => {
                s.dim_used_commands = !s.dim_used_commands;
                true
            }
            Item::Bind(_) | Item::Reset | Item::Close => false,
        }
    }

    fn reset(&mut self, s: &mut Settings) {
        let d = Settings::default();
        match self.page {
            Page::Picture => {
                s.scale = d.scale;
                s.border = d.border;
                s.filter = d.filter;
                s.brightness = d.brightness;
                s.scanlines = d.scanlines;
                s.cable = d.cable;
                s.smooth_fades = d.smooth_fades;
                s.replacement_art = d.replacement_art;
                s.graphics = d.graphics;
                s.fullscreen = d.fullscreen;
            }
            Page::Sound => {
                s.master = d.master;
                s.cd_music = d.cd_music;
                s.fm_psg = d.fm_psg;
                s.music = d.music;
                s.pcm = d.pcm;
                s.output_filter = d.output_filter;
                s.mono = d.mono;
                s.mute_in_background = d.mute_in_background;
            }
            Page::Game => {
                s.text_speed = d.text_speed;
                s.auto_advance = d.auto_advance;
                s.auto_save_slot = d.auto_save_slot;
                s.mouse_aim = d.mouse_aim;
                s.rumble = d.rumble;
                s.subtitles = d.subtitles;
                s.large_subtitles = d.large_subtitles;
                s.subtitle_box = d.subtitle_box;
                s.dim_used_commands = d.dim_used_commands;
            }
            Page::Controls => {
                s.keys = DEFAULT_KEYS.map(String::from);
                s.pads = DEFAULT_PADS.map(String::from);
            }
        }
    }

    /// What the screen's Confirm is on the controller in use, whatever is bound: see `pad_nav`.
    fn confirm_name(&self) -> String {
        if self.pad_style == PadStyle::Generic { "Confirm".into() } else { pad_label("South", self.pad_style) }
    }

    fn back_name(&self) -> String {
        if self.pad_style == PadStyle::Generic { "Back".into() } else { pad_label("East", self.pad_style) }
    }

    /// A key was pressed while capturing. Returns whether something changed.
    pub fn captured_key(&mut self, name: &str, s: &mut Settings) -> bool {
        let Some(a) = self.capturing.take() else { return false };
        self.note = bind(&mut s.keys, a, name, key_label);
        true
    }

    /// A controller button was pressed while capturing.
    pub fn captured_pad(&mut self, name: &str, s: &mut Settings) -> bool {
        let Some(a) = self.capturing.take() else { return false };
        let style = self.pad_style;
        self.note = bind(&mut s.pads, a, name, |n| pad_label(n, style));
        true
    }

    /// The versions whose graphics there are.
    fn versions(&self) -> Vec<Version> {
        [(Version::SegaCd, true), (Version::PcEngine, self.pce), (Version::Saturn, self.saturn)].iter().filter(|v| v.1).map(|v| v.0).collect()
    }

    /// The one on show: the game's own if the one asked for isn't there.
    fn graphics(&self, s: &Settings) -> Version {
        if self.versions().contains(&s.graphics) { s.graphics } else { Version::SegaCd }
    }

    fn value(&self, it: Item, s: &Settings) -> String {
        let onoff = |b: bool| if b { "On" } else { "Off" }.to_string();
        let version = |v: Version| match v {
            Version::SegaCd => "Sega CD",
            Version::PcEngine => "PC Engine",
            Version::Saturn => "Saturn",
        }.to_string();
        match it {
            Item::Page => format!("< {} >", page_name(self.page)),
            Item::Scale => match s.scale {
                Scale::Fit => "4:3",
                Scale::Stretch => "Stretch",
            }
            .to_string(),
            Item::Filter => match s.filter {
                Filter::None => "None",
                Filter::Smooth => "Smooth",
                Filter::Scanlines => "Scanlines",
                Filter::Crt => "CRT",
            }
            .to_string(),
            Item::Border => match s.border {
                Border::Off => "Off",
                Border::Blueprint => "1",
                Border::Jamie => "2",
                Border::Mika => "3",
                Border::Katrina => "4",
                Border::MetalGear => "5",
            }
            .to_string(),
            Item::Brightness => format!("{}%", s.brightness),
            Item::Scanlines => format!("{}%", s.scanlines),
            Item::Cable => match s.cable {
                Cable::Rf => "RF",
                Cable::Composite => "Composite",
                Cable::SVideo => "S-Video",
                Cable::Rgb => "RGB",
                Cable::TvShow => "TV show",
            }
            .to_string(),
            Item::SmoothFades => onoff(s.smooth_fades),
            Item::ReplacementArt => onoff(s.replacement_art),
            Item::Graphics => version(self.graphics(s)),
            Item::Music => version(s.music),
            Item::Fullscreen => onoff(s.fullscreen),
            Item::Master => format!("{}", s.master),
            Item::CdMusic => format!("{}", s.cd_music),
            Item::FmPsg => format!("{}", s.fm_psg),
            Item::Pcm => format!("{}", s.pcm),
            Item::OutputFilter => onoff(s.output_filter),
            Item::Mono => if s.mono { "Mono" } else { "Stereo" }.to_string(),
            Item::MuteBackground => onoff(s.mute_in_background),
            Item::TextSpeed => match s.text_speed {
                TextSpeed::Slow => "Slow",
                TextSpeed::Normal => "Normal",
                TextSpeed::Fast => "Fast",
            }
            .to_string(),
            Item::AutoAdvance => match s.auto_advance {
                AutoAdvance::Off => "Off",
                AutoAdvance::Slow => "Slow",
                AutoAdvance::Normal => "Normal",
                AutoAdvance::Fast => "Fast",
            }
            .to_string(),
            Item::AutoSaveSlot => match s.auto_save_slot {
                0 if self.auto_save_no_slot => "None free".to_string(),
                0 => "Last free".to_string(),
                n if self.auto_save_overwrites => format!("{} (overwrites)", n),
                n if self.auto_save_no_slot => format!("{} (no room)", n),
                n => format!("{}", n),
            },
            Item::MouseAim => onoff(s.mouse_aim),
            Item::Rumble => onoff(s.rumble),
            Item::Subtitles if s.subtitles && self.subtitles_missing => "On (none in subtitles.tsv)".to_string(),
            Item::Subtitles => onoff(s.subtitles),
            Item::SubtitleSize => if s.large_subtitles { "Large" } else { "Normal" }.to_string(),
            Item::SubtitleBox => onoff(s.subtitle_box),
            Item::DimUsedCommands => onoff(s.dim_used_commands),
            Item::Bind(a) => format!("{} / {}", key_label(&s.keys[a.index()]), pad_label(&s.pads[a.index()], self.pad_style)),
            Item::Reset | Item::Close => String::new(),
        }
    }

    fn label(&self, it: Item) -> String {
        match it {
            Item::Page => "Page".into(),
            Item::Scale => "Scaling".into(),
            Item::Border => "Border".into(),
            Item::Filter => "Filter".into(),
            Item::Brightness => "Brightness".into(),
            Item::Scanlines => "Scanlines".into(),
            Item::Cable => "Cable".into(),
            Item::SmoothFades => "Smoother fades".into(),
            Item::ReplacementArt => "Replacement art".into(),
            Item::Graphics => "Graphics".into(),
            Item::Music => "In-game music".into(),
            Item::Fullscreen => "Fullscreen".into(),
            Item::Master => "Master".into(),
            Item::CdMusic => "CD music".into(),
            Item::FmPsg => "FM and PSG".into(),
            Item::Pcm => "Voices and PCM".into(),
            Item::OutputFilter => "Output filter".into(),
            Item::Mono => "Sound".into(),
            Item::MuteBackground => "Background mute".into(),
            Item::TextSpeed => "Text speed".into(),
            Item::AutoAdvance => "Auto-advance text".into(),
            Item::AutoSaveSlot => "Auto-save slot".into(),
            Item::MouseAim => "Aim with mouse".into(),
            Item::Rumble => "Rumble".into(),
            Item::Subtitles => "Subtitles".into(),
            Item::SubtitleSize => "Subtitle size".into(),
            Item::SubtitleBox => "Subtitle box".into(),
            Item::DimUsedCommands => "Dim used commands".into(),
            Item::Bind(a) => a.label().into(),
            Item::Reset => "Reset to Default".into(),
            Item::Close => "Close".into(),
        }
    }

    pub fn draw(&self, canvas: &mut [u32], picture: &[u32], w: usize, h: usize, stride: usize, s: &Settings, font: &Font) {
        // dimmed, but visible, so that filters and brightness can be seen working
        for y in 0..VIEW_H {
            for x in 0..VIEW_W {
                canvas[y * VIEW_W + x] = if w > 0 && h > 0 {
                    art::dim(picture[(y * h / VIEW_H) * stride + x * w / VIEW_W], 1)
                } else {
                    0
                };
            }
        }
        const WHITE: u32 = 0x00FF_FFFF;
        const YELLOW: u32 = 0x00FF_FF00;
        const GREY: u32 = 0x00A0_A0A0;
        font.text_on(canvas, VIEW_W, VIEW_H, 8, 4, "SETTINGS", YELLOW);
        let list = rows(self.page, s, self.art, self.pce, self.saturn);
        let (top, rh) = (ROWS_TOP, row_height(list.len()));
        // darker behind the rows, so they read over anything; the rest of the picture still shows the filter at work
        for py in top - 3..(top + list.len() * rh).min(VIEW_H) {
            for px in 4..VIEW_W - 4 {
                canvas[py * VIEW_W + px] = art::dim(canvas[py * VIEW_W + px], 2);
            }
        }
        for (i, &it) in list.iter().enumerate() {
            let y = top + i * rh;
            if i == self.row {
                for py in y.saturating_sub(2)..(y + 9).min(VIEW_H) {
                    for px in 4..VIEW_W - 4 {
                        canvas[py * VIEW_W + px] = 0x0024_48C0;
                    }
                }
            }
            font.text_on(canvas, VIEW_W, VIEW_H, 8, y, &self.label(it), WHITE);
            let v = self.value(it, s);
            let vx = if matches!(it, Item::Bind(_)) { 100 } else { VALUE_X };
            font.text_on(canvas, VIEW_W, VIEW_H, vx, y, &v, if i == 0 { YELLOW } else { WHITE });
        }
        let help = if let Some(a) = self.capturing {
            format!("Press a key or button for: {}", a.label())
        } else if let Some(n) = &self.note {
            n.clone()
        } else if matches!(self.item(s), Item::Bind(_)) {
            format!("{}: change   {}: close", self.confirm_name(), self.back_name())
        } else {
            format!("Left/Right: change   {}: close", self.back_name())
        };
        font.text_on(canvas, VIEW_W, VIEW_H, 8, VIEW_H - 11, &help, GREY);
    }
}

/// Binds `name` to the action. If another action had it, that one gets what this one had, so nothing is left without a key.
fn bind(table: &mut [String; N_ACTIONS], a: Action, name: &str, label: impl Fn(&str) -> String) -> Option<String> {
    let old = std::mem::replace(&mut table[a.index()], name.to_string());
    for other in ACTIONS {
        // the game's Start and pausing can share a button: see `frame` in main.rs
        let may_share = matches!((a, other), (Action::Start, Action::Pause) | (Action::Pause, Action::Start));
        if other != a && !may_share && table[other.index()] == name {
            table[other.index()] = old.clone();
            return Some(format!("Swapped with {}: now {}", other.label(), label(&old)));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go_to(sc: &mut SettingsScreen, s: &mut Settings, page: Page) {
        while sc.page != page {
            sc.press(Press::Right, s);
        }
    }

    fn select(sc: &mut SettingsScreen, s: &Settings, it: Item) {
        sc.row = rows(sc.page, s, sc.art, sc.pce, sc.saturn).iter().position(|&x| x == it).unwrap();
    }

    #[test]
    fn pages_cycle_and_rows_wrap() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        for want in [Page::Sound, Page::Game, Page::Controls, Page::Picture] {
            sc.press(Press::Right, &mut s);
            assert_eq!(sc.page, want);
        }
        sc.press(Press::Left, &mut s);
        assert_eq!(sc.page, Page::Controls);
        sc.press(Press::Up, &mut s);
        assert_eq!(sc.item(&s), Item::Close);
        sc.press(Press::Down, &mut s);
        assert_eq!(sc.item(&s), Item::Page);
    }

    #[test]
    fn values_change_and_stop_at_their_limits() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        go_to(&mut sc, &mut s, Page::Sound);
        select(&mut sc, &s, Item::Master);
        assert!(!sc.press(Press::Right, &mut s).changed, "already at the top");
        assert!(sc.press(Press::Left, &mut s).changed);
        assert_eq!(s.master, 9);
        for _ in 0..20 {
            sc.press(Press::Left, &mut s);
        }
        assert_eq!(s.master, 0);
        select(&mut sc, &s, Item::Mono);
        sc.press(Press::Confirm, &mut s);
        assert!(s.mono);
        go_to_page_row0(&mut sc);
        sc.press(Press::Left, &mut s);
        assert_eq!(sc.page, Page::Picture);
        select(&mut sc, &s, Item::Brightness);
        for _ in 0..20 {
            sc.press(Press::Right, &mut s);
        }
        assert_eq!(s.brightness, 150);
        select(&mut sc, &s, Item::Filter);
        sc.press(Press::Left, &mut s);
        assert_eq!(s.filter, Filter::Crt);
    }

    #[test]
    fn the_mouse_points_at_rows_and_clicks_them() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        // the Video page: Page, Scale, Border, Filter, ... 13 apart from row 18
        sc.point(&s, (60, 18 + 13 + 4));
        assert_eq!(sc.item(&s), Item::Scale);
        // a left click on Filter moves it on, a right click back
        let o = sc.click(&mut s, (60, 18 + 3 * 13 + 2), false);
        assert!(o.changed);
        assert_eq!((sc.item(&s), s.filter), (Item::Filter, Filter::Smooth));
        sc.click(&mut s, (60, 18 + 3 * 13 + 2), true);
        assert_eq!(s.filter, Filter::None);
        // the page row: on its right, the next page; on its <, back
        sc.click(&mut s, (VALUE_X as u8 + 30, 20), false);
        assert_eq!(sc.page, Page::Sound);
        sc.click(&mut s, (VALUE_X as u8 + 2, 20), false);
        assert_eq!(sc.page, Page::Picture);
        // below the rows, or while waiting for a key, nothing
        assert_eq!(sc.click(&mut s, (60, 220), false), Outcome::default());
        sc.capturing = Some(Action::Up);
        sc.point(&s, (60, 20));
        assert_eq!(sc.click(&mut s, (60, 20), false), Outcome::default());
        // and Close closes
        sc.capturing = None;
        let n = rows(sc.page, &s, sc.art, sc.pce, sc.saturn).len();
        assert!(sc.click(&mut s, (60, (18 + (n - 1) * 13) as u8), false).closed);
    }

    fn go_to_page_row0(sc: &mut SettingsScreen) {
        sc.row = 0;
    }

    #[test]
    fn scanline_strength_moves_in_fives_and_stops_at_its_ends() {
        let mut sc = SettingsScreen::new();
        let mut s = Settings::default();
        s.filter = Filter::Scanlines;
        select(&mut sc, &s, Item::Scanlines);
        assert_eq!(s.scanlines, 55);
        assert!(sc.press(Press::Right, &mut s).changed);
        assert_eq!(s.scanlines, 60);
        for _ in 0..20 {
            sc.press(Press::Right, &mut s);
        }
        assert_eq!(s.scanlines, 100);
        assert!(!sc.press(Press::Right, &mut s).changed);
        for _ in 0..30 {
            sc.press(Press::Left, &mut s);
        }
        assert_eq!(s.scanlines, 0);
        let back = Settings::parse(&s.to_text());
        assert_eq!(back.scanlines, 0);
    }

    #[test]
    fn reset_puts_back_the_versions() {
        let mut s = Settings { music: Version::PcEngine, graphics: Version::PcEngine, ..Settings::default() };
        let mut sc = SettingsScreen::new();
        sc.reset(&mut s);
        sc.page = Page::Sound;
        sc.reset(&mut s);
        assert!(s.music == Version::SegaCd && s.graphics == Version::SegaCd);
    }

    #[test]
    fn graphics_go_through_the_versions_there_are() {
        let mut sc = SettingsScreen::new();
        let mut s = Settings { graphics: Version::Saturn, ..Settings::default() };
        sc.pce = true;
        assert_eq!(sc.value(Item::Graphics, &s), "Sega CD");
        sc.row = rows(sc.page, &s, false, sc.pce, sc.saturn).iter().position(|&i| i == Item::Graphics).unwrap();
        assert!(sc.adjust(1, &mut s) && s.graphics == Version::PcEngine);
        sc.saturn = true;
        assert!(sc.adjust(1, &mut s) && s.graphics == Version::Saturn);
        assert_eq!(sc.value(Item::Graphics, &s), "Saturn");
        assert!(sc.adjust(1, &mut s) && s.graphics == Version::SegaCd);
    }

    #[test]
    fn rows_appear_only_with_their_filter() {
        for (page, item) in [(Page::Picture, Item::Graphics), (Page::Sound, Item::Music)] {
            assert!([false, true].map(|pce| items(page, Filter::None, false, false, pce, false).contains(&item)) == [false, true]);
            assert_eq!(items(page, Filter::None, false, false, false, true).contains(&item), item == Item::Graphics);
        }
        assert!(!items(Page::Picture, Filter::None, false, false, false, false).contains(&Item::ReplacementArt) && items(Page::Picture, Filter::None, false, true, false, false).contains(&Item::ReplacementArt));
        let rows = |f| items(Page::Picture, f, false, false, false, false);
        for f in [Filter::None, Filter::Smooth] {
            assert!(!rows(f).contains(&Item::Scanlines) && !rows(f).contains(&Item::Cable));
        }
        assert!(rows(Filter::Scanlines).contains(&Item::Scanlines) && !rows(Filter::Scanlines).contains(&Item::Cable));
        assert!(rows(Filter::Crt).contains(&Item::Cable) && !rows(Filter::Crt).contains(&Item::Scanlines));

        // changing the filter leaves the cursor on the Filter row, whichever rows come and go below it
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        select(&mut sc, &s, Item::Filter);
        for _ in 0..8 {
            sc.press(Press::Right, &mut s);
            assert_eq!(sc.item(&s), Item::Filter);
        }

        // resetting from a filter with an extra row stays on Reset, and nothing goes out of range
        s.filter = Filter::Crt;
        s.cable = Cable::Rgb;
        select(&mut sc, &s, Item::Reset);
        sc.press(Press::Confirm, &mut s);
        assert_eq!(s.cable, Cable::Composite);
        assert_eq!(sc.item(&s), Item::Reset);
    }

    #[test]
    fn the_cable_cycles_through_all_and_is_saved() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        s.filter = Filter::Crt;
        select(&mut sc, &s, Item::Cable);
        assert_eq!(s.cable, Cable::Composite);
        for want in [Cable::SVideo, Cable::Rgb, Cable::TvShow, Cable::Rf, Cable::Composite] {
            assert!(sc.press(Press::Right, &mut s).changed);
            assert_eq!(s.cable, want);
            assert_eq!(Settings::parse(&s.to_text()).cable, want);
        }
        assert_eq!(Cable::Rgb.shader_value(), 3.0);
    }

    #[test]
    fn auto_advance_and_rumble_change_are_saved_and_reset() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        go_to(&mut sc, &mut s, Page::Game);
        select(&mut sc, &s, Item::AutoAdvance);
        assert_eq!(s.auto_advance, AutoAdvance::Off);
        assert!(sc.press(Press::Right, &mut s).changed);
        assert_eq!(s.auto_advance, AutoAdvance::Slow);
        select(&mut sc, &s, Item::Rumble);
        assert!(s.rumble);
        assert!(sc.press(Press::Right, &mut s).changed);
        assert!(!s.rumble);
        let back = Settings::parse(&s.to_text());
        assert_eq!(back.auto_advance, AutoAdvance::Slow);
        assert!(!back.rumble);
        select(&mut sc, &s, Item::Reset);
        sc.press(Press::Confirm, &mut s);
        assert_eq!(s.auto_advance, AutoAdvance::Off);
        assert!(s.rumble);
    }

    #[test]
    fn subtitle_and_command_options_are_saved_and_reset() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        go_to(&mut sc, &mut s, Page::Game);
        assert!(!s.large_subtitles && !s.subtitle_box && s.dim_used_commands);
        // the subtitle options are there only with subtitles on
        s.subtitles = false;
        assert!(!rows(Page::Game, &s, false, false, false).contains(&Item::SubtitleSize));
        select(&mut sc, &s, Item::Subtitles);
        sc.press(Press::Right, &mut s);
        let on = rows(Page::Game, &s, false, false, false);
        assert_eq!(&on[on.len() - 5..], [Item::Subtitles, Item::SubtitleSize, Item::SubtitleBox, Item::Reset, Item::Close]);
        for it in [Item::SubtitleSize, Item::SubtitleBox, Item::DimUsedCommands] {
            select(&mut sc, &s, it);
            assert!(sc.press(Press::Right, &mut s).changed);
        }
        assert_eq!(sc.value(Item::SubtitleSize, &s), "Large");
        let back = Settings::parse(&s.to_text());
        assert!(back.large_subtitles && back.subtitle_box && !back.dim_used_commands);
        select(&mut sc, &s, Item::Reset);
        sc.press(Press::Confirm, &mut s);
        assert!(!s.large_subtitles && !s.subtitle_box && s.dim_used_commands);
    }

    #[test]
    fn subtitles_are_saved_and_reset() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        // on to start with where they're built in
        let at_first = s.subtitles;
        assert_eq!(at_first, !crate::subtitles::BUILT_IN.is_empty());
        s.subtitles = false;
        go_to(&mut sc, &mut s, Page::Game);
        select(&mut sc, &s, Item::Subtitles);
        assert!(sc.press(Press::Right, &mut s).changed);
        assert!(s.subtitles);
        assert_eq!(sc.value(Item::Subtitles, &s), "On");
        sc.subtitles_missing = true;
        assert_eq!(sc.value(Item::Subtitles, &s), "On (none in subtitles.tsv)");
        assert!(Settings::parse(&s.to_text()).subtitles);
        s.subtitles = !at_first;
        assert_eq!(Settings::parse(&s.to_text()).subtitles, !at_first);
        select(&mut sc, &s, Item::Reset);
        sc.press(Press::Confirm, &mut s);
        assert_eq!(s.subtitles, at_first);
    }

    #[test]
    fn auto_save_slot_is_saved_and_resets() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        go_to(&mut sc, &mut s, Page::Game);
        select(&mut sc, &s, Item::AutoSaveSlot);
        assert_eq!(s.auto_save_slot, 0);
        sc.press(Press::Right, &mut s);
        sc.press(Press::Right, &mut s);
        assert_eq!(s.auto_save_slot, 2);
        assert_eq!(Settings::parse(&s.to_text()).auto_save_slot, 2);
        sc.press(Press::Left, &mut s);
        sc.press(Press::Left, &mut s);
        sc.press(Press::Left, &mut s);
        assert_eq!(s.auto_save_slot, 4, "wraps round");
        select(&mut sc, &s, Item::Reset);
        sc.press(Press::Confirm, &mut s);
        assert_eq!(s.auto_save_slot, 0);
    }

    #[test]
    fn mouse_aim_toggles_is_saved_and_resets() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        go_to(&mut sc, &mut s, Page::Game);
        select(&mut sc, &s, Item::MouseAim);
        assert!(!s.mouse_aim);
        assert!(sc.press(Press::Right, &mut s).changed);
        assert!(s.mouse_aim);
        assert!(Settings::parse(&s.to_text()).mouse_aim);
        select(&mut sc, &s, Item::Reset);
        sc.press(Press::Confirm, &mut s);
        assert!(!s.mouse_aim);
    }

    #[test]
    fn reset_only_touches_its_page() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        s.brightness = 70;
        s.master = 2;
        s.text_speed = TextSpeed::Fast;
        select(&mut sc, &s, Item::Reset);
        assert!(sc.press(Press::Confirm, &mut s).changed);
        assert_eq!(s.brightness, 100);
        assert_eq!(s.master, 2);
        assert_eq!(s.text_speed, TextSpeed::Fast);
    }

    #[test]
    fn binding_swaps_so_nothing_is_left_without_a_key() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        go_to(&mut sc, &mut s, Page::Controls);
        select(&mut sc, &s, Item::Bind(Action::Log));
        sc.press(Press::Confirm, &mut s);
        assert_eq!(sc.capturing, Some(Action::Log));
        assert!(sc.captured_key("KeyJ", &mut s));
        assert_eq!(s.keys[Action::Log.index()], "KeyJ");
        assert_eq!(sc.capturing, None);

        // Z is Draw blaster; give it to the log, and the blaster gets the log's old key
        sc.press(Press::Confirm, &mut s);
        sc.captured_key("KeyZ", &mut s);
        assert_eq!(s.keys[Action::Log.index()], "KeyZ");
        assert_eq!(s.keys[Action::Blaster.index()], "KeyJ");

        select(&mut sc, &s, Item::Bind(Action::Cancel));
        sc.press(Press::Confirm, &mut s);
        sc.captured_pad("North", &mut s);
        assert_eq!(s.pads[Action::Cancel.index()], "North");
        // the keyboard table wasn't involved
        assert_eq!(s.keys[Action::Cancel.index()], "KeyX");
    }

    #[test]
    fn closing() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        assert!(sc.press(Press::Back, &mut s).closed);
        select(&mut sc, &s, Item::Close);
        assert!(sc.press(Press::Confirm, &mut s).closed);
    }

    #[test]
    fn buttons_go_by_what_is_printed_on_the_controller() {
        use PadStyle::*;
        let faces = |st| ["South", "East", "West", "North"].map(|n| pad_label(n, st));
        // as in SDL's table, position by position
        assert_eq!(faces(Ps5), ["Cross", "Circle", "Square", "Triangle"]);
        assert_eq!(faces(XboxOne), ["A", "B", "X", "Y"]);
        assert_eq!(faces(Switch), ["B", "A", "Y", "X"]);
        assert_eq!(faces(GameCube), ["A", "X", "B", "Y"]);
        assert_eq!(faces(Generic), ["Bottom", "Right", "Left", "Top"]);
        let row = |st| ["Back", "Start", "LeftShoulder", "RightTrigger", "RightStick"].map(|n| pad_label(n, st));
        assert_eq!(row(Ps5), ["Create", "Options", "L1", "R2", "R3"]);
        assert_eq!(row(Ps4), ["Share", "Options", "L1", "R2", "R3"]);
        assert_eq!(row(Ps3), ["Select", "Start", "L1", "R2", "R3"]);
        assert_eq!(row(XboxOne), ["View", "Menu", "LB", "RT", "RS"]);
        assert_eq!(row(Xbox360), ["Back", "Start", "LB", "RT", "RS"]);
        assert_eq!(row(Switch), ["Minus", "Plus", "L", "ZR", "R stick"]);
    }

    #[test]
    fn the_hints_name_the_controllers_buttons() {
        let mut sc = SettingsScreen::new();
        assert_eq!((sc.confirm_name().as_str(), sc.back_name().as_str()), ("Confirm", "Back"));
        sc.pad_style = PadStyle::Ps5;
        assert_eq!((sc.confirm_name().as_str(), sc.back_name().as_str()), ("Cross", "Circle"));
        sc.pad_style = PadStyle::Switch;
        assert_eq!((sc.confirm_name().as_str(), sc.back_name().as_str()), ("B", "A"));
    }

    #[test]
    fn the_controls_page_and_its_swap_note_use_the_controllers_names() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        sc.pad_style = PadStyle::Ps5;
        assert!(sc.value(Item::Bind(Action::Cancel), &s).ends_with("/ Circle"), "{}", sc.value(Item::Bind(Action::Cancel), &s));
        // the name in the file is still the position, so a saved binding means the same on any controller
        sc.capturing = Some(Action::Cancel);
        sc.captured_pad("South", &mut s);
        assert_eq!(s.pads[Action::Cancel.index()], "South");
        assert!(sc.value(Item::Bind(Action::Cancel), &s).ends_with("/ Cross"));
        assert!(sc.note.as_deref().unwrap_or("").contains("Cross") || sc.note.as_deref().unwrap_or("").contains("Circle"), "{:?}", sc.note);
    }

    #[test]
    fn labels() {
        assert_eq!(key_label("KeyZ"), "Z");
        assert_eq!(key_label("Digit5"), "5");
        assert_eq!(key_label("ArrowUp"), "Up arrow");
        assert_eq!(pad_label("South", PadStyle::Generic), "Bottom");
        assert_eq!(pad_label("RightTrigger", PadStyle::Generic), "R2");
    }
}
