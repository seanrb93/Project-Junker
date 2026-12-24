<div align="center">

# Snatcher (Sega CD) native port

**The USA Sega CD version of Snatcher, running natively on Windows, Linux and Android.**

[![Latest release](https://img.shields.io/github/v/release/seanrb93/Snatcher-Sega-CD-Disassembly?label=release)](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/seanrb93/Snatcher-Sega-CD-Disassembly/release.yml?branch=linux-android&label=build)](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/actions/workflows/release.yml)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20Linux%20%7C%20Android-blue)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-green)](LICENSE)

[Download](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/releases/latest) · [Features](#features) · [Getting started](#getting-started) · [Controls](#controls) · [Building](#building-from-source)

<img src="docs/screenshots/title.png" width="640" alt="The gold Snatcher title screen">

</div>

## About

The game's own code has been translated, routine by routine, from the console's 68000 machine code into Rust. There is no CPU emulator and no BIOS. The console's video and sound chips are reimplemented in software.

On top of the original game, the port adds subtitles for the voiced scenes, optional hints, a dialogue log, modern controls and a choice of picture filters.

> [!IMPORTANT]
> **You need your own disc.** The game itself isn't included. The port plays from your own image of the USA Sega CD disc: a `.chd`, or a `.cue` with its `.bin`.

## Screenshots

<table>
  <tr>
    <td width="50%" valign="top"><img src="docs/screenshots/subtitles.png" alt="Mika at the reception desk, with a subtitle beside Gillian's portrait"><br><b>Subtitles</b> for voiced scenes</td>
    <td width="50%" valign="top"><img src="docs/screenshots/commands.png" alt="The command menu at Junker Headquarters, with the first command greyed out"><br><b>Used commands dimmed,</b> so you can see what's left to try</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/screenshots/hint.png" alt="Gillian thinking over what to do next"><br><b>Hints</b> in the game's own style, only when you ask</td>
    <td width="50%" valign="top"><img src="docs/screenshots/log.png" alt="The dialogue log, with voiced lines in light blue"><br><b>Dialogue log</b> of what's been said, including subtitled speech</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/screenshots/shooting.png" alt="The shooting range, with targets on a three by three grid"><br><b>Shooting sections,</b> which you can aim with the mouse</td>
    <td width="50%" valign="top"><img src="docs/screenshots/settings.png" alt="The Game page of the settings screen"><br><b>Settings</b> inside the game</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/screenshots/no-filter.png" alt="A street in the intro, with sharp pixels"><br><b>No filter</b></td>
    <td width="50%" valign="top"><img src="docs/screenshots/crt.jpg" alt="The same street, with a curved screen and scanlines"><br><b>CRT filter</b></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/screenshots/border.png" alt="Widescreen, with Jamie and Gillian on either side of the picture"><br><b>Borders</b> for widescreen displays, made from the art on your disc</td>
  </tr>
</table>

## Features

**Playing**

- Keyboard, mouse, touch and controller support, with keys and buttons you can rebind
- Optional mouse aiming in the shooting sections, and controller rumble on shots and hits
- Fast-forward, adjustable text speed and auto-advance
- Loading from Metal Gear's menu, and auto-save to a slot you choose

**Following the story**

- Subtitles for voiced scenes, with a larger size and a dark box if you want them
- Hints when you ask, given by Metal Gear or thought by Gillian
- A dialogue log you can scroll back through
- Used commands dimmed once they have nothing new to say

**Picture and sound**

- CRT, scanline and smooth filters, 4:3 or stretched scaling, brightness and fullscreen
- Five borders for widescreen displays, made from the art on your disc
- Separate volumes for CD music, synthesised sound and voices, in stereo or mono

**On Android**

- Tap, drag and two-finger controls, with no buttons covering the picture
- On handhelds with a second screen, such as the AYN Thor, the dialogue log stays open on it

Controllers and the second-screen log haven't been tested on a real Android device.

### Subtitles and hints

Both are built into the releases. Subtitles start on; turn them off on the settings' Game page. If you've played an earlier version, your own setting is kept, so they may be off. To use your own text instead, put a `subtitles.tsv` or `hints.tsv` in the folder with the game's copy of the disc image.

## Download

Get the latest version from the [Releases page](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/releases/latest).

| Version | File | Needs |
|---|---|---|
| Windows | `…-windows-x64.zip` | Windows 10 or newer, 64-bit |
| Linux | `…-linux-x64.tar.gz` | x86-64, glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36) |
| Android | `….apk` | Android 8.0 or newer, 64-bit |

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

With a mouse, click to choose and right-click to go back. To aim with it in the shooting sections, turn on **Aim with mouse** on the settings' Game page: the left button then fires and the right draws the blaster.

On a touchscreen, tap to choose, or drag to point and lift to choose. To go back, hold still, touch with a second finger or press Back. In the shooting sections those draw the blaster, and a tap then fires. Touch with three fingers to pause, and to reach the dialogue log, fast-forward and the settings.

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

The program is then in `target/release`. The subtitle and hint texts aren't in the repository, so a program you build yourself has none unless you supply your own. The [detailed guide](https://github.com/seanrb93/Snatcher-Sega-CD-Disassembly/blob/linux-android/snatcher-rs/README.md) covers the Linux packages to install, building the APK, and every setting.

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

- The screenshots show Snatcher, whose art and text belong to Konami. They were captured from this port.
- Snatcher is the property of Konami. This is an unofficial project, not affiliated with or endorsed by Konami or Sega.
- The CRT filter is [Lola Retro](https://github.com/zoran123456/lola-retro) by Zoki, under the MIT licence, with small changes.
- Controller support uses [SDL](https://www.libsdl.org). Each release lists all the libraries it uses in `LICENSES.txt`.
