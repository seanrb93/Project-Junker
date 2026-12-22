//! Loading subtitles.tsv and hints.tsv from inside the game, for Android, where the folder they go in is hard to reach.
//! The settings ask; SnatcherActivity.java looks for that a few times a second, brings up the file picker, and gives back
//! what was in the files chosen, a zip's own files among them.

use crate::hints::{self, Hints};
use crate::subtitles;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static ASKED: AtomicBool = AtomicBool::new(false);
static ANSWER: Mutex<Option<Result<Added, String>>> = Mutex::new(None);

/// What was put in place.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Added {
    pub subtitles: bool,
    pub hints: bool,
}

pub fn ask() {
    ASKED.store(true, Ordering::Relaxed);
}

/// Whether the player has asked to choose files, since this was last called.
pub fn asked() -> bool {
    ASKED.swap(false, Ordering::Relaxed)
}

/// The files chosen, to go in `dir`, or why they couldn't be read.
pub fn chosen(files: Result<Vec<Vec<u8>>, String>, dir: &Path) {
    let answer = files.and_then(|f| install(&f, dir));
    *ANSWER.lock().unwrap() = Some(answer);
}

/// What came of it, once.
pub fn answer() -> Option<Result<Added, String>> {
    ANSWER.lock().unwrap().take()
}

/// Told apart by what's in them: a browser may have saved a file under another name. The older separate subtitle files,
/// one for voices and one for the CD's tracks, aren't taken: either would replace the file that has both.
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
        fs::write(&part, text).and_then(|()| fs::rename(&part, dir.join(name))).map_err(|e| {
            let _ = fs::remove_file(&part);
            format!("Couldn't save: {}", e.kind())
        })?;
        *done = true;
        if name == subtitles::FILE_NAME {
            // the older file for the CD's tracks would be read in place of the new one's lines
            let old = dir.join(subtitles::CD_FILE_NAME);
            let _ = fs::rename(&old, old.with_extension("tsv.old"));
        }
    }
    if added == Added::default() { Err("No subtitles or hints in that file".into()) } else { Ok(added) }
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

        fs::write(dir.join("subtitles.tsv"), "old").unwrap();
        assert_eq!(install(&[subs.into(), hints.into()], &dir), Ok(Added { subtitles: true, hints: true }));
        assert_eq!(read("subtitles.tsv").as_deref(), Some(subs));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);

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
}
