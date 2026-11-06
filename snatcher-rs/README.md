# Snatcher for Windows

A native Rust translation of the Sega CD game Snatcher (USA). It uses your own disc image and ships no game data, BIOS or emulator.

Build: `cargo build --release`, then run `target/release/snatcher.exe "path/to/Snatcher (USA).cue"`, or put the exe next to the `.cue`.

Keys: arrows = D-pad, Z = A, X = B, C = C, Enter = Start, hold Tab = fast-forward, L = dialogue log, Alt+Enter or F11 = fullscreen, Esc = leave fullscreen, or quit.

Controllers: Xbox, PlayStation, Switch and most others. Buttons go by position: bottom = A, right = B, left = C, plus Start and the D-pad or left stick. Hold the right trigger to fast-forward. Back (Create on PlayStation, Minus on Switch) opens the dialogue log.

Settings are in `snatcher.ini` next to the `.cue`, written with the defaults on first run: `load_speed` (1 = as on the console), `pause_on_focus_loss`, `fast_forward_speed`, `fullscreen`, `follow_display` (when the display runs at a multiple of the game's rate, such as 60, 120 or 240 Hz).
Saves go in `<cue name>.sav` next to the image.

How it was made and checked: `../docs/NOTES.md`.
