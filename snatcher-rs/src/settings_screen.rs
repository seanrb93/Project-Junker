//! The settings screen, drawn over the game in its own font like the dialogue log.

use crate::settings::{ACTIONS, Action, DEFAULT_KEYS, DEFAULT_PADS, Filter, Scale, Settings, TextSpeed};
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
        Page::Picture => "Picture",
        Page::Sound => "Sound",
        Page::Game => "Game",
        Page::Controls => "Controls",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    Page,
    Scale,
    Filter,
    Brightness,
    Fullscreen,
    Master,
    CdMusic,
    FmPsg,
    Pcm,
    OutputFilter,
    Mono,
    MuteBackground,
    TextSpeed,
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
}

fn items(p: Page) -> Vec<Item> {
    let mut v = vec![Item::Page];
    match p {
        Page::Picture => v.extend([Item::Scale, Item::Filter, Item::Brightness, Item::Fullscreen]),
        Page::Sound => v.extend([Item::Master, Item::CdMusic, Item::FmPsg, Item::Pcm, Item::OutputFilter, Item::Mono, Item::MuteBackground]),
        Page::Game => v.push(Item::TextSpeed),
        Page::Controls => v.extend(ACTIONS.map(Item::Bind)),
    }
    v.extend([Item::Reset, Item::Close]);
    v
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

/// Buttons by where they are, since their labels differ between makers.
pub fn pad_label(name: &str) -> String {
    match name {
        "South" => "Bottom".into(),
        "East" => "Right".into(),
        "West" => "Left".into(),
        "North" => "Top".into(),
        "DpadUp" => "D-up".into(),
        "DpadDown" => "D-down".into(),
        "DpadLeft" => "D-left".into(),
        "DpadRight" => "D-right".into(),
        "LeftShoulder" => "L1".into(),
        "RightShoulder" => "R1".into(),
        "LeftTrigger" => "L2".into(),
        "RightTrigger" => "R2".into(),
        "LeftStick" => "L3".into(),
        "RightStick" => "R3".into(),
        "None" => "-".into(),
        n => n.to_string(),
    }
}

impl Default for SettingsScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl SettingsScreen {
    pub fn new() -> SettingsScreen {
        SettingsScreen { page: Page::Picture, row: 0, capturing: None, note: None }
    }

    fn item(&self) -> Item {
        items(self.page)[self.row]
    }

    pub fn press(&mut self, p: Press, s: &mut Settings) -> Outcome {
        let mut o = Outcome::default();
        self.note = None;
        let n = items(self.page).len();
        match p {
            Press::Up => self.row = (self.row + n - 1) % n,
            Press::Down => self.row = (self.row + 1) % n,
            Press::Back => o.closed = true,
            Press::Left | Press::Right => {
                let dir = if p == Press::Left { -1 } else { 1 };
                o.changed = self.adjust(dir, s);
            }
            Press::Confirm => match self.item() {
                Item::Close => o.closed = true,
                Item::Reset => {
                    self.reset(s);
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
        match self.item() {
            Item::Page => {
                self.page = cycle(&PAGES, self.page, dir);
                self.row = 0;
                false
            }
            Item::Scale => {
                s.scale = cycle(&[Scale::Fit, Scale::Sharp, Scale::Stretch], s.scale, dir);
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
                s.text_speed = cycle(&[TextSpeed::Normal, TextSpeed::Fast, TextSpeed::Instant], s.text_speed, dir);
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
                s.filter = d.filter;
                s.brightness = d.brightness;
                s.fullscreen = d.fullscreen;
            }
            Page::Sound => {
                s.master = d.master;
                s.cd_music = d.cd_music;
                s.fm_psg = d.fm_psg;
                s.pcm = d.pcm;
                s.output_filter = d.output_filter;
                s.mono = d.mono;
                s.mute_in_background = d.mute_in_background;
            }
            Page::Game => s.text_speed = d.text_speed,
            Page::Controls => {
                s.keys = DEFAULT_KEYS.map(String::from);
                s.pads = DEFAULT_PADS.map(String::from);
            }
        }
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
        self.note = bind(&mut s.pads, a, name, pad_label);
        true
    }

    fn value(&self, it: Item, s: &Settings) -> String {
        let onoff = |b: bool| if b { "On" } else { "Off" }.to_string();
        match it {
            Item::Page => format!("< {} >", page_name(self.page)),
            Item::Scale => match s.scale {
                Scale::Fit => "4:3 fit",
                Scale::Sharp => "Sharp pixels",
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
            Item::Brightness => format!("{}%", s.brightness),
            Item::Fullscreen => onoff(s.fullscreen),
            Item::Master => format!("{}", s.master),
            Item::CdMusic => format!("{}", s.cd_music),
            Item::FmPsg => format!("{}", s.fm_psg),
            Item::Pcm => format!("{}", s.pcm),
            Item::OutputFilter => onoff(s.output_filter),
            Item::Mono => if s.mono { "Mono" } else { "Stereo" }.to_string(),
            Item::MuteBackground => onoff(s.mute_in_background),
            Item::TextSpeed => match s.text_speed {
                TextSpeed::Normal => "Normal",
                TextSpeed::Fast => "Fast",
                TextSpeed::Instant => "Instant",
            }
            .to_string(),
            Item::Bind(a) => format!("{} / {}", key_label(&s.keys[a.index()]), pad_label(&s.pads[a.index()])),
            Item::Reset | Item::Close => String::new(),
        }
    }

    fn label(&self, it: Item) -> String {
        match it {
            Item::Page => "Page".into(),
            Item::Scale => "Scaling".into(),
            Item::Filter => "Filter".into(),
            Item::Brightness => "Brightness".into(),
            Item::Fullscreen => "Fullscreen".into(),
            Item::Master => "Master".into(),
            Item::CdMusic => "CD music".into(),
            Item::FmPsg => "FM and PSG".into(),
            Item::Pcm => "Voices and PCM".into(),
            Item::OutputFilter => "Output filter".into(),
            Item::Mono => "Sound".into(),
            Item::MuteBackground => "Background mute".into(),
            Item::TextSpeed => "Text speed".into(),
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
                    (picture[(y * h / VIEW_H) * stride + x * w / VIEW_W] >> 1) & 0x007F_7F7F
                } else {
                    0
                };
            }
        }
        const WHITE: u32 = 0x00FF_FFFF;
        const YELLOW: u32 = 0x00FF_FF00;
        const GREY: u32 = 0x00A0_A0A0;
        font.text_on(canvas, VIEW_W, VIEW_H, 8, 4, "SETTINGS", YELLOW);
        let list = items(self.page);
        let top = 18;
        let rh = if list.len() > 12 { 11 } else { 13 };
        // darker behind the rows, so they read over anything; the rest of the picture still shows the filter at work
        for py in top - 3..(top + list.len() * rh).min(VIEW_H) {
            for px in 4..VIEW_W - 4 {
                canvas[py * VIEW_W + px] = (canvas[py * VIEW_W + px] >> 2) & 0x003F_3F3F;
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
            let vx = if matches!(it, Item::Bind(_)) { 100 } else { 128 };
            font.text_on(canvas, VIEW_W, VIEW_H, vx, y, &v, if i == 0 { YELLOW } else { WHITE });
        }
        let help = if let Some(a) = self.capturing {
            format!("Press a key or button for: {}", a.label())
        } else if let Some(n) = &self.note {
            n.clone()
        } else if matches!(self.item(), Item::Bind(_)) {
            "Confirm: change   Back: close".to_string()
        } else {
            "Left/Right: change   Back: close".to_string()
        };
        font.text_on(canvas, VIEW_W, VIEW_H, 8, VIEW_H - 11, &help, GREY);
    }
}

/// Binds `name` to the action. If another action had it, that one gets what this one had, so nothing is left without a key.
fn bind(table: &mut [String; 11], a: Action, name: &str, label: fn(&str) -> String) -> Option<String> {
    let old = std::mem::replace(&mut table[a.index()], name.to_string());
    for other in ACTIONS {
        if other != a && table[other.index()] == name {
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

    fn select(sc: &mut SettingsScreen, it: Item) {
        sc.row = items(sc.page).iter().position(|&x| x == it).unwrap();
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
        assert_eq!(sc.item(), Item::Close);
        sc.press(Press::Down, &mut s);
        assert_eq!(sc.item(), Item::Page);
    }

    #[test]
    fn values_change_and_stop_at_their_limits() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        go_to(&mut sc, &mut s, Page::Sound);
        select(&mut sc, Item::Master);
        assert!(!sc.press(Press::Right, &mut s).changed, "already at the top");
        assert!(sc.press(Press::Left, &mut s).changed);
        assert_eq!(s.master, 9);
        for _ in 0..20 {
            sc.press(Press::Left, &mut s);
        }
        assert_eq!(s.master, 0);
        select(&mut sc, Item::Mono);
        sc.press(Press::Confirm, &mut s);
        assert!(s.mono);
        go_to_page_row0(&mut sc);
        sc.press(Press::Left, &mut s);
        assert_eq!(sc.page, Page::Picture);
        select(&mut sc, Item::Brightness);
        for _ in 0..20 {
            sc.press(Press::Right, &mut s);
        }
        assert_eq!(s.brightness, 150);
        select(&mut sc, Item::Filter);
        sc.press(Press::Left, &mut s);
        assert_eq!(s.filter, Filter::Crt);
    }

    fn go_to_page_row0(sc: &mut SettingsScreen) {
        sc.row = 0;
    }

    #[test]
    fn reset_only_touches_its_page() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        s.brightness = 70;
        s.master = 2;
        s.text_speed = TextSpeed::Fast;
        select(&mut sc, Item::Reset);
        assert!(sc.press(Press::Confirm, &mut s).changed);
        assert_eq!(s.brightness, 100);
        assert_eq!(s.master, 2);
        assert_eq!(s.text_speed, TextSpeed::Fast);
    }

    #[test]
    fn binding_swaps_so_nothing_is_left_without_a_key() {
        let (mut sc, mut s) = (SettingsScreen::new(), Settings::default());
        go_to(&mut sc, &mut s, Page::Controls);
        select(&mut sc, Item::Bind(Action::Log));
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

        select(&mut sc, Item::Bind(Action::Cancel));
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
        select(&mut sc, Item::Close);
        assert!(sc.press(Press::Confirm, &mut s).closed);
    }

    #[test]
    fn labels() {
        assert_eq!(key_label("KeyZ"), "Z");
        assert_eq!(key_label("Digit5"), "5");
        assert_eq!(key_label("ArrowUp"), "Up arrow");
        assert_eq!(pad_label("South"), "Bottom");
        assert_eq!(pad_label("RightTrigger"), "R2");
    }
}
