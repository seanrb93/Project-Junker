# Snatcher for Windows

A native Rust translation of the Sega CD game Snatcher (USA). It uses your own disc image and ships no game data, BIOS or emulator.

Build: `cargo build --release`, then run `target/release/snatcher.exe "path/to/Snatcher (USA).cue"`, or put the exe next to the `.cue`.

Keys: arrows = D-pad, Z = A, X = B, C = C, Enter = Start, hold Tab = fast-forward, L = dialogue log, F1 = settings, Alt+Enter or F11 = fullscreen, Esc = leave fullscreen, or quit.

Controllers: Xbox, PlayStation, Switch and most others. Buttons go by position: left = draw blaster, bottom = select and shoot, right = cancel, plus Start and the D-pad or left stick. Hold the right trigger to fast-forward. The left shoulder opens the dialogue log, and Back (Create on PlayStation, Minus on Switch) the settings. All of it can be rebound there.

Start or P pauses and resumes once the game is under way, cutscenes included; in the title and the intro Start is the game's own, and P still pauses. F1 opens the settings anywhere, and so does the SETTINGS line added to the title menu. The CRT filter is [Lola Retro](https://github.com/zoran123456/lola-retro) by Zoki (MIT licence, in `shaders/lola-retro`, with the overscan changed so that the whole picture shows), which needs OpenGL 3.3; without it, a simpler built-in filter takes its place and `snatcher_crt_error.txt` says why. Aim with mouse, on the settings' Game page, plays the shooting sections as with the light gun, with the mouse: left button or the shoot button fires, right button or the blaster button draws. The settings screen has picture options (scaling, filters, brightness, fullscreen), sound options (volumes, output filter, stereo or mono), text speed, auto-advance for the text, which slot the game auto-saves to, rumble on shots and hits, and every key and button. Auto-saves show a brief Saved notice. The mouse pointer hides itself after 3 seconds without moving, except while it's aiming the blaster. It's all kept in `snatcher.ini` next to the `.cue`, along with `load_speed`, `pause_on_focus_loss`, `fast_forward_speed` and `follow_display`, which are only in the file.

Saves go in `<cue name>.sav` next to the image.

How it was made and checked: `../docs/NOTES.md`.
