//! Runs the real game build's scheduler with no window: dumps frames and audio, and plays a scripted pad.
//!
//! usage: headless <cue> <frames> <outdir> [snap_every] [script]
//! script: lines of `frame button [hold]` (button: start a b c up down left right)
//! env SNAPS=first:last: also dump every frame in that range; HASHES=1: write hashes.txt, one line per frame
//! QUICK=frame: a quick load from that frame, of QUICK_SLOT (1 to 4) or the latest save

use snatcher::disc::Disc;
use snatcher::hw::Machine;
use snatcher::sched::{self, Host};
use std::path::Path;

struct Out {
    quick: Option<snatcher::quick_load::QuickLoad>,
    quick_q: std::collections::VecDeque<u16>,
    quick_at: Option<u32>,
    quick_in_play: bool,
    frame: u32,
    frames: u32,
    snap: u32,
    dir: String,
    wav: Vec<u8>,
    script: Vec<(u32, u16, u32)>,
    started: std::time::Instant,
    snaps: Option<(u32, u32)>,
    hashes: Option<Vec<u8>>,
    prev: [Vec<u32>; 2],
    log: snatcher::textlog::TextLog,
    log_view: Option<u32>,
    title_test: bool,
    gun_prev: (u8, u16, u16, u8, u8, u8, u16, u16),
    title: snatcher::title_menu::TitleMenu,
    title_prev: (bool, bool, u16),
    settings_view: Option<u32>,
    title_shot: bool,
    cdlog: bool,
    backlog: [usize; 4],
    pace: bool,
    pace_prev: Vec<u32>,
    auto_mark: Option<u64>,
    voice: u16,
    snd: u16,
    text_state: (u8, u8, u8, u8),
    shoot_state: (u8, u16, u16, u16, u16, u16, u16),
    ymlog: Option<std::io::BufWriter<std::fs::File>>,
    subs: Option<snatcher::subtitles::Transcript>,
    sub_tracker: snatcher::subtitles::Tracker,
    sub_shown: Option<String>,
    subs_cd: Option<snatcher::subtitles::CdTranscript>,
    hints: snatcher::menu_hints::MenuHints,
    hints_said: String,
    last_spoken: Option<(u8, u32, u64)>,
    save_places: [Option<u16>; 4],
    cd_pos: Option<(u8, f32)>,
}

impl Host for Out {
    fn frame(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize) {
        self.frame += 1;
        if let Some(q) = self.quick.as_mut() {
            let file_cursor = if snatcher::save_screen::is_the_screen(pixels, stride, h) { snatcher::save_screen::cursor(pixels, stride) } else { None };
            let seen = snatcher::quick_load::Seen { title: &self.title, file_cursor, in_play: self.quick_in_play, idle: self.quick_q.is_empty() };
            match q.step(&seen) {
                snatcher::quick_load::Step::Press(p) => self.quick_q.extend(p),
                snatcher::quick_load::Step::Wait => {}
                end => {
                    println!("quick f{} {:?}", self.frame, end);
                    self.quick = None;
                }
            }
        }
        if std::env::var("SAVED_VIEW").ok().and_then(|v| v.parse::<u32>().ok()) == Some(self.frame) {
            if let Some(font) = &self.log.font {
                let mut c: Vec<u32> = (0..h).flat_map(|y| pixels[y * stride..y * stride + w].iter().copied()).collect();
                snatcher::textlog::draw_saved(&mut c, w, h, font);
                let mut ppm = format!("P6
{} {}
255
", w, h).into_bytes();
                for p in &c {
                    ppm.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
                }
                std::fs::write(format!("{}/saved.ppm", self.dir), ppm).unwrap();
            }
        }
        let mut composed = Vec::new();
        let (pixels, stride) = if self.title_test && self.title.active {
            for y in 0..h {
                composed.extend_from_slice(&pixels[y * stride..y * stride + w]);
            }
            self.title.draw(&mut composed, w, h);
            (&composed[..], w)
        } else {
            (pixels, stride)
        };
        if let Some(h) = self.hashes.as_mut() {
            let n = stride * 224.min(pixels.len() / stride);
            let d1 = pixels[..n].iter().zip(&self.prev[0]).filter(|(x, y)| x != y).count();
            let d2 = pixels[..n].iter().zip(&self.prev[1]).filter(|(x, y)| x != y).count();
            let line = format!("{} {} {}
", self.frame, d1, d2);
            h.extend_from_slice(line.as_bytes());
            self.prev.swap(0, 1);
            self.prev[0].clear();
            self.prev[0].extend_from_slice(&pixels[..n]);
        }
        if self.pace {
            let rows = &pixels[140 * stride..200 * stride];
            if rows != &self.pace_prev[..] {
                println!("textchange {}", self.frame);
                self.pace_prev.clear();
                self.pace_prev.extend_from_slice(rows);
            }
        }
        if self.settings_view == Some(self.frame) {
            // the settings screen's pages over this frame, and this frame through every filter
            use snatcher::settings::{Filter, Scale, Settings};
            use snatcher::settings_screen::{Press, SettingsScreen};
            let write = |name: &str, px: &[u32], pw: usize, ph: usize, dir: &str| {
                let mut ppm = format!("P6\n{} {}\n255\n", pw, ph).into_bytes();
                for p in px {
                    ppm.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
                }
                std::fs::write(format!("{}/{}.ppm", dir, name), ppm).unwrap();
            };
            let (vw, vh) = (snatcher::textlog::VIEW_W, snatcher::textlog::VIEW_H);
            let mut canvas = vec![0u32; vw * vh];
            let (mut sc, mut st) = (SettingsScreen::new(), Settings::default());
            st.master = 7;
            sc.pad_style = match std::env::var("PAD_STYLE").as_deref() {
                Ok("ps5") => snatcher::settings_screen::PadStyle::Ps5,
                Ok("xbox") => snatcher::settings_screen::PadStyle::XboxOne,
                Ok("switch") => snatcher::settings_screen::PadStyle::Switch,
                _ => snatcher::settings_screen::PadStyle::Generic,
            };
            st.filter = Filter::Scanlines;
            st.text_speed = snatcher::settings::TextSpeed::Fast;
            for name in ["set_picture", "set_sound", "set_game", "set_controls"] {
                if let Some(font) = &self.log.font {
                    sc.draw(&mut canvas, pixels, w, h, stride, &st, font);
                    write(name, &canvas, vw, vh, &self.dir);
                }
                sc.press(Press::Right, &mut st);
            }
            let (dw, dh) = (960usize, 720usize);
            let mut big = vec![0u32; dw * dh];
            for (name, f, sc2, b) in [
                ("f_none", Filter::None, Scale::Fit, 100),
                ("f_smooth", Filter::Smooth, Scale::Fit, 100),
                ("f_scan", Filter::Scanlines, Scale::Fit, 100),
                ("f_crt", Filter::Crt, Scale::Fit, 130),
                ("f_bright", Filter::None, Scale::Fit, 150),
            ] {
                let tight: Vec<u32> = (0..h).flat_map(|y| pixels[y * stride..y * stride + w].iter().copied()).collect();
                snatcher::picture::render(&mut big, dw, dh, &tight, w, h, snatcher::picture::layout(sc2, st.border, dw, dh), f, b, 55);
                write(name, &big, dw, dh, &self.dir);
            }
            self.title_shot = true;
        }
        if self.log_view == Some(self.frame) {
            // a picture of the log viewer at this frame, and the same again scrolled back one screen
            let (vw, vh) = (snatcher::textlog::VIEW_W, snatcher::textlog::VIEW_H);
            let mut canvas = vec![0u32; vw * vh];
            let bottom = self.log.bottom();
            for (name, scroll) in [("log_end", bottom), ("log_back", bottom.saturating_sub(snatcher::textlog::VIEW_ROWS))] {
                self.log.draw(&mut canvas, pixels, w, h, stride, scroll, false);
                let mut ppm = format!("P6\n{} {}\n255\n", vw, vh).into_bytes();
                for p in &canvas {
                    ppm.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
                }
                std::fs::write(format!("{}/{}.ppm", self.dir, name), ppm).unwrap();
            }
            let rows: Vec<String> = self.log.rows().iter().map(|r| r.map(|l| l.text()).unwrap_or_default()).collect();
            std::fs::write(format!("{}/log.txt", self.dir), rows.join("\n")).unwrap();
        }
        let in_range = self.snaps.is_some_and(|(a, b)| self.frame >= a && self.frame <= b);
        // SUBS=<transcript>: the subtitles drawn into the snapshots, and each one logged as it's shown
        let mut composed: Option<Vec<u32>> = None;
        if let (true, Some(font)) = (self.subs.is_some() || self.subs_cd.is_some(), &self.log.font) {
            let clip = self.subs.as_ref().and_then(|t| self.sub_tracker.current(t)).map(|l| (l, false));
            let cd = match (&self.subs_cd, self.cd_pos) {
                (Some(t), Some((track, pos))) => t.at(track, pos).map(|l| (l, true)),
                _ => None,
            };
            let now = clip.or(cd);
            // SUB_STYLE=large,box
            let st = std::env::var("SUB_STYLE").unwrap_or_default();
            let style = snatcher::subtitles::Style { scale: if st.contains("large") { 2 } else { 1 }, boxed: st.contains("box") };
            let mut c: Vec<u32> = (0..h).flat_map(|y| pixels[y * stride..y * stride + w].iter().copied()).collect();
            snatcher::save_screen::draw(&mut c, w, h, font, &self.save_places);
            if std::env::var("HINTS").is_ok() {
                self.hints.draw(&mut c, w, h, font);
            }
            snatcher::subtitles::raise_picture(&mut c, w, h);
            snatcher::subtitles::lift_portraits(&mut c, w, h);
            let drawn = now.as_ref().is_some_and(|(l, any)| {
                if *any { snatcher::subtitles::draw_anywhere(&mut c, w, h, font, l, &style) } else { snatcher::subtitles::draw(&mut c, w, h, font, l, &style) }
            });
            let now = now.map(|(l, any)| (if any { format!("[cd] {}", l.text) } else { l.text.to_string() }, l.progress));
            let shown = now.filter(|_| drawn).map(|n| n.0);
            if shown != self.sub_shown {
                println!("{} subtitle {:?}", self.frame, shown.as_deref().map(|s| &s[..s.len().min(60)]));
                self.sub_shown = shown;
            }
            composed = Some(c);
        }
        if in_range || (self.snap > 0 && self.frame % self.snap == 0) {
            let mut ppm = format!("P6\n{} {}\n255\n", w, h).into_bytes();
            if let Some(c) = &composed {
                for p in c {
                    ppm.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
                }
            } else {
                for y in 0..h {
                    for p in &pixels[y * stride..y * stride + w] {
                        ppm.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
                    }
                }
            }
            std::fs::write(format!("{}/f{:05}.ppm", self.dir, self.frame), ppm).unwrap();
        }
        if self.frame >= self.frames {
            let mut hdr = Vec::new();
            hdr.extend_from_slice(b"RIFF");
            hdr.extend_from_slice(&(36 + self.wav.len() as u32).to_le_bytes());
            hdr.extend_from_slice(b"WAVEfmt ");
            hdr.extend_from_slice(&16u32.to_le_bytes());
            hdr.extend_from_slice(&1u16.to_le_bytes());
            hdr.extend_from_slice(&2u16.to_le_bytes());
            hdr.extend_from_slice(&44100u32.to_le_bytes());
            hdr.extend_from_slice(&(44100u32 * 4).to_le_bytes());
            hdr.extend_from_slice(&4u16.to_le_bytes());
            hdr.extend_from_slice(&16u16.to_le_bytes());
            hdr.extend_from_slice(b"data");
            hdr.extend_from_slice(&(self.wav.len() as u32).to_le_bytes());
            hdr.extend_from_slice(&self.wav);
            std::fs::write(format!("{}/out.wav", self.dir), hdr).unwrap();
            if let Some(l) = self.ymlog.as_mut() {
                use std::io::Write;
                let _ = l.flush();
            }
            if let Some(h) = &self.hashes {
                std::fs::write(format!("{}/hashes.txt", self.dir), h).unwrap();
            }
            println!("{} frames in {:.1}s", self.frame, self.started.elapsed().as_secs_f64());
            std::process::exit(0);
        }
    }
    fn audio(&mut self, samples: &[(i16, i16)]) {
        for (l, r) in samples {
            self.wav.extend_from_slice(&l.to_le_bytes());
            self.wav.extend_from_slice(&r.to_le_bytes());
        }
    }
    fn inspect(&mut self, m: &mut Machine) {
        // QUICK=frame: a quick load of QUICK_SLOT (1 to 4), or the latest save, from that frame
        if self.quick.is_none() && self.quick_at.is_some_and(|a| self.frame >= a) {
            self.quick_at = None;
            let slot = std::env::var("QUICK_SLOT").ok().and_then(|v| v.parse::<usize>().ok()).map(|s| s - 1).or(m.brm.latest_save());
            println!("quick f{} slot {:?}", self.frame, slot);
            self.quick = slot.map(snatcher::quick_load::QuickLoad::new);
        }
        if self.quick.is_some() {
            self.title.observe(m);
        }
        self.quick_in_play = u16::from_be_bytes([m.prg_ram[0x7842], m.prg_ram[0x7843]]) == 5;
        if let Some(q) = self.quick.as_mut().filter(|q| q.wants_reset()) {
            q.reset_done();
            self.quick_q.clear();
            if let Some(f) = m.bios_reset {
                f(m);
            }
        }
        if std::env::var("HINTS").is_ok() {
            m.text_capture = true;
            self.hints.observe(&m.prg_ram);
            for e in m.text_events.iter() {
                self.hints.feed(e);
            }
            if std::env::var("TEXTLOG").is_err() {
                m.text_events.clear();
            }
            if std::env::var("HINTS").as_deref() == Ok("log") {
                let d = self.hints.describe();
                if d != self.hints_said {
                    println!("{} hints {}", self.frame, d);
                    self.hints_said = d;
                }
            }
            if self.log.font.is_none() {
                self.log.font = Some(snatcher::textlog::Font::from_machine(m));
            }
        }
        self.save_places = snatcher::save_screen::places(&m.brm);
        if self.subs.is_some() || self.subs_cd.is_some() {
            self.sub_tracker.observe(&m.prg_ram);
            self.cd_pos = snatcher::subtitles::cd_position(&m.cd);
            // spoken lines into the dialogue log, as the game window does
            let clip = self.subs.as_ref().and_then(|t| self.sub_tracker.current(t));
            let cd = match (&self.subs_cd, self.cd_pos) {
                (Some(t), Some((track, pos))) => t.at(track, pos),
                _ => None,
            };
            if let Some(line) = clip.or(cd) {
                if self.last_spoken != Some(line.key) {
                    self.last_spoken = Some(line.key);
                    let tx = line.text.to_string();
                    if self.log.font.is_none() {
                        self.log.font = Some(snatcher::textlog::Font::from_machine(m));
                    }
                    self.log.add_spoken(&tx);
                }
            }
            if self.log.font.is_none() {
                self.log.font = Some(snatcher::textlog::Font::from_machine(m));
            }
        }
        if let Ok(v) = std::env::var("MOUSE_GUN") {
            let (x, y) = v.split_once(',').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap())).unwrap();
            let p = self.script.iter().filter(|(f, _, h)| self.frame >= *f && self.frame < *f + *h).fold(0, |a, (_, b, _)| a | b);
            m.prg_ram[0x78B9] = 1;
            if std::env::var("GUN_FORCE").is_ok() {
                m.prg_ram[0x7971] = 1;
            }
            m.prg_ram[0x7988] = 0;
            m.prg_ram[0x7989] = 0;
            m.gun = Some(snatcher::hw::LightGun { x, y, trigger: p & 32 != 0, second: p & 64 != 0 });
            let w = |a: usize| u16::from_be_bytes([m.prg_ram[a], m.prg_ram[a + 1]]);
            let st = (m.prg_ram[0x7983], w(0x7972), w(0x7970), m.prg_ram[0x7985], m.prg_ram[0x798A], m.prg_ram[0x798B], w(0x7900), w(0x78F8));
            if st != self.gun_prev {
                println!("gun f{} 7983={} 7972={} 7970={} 7985={:02x} aim {:02x},{:02x} cell {} blaster {} shots {}", self.frame, st.0, st.1, st.2, st.3, st.4, st.5, st.6, st.7, w(0x7908));
                self.gun_prev = st;
            }
        }
        if self.title_test {
            self.title.observe(m);
            let w = |a: usize| u16::from_be_bytes([m.prg_ram[a], m.prg_ram[a + 1]]);
            let st = (self.title.active, self.title.on_settings, w(0x7F78));
            if st != self.title_prev {
                println!("title f{} active {} on_settings {} game cursor {:04x}", self.frame, st.0, st.1, st.2);
                self.title_prev = st;
            }
        }
        if self.cdlog && self.frame % 30 == 0 {
            let w = |m: &Machine, a: usize| u16::from_be_bytes([m.prg_ram[a], m.prg_ram[a + 1]]);
            let l = |m: &Machine, a: usize| u32::from_be_bytes([m.prg_ram[a], m.prg_ram[a + 1], m.prg_ram[a + 2], m.prg_ram[a + 3]]);
            println!("f{} cd {:04x} track {} left {} q {} | 7856={:04x} 784e={:04x} 1511e={:02x} 15120={:04x} 7f80d={:02x} 7f80f={:02x} 7f900={:02x} pcm on {:02x} ctrl {:02x} ch0 {:x}/{:x}/{:x}", self.frame, m.cd.status_word(), m.cd.track_no, m.cd.left, m.cd.queue.len(), w(m, 0x7856), w(m, 0x784E), m.prg_ram[0x1511E], w(m, 0x15120), m.prg_ram[0x7F80D], m.prg_ram[0x7F80F], m.prg_ram[0x7F900], m.pcm.onoff, m.pcm.ctrl, m.pcm.ch[0].addr >> 11, m.pcm.ch[0].ls, m.pcm.ch[0].fd);
            println!("   state 7842={:04x} 7844={:04x} 7846={:04x} 7896={:04x} 7898={:04x} 78ba={:04x} overlay {}", w(m, 0x7842), w(m, 0x7844), w(m, 0x7846), w(m, 0x7896), w(m, 0x7898), w(m, 0x78BA), String::from_utf8_lossy(&m.prg_ram[0x2800C..0x28017]));
            println!("   ch0 stop {:04x} pos {:04x} active {:02x} | ch1 stop {:04x} pos {:04x} active {:02x}", w(m, 0x7F912), w(m, 0x7F910), m.prg_ram[0x7F914], w(m, 0x7F952), w(m, 0x7F950), m.prg_ram[0x7F954]);
            let _ = l;
        }
        if let Ok(v) = std::env::var("MEMDUMP") {
            if v.split(',').any(|f| f.parse() == Ok(self.frame)) {
                std::fs::write(format!("{}/mem{}.bin", self.dir, self.frame), &m.prg_ram).unwrap();
            }
        }
        if std::env::var("VOICELOG").is_ok() {
            let snd = u16::from_be_bytes([m.prg_ram[0x7F84A], m.prg_ram[0x7F84B]]);
            if snd != self.snd {
                println!("{} sound {:04x} driver {:02x}", self.frame, snd, m.prg_ram[0x1511E]);
                self.snd = snd;
            }
            let id = u16::from_be_bytes([m.prg_ram[0x15120], m.prg_ram[0x15121]]);
            if id != self.voice {
                println!("{} voice {:04x} driver {:02x}", self.frame, id, m.prg_ram[0x1511E]);
                self.voice = id;
            }
        }
        if std::env::var("AUTOSAVELOG").is_ok() {
            let mark = m.brm.auto_mark.as_ref().map(|x| x.1);
            if mark != self.auto_mark {
                println!("{} auto-save, clock {:02x}:{:02x}:{:02x}", self.frame, m.prg_ram[0x79EA], m.prg_ram[0x79EB], m.prg_ram[0x79EC]);
                self.auto_mark = mark;
            }
        }
        if std::env::var("SHOOTLOG").is_ok() {
            let w = |a: usize| u16::from_be_bytes([m.prg_ram[a], m.prg_ram[a + 1]]);
            let now = (m.prg_ram[0x78AF], w(0x78E0), w(0x78E8), w(0x78F8), w(0x80E0), w(0x7908), w(0x7972));
            if now != self.shoot_state {
                println!("{} shoot af {:02x} e0 {:x} e8 {:x} f8 {:x} cursor {:x} shots {} gun {}", self.frame, now.0, now.1, now.2, now.3, now.4, now.5, now.6);
                self.shoot_state = now;
            }
        }
        if std::env::var("TEXTSTATE").is_ok() {
            let now = (m.prg_ram[0x9740], m.prg_ram[0x9744], m.prg_ram[0x9749], m.prg_ram[0x97CD]);
            if now != self.text_state {
                println!("{} state {:?} glyphs {} waited {} silent {} sound {:02x}", self.frame, now, m.auto_glyphs, m.auto_waited, m.auto_silent, m.prg_ram[0x1511E]);
                self.text_state = now;
            }
        }
        if std::env::var("TEXTLOG").is_ok() {
            m.text_capture = true;
            let f = self.frame;
            for e in m.text_events.drain(..) {
                println!("{} {:?}", f, e);
                self.log.feed(e);
            }
            if self.log.font.is_none() {
                self.log.font = Some(snatcher::textlog::Font::from_machine(m));
            }
        }
        if std::env::var("TILEDUMP").ok().and_then(|v| v.parse::<u32>().ok()) == Some(self.frame) {
            for (name, tiles) in [("CONTINUE selected", [0x1Eu16, 0x26, 0x2E]), ("CONTINUE plain", [0x5C, 0x64, 0x6C]), ("NEW GAME selected", [0x06, 0x0E, 0x16]), ("NEW GAME plain", [0x44, 0x4C, 0x54])] {
                println!("{}", name);
                for y in 0..16usize {
                    let mut line = String::new();
                    for t0 in tiles {
                        for tx in 0..4usize {
                            let t = t0 as usize + tx * 2 + y / 8;
                            for x in 0..8usize {
                                let b = m.vdp.vram[t * 32 + (y % 8) * 4 + x / 2];
                                let c = if x % 2 == 0 { b >> 4 } else { b & 15 };
                                line.push(if c == 0 { '.' } else { char::from_digit(c as u32, 16).unwrap() });
                            }
                        }
                    }
                    println!("{}", line);
                }
            }
            println!("SETTINGS word");
            let (word, width) = snatcher::title_menu::settings_word(&m.vdp.vram, true);
            println!("width {}", width);
            for row in word.iter() {
                println!("{}", row.iter().map(|&c| if c == 0 { '.' } else { char::from_digit(c as u32, 16).unwrap() }).collect::<String>());
            }
            println!("arrow");
            for y in 0..16usize {
                let mut line = String::new();
                for tx in 0..2usize {
                    let t = 2 + tx * 2 + y / 8;
                    for x in 0..8usize {
                        let b = m.vdp.vram[t * 32 + (y % 8) * 4 + x / 2];
                        let c = if x % 2 == 0 { b >> 4 } else { b & 15 };
                        line.push(if c == 0 { '.' } else { char::from_digit(c as u32, 16).unwrap() });
                    }
                }
                println!("{}", line);
            }
            println!("palette 1 {:04x?}", &m.vdp.cram[16..32]);
        }
        if let Ok(v) = std::env::var("TITLEDUMP") {
            let (from, to) = v.split_once(':').map(|(x, y)| (x.parse().unwrap_or(0), y.parse().unwrap_or(0))).unwrap_or((0, 0));
            if self.frame >= from && self.frame <= to && self.frame % 10 == 0 {
                let hex = |m: &Machine, a: usize, n: usize| m.prg_ram[a..a + n].iter().map(|b| format!("{:02x}", b)).collect::<String>();
                println!("f{} 7896={} 7898={} 785c={} 7f20 {} 7f70 {}", self.frame, hex(m, 0x7896, 2), hex(m, 0x7898, 2), hex(m, 0x785C, 2), hex(m, 0x7F20, 0x30), hex(m, 0x7F70, 0x30));
                // sprites, from the table the VDP is using
                let sat = (m.vdp.reg[5] as usize & 0x7F) << 9;
                let mut i = 0usize;
                let mut line = String::new();
                for _ in 0..80 {
                    let e = &m.vdp.vram[sat + i * 8..sat + i * 8 + 8];
                    let y = u16::from_be_bytes([e[0], e[1]]) & 0x3FF;
                    let size = e[2];
                    let link = e[3] as usize;
                    let attr = u16::from_be_bytes([e[4], e[5]]);
                    let x = u16::from_be_bytes([e[6], e[7]]) & 0x1FF;
                    line += &format!(" [{}: x{} y{} s{:x} a{:04x}]", i, x as i32 - 128, y as i32 - 128, size, attr);
                    if link == 0 {
                        break;
                    }
                    i = link;
                }
                println!("   sprites{}", line);
            }
        }
        let b = m.audio.backlog();
        for i in 0..4 {
            self.backlog[i] = self.backlog[i].max(b[i]);
        }
        if self.frame + 1 == self.frames {
            println!("largest sound backlog (FM, PSG, PCM, CD), samples: {:?}", self.backlog);
        }
        if self.ymlog.is_some() {
            m.ym.log_writes = true;
            let f = self.frame;
            let l = self.ymlog.as_mut().unwrap();
            for (b, r, v) in m.ym.log.drain(..) {
                use std::io::Write;
                let _ = writeln!(l, "{} {} {:02x} {:02x}", f, b, r, v);
            }
        }
    }
    fn pad(&mut self) -> u16 {
        if self.quick.is_some() || !self.quick_q.is_empty() {
            let p = self.quick_q.pop_front().unwrap_or(0);
            return self.title.filter(p).0;
        }
        let p = self.script.iter().filter(|(f, _, h)| self.frame >= *f && self.frame < *f + *h).fold(0, |a, (_, b, _)| a | b);
        if self.title_test {
            let (p, open) = self.title.filter(p);
            if open {
                println!("title f{} SETTINGS OPENED", self.frame);
            }
            p
        } else {
            p
        }
    }
    fn save(&mut self, data: &[u8]) {
        std::fs::write(format!("{}/save.sav", self.dir), data).unwrap();
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = a[3].clone();
    std::fs::create_dir_all(&dir).unwrap();
    let mut script = Vec::new();
    if let Some(p) = a.get(5) {
        for l in std::fs::read_to_string(p).unwrap().lines() {
            let t: Vec<&str> = l.split_whitespace().collect();
            if t.len() >= 2 {
                let b = match t[1] {
                    "up" => 1,
                    "down" => 2,
                    "left" => 4,
                    "right" => 8,
                    "b" => 16,
                    "c" => 32,
                    "a" => 64,
                    "start" => 128,
                    _ => 0,
                };
                script.push((t[0].parse().unwrap(), b, t.get(2).map(|v| v.parse().unwrap()).unwrap_or(6)));
            }
        }
    }
    let out = Out { quick: None, quick_q: Default::default(), quick_in_play: false, quick_at: std::env::var("QUICK").ok().and_then(|v| v.parse().ok()), frame: 0, frames: a[2].parse().unwrap(), snap: a.get(4).and_then(|v| v.parse().ok()).unwrap_or(0), dir, wav: Vec::new(), script, started: std::time::Instant::now(), snaps: std::env::var("SNAPS").ok().and_then(|v| { let (a, b) = v.split_once(':')?; Some((a.parse().ok()?, b.parse().ok()?)) }), hashes: std::env::var("HASHES").ok().map(|_| Vec::new()), prev: [vec![0; 320 * 224], vec![0; 320 * 224]], log: Default::default(), gun_prev: Default::default(), title_test: std::env::var("TITLE_TEST").is_ok(), title: Default::default(), title_prev: (false, false, 0), log_view: std::env::var("LOG_VIEW").ok().and_then(|v| v.parse().ok()), settings_view: std::env::var("SETTINGS_VIEW").ok().and_then(|v| v.parse().ok()), title_shot: false, backlog: [0; 4], cdlog: std::env::var("CDLOG").is_ok(), pace: std::env::var("PACE").is_ok(), pace_prev: Vec::new(), auto_mark: None, voice: 0, snd: 0, text_state: Default::default(), shoot_state: Default::default(), ymlog: std::env::var("YMLOG").ok().map(|p| std::io::BufWriter::new(std::fs::File::create(p).unwrap())), subs: std::env::var("SUBS").ok().and_then(|p| std::fs::read_to_string(p).ok()).map(|s| snatcher::subtitles::Transcript::parse(&s)), sub_tracker: Default::default(), sub_shown: None, subs_cd: std::env::var("SUBS_CD").or_else(|_| std::env::var("SUBS")).ok().and_then(|p| std::fs::read_to_string(p).ok()).map(|s| snatcher::subtitles::CdTranscript::parse(&s)), cd_pos: None, hints: Default::default(), hints_said: String::new(), last_spoken: None, save_places: [None; 4] };
    let mut m = Machine::new(Some(Disc::open(Path::new(&a[1])).unwrap()));
    if let Some(v) = std::env::var("LOAD_SPEED").ok().and_then(|v| v.parse().ok()) {
        m.cd.load_speed = v;
    }
    m.skip_options = std::env::var("SKIP_OPTIONS").is_ok();
    if std::env::var("MOUSE_GUN").is_ok() {
        m.gun = Some(Default::default());
    }
    if let Some(v) = std::env::var("TEXT_SPEED").ok().and_then(|v| v.parse().ok()) {
        m.text_speed = v;
    }
    m.auto_save = std::env::var("AUTO_SAVE").is_ok();
    m.auto_save_slot = std::env::var("AUTO_SAVE_SLOT").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    if let Some(v) = std::env::var("AUTO_ADVANCE").ok().and_then(|v| v.parse().ok()) {
        m.auto_advance = v;
    }
    if let Ok(p) = std::env::var("SAV") {
        m.brm.load_bytes(&std::fs::read(p).unwrap());
    }
    sched::run(m, Box::new(out));
}
