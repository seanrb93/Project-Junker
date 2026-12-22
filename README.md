# Snatcher (Sega CD) native port

The USA Sega CD version of Snatcher, running natively on Windows, Linux and Android.

The game's own code has been translated, routine by routine, from the console's 68000 machine code into Rust. There is no CPU emulator and no BIOS. The console's video and sound chips are reimplemented in software.

> **You need your own disc.** This project includes no game data. It plays from your own image of the USA Sega CD disc: a `.chd`, or a `.cue` with its `.bin`.

## Download

Get the latest version from the [Releases page](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/releases/latest).

| Version | File | Needs |
|---|---|---|
| Windows | `…-windows-x64.zip` | Windows 10 or newer, 64-bit |
| Linux | `…-linux-x64.tar.gz` | x86-64, glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36) |
| Android | `….apk` | Android 8.0 or newer |

## Getting started

**Windows and Linux**

1. Unpack the download into a folder of its own.
2. Run `snatcher.exe`, or `./snatcher` on Linux.
3. The first time, click to choose your disc image. The game copies it into its folder and starts.

Windows may warn about an unknown publisher, because the program isn't signed.

**Android**

1. Copy your disc image to the phone, anywhere you like, and install the APK.
2. Start the game and tap to choose the image: a `.chd`, or the `.cue` and `.bin` selected together. The game copies it into its own folder and starts. You can then delete the first copy.

Saves and settings are kept next to the game's copy of the disc image. On Android that's `Android/data/io.github.snatcherport/files`, which you can reach over USB.

## Features

- **Play your way:** keyboard, mouse, touch or controller, with keys and buttons you can rebind
- **Aim with the mouse** in the shooting sections
- **Loading from Metal Gear's menu,** and auto-save to a slot you choose
- **Dialogue log,** fast-forward, text speed and auto-advance
- **Two screens:** on Android handhelds with a second screen, such as the AYN Thor, the dialogue log stays open on it
- **Picture options:** a CRT filter, other filters, scaling, fullscreen and borders made from the art on your disc
- **Used commands dimmed,** so you can see what's left to try
- **Optional subtitles** for voiced scenes, and **optional hints** given by Metal Gear or thought by Gillian

Subtitles and hints are a separate download on the Releases page. On Windows and Linux, unpack `subtitles.tsv` and `hints.tsv` into the program's folder, next to the game's copy of the disc image, and turn subtitles on in the settings (F1, Game page). On Android, download the `.zip` on the device, touch the screen with three fingers during the game, and choose it with **Load subtitles, hints** on the settings' Game page; that turns subtitles on too.

On Android, controllers and the second-screen log haven't been tested on a real device.

## Controls

| Action | Keyboard | Controller |
|---|---|---|
| Move | Arrow keys | D-pad or left stick |
| Select, shoot | C | Bottom button |
| Cancel | X | Right button |
| Draw blaster | Z | Left button |
| Start | Enter | Start |
| Fast-forward | Hold Tab | Hold right trigger |
| Dialogue log | L | Left shoulder |
| Hint | H | Right shoulder |
| Settings | F1 | Back, Create or Minus |
| Pause | P | Start |
| Fullscreen | F11 or Alt+Enter | |
| Leave fullscreen, or quit | Esc | |

With a mouse, click to choose and right-click to go back. On a touchscreen, tap to choose, or drag to point and lift to choose. To go back, hold still, touch with a second finger or press Back. In the shooting sections those draw the blaster, and a tap then fires. Touch with three fingers to pause, and to reach the dialogue log, fast-forward and the settings.

## Building from source

You need [Rust](https://rustup.rs), a C compiler and CMake. The branches hold different versions:

| Branch | What it holds |
|---|---|
| [`linux-android`](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/tree/linux-android) | The full game for Windows, Linux and Android. Releases are tagged here. |
| [`extensions`](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/tree/extensions) | The full game for Windows only |
| [`verify-oracle`](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/tree/verify-oracle) | Tools that check the port against the original code |
| [`main`](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/tree/main) | The first Windows version, without the features above |

```sh
git clone -b linux-android https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly.git
cd Snatcher-Sega-CD-Disassembly/snatcher-rs
cargo build --release
```

The program is then in `target/release`. The [detailed guide](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/blob/linux-android/snatcher-rs/README.md) covers the Linux packages to install, building the APK, and every setting.

## How it's checked

A separate tool runs the original machine code and the translation side by side with the same input, then compares what they show, the choices offered and the timing. In the latest comparison, across 59 scenarios:

- the two made the same choices in every scenario
- the port was typically within 3 frames of the original
- the differences examined were animations caught at a slightly different moment

Sound output isn't part of that comparison. The [working notes](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/blob/linux-android/docs/NOTES.md) explain how the game works and how the port was made.

## Licence

This project's own work is under the [MIT licence](LICENSE): anyone can use, change and share it, including commercially, as long as the licence notice stays with it. It comes with no warranty.

The licence covers only what the project's author can license. It gives no rights to Snatcher itself, including its code, story, script, art and music, which belong to Konami. The libraries and the CRT filter keep their own licences.

## Credits and legal

- Snatcher is the property of Konami. This is an unofficial project, not affiliated with or endorsed by Konami or Sega.
- The CRT filter is [Lola Retro](https://github.com/zoran123456/lola-retro) by Zoki, under the MIT licence, with small changes.
- Controller support uses [SDL](https://www.libsdl.org). Each release lists all the libraries it uses in `LICENSES.txt`.
