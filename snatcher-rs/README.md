# Snatcher for Windows

A native Rust translation of the Sega CD game Snatcher (USA). It uses your own disc image and ships no game data, BIOS or emulator.

Build: `cargo build --release`, then run `target/release/project-junker.exe "path/to/Snatcher (USA).cue"`, or put the exe next to the `.cue`.

Keys: arrows = D-pad, Z = A, X = B, C = C, Enter = Start, Esc = quit. An XInput pad works too (A, B, X = A, B, C).
Saves go in `<cue name>.sav` next to the image.

How it was made and checked: `../docs/NOTES.md`.
