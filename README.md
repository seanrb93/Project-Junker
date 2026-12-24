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
> The game itself is not included. You must provide a disc image of the USA Sega CD version to play. Only images you have the right to use should be used.

## Quick start

1. Download the latest release for your platform.
2. Extract it to a folder of your own, or install the APK on Android.
3. Start the program and select a disc image.
4. Use a `.chd` image, or a `.cue` file and its `.bin` file.

The disc image is copied into the game's data folder on first launch. It is not needed as a separate file after that.

## Contents

- [Features](#features)
- [Screenshots](#screenshots)
- [Requirements](#requirements)
- [Installation](#installation)
- [Controls](#controls)
- [Troubleshooting](#troubleshooting)
- [Building from source](#building-from-source)
- [Accuracy](#accuracy)
- [Licence](#licence)
- [Credits](#credits)

## Features

**Gameplay**

- Keyboard, mouse, touchscreen and controller support, with rebindable controls
- Optional mouse aiming in shooting sections
- Controller rumble
- Fast-forward, adjustable text speed and auto-advance
- Auto-save and loading from Metal Gear's menu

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

Controller and dual-screen support have not yet been tested on Android hardware.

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
    <td colspan="2" align="center"><img src="docs/screenshots/border.png" alt="Widescreen, with Jamie and Gillian on either side of the picture"><br>Borders</td>
  </tr>
</table>

## Requirements

**Disc image:** the USA Sega CD version of Snatcher, as a `.chd` file or a `.cue` file with its `.bin` file. Other versions are not supported.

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

Windows may show an unknown publisher warning because the program is not signed.

If no file window opens on Linux, place the disc image in the same folder as the program and restart it.

### Android

1. Copy the disc image to the device and install the APK.
2. Open the app and select the disc image when prompted.
3. For `.cue` and `.bin` images, select both files together.

### Game data files

Saves and settings are stored beside the copied disc image. Custom subtitles and hints can be added as `subtitles.tsv` or `hints.tsv` in the same folder.

| Platform | Location |
|---|---|
| Windows, Linux | The folder containing `snatcher.exe` or `snatcher` |
| Android | `Android/data/io.github.snatcherport/files` |

Settings from earlier versions are kept. Subtitles may need to be enabled after updating from a version before v1.0.10.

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

## Troubleshooting

### The wrong disc or disc format

Only the USA Sega CD release is supported. Use a `.chd` or a `.cue` image that references the correct `.bin` file. A `.cue` without its matching `.bin`, or a disc image from another region, will not start.

### No disc picker opens on Linux

Keep the disc image beside the `snatcher` executable and restart the program. A `.chd` or `.cue` can be placed there for the next launch.

### The disc image is copied again

The game copies the selected image into its data folder on first launch. If it keeps asking for the image, confirm that the program still has write access to its folder or to the Android app data folder.

### Saves or settings are missing

Check the [game data files](#game-data-files) location for your platform. Do not move a save independently of the disc image and application data folder unless you understand how the save format is stored.

## Building from source

Building requires [Rust](https://rustup.rs), a C compiler and CMake.

```sh
git clone -b linux-android https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly.git
cd Snatcher-Sega-CD-Disassembly/snatcher-rs
cargo build --release
```

The compiled program is placed in `target/release`. Subtitle and hint text is not part of the source code and is only included in official releases.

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
