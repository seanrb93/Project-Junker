//! Snatcher as an Android app: the desktop game's start-up, entered from Android's `android_main` instead of `main`.
//!
//! The disc image goes in the app's own folder on the phone's storage (Android/data/<this app>/files), copied there
//! over USB or with a file manager, with the saves, settings, subtitles.tsv, hints.tsv and borders beside it, as on
//! the desktop. Until it's there the app says where to put it.

// The game's main.rs, as it is: its `main` isn't used here, and its Windows-only parts are left out by `cfg`.
#[path = "../../snatcher-rs/src/main.rs"]
#[allow(dead_code, unused_imports, unused_attributes)]
mod game;

mod no_disc;

use std::path::{Path, PathBuf};
use winit::event_loop::EventLoop;
use winit::platform::android::EventLoopBuilderExtAndroid;
use winit::platform::android::activity::AndroidApp;

/// The first `.cue` in `dir`.
fn find_cue(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|f| f.path())
        .find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("cue")))
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    // the app's folder on shared storage, which can be reached over USB; its private one if there's none
    let dir = app.external_data_path().or_else(|| app.internal_data_path()).unwrap_or_else(|| PathBuf::from("."));
    let _ = std::fs::create_dir_all(&dir);
    let cue = find_cue(&dir);
    let event_loop = EventLoop::<()>::with_user_event().with_android_app(app).build().expect("event loop");
    match cue {
        Some(cue) => game::run(cue, event_loop),
        None => no_disc::show(event_loop, &dir),
    }
}
