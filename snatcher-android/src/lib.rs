//! Snatcher as an Android app: the desktop game's start-up, entered from Android's `android_main` instead of `main`.
//!
//! The disc image (a .cue with its .bin, or a .chd) goes in the app's own folder on the phone's storage (Android/data/<this app>/files), copied there
//! over USB or with a file manager, with the saves, settings, subtitles.tsv, hints.tsv and borders beside it, as on
//! the desktop. Until it's there the app says where to put it.

// The game's main.rs, as it is: its `main` isn't used here, and its Windows-only parts are left out by `cfg`.
#[path = "../../snatcher-rs/src/main.rs"]
#[allow(dead_code, unused_imports, unused_attributes)]
mod game;

mod no_disc;

use std::path::PathBuf;
use winit::event_loop::EventLoop;
use winit::platform::android::EventLoopBuilderExtAndroid;
use winit::platform::android::activity::AndroidApp;

unsafe extern "C" {
    /// SDL's library start-up: it keeps the Java VM and connects its Java classes' native methods
    fn JNI_OnLoad(vm: *mut jni_sys::JavaVM, reserved: *mut std::ffi::c_void) -> jni_sys::jint;
}

/// Called by SnatcherActivity before anything else. SDL's start-up would normally run as the library loads, but a
/// Rust library doesn't export C functions, so Java can't find it; this calls it instead.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_snatcherport_SnatcherActivity_nativeInit(env: *mut jni_sys::JNIEnv, _class: jni_sys::jclass) {
    let mut vm = std::ptr::null_mut();
    // SAFETY: a JNIEnv from a Java call into this library
    unsafe {
        if ((**env).GetJavaVM.unwrap())(env, &mut vm) == 0 {
            JNI_OnLoad(vm, std::ptr::null_mut());
        }
    }
}

/// Whether the player has stopped the game: the activity keeps the screen on while they haven't.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_snatcherport_SnatcherActivity_nativeResting(_env: *mut jni_sys::JNIEnv, _class: jni_sys::jclass) -> jni_sys::jboolean {
    game::RESTING.load(std::sync::atomic::Ordering::Relaxed) as jni_sys::jboolean
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    // the app's folder on shared storage, which can be reached over USB; its private one if there's none
    let dir = app.external_data_path().or_else(|| app.internal_data_path()).unwrap_or_else(|| PathBuf::from("."));
    let _ = std::fs::create_dir_all(&dir);
    let cue = snatcher::disc::find_image(&dir);
    let event_loop = EventLoop::<()>::with_user_event().with_android_app(app).build().expect("event loop");
    match cue {
        Some(cue) => game::run(cue, event_loop),
        None => no_disc::show(event_loop, &dir),
    }
}
