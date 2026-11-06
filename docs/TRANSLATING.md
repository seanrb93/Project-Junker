# Translating sub-CPU 68000 code to Rust

Goal: the game must behave identically to the original, including its bugs and quirks. Every translated routine
replaces its 68k original and is automatically compared with it from identical states (registers + all memory).
A translation is an instruction-by-instruction rewrite, not a reimplementation: never guess, simplify, "fix", or
drop a path because it looks unused.

## Read first
- `snatcher-rs/src/game/sub_sp.rs`: the model translation (table at the end, coroutine as a `match` on 68k addresses).
- `snatcher-rs/src/game/mod.rs`: the helpers (`S` bus trait, `call_sub`, `cdbios`, `bios_wait_int2`, `bios_brm`, `abcd`, `divu`, `set_ccr`, flag constants).
- `snatcher-rs/src/cpu.rs`: `Regs` (`d`, `a`, `x n z v c`, `db` / `dw` / `dbf`).

## Sources
- Listing: `work/ghidra/subcode_linear.txt`, one instruction per line, address then text. SUBCODE.BIN loads at $D400.
  The listing is a linear sweep: data embedded in code appears as nonsense instructions (`ori.b`, `.byte`, ...).
- Raw bytes, for jump tables and data: `python tools/sub_dump.py <hexaddr> <hexlen>`.
- Map of call targets: `work/subcode_map.txt`.

## Shape of a translation
```rust
/// $E2FE: one line on what it does, only what you verified from the code.
pub fn name(m: &mut Machine, r: &mut Regs) { ... }
...
pub const TABLE: &[Native] = &[
    Native { pc: 0xE2FE, name: "name", f: name, flags: N | Z, blocking: false },
];
```
- Interface: same registers as the original. At return, **all** of d0-d7 and a0-a6 and all memory must be exactly what the
  original leaves, including scratch values and upper register halves. `move.b`/`move.w` to a data register keep the upper
  bits: use `r.db` / `r.dw`. `moveq` and `move.l` replace all 32 bits. Address registers: `move.w` to `aN` sign-extends.
- Saved registers (`movem.l ...,-(a7)` then restored): keep the values in Rust locals. Translated code does not touch the
  68k stack; a7 stays as it was on entry. If code really addresses the stack (`n(a7)`, popping its caller's return address
  with `addq #4,a7`, or pushing a return address and `rts`), restructure so that behaviour is preserved, explain it in a
  comment and list it in your final report.
- Bus: `m.srb/srw/srl/swb/sww/swl`, `m.stst/sset/sclr` (bit test/set/clear on bytes). Keep the same access sizes, the same order,
  and the same reads for hardware registers (addresses >= $FF0000). Memory reads have no side effects elsewhere, but
  translated code's time is measured by bus accesses, so don't drop or batch loops over memory.
- All addresses 24-bit. `$7842.w` means address $7842; `-$10.w` sign-extends to $FFFFF0. Index registers: `d0.w` sign-extends
  (`r.d[0] as u16 as i16 as i32 as u32`), then `wrapping_add`.
- Condition semantics are exact: `bge/blt/bgt/ble` on `cmp/sub` are signed comparisons at the operand size; `bcs/bcc/bhi/bls` are
  unsigned; `bmi/bpl` test the top bit of the result. `dbf`-style loops: `r.dbf(n)`. `dbcc`-style: the condition is checked first.
  `roxl/roxr/addx/subx/abcd/sbcd` use X: maintain `r.x` wherever it comes from.
- Flags at return: for each routine, check every caller (grep the listing for its address and its jump-slot address) for a
  branch on flags right after the return. For those flags, set `r.c/z/n/v/x` on every return path to what the original leaves,
  and declare them in `flags:` (`C`, `Z`, `N`, `V`). Flags nobody reads need not be maintained.
- Calls: within your file call the Rust function directly. For anything else, `call_sub(m, r, 0xADDR)` with the 68k address
  (it finds the translation or runs the original). This also covers code outside SUBCODE: `$602A` file driver, `$6910`.
  `jsr $5F22` is `cdbios(m, r)`; `jsr $5F10` is `bios_wait_int2(m)`, `jsr $5F16` is `bios_brm(m, r)`. Other BIOS entries: stop and report.
  Indirect calls and jumps through tables or RAM: read the pointer the same way and `call_sub` it, or `match` on the value
  with a `panic!` on anything else if the targets are in your file and it is a closed set you checked.
- Jump tables (`move.w tbl(pc,d0.w),d0` / `jmp tbl(pc,d0.w)`): read the table's bytes with `tools/sub_dump.py`, then a `match` on the
  index, with the target addresses in comments. Out-of-range indexes: read the entry at run time and panic with the address only
  if it's not a known target. d0 must still end up holding what the original leaves there (the offset read from the table).
- `rts` from a sub-entry, code that falls through into the next routine, and `bra` into another routine's middle: translate
  faithfully. If several entries share a tail, use helpers or a `match` over 68k addresses as in `fs_run`.
- Every address that is called, jumped to through a table, or stored as a pointer from outside your range must be an entry
  in `TABLE`, including mid-routine entries. Internal labels need not be.
- Interrupt mask: `ori.w #$700,sr` is `m.sub_int_mask = 7`, `move.w sr,-(a7)` ... `move.w (a7)+,sr`: keep it in a local, restore
  `m.sub_int_mask` and the flags you need.
- `stop`, `trap`, `tas`, `illegal`, `reset`, self-modifying code: stop and report what you found.
- `blocking: true` when the routine (or a callee, as far as you can see) spins on a hardware register, on a RAM variable changed
  by an interrupt or the other CPU, or waits with `$5F10`. Busy waits work as plain Rust loops around the bus reads: the machine runs
  on at each bus access. Register-only delay loops: `m.sub_delay(cycles)`, final register values as the original leaves them.
- Comparisons with constants read as in the source: keep the addresses as hex literals; name them with `const` only when you know what
  they are from the code. Do not invent meaning in names or comments. Plain arithmetic: `wrapping_*`.
- Lints: no unused warnings in your file.

## Checking
`bash tools/agent_check.sh <file stem>` copies the crate with your file and checks it, ignoring the other translators' work in progress.
Fix everything it reports for your file.
