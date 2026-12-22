The native port of Snatcher (Sega CD, USA) for Windows, Linux and Android.

## Changes since {last}
{changes}

## Downloads
**No game data is included.** You need your own image of the USA Sega CD disc, as a `.chd`, or a `.cue` with its `.bin`.

| Version | File | Needs |
|---|---|---|
| Windows | `snatcher-v{version}-windows-x64.zip` | Windows 10 or newer, 64-bit |
| Linux | `snatcher-v{version}-linux-x64.tar.gz` | x86-64, glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36) |
| Android | `snatcher-v{version}-android.apk` | Android 8.0 or newer, ARM64 or x86-64 |
<!-- extras -->
| Subtitles and hints (optional) | `snatcher-v{version}-subtitles-and-hints.zip` | Any version above |
<!-- /extras -->

**Windows and Linux:** unpack, put the disc image beside the program, and run it.

**Android:** install the APK, over the last version if you have it, and start it once. It says where the disc image goes: `Android/data/io.github.snatcherport/files` on the phone, over USB.

<!-- extras -->
**Subtitles and hints:** unpack both `.tsv` files into the same folder as the disc image. Turn subtitles on in the settings (F1, Game page); hints appear in Metal Gear's menu.

<!-- /extras -->
## Known limits
- Android has no CRT filter yet.
- This release was built automatically. The automatic tests run on Windows and Linux, and the Android version is only built. It may not have been tried on a real phone or a Linux desktop.
- Windows may warn that the program is from an unknown publisher, as it isn't signed. The APK is signed with a debug key.

Licences of the libraries used are in `LICENSES.txt`. Checksums are in `SHA256SUMS.txt`.
