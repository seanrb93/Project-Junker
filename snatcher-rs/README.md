# Snatcher for Windows

A native Rust translation of the Sega CD game Snatcher (USA). It uses your own disc image and ships no game data, BIOS or emulator.

Build: `cargo build --release`, then run `target/release/snatcher.exe "path/to/Snatcher (USA).cue"`, or put the exe next to the `.cue`.

Keys: arrows = D-pad, Z = A, X = B, C = C, Enter = Start, hold Tab = fast-forward, L = dialogue log, F1 = settings, Alt+Enter or F11 = fullscreen, Esc = leave fullscreen, or quit.

Controllers: Xbox, PlayStation, Switch and most others. Buttons go by position: bottom = A, right = B, left = C, plus Start and the D-pad or left stick. Hold the right trigger to fast-forward. Back (Create on PlayStation, Minus on Switch) opens the dialogue log; hold it for the settings.

F1 opens the settings anywhere, and so does the SETTINGS line added to the title menu. The settings screen has picture options (scaling, filters, brightness, fullscreen), sound options (volumes, output filter, stereo or mono), text speed, and every key and button. It's all kept in `snatcher.ini` next to the `.cue`, along with `load_speed`, `pause_on_focus_loss`, `fast_forward_speed` and `follow_display`, which are only in the file.

Saves go in `<cue name>.sav` next to the image.

How it was made and checked: `../docs/NOTES.md`.
