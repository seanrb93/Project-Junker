SNATCHER (Sega CD, USA) - native port

This is a program that plays the game from your own disc. No game data is
included: you need your own image of the USA Sega CD disc, as a .chd, or
a .cue with its .bin.

WINDOWS (10 or newer, 64-bit)
  Put snatcher.exe in a folder of its own and run it. The first time, click to
  choose your disc image: the game copies it beside itself and starts.

LINUX (x86-64, glibc 2.35 or newer: Ubuntu 22.04, Debian 12, Fedora 36...)
  The same, with ./snatcher. If no file dialog opens, copy the disc image
  beside the program.
  Or: ./snatcher "path/to/Snatcher (USA).cue"

ANDROID (8.0 or newer)
  Install the APK, start it, and tap to choose your disc image: a .chd, or the
  .cue and .bin selected together. The game copies it into its own folder,
  Android/data/io.github.snatcherport/files, and starts.
  Tap to choose, or drag to point and lift to choose. Hold still, touch with a
  second finger or press Back to go back. When shooting, those draw the
  blaster, and a tap then fires.
  Touch with three fingers to pause, and for the dialogue log, fast-forward
  and settings.

KEYS (controllers work too, on Android as well)
  Arrows  D-pad          Enter  Start         P    pause
  Z X C   A B C          Tab    fast-forward  L    dialogue log
  F1      settings       F11    fullscreen    Esc  leave fullscreen, quit

Saves and settings are kept next to the game's copy of the disc image.

Subtitles and hints aren't in this package. Download their .zip, and choose it
when the game asks, after the disc image. It only asks once: to add them later,
unpack subtitles.tsv and hints.tsv into the folder with the saves, and turn
subtitles on in the settings.

The program's licence is in LICENSE.txt, and those of the libraries it uses are
in LICENSES.txt.
