//! Snatcher as an Android app: the desktop game's start-up, entered from Android's `android_main` instead of `main`.
//!
//! The disc image (a .cue with its .bin, or a .chd) goes in the app's own folder on the phone's storage
//! (Android/data/<this app>/files), with the saves, settings, subtitles.tsv and hints.tsv beside it, as on the desktop.
//! The app asks for it and copies it there; it can also be put there over USB.

// The game's main.rs, as it is: its `main` isn't used here, and its Windows-only parts are left out by `cfg`.
#[path = "../../snatcher-rs/src/main.rs"]
#[allow(dead_code, unused_imports, unused_attributes)]
mod game;

use snatcher::no_disc;
use std::ffi::{CStr, c_void};
use std::fs::File;
use std::os::fd::FromRawFd;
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

/// A Java string's text. Empty for null.
///
/// # Safety
/// `env` is this thread's, and `s` a string or null.
unsafe fn text(env: *mut jni_sys::JNIEnv, s: jni_sys::jstring) -> String {
    if s.is_null() {
        return String::new();
    }
    unsafe {
        let p = ((**env).GetStringUTFChars.unwrap())(env, s, std::ptr::null_mut());
        if p.is_null() {
            return String::new();
        }
        let t = CStr::from_ptr(p).to_string_lossy().into_owned();
        ((**env).ReleaseStringUTFChars.unwrap())(env, s, p);
        t
    }
}

/// What the player chose in Android's file picker: each file's name, and a descriptor that's now ours to close. None if
/// they backed out; `error` if it went wrong.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_snatcherport_SnatcherActivity_nativeChosen(
    env: *mut jni_sys::JNIEnv,
    _class: jni_sys::jclass,
    names: jni_sys::jobjectArray,
    fds: jni_sys::jintArray,
    error: jni_sys::jstring,
) {
    // SAFETY: a JNIEnv from a Java call into this library, and two arrays of one length
    unsafe {
        let mut files = Vec::new();
        for i in 0..((**env).GetArrayLength.unwrap())(env, names) {
            let mut fd = -1;
            ((**env).GetIntArrayRegion.unwrap())(env, fds, i, 1, &mut fd);
            let name = ((**env).GetObjectArrayElement.unwrap())(env, names, i);
            files.push((text(env, name), File::from_raw_fd(fd)));
        }
        let error = text(env, error);
        no_disc::chosen(if error.is_empty() { Ok(files) } else { Err(error) });
    }
}

/// Opens Android's file picker, through the activity.
fn ask(app: &AndroidApp) {
    let vm = app.vm_as_ptr() as *mut jni_sys::JavaVM;
    let activity = app.activity_as_ptr() as jni_sys::jobject;
    // SAFETY: both are good while there's an AndroidApp; the method is SnatcherActivity's, and takes nothing
    unsafe {
        let mut env: *mut c_void = std::ptr::null_mut();
        if ((**vm).AttachCurrentThread.unwrap())(vm, &mut env, std::ptr::null_mut()) != 0 {
            no_disc::chosen(Err("CAN'T REACH ANDROID'S FILE PICKER.".into()));
            return;
        }
        let env = env as *mut jni_sys::JNIEnv;
        let class = ((**env).GetObjectClass.unwrap())(env, activity);
        let method = ((**env).GetMethodID.unwrap())(env, class, c"chooseDisc".as_ptr(), c"()V".as_ptr());
        ((**env).DeleteLocalRef.unwrap())(env, class);
        if method.is_null() {
            ((**env).ExceptionClear.unwrap())(env);
            no_disc::chosen(Err("CAN'T REACH ANDROID'S FILE PICKER.".into()));
            return;
        }
        ((**env).CallVoidMethodA.unwrap())(env, activity, method, std::ptr::null());
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    // the app's folder on shared storage, which can be reached over USB; its private one if there's none
    let dir = app.external_data_path().or_else(|| app.internal_data_path()).unwrap_or_else(|| PathBuf::from("."));
    let _ = std::fs::create_dir_all(&dir);
    let event_loop = EventLoop::<()>::with_user_event().with_android_app(app.clone()).build().expect("event loop");
    game::start(snatcher::disc::find_images(&dir), dir, event_loop, Box::new(move || ask(&app)));
}
