<div align="center">

# Snatcher (Sega CD) native port

A native port of the Sega CD version of Snatcher for Windows, Linux and Android.

[![Latest release](https://img.shields.io/github/v/release/seanrb93/Snatcher-Sega-CD-Disassembly?label=release)](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/seanrb93/Snatcher-Sega-CD-Disassembly/release.yml?branch=linux-android&label=build)](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/actions/workflows/release.yml)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20Linux%20%7C%20Android-blue)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-green)](LICENSE)

<img src="docs/screenshots/title.png" width="640" alt="The gold Snatcher title screen">

</div>

## Overview

This project is a native port of the USA Sega CD release of Snatcher. The original 68000 machine code has been translated into Rust, and the console's video and sound hardware is reimplemented in software. No emulator or BIOS is required.

The port also adds subtitles, hints, modern controls and display options.

> [!IMPORTANT]
> The game itself is not included. A disc image of the USA Sega CD version is required to play.

## Screenshots

<table>
  <tr>
    <td width="50%" valign="top"><img src="docs/screenshots/subtitles.png" alt="Mika at the reception desk, with a subtitle beside Gillian's portrait"><br>Subtitles for voiced scenes</td>
    <td width="50%" valign="top"><img src="docs/screenshots/commands.png" alt="The command menu at Junker Headquarters, with the first command greyed out"><br>Exhausted commands shown in grey</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/screenshots/hint.png" alt="Gillian thinking over what to do next"><br>In-game hints</td>
    <td width="50%" valign="top"><img src="docs/screenshots/log.png" alt="The dialogue log, with voiced lines in light blue"><br>Dialogue log</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/screenshots/settings.png" alt="The Game page of the settings screen"><br>Settings menu</td>
    <td width="50%" valign="top"><img src="docs/screenshots/crt.jpg" alt="A street in the intro, with a curved screen and scanlines"><br>CRT filter</td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/screenshots/border.png" alt="Widescreen, with Jamie and Gillian on either side of the picture"><br>Widescreen border</td>
  </tr>
</table>

## Features

**Gameplay**

- Keyboard, mouse, touchscreen and controller support, with rebindable controls
- Optional mouse aiming in shooting sections
- Controller rumble
- Fast-forward, adjustable text speed and auto-advance
- Auto-save, and loading from Metal Gear's menu

**Story**

- Subtitles for voiced scenes, with adjustable size and background
- Hints on request through Metal Gear's menu or Gillian's thoughts
- Scrollable dialogue log
- Exhausted commands shown in grey

**Display and audio**

- CRT, scanline and smoothing filters
- Five widescreen borders, created from the artwork on the disc
- Separate volume controls for music, sound effects and voices
- Dialogue log on the second screen of dual-screen Android handhelds, such as the AYN Thor

Controllers and dual-screen support have not yet been tested on Android hardware.

## Requirements

**Disc image:** the USA Sega CD version of Snatcher, as a `.chd` file or a `.cue` file with its `.bin`. Other versions are not supported.

| Platform | Minimum version |
|---|---|
| Windows | Windows 10, 64-bit |
| Linux | Ubuntu 22.04, Debian 12, Fedora 36 or equivalent (x86-64, glibc 2.35) |
| Android | Android 8.0, 64-bit |

## Installation

Downloads for all platforms are on the [releases page](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/releases/latest).

### Windows and Linux

1. Extract the download to its own folder.
2. Run `snatcher.exe` on Windows, or `./snatcher` on Linux.
3. Select the disc image when prompted. This is only needed on first launch.

Windows may show an unknown publisher warning, as the program is not signed.

If no file window opens on Linux, place the disc image in the same folder as the program and restart it.

### Android

1. Copy the disc image to the device and install the APK.
2. Open the app and select the disc image when prompted. For `.cue` and `.bin` images, select both files together.

### Files

The selected disc image is copied to the game's folder on first launch, and the selected file is not needed afterwards. Saves and settings are stored in the same place:

| Platform | Location |
|---|---|
| Windows, Linux | The folder containing the program |
| Android | `Android/data/io.github.snatcherport/files` |

Custom subtitles and hints can be used by placing a `subtitles.tsv` or `hints.tsv` file in this folder.

Settings from earlier versions are kept, so subtitles may need to be enabled after updating from a version before v1.0.10.

## Controls

These are the default controls.

| Action | Keyboard | Controller | Mouse | Touchscreen |
|---|---|---|---|---|
| Move | Arrow keys | D-pad or left stick | Move pointer | Drag |
| Select, shoot | C | Bottom button | Left click | Tap, or lift after dragging |
| Cancel | X | Right button | Right click | Hold, second finger or Back |
| Draw blaster | Z | Left button | Right click | Hold, second finger or Back |
| Start | Enter | Start | | |
| Pause | P | Start | | Three fingers |
| Fast-forward | Hold Tab | Hold right trigger | | Three-finger menu |
| Dialogue log | L | Left shoulder | | Three-finger menu |
| Hint | H | Right shoulder | | |
| Settings | F1 | Back, Create or Minus | | Three-finger menu |
| Fullscreen | F11 or Alt+Enter | | | |
| Exit fullscreen, quit | Esc | | | |

Hints are also available in the game's menus, under **HINT** or **THINK**.

On Windows and Linux, drawing the blaster, aiming and shooting with the mouse require **Aim with mouse** to be enabled in the settings.

## Building from source

Building requires [Rust](https://rustup.rs), a C compiler and CMake.

```sh
git clone -b linux-android https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly.git
cd Snatcher-Sega-CD-Disassembly/snatcher-rs
cargo build --release
```

The compiled program is placed in `target/release`. Subtitle and hint text is not part of the source code and is only included in the official releases.

The [build guide](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/blob/linux-android/snatcher-rs/README.md) covers Linux dependencies and the Android build.

### Branches

| Branch | Contents |
|---|---|
| [`linux-android`](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/tree/linux-android) | Full version for all platforms, used for releases |
| [`extensions`](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/tree/extensions) | Full version for Windows only |
| [`verify-oracle`](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/tree/verify-oracle) | Tools for comparing the port with the original code |
| [`main`](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/tree/main) | Initial Windows version, without the added features |

## Accuracy

The port has been tested against the original machine code by running both with identical input. Across 59 test scenarios, the available choices matched in every case, and timing was typically within 3 frames of the original. Audio output was not included in these tests.

Technical details are documented in the [development notes](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/blob/linux-android/docs/NOTES.md).

## Licence

This project is released under the [MIT licence](LICENSE). The licence does not cover Snatcher itself.

Snatcher, including the artwork and text shown in the screenshots, is the property of Konami. This is an unofficial project and is not affiliated with or endorsed by Konami or Sega.

## Credits

- [Lola Retro](https://github.com/zoran123456/lola-retro) by Zoki: CRT filter, MIT licence, with minor changes
- [SDL](https://www.libsdl.org): controller support

All other libraries are listed in `LICENSES.txt`, included with each release.
