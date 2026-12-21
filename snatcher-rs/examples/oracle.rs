//! Dev-only oracle: runs the ORIGINAL 68k binaries on the native hardware model, with translated
//! routines swapped in as they become available. This interpreter never ships.
//!
//! usage: oracle <cue> <frames> [outdir] [snap_every]
//! env: NATIVE=0 originals only, 1 translations replace originals, 2 also compare non-blocking ones
//!      NATIVE_SUB=same choice for the sub CPU (default: as NATIVE)
//!      AUTOSTART=first:period  HOT=frame  WATCH=mainaddr  SUBBRK=pc,pc
//!      MONKEY=seed: random button presses
//!      FUZZ=frame,frame  FUZZ_N=trials  FUZZ_ONLY=hexpc,hexpc: at those frames, compare every translation with its
//!      original from random registers and slightly damaged RAM, so that paths the game hasn't reached get checked too
//!      MEASURE=1: each routine's calls, cycles, accesses and delay loops, originals and translations, in
//!      <outdir>/routine_costs.tsv (what work/verify/gen_costs.py turns into src/game/cycles.rs)
//!      COMM_LOG=frame,frame: the CPUs' shared registers each frame they change (with MEASURE, the translated call stacks)
//!      OWN_LOG=1: Word RAM handovers   BITS_LOG=1: script bit-field changes and text pages
//! exit: 5 = STUCK, the main CPU still in one translated routine 300 frames past the limit
//!
//! Time: 68k instructions cost their cycle count; translated code costs what `snatcher::game::cycles` charges its
//! routine (per bus access, in sixteenths of a cycle; 8 cycles for routines not measured). Interrupts reach
//! translated code at bus accesses, through `Machine::time_hook`.

use m68000::cpu_details::Mc68000;
use m68000::exception::Vector;
use m68000::{M68000, MemoryAccess};
use snatcher::cpu::Regs;
use snatcher::disc::Disc;
use snatcher::game::{find_sub, main_irq::is_interrupt_entry, main_tables, sub_tables, Native};
use snatcher::hw::cd::BiosRegs;
use snatcher::hw::{LINE_MCLK, MASTER_CLOCK, SUB_CLOCK, fiber, Machine};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::num::Wrapping;
use std::path::Path;

const BIOS_RET_MAIN: u32 = 0x000500; // sub-CPU "BIOS main loop" return trap
const SUB_INT2_STUB: u32 = 0x000300;
const MAGIC_CALL: u32 = 0x000600; // main: return address of an original called from translated code
const MAGIC_IRQ: u32 = 0x000604; // main: return address of an interrupt taken inside translated code
const MAGIC_SUB_CALL: u32 = 0x000608; // sub: the same two
const MAGIC_SUB_IRQ: u32 = 0x00060C;

struct MainBus<'a> {
    m: &'a mut Machine,
}
struct SubBus<'a> {
    m: &'a mut Machine,
}

fn bios_main_rom(a: u32) -> u8 {
    // main-side BIOS stub: vectors + V-INT trampoline  (move.l $fd08.w,-(sp); rts)
    const STUB: [u8; 6] = [0x2F, 0x38, 0xFD, 0x08, 0x4E, 0x75];
    match a {
        0x000000..=0x000003 => [0xFF, 0xFF, 0xFD, 0x00][a as usize],
        0x000004..=0x000007 => [0x00, 0x00, 0x04, 0x26][(a - 4) as usize],
        0x000078..=0x00007B => [0x00, 0x00, 0x04, 0x00][(a - 0x78) as usize],
        0x000400..=0x000405 => STUB[(a - 0x400) as usize],
        _ => 0,
    }
}

impl MemoryAccess for MainBus<'_> {
    fn get_byte(&mut self, a: u32) -> Option<u8> {
        Some(if (a & 0xFFFFFF) < 0x20000 { bios_main_rom(a & 0xFFFFFF) } else { self.m.main_read8(a) })
    }
    fn get_word(&mut self, a: u32) -> Option<u16> {
        // the gate array overrides the level-4 vector: $00FF:<$A12006>
        match a & 0xFFFFFF {
            0x70 => return Some(0x00FF),
            0x72 => return Some(self.m.ga.hint_vec),
            _ => {}
        }
        if (a & 0xFFFFFF) < 0x20000 {
            return Some(((bios_main_rom(a) as u16) << 8) | bios_main_rom(a + 1) as u16);
        }
        Some(self.m.main_read16(a))
    }
    fn set_byte(&mut self, a: u32, v: u8) -> Option<()> {
        self.m.main_write8(a, v);
        Some(())
    }
    fn set_word(&mut self, a: u32, v: u16) -> Option<()> {
        self.m.main_write16(a, v);
        Some(())
    }
    fn reset_instruction(&mut self) {}
}

/// WATCH_RNG=1: each place the original reads the random number ($786A-$786D), once.
fn watch_rng(a: u32) {
    if (0x786A..0x786E).contains(&(a & 0xFFFFFF)) && std::env::var("WATCH_RNG").is_ok() {
        static SEEN: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
        let pc = sim().sub.regs.pc.0 & 0xFFFFFF;
        let mut v = SEEN.lock().unwrap();
        if !v.contains(&pc) {
            v.push(pc);
            eprintln!("RNG READ pc {:06x} frame {}", pc, sim().frame);
        }
    }
}

impl MemoryAccess for SubBus<'_> {
    fn get_byte(&mut self, a: u32) -> Option<u8> {
        watch_rng(a);
        Some(self.m.sub_read8(a))
    }
    fn get_word(&mut self, a: u32) -> Option<u16> {
        watch_rng(a);
        Some(self.m.sub_read16(a))
    }
    fn set_byte(&mut self, a: u32, v: u8) -> Option<()> {
        self.m.sub_write8(a, v);
        Some(())
    }
    fn set_word(&mut self, a: u32, v: u16) -> Option<()> {
        self.m.sub_write16(a, v);
        Some(())
    }
    fn reset_instruction(&mut self) {}
}

type Cpu = M68000<Mc68000>;

fn push32<B: MemoryAccess>(cpu: &mut Cpu, bus: &mut B, v: u32) {
    let sp = cpu.regs.ssp.0.wrapping_sub(4);
    cpu.regs.ssp = Wrapping(sp);
    let _ = bus.set_word(sp, (v >> 16) as u16);
    let _ = bus.set_word(sp + 2, v as u16);
}

fn pop32<B: MemoryAccess>(cpu: &mut Cpu, bus: &mut B) -> u32 {
    let sp = cpu.regs.ssp.0;
    let v = ((bus.get_word(sp).unwrap() as u32) << 16) | bus.get_word(sp + 2).unwrap() as u32;
    cpu.regs.ssp = Wrapping(sp.wrapping_add(4));
    v
}

fn regs_from(c: &Cpu) -> Regs {
    let mut r = Regs::default();
    for i in 0..8 {
        r.d[i] = c.regs.d[i].0;
    }
    for i in 0..7 {
        r.a[i] = c.regs.a[i].0;
    }
    r.a[7] = c.regs.ssp.0;
    r.x = c.regs.sr.x;
    r.n = c.regs.sr.n;
    r.z = c.regs.sr.z;
    r.v = c.regs.sr.v;
    r.c = c.regs.sr.c;
    r
}

fn regs_to(c: &mut Cpu, r: &Regs) {
    for i in 0..8 {
        c.regs.d[i] = Wrapping(r.d[i]);
    }
    for i in 0..7 {
        c.regs.a[i] = Wrapping(r.a[i]);
    }
    c.regs.ssp = Wrapping(r.a[7]);
    c.regs.sr.x = r.x;
    c.regs.sr.n = r.n;
    c.regs.sr.z = r.z;
    c.regs.sr.v = r.v;
    c.regs.sr.c = r.c;
}

/// Everything that isn't the machine itself. A single instance lives for the whole run;
/// `time_hook` reaches it through a raw pointer because the hook only receives the machine.
struct Sim {
    main: Cpu,
    sub: Cpu,
    frame: u32,
    frames: u32,
    line: u32,
    line_cyc: u32,
    done: bool,
    native_mode: u32,
    table: HashMap<u32, &'static Native>,
    /// MEASURE=1: what each routine costs, written to routine_costs.tsv
    measure: Option<Measure>,
    /// checks from the real game state, keyed by (main CPU, entry, name): overlays share entry addresses
    stats: BTreeMap<Key, FuzzStat>,
    /// script files (SPnn) the run went through
    scripts: BTreeSet<u16>,
    fuzzing: bool,
    /// translated code is running on the main CPU (its mask lives in `m.main_int_mask`)
    in_native: bool,
    /// the translated main routine running, for the STUCK report
    native_now: Option<&'static str>,
    /// a pending level 2 interrupt the sub CPU can't take yet (masked), seen by `sub_irq`
    l2_blocked: bool,
    /// sub cycles left in which the sub CPU, having taken level 2, runs as promptly as it did to take it
    l2_prompt: i64,
    vint_due: bool,
    vint_at: u32,
    hint_pending: bool,
    hint_count: u32,
    pcm_acc: u64,
    sub_acc: u64,
    timer_acc: u32,
    timer_due: bool,
    sub_state: u8,
    sub_wait_pc: u32,
    /// the sub CPU runs on its own fiber until this many cycles are used up
    sub_budget: i64,
    main_fiber: fiber::Fiber,
    sub_fiber: fiber::Fiber,
    machine: *mut Machine,
    sub_mode: u32,
    
    autostart: Option<(u32, u32)>,
    snap: u32,
    out: String,
    fb: Vec<u32>,
    line_buf: Vec<u32>,
    fb_size: (usize, usize),
    hot_frame: u32,
    main_hist: BTreeMap<u32, u32>,
    sub_hist: BTreeMap<u32, u32>,
    main_cov: BTreeSet<u32>,
    sub_cov: BTreeSet<u32>,
    main_ring: VecDeque<u32>,
    sub_ring: VecDeque<u32>,
    bios_calls: BTreeMap<(u32, u16), u32>,
    watch_main: Option<usize>,
    watch_val: u16,
    sub_brk: Vec<u32>,
    fuzz_at: Vec<u32>,
    fuzz_n: u32,
    fuzz_only: Vec<u32>,
    fuzz_seed: u64,
    vs_hist: VecDeque<Vec<(u16, u16, u16, u16)>>,
    flick: bool,
    /// the pictures so far (each one that differs from the one before) and frames since the last appeared, its
    /// hash, and the key and pad of the frame before: for PAD_LOG and PAD_REPLAY
    pic: (u64, u32),
    anchor: (u64, u32, u32),
    seen: HashMap<u64, u32>,
    pad_replay: Option<HashMap<(u64, u32, u32), u16>>,
    flicks: u32,
    fb_prev: [Vec<u32>; 2],
    monkey: Option<u64>,
    monkey_pad: u16,
    player: Option<u64>,
    player_q: VecDeque<u16>,
    player_key: u64,
    player_since: u32,
    player_acted: bool,
    player_target: Option<(usize, u8, u32)>,
    player_last: Vec<u16>,
    player_n: u32,
    player_patched: bool,
    /// routines found to wait, though not marked `blocking`: they stop being compared
    waits: BTreeSet<(bool, u32)>,
    fuzz_fiber: fiber::Fiber,
    fuzz_stats: BTreeMap<Key, FuzzStat>,
    /// SLOT=n: load that save slot as a player would, before anything else presses buttons
    quick: Option<snatcher::quick_load::QuickLoad>,
    quick_q: VecDeque<u16>,
    title: snatcher::title_menu::TitleMenu,
    loaded_at: Option<u32>,
    /// NATIVE and NATIVE_SUB as asked, put back once a SLOT load is done
    wanted_modes: (u32, u32),
    /// edges (image, from, to) the originals took while being compared
    cov_real: BTreeSet<(u8, u32, u32)>,
    cov_fuzz: BTreeSet<(u8, u32, u32)>,
    /// the original's PCs in the current fuzz case, kept when FUZZ_DUMP is set
    trace_on: bool,
    trace: Vec<u32>,
    pick: Vec<u32>,
    pick_q: VecDeque<(u32, u16)>,
    pick_end: u32,
    /// MENU_DUMP=file: sub CPU memory when the picks are done, to read the menu shown then
    menu_dump: Option<String>,
}

type Key = (bool, u32, &'static str);

static mut SIM: *mut Sim = std::ptr::null_mut();
/// true while the sub CPU's fiber is the one running (the fiber module has no "current fiber" query)
static mut ON_SUB: bool = false;

/// set while an original runs to be compared: its steps are recorded as coverage
static mut COV_ON: bool = false;

/// Which code image `pc` is in: 0 main, 1 sub, 2..5 the overlay resident at $28000 (D0, D1, D2, Y16).
fn image_of(m: &Machine, is_main: bool, pc: u32) -> u8 {
    if is_main {
        return 0;
    }
    if (0x28000..0x50000).contains(&pc) {
        let name = &m.prg_ram[0x2800C..0x2801C];
        for (i, n) in [&b"DATA_D0_BIN"[..], b"DATA_D1_BIN", b"DATA_D2_BIN", b"DATA_Y16_BIN"].iter().enumerate() {
            if name.starts_with(n) {
                return 2 + i as u8;
            }
        }
        return 9;
    }
    1
}

/// One step of an original under comparison: the edge from `pc` to where it went.
fn cov_edge(m: &Machine, is_main: bool, pc: u32, next: u32) {
    if unsafe { !COV_ON } {
        return;
    }
    let s = sim();
    if s.trace_on && s.trace.len() < 200_000 {
        s.trace.push(pc);
    }
    let e = (image_of(m, is_main, pc), pc, next & 0xFF_FFFF);
    if s.fuzzing { s.cov_fuzz.insert(e) } else { s.cov_real.insert(e) };
}

/// Which calls of a routine are compared: the first 200 and every 256th after, or with CMP_EVERY=n every n-th.
fn sampled(calls: u64) -> bool {
    static EVERY: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let every = *EVERY.get_or_init(|| std::env::var("CMP_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(256));
    calls <= 200 || calls % every == 0
}

fn current_fiber() -> fiber::Fiber {
    let s = sim();
    if unsafe { ON_SUB } { s.sub_fiber } else { s.main_fiber }
}

#[derive(Default)]
struct RoutineCost {
    calls: u64,
    /// on the originals: cycles in the routine itself, not in the routines it calls
    cycles: u64,
    /// on the translation: bus accesses, and the cycles of its delay loops, in the routine itself
    accesses: u64,
    delay: u64,
}

/// MEASURE=1: call counts and costs per routine, for the originals and the translations.
#[derive(Default)]
struct Measure {
    costs: HashMap<(bool, &'static str), RoutineCost>,
    /// per CPU (main first): the original's routines (function, SP on entry)
    orig: [Vec<(&'static str, u32)>; 2],
    /// per CPU: the translation's routines
    trans: [Vec<&'static str>; 2],
    /// per CPU: the time and accesses at the last enter or leave
    last: [(u64, u64); 2],
    /// entry name to function name
    fns: HashMap<&'static str, &'static str>,
    /// the machine measured: comparisons and fuzzing run translations on copies, which don't count
    real: usize,
}

/// An original instruction at `pc` is about to run with stack pointer `sp`: keeps the call stack.
fn measure_before(main: bool, pc: u32, sp: u32, n: Option<&'static Native>) -> Option<&'static str> {
    let me = sim().measure.as_mut()?;
    if me.fns.is_empty() {
        me.fns = snatcher::game::cycles::ENTRIES.iter().map(|&(e, f, _)| (e, f)).collect();
    }
    let st = &mut me.orig[!main as usize];
    // a routine has returned once SP is above where it was on entry
    while st.last().is_some_and(|&(_, at)| sp > at) {
        st.pop();
    }
    let part = snatcher::game::cycles::PARTS.iter().find(|&&(_, at, cpu)| at == pc && cpu == main).map(|&(f, _, _)| f);
    if let Some(f) = n.map(|n| me.fns.get(n.name).copied().unwrap_or(n.name)).or(part) {
        // a branch back to its own start is a loop, not a call
        if st.last() != Some(&(f, sp)) {
            st.push((f, sp));
            me.costs.entry((main, f)).or_default().calls += 1;
        }
    }
    // the BIOS isn't the game's: the translation doesn't run it either
    let game = if main { pc >= 0x20000 } else { pc >= 0x6000 };
    if game { st.last().map(|&(f, _)| f) } else { None }
}

fn measure_after(main: bool, f: Option<&'static str>, cycles: u32) {
    if let (Some(f), Some(me)) = (f, sim().measure.as_mut()) {
        me.costs.entry((main, f)).or_default().cycles += cycles as u64;
    }
}

/// `Machine::routine_hook`: a translated routine starts or ends.
fn measure_hook(m: &mut Machine, main: bool, f: &'static str, enter: bool) {
    let Some(me) = sim().measure.as_mut() else { return };
    if m as *const Machine as usize != me.real {
        return;
    }
    let i = !main as usize;
    let now = if main { (m.main_ops, m.main_accesses) } else { (m.sub_ops, m.sub_accesses) };
    // what each access was charged: still the top routine's own cost here, on entering a callee or leaving
    let cost = if main { m.main_cost } else { m.sub_cost } as u64;
    let (ops, acc) = (now.0 - me.last[i].0, now.1 - me.last[i].1);
    me.last[i] = now;
    if let Some(&top) = me.trans[i].last() {
        let c = me.costs.entry((main, top)).or_default();
        c.accesses += acc;
        // whatever isn't accesses is delay loops (and the per-call charge of routines costed per call)
        c.delay += ops.saturating_sub(acc * cost) / 16;
    }
    if enter {
        me.trans[i].push(f);
        me.costs.entry((main, f)).or_default().calls += 1;
    } else if let Some(k) = me.trans[i].iter().rposition(|&g| g == f) {
        me.trans[i].truncate(k);
    }
}

fn measure_write(out: &str) {
    let Some(me) = sim().measure.as_ref() else { return };
    let mut v: Vec<_> = me.costs.iter().collect();
    v.sort_by_key(|(k, _)| **k);
    let mut t = String::from("cpu\tfn\tcalls\tcycles\taccesses\tdelay\n");
    for ((main, f), c) in v {
        t += &format!("{}\t{}\t{}\t{}\t{}\t{}\n", if *main { "main" } else { "sub" }, f, c.calls, c.cycles, c.accesses, c.delay);
    }
    std::fs::write(format!("{}/routine_costs.tsv", out), t).unwrap();
}

fn sim() -> &'static mut Sim {
    // single-threaded dev tool: every access goes through this one pointer
    unsafe { &mut *SIM }
}

fn start_line(m: &mut Machine, s: &mut Sim) {
    let line = s.line;
    m.vdp.line_now = line as u16;
    m.vdp.log_vsram = s.flick;
    let (w, h) = m.vdp.screen_size();
    if (line as usize) < h {
        m.vdp.render_line(line as usize, &mut s.line_buf[..w]);
        let o = line as usize * 320;
        s.fb[o..o + w].copy_from_slice(&s.line_buf[..w]);
        s.fb_size = (w, h);
        // H-INT counter runs on active lines and reloads during vblank
        if s.hint_count == 0 {
            s.hint_count = m.vdp.reg[10] as u32;
            s.hint_pending = true;
        } else {
            s.hint_count -= 1;
        }
    } else {
        s.hint_count = m.vdp.reg[10] as u32;
    }
    if line == 224 {
        m.vdp.in_vblank = true;
        m.vdp.vint_pending = true;
        s.vint_due = true;
        s.vint_at = 112; // V-INT is asserted ~112 68k cycles after the vblank flag sets
    }
    if line == 0 {
        m.vdp.in_vblank = false;
    }
    m.vdp.dma_busy_cycles = m.vdp.dma_busy_cycles.saturating_sub(100);
    m.cd.tick();
    // one sample per 384 sub clocks
    s.pcm_acc += LINE_MCLK * SUB_CLOCK;
    m.pcm.run((s.pcm_acc / (MASTER_CLOCK * 384)) as u32);
    s.pcm_acc %= MASTER_CLOCK * 384;
}

fn end_frame(m: &mut Machine, s: &mut Sim) {
    let frame = s.frame;
    if s.flick {
        let d1 = s.fb.iter().zip(&s.fb_prev[0]).filter(|(x, y)| x != y).count();
        let d2 = s.fb.iter().zip(&s.fb_prev[1]).filter(|(x, y)| x != y).count();
        if d1 > 300 && d2 < d1 / 4 {
            s.flicks += 1;
            if s.flicks <= 20 {
                eprintln!("FLICKER f{} d1 {} d2 {}", frame + 1, d1, d2);
                if s.flicks <= 2 {
                    for (i, l) in s.vs_hist.iter().enumerate() {
                        eprintln!("  vsram frame -{}: {:04x?}", s.vs_hist.len() - i, l);
                    }
                }
            }
        }
        s.fb_prev.swap(0, 1);
        s.fb_prev[0].copy_from_slice(&s.fb);
    }
    if s.flick {
        let v = std::mem::take(&mut m.vdp.vsram_log);
        if std::env::var("VSDIFF").is_ok() && s.vs_hist.back().is_some_and(|b| *b != v) && v.iter().any(|e| e.0 >= 0xE3 && e.0 < 0xF0) {
            eprintln!("VS f{} prev {:04x?}
          now {:04x?}", frame + 1, s.vs_hist.back().unwrap(), v);
        }
        s.vs_hist.push_back(v);
        if s.vs_hist.len() > 4 {
            s.vs_hist.pop_front();
        }
    }
    if std::env::var("FRAME_LOG").is_ok() || std::env::var("PAD_LOG").is_ok() || s.pad_replay.is_some() {
        // FRAME_LOG=1: each frame's picture as a hash, into frames.txt, for comparing whole runs of the originals and
        // the translations. PAD_LOG=1: the pad each frame, into pads.txt, by the picture showing when it was set
        // and the frames since it appeared, for PAD_REPLAY to give the other run the same input at the same moments
        // although its timing differs a little. The picture is the last one shown 4 frames or more, by its hash and
        // how many times it has been that before, so in-between pictures one run shows and the other doesn't, like a
        // reveal paced by the CPU, don't shift the key.
        use std::hash::{Hash, Hasher};
        use std::io::Write;
        let (w, h) = s.fb_size;
        let mut hs = std::collections::hash_map::DefaultHasher::new();
        for y in 0..h {
            s.fb[y * 320..y * 320 + w].hash(&mut hs);
        }
        let hash = hs.finish();
        if std::env::var("FRAME_LOG").is_ok() {
            // and the rows below the scene's picture (from 136), where the text and menus are: what the player reads
            // and chooses from, without the scenery animating at its own pace above
            let mut ht = std::collections::hash_map::DefaultHasher::new();
            for y in 136.min(h)..h {
                s.fb[y * 320..y * 320 + w].hash(&mut ht);
            }
            let mut f = std::fs::OpenOptions::new().append(true).create(true).open(format!("{}/frames.txt", s.out)).unwrap();
            let _ = writeln!(f, "{} {:016x} {:016x}", frame + 1, hash, ht.finish());
        }
        if std::env::var("PAD_LOG").is_ok() && m.pad[0] != 0 {
            let mut f = std::fs::OpenOptions::new().append(true).create(true).open(format!("{}/pads.txt", s.out)).unwrap();
            let (h, n, t) = s.anchor;
            let _ = writeln!(f, "{:016x} {} {} {}", h, n, frame - t, m.pad[0]);
        }
        s.pic = if frame == 0 || hash != s.pic.0 { (hash, 0) } else { (hash, s.pic.1 + 1) };
        if s.pic.1 == 3 {
            let n = s.seen.entry(hash).or_insert(0);
            *n += 1;
            s.anchor = (hash, *n, frame - 3);
        }
    }
    // EDGES=1: presses given (the pad's newly set bits) against frames the sub CPU's newly-pressed byte ($7981)
    // shows them, to see whether any are lost on the way
    if std::env::var("EDGES").is_ok() {
        static E: std::sync::Mutex<(u16, u32, u32, u32)> = std::sync::Mutex::new((0, 0, 0, 0));
        let mut e = E.lock().unwrap();
        if m.pad[0] & !e.0 != 0 {
            e.1 += 1;
        }
        if m.prg_ram[0x7981] != 0 {
            e.2 += 1;
        }
        e.0 = m.pad[0];
        e.3 += 1;
        if frame % 1000 == 999 || s.frame + 1 >= s.frames {
            eprintln!("EDGES frame {} presses {} seen by the sub {}", frame + 1, e.1, e.2);
        }
    }
    // BITS_LOG=1: each change to the script's bit fields at $9C60, as bit positions counted from the top bit of $9C60 (a
    // field's selector is position * 16 + width - 1), with the script file in use
    if std::env::var("BITS_LOG").is_ok() {
        static PREV: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());
        let mut prev = PREV.lock().unwrap();
        let now = &m.prg_ram[0x9C60..0x9E60];
        if prev.len() == now.len() {
            let sp = snatcher::hints::script_file(&m.prg_ram).map_or(-1, |v| v as i32);
            let mut changes = Vec::new();
            for (i, (&a, &b)) in prev.iter().zip(now).enumerate() {
                for k in 0..8 {
                    let bit = 0x80 >> k;
                    if (a ^ b) & bit != 0 {
                        changes.push(format!("{}{}", if b & bit != 0 { "+" } else { "-" }, i * 8 + k));
                    }
                }
            }
            if !changes.is_empty() {
                eprintln!("BITS f{} sp{} {}", frame + 1, sp, changes.join(" "));
            }
        }
        *prev = now.to_vec();
        // and each page of text as it's cleared away, to see what was said when
        m.text_capture = true;
        static PAGE: std::sync::Mutex<Vec<(u8, String)>> = std::sync::Mutex::new(Vec::new());
        let mut page = PAGE.lock().unwrap();
        for e in m.text_events.drain(..) {
            match e {
                snatcher::hw::TextEvent::Glyph { code, y, .. } => match page.iter_mut().find(|l| l.0 == y) {
                    Some(l) => l.1.push(code as char),
                    None => page.push((y, (code as char).to_string())),
                },
                snatcher::hw::TextEvent::Clear => {
                    if !page.is_empty() {
                        page.sort_by_key(|l| l.0);
                        let t: Vec<&str> = page.iter().map(|l| l.1.as_str()).collect();
                        eprintln!("TEXT f{} {}", frame + 1, t.join(" | "));
                        page.clear();
                    }
                }
                _ => {}
            }
        }
    }
    // TRACE=from,to,addr,...: those sub CPU bytes (hex addresses; main CPU work RAM with an m in front) each frame in
    // that range, with the pad
    if let Ok(t) = std::env::var("TRACE") {
        let v: Vec<&str> = t.split(',').collect();
        let (lo, hi): (u32, u32) = (v[0].parse().unwrap(), v[1].parse().unwrap());
        if (lo..=hi).contains(&frame) {
            let b: Vec<String> = v[2..].iter().map(|a| format!("{}={:02x}", a, a.strip_prefix('m').map_or_else(|| m.prg_ram[usize::from_str_radix(a, 16).unwrap()], |a| m.main_ram[usize::from_str_radix(a, 16).unwrap()]))).collect();
            eprintln!("TRACE {} pad={:02x} sub_pc={:06x} {}", frame, m.pad[0], s.sub.regs.pc.0 & 0xFFFFFF, b.join(" "));
        }
    }
    // SNAP_FROM=frame: no pictures before it
    if s.snap > 0 && frame % s.snap == s.snap - 1 && frame + 1 >= std::env::var("SNAP_FROM").ok().and_then(|v| v.parse().ok()).unwrap_or(0) {
        let (w, h) = s.fb_size;
        let mut ppm = format!("P6\n{} {}\n255\n", w, h).into_bytes();
        for y in 0..h {
            for px in &s.fb[y * 320..y * 320 + w] {
                ppm.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, *px as u8]);
            }
        }
        std::fs::write(format!("{}/f{:05}.ppm", s.out, frame + 1), ppm).unwrap();
    }
    // COMM_LOG=from,to: the CPUs' shared registers each frame in that range they change
    if let Some((lo, hi)) = std::env::var("COMM_LOG").ok().and_then(|v| {
        let (a, b) = v.split_once(',')?;
        Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?))
    }) {
        static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
        let hex = |b: &[u8]| b.iter().map(|x| format!("{:02x}", x)).collect::<String>();
        let now = format!(
            "m={:02x} s={:02x} cmd={} stat={} owner={:?} sres={} sbrq={} 9808={:02x}{:02x}",
            m.ga.flag_main, m.ga.flag_sub, hex(&m.ga.cmd), hex(&m.ga.stat), m.ga.owner, m.ga.sres, m.ga.sbrq, m.prg_ram[0x9808], m.prg_ram[0x9809]
        );
        let stacks = sim().measure.as_ref().map(|me| format!(" main[{}] sub[{}] mask={}", me.trans[0].join(">"), me.trans[1].join(">"), m.main_int_mask)).unwrap_or_default();
        let now = now + &stacks;
        let mut last = LAST.lock().unwrap();
        if (lo..=hi).contains(&frame) && *last != now {
            eprintln!("COMM f{} {}", frame + 1, now);
        }
        *last = now;
    }
    if frame % 600 == 599 {
        let w = |a: usize| u16::from_be_bytes([m.main_ram[a], m.main_ram[a + 1]]);
        let p = |a: usize| u16::from_be_bytes([m.prg_ram[a], m.prg_ram[a + 1]]);
        eprintln!(
            "frame {} main pc {:06x} sub pc {:06x} | e022={:04x} e04a={:04x} | 7842={:04x} 7844={:04x} 9808={:04x} | flags m={:02x} s={:02x} owner={:?}",
            frame + 1, s.main.regs.pc.0 & 0xFFFFFF, s.sub.regs.pc.0, w(0xe022), w(0xe04a), p(0x7842), p(0x7844), p(0x9808), m.ga.flag_main, m.ga.flag_sub, m.ga.owner
        );
    }
    if let Some(sp) = snatcher::hints::script_file(&m.prg_ram) {
        s.scripts.insert(sp);
    }
    // FUZZ=frame counts from the end of the load when SLOT is given
    let fuzz_frame = match (s.quick.is_some() || s.loaded_at.is_some(), s.loaded_at) {
        (false, _) => Some(frame),
        (true, Some(at)) => frame.checked_sub(at),
        (true, None) => None,
    };
    if fuzz_frame.is_some_and(|f| s.fuzz_at.contains(&f)) {
        fuzz_all(m);
    }
    s.frame += 1;
    if s.frame >= s.frames {
        s.done = true;
    }
    // the interpreter stops at the limit, but a translated routine that never returns (waiting on something that
    // doesn't come) keeps the frames going: end the run here, as stuck
    if s.frame >= s.frames.saturating_add(300) {
        eprintln!("STUCK: 300 frames past the limit, the main CPU still in translated {} (last interpreted pcs: main {:06x}, sub {:06x})", s.native_now.unwrap_or("?"), s.main.regs.pc.0 & 0xFFFFFF, s.sub.regs.pc.0 & 0xFFFFFF);
        finish(m);
        std::process::exit(5);
    }
    if let Some(r) = &s.pad_replay {
        let (h, n, t) = s.anchor;
        m.pad[0] = r.get(&(h, n, s.frame - t)).copied().unwrap_or(0);
        return;
    }
    if let Some(q) = s.quick.as_mut() {
        use snatcher::quick_load::{Seen, Step};
        s.title.observe(m);
        let (w, h) = s.fb_size;
        let file_cursor = if snatcher::save_screen::is_the_screen(&s.fb, 320, h.min(224)) && w > 0 { snatcher::save_screen::cursor(&s.fb, 320) } else { None };
        let in_play = u16::from_be_bytes([m.prg_ram[0x7842], m.prg_ram[0x7843]]) == 5;
        let seen = Seen { title: &s.title, file_cursor, in_play, idle: s.quick_q.is_empty() };
        match q.step(&seen) {
            Step::Press(p) => s.quick_q.extend(p),
            Step::Wait => {}
            Step::Done => {
                eprintln!("LOADED slot {} at frame {}", q.slot + 1, s.frame);
                s.loaded_at = Some(s.frame);
                s.quick = None;
                // the load ran on the translations with the options screen skipped; compare from here on
                m.skip_options = false;
                s.native_mode = s.wanted_modes.0;
                s.sub_mode = s.wanted_modes.1;
                // PICK=a,b,...: in the debug scene menu, C to open it, then for each choice Down that many times and C
                if !s.pick.is_empty() {
                    let mut t = s.frame + 150;
                    s.pick_q.push_back((t, 32));
                    t += 150;
                    for &ch in &s.pick {
                        for _ in 0..ch {
                            s.pick_q.push_back((t, 2));
                            t += 12;
                        }
                        s.pick_q.push_back((t, 32));
                        t += 200;
                    }
                    s.pick_end = t;
                }
            }
            Step::Failed => {
                eprintln!("LOAD FAILED at frame {}", s.frame);
                s.done = true;
            }
        }
        let p = s.quick_q.pop_front().unwrap_or(0);
        m.pad[0] = s.title.filter(p).0;
        return;
    }
    if s.frame < s.pick_end {
        // presses held 6 frames, as in the headless runner's scripts
        m.pad[0] = s.pick_q.iter().filter(|(f, _)| s.frame >= *f && s.frame < *f + 6).fold(0, |a, (_, b)| a | b);
        if s.frame + 1 == s.pick_end {
            eprintln!("PICKED {:?}, script file SP{:02}", s.pick, snatcher::hints::script_file(&m.prg_ram).unwrap_or(99));
            if let Some(d) = &s.menu_dump {
                std::fs::write(d, &m.prg_ram).unwrap();
            }
        }
        return;
    }
    // with AUTOSTART too, the presses start a new game and the player takes over once a script file is in use
    if s.player.is_some() && (s.autostart.is_none() || snatcher::hints::script_file(&m.prg_ram).is_some()) {
        player(m, s);
        return;
    }
    if let Some(seed) = s.monkey.as_mut() {
        // random play: a button every so often, longer holds on directions
        if s.frame % 12 == 0 {
            let v = rng(seed);
            let pick = match v % 16 {
                0..=4 => 1 << 6, // A
                5..=7 => 1 << 7, // START
                8 => 1 << 4,     // B
                9..=10 => 1 << 5, // C
                11 => 1 << 0,
                12..=13 => 1 << 1,
                14 => 1 << 2,
                _ => 1 << 3,
            };
            s.monkey_pad = pick;
        } else if s.frame % 12 == 5 {
            s.monkey_pad = 0;
        }
        m.pad[0] = s.monkey_pad;
    }
    if let Some((first, period)) = s.autostart {
        let f = s.frame;
        m.pad[0] = if f >= first && (f - first) % period < 6 { 1 << 7 } else { 0 };
    }
    // PRESSES=frame,frame: Start held 6 frames at each, or PRESS_PAD's buttons (a pad mask) for PRESS_LEN frames
    if let Ok(p) = std::env::var("PRESSES") {
        let f = s.frame;
        let len = std::env::var("PRESS_LEN").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
        m.pad[0] = if p.split(',').filter_map(|v| v.parse::<u32>().ok()).any(|at| f >= at && f < at + len) { std::env::var("PRESS_PAD").ok().and_then(|v| v.parse().ok()).unwrap_or(1 << 7) } else { 0 };
    }
}

/// PLAYER: what the game waits for, from the sub CPU's memory (as the port's menu hints read it): 1 the end of a page,
/// 2 a command menu (hash of its items), 3 a grid of keys; 0 nothing. Once one has held 30 frames, a press for it: C
/// for a page; for a menu a random item, the cursor stepped to it a press at a time, each once the last has moved it (or
/// after 30 frames), and chosen with C once it has sat there 8 frames, or B to back out; for a grid a random step, C or B.
/// The same press again if it's still waiting 120 frames later, a new one every 600, and C after 900 frames of nothing waiting.
fn player(m: &mut Machine, s: &mut Sim) {
    use std::io::Write;
    const UP: u16 = 1 << 0;
    const DOWN: u16 = 1 << 1;
    const B: u16 = 1 << 4;
    const C: u16 = 1 << 5;
    if snatcher::game::sub_e::RNG_PIN.load(std::sync::atomic::Ordering::Relaxed) == 0 {
        player_pin(s);
    }
    // PLAYER_PATCH=addr:byte,...: sub CPU bytes (hex) set the frame after the PLAYER_DUMP choice, to find which
    // difference between two runs matters
    if !s.player_patched && std::env::var("PLAYER_DUMP").ok().and_then(|v| v.parse().ok()) == Some(s.player_n) {
        s.player_patched = true;
        for kv in std::env::var("PLAYER_PATCH").unwrap_or_default().split(',').filter(|v| !v.is_empty()) {
            let (k, v) = kv.split_once(':').unwrap();
            m.prg_ram[usize::from_str_radix(k, 16).unwrap()] = u8::from_str_radix(v, 16).unwrap();
        }
    }
    if let Some(p) = s.player_q.pop_front() {
        m.pad[0] = p;
        return;
    }
    m.pad[0] = 0;
    let prg = &m.prg_ram;
    let n = prg[0x9853] as usize;
    let mode = u16::from_be_bytes([prg[0x79FE], prg[0x79FF]]);
    // the grid (a menu of 9 items or more, $1130A) keeps $7A25 at 3 while it waits
    let key: u64 = if (2..=3).contains(&mode) && prg[0x97F1] > 0 {
        3
    } else if prg[0x7A25] == 0 && (1..=16).contains(&n) {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for &b in [prg[0x980C], prg[0x980D]].iter().chain(&prg[0x9854..0x9854 + 2 * n]) {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
        h << 2 | 2
    } else if prg[0x9740] == 5 {
        1
    } else {
        0
    };
    if key != s.player_key {
        s.player_key = key;
        s.player_since = 0;
        s.player_acted = false;
        s.player_target = None;
    }
    if let Some((t, last, wait)) = s.player_target {
        let cur = prg[0x9710];
        let wait = if cur != last { 0 } else { wait + 1 };
        s.player_target = Some((t, cur, wait));
        if cur as usize == t {
            if wait >= 8 {
                s.player_last = vec![C, C, C, C, 0, 0, 0, 0];
                s.player_q.extend(s.player_last.iter());
                s.player_target = None;
                s.player_since = 0;
            }
        } else if wait == 0 || wait >= 30 {
            let b = if (cur as usize) < t { DOWN } else { UP };
            s.player_q.extend([b, b, b, b, 0, 0, 0, 0]);
            s.player_target = Some((t, cur, 1));
        }
        return;
    }
    s.player_since += 1;
    // on a grid: its cursor ($97F0) and the count of characters entered ($97F2), to see whether a press was taken
    static GRID_SEEN: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);
    let grid_now = u16::from_be_bytes([m.prg_ram[0x97F0], m.prg_ram[0x97F2]]);
    // a grid stays a grid whatever was pressed, so there only when the press changed nothing
    let unanswered = key != 3 || grid_now == GRID_SEEN.load(std::sync::atomic::Ordering::Relaxed);
    if key != 0 && s.player_acted && s.player_since == 120 && unanswered {
        // the press may have come before the game was ready for it: the same again, not a new choice
        s.player_q.extend(s.player_last.iter());
        eprintln!("PLAYER repeat at frame {}", s.frame);
        return;
    }
    let due = match (key, s.player_acted) {
        (0, _) => s.player_since % 900 == 0,
        (_, false) => s.player_since == 30,
        (_, true) => s.player_since % 600 == 0,
    };
    if !due {
        return;
    }
    s.player_acted = true;
    s.player_since = 0;
    if key != 0 {
        s.player_n += 1;
        player_pin(s);
        // PLAYER_DUMP=n: the sub CPU's memory at the n-th choice, to see what two runs that part there differ in
        if std::env::var("PLAYER_DUMP").ok().and_then(|v| v.parse().ok()) == Some(s.player_n) {
            std::fs::write(format!("{}/player_dump.bin", s.out), &m.prg_ram).unwrap();
        }
    }
    // only choices draw from the player's random numbers, so a press one run needs and the other doesn't changes none
    let v = if key & 3 == 2 || key == 3 { rng(s.player.as_mut().unwrap()) as u64 } else { 0 };
    let (what, presses): (String, Vec<u16>) = match key & 3 {
        0 | 1 => (if key == 0 { "idle C".into() } else { "page C".into() }, vec![C, C, C, C, 0, 0, 0, 0]),
        2 => {
            // the items' words: signed word offsets from $1E000 at $9854, each ending at $FF
            let text = |k: usize| -> String {
                let a = (0x1E000 + i16::from_be_bytes([prg[0x9854 + 2 * k], prg[0x9855 + 2 * k]]) as i32) as usize;
                prg[a..].iter().take_while(|&&c| c != 0xFF).take(32).map(|&c| c as char).collect()
            };
            // PLAYER_PREFER=a|b|...: to steer to a scene, the first of those still to come that's on the menu is chosen,
            // and it and the ones before it are done with
            static PREFER_AT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let prefer: Vec<String> = std::env::var("PLAYER_PREFER").unwrap_or_default().split('|').filter(|v| !v.is_empty()).map(String::from).collect();
            let at = PREFER_AT.load(std::sync::atomic::Ordering::Relaxed);
            let found = prefer.iter().enumerate().skip(at).find_map(|(j, w)| (0..n).find(|&k| text(k) == *w).map(|k| (j, k)));
            if let Some((j, _)) = found {
                PREFER_AT.store(j + 1, std::sync::atomic::Ordering::Relaxed);
            }
            let wanted = found.map(|(_, k)| k);
            let i = wanted.unwrap_or((v % (n as u64 + 1)) as usize);
            if i == n {
                (format!("menu {:x} B", key >> 2), vec![B, B, B, B, 0, 0, 0, 0])
            } else {
                s.player_target = Some((i, prg[0x9710], 0));
                (format!("menu {:x} item {} of {} {} [{}]", key >> 2, i, n, text(i), (0..n).map(text).collect::<Vec<_>>().join("/")), vec![])
            }
        }
        _ => {
            GRID_SEEN.store(grid_now, std::sync::atomic::Ordering::Relaxed);
            // Start ends the entry
            let b = [UP, DOWN, 1 << 2, 1 << 3, C, C, B, 1 << 7][(v % 8) as usize];
            (format!("grid {:x}", b), vec![b, b, b, b, 0, 0, 0, 0])
        }
    };
    s.player_q.extend(presses.iter());
    s.player_last = presses;
    let mut f = std::fs::OpenOptions::new().append(true).create(true).open(format!("{}/player.txt", s.out)).unwrap();
    let _ = writeln!(f, "{} {}", s.frame, what);
}

/// What's drawn at random ($12030, $FD8C) from here on: the same in both runs, whatever their timing. PIN_SALT=n gives
/// other draws (PLAYER's seed alone hardly changes them).
fn player_pin(s: &Sim) {
    let salt = std::env::var("PIN_SALT").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0).wrapping_mul(0x85EB_CA6B);
    let pin = (s.player_n as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ s.player.unwrap();
    snatcher::game::sub_e::rng_pin_set(pin >> 32 ^ salt);
}

/// SND_LOG=1: the sub CPU's sound requests (its number at $FF8024, its count at $FF8025) and the ones the main CPU's
/// $FF4F96 (which counts at $FF7F26, once a V-INT) missed: the next came first, or its number (written before the count)
/// had. "SND" lines; GAP: main CPU time between those two writes, when the number changes.
fn snd_log(m: &Machine) {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var("SND_LOG").is_ok()) {
        return;
    }
    // count, number and whether it's been seen, of the last request; the main CPU's count; requests with a number so far
    static LAST: [AtomicU32; 7] = [const { AtomicU32::new(0) }; 7];
    let [seq, id, seen, ack, total, raw, raw_at] = &LAST;
    let t = sim().line_cyc / 7 + m.vdp.line_now as u32 * 488;
    if m.ga.stat[4] as u32 != raw.swap(m.ga.stat[4] as u32, Relaxed) {
        raw_at.store(t, Relaxed);
    }
    let (now_seq, now_id, now_ack) = (m.ga.stat[5] as u32, m.ga.stat[4] as u32, m.main_ram[0x7F26] as u32);
    if now_ack != ack.swap(now_ack, Relaxed) {
        // caught up to the last request, or to one before it
        if now_ack == seq.load(Relaxed) {
            seen.store(1, Relaxed);
            if now_id != id.load(Relaxed) {
                eprintln!("SND LOST f{} {:02x} (read as {:02x})", sim().frame, id.load(Relaxed), now_id);
            }
        }
    }
    if now_seq != seq.load(Relaxed) {
        if id.load(Relaxed) != 0 && seen.load(Relaxed) == 0 {
            eprintln!("SND LOST f{} {:02x}", sim().frame, id.load(Relaxed));
        }
        if now_id != id.load(Relaxed) {
            eprintln!("SND GAP {}", t.wrapping_sub(raw_at.load(Relaxed)) as i32);
        }
        seq.store(now_seq, Relaxed);
        id.store(now_id, Relaxed);
        seen.store(0, Relaxed);
        if now_id != 0 {
            eprintln!("SND f{} {:02x} request {}", sim().frame, now_id, total.fetch_add(1, Relaxed) + 1);
        }
    }
}

/// Time passes on the main CPU: finishes lines (each runs the sub CPU) and delivers due interrupts.
fn advance_main(m: &mut Machine, cycles: u32) {
    snd_log(m);
    let s = sim();
    // kept in master clocks: a line is 488 4/7 main-CPU cycles. The sub CPU's time accrues as the main CPU's passes.
    let mut left = cycles * 7;
    loop {
        let step = left.min(LINE_MCLK as u32 - s.line_cyc);
        s.line_cyc += step;
        left -= step;
        s.sub_acc += step as u64 * SUB_CLOCK;
        s.sub_budget += (s.sub_acc / MASTER_CLOCK) as i64;
        s.sub_acc %= MASTER_CLOCK;
        if s.line_cyc < LINE_MCLK as u32 {
            break;
        }
        s.line_cyc = 0;
        run_sub_slice(m);
        s.line += 1;
        if s.line == 262 {
            s.line = 0;
            end_frame(m, s);
        }
        start_line(m, s);
    }
    // The sub CPU keeps pace within a few microseconds, not a line: the game's level 2 handler reads which job to do
    // from a flag the main CPU clears at V-INT, so a sub that took the interrupt late in a line and only got on with it
    // at the line's end could read the flag after V-INT and skip the job that hands Word RAM back, leaving both CPUs
    // waiting on each other (after the intro's car scene). A level 2 interrupt it can take runs it at once, and so it
    // runs for the start of the handler, up to its reading the flag.
    if s.sub_budget >= SUB_QUANTUM || s.sub_budget > 0 && (m.ga.ifl2 && !s.l2_blocked || s.l2_prompt > 0) {
        run_sub_slice(m);
    }
}

/// Sub CPU cycles it may fall behind the main CPU before it runs (about 8us).
const SUB_QUANTUM: i64 = 96;
/// Sub cycles from taking level 2 for which it runs at once: the interrupt entry, the BIOS's jump and $60BE's first
/// instructions, through its reading the flag at $FF800E.
const L2_PROMPT: i64 = 600;

/// The interrupt the main CPU should take now, if its mask allows.
fn main_irq(m: &mut Machine, mask: u8) -> Option<Vector> {
    let s = sim();
    if s.hint_pending && m.vdp.hint_enabled() && mask < 4 {
        s.hint_pending = false;
        return Some(Vector::Level4Interrupt);
    }
    if s.vint_due && s.line_cyc >= s.vint_at * 7 {
        if m.vdp.vint_enabled() && mask < 6 {
            s.vint_due = false;
            m.vdp.vint_pending = false;
            return Some(Vector::Level6Interrupt);
        }
        if !m.vdp.vint_enabled() {
            s.vint_due = false;
        }
    }
    None
}

/// The 68000's interrupt sequence, done here so the handler's first instruction reaches the translation table.
fn take_main_interrupt(m: &mut Machine, cpu: &mut Cpu, v: Vector) {
    let (level, vector) = match v {
        Vector::Level4Interrupt => (4, 0x70),
        _ => (6, 0x78),
    };
    let sr: u16 = cpu.regs.sr.into();
    let pc = cpu.regs.pc.0;
    let mut b = MainBus { m };
    push32(cpu, &mut b, pc);
    let sp = cpu.regs.ssp.0.wrapping_sub(2);
    cpu.regs.ssp = Wrapping(sp);
    let _ = b.set_word(sp, sr);
    cpu.regs.sr.interrupt_mask = level;
    cpu.regs.sr.s = true;
    cpu.regs.sr.t = false;
    let hi = b.get_word(vector).unwrap() as u32;
    let lo = b.get_word(vector + 2).unwrap() as u32;
    cpu.regs.pc = Wrapping((hi << 16) | lo);
}

/// `Machine::time_hook`: translated main-CPU code just made bus accesses.
fn native_time_hook(m: &mut Machine) {
    let s = sim();
    // translated time is in sixteenths of a cycle; what's left of a cycle counts next time
    let done = (m.main_ops - m.main_ops_seen) / 16;
    m.main_ops_seen += done * 16;
    m.main_ops_next = m.main_ops + 4 * 128;
    advance_main(m, done as u32);
    if let Some(v) = main_irq(m, m.main_int_mask) {
        // take the interrupt on top of the translated routine
        let saved_native = s.in_native;
        let saved_regs = s.main.regs;
        s.in_native = false;
        s.main.regs.sr.interrupt_mask = m.main_int_mask;
        s.main.regs.pc = Wrapping(MAGIC_IRQ);
        let sp = s.main.regs.ssp.0;
        take_main_interrupt(m, &mut s.main, v);
        let next = m.main_ops_next;
        m.main_ops_next = u64::MAX;
        run_main_until(m, MAGIC_IRQ, sp);
        let _ = next;
        m.main_ops_next = m.main_ops;
        m.main_ops_seen = m.main_ops;
        m.main_int_mask = s.main.regs.sr.interrupt_mask;
        let mask = m.main_int_mask;
        s.main.regs = saved_regs;
        s.main.regs.sr.interrupt_mask = mask;
        s.in_native = saved_native;
    }
}

/// `Machine::call_orig` during normal running: translated code calls a routine not translated yet.
fn native_call_orig(m: &mut Machine, r: &mut Regs, pc: u32) {
    let s = sim();
    let saved_native = s.in_native;
    let next = m.main_ops_next;
    m.main_ops_next = u64::MAX;
    regs_to(&mut s.main, r);
    s.main.regs.sr.interrupt_mask = m.main_int_mask;
    s.in_native = false;
    {
        let mut b = MainBus { m };
        push32(&mut s.main, &mut b, MAGIC_CALL);
    }
    let sp = s.main.regs.ssp.0;
    s.main.regs.pc = Wrapping(pc);
    run_main_until(m, MAGIC_CALL, sp.wrapping_add(4));
    *r = regs_from(&s.main);
    m.main_int_mask = s.main.regs.sr.interrupt_mask;
    s.in_native = saved_native;
    m.main_ops_seen = m.main_ops;
    m.main_ops_next = next;
}

/// Comparison runs freeze everything, so an original called from a cloned machine runs on its own CPU.
fn frozen_call_orig(m: &mut Machine, r: &mut Regs, pc: u32) {
    let mut cpu: Cpu = M68000::new_no_reset();
    regs_to(&mut cpu, r);
    cpu.regs.sr.s = true;
    cpu.regs.sr.interrupt_mask = 7;
    {
        let mut b = MainBus { m };
        push32(&mut cpu, &mut b, MAGIC_CALL);
    }
    cpu.regs.pc = Wrapping(pc);
    let sp = cpu.regs.ssp.0.wrapping_add(4);
    let mut n = 0u64;
    while !(cpu.regs.pc.0 & 0xFFFFFF == MAGIC_CALL && cpu.regs.ssp.0 == sp) {
        step_frozen(m, &mut cpu);
        n += 1;
        if n > 20_000_000 {
            panic!("original ${:06x} never returned on a frozen machine", pc);
        }
    }
    *r = regs_from(&cpu);
}

fn step_frozen(m: &mut Machine, cpu: &mut Cpu) -> u32 {
    let pc = cpu.regs.pc.0 & 0xFFFFFF;
    if bios_trap_main(m, cpu, pc) {
        return 16;
    }
    let c = {
        let mut b = MainBus { m: &mut *m };
        cpu.interpreter(&mut b).max(4) as u32
    };
    cov_edge(m, true, pc, cpu.regs.pc.0);
    c
}

/// Main-side BIOS replacements. True when `pc` was one of them.
fn bios_trap_main(m: &mut Machine, cpu: &mut Cpu, pc: u32) -> bool {
    match pc {
        0x000364 | 0x000368 => {
            if pc == 0x368 {
                let a1 = cpu.regs.a(1);
                m.main_write32(0xFFFFFD08, a1);
            }
        }
        0xFFFDAE => {
            let mut r = BiosRegs { d0: cpu.regs.d[0].0, d1: cpu.regs.d[1].0, a0: cpu.regs.a(0), a1: cpu.regs.a(1), carry: false };
            m.bios_brm_main_no_cart(&mut r);
            cpu.regs.d[0] = Wrapping(r.d0);
            cpu.regs.d[1] = Wrapping(r.d1);
            cpu.regs.sr.c = r.carry;
        }
        _ => return false,
    }
    let mut b = MainBus { m };
    let ret = pop32(cpu, &mut b);
    cpu.regs.pc = Wrapping(ret);
    true
}

/// Runs the main CPU until it reaches `stop` with SP == `stop_sp` (or for ever when `stop` is 0).
fn run_main_until(m: &mut Machine, stop: u32, stop_sp: u32) {
    let s = sim();
    loop {
        // at the limit only the top level stops: an interrupt handler or original called from translated code
        // finishes, so the translated code around it carries on as it would (and the STUCK check sees it if it never
        // returns)
        if s.done && stop == 0 {
            return;
        }
        let pc = s.main.regs.pc.0 & 0xFFFFFF;
        if stop != 0 && pc == stop && s.main.regs.ssp.0 == stop_sp {
            return;
        }
        if let Some(v) = main_irq(m, s.main.regs.sr.interrupt_mask) {
            take_main_interrupt(m, &mut s.main, v);
            advance_main(m, 44);
            continue;
        }
        s.main_cov.insert(pc);
        s.main_ring.push_back(pc);
        if s.main_ring.len() > 2000 {
            s.main_ring.pop_front();
        }
        if s.frame == s.hot_frame {
            *s.main_hist.entry(pc).or_default() += 1;
        }
        let bad = (pc < 0x20000 && !matches!(pc, 0x364 | 0x368 | 0x400 | 0x402 | 0x404 | 0x28C | MAGIC_CALL | MAGIC_IRQ))
            || (0x200000..0xFF0000).contains(&pc)
            || pc & 1 != 0
            || ((0xFFE500..0xFFFFFF).contains(&pc) && pc != 0xFFFDAE);
        if bad {
            eprintln!("MAIN RUNAWAY frame {} line {} pc {:06x}; last PCs:", s.frame, s.line, pc);
            let v: Vec<String> = s.main_ring.iter().rev().take(60).rev().map(|p| format!("{:x}", p)).collect();
            eprintln!("{}", v.join(" "));
            eprintln!("regs {:08x?}", regs_from(&s.main));
            std::process::exit(3);
        }
        if let Some(w) = s.watch_main {
            let v = u16::from_be_bytes([m.main_ram[w], m.main_ram[w + 1]]);
            if v != s.watch_val {
                eprintln!("WATCH f{} l{} [{:04x}] {:04x}->{:04x} at pc {:06x}", s.frame, s.line, w, s.watch_val, v, pc);
                s.watch_val = v;
            }
        }
        {
            if pc == 0x28C {
                eprintln!("main jumped to BIOS reset at frame {} line {}", s.frame, s.line);
                std::process::exit(2);
            }
            if bios_trap_main(m, &mut s.main, pc) {
                advance_main(m, 16);
                continue;
            }
            if s.native_mode != 0 {
                if let Some(n) = s.table.get(&pc).copied() {
                    // comparing: originals keep running blocking routines, so their callees get compared
                    if !(s.native_mode == 2 && n.blocking) {
                        run_native(m, n, pc);
                        continue;
                    }
                }
            }
        }
        let f = measure_before(true, pc, s.main.regs.sp(), s.table.get(&pc).copied());
        let mut b = MainBus { m };
        let c = s.main.interpreter(&mut b).max(4) as u32;
        measure_after(true, f, c);
        advance_main(m, c);
    }
}

/// Calls a translated routine in place of the original at the current PC.
fn run_native(m: &mut Machine, n: &'static Native, pc: u32) {
    let s = sim();
    if s.native_mode == 2 && !n.blocking {
        let st = s.stats.entry((true, pc, n.name)).or_default();
        st.name = n.name;
        st.calls += 1;
        if sampled(st.calls) {
            compare_native(m, n, pc);
            return;
        }
    }
    let mut r = regs_from(&s.main);
    let saved = s.in_native;
    s.in_native = true;
    let saved_name = s.native_now.replace(n.name);
    m.main_int_mask = s.main.regs.sr.interrupt_mask;
    m.main_ops_seen = m.main_ops;
    m.main_ops_next = m.main_ops + 16 * 128;
    (n.f)(m, &mut r);
    let done = (m.main_ops - m.main_ops_seen) / 16;
    m.main_ops_next = u64::MAX;
    s.in_native = saved;
    s.native_now = saved_name;
    let mask = m.main_int_mask;
    regs_to(&mut s.main, &r);
    s.main.regs.sr.interrupt_mask = mask;
    let mut b = MainBus { m };
    if is_interrupt_entry(pc) {
        // rte
        let sp = s.main.regs.ssp.0;
        let sr = b.get_word(sp).unwrap();
        s.main.regs.ssp = Wrapping(sp.wrapping_add(2));
        s.main.regs.sr = sr.into();
    }
    let ret = pop32(&mut s.main, &mut b);
    s.main.regs.pc = Wrapping(ret);
    // the routine's cost covers its own rts
    advance_main(m, done as u32);
}

/// Runs translation and original from the same state with everything else frozen, then compares.
fn compare_native(m: &mut Machine, n: &'static Native, pc: u32) {
    let s = sim();
    let mut r = regs_from(&s.main);
    let mut clone = m.clone();
    clone.call_orig = Some(frozen_call_orig);
    clone.time_hook = None;
    clone.sub_time_hook = None;
    clone.main_ops_next = u64::MAX;
    clone.main_int_mask = s.main.regs.sr.interrupt_mask;
    (n.f)(&mut clone, &mut r);
    let entry_sp = s.main.regs.ssp.0;
    let is_int = is_interrupt_entry(pc);
    let ret = {
        let mut b = MainBus { m };
        let at = if is_int { entry_sp + 2 } else { entry_sp };
        ((b.get_word(at).unwrap() as u32) << 16) | b.get_word(at + 2).unwrap() as u32
    };
    let exit_sp = entry_sp.wrapping_add(if is_int { 6 } else { 4 });
    let mut steps = 0u64;
    let mut cycles = 0u64;
    unsafe { COV_ON = true };
    while !(s.main.regs.pc.0 & 0xFFFFFF == ret & 0xFFFFFF && s.main.regs.ssp.0 == exit_sp) {
        cycles += step_frozen(m, &mut s.main) as u64;
        steps += 1;
        if steps > 20_000_000 {
            eprintln!("CHECK {} never returned on a frozen machine", n.name);
            std::process::exit(4);
        }
    }
    unsafe { COV_ON = false };
    let orig = regs_from(&s.main);
    let mut bad = m.diff(&clone, s.main.regs.ssp.0, true);
    for i in 0..8 {
        if orig.d[i] != r.d[i] {
            bad.push(format!("d{}: orig {:08x} native {:08x}", i, orig.d[i], r.d[i]));
        }
        if i < 7 && (orig.a[i] ^ r.a[i]) & 0xFFFFFF != 0 {
            bad.push(format!("a{}: orig {:08x} native {:08x}", i, orig.a[i], r.a[i]));
        }
    }
    for (bit, a, b, nm) in [(1u8, orig.c, r.c, "C"), (2, orig.v, r.v, "V"), (4, orig.z, r.z, "Z"), (8, orig.n, r.n, "N")] {
        if n.flags & bit != 0 && a != b {
            bad.push(format!("{}: orig {} native {}", nm, a, b));
        }
    }
    let st = s.stats.get_mut(&(true, pc, n.name)).unwrap();
    if bad.is_empty() {
        st.ok += 1;
    } else {
        st.fail += 1;
        if st.fail <= 3 {
            eprintln!("CHECK FAIL {} (${:06x}) f{} l{}:\n  {}", n.name, pc, s.frame, s.line, bad.join("\n  "));
        }
    }
    advance_main(m, cycles.min(1 << 24) as u32);
}

/// The sub CPU runs off the time the main CPU's has given it.
fn run_sub_slice(m: &mut Machine) {
    let s = sim();
    s.machine = m;
    if s.sub_budget > 0 {
        unsafe { ON_SUB = true };
        fiber::switch(s.sub_fiber);
        unsafe { ON_SUB = false };
    }
}

extern "system" fn sub_fiber_main(_: *mut std::ffi::c_void) {
    let m = unsafe { &mut *sim().machine };
    run_sub_until(m, 0, 0);
    let s = sim();
    loop {
        fiber::switch(s.main_fiber);
    }
}

/// Time passes on the sub CPU: runs its timer, and gives way to the main CPU when its slice is used up.
fn sub_advance(m: &mut Machine, cycles: u32) {
    let s = sim();
    // OWN_LOG=1: Word RAM handovers, timed in sub cycles
    {
        static CYC: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        static LAST: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
        let c = CYC.fetch_add(cycles as u64, std::sync::atomic::Ordering::Relaxed);
        let o = 1 + (m.ga.owner == snatcher::hw::WordOwner::Main) as u8;
        if LAST.swap(o, std::sync::atomic::Ordering::Relaxed) != o && std::env::var("OWN_LOG").is_ok() {
            eprintln!("OWN {} {:?} {}", s.frame, m.ga.owner, c);
        }
    }
    if m.ga.timer != 0 && m.ga.sub_int_mask & 0x08 != 0 {
        // period = (reload + 1) * 30.72us, i.e. 384 sub clocks per count at 12.5 MHz
        s.timer_acc += cycles;
        let period = (m.ga.timer as u32 + 1) * 384;
        if s.timer_acc >= period {
            s.timer_acc %= period;
            s.timer_due = true;
        }
    }
    s.l2_prompt = (s.l2_prompt - cycles as i64).max(0);
    s.sub_budget -= cycles as i64;
    if s.sub_budget <= 0 {
        s.machine = m;
        unsafe { ON_SUB = false };
        fiber::switch(s.main_fiber);
        unsafe { ON_SUB = true };
    }
}

/// The interrupt the sub CPU should take now, if its mask allows.
fn sub_irq(m: &mut Machine, mask: u8) -> Option<u8> {
    let s = sim();
    if s.timer_due && mask < 3 {
        s.timer_due = false;
        return Some(3);
    }
    s.l2_blocked = m.ga.ifl2;
    if m.ga.ifl2 && m.ga.sub_int_mask & 0x04 != 0 && mask < 2 {
        s.l2_blocked = false;
        s.l2_prompt = L2_PROMPT;
        m.ga.ifl2 = false;
        m.sub_waiting = false;
        return Some(2);
    }
    None
}

fn take_sub_interrupt(m: &mut Machine, cpu: &mut Cpu, level: u8) {
    let vector = 0x60 + level as u32 * 4;
    let sr: u16 = cpu.regs.sr.into();
    let pc = cpu.regs.pc.0;
    let mut b = SubBus { m };
    push32(cpu, &mut b, pc);
    let sp = cpu.regs.ssp.0.wrapping_sub(2);
    cpu.regs.ssp = Wrapping(sp);
    let _ = b.set_word(sp, sr);
    cpu.regs.sr.interrupt_mask = level;
    cpu.regs.sr.s = true;
    cpu.regs.sr.t = false;
    cpu.stop = false;
    let hi = b.get_word(vector).unwrap() as u32;
    let lo = b.get_word(vector + 2).unwrap() as u32;
    cpu.regs.pc = Wrapping((hi << 16) | lo);
}

/// `Machine::sub_time_hook`: translated sub-CPU code just made bus accesses.
fn sub_native_hook(m: &mut Machine) {
    let s = sim();
    let done = (m.sub_ops - m.sub_ops_seen) / 16;
    m.sub_ops_seen += done * 16;
    m.sub_ops_next = m.sub_ops + 4 * 128;
    sub_advance(m, done as u32);
    if let Some(level) = sub_irq(m, m.sub_int_mask) {
        let saved_regs = s.sub.regs;
        s.sub.regs.sr.interrupt_mask = m.sub_int_mask;
        s.sub.regs.pc = Wrapping(MAGIC_SUB_IRQ);
        let sp = s.sub.regs.ssp.0;
        take_sub_interrupt(m, &mut s.sub, level);
        let next = m.sub_ops_next;
        m.sub_ops_next = u64::MAX;
        run_sub_until(m, MAGIC_SUB_IRQ, sp);
        let _ = next;
        m.sub_ops_next = m.sub_ops;
        m.sub_ops_seen = m.sub_ops;
        m.sub_int_mask = s.sub.regs.sr.interrupt_mask;
        let mask = m.sub_int_mask;
        s.sub.regs = saved_regs;
        s.sub.regs.sr.interrupt_mask = mask;
    }
}

/// `Machine::sub_call_orig` during normal running.
fn sub_native_call_orig(m: &mut Machine, r: &mut Regs, pc: u32) {
    let s = sim();
    let next = m.sub_ops_next;
    m.sub_ops_next = u64::MAX;
    regs_to(&mut s.sub, r);
    s.sub.regs.sr.interrupt_mask = m.sub_int_mask;
    {
        let mut b = SubBus { m };
        push32(&mut s.sub, &mut b, MAGIC_SUB_CALL);
    }
    let sp = s.sub.regs.ssp.0;
    s.sub.regs.pc = Wrapping(pc);
    run_sub_until(m, MAGIC_SUB_CALL, sp.wrapping_add(4));
    *r = regs_from(&s.sub);
    m.sub_int_mask = s.sub.regs.sr.interrupt_mask;
    m.sub_ops_seen = m.sub_ops;
    m.sub_ops_next = next;
}

/// Comparison runs freeze everything, so an original called from a cloned machine runs on its own CPU.
fn sub_frozen_call_orig(m: &mut Machine, r: &mut Regs, pc: u32) {
    let mut cpu: Cpu = M68000::new_no_reset();
    regs_to(&mut cpu, r);
    cpu.regs.sr.s = true;
    cpu.regs.sr.interrupt_mask = 7;
    {
        let mut b = SubBus { m };
        push32(&mut cpu, &mut b, MAGIC_SUB_CALL);
    }
    cpu.regs.pc = Wrapping(pc);
    let sp = cpu.regs.ssp.0.wrapping_add(4);
    let mut n = 0u64;
    while !(cpu.regs.pc.0 & 0xFFFFFF == MAGIC_SUB_CALL && cpu.regs.ssp.0 == sp) {
        step_frozen_sub(m, &mut cpu);
        n += 1;
        if n > 20_000_000 {
            panic!("sub original ${:06x} never returned on a frozen machine", pc);
        }
    }
    *r = regs_from(&cpu);
}

fn step_frozen_sub(m: &mut Machine, cpu: &mut Cpu) -> u32 {
    let pc = cpu.regs.pc.0 & 0xFFFFFF;
    if bios_trap_sub(m, cpu, pc).is_some() {
        return 40;
    }
    let c = {
        let mut b = SubBus { m: &mut *m };
        cpu.interpreter(&mut b).max(4) as u32
    };
    cov_edge(m, false, pc, cpu.regs.pc.0);
    c
}

/// Sub-side BIOS replacements. Returns the address they went back to when `pc` was one of them.
fn bios_trap_sub(m: &mut Machine, cpu: &mut Cpu, pc: u32) -> Option<u32> {
    if !matches!(pc, 0x5F10 | 0x5F16 | 0x5F1C | 0x5F22) {
        return None;
    }
    let d0 = cpu.regs.d[0].0 as u16;
    let mut r = BiosRegs { d0: cpu.regs.d[0].0, d1: cpu.regs.d[1].0, a0: cpu.regs.a(0), a1: cpu.regs.a(1), carry: false };
    match pc {
        0x5F22 => m.bios_cdbios(&mut r),
        0x5F10 => m.sub_waiting = true, // $5E2: flag cleared by the BIOS INT2 handler
        0x5F16 => m.bios_brm_sub(&mut r),
        _ => {
            r.carry = true;
            m.cd.log.push(format!("BIOS {:x} d0={:x}", pc, d0));
        }
    }
    cpu.regs.d[0] = Wrapping(r.d0);
    cpu.regs.d[1] = Wrapping(r.d1);
    cpu.regs.a[0] = Wrapping(r.a0);
    cpu.regs.sr.c = r.carry;
    let mut b = SubBus { m };
    let ret = pop32(cpu, &mut b);
    cpu.regs.pc = Wrapping(ret);
    Some(ret)
}

/// Runs the sub CPU until it reaches `stop` with SP == `stop_sp` (or for ever when `stop` is 0).
fn run_sub_until(m: &mut Machine, stop: u32, stop_sp: u32) {
    let s = sim();
    loop {
        let pc = s.sub.regs.pc.0 & 0xFFFFFF;
        if stop != 0 && pc == stop && s.sub.regs.ssp.0 == stop_sp {
            return;
        }
        if let Some(level) = sub_irq(m, s.sub.regs.sr.interrupt_mask) {
            take_sub_interrupt(m, &mut s.sub, level);
            sub_advance(m, 44);
            continue;
        }
        if pc == 0x28E32 && m.skip_options && m.prg_ram[0x7898..0x789A] == [0, 0] && m.prg_ram[0x784E..0x7850] == [0, 0] {
            // the options screen skipped on the originals as the translation's d2_28e32 skips it: straight to its QUIT
            s.sub.regs.pc = Wrapping(0x290CE);
            continue;
        }
        s.sub_cov.insert(pc);
        if s.frame == s.hot_frame {
            *s.sub_hist.entry(pc).or_default() += 1;
        }
        if s.sub_brk.contains(&pc) {
            let sp = s.sub.regs.ssp.0 as usize;
            let st: Vec<String> = (0..4)
                .map(|i| format!("{:06x}", u32::from_be_bytes([m.prg_ram[sp + 4 * i], m.prg_ram[sp + 4 * i + 1], m.prg_ram[sp + 4 * i + 2], m.prg_ram[sp + 4 * i + 3]])))
                .collect();
            eprintln!("SUBBRK f{} l{} pc {:06x} d0={:08x} d1={:08x} a0={:08x} stack {}", s.frame, s.line, pc, s.sub.regs.d[0].0, s.sub.regs.d[1].0, s.sub.regs.a(0), st.join(" "));
        }
        if pc >= 0x400 {
            s.sub_ring.push_back(pc);
            if s.sub_ring.len() > 64 {
                s.sub_ring.pop_front();
            }
        }
        if (0x80000..0xFF0000).contains(&pc) || pc & 1 != 0 || (0x200..0x300).contains(&pc) {
            eprintln!("SUB RUNAWAY frame {} line {} pc {:06x}", s.frame, s.line, pc);
            let v: Vec<String> = s.sub_ring.iter().map(|p| format!("{:x}", p)).collect();
            eprintln!("{}", v.join(" "));
            std::process::exit(1);
        }
        if matches!(pc, 0xFD96 | 0xFD8C) && std::env::var("WATCH_RNG").is_ok() {
            let sp = s.sub.regs.ssp.0 as usize & 0xFFFFF;
            let ret = u32::from_be_bytes([m.prg_ram[sp], m.prg_ram[sp + 1], m.prg_ram[sp + 2], m.prg_ram[sp + 3]]);
            static SEEN: std::sync::Mutex<Vec<(u32, u32)>> = std::sync::Mutex::new(Vec::new());
            let mut v = SEEN.lock().unwrap();
            if !v.contains(&(pc, ret)) {
                v.push((pc, ret));
                eprintln!("RNG CALL {:06x} from {:06x} frame {}", pc, ret, s.frame);
            }
        }
        if matches!(pc, 0x12030 | 0xFD8C) && s.sub_mode == 0 {
            // the translation pins in sub_12030 and fd8c themselves; $FD8C from $FD68 ($FD86) and $F9C2 ($F9D8) count apart
            let sp = s.sub.regs.ssp.0 as usize & 0xFFFFF;
            let ret = u32::from_be_bytes([m.prg_ram[sp], m.prg_ram[sp + 1], m.prg_ram[sp + 2], m.prg_ram[sp + 3]]) & 0xFFFFFF;
            let site = match (pc, ret) {
                (0x12030, _) => 0,
                (_, 0xFD86) => 1,
                (_, 0xF9D8) => 3,
                _ => 2,
            };
            snatcher::game::sub_e::rng_pin(m, site);
        }
        if m.sub_waiting && pc == s.sub_wait_pc {
            sub_advance(m, 40);
            continue;
        }
        if pc == BIOS_RET_MAIN {
            // BIOS main loop: call SP_main again
            s.sub.regs.pc = Wrapping(0x60A8);
            let mut b = SubBus { m };
            push32(&mut s.sub, &mut b, BIOS_RET_MAIN);
            if s.sub_state == 1 {
                m.ga.sub_int_mask |= 0x04;
            }
            s.sub_state = 2;
            sub_advance(m, 40);
            continue;
        }
        if matches!(pc, 0x5F10 | 0x5F16 | 0x5F1C | 0x5F22) {
            let d0 = s.sub.regs.d[0].0 as u16;
            *s.bios_calls.entry((pc, d0)).or_default() += 1;
            let ret = bios_trap_sub(m, &mut s.sub, pc).unwrap();
            s.sub_wait_pc = ret;
            continue;
        }
        if s.sub_mode != 0 {
            if let Some(n) = find_sub(m, pc) {
                if s.sub_mode == 2 {
                    // comparing: the original then carries on for real, so its callees get compared too
                    if !n.blocking && !s.waits.contains(&(false, pc)) {
                        let st = s.stats.entry((false, pc, n.name)).or_default();
                        st.name = n.name;
                        st.calls += 1;
                        if sampled(st.calls) {
                            let mut c = m.clone();
                            c.sub_int_mask = s.sub.regs.sr.interrupt_mask;
                            fuzz_compare(c, n, false, regs_from(&s.sub), 0);
                        }
                    }
                } else {
                    run_native_sub(m, n, pc);
                    continue;
                }
            }
        }
        let f = measure_before(false, pc, s.sub.regs.sp(), if s.measure.is_some() { find_sub(m, pc) } else { None });
        let mut b = SubBus { m };
        let c = s.sub.interpreter(&mut b).max(4) as u32;
        measure_after(false, f, c);
        sub_advance(m, c);
    }
}

/// Calls a translated sub-CPU routine in place of the original at the current PC.
fn run_native_sub(m: &mut Machine, n: &'static Native, pc: u32) {
    let s = sim();
    let mut r = regs_from(&s.sub);
    m.sub_int_mask = s.sub.regs.sr.interrupt_mask;
    m.sub_ops_seen = m.sub_ops;
    m.sub_ops_next = m.sub_ops + 8 * 128;
    (n.f)(m, &mut r);
    let done = (m.sub_ops - m.sub_ops_seen) / 16;
    m.sub_ops_next = u64::MAX;
    let mask = m.sub_int_mask;
    regs_to(&mut s.sub, &r);
    s.sub.regs.sr.interrupt_mask = mask;
    let mut b = SubBus { m };
    if is_sub_interrupt_entry(pc) {
        let sp = s.sub.regs.ssp.0;
        let sr = b.get_word(sp).unwrap();
        s.sub.regs.ssp = Wrapping(sp.wrapping_add(2));
        s.sub.regs.sr = sr.into();
    }
    let ret = pop32(&mut s.sub, &mut b);
    s.sub.regs.pc = Wrapping(ret);
    sub_advance(m, done as u32);
}

fn is_sub_interrupt_entry(pc: u32) -> bool {
    pc == 0xD48E
}

// ------------------------------------------------------------------------------------------- fuzz

#[derive(Default)]
struct FuzzStat {
    name: &'static str,
    calls: u64,
    ok: u32,
    fail: u32,
    panic: u32,
    crash: u32,
    both_loop: u32,
    one_loop: u32,
    reported: u32,
}

struct FuzzJob {
    f: fn(&mut Machine, &mut Regs),
    m: *mut Machine,
    r: *mut Regs,
    /// 0 returned, 1 ran out of its budget, 2 panicked
    outcome: u8,
    back: fiber::Fiber,
    panic_text: String,
}

static mut FUZZ_JOB: *mut FuzzJob = std::ptr::null_mut();
const FUZZ_OPS: u64 = 6_000_000 * 128;

/// FUZZ_OPS=n: how long the translation may run before it counts as waiting
fn fuzz_ops() -> u64 {
    static N: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *N.get_or_init(|| std::env::var("FUZZ_OPS").ok().and_then(|v| v.parse::<u64>().ok()).map(|v| v * 128).unwrap_or(FUZZ_OPS))
}
const FUZZ_STEPS: u64 = 1_500_000;
/// Bus accesses between looks at the fuzz fiber's stack.
const STACK_CHECK: u64 = 4096 * 128;
/// Stack the fuzz fiber may use before a trial counts as still running. Where the original `bra`s back into a loop
/// that `bsr`s to it (as $119E0 does to the grid loops at $116CC..$11704), it gains 4 bytes a turn, but the
/// translation calls, so random inputs that keep it going would overflow the native stack long before the budget.
const FUZZ_STACK_LIMIT: usize = 6 << 20;

/// Where the fuzz fiber's stack starts, for `fuzz_hook` to measure it.
static mut FUZZ_STACK_TOP: usize = 0;

/// The address of a local here: about where the stack pointer is.
#[inline(never)]
fn stack_here() -> usize {
    let x = 0u8;
    std::hint::black_box(&x) as *const u8 as usize
}

fn fuzz_hook(m: &mut Machine) {
    // time stands still here, so a wait for an interrupt ends at once, as in the frozen original
    m.sub_waiting = false;
    // a lowered interrupt mask also lands here: only the budget ends a run
    if unsafe { FUZZ_STACK_TOP }.saturating_sub(stack_here()) >= FUZZ_STACK_LIMIT {
        std::panic::resume_unwind(Box::new(StackOut));
    }
    if m.main_ops < fuzz_ops() && m.sub_ops < fuzz_ops() {
        if m.time_hook.is_some() {
            m.main_ops_next = (m.main_ops + STACK_CHECK).min(fuzz_ops());
        }
        if m.sub_time_hook.is_some() {
            m.sub_ops_next = (m.sub_ops + STACK_CHECK).min(fuzz_ops());
        }
        return;
    }
    // out of budget: unwind to the fuzz fiber's catch_unwind, so the fiber is never left in the middle of a call chain
    std::panic::resume_unwind(Box::new(BudgetOut));
}

/// Unwinding payload of a translation stopped at its budget (no panic hook runs for resume_unwind).
struct BudgetOut;

/// Unwinding payload of a translation stopped at `FUZZ_STACK_LIMIT`: kept apart from the budget, because it's only
/// a loop when the original is still running too.
struct StackOut;

fn fuzz_sub_hook(m: &mut Machine) {
    if m.sub_waiting {
        m.sub_waiting = false;
        return;
    }
    fuzz_hook(m);
}

extern "system" fn fuzz_fiber(_: *mut std::ffi::c_void) {
    unsafe { FUZZ_STACK_TOP = stack_here() };
    loop {
        let job = unsafe { &mut *FUZZ_JOB };
        let (m, r) = unsafe { (&mut *job.m, &mut *job.r) };
        let f = job.f;
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(m, r)));
        let job = unsafe { &mut *FUZZ_JOB };
        job.outcome = 0;
        if let Err(e) = res {
            if e.is::<BudgetOut>() {
                job.outcome = 1;
            } else if e.is::<StackOut>() {
                job.outcome = 4;
            } else {
                job.outcome = 2;
                job.panic_text = e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            }
        }
        fiber::switch(job.back);
    }
}

fn rng(s: &mut u64) -> u32 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    (*s >> 16) as u32
}

/// 0 returned, 1 still running after the budget, 3 went somewhere no code is
/// The lowest the original's stack went in its last randomized run.
static mut FUZZ_MIN_SP: u32 = 0;

fn fuzz_orig(m: &mut Machine, r: &mut Regs, pc: u32, is_main: bool, is_int: bool) -> u8 {
    let mut cpu: Cpu = M68000::new_no_reset();
    regs_to(&mut cpu, r);
    cpu.regs.sr.s = true;
    cpu.regs.sr.interrupt_mask = 7;
    let magic = if is_main { MAGIC_CALL } else { MAGIC_SUB_CALL };
    if is_int {
        // the frame an interrupt leaves: SR, then PC
        if is_main {
            let mut b = MainBus { m };
            push32(&mut cpu, &mut b, magic);
            let sp = cpu.regs.ssp.0.wrapping_sub(2);
            cpu.regs.ssp = Wrapping(sp);
            let _ = b.set_word(sp, 0x2700);
        } else {
            let mut b = SubBus { m };
            push32(&mut cpu, &mut b, magic);
            let sp = cpu.regs.ssp.0.wrapping_sub(2);
            cpu.regs.ssp = Wrapping(sp);
            let _ = b.set_word(sp, 0x2700);
        }
    } else if is_main {
        let mut b = MainBus { m };
        push32(&mut cpu, &mut b, magic);
    } else {
        let mut b = SubBus { m };
        push32(&mut cpu, &mut b, magic);
    }
    let sp = cpu.regs.ssp.0.wrapping_add(if is_int { 6 } else { 4 });
    cpu.regs.pc = Wrapping(pc);
    unsafe { FUZZ_MIN_SP = cpu.regs.ssp.0 & 0xFFFFFF };
    // FUZZ_STEPS=n: how long the original may run before it counts as waiting
    let steps = std::env::var("FUZZ_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(FUZZ_STEPS);
    for _ in 0..steps {
        unsafe { FUZZ_MIN_SP = FUZZ_MIN_SP.min(cpu.regs.ssp.0 & 0xFFFFFF) };
        let p = cpu.regs.pc.0 & 0xFFFFFF;
        if p == magic && cpu.regs.ssp.0 == sp {
            *r = regs_from(&cpu);
            return 0;
        }
        if is_main {
            let ok = p >= 0xFF0000 || matches!(p, 0x364 | 0x368 | MAGIC_CALL | MAGIC_IRQ) || p == 0xFFFDAE;
            if !ok || p & 1 != 0 {
                return 3;
            }
            step_frozen(m, &mut cpu);
        } else {
            let ok = (0x5F00..0x80000).contains(&p) || p == MAGIC_SUB_CALL;
            if !ok || p & 1 != 0 {
                return 3;
            }
            step_frozen_sub(m, &mut cpu);
        }
    }
    1
}

/// FUZZ_VARS=file: per routine, the variables its original reads (lines `image entry addr,addr,...`), from gap_vars.py.
fn fuzz_vars(is_main: bool, pc: u32) -> &'static [u32] {
    static VARS: std::sync::OnceLock<HashMap<(bool, u32), Vec<u32>>> = std::sync::OnceLock::new();
    let map = VARS.get_or_init(|| {
        let mut h = HashMap::new();
        if let Ok(t) = std::env::var("FUZZ_VARS").and_then(|p| std::fs::read_to_string(p).map_err(|_| std::env::VarError::NotPresent)) {
            for l in t.lines() {
                let f: Vec<&str> = l.split_whitespace().collect();
                if f.len() == 3 {
                    let pc = u32::from_str_radix(f[1], 16).unwrap();
                    let v = f[2].split(',').filter_map(|x| u32::from_str_radix(x, 16).ok()).collect();
                    h.insert((f[0] == "main", pc), v);
                }
            }
        }
        h
    });
    map.get(&(is_main, pc)).map(|v| &v[..]).unwrap_or(&[])
}

/// Number of entries in the step table of effect `e` ($FF3484 dispatch), or None if it doesn't dispatch on a step.
/// The table starts after `add.w d1,d1; move.w tab(pc,d1.w),d1; jmp tab(pc,d1.w)` and ends where its first target is.
fn effect_steps(ram: &[u8], e: usize) -> Option<(usize, u16)> {
    let rw = |a: usize| u16::from_be_bytes([ram[a & 0xFFFF], ram[(a + 1) & 0xFFFF]]);
    let entry = (0x348E + rw(0x348E + 2 * e) as i16 as isize) as usize;
    let (tab, var) = match (rw(entry), rw(entry + 2)) {
        (0xD241, _) => (entry + 10, 0xE062u16),
        (0x3238, 0xE066) => (entry + 14, 0xE066),
        _ => return None,
    };
    let mut low = usize::MAX;
    let mut n = 0;
    while n < 32 && tab + 2 * n < low {
        low = low.min(tab + rw(tab + 2 * n) as i16 as isize as usize);
        n += 1;
    }
    Some((n, var))
}

/// The effects' step counters only ever hold a step of their own effect's table; out of range, originals jump into
/// whatever the table's neighbours make of an offset while translations stop, the method's limit and not a difference.
fn clamp_effect_steps(ram: &mut [u8]) {
    for sel in [0xE060usize, 0xE070, 0xE079] {
        let e = ram[sel] as usize;
        if e == 0 || e > 0x1D {
            continue;
        }
        if let Some((n, var)) = effect_steps(ram, e) {
            let v = var as usize;
            let s = u16::from_be_bytes([ram[v], ram[v + 1]]) as usize % n.max(1);
            ram[v] = 0;
            ram[v + 1] = s as u8;
        }
    }
}

/// Variables the game keeps within limits its code assumes: $FFE07A, the per-line scroll count read by $FF3D6C, is a
/// screen's lines at most (the game sets $7F); past that, the reads walk into the original's stack.
fn clamp_limits(ram: &mut [u8]) {
    if u16::from_be_bytes([ram[0xE07A], ram[0xE07B]]) > 0xFF {
        ram[0xE07A] = 0;
    }
}

/// Values a variable is likely to be compared with: small counts, flags, -1, and bytes either side of zero.
fn interesting(seed: &mut u64) -> u8 {
    match rng(seed) % 8 {
        0 => 0,
        1 => 1,
        2 => 0xFF,
        3 => 0x80,
        4 => (rng(seed) % 8) as u8,
        5 => 0x7F,
        _ => rng(seed) as u8,
    }
}

fn fuzz_one(base: &Machine, n: &'static Native, is_main: bool, real: &Regs, seed: &mut u64) {
    let mut a = base.clone();
    // targeted: the variables this routine reads get likely values, one, a few or all of them
    let vars = fuzz_vars(is_main, n.pc);
    if !vars.is_empty() && rng(seed) % 4 != 0 {
        let k = [1usize, 2, 4, vars.len()][(rng(seed) & 3) as usize];
        for _ in 0..k {
            let v = vars[rng(seed) as usize % vars.len()] as usize;
            let b = interesting(seed);
            if is_main { a.main_ram[v & 0xFFFF] = b } else { a.prg_ram[v] = b }
        }
        if is_main {
            clamp_effect_steps(&mut a.main_ram);
            clamp_limits(&mut a.main_ram);
        }
        let r = *real;
        fuzz_compare(a, n, is_main, r, 100 + k as u32);
        return;
    }
    // regions full of variables get a few random bytes
    let damage = [0u32, 1, 4, 16][(rng(seed) & 3) as usize];
    for _ in 0..damage {
        let v = rng(seed) as u8;
        let v = if rng(seed) & 1 == 0 { v & 7 } else { v };
        if is_main {
            // not the overlay's code at $FFE100, nor anything the original's stack use could reach
            let o = 0xE500 + (rng(seed) as usize % 0x1B00);
            a.main_ram[o] = v;
        } else {
            let o = 0x7800 + (rng(seed) as usize % 0x2800);
            a.prg_ram[o] = v;
        }
    }
    let mut r = *real;
    for i in 0..8 {
        r.d[i] = match rng(seed) & 3 {
            0 => real.d[i],
            1 => rng(seed) & 0xFF,
            2 => rng(seed) & 0xFFFF,
            _ => rng(seed) & 0x3F,
        };
    }
    for i in 0..7 {
        r.a[i] = match rng(seed) & 3 {
            0 => real.a[i],
            1 => {
                if is_main {
                    0xFF_E000 + (rng(seed) & 0x1FFE)
                } else {
                    0x7800 + (rng(seed) & 0x1FFE)
                }
            }
            2 => {
                if is_main {
                    0xFF_0000 + (rng(seed) & 0xEFFE)
                } else {
                    0x8000 + (rng(seed) & 0x3FFE)
                }
            }
            _ => real.a[i] & !1,
        };
    }
    // the stack: the original pushes, the translation doesn't, so keep it where no stray pointer finds it
    r.a[7] = if is_main { real.a[7] } else { 0x7E000 };
    r.c = rng(seed) & 1 != 0;
    r.z = rng(seed) & 1 != 0;
    r.n = rng(seed) & 1 != 0;
    r.v = false;
    r.x = rng(seed) & 1 != 0;
    if is_main && n.pc == 0xFF3484 {
        // effect_run: D0 = effect, D1 = its step; the game passes only steps inside the effect's table
        let e = (r.d[0] & 0xFF) as usize % 0x1E;
        r.d[0] = e as u32;
        if let Some((cnt, var)) = effect_steps(&a.main_ram, e) {
            let s = (r.d[1] & 0xFFFF) % cnt.max(1) as u32;
            if var == 0xE062 {
                r.d[1] = s;
            } else {
                a.main_ram[var as usize] = 0;
                a.main_ram[var as usize + 1] = s as u8;
            }
        }
    }
    if is_main {
        clamp_effect_steps(&mut a.main_ram);
        clamp_limits(&mut a.main_ram);
    }
    fuzz_compare(a, n, is_main, r, damage);
}

/// Runs original and translation from this state, each on its own copy of the machine, and compares the results.
fn fuzz_compare(mut a: Machine, n: &'static Native, is_main: bool, start: Regs, damage: u32) {
    // FUZZ_TRACE: name each trial before it runs, to find one that takes the process down
    if std::env::var("FUZZ_TRACE").is_ok() {
        eprintln!("trial {} ${:06x} damage {}", n.name, n.pc, damage);
    }
    let s = sim();
    if s.fuzz_fiber.is_null() {
        s.fuzz_fiber = fiber::create(8 << 20, fuzz_fiber);
        std::panic::set_hook(Box::new(|_| {}));
    }
    let start_ram = if std::env::var("FUZZ_DUMP").is_ok() { Some((a.main_ram.clone(), a.prg_ram.clone())) } else { None };
    let mut orig_m = a.clone();
    orig_m.time_hook = None;
    orig_m.sub_time_hook = None;
    orig_m.call_orig = Some(frozen_call_orig);
    orig_m.sub_call_orig = Some(sub_frozen_call_orig);
    orig_m.main_ops_next = u64::MAX;
    orig_m.sub_ops_next = u64::MAX;
    let mut orig_r = start;
    let is_int = if is_main { is_interrupt_entry(n.pc) } else { is_sub_interrupt_entry(n.pc) };
    s.trace.clear();
    unsafe { COV_ON = true };
    let oo = fuzz_orig(&mut orig_m, &mut orig_r, n.pc, is_main, is_int);
    unsafe { COV_ON = false };
    // the translation runs on a fiber it can be abandoned on
    a.time_hook = None;
    a.sub_time_hook = None;
    a.call_orig = Some(frozen_call_orig);
    a.sub_call_orig = Some(sub_frozen_call_orig);
    a.main_ops_next = u64::MAX;
    a.sub_ops_next = u64::MAX;
    a.main_ops = 0;
    a.sub_ops = 0;
    if is_main {
        a.main_int_mask = 7;
        a.main_ops_next = STACK_CHECK;
        a.time_hook = Some(fuzz_hook);
    } else {
        a.sub_int_mask = 7;
        a.sub_ops = 0;
        a.sub_ops_next = STACK_CHECK;
        a.sub_time_hook = Some(fuzz_sub_hook);
    }
    let mut nr = start;
    let mut job = FuzzJob { f: n.f, m: &mut a, r: &mut nr, outcome: 1, back: current_fiber(), panic_text: String::new() };
    unsafe { FUZZ_JOB = &mut job };
    fiber::switch(s.fuzz_fiber);
    let mut no = job.outcome;
    let map = if s.fuzzing { &mut s.fuzz_stats } else { &mut s.stats };
    let st = map.entry((is_main, n.pc, n.name)).or_default();
    st.name = n.name;
    if oo == 3 {
        st.crash += 1;
        return;
    }
    if no == 4 {
        if oo == 1 {
            // both still going: the translation's calls only ran out of stack first
            no = 1;
        } else {
            // the original returned where the translation kept going: a real difference
            st.fail += 1;
            if st.fail <= 5 {
                eprintln!("FUZZ FAIL {} ${:06x}: translation reached the stack limit where the original returned\n  regs {:08x?} damage {}", n.name, n.pc, start, damage);
            }
            return;
        }
    }
    if no == 2 {
        st.panic += 1;
        if st.reported < 3 {
            st.reported += 1;
            eprintln!("FUZZ PANIC {} ${:06x}: {}\n  regs {:08x?} damage {}", n.name, n.pc, job.panic_text, start, damage);
        }
        return;
    }
    if oo == 1 && no == 1 {
        st.both_loop += 1;
        if !n.blocking {
            s.waits.insert((is_main, n.pc));
        }
        return;
    }
    if oo == 1 || no == 1 {
        // one waits and the other doesn't: a real difference
        st.fail += 1;
        if let (Ok(dir), Some((ram, prg))) = (std::env::var("FUZZ_DUMP"), &start_ram) {
            let tag = format!("{}/{}_{:06x}_loop{}", dir, n.name, n.pc, st.fail);
            let _ = std::fs::write(format!("{}_before.bin", tag), if is_main { &ram[..] } else { &prg[..] });
            let _ = std::fs::write(format!("{}_regs.txt", tag), format!("start {:08x?}\n", start));
            // where the original was at the end: the last few thousand steps
            let t = &sim().trace;
            let tail: String = t[t.len().saturating_sub(4000)..].iter().map(|p| format!("{:06x}\n", p)).collect();
            let _ = std::fs::write(format!("{}_trace.txt", tag), format!("{} steps\n{}", t.len(), tail));
        }
        if st.fail <= 5 {
            eprintln!("FUZZ FAIL {} ${:06x}: original {} translation {}\n  regs {:08x?} damage {}", n.name, n.pc, if oo == 1 { "loops" } else { "returns" }, if no == 1 { "loops" } else { "returns" }, start, damage);
        }
        return;
    }
    if !is_main {
        // the sub's stack starts at $7E000: only what the original pushed there is left out of the comparison
        let lo = (unsafe { FUZZ_MIN_SP } as usize).clamp(0x60000, 0x7E000);
        a.prg_ram[lo..0x7E000].copy_from_slice(&orig_m.prg_ram[lo..0x7E000]);
    }
    let mut bad = orig_m.diff(&a, start.a[7], is_main);
    for i in 0..8 {
        if orig_r.d[i] != nr.d[i] {
            bad.push(format!("d{}: orig {:08x} native {:08x}", i, orig_r.d[i], nr.d[i]));
        }
        if i < 7 && (orig_r.a[i] ^ nr.a[i]) & 0xFFFFFF != 0 {
            bad.push(format!("a{}: orig {:08x} native {:08x}", i, orig_r.a[i], nr.a[i]));
        }
    }
    for (bit, x, y, nm) in [(1u8, orig_r.c, nr.c, "C"), (2, orig_r.v, nr.v, "V"), (4, orig_r.z, nr.z, "Z"), (8, orig_r.n, nr.n, "N")] {
        if n.flags & bit != 0 && x != y && !(n.pc == 0x6910 || n.pc == 0x602A) {
            bad.push(format!("{}: orig {} native {}", nm, x, y));
        }
    }
    if bad.is_empty() {
        st.ok += 1;
    } else {
        st.fail += 1;
        if let (Ok(dir), Some((ram, prg))) = (std::env::var("FUZZ_DUMP"), &start_ram) {
            // FUZZ_DUMP=dir: memory before, after the original and after the translation, and the registers
            let tag = format!("{}/{}_{:06x}_{}", dir, n.name, n.pc, st.fail);
            let (ram_o, ram_n) = if is_main { (&orig_m.main_ram, &a.main_ram) } else { (&orig_m.prg_ram, &a.prg_ram) };
            let _ = std::fs::write(format!("{}_before.bin", tag), if is_main { &ram[..] } else { &prg[..] });
            let _ = std::fs::write(format!("{}_orig.bin", tag), &ram_o[..]);
            let _ = std::fs::write(format!("{}_native.bin", tag), &ram_n[..]);
            let _ = std::fs::write(format!("{}_regs.txt", tag), format!("start {:08x?}\norig {:08x?}\nnative {:08x?}\n", start, orig_r, nr));
            let t: String = sim().trace.iter().map(|p| format!("{:06x}\n", p)).collect();
            let _ = std::fs::write(format!("{}_trace.txt", tag), t);
        }
        // failures have their own allowance, so panics and loops reported first don't hide them
        if st.fail <= 5 {
            eprintln!("FUZZ FAIL {} ${:06x}:\n  {}\n  regs {:08x?} damage {}", n.name, n.pc, bad.join("\n  "), start, damage);
        }
    }
}

/// Compares every translation with its original, from the current machine state with random changes.
fn fuzz_all(m: &mut Machine) {
    let s = sim();
    s.fuzzing = true;
    let mut seed = s.fuzz_seed;
    let base = m.clone();
    let main_real = regs_from(&s.main);
    let sub_real = regs_from(&s.sub);
    let n = s.fuzz_n;
    let only = s.fuzz_only.clone();
    let wanted = |pc: u32| only.is_empty() || only.contains(&pc);
    for t in main_tables() {
        for nv in t {
            if wanted(nv.pc) {
                for _ in 0..n {
                    fuzz_one(&base, nv, true, &main_real, &mut seed);
                }
            }
        }
    }
    for t in sub_tables() {
        for nv in t {
            if wanted(nv.pc) {
                for _ in 0..n {
                    fuzz_one(&base, nv, false, &sub_real, &mut seed);
                }
            }
        }
    }
    sim().fuzz_seed = seed;
    sim().fuzzing = false;
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cue = Path::new(&args[1]);
    let frames: u32 = args[2].parse().unwrap();
    let out = args.get(3).cloned().unwrap_or_else(|| "work/oracle".to_string());
    let snap: u32 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
    std::fs::create_dir_all(&out).unwrap();

    let disc = Disc::open(cue).expect("disc");
    let sys = disc.system_area();
    let subcode = disc.read_file("SUBCODE.BIN").unwrap();
    let mut m = Machine::new(Some(disc));
    m.cd.load_speed = std::env::var("LOAD_SPEED").ok().and_then(|v| v.parse().ok()).unwrap_or(1);

    // main: IP at $FF0000 (disc offset 0x200..0x6800)
    m.main_ram[..0x6600].copy_from_slice(&sys[0x200..0x6800]);
    // sub: SP at $6000, SUBCODE at $D400
    m.prg_ram[0x6000..0x7800].copy_from_slice(&sys[0x6800..0x8000]);
    m.prg_ram[0xD400..0xD400 + subcode.len()].copy_from_slice(&subcode);
    // sub-side BIOS stubs: level-2 vector -> trampoline calling SP_int2 ($60BE)
    let int2: [u8; 18] = [0x48, 0xE7, 0xFF, 0xFE, 0x4E, 0xB9, 0x00, 0x00, 0x60, 0xBE, 0x4C, 0xDF, 0x7F, 0xFF, 0x4E, 0x73, 0x4E, 0x71];
    m.prg_ram[SUB_INT2_STUB as usize..SUB_INT2_STUB as usize + 18].copy_from_slice(&int2);
    m.prg_ram[0..4].copy_from_slice(&0x5E80u32.to_be_bytes());
    m.prg_ram[0x4..0x8].copy_from_slice(&0x206u32.to_be_bytes());
    m.prg_ram[0x68..0x6C].copy_from_slice(&SUB_INT2_STUB.to_be_bytes());
    // level 3 (timer) goes through the BIOS jump slot at $5F82, whose target the game patches at $5F84
    m.prg_ram[0x6C..0x70].copy_from_slice(&0x5F82u32.to_be_bytes());
    m.prg_ram[0x5F82..0x5F84].copy_from_slice(&[0x4E, 0xF9]);

    let mut main: Cpu = M68000::new_no_reset();
    main.regs.ssp = Wrapping(0xFFFFFD00);
    main.regs.pc = Wrapping(0xFF0000);
    main.regs.sr.s = true;
    main.regs.sr.interrupt_mask = 7;
    let mut sub: Cpu = M68000::new_no_reset();
    sub.regs.ssp = Wrapping(0x5E80);
    sub.regs.sr.s = true;
    sub.regs.sr.interrupt_mask = 0;
    sub.regs.pc = Wrapping(0x602E);
    {
        let mut b = SubBus { m: &mut m };
        push32(&mut sub, &mut b, BIOS_RET_MAIN);
    }

    let env_u32 = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<u32>().ok());
    let mut sim_box = Box::new(Sim {
        main,
        sub,
        frame: 0,
        frames,
        line: 0,
        line_cyc: 0,
        done: false,
        native_mode: env_u32("NATIVE").unwrap_or(0),
        measure: std::env::var("MEASURE").ok().map(|_| Measure::default()),
        table: main_tables().flat_map(|t| t.iter()).map(|n| (n.pc, n)).collect(),
        stats: Default::default(),
        in_native: false,
        native_now: None,
        l2_blocked: false,
        l2_prompt: 0,
        vint_due: false,
        vint_at: 0,
        hint_pending: false,
        hint_count: 0,
        pcm_acc: 0,
        sub_acc: 0,
        timer_acc: 0,
        timer_due: false,
        sub_state: 1,
        sub_wait_pc: 0,
        sub_budget: 0,
        main_fiber: fiber::adopt_thread(),
        sub_fiber: fiber::create(16 << 20, sub_fiber_main),
        machine: std::ptr::null_mut(),
        sub_mode: env_u32("NATIVE_SUB").or(env_u32("NATIVE")).unwrap_or(0),
        
        autostart: std::env::var("AUTOSTART").ok().and_then(|v| {
            let (a, b) = v.split_once(':')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        }),
        snap,
        out: out.clone(),
        fb: vec![0; 320 * 240],
        line_buf: vec![0; 320],
        fb_size: (320, 224),
        hot_frame: env_u32("HOT").unwrap_or(u32::MAX),
        main_hist: Default::default(),
        sub_hist: Default::default(),
        main_cov: Default::default(),
        sub_cov: Default::default(),
        main_ring: Default::default(),
        sub_ring: Default::default(),
        bios_calls: Default::default(),
        watch_main: std::env::var("WATCH").ok().and_then(|v| usize::from_str_radix(&v, 16).ok()),
        watch_val: 0,
        sub_brk: std::env::var("SUBBRK").unwrap_or_default().split(',').filter_map(|v| u32::from_str_radix(v, 16).ok()).collect(),
        fuzz_at: std::env::var("FUZZ").unwrap_or_default().split(',').filter_map(|v| v.parse().ok()).collect(),
        fuzz_n: env_u32("FUZZ_N").unwrap_or(40),
        fuzz_only: std::env::var("FUZZ_ONLY").unwrap_or_default().split(',').filter_map(|v| u32::from_str_radix(v, 16).ok()).collect(),
        // FUZZ_SEED=n: other random trials than the usual ones
        fuzz_seed: std::env::var("FUZZ_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0x9E37_79B9_7F4A_7C15),
        vs_hist: Default::default(),
        flick: std::env::var("FLICK").is_ok(),
        pic: (0, 0),
        anchor: (0, 0, 0),
        seen: HashMap::new(),
        // PAD_REPLAY=file: the pad from a PAD_LOG, by picture and frames since it appeared, instead of any other input
        pad_replay: std::env::var("PAD_REPLAY").ok().map(|f| {
            std::fs::read_to_string(f).unwrap().lines().filter_map(|l| {
                let v: Vec<&str> = l.split_whitespace().collect();
                Some(((u64::from_str_radix(v.first()?, 16).ok()?, v.get(1)?.parse().ok()?, v.get(2)?.parse().ok()?), v.get(3)?.parse().ok()?))
            }).collect()
        }),
        flicks: 0,
        fb_prev: [vec![0; 320 * 240], vec![0; 320 * 240]],
        monkey: env_u32("MONKEY").map(|v| v as u64 * 2 + 0x1234_5679_0001),
        monkey_pad: 0,
        // PLAYER=seed: presses only when the game waits for one, chosen by what's waiting, not when, so runs whose
        // timing differs a little still make the same choices; each choice goes to player.txt
        player: env_u32("PLAYER").map(|v| v as u64 * 2 + 0x2545_F491_4F6C_DD1D),
        player_q: Default::default(),
        player_key: 0,
        player_since: 0,
        player_acted: false,
        player_target: None,
        player_last: Vec::new(),
        player_n: 0,
        player_patched: false,
        waits: Default::default(),
        fuzz_fiber: std::ptr::null_mut(),
        fuzz_stats: Default::default(),
        scripts: Default::default(),
        fuzzing: false,
        quick: None,
        quick_q: Default::default(),
        title: Default::default(),
        loaded_at: None,
        wanted_modes: (0, 0),
        cov_real: Default::default(),
        cov_fuzz: Default::default(),
        trace_on: std::env::var("FUZZ_DUMP").is_ok(),
        trace: Vec::new(),
        pick: std::env::var("PICK").unwrap_or_default().split(',').filter_map(|v| v.parse().ok()).collect(),
        pick_q: Default::default(),
        pick_end: 0,
        menu_dump: std::env::var("MENU_DUMP").ok(),
    });
    sim_box.wanted_modes = (sim_box.native_mode, sim_box.sub_mode);
    m.skip_options = std::env::var("SKIP_OPTIONS").is_ok();
    if let Ok(p) = std::env::var("SAV") {
        m.brm.load_bytes(&std::fs::read(p).expect("SAV file"));
        eprintln!("save slots (script file per slot): {:?}", snatcher::save_screen::places(&m.brm));
    }
    // SLOT=1..4, or 0 for the latest save
    if env_u32("SLOT").is_some() && sim_box.pad_replay.is_some() {
        // the load's presses come from the log; it also skips the options screen
        m.skip_options = true;
    } else if let Some(n) = env_u32("SLOT") {
        let slot = if n == 0 { m.brm.latest_save() } else { Some(n as usize - 1) };
        let mut q = snatcher::quick_load::QuickLoad::new(slot.expect("a save to load"));
        q.reset_done();
        sim_box.quick = Some(q);
        // LOAD_NATIVE=1: load on the translations (faster). A translated loop entered during the load never returns,
        // so everything after it would stay translated too: by default the load runs on the code that was asked for.
        if env_u32("LOAD_NATIVE") == Some(1) {
            sim_box.native_mode = 1;
            sim_box.sub_mode = 1;
        }
        m.skip_options = true;
    }
    unsafe { SIM = &mut *sim_box };
    m.time_hook = Some(native_time_hook);
    m.call_orig = Some(native_call_orig);
    m.sub_time_hook = Some(sub_native_hook);
    m.sub_call_orig = Some(sub_native_call_orig);
    if let Some(me) = sim().measure.as_mut() {
        me.real = &m as *const Machine as usize;
        m.routine_hook = Some(measure_hook);
    }
    m.main_ops_next = u64::MAX;
    start_line(&mut m, sim());

    run_main_until(&mut m, 0, 0);
    finish(&mut m);
}

/// The end of a run: reports, coverage and memory into the output directory.
fn finish(m: &mut Machine) {
    let s = sim();
    let out = s.out.clone();
    for l in m.cd.log.iter().take(10) {
        println!("cd log: {}", l);
    }
    let top = |h: &BTreeMap<u32, u32>, n: usize, tag: &str| {
        let mut v: Vec<_> = h.iter().collect();
        v.sort_by_key(|x| std::cmp::Reverse(*x.1));
        for (pc, c) in v.iter().take(n) {
            println!("{} hot {:06x} {}", tag, pc, c);
        }
    };
    top(&s.main_hist, 12, "main");
    top(&s.sub_hist, 25, "sub");
    for ((is_main, pc, _), st) in &s.stats {
        println!("check {} {:06x} {:32} calls {:8} ok {} fail {}", if *is_main { "main" } else { "sub " }, pc, st.name, st.calls, st.ok, st.fail);
    }
    // one line for every translated routine, reached or not
    let mut report = String::from("cpu\tentry\tname\tblocking\tcalls\treal_ok\treal_fail\treal_loop\tfuzz_ok\tfuzz_fail\tfuzz_panic\tfuzz_crash\tfuzz_loop\n");
    let mut all: Vec<(bool, &'static Native)> = main_tables().flat_map(|t| t.iter()).map(|n| (true, n)).collect();
    all.extend(sub_tables().flat_map(|t| t.iter()).map(|n| (false, n)));
    all.extend(snatcher::game::sub_o::OVERLAYS.iter().flat_map(|(_, t)| t.iter()).map(|n| (false, n)));
    for (is_main, n) in all {
        let k = (is_main, n.pc, n.name);
        let d = FuzzStat::default();
        let r = s.stats.get(&k).unwrap_or(&d);
        let f = s.fuzz_stats.get(&k).unwrap_or(&d);
        report += &format!(
            "{}\t{:06x}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            if is_main { "main" } else { "sub" }, n.pc, n.name, n.blocking, r.calls, r.ok, r.fail, r.both_loop + r.one_loop, f.ok, f.fail, f.panic, f.crash, f.both_loop + f.one_loop
        );
    }
    std::fs::write(format!("{}/report.tsv", out), report).unwrap();
    measure_write(&out);
    let mut cov = String::new();
    for (kind, set) in [("real", &s.cov_real), ("fuzz", &s.cov_fuzz)] {
        for (img, from, to) in set {
            cov += &format!("{} {} {:06x} {:06x}\n", kind, img, from, to);
        }
    }
    std::fs::write(format!("{}/cov_edges.txt", out), cov).unwrap();
    let sp: Vec<String> = s.scripts.iter().map(|v| format!("SP{:02}", v)).collect();
    std::fs::write(format!("{}/scripts.txt", out), sp.join(" ")).unwrap();
    if !s.waits.is_empty() {
        let v: Vec<String> = s.waits.iter().map(|(_, pc)| format!("{:x}", pc)).collect();
        println!("found waiting, not marked blocking: {}", v.join(" "));
    }
    if !s.fuzz_stats.is_empty() {
        let mut total = (0u64, 0u64);
        for ((is_main, pc, _), st) in &s.fuzz_stats {
            total.0 += st.ok as u64;
            total.1 += st.fail as u64;
            println!("fuzz {} {:06x} {:28} ok {:5} fail {:5} panic {:4} crash {:4} both-loop {:4} one-loop {:4}", if *is_main { "main" } else { "sub " }, pc, st.name, st.ok, st.fail, st.panic, st.crash, st.both_loop, st.one_loop);
        }
        println!("fuzz total: ok {} fail {}", total.0, total.1);
    }
    if s.flick {
        println!("flicker events: {}", s.flicks);
    }
    println!("sub BIOS calls (addr, d0): {:x?}", s.bios_calls);
    println!("coverage: main {} pcs, sub {} pcs", s.main_cov.len(), s.sub_cov.len());
    std::fs::write(format!("{}/main_ram.bin", out), &m.main_ram).unwrap();
    std::fs::write(format!("{}/vram.bin", out), &m.vdp.vram).unwrap();
    std::fs::write(format!("{}/prg_ram.bin", out), &m.prg_ram).unwrap();
    std::fs::write(format!("{}/word_ram.bin", out), &m.word_ram).unwrap();
    std::fs::write(format!("{}/cram.bin", out), m.vdp.cram.iter().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>()).unwrap();
    let cov = |s: &BTreeSet<u32>| s.iter().map(|v| format!("{:06x}\n", v)).collect::<String>();
    std::fs::write(format!("{}/main_cov.txt", out), cov(&s.main_cov)).unwrap();
    std::fs::write(format!("{}/sub_cov.txt", out), cov(&s.sub_cov)).unwrap();
}
