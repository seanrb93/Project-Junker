# Snatcher (Sega CD, USA) → native Rust port: working notes

Facts here were checked against the disc, the code or the reference emulator unless marked *unverified*.

## Layout of this project
- `game/` (ignored by git): where the game is played from: `project-junker.exe` copied from the build, the user's disc image
  (`Snatcher (USA).bin/.cue`, read at runtime), saves, `snatcher.ini`, `subtitles.tsv` and `hints.tsv`.
  The port ships no game data. Nothing of the user's is kept in `target/`, so `cargo clean` is safe.
- `work/`: extracted files, memory images, Ghidra project and exports, reference captures (not source).
- `snatcher-rs/src/hw/`: native hardware replacement (gate array, CD, sound, backup RAM).
- `snatcher-rs/src/stage.rs`, `stage_gl.rs`: what the game shows, called directly by its routines in place of the VDP, and the GPU drawing.
- `snatcher-rs/examples/`: `headless.rs` (the game with no window, a scripted pad, frame and sound dumps) and
  `scene_decode.rs` (scene pictures straight from the disc).

The translation is finished, and the tools used to make and check it were removed on 2026-11-11: the oracle (the
original 68k code run on the native hardware model through the `m68000` crate), the reference-emulator scripts
(Genesis Plus GX through libretro), the sound-chip comparison, the disassembly helpers, the Ghidra export script and
the translators' guide. They are in git history before that date. The sections below that mention them describe how
the port was made and checked.

## Code on the disc (everything that must be translated)
| Code | Source | Runs at | CPU | Notes |
|---|---|---|---|---|
| IP | sys area `0x200..0x6800` | `$FF0000` | main | VDP, input, V-INT state machine |
| main overlay | sys area `0x7B00`, 720 bytes | `$FFE100` | main | copied through Word RAM `$237800`; cartridge save slots |
| SP | sys area `0x6800..0x8000` | `$6000` | sub | ISO9660 reader (coroutine style), PCM init |
| SUBCODE.BIN | file | `$D400` | sub | game engine, script VM; jump table at start |
| DATA_D0/D1/D2/Y16 | files, 3-pointer header | `$28000` | sub | overlays with code; entry pointer at `$28008` |

All other `DATA_*` (2-pointer header) and `SP00..SP38` contain no `rts` patterns: script bytecode and assets.
Only one of the overlays is resident at a time. `$D832` is the file-name table used by `$D7EA` (load file D1 to A1).

Ghidra exports under-report: `functions.idx.txt` shows 270 sub functions while SUBCODE alone has 487 `rts`, because
code reached through word-offset jump tables isn't discovered; oracle coverage seeded the rest.

## Scene pictures on the disc
`examples/scene_decode.rs` decodes the pictures in the window above the text straight from the `DATA_*.BIN` files,
without running the game, and matches the screen pixel for pixel (planes, and sprites that start visible). The file
loads at `$28000`; the long at +4 points at the scene table (word offsets to records, `$F68E`). A record is
`type, length, data` entries up to a byte >= `$80` (`$F6A6`): 0 palette script (`$E41A`; colours stored plain, offset
`$20` is lines 1-3), 1 graphics list (`long src, word delay, word VRAM`; src is a length word then the LZ stream that
`$F348` and `$FF1996` both unpack; `$C000` plane B, `$E000` plane A), 2 sprite objects (`$F708`). H32, 32x32 planes,
window x 32..223, y 8..135. The title art is DATA_D2 scene 0, plane A; the Konami logo is in the system area.
Records that rely on scrolling or on graphics already in VRAM don't come out right on their own.

## Hardware behaviour the game depends on
- V-INT must arrive about 112 main cycles after the vblank status flag rises. `$FF2D34` polls the flag while nested
  V-INTs are possible; if flag and interrupt coincide, the poll never sees it and the game hangs.
- V-INT nests by design: the handler lowers SR at `$FF087E`, busy flag `$FFE028` routes re-entry to a short path.
- Word RAM DMA is delayed one word: first word stored is the stale FIFO latch, the rest are shifted. The game programs
  source+2 and rewrites the first word by hand (`$FF1750`). Without this model, text is garbled.
- Sub program entries (table at `$6020`): init `$602E`, main `$60A8`, INT2 `$60BE`, user `$629C`. SP_init needs main to
  run (waits for DMNA), and INT2 must stay masked until it returns.
- SUBCODE's main loop never returns; it spins on flags cleared by INT2 code (`tst.b $9B44`).

## BIOS replaced natively
- Main: `$364` (license screen, currently skipped: *TODO port*), `$368` (store V-INT pointer at `$FFFD08`), `$28C`
  (reset to BIOS, reached when sub sets `$FF800F` bit 7), `$FFFDAE` (BRM for RAM cartridge).
- Sub `$5F22` CDBIOS. Without bit 7 a command is queued for the drive task:
  `$03` stop, `$08` ROM pause, `$10` drive init, `$12` MSCPLAY1: play one track, then pause with status `$0500` (A0→track word; BIOS table at `$2AE4`, `$12` → `$3022` → state `$26` = `$32A6`; `$11` plays on, `$13` repeats), `$20` ROMREADN (A0→start,count).
  With bit 7 it's immediate: `$81` CDBSTAT, `$84` pause timer, `$89` CDC stop, `$8A` CDCSTAT, `$8B` CDCREAD, `$8C` CDCTRN, `$8D` CDCACK.
- Sub `$5F10`: wait for BIOS tick. `$5F16`: BRM.
- CDBSTAT status word: `$0000` stopped, `$0100` audio playing, `$0500` ROM read/paused (BIOS writes to `$5AD2`, reference state).
- BRM: API contract read from sub BIOS `$443A..$53F0`; byte-level layout (Reed-Solomon) deliberately not reproduced.
  Free blocks start at `$7D`; one extra block per second file; flag≠0 means 0x20 data bytes per block.

- CD time matters: DATA_D1 (attract/intro) is driven by the CD audio position via `$787A`. CDBSTAT block format is in
  `Cd::status_block`, taken from reference captures.
- Status words: `$0808` seek for ROM, `$0101` reading, `$0500` paused (also automatically after the last sector),
  `$0800` seek for audio, `$0100` playing. Seek latency is approximate (*unverified against hardware*).
- `$5F10` waits for the next INT2 (flag `$5EA4`), sector rate is 75/s (one per 209 lines).
- H-INT is used for raster effects: vector word comes from `$A12006` (level 4 vector reads `$00FF:<vec>`), and the
  pending flag is delivered when reg 0 bit 4 is set. Rendering must happen line by line.
- Sub level-3 timer: reload `$FF8031`, period (n+1)*30.72us, vector slot patched at `$5F84`; drives the sound driver `$15106`.
- PCM chip registers are on odd bytes; the driver reads play position back from `$FF0021+4n`.
- Main CPU also drives YM2612/PSG for effects (`$FF408A`, A2=`$A04000`). FM synthesis is not implemented yet.

## Known differences from the reference
- Genesis Plus GX emulates a RAM cartridge, so the reference shows the "CD Backup RAM Cart SET" menu. A console with
  no cartridge skips it, and so does the port for now. Cartridge support is not implemented.

## Translation method (decided)
1. Oracle runs the original code on the native hardware model; compare screens against Genesis Plus GX.
2. Translate function by function into Rust with the same register interface. In the oracle, a translated function
   replaces its 68k original at the entry PC, and a check mode runs both on real inputs and compares results.
3. When no 68k code remains in use, the interpreter is dropped: it is a dev-dependency only and never ships.

Oracle modes: `NATIVE=2` runs translation and original on the same state and reports differences, `NATIVE=1` lets
translations replace originals. Address registers are compared on 24 bits: the PC's top byte depends on how a routine was
entered, so `lea (d,pc)` results differ only there.

Timing lesson: translated code must still take time. With zero-cost translations, main set and cleared its handshake flag
within one slice and the sub CPU never saw it (hang at `$6064`). The oracle now charges 8 cycles per bus access.

Scheduler (`src/sched.rs`): each CPU's translated code runs on its own fiber (`src/hw/fiber.rs`) with strict hand-over: Windows fibers on Windows, and elsewhere (Linux and Android, x86_64 and ARM64) a few lines of assembly that swap stacks and the callee-saved registers. Headless runs give byte-identical frames and sound on Windows and Linux. Android (`snatcher-android/`) builds `src/main.rs` into a library entered from `android_main`; it draws through OpenGL ES 3 (`src/gl_present.rs`, the same shaders as the desktop's), asks for the disc image with Android's file picker (`src/no_disc.rs`), reads controllers through SDL by way of a Java activity (`SnatcherActivity.java`), maps touch to the mouse (`src/touch.rs`), and shows the dialogue log on a second screen (`src/second_screen.rs`, `SecondScreen.java`, `LogPage.java`), and loads subtitles and hints through the file picker (`src/extras.rs`).
Bus accesses count as elapsed time (8 cycles each) and are the preemption points: the other CPU runs and interrupts are
taken there, including V-INT nesting. Register-only delay loops call `main_delay` / `sub_delay`. The file driver's coroutine trick
(popping its return address into `$922(a5)`) is a `match` on the 68k resume addresses, which stay in RAM as in the original.

Oracle checks: `NATIVE_SUB=2` compares each non-blocking sub routine with its original on two throwaway copies of the machine, then
lets the original carry on for real. `FUZZ=frame,...` does the same from random registers and slightly damaged RAM, to reach paths the
game hasn't reached. Mismatches that come from the method, not the translation: stray pointers reading the original's pushed stack
data, stray writes over code (the original then runs the damage, the translation doesn't), out-of-range table indexes (translations panic,
originals run off into junk), and random D7 in `transfer_list` (always $0F in the game). `MONKEY=seed` presses random buttons.

Lessons from the first playtest:
- Interrupts must be taken as soon as the mask drops (`set_main_mask` / `set_sub_mask`), not at the next periodic check. V-INT lowers the mask and
  then writes the value the pending H-INT handler compares against; taking it later gave a one-frame bad scroll when a menu opened.
- All clocks derive from `MASTER_CLOCK` and `LINE_MCLK` (a line is 488 4/7 main cycles). The mixer only emits a sample when all four sources have one, so a source
  running even 0.13% fast (PCM did) builds up latency for as long as the game runs: voices drifted out of sync.

Sound was checked note by note with a comparison tool (since removed): it built a small Mega Drive test program (no game data) that plays the game's own instruments, a logged
register set, and synthetic cases on the reference, played the same writes through the port's chips, and compared waveforms. That found: the YM2612's 9-bit DAC with its
offset around zero (the "ladder effect", which quiet notes depend on), the PSG's period (N, not N+1), and the output filter (one pole about 10.7 kHz, calibrated to the reference emulator, not measured on a console).

RF5C164 end marker: a step that reads $FF only reloads the address from the loop start, with no advance. The sound driver ($15974) decides a sample has finished when the play position equals
its stop address exactly, and script command $1016C waits for that with a 3600-frame timeout. Advancing after the reload meant the position never matched: 60-second stalls wherever a script waits for a sound effect.
Replaying from a real save: `SAV=<file> CDLOG=1 headless ...` with a pad script.

Settings (`src/settings.rs`, `settings_screen.rs`, `picture.rs`): the game's options screen is skipped by `Machine::skip_options`, leaving through its normal exit ($290E2). The front end holds the game's control preset at 0 and rebinds before the game, so its A, B and C are the console pad's. Port options are off by default on `Machine`, so comparison runs still compare the original behaviour. Text speed works on the printer's delay at $9721; delays above 2 frames count as the script's pauses and survive Fast and Slow. Auto-advance stands in for the press in $137E8, the wait at the end of a page: enough frames for the page's glyphs, and the sound driver quiet ($1511E, as at $1016C). Auto-save runs at the top of the command menu's loop ($11004), once every 10 minutes of the game's play clock ($79EA) at most, only when the menu lists USE METAL GEAR, whose own menu holds the game's SAVE: it packs with $14F12 as the script's save does and writes one of the four normal slots: the one chosen in the settings, whatever is in it (the settings say if that will replace a save), or else the last free, which never replaces one. Which slot is its own stays in the `.sav`, after the files, with a hash, so that a slot the player has saved over since is left alone.

## Status
- Everything is translated: IP, overlay at `$FFE100`, FM/PSG driver, SP, SUBCODE, DATA_D0/D1/D2/Y16. The 68k interpreter used along the way is gone.
- Game binary: `src/main.rs` (winit, softbuffer, cpal). `examples/headless.rs` runs the same scheduler with a scripted pad and dumps frames and audio.
- Sound: YM2612 (`hw/ym2612.rs`), PSG (`hw/psg.rs`), mixer with CD audio (`hw/audio.rs`). Written from documented chip behaviour; levels compared with the
  reference by RMS and peak only, not sample by sample.
- Saves: backup RAM store persisted to `<cue name>.sav`, checked once a second.

## Known departures from the console
- `$364` (BIOS license/logo screen shown before the game) isn't reproduced: it is firmware, and no BIOS is used. The game starts at `$FF0584`.
- `jmp $28C` (leave for the BIOS menu) restarts the game.
- No RAM cartridge (behaves as a console with none). No real Justifier light gun: its level 2 handler at `$FF148A` and the H/V counter aren't modelled. "Aim with mouse" puts a `LightGun` in port 2 that identifies as the game's type 1 device and answers its buttons, and `port2_position_body` stores the counters the handler would have, from the mouse. The one white frame on the trigger is left out, as nothing needs it to see by.
- `$FF0000` security data isn't checked. BRM is the semantic store, so `.sav` isn't a raw backup RAM image.
- Timing of translated code is per bus access, not per instruction: frame-exact equality with the original isn't expected or tested; state equality per routine is.
