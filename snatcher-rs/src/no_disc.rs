//! The screen shown while there's no disc image to play: it asks for one, copies it next to the game and hands over
//! to it. Then, the first time, it asks about subtitles and hints (`extras`). The game's own font comes from the disc, so this has a small one of its own.
//!
//! How the player is asked is the platform's: `ask_with_dialog` on a computer, SnatcherActivity.java on Android. Both
//! answer through `chosen`, once each time they're asked, from whatever thread they like.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{Key, NamedKey};
use winit::window::{WindowAttributes, WindowId};

use crate::disc::{Disc, files_in_cue};
use crate::extras;
use crate::gl_present::Screen;

/// Files the player chose, by name: several for a `.cue` and its `.bin`. None at all if they changed their mind.
pub type Files = Vec<(String, File)>;

static CHOSEN: Mutex<Option<Result<Files, String>>> = Mutex::new(None);

/// The player's answer, or why they couldn't be asked.
pub fn chosen(answer: Result<Files, String>) {
    *CHOSEN.lock().unwrap() = Some(answer);
}

/// The files at these paths, with those a `.cue` among them names.
pub fn open_paths(paths: &[PathBuf]) -> Result<Files, String> {
    let mut all = Vec::new();
    for p in paths {
        all.push(p.clone());
        if is(p, "cue") {
            let text = fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
            all.extend(files_in_cue(&text).iter().map(|n| p.with_file_name(n)));
        }
    }
    let mut files: Files = Vec::new();
    for p in all {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !files.iter().any(|f| f.0.eq_ignore_ascii_case(&name)) {
            files.push((name, File::open(&p).map_err(|e| format!("{}: {e}", p.display()))?));
        }
    }
    Ok(files)
}

fn is(p: &Path, ext: &str) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext))
}

/// Copies the image among `files` into `dir`, and gives its path there. It's put together in a folder of its own and
/// checked before it moves in, so a copy that stops half way or the wrong disc never gets taken for the game's.
fn install(files: Files, dir: &Path, copied: &AtomicU64) -> Result<PathBuf, String> {
    clear_up(dir);
    let result = install_through(files, dir, &dir.join(PART), copied);
    clear_up(dir);
    result
}

/// The folder a copy is put together in.
const PART: &str = "snatcher copying";

/// Removes what's left of a copy that was stopped half way.
pub fn clear_up(dir: &Path) {
    let _ = fs::remove_dir_all(dir.join(PART));
}

fn install_through(mut files: Files, dir: &Path, part: &Path, copied: &AtomicU64) -> Result<PathBuf, String> {
    // Android's names come from other apps: they aren't to lead anywhere
    files.retain(|f| Path::new(&f.0).file_name().is_some_and(|n| n == f.0.as_str()));
    let find = |files: &Files, ext: &str| files.iter().position(|f| is(Path::new(&f.0), ext));
    let Some(at) = find(&files, "chd").or_else(|| find(&files, "cue")) else {
        return Err(if find(&files, "bin").is_some() { "CHOOSE THE .cue TOGETHER WITH ITS .bin." } else { "THAT ISN'T A .chd OR A .cue." }.into());
    };
    let (image, mut file) = files.swap_remove(at);
    let failed = |e: std::io::Error| format!("COULDN'T COPY IT TO {}: {e}", dir.display());
    fs::create_dir_all(part).map_err(failed)?;
    let mut names = Vec::new();
    if is(Path::new(&image), "cue") {
        let mut text = String::new();
        file.read_to_string(&mut text).map_err(failed)?;
        for name in files_in_cue(&text) {
            // a name alone: one with folders in it would be looked for, and written, somewhere else
            if name.contains(['/', '\\', ':']) {
                return Err(format!("THE .cue NAMES A FILE IN ANOTHER FOLDER: {name}"));
            }
            let Some(at) = files.iter().position(|f| f.0.eq_ignore_ascii_case(&name)) else {
                return Err(format!("CHOOSE THE .cue TOGETHER WITH {name}"));
            };
            copy(&mut files.swap_remove(at).1, &part.join(&name), copied).map_err(failed)?;
            names.push(name);
        }
        fs::write(part.join(&image), text).map_err(failed)?;
    } else {
        copy(&mut file, &part.join(&image), copied).map_err(failed)?;
    }
    // let go of what was chosen: it may be what's replaced
    drop((file, files));
    names.push(image.clone());
    match Disc::open(&part.join(&image)) {
        Ok(d) if d.is_snatcher_usa() => {}
        Ok(_) => return Err("THAT ISN'T THE USA VERSION OF SNATCHER.".into()),
        Err(e) => return Err(format!("CAN'T READ {image}: {e}")),
    }
    // the image itself last, as it's what the game looks for
    for name in &names {
        fs::rename(part.join(name), dir.join(name)).map_err(failed)?;
    }
    Ok(dir.join(image))
}

fn copy(from: &mut File, to: &Path, copied: &AtomicU64) -> std::io::Result<()> {
    let mut to = File::create(to)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        match from.read(&mut buf) {
            Ok(0) => return to.sync_all(),
            Ok(n) => {
                to.write_all(&buf[..n])?;
                copied.fetch_add(n as u64, Ordering::Relaxed);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// Asks with the system's own file dialog. A second one doesn't open over the first: see `NoDisc::ask`.
#[cfg(not(target_os = "android"))]
pub fn ask_with_dialog() {
    static DISCS: Kinds = kinds(c"Disc images", c"chd;cue;CHD;CUE");
    show_dialog(&DISCS, false, |paths| {
        chosen(match paths {
            Ok(p) => open_paths(&p),
            Err(e) => Err(format!("NO FILE DIALOG HERE ({e}).")),
        })
    });
}

/// The kinds of file a dialog offers.
#[cfg(not(target_os = "android"))]
pub struct Kinds(sdl3_sys::everything::SDL_DialogFileFilter);
// SAFETY: two pointers to constant text
#[cfg(not(target_os = "android"))]
unsafe impl Sync for Kinds {}

#[cfg(not(target_os = "android"))]
pub const fn kinds(name: &'static std::ffi::CStr, pattern: &'static std::ffi::CStr) -> Kinds {
    Kinds(sdl3_sys::everything::SDL_DialogFileFilter { name: name.as_ptr(), pattern: pattern.as_ptr() })
}

/// The system's file dialog, for one file or `several`. `answer` is given the paths, none if the player backed out, on
/// whatever thread the system likes; on Linux only while this thread goes on calling SDL_PumpEvents.
#[cfg(not(target_os = "android"))]
pub fn show_dialog(kinds: &'static Kinds, several: bool, answer: fn(Result<Vec<PathBuf>, String>)) {
    use sdl3_sys::everything as sdl;
    use std::ffi::{CStr, c_char, c_int, c_void};

    unsafe extern "C" fn answered(answer: *mut c_void, list: *const *const c_char, _: c_int) {
        // SAFETY: the function given below; and SDL's list of C strings, ending in a null, or null if there's no dialog
        unsafe {
            let answer: fn(Result<Vec<PathBuf>, String>) = std::mem::transmute(answer);
            if list.is_null() {
                answer(Err(CStr::from_ptr(sdl::SDL_GetError()).to_string_lossy().into_owned()));
                return;
            }
            let mut paths = Vec::new();
            while !(*list.add(paths.len())).is_null() {
                let p = CStr::from_ptr(*list.add(paths.len()));
                #[cfg(unix)]
                let p: &std::ffi::OsStr = std::os::unix::ffi::OsStrExt::from_bytes(p.to_bytes());
                #[cfg(not(unix))]
                let p = p.to_string_lossy().into_owned();
                paths.push(PathBuf::from(p));
            }
            // zenity's way of saying Cancel
            paths.retain(|p| !p.as_os_str().is_empty());
            answer(Ok(paths));
        }
    }
    // SAFETY: the kinds are static, and the callback is given the function it needs
    unsafe { sdl::SDL_ShowOpenFileDialog(Some(answered), answer as *mut c_void, std::ptr::null_mut(), &kinds.0, 1, std::ptr::null(), several) };
}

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
        '\\' => [0x80, 0x80, 0x40, 0x20, 0x10, 0x08, 0x08],
        '%' => [0xC8, 0xC8, 0x10, 0x20, 0x40, 0x98, 0x98],
        '+' => [0, 0x20, 0x20, 0xF8, 0x20, 0x20, 0],
        '?' => [0x70, 0x88, 0x08, 0x10, 0x20, 0, 0x20],
        '&' => [0x60, 0x90, 0xA0, 0x40, 0xA8, 0x90, 0x68],
        _ => [0; 7],
    }
}

/// The most letters in a row.
const COLS: usize = 60;
const ROW: usize = 10;

/// The size letters are drawn at for `rows` of them in a window `w` x `h`: clear of the sides, where Android's own buttons
/// may be.
fn scale(w: usize, h: usize, rows: usize) -> usize {
    (w * 4 / 5 / (COLS * 6)).min(h / (rows * ROW)).max(1)
}

/// The lines, wrapped where they don't fit.
fn wrapped(text: &[String]) -> Vec<String> {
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
            if row.chars().count() >= COLS {
                let cut = row.rfind(['/', '\\', ' ']).map_or(row.len(), |i| i + 1);
                let rest = row.split_off(cut);
                rows.push(std::mem::replace(&mut row, rest));
            }
        }
        rows.push(row);
    }
    rows
}

/// What the player can choose, as the last of the lines: this many rows from one to the next, so that there's room for a
/// finger.
const CHOICES: [&str; 2] = ["CHOOSE THE FILE", "PLAY WITHOUT THEM"];
const APART: usize = 4;

/// The choice at height `y` in a window `w` x `h` showing `text`.
fn choice_at(text: &[String], w: usize, h: usize, y: f64) -> Option<usize> {
    let n = wrapped(text).len();
    let row = (ROW * scale(w, h, n)) as f64;
    let top = (h.saturating_sub(n * row as usize) / 2) as f64;
    // each has the rows next to it, half way to the other
    let from = top + (n - 1 - APART) as f64 * row - (APART - 1) as f64 / 2.0 * row;
    let i = ((y - from) / (APART as f64 * row)).floor();
    (0.0..CHOICES.len() as f64).contains(&i).then_some(i as usize)
}

/// The lines in white on black, as large as the widest fits in `w`; the choice the cursor is on, if there's one, in yellow.
fn draw(buf: &mut [u32], w: usize, h: usize, text: &[String], choice: Option<usize>) {
    buf.fill(0);
    let rows = wrapped(text);
    let scale = scale(w, h, rows.len());
    let lit = choice.map(|c| rows.len() - 1 - (CHOICES.len() - 1 - c) * APART);
    let top = h.saturating_sub(rows.len() * ROW * scale) / 2;
    for (r, row) in rows.iter().enumerate() {
        let colour = if lit == Some(r) { 0x00FF_FF00 } else { 0x00FF_FFFF };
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
                            let py = top + (r * ROW + y) * scale + dy;
                            if px < w && py < h {
                                buf[py * w + px] = colour;
                            }
                        }
                    }
                }
            }
        }
    }
}

struct Copying {
    thread: std::thread::JoinHandle<Result<PathBuf, String>>,
    copied: Arc<AtomicU64>,
    /// 0 if it isn't known: Android can hand over a file that's still coming from somewhere else
    total: u64,
}

pub struct NoDisc {
    /// where the image goes
    dir: PathBuf,
    /// what's wrong, above the instructions
    problem: String,
    ask: Box<dyn Fn()>,
    /// there's an answer to come
    asked: bool,
    copying: Option<Copying>,
    dropped: Vec<PathBuf>,
    attrs: WindowAttributes,
    pub screen: Option<Screen>,
    /// the image, while the player is asked about subtitles and hints
    image: Option<PathBuf>,
    /// the choice the cursor is on, and the pointer's height
    choice: usize,
    pointer: f64,
    /// the button went down on this window, not on a dialog over it
    down: bool,
    /// the finger that went down since the question came up, and the choice under it
    finger: Option<(u64, Option<usize>)>,
    focused: bool,
    /// the image, once it's there to play
    pub ready: Option<PathBuf>,
}

impl NoDisc {
    pub fn new(dir: PathBuf, problem: String, attrs: WindowAttributes, ask: Box<dyn Fn()>) -> NoDisc {
        NoDisc { dir, problem, ask, asked: false, copying: None, dropped: Vec::new(), attrs, screen: None, image: None, choice: 0, pointer: 0.0, down: false, finger: None, focused: true, ready: None }
    }

    /// There's a disc image: on to the next question, or the game.
    pub fn found(&mut self, image: PathBuf) {
        if extras::to_ask(&image) {
            self.problem.clear();
            self.image = Some(image);
            // a press begun before the question doesn't answer it
            (self.down, self.finger) = (false, None);
            self.redraw();
        } else {
            self.ready = Some(image);
        }
    }

    pub fn problem(&mut self, text: String) {
        self.problem = text;
        self.redraw();
    }

    fn lines(&self) -> Vec<String> {
        let mut l = vec!["SNATCHER".to_string(), String::new()];
        if let Some(c) = &self.copying {
            let n = c.copied.load(Ordering::Relaxed);
            l.push(match (n * 100).checked_div(c.total) {
                Some(p) => format!("COPYING THE DISC IMAGE: {}%", p.min(100)),
                None => format!("COPYING THE DISC IMAGE: {} MB", n >> 20),
            });
            return l;
        }
        l.push(self.problem.clone());
        l.push(String::new());
        if self.image.is_some() {
            l.push("DO YOU WANT SUBTITLES AND HINTS?".into());
            l.push(String::new());
            l.push("THE DISC HAS NONE. THEY'RE A SEPARATE DOWNLOAD, A .zip,".into());
            l.push("FROM THE PAGE THIS GAME CAME FROM. NO NEED TO UNPACK IT.".into());
            for c in CHOICES {
                l.extend(vec![String::new(); APART - 1]);
                l.push(c.into());
            }
            return l;
        }
        if cfg!(target_os = "android") {
            l.push("TAP THE SCREEN TO CHOOSE YOUR DISC IMAGE:".into());
            l.push("Snatcher (USA), AS A .chd OR THE .cue AND .bin TOGETHER.".into());
        } else {
            l.push("CLICK OR PRESS ENTER TO CHOOSE YOUR DISC IMAGE:".into());
            l.push("Snatcher (USA), AS A .chd OR A .cue WITH ITS .bin.".into());
            // Wayland's windows aren't told of dropped files, so Linux gets the way that always works
            l.push(if cfg!(target_os = "linux") { "OR PUT IT IN THE FOLDER BELOW AND START AGAIN." } else { "YOU CAN ALSO DROP THE FILE ON THIS WINDOW." }.into());
        }
        l.push(String::new());
        l.push("IT IS COPIED TO".into());
        l.push(self.dir.display().to_string());
        l
    }

    fn ask(&mut self) {
        if self.copying.is_none() && !self.asked {
            self.asked = true;
            (self.ask)();
        }
    }

    fn choice_under(&self, y: f64) -> Option<usize> {
        self.image.as_ref()?;
        let size = self.screen.as_ref()?.window.inner_size();
        choice_at(&self.lines(), size.width as usize, size.height as usize, y)
    }

    fn other_choice(&mut self) {
        self.choice = 1 - self.choice;
        self.redraw();
    }

    /// What was just pressed on a controller: up or down, or the button that confirms. They're heard even while another
    /// program is in front.
    pub fn pad(&mut self, up_or_down: bool, confirm: bool) {
        if self.focused && up_or_down {
            self.other_choice();
        }
        if self.focused && confirm {
            self.pressed(None);
        }
    }

    /// The player pressed Enter or, at height `y`, the button or the screen.
    fn pressed(&mut self, y: Option<f64>) {
        let Some(image) = &self.image else { return self.ask() };
        if self.asked {
            return;
        }
        if let Some(y) = y {
            let Some(c) = self.choice_under(y) else { return };
            self.choice = c;
        }
        let dir = image.parent().unwrap_or(Path::new("."));
        if self.choice == 0 {
            extras::ask(dir);
            self.asked = true;
        } else {
            extras::settle(dir, false);
            self.ready = self.image.take();
        }
        self.redraw();
    }

    /// What came of asking about subtitles and hints.
    fn loaded(&mut self, answer: Result<extras::Added, String>) {
        self.asked = false;
        match answer {
            Ok(a) if a == extras::Added::default() => {}
            Ok(_) => self.ready = self.image.take(),
            Err(e) => self.problem = format!("{}.", e.to_uppercase()),
        }
        self.redraw();
    }

    fn answered(&mut self, answer: Result<Files, String>) {
        // a dialog left open from before an image was dropped on the window
        if self.image.is_some() {
            return;
        }
        self.asked = false;
        match answer {
            Ok(files) if files.is_empty() || self.copying.is_some() => {}
            Ok(files) => {
                let sizes: Vec<u64> = files.iter().map(|f| f.1.metadata().map_or(0, |m| m.len())).collect();
                let total = if sizes.contains(&0) { 0 } else { sizes.iter().sum() };
                let copied = Arc::new(AtomicU64::new(0));
                let (dir, count) = (self.dir.clone(), copied.clone());
                let thread = std::thread::spawn(move || install(files, &dir, &count));
                self.copying = Some(Copying { thread, copied, total });
            }
            Err(e) => self.problem = e,
        }
    }

    fn redraw(&self) {
        if let Some(s) = &self.screen {
            s.window.request_redraw();
        }
    }
}

impl ApplicationHandler for NoDisc {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.screen.is_none() {
            let s = Screen::open(el, self.attrs.clone());
            // a window that opens behind another isn't told it has no focus
            self.focused = cfg!(target_os = "android") || s.window.has_focus();
            self.screen = Some(s);
            self.redraw();
        }
    }

    fn suspended(&mut self, _el: &ActiveEventLoop) {
        if cfg!(target_os = "android") {
            self.screen = None;
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        // the dialog on Linux answers through SDL's events
        #[cfg(target_os = "linux")]
        if self.asked {
            // SAFETY: SDL's own rules: from the thread that asked
            unsafe { sdl3_sys::everything::SDL_PumpEvents() };
        }
        // they come one by one, but a .cue and its .bin belong together
        if self.image.is_some() && self.asked {
            // the dialog that's open is what answers
            self.dropped.clear();
        }
        if let (Some(image), false) = (&self.image, self.dropped.is_empty()) {
            extras::chosen_paths(&std::mem::take(&mut self.dropped), image.parent().unwrap_or(Path::new(".")));
        } else if !self.dropped.is_empty() {
            chosen(open_paths(&std::mem::take(&mut self.dropped)));
        }
        let answer = CHOSEN.lock().unwrap().take();
        if let Some(a) = answer {
            self.answered(a);
            self.redraw();
        }
        if self.image.is_some() {
            if let Some(a) = extras::answer() {
                self.loaded(a);
            }
        }
        if self.copying.is_some() {
            self.redraw();
        }
        if let Some(c) = self.copying.take_if(|c| c.thread.is_finished()) {
            match c.thread.join() {
                Ok(Ok(image)) => self.found(image),
                Ok(Err(e)) => self.problem = e,
                Err(_) => self.problem = "THE COPYING STOPPED.".into(),
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(100)));
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(_) => self.redraw(),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => self.down = true,
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                if std::mem::take(&mut self.down) {
                    self.pressed(Some(self.pointer));
                }
            }
            WindowEvent::Focused(on) => {
                self.focused = on;
                self.down = false;
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = position.y;
                if let Some(c) = self.choice_under(self.pointer) {
                    self.choice = c;
                    self.redraw();
                }
            }
            WindowEvent::Touch(t) => match t.phase {
                TouchPhase::Started => self.finger = Some((t.id, self.choice_under(t.location.y))),
                TouchPhase::Ended => {
                    if let Some((_, from)) = self.finger.take_if(|f| f.0 == t.id) {
                        if from == self.choice_under(t.location.y) {
                            self.pressed(Some(t.location.y));
                        }
                    }
                }
                TouchPhase::Cancelled => self.finger = None,
                TouchPhase::Moved => {}
            },
            WindowEvent::DroppedFile(p) => self.dropped.push(p),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed && !event.repeat => match event.logical_key {
                Key::Named(NamedKey::Enter | NamedKey::Space) => self.pressed(None),
                Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown) => self.other_choice(),
                Key::Named(NamedKey::Escape | NamedKey::BrowserBack) => el.exit(),
                _ => {}
            },
            WindowEvent::RedrawRequested => {
                let text = self.lines();
                let choice = self.image.as_ref().map(|_| self.choice);
                if let Some(s) = &mut self.screen {
                    s.show(|buf, w, h| draw(buf, w, h, &text, choice));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disc with a header and an empty root folder, in 2352-byte sectors.
    fn disc(serial: &str) -> Vec<u8> {
        let mut d = vec![0u8; 20 * 2352];
        let mut put = |sector: usize, at: usize, b: &[u8]| d[sector * 2352 + 16 + at..][..b.len()].copy_from_slice(b);
        put(0, 0x180, serial.as_bytes());
        put(16, 1, b"CD001");
        put(16, 156 + 2, &17u32.to_le_bytes());
        put(16, 156 + 10, &2048u32.to_le_bytes());
        d
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("snatcher_no_disc_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("from")).unwrap();
        fs::create_dir_all(d.join("to")).unwrap();
        d
    }

    fn names(d: &Path) -> Vec<String> {
        let mut n: Vec<String> = fs::read_dir(d).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        n.sort();
        n
    }

    const CUE: &str = "FILE \"one.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\nFILE \"two.bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 00 00:00:00\n    INDEX 01 00:00:02\n";

    #[test]
    fn a_cue_brings_its_bins() {
        let d = folder("cue");
        let (from, to) = (d.join("from"), d.join("to"));
        fs::write(from.join("a.cue"), CUE).unwrap();
        fs::write(from.join("one.bin"), disc("GM T-95035 -00")).unwrap();
        fs::write(from.join("two.bin"), vec![7u8; 5 * 2352]).unwrap();
        let copied = AtomicU64::new(0);
        let image = install(open_paths(&[from.join("a.cue")]).unwrap(), &to, &copied).unwrap();
        assert_eq!(image, to.join("a.cue"));
        assert_eq!(names(&to), ["a.cue", "one.bin", "two.bin"]);
        assert_eq!(copied.into_inner(), 25 * 2352);
        // the second file's track comes after the first's
        let disc = Disc::open(&image).unwrap();
        assert_eq!((disc.tracks[1].start_lba, disc.tracks[1].pregap_lba, disc.total_sectors), (22, Some(20), 25));
        assert_eq!(disc.read_raw_sector(20).unwrap()[0], 7);
        assert!(disc.read_raw_sector(25).is_none());
        // choosing the one that's there already puts it back as it was
        drop(disc);
        install(open_paths(&[image]).unwrap(), &to, &AtomicU64::new(0)).unwrap();
        assert_eq!(names(&to), ["a.cue", "one.bin", "two.bin"]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn what_isnt_the_game_leaves_nothing_behind() {
        let d = folder("wrong");
        let (from, to) = (d.join("from"), d.join("to"));
        let go = |names: &[&str]| install(names.iter().map(|n| (n.to_string(), File::open(from.join(n)).unwrap())).collect(), &to, &AtomicU64::new(0)).unwrap_err();
        fs::write(from.join("a.cue"), CUE).unwrap();
        fs::write(from.join("one.bin"), disc("GM T-12345 -00")).unwrap();
        fs::write(from.join("two.bin"), [0; 2352]).unwrap();
        fs::write(from.join("a.chd"), b"not one").unwrap();
        fs::write(from.join("mp3.cue"), CUE.replace("two.bin\" BINARY", "two.bin\" MP3")).unwrap();
        fs::write(from.join("up.cue"), "FILE \"../one.bin\" BINARY\n").unwrap();
        assert!(go(&["a.cue", "one.bin", "two.bin"]).contains("USA"));
        assert!(go(&["a.cue", "one.bin"]).contains("two.bin"));
        assert!(go(&["one.bin"]).contains(".cue"));
        assert!(go(&["up.cue", "one.bin"]).contains("FOLDER"));
        fs::write(from.join("one.bin"), disc("GM T-95035 -00")).unwrap();
        assert!(go(&["mp3.cue", "one.bin", "two.bin"]).contains("BINARY"));
        assert!(go(&["a.chd"]).contains("READ"));
        assert!(names(&to).is_empty());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_press_on_a_choice_makes_it() {
        let mut n = NoDisc::new(PathBuf::new(), String::new(), WindowAttributes::default(), Box::new(|| {}));
        n.image = Some(PathBuf::from("a.chd"));
        let text = n.lines();
        assert!(text.iter().all(|l| l.len() < COLS));
        for (w, h) in [(960, 720), (2424, 1080), (400, 300), (5120, 1440)] {
            // where the yellow is with the cursor on each is what a press there chooses
            for c in 0..CHOICES.len() {
                let mut buf = vec![0; w * h];
                draw(&mut buf, w, h, &text, Some(c));
                let ys: Vec<usize> = (0..h).filter(|y| buf[y * w..][..w].contains(&0x00FF_FF00)).collect();
                assert!(ys.len() == 7 * scale(w, h, text.len()));
                let xs = (0..w).filter(|x| ys.iter().any(|y| buf[y * w + x] == 0x00FF_FF00));
                let (from, to) = (xs.clone().min().unwrap(), xs.max().unwrap());
                assert!(to - from > (CHOICES[c].len() * 6 - 6) * scale(w, h, text.len()));
                assert!(ys.iter().all(|&y| choice_at(&text, w, h, y as f64) == Some(c)));
            }
            assert_eq!(choice_at(&text, w, h, 0.0), None);
        }
    }
}
