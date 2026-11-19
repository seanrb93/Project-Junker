//! The screen shown while there's no disc image to play: where to put it. The game's own font comes from the disc,
//! so this has a small one of its own.

use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

/// 5x7 letters, digits and a little punctuation: a row a byte, the top five bits of each used. Paths are case
/// sensitive, so lowercase is drawn as it is.
fn glyph(c: char) -> [u8; 7] {
    match c {
        'a' => [0, 0, 0x70, 0x8, 0x78, 0x88, 0x78],
        'b' => [0x80, 0x80, 0xb0, 0xc8, 0x88, 0x88, 0xf0],
        'c' => [0, 0, 0x70, 0x80, 0x80, 0x88, 0x70],
        'd' => [0x8, 0x8, 0x68, 0x98, 0x88, 0x88, 0x78],
        'e' => [0, 0, 0x70, 0x88, 0xf8, 0x80, 0x70],
        'f' => [0x30, 0x48, 0x40, 0xe0, 0x40, 0x40, 0x40],
        'g' => [0, 0, 0x78, 0x88, 0x78, 0x8, 0x70],
        'h' => [0x80, 0x80, 0xb0, 0xc8, 0x88, 0x88, 0x88],
        'i' => [0x20, 0, 0x60, 0x20, 0x20, 0x20, 0x70],
        'j' => [0x10, 0, 0x30, 0x10, 0x10, 0x90, 0x60],
        'k' => [0x80, 0x80, 0x90, 0xa0, 0xc0, 0xa0, 0x90],
        'l' => [0x60, 0x20, 0x20, 0x20, 0x20, 0x20, 0x70],
        'm' => [0, 0, 0xd0, 0xa8, 0xa8, 0x88, 0x88],
        'n' => [0, 0, 0xb0, 0xc8, 0x88, 0x88, 0x88],
        'o' => [0, 0, 0x70, 0x88, 0x88, 0x88, 0x70],
        'p' => [0, 0, 0xf0, 0x88, 0xf0, 0x80, 0x80],
        'q' => [0, 0, 0x78, 0x88, 0x78, 0x8, 0x8],
        'r' => [0, 0, 0xb0, 0xc8, 0x80, 0x80, 0x80],
        's' => [0, 0, 0x70, 0x80, 0x70, 0x8, 0xf0],
        't' => [0x40, 0x40, 0xe0, 0x40, 0x40, 0x48, 0x30],
        'u' => [0, 0, 0x88, 0x88, 0x88, 0x98, 0x68],
        'v' => [0, 0, 0x88, 0x88, 0x88, 0x50, 0x20],
        'w' => [0, 0, 0x88, 0x88, 0xa8, 0xa8, 0x50],
        'x' => [0, 0, 0x88, 0x50, 0x20, 0x50, 0x88],
        'y' => [0, 0, 0x88, 0x88, 0x78, 0x8, 0x70],
        'z' => [0, 0, 0xf8, 0x10, 0x20, 0x40, 0xf8],
        'A' => [0x70, 0x88, 0x88, 0xF8, 0x88, 0x88, 0x88],
        'B' => [0xF0, 0x88, 0x88, 0xF0, 0x88, 0x88, 0xF0],
        'C' => [0x70, 0x88, 0x80, 0x80, 0x80, 0x88, 0x70],
        'D' => [0xF0, 0x88, 0x88, 0x88, 0x88, 0x88, 0xF0],
        'E' => [0xF8, 0x80, 0x80, 0xF0, 0x80, 0x80, 0xF8],
        'F' => [0xF8, 0x80, 0x80, 0xF0, 0x80, 0x80, 0x80],
        'G' => [0x70, 0x88, 0x80, 0xB8, 0x88, 0x88, 0x78],
        'H' => [0x88, 0x88, 0x88, 0xF8, 0x88, 0x88, 0x88],
        'I' => [0x70, 0x20, 0x20, 0x20, 0x20, 0x20, 0x70],
        'J' => [0x38, 0x10, 0x10, 0x10, 0x10, 0x90, 0x60],
        'K' => [0x88, 0x90, 0xA0, 0xC0, 0xA0, 0x90, 0x88],
        'L' => [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0xF8],
        'M' => [0x88, 0xD8, 0xA8, 0xA8, 0x88, 0x88, 0x88],
        'N' => [0x88, 0x88, 0xC8, 0xA8, 0x98, 0x88, 0x88],
        'O' => [0x70, 0x88, 0x88, 0x88, 0x88, 0x88, 0x70],
        'P' => [0xF0, 0x88, 0x88, 0xF0, 0x80, 0x80, 0x80],
        'Q' => [0x70, 0x88, 0x88, 0x88, 0xA8, 0x90, 0x68],
        'R' => [0xF0, 0x88, 0x88, 0xF0, 0xA0, 0x90, 0x88],
        'S' => [0x78, 0x80, 0x80, 0x70, 0x08, 0x08, 0xF0],
        'T' => [0xF8, 0x20, 0x20, 0x20, 0x20, 0x20, 0x20],
        'U' => [0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x70],
        'V' => [0x88, 0x88, 0x88, 0x88, 0x88, 0x50, 0x20],
        'W' => [0x88, 0x88, 0x88, 0xA8, 0xA8, 0xA8, 0x50],
        'X' => [0x88, 0x88, 0x50, 0x20, 0x50, 0x88, 0x88],
        'Y' => [0x88, 0x88, 0x50, 0x20, 0x20, 0x20, 0x20],
        'Z' => [0xF8, 0x08, 0x10, 0x20, 0x40, 0x80, 0xF8],
        '0' => [0x70, 0x88, 0x98, 0xA8, 0xC8, 0x88, 0x70],
        '1' => [0x20, 0x60, 0x20, 0x20, 0x20, 0x20, 0x70],
        '2' => [0x70, 0x88, 0x08, 0x10, 0x20, 0x40, 0xF8],
        '3' => [0xF8, 0x10, 0x20, 0x10, 0x08, 0x88, 0x70],
        '4' => [0x10, 0x30, 0x50, 0x90, 0xF8, 0x10, 0x10],
        '5' => [0xF8, 0x80, 0xF0, 0x08, 0x08, 0x88, 0x70],
        '6' => [0x30, 0x40, 0x80, 0xF0, 0x88, 0x88, 0x70],
        '7' => [0xF8, 0x08, 0x10, 0x20, 0x40, 0x40, 0x40],
        '8' => [0x70, 0x88, 0x88, 0x70, 0x88, 0x88, 0x70],
        '9' => [0x70, 0x88, 0x88, 0x78, 0x08, 0x10, 0x60],
        '.' => [0, 0, 0, 0, 0, 0x60, 0x60],
        ',' => [0, 0, 0, 0, 0x60, 0x20, 0x40],
        ':' => [0, 0x60, 0x60, 0, 0x60, 0x60, 0],
        '/' => [0x08, 0x08, 0x10, 0x20, 0x40, 0x80, 0x80],
        '(' => [0x10, 0x20, 0x40, 0x40, 0x40, 0x20, 0x10],
        ')' => [0x40, 0x20, 0x10, 0x10, 0x10, 0x20, 0x40],
        '-' => [0, 0, 0, 0xF8, 0, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 0xF8],
        '"' => [0x50, 0x50, 0, 0, 0, 0, 0],
        '\'' => [0x20, 0x20, 0x40, 0, 0, 0, 0],
        _ => [0; 7],
    }
}

/// Where to put the disc, and what else can go with it, a line each.
fn lines(dir: &Path) -> Vec<String> {
    vec![
        "SNATCHER".into(),
        String::new(),
        "NO DISC IMAGE FOUND.".into(),
        "COPY \"Snatcher (USA).chd\", OR THE .cue AND ITS .bin, TO".into(),
        dir.display().to_string(),
        "OVER USB OR WITH A FILE MANAGER, THEN START THE APP AGAIN.".into(),
        String::new(),
        "SAVES, snatcher.ini, subtitles.tsv, hints.tsv".into(),
        "AND THE borders FOLDER GO IN THE SAME PLACE.".into(),
    ]
}

/// The lines in white on black, as large as the widest fits in `w`, wrapped where they don't.
fn draw(buf: &mut [u32], w: usize, h: usize, text: &[String]) {
    buf.fill(0);
    // clear of the edges, where Android's own buttons may be
    let cols = 60usize;
    let scale = (w * 4 / 5 / (cols * 6)).max(1);
    let mut rows: Vec<String> = Vec::new();
    for l in text {
        if l.is_empty() {
            rows.push(String::new());
            continue;
        }
        // a long line breaks after a slash or a space, where it can
        let mut row = String::new();
        for c in l.chars() {
            row.push(c);
            if row.chars().count() >= cols {
                let cut = row.rfind(['/', ' ']).map_or(row.len(), |i| i + 1);
                let rest = row.split_off(cut);
                rows.push(std::mem::replace(&mut row, rest));
            }
        }
        rows.push(row);
    }
    let top = h.saturating_sub(rows.len() * 10 * scale) / 2;
    for (r, row) in rows.iter().enumerate() {
        let left = w.saturating_sub(row.chars().count() * 6 * scale) / 2;
        for (i, c) in row.chars().enumerate() {
            for (y, bits) in glyph(c).iter().enumerate() {
                for x in 0..5 {
                    if bits & (0x80 >> x) == 0 {
                        continue;
                    }
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let px = left + (i * 6 + x) * scale + dx;
                            let py = top + (r * 10 + y) * scale + dy;
                            if px < w && py < h {
                                buf[py * w + px] = 0x00FF_FFFF;
                            }
                        }
                    }
                }
            }
        }
    }
}

struct App {
    text: Vec<String>,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let w = Rc::new(el.create_window(Window::default_attributes().with_title("Snatcher")).expect("window"));
        let ctx = softbuffer::Context::new(w.clone()).expect("softbuffer");
        self.surface = Some(softbuffer::Surface::new(&ctx, w.clone()).expect("surface"));
        w.request_redraw();
        self.window = Some(w);
    }

    fn suspended(&mut self, _el: &ActiveEventLoop) {
        self.surface = None;
        self.window = None;
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(_) => {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                let (Some(win), Some(surface)) = (&self.window, &mut self.surface) else { return };
                let size = win.inner_size();
                let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
                if surface.resize(w, h).is_err() {
                    return;
                }
                if let Ok(mut buf) = surface.buffer_mut() {
                    draw(&mut buf, size.width as usize, size.height as usize, &self.text);
                    let _ = buf.present();
                }
            }
            _ => {}
        }
    }
}

/// Shows where to put the disc until the app is closed.
pub fn show(event_loop: EventLoop<()>, dir: &Path) {
    let mut app = App { text: lines(dir), window: None, surface: None };
    let _ = event_loop.run_app(&mut app);
}
