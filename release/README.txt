PROJECT JUNKER - unofficial native port of Snatcher (Sega CD, USA)

This is a program that plays the game from your own disc. The game itself isn't
included: you need your own image of the USA Sega CD disc, as a .chd, or
a .cue with its .bin.

UPDATING FROM v1.0.10 OR EARLIER (when the program was called snatcher)
  On Windows and Linux, put the new program in the same folder as the old one to
  keep your saves and settings, then delete the old program. On Android, install
  over the old app.

WINDOWS (10 or newer, 64-bit)
  Put project-junker.exe in a folder of its own and run it. The first time, click to
  choose your disc image: the game copies it beside itself and starts.

LINUX (x86-64, glibc 2.35 or newer: Ubuntu 22.04, Debian 12, Fedora 36...)
  The same, with ./project-junker. If no file dialog opens, copy the disc image
  beside the program.
  Or: ./project-junker "path/to/Snatcher (USA).cue"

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

Subtitles start on. Turn them off in the settings, on the Game page. If you've
played an earlier version your own setting is kept, so they may be off. For a
hint, choose HINT in Metal Gear's menu, THINK where he isn't there, or press H.

The program's licence is in LICENSE.txt, and those of the libraries it uses are
in LICENSES.txt.
