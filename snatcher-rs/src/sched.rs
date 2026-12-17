//! Runs the translated game: both CPUs, video lines, interrupts.
//!
//! The main CPU's code runs on the thread's own fiber and the sub CPU's on a second one. Time is measured in bus
//! accesses (8 cycles each). Every 16 main accesses the hook finishes any complete video lines, each of which
//! lets the sub CPU run for its share of cycles, and delivers due interrupts on top of whatever is running,
//! exactly as the 68000s take them between instructions.

use crate::cpu::Regs;
use crate::game::{self, main_boot_init};
use crate::hw::{LINE_MCLK, MASTER_CLOCK, SUB_CLOCK, fiber, Machine};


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
    /// Once per frame, for test tools.
    fn inspect(&mut self, _m: &mut Machine) {}
    /// When the planes scroll, how many steps to show a frame in (see `between_frames`), the frame itself being the
    /// last: the display's refreshes per frame. 0 or 1 for none.
    fn wants_between(&self) -> u32 {
        0
    }
    /// The next frame's in-between frames, oldest first, each 320 pixels to a row; empty when it has none. Comes
    /// just before `frame`.
    fn between(&mut self, _frames: &[Vec<u32>]) {}
}

/// What a line was drawn with, so that it can be drawn again at another scroll position.
#[derive(Clone, Copy)]
struct LineState {
    reg: [u8; 32],
    cram: [u16; 64],
    vsram: [u16; 64],
    hscroll: [u16; 2],
}

const BLANK_LINE: LineState = LineState { reg: [0; 32], cram: [0; 64], vsram: [0; 64], hscroll: [0; 2] };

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
    fb: Vec<u32>,
    line_buf: Vec<u32>,
    fb_size: (usize, usize),
    /// this frame's lines and the last one's, and the size the last one was
    lines: Vec<LineState>,
    prev_lines: Vec<LineState>,
    prev_size: Option<(usize, usize)>,
    /// the last frame's sprite table: where it was in VRAM, and its entries
    prev_sat: (usize, Vec<u8>),
    between: Vec<Vec<u32>>,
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
    let (w, h) = m.vdp.screen_size();
    if (line as usize) < h {
        let v = &m.vdp;
        s.lines[line as usize] = LineState { reg: v.reg, cram: v.cram, vsram: v.vsram, hscroll: v.line_hscroll(line as usize) };
        m.vdp.render_line(line as usize, &mut s.line_buf[..w]);
        let o = line as usize * 320;
        s.fb[o..o + w].copy_from_slice(&s.line_buf[..w]);
        s.fb_size = (w, h);
        // the H-INT counter runs on active lines and reloads during vblank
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
        // the frame is drawn and VRAM still holds what it was drawn from: the game changes it during vblank
        s.between.clear();
        let most = s.host.wants_between();
        if most >= 2 {
            between_frames(m, s, most as i32);
        }
        std::mem::swap(&mut s.lines, &mut s.prev_lines);
        s.prev_size = Some(s.fb_size);
        let (sat, count) = sprite_table(&m.vdp.reg);
        s.prev_sat = (sat, m.vdp.vram[sat..sat + count * 8].to_vec());
        m.vdp.in_vblank = true;
        m.vdp.vint_pending = true;
        s.vint_due = true;
        s.vint_at = 112; // V-INT comes ~112 68k cycles after the vblank flag sets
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
    m.audio_line();
}

/// Most a plane may move between frames and still be scrolling, rather than cutting to somewhere else.
const MAX_STEP: i32 = 16;

/// Scroll positions are 10 bits and wrap: the short way from `a` to `b`.
fn scroll_step(a: u16, b: u16) -> i32 {
    let d = (b as i32 - a as i32).rem_euclid(1024);
    if d >= 512 { d - 1024 } else { d }
}

/// Step `j` of `k` from scroll position `a` to `b`, to the nearest pixel: `a` at 0, `b` at `k`.
fn scroll_between(a: u16, b: u16, j: i32, k: i32) -> u16 {
    (b as i32 - (scroll_step(a, b) * (k - j) + k / 2).div_euclid(k)).rem_euclid(1024) as u16
}

/// Most a sprite may move between frames and still be the same one moving.
const MAX_SPRITE_STEP: i32 = 32;
/// Most a colour may change between frames, in each of its 0-7 levels, and still be fading rather than swapped.
const MAX_FADE_STEP: i32 = 2;

/// The sprite attribute table's place in VRAM and its number of entries, by a line's registers.
fn sprite_table(reg: &[u8; 32]) -> (usize, usize) {
    if reg[12] & 0x81 != 0 { (((reg[5] & 0x7E) as usize) << 9, 80) } else { (((reg[5] & 0x7F) as usize) << 9, 64) }
}

/// The sprite table's slots the chip draws: those on the list of links from the first.
fn linked_slots(table: &[u8]) -> Vec<bool> {
    let count = table.len() / 8;
    let mut on = vec![false; count];
    let mut i = 0;
    for _ in 0..count {
        on[i] = true;
        let link = (table[i * 8 + 3] & 0x7F) as usize;
        if link == 0 || link >= count {
            break;
        }
        i = link;
    }
    on
}

/// A line's colours `t` of the way from the last frame's palette to this one's, for the shadow and highlight modes as
/// well. None if the palette isn't fading (see `fading`).
fn blended_palette(prev: &[u16; 64], cur: &[u16; 64], t: f32) -> Option<Box<[[u32; 64]; 3]>> {
    if !fading(prev, cur) {
        return None;
    }
    let mut out = Box::new([[0u32; 64]; 3]);
    for (mode, row) in out.iter_mut().enumerate() {
        for (i, px) in row.iter_mut().enumerate() {
            let (a, b) = (crate::hw::vdp_render::cram_rgb(prev[i], mode as u8), crate::hw::vdp_render::cram_rgb(cur[i], mode as u8));
            *px = if prev[i] == cur[i] {
                b
            } else {
                let mix = |sh: u32| {
                    let (x, y) = (((a >> sh) & 0xFF) as f32, ((b >> sh) & 0xFF) as f32);
                    ((x + (y - x) * t).round() as u32) << sh
                };
                mix(16) | mix(8) | mix(0)
            };
        }
    }
    Some(out)
}

/// A colour changed no more than a fade's step in each channel.
fn fade_step(a: u16, b: u16) -> bool {
    [1, 5, 9].iter().all(|&sh| (((a >> sh) & 7) as i32 - ((b >> sh) & 7) as i32).abs() <= MAX_FADE_STEP)
}

/// Least number of colours a fade changes at once. Fewer is a colour animation, such as a neon sign blinking, which
/// stays as crisp as the game draws it.
const FADE_MIN_COLOURS: usize = 8;

/// The palette is fading: enough colours changed, each by a fade's step, all darker or all lighter.
fn fading(prev: &[u16; 64], cur: &[u16; 64]) -> bool {
    let level = |c: u16| [1, 5, 9].iter().map(|&sh| ((c >> sh) & 7) as i32).sum::<i32>();
    let (mut darker, mut lighter) = (0, 0);
    for (&a, &b) in prev.iter().zip(cur) {
        if a == b {
            continue;
        }
        if !fade_step(a, b) {
            return false;
        }
        match level(b).cmp(&level(a)) {
            std::cmp::Ordering::Less => darker += 1,
            std::cmp::Ordering::Greater => lighter += 1,
            std::cmp::Ordering::Equal => return false,
        }
    }
    (darker == 0 || lighter == 0) && darker + lighter >= FADE_MIN_COLOURS
}

/// When things moved or faded a little since the last frame, draws this frame again `most - 1` times part of the way
/// back towards it, into `s.between`, for displays faster than 60 Hz to show in between. Three kinds of change are
/// spread out: the planes' scroll (to the nearest pixel), sprites' positions (a sprite is matched by its slot in the
/// table, if it's the same size and art and moved a little) and colours that fade. Anything else, such as new tiles or a
/// sprite's animation frame, is this frame's throughout: it changes at the game's own rate. Nothing is drawn if the
/// lines' other registers changed or a plane jumped, as on a cut.
fn between_frames(m: &mut Machine, s: &mut Sched, most: i32) {
    let (w, h) = s.fb_size;
    // (in the 240-line mode the frame isn't finished at line 224; Snatcher, NTSC, never uses it)
    if s.prev_size != Some((w, h)) || h != 224 {
        return;
    }
    let column_scroll = |l: &LineState| if l.reg[11] & 4 != 0 { 40 } else { 2 };
    let mut scrolled = false;
    let mut faded = false;
    for (p, c) in s.prev_lines[..h].iter().zip(&s.lines[..h]) {
        // the registers the picture depends on (not the auto-increment, the H-INT count or DMA's)
        const DRAWING: [(usize, u8); 13] = [(0, 0xFF), (1, 0xEF), (2, 0xFF), (3, 0xFF), (4, 0xFF), (5, 0xFF), (7, 0xFF), (11, 0xFF), (12, 0xFF), (13, 0xFF), (16, 0xFF), (17, 0xFF), (18, 0xFF)];
        if DRAWING.iter().any(|&(r, mask)| p.reg[r] & mask != c.reg[r] & mask) {
            return;
        }
        let n = column_scroll(c);
        for d in p.hscroll.iter().zip(&c.hscroll).chain(p.vsram[..n].iter().zip(&c.vsram[..n])).map(|(&a, &b)| scroll_step(a, b).abs()) {
            if d > MAX_STEP {
                return;
            }
            scrolled |= d > 0;
        }
        faded = faded || fading(&p.cram, &c.cram);
    }
    // sprites that moved: (offset of the entry in VRAM, y step, x step)
    let (sat, count) = sprite_table(&s.lines[0].reg);
    let word = |t: &[u8], i: usize| ((t[i] as u16) << 8) | t[i + 1] as u16;
    let mut moved: Vec<(usize, i32, i32)> = Vec::new();
    if s.prev_sat.0 == sat && s.prev_sat.1.len() == count * 8 {
        let cur = &m.vdp.vram[sat..sat + count * 8];
        let prev = &s.prev_sat.1;
        // only slots drawn in both frames: one off the list may hold anything
        let (was, is) = (linked_slots(prev), linked_slots(cur));
        for i in (0..count * 8).step_by(8) {
            if !was[i / 8] || !is[i / 8] {
                continue;
            }
            let (py, cy) = ((word(prev, i) & 0x3FF) as i32, (word(cur, i) & 0x3FF) as i32);
            let (px, cx) = ((word(prev, i + 6) & 0x1FF) as i32, (word(cur, i + 6) & 0x1FF) as i32);
            // same size and the same art (one whose art changed is animating, and its old place means nothing for
            // its new look); x = 0 is the masking sprite, never moved
            if word(prev, i + 2) & 0x0F00 != word(cur, i + 2) & 0x0F00 || word(prev, i + 4) != word(cur, i + 4) || px == 0 || cx == 0 || (py, px) == (cy, cx) {
                continue;
            }
            let (dy, dx) = (cy - py, cx - px);
            if dy.abs() <= MAX_SPRITE_STEP && dx.abs() <= MAX_SPRITE_STEP {
                moved.push((sat + i, dy, dx));
            }
        }
    }
    if !scrolled && !faded && moved.is_empty() {
        return;
    }
    let k = most;
    let v = &mut m.vdp;
    let keep = (v.reg, v.cram, v.vsram, v.hscroll_override, v.vram[sat..sat + count * 8].to_vec());
    for j in 1..k {
        // the sprites part of the way back
        let back = |d: i32| (d * (k - j) + k / 2).div_euclid(k);
        for &(at, dy, dx) in &moved {
            let y = (word(&keep.4, at - sat) as i32 - back(dy)) as u16;
            let x = (word(&keep.4, at - sat + 6) as i32 - back(dx)) as u16;
            let (oy, ox) = (word(&keep.4, at - sat), word(&keep.4, at - sat + 6));
            let (y, x) = ((oy & !0x3FF) | (y & 0x3FF), (ox & !0x1FF) | (x & 0x1FF));
            v.vram[at..at + 2].copy_from_slice(&y.to_be_bytes());
            v.vram[at + 6..at + 8].copy_from_slice(&x.to_be_bytes());
        }
        let t = j as f32 / k as f32;
        // lines mostly share a palette: work its blend out once
        let mut blend: Option<(&[u16; 64], &[u16; 64], Option<Box<[[u32; 64]; 3]>>)> = None;
        let mut out = vec![0u32; 320 * h];
        for y in 0..h {
            let (p, c) = (&s.prev_lines[y], &s.lines[y]);
            v.reg = c.reg;
            v.cram = c.cram;
            v.vsram = c.vsram;
            for i in 0..column_scroll(c) {
                v.vsram[i] = scroll_between(p.vsram[i], c.vsram[i], j, k);
            }
            v.hscroll_override = Some([scroll_between(p.hscroll[0], c.hscroll[0], j, k), scroll_between(p.hscroll[1], c.hscroll[1], j, k)]);
            v.palette_override = if p.cram == c.cram {
                None
            } else {
                match &blend {
                    Some((bp, bc, table)) if **bp == p.cram && **bc == c.cram => table.clone(),
                    _ => {
                        let table = blended_palette(&p.cram, &c.cram, t);
                        blend = Some((&p.cram, &c.cram, table.clone()));
                        table
                    }
                }
            };
            v.render_line(y, &mut out[y * 320..y * 320 + w]);
        }
        s.between.push(out);
    }
    v.palette_override = None;
    v.vram[sat..sat + count * 8].copy_from_slice(&keep.4);
    (v.reg, v.cram, v.vsram, v.hscroll_override) = (keep.0, keep.1, keep.2, keep.3);
}

fn end_frame(m: &mut Machine, s: &mut Sched) {
    s.host.inspect(m);
    let (w, h) = s.fb_size;
    s.host.between(&s.between);
    s.host.frame(&s.fb, w, h, 320);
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

fn advance_main(m: &mut Machine, cycles: u32) {
    let s = sched();
    // kept in master clocks: a line is 488 4/7 main-CPU cycles
    s.line_cyc += cycles * 7;
    while s.line_cyc >= LINE_MCLK as u32 {
        s.line_cyc -= LINE_MCLK as u32;
        s.machine = m;
        s.sub_acc += LINE_MCLK * SUB_CLOCK;
        s.sub_budget += (s.sub_acc / MASTER_CLOCK) as i64;
        s.sub_acc %= MASTER_CLOCK;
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
}

/// The main CPU takes an interrupt: level 6 goes through the BIOS's vector to the address at $FFFD08, level 4
/// to the address in the gate array register.
fn main_interrupt(m: &mut Machine, level: u8) {
    let pc = if level == 6 { m.main_read32(0xFFFD08) } else { 0xFF0000 | m.ga.hint_vec as u32 };
    let saved_next = m.main_ops_next;
    let saved_mask = m.main_int_mask;
    m.main_int_mask = level;
    m.main_ops_seen = m.main_ops;
    m.main_ops_next = m.main_ops + 16;
    let mut r = Regs::default();
    r.a[7] = 0xFFFD00;
    game::call_main(m, &mut r, pc);
    m.main_int_mask = saved_mask;
    let _ = saved_next;
    // back to a lower mask: whatever else is pending comes now
    m.main_ops_seen = m.main_ops;
    m.main_ops_next = m.main_ops;
}

fn main_hook(m: &mut Machine) {
    let s = sched();
    let done = m.main_ops - m.main_ops_seen;
    m.main_ops_seen = m.main_ops;
    m.main_ops_next = m.main_ops + 4;
    advance_main(m, (done * 8) as u32);
    let mask = m.main_int_mask;
    if s.hint_pending && m.vdp.hint_enabled() && mask < 4 {
        s.hint_pending = false;
        main_interrupt(m, 4);
    } else if s.vint_due && s.line_cyc >= s.vint_at * 7 {
        if m.vdp.vint_enabled() && mask < 6 {
            s.vint_due = false;
            m.vdp.vint_pending = false;
            main_interrupt(m, 6);
        } else if !m.vdp.vint_enabled() {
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
    m.sub_ops_seen = m.sub_ops;
    m.sub_ops_next = m.sub_ops + 8;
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
    m.sub_ops_seen = m.sub_ops;
    m.sub_ops_next = m.sub_ops;
}

fn sub_hook(m: &mut Machine) {
    let s = sched();
    let done = m.sub_ops - m.sub_ops_seen;
    m.sub_ops_seen = m.sub_ops;
    m.sub_ops_next = m.sub_ops + 4;
    sub_advance(m, (done * 8) as u32);
    let mask = m.sub_int_mask;
    if s.timer_due && mask < 3 {
        s.timer_due = false;
        sub_interrupt(m, 3);
    } else if m.ga.ifl2 && m.ga.sub_int_mask & 0x04 != 0 && mask < 2 {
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
    s.line_cyc = 0;
    s.vint_due = false;
    s.hint_pending = false;
    s.hint_count = 0;
    s.timer_acc = 0;
    s.timer_due = false;
    s.sub_budget = 0;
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
    m.main_ops_next = m.main_ops + 16;
    m.main_ops_seen = m.main_ops;
    m.sub_ops_next = m.sub_ops + 8;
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
    let s = Box::new(Sched {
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
        fb: vec![0; 320 * 240],
        line_buf: vec![0; 320],
        fb_size: (320, 224),
        lines: vec![BLANK_LINE; 240],
        prev_lines: vec![BLANK_LINE; 240],
        prev_size: None,
        prev_sat: (0, Vec::new()),
        between: Vec::new(),
        last_save,
        frame: 0,
    });
    unsafe { SCHED = Box::into_raw(s) };
    fiber::adopt_thread();
    let s = sched();
    s.machine = &mut m;
    s.sub_fiber = fiber::create(16 << 20, sub_fiber_main);
    s.main_fiber = fiber::create(16 << 20, main_fiber_main);
    fiber::switch(s.main_fiber);
    unreachable!();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_between_scroll_goes_a_pixel_at_a_time_the_short_way() {
        // 6 pixels in 6 steps, either way, and across the wrap
        for (a, b) in [(100u16, 106u16), (106, 100), (1021, 3), (3, 1021)] {
            let steps: Vec<u16> = (0..=6).map(|j| scroll_between(a, b, j, 6)).collect();
            assert_eq!((steps[0], steps[6]), (a, b));
            for p in steps.windows(2) {
                assert_eq!(scroll_step(p[0], p[1]).abs(), 1, "{a} to {b}: {steps:?}");
            }
        }
        // fewer steps than pixels: evenly spread, still ending on the frame's own position
        let steps: Vec<u16> = (0..=4).map(|j| scroll_between(0, 16, j, 4)).collect();
        assert_eq!(steps, [0, 4, 8, 12, 16]);
    }

    /// CRAM's 0000BBB0GGG0RRR0 from levels 0-7
    fn rgb(r: u16, g: u16, b: u16) -> u16 {
        (b << 9) | (g << 5) | (r << 1)
    }

    #[test]
    fn a_fade_blends_and_a_blink_stays_crisp() {
        let lit: [u16; 64] = std::array::from_fn(|i| rgb(i as u16 % 8, 7 - i as u16 % 8, 4));
        let dim = lit.map(|c| rgb(((c >> 1) & 7).saturating_sub(1), ((c >> 5) & 7).saturating_sub(1), ((c >> 9) & 7) - 1));
        assert!(fading(&lit, &dim) && fading(&dim, &lit));
        let half = blended_palette(&lit, &dim, 0.5).unwrap();
        let (a, b, m) = (crate::hw::vdp_render::cram_rgb(lit[9], 0), crate::hw::vdp_render::cram_rgb(dim[9], 0), half[0][9]);
        for sh in [16, 8, 0] {
            let (a, b, m) = ((a >> sh) & 0xFF, (b >> sh) & 0xFF, (m >> sh) & 0xFF);
            assert!(m.min(a.max(b)) == m && m >= a.min(b) && m != a && m != b, "channel {sh}: {a} {m} {b}");
        }
        // a few colours flicking: a sign blinking
        let mut blink = lit;
        blink[3] = rgb(0, 0, 0);
        blink[4] = rgb(0, 0, 0);
        assert!(!fading(&lit, &blink));
        assert!(blended_palette(&lit, &blink, 0.5).is_none());
        // half of it lighter, half darker: colours cycling
        let grey = [rgb(4, 4, 4); 64];
        let mut cycle = grey;
        for (i, c) in cycle.iter_mut().take(16).enumerate() {
            *c = if i % 2 == 0 { rgb(5, 5, 5) } else { rgb(3, 3, 3) };
        }
        assert!(!fading(&grey, &cycle));
        // a whole new palette, not a fade
        assert!(!fading(&lit, &lit.map(|c| c ^ 0x0EEE)));
    }
}
