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

**Windows and Linux:** unpack, run it, and choose your disc image when it asks. It's copied beside the program.

**Android:** install the APK, over the last version if you have it, start it, and choose your disc image when it asks: a `.chd`, or the `.cue` and `.bin` selected together. It's copied to `Android/data/io.github.snatcherport/files`.

<!-- extras -->
**Subtitles and hints:** download the `.zip`, and choose it when the game asks, after the disc image. There's no need to unpack it, and it turns subtitles on too. The game only asks once: to add them later, unpack the two `.tsv` files into the folder with the game's copy of the disc image, and turn subtitles on in the settings. Hints appear in Metal Gear's menu.

<!-- /extras -->
## Known limits
- This release was built automatically. The automatic tests run on Windows and Linux, and the Android version is only built. It may not have been tried on a real phone or a Linux desktop.
- Windows may warn that the program is from an unknown publisher, as it isn't signed. The APK is signed with a debug key.

Licences of the libraries used are in `LICENSES.txt`. Checksums are in `SHA256SUMS.txt`.
