//! Runs the translated game: both CPUs, video lines, interrupts.
//!
//! The main CPU's code runs on the thread's own fiber and the sub CPU's on a second one. Time is measured in
//! sixteenths of a cycle. About every 32 main cycles the hook adds the sub CPU's share of the time passed, finishes
//! any complete video lines, lets the sub CPU run once it is more than a few microseconds behind (and straight away
//! when its level 2 interrupt is pending and it can take it), and delivers due interrupts on top of whatever is
//! running, exactly as the 68000s take them between instructions.

use crate::cpu::Regs;
use crate::game::{self, main_boot_init};
use crate::hw::{LINE_MCLK, MASTER_CLOCK, Machine, SUB_CLOCK, fiber};
use crate::pce_sprites::Swap;
use crate::stage::{self, Line, Picture, Shape, Sprites};
use crate::stage_gl::StageGl;

/// What the program outside the game supplies.
pub trait Host {
    /// A finished video frame: `w` x `h` pixels, 0RGB, `stride` pixels per row.
    fn frame(&mut self, pixels: &[u32], w: usize, h: usize, stride: usize);
    /// New sound, 44100 Hz stereo. Blocks while too much is queued: this is what paces the game.
    fn audio(&mut self, samples: &[(i16, i16)]);
    /// Pad state, bit set = pressed: UP DOWN LEFT RIGHT B C A START, then Z Y X MODE.
    fn pad(&mut self) -> u16;
    /// Called with the backup RAM's new contents when the game has changed them.
    fn save(&mut self, data: &[u8]);
    /// Whether to draw on the GPU.
    fn gpu(&self) -> bool {
        false
    }
    /// What draws the game: the GPU's name, or why it isn't the GPU.
    fn drawn_by(&mut self, _who: Result<String, String>) {}
    /// Whether `numbers` is wanted.
    fn wants_numbers(&self) -> bool {
        false
    }
    /// Before `frame`: every pixel's colour number, or `art::SPRITE`, and the colours of a line in the middle of the
    /// game's main picture.
    fn numbers(&mut self, _numbers: &[u8], _colours: &[u32; 64]) {}
    /// Before `numbers`: what to draw in place of some of the sprites, given the list of them, the art and every line.
    fn swaps(&mut self, _sprites: &Sprites, _art: &[u8], _lines: &[(Line, Shape, usize)]) -> Vec<Swap> {
        Vec::new()
    }
    /// Once per frame, for test tools.
    fn inspect(&mut self, _m: &mut Machine) {}
}

struct Sched {
    host: Box<dyn Host>,
    machine: *mut Machine,
    main_fiber: fiber::Fiber,
    sub_fiber: fiber::Fiber,
    line: u32,
    line_cyc: u32,
    vint_due: bool,
    vint_at: u32,
    hint_pending: bool,
    hint_count: u32,
    pcm_acc: u64,
    sub_acc: u64,
    timer_acc: u32,
    timer_due: bool,
    sub_budget: i64,
    /// a pending level 2 interrupt the sub CPU can't take yet (masked), as its hook last saw
    l2_blocked: bool,
    fb: Vec<u32>,
    numbers: Vec<u8>,
    /// the picture as `Picture::numbers` draws it
    painted: Vec<u32>,
    picture: Picture,
    /// the art as the last frame left it
    art: Vec<u8>,
    gpu: Option<StageGl>,
    last_save: Vec<u8>,
    frame: u32,
}

static mut SCHED: *mut Sched = std::ptr::null_mut();

fn sched() -> &'static mut Sched {
    // one thread; only one fiber runs at a time
    unsafe { &mut *SCHED }
}

fn start_line(m: &mut Machine, s: &mut Sched) {
    let line = s.line;
    if (line as usize) < stage::H {
        s.picture.add_line(&mut m.stage);
        // the H-INT counter runs on active lines and reloads during vblank
        if s.hint_count == 0 {
            s.hint_count = m.stage.line_gap as u32;
            s.hint_pending = true;
        } else {
            s.hint_count -= 1;
        }
    } else {
        s.hint_count = m.stage.line_gap as u32;
    }
    if line == 224 {
        m.stage.between_frames = true;
        s.vint_due = true;
        s.vint_at = 112; // V-INT comes ~112 68k cycles after the vblank flag sets
    }
    if line == 0 {
        m.stage.between_frames = false;
    }
    m.stage.busy = m.stage.busy.saturating_sub(100);
    m.cd.tick();
    // one sample per 384 sub clocks
    s.pcm_acc += LINE_MCLK * SUB_CLOCK;
    m.pcm.run((s.pcm_acc / (MASTER_CLOCK * 384)) as u32);
    s.pcm_acc %= MASTER_CLOCK * 384;
    m.audio_line();
}

fn end_frame(m: &mut Machine, s: &mut Sched) {
    s.host.inspect(m);
    let mut swapped = false;
    if s.host.wants_numbers() {
        s.numbers.resize(stage::W * stage::H, 0);
        s.painted.resize(stage::W * stage::H, 0);
        swapped = s.picture.numbers(&mut s.art.clone(), &mut s.numbers, &mut s.painted, |sprites, art, lines| s.host.swaps(sprites, art, lines));
        s.host.numbers(&s.numbers, &s.picture.lines[70].0.colours);
    }
    let drawn = s.gpu.as_mut().map(|g| g.draw(&s.picture, &mut s.fb));
    if drawn == Some(true) {
        s.picture.keep_art(&mut s.art);
    } else {
        if drawn.is_some() {
            s.gpu = None;
            s.host.drawn_by(Err("the GPU stopped drawing".into()));
        }
        s.picture.paint(&mut s.art, &mut s.fb);
    }
    if swapped {
        s.fb.copy_from_slice(&s.painted);
    }
    s.picture.clear();
    s.host.frame(&s.fb, stage::W, stage::H, stage::W);
    s.host.audio(&m.audio.out);
    m.audio.out.clear();
    m.pad[0] = s.host.pad();
    s.frame = s.frame.wrapping_add(1);
    if s.frame % 60 == 0 {
        let d = m.brm.to_bytes();
        if d != s.last_save {
            s.host.save(&d);
            s.last_save = d;
        }
    }
}

/// Sub CPU cycles it may fall behind the main CPU before it runs (about 8us).
const SUB_QUANTUM: i64 = 96;

fn advance_main(m: &mut Machine, cycles: u32) {
    let s = sched();
    // kept in master clocks: a line is 488 4/7 main-CPU cycles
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
        s.machine = m;
        if s.sub_budget > 0 {
            fiber::switch(s.sub_fiber);
        }
        s.line += 1;
        if s.line == 262 {
            s.line = 0;
            end_frame(m, s);
        }
        start_line(m, s);
    }
    // The sub CPU keeps within a few microseconds of the main CPU, not a line, and a level 2 interrupt it can take
    // runs it at once. The game's level 2 handler picks its job from a flag the main CPU clears at the next V-INT,
    // so a late start can pick the wrong one and leave both CPUs waiting on each other (after the intro's car scene).
    // Once taken, sp_int2 reads that flag with its first access, before any hook can stop it.
    if s.sub_budget >= SUB_QUANTUM || m.ga.ifl2 && !s.l2_blocked && s.sub_budget > 0 {
        s.machine = m;
        fiber::switch(s.sub_fiber);
    }
}

/// The main CPU takes an interrupt: level 6 goes through the BIOS's vector to the address at $FFFD08, level 4
/// to the address in the gate array register.
fn main_interrupt(m: &mut Machine, level: u8) {
    let pc = if level == 6 { m.main_read32(0xFFFD08) } else { 0xFF0000 | m.ga.hint_vec as u32 };
    let saved_next = m.main_ops_next;
    let saved_mask = m.main_int_mask;
    m.main_int_mask = level;
    m.main_ops_next = m.main_ops + 16 * 128;
    let mut r = Regs::default();
    r.a[7] = 0xFFFD00;
    game::call_main(m, &mut r, pc);
    m.main_int_mask = saved_mask;
    let _ = saved_next;
    // back to a lower mask: whatever else is pending comes now, and the handler's time since the last hook counts
    m.main_ops_next = m.main_ops;
}

fn main_hook(m: &mut Machine) {
    let s = sched();
    // in sixteenths of a cycle: the part of a cycle left over counts next time
    let done = (m.main_ops - m.main_ops_seen) / 16;
    m.main_ops_seen += done * 16;
    m.main_ops_next = m.main_ops + 4 * 128;
    advance_main(m, done as u32);
    let mask = m.main_int_mask;
    if s.hint_pending && m.stage.line_calls && mask < 4 {
        s.hint_pending = false;
        main_interrupt(m, 4);
    } else if s.vint_due && s.line_cyc >= s.vint_at * 7 {
        if m.stage.frame_calls && mask < 6 {
            s.vint_due = false;
            main_interrupt(m, 6);
        } else if !m.stage.frame_calls {
            s.vint_due = false;
        }
    }
}

fn sub_advance(m: &mut Machine, cycles: u32) {
    let s = sched();
    if m.ga.timer != 0 && m.ga.sub_int_mask & 0x08 != 0 {
        // period = (reload + 1) * 30.72us, i.e. 384 sub clocks per count at 12.5 MHz
        s.timer_acc += cycles;
        let period = (m.ga.timer as u32 + 1) * 384;
        if s.timer_acc >= period {
            s.timer_acc %= period;
            s.timer_due = true;
        }
    }
    s.sub_budget -= cycles as i64;
    if s.sub_budget <= 0 {
        s.machine = m;
        fiber::switch(s.main_fiber);
    }
}

fn sub_interrupt(m: &mut Machine, level: u8) {
    let saved_next = m.sub_ops_next;
    let saved_mask = m.sub_int_mask;
    m.sub_int_mask = level;
    m.sub_ops_next = m.sub_ops + 8 * 128;
    let mut r = Regs::default();
    r.a[7] = 0x5E00;
    if level == 2 {
        // the BIOS handler calls SP's
        game::sub_sp::sp_int2(m, &mut r);
    } else {
        // the jump slot at $5F82 that the game aims at $D48E
        let pc = m.sub_read32(0x5F84);
        game::call_sub(m, &mut r, pc);
    }
    m.sub_int_mask = saved_mask;
    let _ = saved_next;
    m.sub_ops_next = m.sub_ops;
}

fn sub_hook(m: &mut Machine) {
    let s = sched();
    let done = (m.sub_ops - m.sub_ops_seen) / 16;
    m.sub_ops_seen += done * 16;
    m.sub_ops_next = m.sub_ops + 4 * 128;
    // as it stands before the sub CPU may stop for the main one, so the main CPU sees its current mask
    s.l2_blocked = m.ga.ifl2 && (m.ga.sub_int_mask & 0x04 == 0 || m.sub_int_mask >= 2);
    sub_advance(m, done as u32);
    let mask = m.sub_int_mask;
    s.l2_blocked = m.ga.ifl2 && (m.ga.sub_int_mask & 0x04 == 0 || mask >= 2);
    if s.timer_due && mask < 3 {
        s.timer_due = false;
        sub_interrupt(m, 3);
    } else if m.ga.ifl2 && m.ga.sub_int_mask & 0x04 != 0 && mask < 2 {
        s.l2_blocked = false;
        m.ga.ifl2 = false;
        m.sub_waiting = false;
        sub_interrupt(m, 2);
    }
}

extern "system" fn sub_fiber_main(_: *mut std::ffi::c_void) {
    let m = unsafe { &mut *sched().machine };
    let mut r = Regs::default();
    r.a[7] = 0x5E80;
    game::sub_sp::sp_init(m, &mut r);
    // the BIOS turns the level 2 interrupt on, then calls SP_main for ever
    m.ga.sub_int_mask |= 0x04;
    loop {
        game::sub_sp::sp_main(m, &mut r);
        m.sub_delay(40);
    }
}

/// Puts the two programs where the BIOS loads them.
pub fn load_programs(m: &mut Machine) {
    let (sys, subcode) = {
        let d = m.disc.as_ref().expect("disc");
        (d.system_area(), d.read_file("SUBCODE.BIN").expect("SUBCODE.BIN"))
    };
    m.main_ram[..0x6600].copy_from_slice(&sys[0x200..0x6800]);
    m.prg_ram[0x6000..0x7800].copy_from_slice(&sys[0x6800..0x8000]);
    m.prg_ram[0xD400..0xD400 + subcode.len()].copy_from_slice(&subcode);
    // the BIOS's level 3 jump slot, whose target the game patches at $5F84
    m.prg_ram[0x5F82..0x5F84].copy_from_slice(&[0x4E, 0xF9]);
}

/// The game left for the BIOS's menu. Starts it again from the beginning on new stacks; the old ones are abandoned.
fn bios_reset(m: &mut Machine) {
    let s = sched();
    let audio_out = std::mem::take(&mut m.audio.out);
    m.power_on();
    m.audio.out = audio_out;
    load_programs(m);
    s.line = 0;
    s.picture.clear();
    s.line_cyc = 0;
    s.vint_due = false;
    s.hint_pending = false;
    s.hint_count = 0;
    s.timer_acc = 0;
    s.timer_due = false;
    s.sub_budget = 0;
    s.l2_blocked = false;
    s.machine = m;
    s.sub_fiber = fiber::create(16 << 20, sub_fiber_main);
    s.main_fiber = fiber::create(16 << 20, main_fiber_main);
    fiber::switch(s.main_fiber);
    unreachable!();
}

extern "system" fn main_fiber_main(_: *mut std::ffi::c_void) {
    let s = sched();
    let m = unsafe { &mut *s.machine };
    m.time_hook = Some(main_hook);
    m.sub_time_hook = Some(sub_hook);
    m.bios_reset = Some(bios_reset);
    m.main_ops_next = m.main_ops + 16 * 128;
    m.main_ops_seen = m.main_ops;
    m.sub_ops_next = m.sub_ops + 8 * 128;
    m.sub_ops_seen = m.sub_ops;
    start_line(m, s);
    let mut r = Regs::default();
    r.a[7] = 0xFFFD00;
    main_boot_init::ip_init(m, &mut r);
    // $FF0696: the main CPU's foreground does nothing; everything happens in its interrupts
    loop {
        m.main_idle(40);
    }
}

/// Runs the game for ever on the calling thread.
pub fn run(mut m: Machine, host: Box<dyn Host>) -> ! {
    load_programs(&mut m);
    m.pcm.capture = true;
    m.audio.enabled = true;
    let last_save = m.brm.to_bytes();
    let mut s = Box::new(Sched {
        host,
        machine: std::ptr::null_mut(),
        main_fiber: std::ptr::null_mut(),
        sub_fiber: std::ptr::null_mut(),
        line: 0,
        line_cyc: 0,
        vint_due: false,
        vint_at: 0,
        hint_pending: false,
        hint_count: 0,
        pcm_acc: 0,
        sub_acc: 0,
        timer_acc: 0,
        timer_due: false,
        sub_budget: 0,
        l2_blocked: false,
        fb: vec![0; stage::W * stage::H],
        numbers: Vec::new(),
        painted: Vec::new(),
        picture: Picture::default(),
        art: vec![0; 0x10000],
        gpu: None,
        last_save,
        frame: 0,
    });
    if s.host.gpu() {
        match StageGl::off_screen() {
            Ok(g) => {
                s.host.drawn_by(Ok(g.name()));
                s.gpu = Some(g);
            }
            Err(e) => s.host.drawn_by(Err(e)),
        }
    }
    unsafe { SCHED = Box::into_raw(s) };
    fiber::adopt_thread();
    let s = sched();
    s.machine = &mut m;
    s.sub_fiber = fiber::create(16 << 20, sub_fiber_main);
    s.main_fiber = fiber::create(16 << 20, main_fiber_main);
    fiber::switch(s.main_fiber);
    unreachable!();
}
