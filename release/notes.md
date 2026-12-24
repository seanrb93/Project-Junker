Project Junker, the unofficial native port of Snatcher (Sega CD, USA), for Windows, Linux and Android.

## Changes since {last}
{changes}

## Downloads
**The game itself isn't included.** You need your own image of the USA Sega CD disc, as a `.chd`, or a `.cue` with its `.bin`.

| Version | File | Needs |
|---|---|---|
| Windows | `project-junker-v{version}-windows-x64.zip` | Windows 10 or newer, 64-bit |
| Linux | `project-junker-v{version}-linux-x64.tar.gz` | x86-64, glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36) |
| Android | `project-junker-v{version}-android.apk` | Android 8.0 or newer, ARM64 or x86-64 |

**Windows and Linux:** unpack, run it, and choose your disc image when it asks. It's copied beside the program.

**Updating from v1.0.10 or earlier:** the program was called `snatcher` until then. On Windows and Linux, put the new one in the same folder as the old one to keep your saves and settings, then delete the old one. On Android, install over the old app.

**Android:** install the APK, over the last version if you have it, start it, and choose your disc image when it asks: a `.chd`, or the `.cue` and `.bin` selected together. It's copied to `Android/data/io.github.snatcherport/files`.

**Subtitles and hints** are built in. Subtitles start on: turn them off in the settings (F1, or three fingers on a touchscreen; Game page). If you've played an earlier version, your own setting is kept, so they may be off. Hints appear in Metal Gear's menu.

## Known limits
- This release was built automatically. The automatic tests run on Windows and Linux, and the Android version is only built. It may not have been tried on a real phone or a Linux desktop.
- Windows may warn that the program is from an unknown publisher, as it isn't signed. The APK is signed with a debug key.

Licences of the libraries used are in `LICENSES.txt`. Checksums are in `SHA256SUMS.txt`.
