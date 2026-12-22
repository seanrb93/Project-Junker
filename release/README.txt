SNATCHER (Sega CD, USA) - native port

This is a program that plays the game from your own disc. No game data is
included: you need your own image of the USA Sega CD disc, as a .chd, or
a .cue with its .bin.

WINDOWS (10 or newer, 64-bit)
  Put snatcher.exe in a folder of its own with the disc image, and run it.

LINUX (x86-64, glibc 2.35 or newer: Ubuntu 22.04, Debian 12, Fedora 36...)
  Put snatcher in a folder with the disc image and run ./snatcher
  Or: ./snatcher "path/to/Snatcher (USA).cue"

ANDROID (8.0 or newer)
  Install the APK and start it once: it says where the disc image goes,
  Android/data/io.github.snatcherport/files on the phone, over USB.
  Tap to choose, or drag to point and lift to choose. Hold still, touch with a
  second finger or press Back to go back. When shooting, those draw the
  blaster, and a tap then fires.
  Touch with three fingers to pause, and for the dialogue log, fast-forward
  and settings.
  The CRT filter isn't available on Android yet.

KEYS (controllers work too, on Android as well)
  Arrows  D-pad          Enter  Start         P    pause
  Z X C   A B C          Tab    fast-forward  L    dialogue log
  F1      settings       F11    fullscreen    Esc  leave fullscreen, quit

Saves and settings are kept next to the disc image. Subtitles and hints need
subtitles.tsv and hints.tsv there too; they aren't in this package.

The program's licence is in LICENSE.txt, and those of the libraries it uses are
in LICENSES.txt.
