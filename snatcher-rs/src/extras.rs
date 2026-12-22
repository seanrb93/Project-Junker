//! Loading subtitles.tsv and hints.tsv, or the zip they come in, as the game starts for the first time: see `NoDisc`, which
//! asks. The player is shown the platform's file picker: the system's own dialog on a computer, and SnatcherActivity.java's
//! on Android, which looks a few times a second for having been asked.

use crate::hints::{self, Hints};
use crate::settings::Settings;
use crate::subtitles;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static ASKED: AtomicBool = AtomicBool::new(false);
static ANSWER: Mutex<Option<Result<Added, String>>> = Mutex::new(None);

/// What was put in place: neither, if the player backed out.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Added {
    pub subtitles: bool,
    pub hints: bool,
}

/// Whether to ask about them, with the disc image at `image`: once, and not if there are some there already.
pub fn to_ask(image: &Path) -> bool {
    let there = [subtitles::FILE_NAME, subtitles::CD_FILE_NAME, hints::FILE].iter().any(|f| image.with_file_name(f).exists());
    let ini = image.with_file_name("snatcher.ini");
    let asked = there || Settings::load(&ini).extras_asked;
    // where nothing can be saved, the answer couldn't be either
    !asked && fs::OpenOptions::new().append(true).open(&ini).is_ok()
}

/// The player has answered, for good.
pub fn settle(dir: &Path, subtitles: bool) {
    let ini = dir.join("snatcher.ini");
    let mut s = Settings::load(&ini);
    s.extras_asked = true;
    s.subtitles |= subtitles;
    s.save(&ini);
}

/// Has the player choose files, to go in `dir`. There's always an answer.
pub fn ask(dir: &Path) {
    if cfg!(target_os = "android") {
        ASKED.store(true, Ordering::Relaxed);
    }
    #[cfg(not(target_os = "android"))]
    ask_with_dialog(dir);
    let _ = dir;
}

/// Whether files have been asked for, since this was last called.
pub fn asked() -> bool {
    ASKED.swap(false, Ordering::Relaxed)
}

/// The files chosen, to go in `dir`, or why they couldn't be read. The game shows the subtitles from then on.
pub fn chosen(files: Result<Vec<Vec<u8>>, String>, dir: &Path) {
    let answer = files.and_then(|f| if f.is_empty() { Ok(Added::default()) } else { install(&unpacked(f), dir) });
    if let Ok(a) = answer {
        if a != Added::default() {
            settle(dir, a.subtitles);
        }
    }
    *ANSWER.lock().unwrap() = Some(answer);
}

/// The files at these paths, to go in `dir`.
pub fn chosen_paths(paths: &[PathBuf], dir: &Path) {
    let read = |p: &PathBuf| {
        let mut f = Vec::new();
        fs::File::open(p).and_then(|o| o.take(MOST + 1).read_to_end(&mut f)).map_err(|_| "Couldn't read that file")?;
        if f.len() as u64 > MOST { Err("That file's too big") } else { Ok(f) }
    };
    chosen(paths.iter().map(read).collect::<Result<_, _>>().map_err(String::from), dir);
}

/// What came of it, once.
pub fn answer() -> Option<Result<Added, String>> {
    ANSWER.lock().unwrap().take()
}

/// Asks with the system's own file dialog, for files to go in `dir`.
#[cfg(not(target_os = "android"))]
fn ask_with_dialog(dir: &Path) {
    use crate::no_disc::{Kinds, kinds, show_dialog};
    static KINDS: Kinds = kinds(c"Subtitles and hints", c"zip;tsv;ZIP;TSV");
    /// where the files go, while there's a dialog open
    static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
    *DIR.lock().unwrap() = Some(dir.into());
    show_dialog(&KINDS, true, |paths| {
        let Some(dir) = DIR.lock().unwrap().take() else { return };
        match paths {
            Ok(p) => chosen_paths(&p, &dir),
            Err(_) => chosen(Err("There's no file dialog here. Unpack the .zip into the disc image's folder, start again, and turn subtitles on in the settings".into()), &dir),
        }
    });
}

/// Far more than either file needs.
const MOST: u64 = 4 << 20;

/// The files, with those inside a zip in its place.
fn unpacked(files: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    files.into_iter().flat_map(|f| if f.starts_with(b"PK") { unzip(&f) } else { vec![f] }).collect()
}

/// What's in a zip, as far as it can be read: files stored or deflated, no bigger than `MOST`, and four times that in all.
fn unzip(zip: &[u8]) -> Vec<Vec<u8>> {
    let mut files = Vec::new();
    let mut total = 0;
    let n16 = |at: usize| Some(u16::from_le_bytes(zip.get(at..at.checked_add(2)?)?.try_into().ok()?) as usize);
    let n32 = |at: usize| Some(u32::from_le_bytes(zip.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize);
    let is = |at: usize, kind: &[u8]| zip.get(at..).is_some_and(|z| z.starts_with(kind));
    // the list of what's in it is found from the end
    let Some(end) = zip.windows(4).rposition(|w| w == b"PK\x05\x06") else { return files };
    let mut at = n32(end + 16).unwrap_or(usize::MAX);
    while total <= 4 * MOST && is(at, b"PK\x01\x02") {
        let file = || {
            let (packed, from) = (n32(at + 20)?, n32(at + 42)?);
            if !is(from, b"PK\x03\x04") {
                return None;
            }
            let data = from + 30 + n16(from + 26)? + n16(from + 28)?;
            let data = zip.get(data..data.checked_add(packed)?)?;
            let mut f = Vec::new();
            match n16(at + 10)? {
                0 => f.extend_from_slice(data),
                8 => _ = flate2::read::DeflateDecoder::new(data).take(MOST + 1).read_to_end(&mut f).ok()?,
                _ => return None,
            }
            // whole, and as it was put in
            let mut sum = flate2::Crc::new();
            sum.update(&f);
            (sum.sum() as usize == n32(at + 16)? && f.len() == n32(at + 24)? && f.len() as u64 <= MOST).then_some(f)
        };
        if let Some(f) = file() {
            total += f.len() as u64;
            files.push(f);
        }
        let Some(next) = (|| Some(at + 46 + n16(at + 28)? + n16(at + 30)? + n16(at + 32)?))() else { break };
        at = next;
    }
    files
}

/// Told apart by what's in them: a browser may have saved a file under another name. The older separate subtitle files,
/// one for voices and one for the CD's tracks, aren't taken: either would replace the file that has both. A file that's there already is kept beside it: it may have the player's own
/// changes in it.
fn install(files: &[Vec<u8>], dir: &Path) -> Result<Added, String> {
    let mut added = Added::default();
    for f in files {
        let text = String::from_utf8_lossy(f);
        // a spreadsheet may start the file with a mark of its own
        let text = text.trim_start_matches('\u{FEFF}');
        let (name, done) = if !Hints::parse(text).is_empty() {
            (hints::FILE, &mut added.hints)
        } else if subtitles::has_both_kinds(text) {
            (subtitles::FILE_NAME, &mut added.subtitles)
        } else {
            continue;
        };
        // whole before it takes the old one's place
        let part = dir.join(format!("{name}.part"));
        let there = dir.join(name);
        let put = || {
            if fs::read(&there).is_ok_and(|t| t.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&t) != text.as_bytes()) {
                keep(&there)?;
            }
            if name == subtitles::FILE_NAME {
                // the older file for the CD's tracks would be read in place of the new one's lines
                let cd = dir.join(subtitles::CD_FILE_NAME);
                if cd.exists() {
                    keep(&cd)?;
                    fs::remove_file(&cd)?;
                }
            }
            fs::write(&part, text)?;
            fs::rename(&part, &there)
        };
        put().map_err(|e: std::io::Error| {
            let _ = fs::remove_file(&part);
            format!("Couldn't save: {}", e.kind())
        })?;
        *done = true;
    }
    if added == Added::default() { Err("No subtitles or hints in that file".into()) } else { Ok(added) }
}

/// Copies a file to the first name free of `.old`, `.old2` and so on, unless one of them is the same already.
fn keep(file: &Path) -> std::io::Result<()> {
    let now = fs::read(file)?;
    for n in 1.. {
        let old = file.with_extension(if n == 1 { "tsv.old".into() } else { format!("tsv.old{n}") });
        match fs::read(&old) {
            Ok(o) if o == now => break,
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return fs::write(&old, &now),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_go_in_by_what_they_hold() {
        let dir = std::env::temp_dir().join(format!("snatcher_extras_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let subs = "source\tnumber\tfrom\tto\ttext\nvoice\t608\t0\t2\tA line.\n";
        let hints = "file\tmetal\tgillian\n6\tGo.\tI should go.\n";
        let read = |n: &str| fs::read_to_string(dir.join(n)).ok();

        assert!(install(&[], &dir).is_err());
        assert!(install(&[b"Put these files...".to_vec(), vec![0xFF; 64]], &dir).is_err());
        assert_eq!((read("subtitles.tsv"), read("hints.tsv")), (None, None));

        let marked = [b"\xEF\xBB\xBF".to_vec(), hints.into()].concat();
        assert_eq!(install(&[b"Read me".to_vec(), marked], &dir), Ok(Added { subtitles: false, hints: true }));
        assert_eq!((read("subtitles.tsv"), read("hints.tsv").as_deref()), (None, Some(hints)));

        fs::write(dir.join("subtitles.tsv"), "mine").unwrap();
        assert_eq!(install(&[subs.into(), hints.into()], &dir), Ok(Added { subtitles: true, hints: true }));
        assert_eq!(read("subtitles.tsv").as_deref(), Some(subs));
        // what was there is kept, but not a second copy of the same
        assert_eq!((read("subtitles.tsv.old").as_deref(), read("hints.tsv.old")), (Some("mine"), None));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);

        // nor is what was kept lost to the next
        let newer = subs.replace("A line", "Another");
        for f in [&newer[..], subs, &newer, subs] {
            install(&[f.into()], &dir).unwrap();
        }
        assert_eq!((read("subtitles.tsv.old").as_deref(), read("subtitles.tsv.old2").as_deref()), (Some("mine"), Some(subs)));
        assert_eq!((read("subtitles.tsv.old3").as_deref(), read("subtitles.tsv.old4")), (Some(&newer[..]), None));

        // the older separate files are left alone, and one that's there makes way for the one with both
        let (voices, tracks) = ("clip\tseconds\ttext\n608\t2\tHello\n", "track\tstart\tend\ttext\n4\t1\t3\tHello\n");
        assert!(install(&[voices.into(), tracks.into()], &dir).is_err());
        assert_eq!(read("subtitles.tsv").as_deref(), Some(subs));
        fs::write(dir.join("subtitles_cd.tsv"), tracks).unwrap();
        let only_cd = "source\tnumber\tfrom\tto\ttext\ncd\t4\t1\t3\tA line.\n";
        assert!(install(&[only_cd.into()], &dir).unwrap().subtitles);
        assert_eq!((read("subtitles.tsv").as_deref(), read("subtitles_cd.tsv")), (Some(only_cd), None));
        assert_eq!(read("subtitles_cd.tsv.old").as_deref(), Some(tracks));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_zip_gives_whats_in_it() {
        use std::io::Write;
        let long = "file\tmetal\n6\tGo.\n".repeat(50);
        let mut d = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        d.write_all(long.as_bytes()).unwrap();
        let (deflated, stored) = (d.finish().unwrap(), b"As it is.".to_vec());
        let (mut zip, mut list) = (Vec::new(), Vec::new());
        // the last is packed in a way it doesn't know
        for (method, data, whole, name) in [(8u16, &deflated, long.as_bytes(), "sub/hints.tsv"), (0, &stored, &stored, "b.txt"), (99, &stored, &stored, "c")] {
            let mut sum = flate2::Crc::new();
            sum.update(whole);
            let sizes = [&sum.sum().to_le_bytes()[..], &(data.len() as u32).to_le_bytes(), &(whole.len() as u32).to_le_bytes(), &(name.len() as u16).to_le_bytes()].concat();
            let at = (zip.len() as u32).to_le_bytes();
            list.extend([b"PK\x01\x02", &[0u8; 6][..], &method.to_le_bytes(), &[0; 4], &sizes, &[0; 12], &at, name.as_bytes()].concat());
            zip.extend([b"PK\x03\x04", &[0u8; 4][..], &method.to_le_bytes(), &[0; 4], &sizes, &[0; 2], name.as_bytes(), data].concat());
        }
        let at = (zip.len() as u32).to_le_bytes();
        zip.extend([&list[..], b"PK\x05\x06", &[0; 12], &at, &[0; 2]].concat());
        assert_eq!(unpacked(vec![zip.clone(), b"by itself".to_vec()]), [long.as_bytes(), &stored, b"by itself"]);
        // one cut short or damaged anywhere gives what it can, and no more
        for n in 0..zip.len() {
            unzip(&zip[..n]);
            let mut z = zip.clone();
            z[n] = 0xFF;
            // whatever comes out is as it went in
            assert!(unzip(&z).iter().all(|f| f == long.as_bytes() || *f == stored));
        }
    }

    #[test]
    fn its_asked_once_unless_they_are_there() {
        let dir = std::env::temp_dir().join(format!("snatcher_to_ask_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let image = dir.join("a.chd");
        let ini = dir.join("snatcher.ini");
        assert!(to_ask(&image) && to_ask(&image));
        fs::write(dir.join("hints.tsv"), "").unwrap();
        assert!(!to_ask(&image));
        fs::remove_file(dir.join("hints.tsv")).unwrap();
        settle(&dir, false);
        assert!(!to_ask(&image) && !Settings::load(&ini).subtitles);
        // loading some turns the subtitles on, and that's an answer too
        fs::remove_file(&ini).unwrap();
        chosen(Ok(vec![b"source\tnumber\tfrom\tto\ttext\nvoice\t608\t0\t2\tA line.\n".to_vec()]), &dir);
        assert_eq!(answer(), Some(Ok(Added { subtitles: true, hints: false })));
        let s = Settings::load(&ini);
        assert!(s.subtitles && s.extras_asked);
        fs::remove_dir_all(&dir).unwrap();
    }
}
