//! Native model of the Sega CD hardware used by Snatcher.
//!
//! Two address spaces (Main 68000 / Sub 68000) share RAM through the gate array.
//! The game code (translated Rust or, in tests, the original 68k binaries) accesses everything
//! through `Machine::{main,sub}_{read,write}{8,16,32}`.

pub mod audio;
pub mod brm;
pub mod cd;
pub mod fiber;
pub mod pcm;
pub mod psg;
pub mod vdp;
pub mod vdp_render;
pub mod ym2612;

use crate::disc::Disc;
use cd::{BiosRegs, Cd, DriveMode};
use vdp::{DmaSource, Vdp};

pub const MAIN_RAM_SIZE: usize = 0x10000;
pub const PRG_RAM_SIZE: usize = 0x80000;
pub const WORD_RAM_SIZE: usize = 0x40000;

/// The console's master clock (NTSC), and a video line in its cycles: 262 lines make 59.92 frames per second.
pub const MASTER_CLOCK: u64 = 53_693_175;
pub const LINE_MCLK: u64 = 3420;
/// The main CPU runs at the master clock / 7, the sub CPU at 12.5 MHz from its own crystal.
pub const SUB_CLOCK: u64 = 12_500_000;

/// One step of the game's text printer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextEvent {
    /// the printer started on the text at this address
    Start(u32),
    /// the text area was cleared
    Clear,
    Glyph { code: u8, x: u8, y: u8, colour: u8 },
}

/// Which CPU currently owns the 2M-mode Word RAM.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WordOwner {
    Main,
    Sub,
}

#[derive(Clone)]
pub struct GateArray {
    /// $A12000 high byte bit7 / sub $FF8000: main-side level-2 enable (IEN2)
    pub ien2: bool,
    /// IFL2 pending flag towards sub CPU level 2 interrupt
    pub ifl2: bool,
    /// sub CPU bus request / reset bits (A12001)
    pub sres: bool,
    pub sbrq: bool,
    pub write_protect: u8,
    pub prg_bank: u8,
    pub mode_1m: bool,
    pub owner: WordOwner,
    /// pending DMNA request (main asked for the Word RAM)
    pub cdc_mode: u8,
    pub hint_vec: u16,
    pub stopwatch: u16,
    /// $A1200E (main -> sub) and $A1200F (sub -> main) flags
    pub flag_main: u8,
    pub flag_sub: u8,
    pub cmd: [u8; 16],  // $A12010..1F written by main, read by sub at $FF8010
    pub stat: [u8; 16], // $A12020..2F written by sub, read by main
    pub sub_int_mask: u8, // $FF8033
    pub timer: u8,        // $FF8031
    pub leds: u8,
}

impl GateArray {
    fn new() -> Self {
        GateArray {
            ien2: false,
            ifl2: false,
            sres: false,
            sbrq: false,
            write_protect: 0,
            prg_bank: 0,
            mode_1m: false,
            owner: WordOwner::Main,
            cdc_mode: 0,
            hint_vec: 0,
            stopwatch: 0,
            flag_main: 0,
            flag_sub: 0,
            cmd: [0; 16],
            stat: [0; 16],
            sub_int_mask: 0,
            timer: 0,
            leds: 0,
        }
    }
}

/// What a translated routine's time is charged at, in sixteenths of a cycle: per bus access, and once per call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    pub access: u32,
    pub call: u32,
}

/// Before a routine's own cost is known: 8 cycles per bus access.
pub const DEFAULT_COST: Cost = Cost { access: 128, call: 0 };

#[derive(Clone)]
pub struct Machine {
    pub main_ram: Vec<u8>,
    pub prg_ram: Vec<u8>,
    pub word_ram: Vec<u8>,
    pub bram: Vec<u8>,
    /// Z80 RAM: the Z80 is held in reset, the main CPU uses this as patch storage
    pub z80_ram: Vec<u8>,
    pub brm: brm::BrmStore,
    pub pcm: pcm::Pcm,
    pub ym: ym2612::Ym2612,
    pub psg: psg::Psg,
    pub audio: audio::Audio,
    pub vdp: Vdp,
    pub ga: GateArray,
    pub cd: Cd,
    pub disc: Option<std::sync::Arc<Disc>>,
    /// pad state, bit set = pressed: UP DOWN LEFT RIGHT B C A START (+ X Y Z MODE)
    pub pad: [u16; 2],
    pub io_ctrl: [u8; 3],
    pub io_data: [u8; 3],
    pub z80_busreq: bool,
    /// time used by translated main-CPU code, in sixteenths of a cycle: each bus access costs `main_cost`, each
    /// call of a routine its `Cost::call` (see `game::cycles`)
    pub main_ops: u64,
    pub main_ops_seen: u64,
    /// when `main_ops` reaches this, `time_hook` runs (other CPU, line events, interrupts)
    pub main_ops_next: u64,
    pub time_hook: Option<fn(&mut Machine)>,
    /// interrupt mask of translated main-CPU code (the SR's I2-I0)
    pub main_int_mask: u8,
    /// lets translated code call a routine that is still original 68k (dev builds only)
    pub call_orig: Option<fn(&mut Machine, &mut crate::cpu::Regs, u32)>,
    /// `jmp $28C`: the game leaves for the BIOS. The port restarts the game instead of showing a console menu.
    pub bios_reset: Option<fn(&mut Machine)>,
    /// what a bus access costs now, in sixteenths of a cycle: the running routine's own measure
    pub main_cost: u32,
    /// bus accesses by translated code, counted for the tool that measures routines' costs
    pub main_accesses: u64,
    pub sub_accesses: u64,
    /// the same for the sub CPU
    pub sub_ops: u64,
    pub sub_ops_seen: u64,
    pub sub_ops_next: u64,
    pub sub_time_hook: Option<fn(&mut Machine)>,
    pub sub_int_mask: u8,
    pub sub_cost: u32,
    /// a translated routine starts (true) or ends (false): for the tool that measures their costs (dev builds only)
    pub routine_hook: Option<fn(&mut Machine, bool, &'static str, bool)>,
    pub sub_call_orig: Option<fn(&mut Machine, &mut crate::cpu::Regs, u32)>,
    /// the sub CPU is inside BIOS `$5F10`, waiting for the next level 2 interrupt
    pub sub_waiting: bool,
    /// what the game's text printer does, when someone wants it (the dialogue log). Recording makes no bus accesses,
    /// so it can't change the game's timing.
    pub text_capture: bool,
    pub text_events: Vec<TextEvent>,
    /// Options for the port, all off in comparison runs. 1 = fast text, 2 = slow.
    pub text_speed: u8,
    /// save by itself at the command menus where the player could
    pub auto_save: bool,
    /// the slot it's to use: 1 to 4, or 0 for the last one free
    pub auto_save_slot: u8,
    /// the game's play clock, in seconds, at the last auto-save or the first menu since switching on
    pub auto_save_clock: Option<u32>,
    /// the host wants an auto-save now, whenever the last one was (the app is going to the background): taken back
    /// when it's done, so it stays set where the game can't be saved
    pub save_now: bool,
    /// turn the pages of dialogue without a press: 0 = off, 1 = slow, 2 = normal, 3 = fast
    pub auto_advance: u8,
    /// the port's hints: HINT in Metal Gear's menu, THINK in a menu where he isn't (see `game::sub_d::hint_item`)
    pub hint_menus: bool,
    /// the port's LOAD in Metal Gear's menu, while there's a save to load
    pub load_menu: bool,
    /// the items added to the menu on screen: each one's number as `$79F4` takes it, and what it's for (`HINT_*`)
    pub hint_item: Vec<(u8, u8)>,
    /// one of them was chosen (`HINT_*`): for the host to see to
    pub hint_request: Option<u8>,
    /// glyphs printed since the text area was last cleared, frames this page has been waiting, and of those the
    /// frames since a sample last played: what auto-advance goes by. Plain fields: no bus accesses, no game timing.
    pub auto_glyphs: u32,
    pub auto_waited: u32,
    pub auto_silent: u32,
    /// go straight into the game from the title, past the options screen
    pub skip_options: bool,
    /// a light gun in port 2, worked by the mouse
    pub gun: Option<LightGun>,
    pub log_mmio: bool,
    pub mmio_log: Vec<String>,
    pub unhandled: Vec<String>,
}

struct MainDma<'a> {
    main_ram: &'a [u8],
    word_ram: &'a [u8],
    word_off: Option<usize>, // main-visible word RAM base (2M mode, owner main)
}
impl DmaSource for MainDma<'_> {
    fn dma_read16(&mut self, addr: u32) -> u16 {
        let a = addr & 0xFFFFFF;
        if a >= 0xFF0000 {
            let o = (a & 0xFFFF) as usize;
            return u16::from_be_bytes([self.main_ram[o], self.main_ram[(o + 1) & 0xFFFF]]);
        }
        if (0x200000..0x240000).contains(&a) {
            if let Some(b) = self.word_off {
                let o = b + (a as usize - 0x200000);
                return u16::from_be_bytes([self.word_ram[o], self.word_ram[o + 1]]);
            }
        }
        0
    }
}

/// A Justifier as the game sees it, except that where it is comes from the mouse rather than from timing the beam: see
/// `port2_position_body`. Buttons are active low on the lower lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LightGun {
    /// where it's pointing on a 256 x 224 picture
    pub x: u8,
    pub y: u8,
    pub trigger: bool,
    /// the button on its side: draws the blaster
    pub second: bool,
}

impl LightGun {
    /// What port 2's data lines read. `pad_identify` tells a device by its lines with TH driven high and low, and this is
    /// the pattern it calls type 1.
    fn read(&self, ctrl: u8, data: u8) -> u8 {
        let lines = if ctrl & 0x40 != 0 {
            if data & 0x40 != 0 { 0x40 } else { 0x01 }
        } else {
            0x7C | (!self.trigger as u8) | (!self.second as u8) << 1
        };
        (data & ctrl & 0x80) | lines
    }

    /// What the level 2 handler at $FF148A would have stored at $FFE054, as (high byte, low byte): the V counter and
    /// half the H counter. The sub CPU sees half the H doubled again, less the saved calibration, which the front end holds
    /// at nothing. Its grid's rows are 40 lines apart starting at 48 where the pad's cursor shows them starting at 52.
    pub fn counters(&self) -> (u8, u8) {
        (self.y.saturating_sub(4), self.x / 2)
    }
}

impl Machine {
    pub fn new(disc: Option<Disc>) -> Machine {
        Machine {
            main_ram: vec![0; MAIN_RAM_SIZE],
            prg_ram: vec![0; PRG_RAM_SIZE],
            word_ram: vec![0; WORD_RAM_SIZE],
            bram: vec![0; 0x2000],
            z80_ram: vec![0; 0x2000],
            brm: Default::default(),
            pcm: pcm::Pcm::new(),
            ym: ym2612::Ym2612::new(),
            psg: psg::Psg::new(),
            audio: Default::default(),
            vdp: Vdp::new(),
            ga: GateArray::new(),
            cd: Cd::new(),
            disc: disc.map(std::sync::Arc::new),
            pad: [0; 2],
            io_ctrl: [0; 3],
            io_data: [0; 3],
            z80_busreq: false,
            main_ops: 0,
            main_ops_seen: 0,
            main_ops_next: u64::MAX,
            main_cost: DEFAULT_COST.access,
            main_accesses: 0,
            sub_accesses: 0,
            sub_cost: DEFAULT_COST.access,
            routine_hook: None,
            time_hook: None,
            main_int_mask: 7,
            call_orig: None,
            bios_reset: None,
            sub_ops: 0,
            sub_ops_seen: 0,
            sub_ops_next: u64::MAX,
            sub_time_hook: None,
            sub_int_mask: 0,
            sub_call_orig: None,
            sub_waiting: false,
            text_capture: false,
            text_events: Vec::new(),
            text_speed: 0,
            auto_save: false,
            auto_save_slot: 0,
            auto_save_clock: None,
            save_now: false,
            auto_advance: 0,
            hint_menus: false,
            load_menu: false,
            hint_item: Vec::new(),
            hint_request: None,
            auto_glyphs: 0,
            auto_waited: 0,
            auto_silent: 0,
            skip_options: false,
            gun: None,
            log_mmio: false,
            mmio_log: Vec::new(),
            unhandled: Vec::new(),
        }
    }

    /// Back to the state of a console just switched on: only the disc, the backup RAM and the hooks stay.
    pub fn power_on(&mut self) {
        let mut n = Machine::new(None);
        n.disc = self.disc.take();
        n.brm = std::mem::take(&mut self.brm);
        n.audio = std::mem::take(&mut self.audio);
        n.pcm.capture = self.pcm.capture;
        n.time_hook = self.time_hook;
        n.sub_time_hook = self.sub_time_hook;
        n.call_orig = self.call_orig;
        n.sub_call_orig = self.sub_call_orig;
        n.bios_reset = self.bios_reset;
        n.cd.load_speed = self.cd.load_speed;
        n.text_capture = self.text_capture;
        n.text_speed = self.text_speed;
        n.auto_save = self.auto_save;
        n.auto_save_slot = self.auto_save_slot;
        // a reset isn't the save it's waiting for
        n.save_now = self.save_now;
        n.auto_advance = self.auto_advance;
        n.hint_menus = self.hint_menus;
        n.load_menu = self.load_menu;
        n.skip_options = self.skip_options;
        n.gun = self.gun;
        *self = n;
    }

    // ---------------------------------------------------------------- main bus
    fn main_word_ram_visible(&self, a: u32) -> Option<usize> {
        if self.ga.mode_1m {
            // 1M mode: $200000-$21FFFF = main's 128 KiB bank
            if (0x200000..0x220000).contains(&a) {
                let bank = if self.ga.owner == WordOwner::Main { 0 } else { 1 };
                return Some(bank * 0x20000 + (a as usize - 0x200000));
            }
            None
        } else if (0x200000..0x240000).contains(&a) && self.ga.owner == WordOwner::Main {
            Some(a as usize - 0x200000)
        } else {
            None
        }
    }

    pub fn main_peek16(&self, a: u32) -> u16 {
        let a = a & 0xFFFFFF;
        if a >= 0xFF0000 {
            let o = (a & 0xFFFF) as usize;
            return u16::from_be_bytes([self.main_ram[o], self.main_ram[(o + 1) & 0xFFFF]]);
        }
        if let Some(o) = self.main_word_ram_visible(a) {
            return u16::from_be_bytes([self.word_ram[o], self.word_ram[o + 1]]);
        }
        0
    }

    pub fn main_read8(&mut self, a: u32) -> u8 {
        self.main_ops += self.main_cost as u64;
        self.main_accesses += 1;
        if self.main_ops >= self.main_ops_next {
            if let Some(h) = self.time_hook {
                h(self);
            }
        }
        let a = a & 0xFFFFFF;
        match a {
            0xFF0000..=0xFFFFFF => self.main_ram[(a & 0xFFFF) as usize],
            0x200000..=0x23FFFF => match self.main_word_ram_visible(a) {
                Some(o) => self.word_ram[o],
                None => 0,
            },
            0xA00000..=0xA01FFF => self.z80_ram[(a & 0x1FFF) as usize],
            0xA04000..=0xA04003 => self.ym.read_status(),
            0xA10000..=0xA1001F => self.io_read8(a),
            0xA11100 => 0, // Z80 bus always granted
            0xA11101 => 0,
            0xA12000..=0xA1203F => self.main_ga_read8(a),
            0xC00004 | 0xC00005 | 0xC00006 | 0xC00007 => {
                let s = self.vdp.read_status();
                if a & 1 == 0 {
                    (s >> 8) as u8
                } else {
                    s as u8
                }
            }
            0xC00000..=0xC00003 => {
                let w = self.vdp.read_data();
                if a & 1 == 0 {
                    (w >> 8) as u8
                } else {
                    w as u8
                }
            }
            0xC00008..=0xC0000F => 0, // H/V counter (not modelled yet)
            _ => 0,
        }
    }

    pub fn main_read16(&mut self, a: u32) -> u16 {
        self.main_ops += self.main_cost as u64;
        self.main_accesses += 1;
        if self.main_ops >= self.main_ops_next {
            if let Some(h) = self.time_hook {
                h(self);
            }
        }
        let a = a & 0xFFFFFF;
        match a {
            0xC00004 | 0xC00006 => self.vdp.read_status(),
            0xC00000 | 0xC00002 => self.vdp.read_data(),
            0xA12000..=0xA1203F | 0xA10000..=0xA1001F => ((self.main_read8(a) as u16) << 8) | self.main_read8(a + 1) as u16,
            _ => {
                if (0xFF0000..=0xFFFFFF).contains(&a) || (0x200000..=0x23FFFF).contains(&a) {
                    self.main_peek16(a)
                } else {
                    ((self.main_read8(a) as u16) << 8) | self.main_read8(a + 1) as u16
                }
            }
        }
    }

    pub fn main_read32(&mut self, a: u32) -> u32 {
        ((self.main_read16(a) as u32) << 16) | self.main_read16(a.wrapping_add(2)) as u32
    }

    pub fn main_write8(&mut self, a: u32, v: u8) {
        self.main_ops += self.main_cost as u64;
        self.main_accesses += 1;
        if self.main_ops >= self.main_ops_next {
            if let Some(h) = self.time_hook {
                h(self);
            }
        }
        let a = a & 0xFFFFFF;
        match a {
            0xFF0000..=0xFFFFFF => self.main_ram[(a & 0xFFFF) as usize] = v,
            0x200000..=0x23FFFF => {
                if let Some(o) = self.main_word_ram_visible(a) {
                    self.word_ram[o] = v;
                }
            }
            0xA00000..=0xA01FFF => self.z80_ram[(a & 0x1FFF) as usize] = v,
            0xA04000..=0xA04003 => self.ym.write((a & 3) as u8, v),
            0xA10000..=0xA1001F => self.io_write8(a, v),
            0xA11100 => self.z80_busreq = v & 1 != 0,
            0xA11200 | 0xA11201 => {}
            0xA12000..=0xA1203F => self.main_ga_write8(a, v),
            0xC00000..=0xC00003 => {
                // byte writes to the data port duplicate the byte into both halves
                self.vdp.write_data(((v as u16) << 8) | v as u16)
            }
            0xC00004..=0xC00007 => {
                self.vdp_write_control(((v as u16) << 8) | v as u16);
            }
            0xC00011 | 0xC00013 | 0xC00015 | 0xC00017 => self.psg.write(v),
            _ => {
                if self.log_mmio {
                    self.mmio_log.push(format!("main W8 {:06x} = {:02x}", a, v));
                }
            }
        }
    }

    pub fn main_write16(&mut self, a: u32, v: u16) {
        self.main_ops += self.main_cost as u64;
        self.main_accesses += 1;
        if self.main_ops >= self.main_ops_next {
            if let Some(h) = self.time_hook {
                h(self);
            }
        }
        let a = a & 0xFFFFFF;
        match a {
            0xC00000 | 0xC00002 => self.vdp.write_data(v),
            0xC00004 | 0xC00006 => self.vdp_write_control(v),
            0xFF0000..=0xFFFFFF => {
                let o = (a & 0xFFFF) as usize;
                self.main_ram[o] = (v >> 8) as u8;
                self.main_ram[(o + 1) & 0xFFFF] = v as u8;
            }
            _ => {
                self.main_write8(a, (v >> 8) as u8);
                self.main_write8(a + 1, v as u8);
            }
        }
    }

    pub fn main_write32(&mut self, a: u32, v: u32) {
        self.main_write16(a, (v >> 16) as u16);
        self.main_write16(a.wrapping_add(2), v as u16);
    }

    /// `andi.w #$F8FF,sr` and the like: a pending interrupt must come before the next instruction, not at the next
    /// periodic check. Game code writes what the handlers read right after lowering the mask.
    pub fn set_main_mask(&mut self, mask: u8) {
        self.main_int_mask = mask;
        self.main_ops_next = self.main_ops_next.min(self.main_ops);
    }
    pub fn set_sub_mask(&mut self, mask: u8) {
        self.sub_int_mask = mask;
        self.sub_ops_next = self.sub_ops_next.min(self.sub_ops);
    }

    /// A translated main-CPU routine starts: its call is charged, and its accesses cost what it measured. Gives back
    /// the caller's cost, for `main_leave`.
    #[inline]
    pub fn main_enter(&mut self, name: &'static str, c: Cost) -> u32 {
        if let Some(h) = self.routine_hook {
            h(self, true, name, true);
        }
        self.main_ops += c.call as u64;
        std::mem::replace(&mut self.main_cost, c.access)
    }
    #[inline]
    pub fn main_leave(&mut self, name: &'static str, caller: u32) {
        if let Some(h) = self.routine_hook {
            h(self, true, name, false);
        }
        self.main_cost = caller;
    }
    #[inline]
    pub fn sub_enter(&mut self, name: &'static str, c: Cost) -> u32 {
        if let Some(h) = self.routine_hook {
            h(self, false, name, true);
        }
        self.sub_ops += c.call as u64;
        std::mem::replace(&mut self.sub_cost, c.access)
    }
    #[inline]
    pub fn sub_leave(&mut self, name: &'static str, caller: u32) {
        if let Some(h) = self.routine_hook {
            h(self, false, name, false);
        }
        self.sub_cost = caller;
    }

    /// The main CPU doing nothing: time passes and the hook runs.
    pub fn main_idle(&mut self, cycles: u32) {
        self.main_ops += cycles as u64 * 16;
        if self.main_ops >= self.main_ops_next {
            if let Some(h) = self.time_hook {
                h(self);
            }
        }
    }

    /// A register-only delay loop on the main CPU: time passes without bus accesses.
    pub fn main_delay(&mut self, cycles: u32) {
        self.main_ops += cycles as u64 * 16;
    }

    fn vdp_write_control(&mut self, w: u16) {
        // DMA from the 68k bus needs to read the machine while the VDP is borrowed mutably.
        let word_off = if !self.ga.mode_1m && self.ga.owner == WordOwner::Main { Some(0) } else { None };
        let mut src = MainDma { main_ram: &self.main_ram, word_ram: &self.word_ram, word_off };
        self.vdp.write_control(w, &mut src);
    }

    // ---------------------------------------------------------------- I/O ports
    fn io_read8(&mut self, a: u32) -> u8 {
        match a & 0x1F {
            0x01 => 0xA0, // version: overseas NTSC, no expansion... bit5 set = Sega CD attached
            0x03 | 0x05 | 0x07 => {
                let port = ((a & 0x1F) as usize - 3) / 2;
                self.pad_read(port)
            }
            0x09 => self.io_ctrl[0],
            0x0B => self.io_ctrl[1],
            0x0D => self.io_ctrl[2],
            _ => 0,
        }
    }

    fn io_write8(&mut self, a: u32, v: u8) {
        match a & 0x1F {
            0x03 => self.io_data[0] = v,
            0x05 => self.io_data[1] = v,
            0x07 => self.io_data[2] = v,
            0x09 => self.io_ctrl[0] = v,
            0x0B => self.io_ctrl[1] = v,
            0x0D => self.io_ctrl[2] = v,
            _ => {}
        }
    }

    /// 3-button pad read: TH high -> 1 C B R L D U ; TH low -> 0 S A 0 0 D U (buttons are active low).
    fn pad_read(&self, port: usize) -> u8 {
        if port > 1 {
            return 0x7F;
        }
        if port == 1 {
            if let Some(g) = &self.gun {
                return g.read(self.io_ctrl[1], self.io_data[1]);
            }
        }
        let th = self.io_data[port] & 0x40 != 0;
        let p = self.pad[port];
        // pad bit layout: 0 UP 1 DOWN 2 LEFT 3 RIGHT 4 B 5 C 6 A 7 START
        let bit = |n: u16| ((p >> n) & 1) as u8;
        let v = if th {
            0x40 | (!bit(5) & 1) << 5 | (!bit(4) & 1) << 4 | (!bit(3) & 1) << 3 | (!bit(2) & 1) << 2 | (!bit(1) & 1) << 1 | (!bit(0) & 1)
        } else {
            (!bit(7) & 1) << 5 | (!bit(6) & 1) << 4 | (!bit(1) & 1) << 1 | (!bit(0) & 1)
        };
        (self.io_data[port] & 0x80) | v
    }

    // ------------------------------------------------------------- gate array (main side)
    fn main_ga_read8(&mut self, a: u32) -> u8 {
        let r = (a & 0x3F) as usize;
        match r {
            0x00 => ((self.ga.ien2 as u8) << 7) | (self.ga.ifl2 as u8),
            0x01 => ((self.ga.sres as u8) << 1) | self.ga.sbrq as u8,
            0x02 => self.ga.write_protect,
            0x03 => self.mem_mode_byte(),
            0x04 => self.ga.cdc_mode,
            0x06 => (self.ga.hint_vec >> 8) as u8,
            0x07 => self.ga.hint_vec as u8,
            0x0C => (self.ga.stopwatch >> 8) as u8,
            0x0D => self.ga.stopwatch as u8,
            0x0E => self.ga.flag_main,
            0x0F => self.ga.flag_sub,
            0x10..=0x1F => self.ga.cmd[r - 0x10],
            0x20..=0x2F => self.ga.stat[r - 0x20],
            _ => 0,
        }
    }

    fn mem_mode_byte(&self) -> u8 {
        let mut v = (self.ga.prg_bank & 3) << 6;
        if self.ga.mode_1m {
            v |= 4;
            // bit0 = RET/bank, bit1 = DMNA (1M: always 0)
            v |= (self.ga.owner == WordOwner::Main) as u8;
        } else {
            match self.ga.owner {
                WordOwner::Main => v |= 1,
                WordOwner::Sub => v |= 2,
            }
        }
        v
    }

    fn main_ga_write8(&mut self, a: u32, v: u8) {
        let r = (a & 0x3F) as usize;
        if self.log_mmio {
            self.mmio_log.push(format!("main GA W8 {:06x} = {:02x}", a, v));
        }
        match r {
            0x00 => {
                self.ga.ien2 = v & 0x80 != 0;
                if v & 1 != 0 {
                    self.ga.ifl2 = true;
                }
            }
            0x01 => {
                self.ga.sres = v & 2 != 0;
                self.ga.sbrq = v & 1 != 0;
            }
            0x02 => self.ga.write_protect = v,
            0x03 => {
                self.ga.prg_bank = v >> 6;
                if v & 4 != 0 {
                    self.ga.mode_1m = true;
                } else {
                    self.ga.mode_1m = false;
                }
                if !self.ga.mode_1m && v & 2 != 0 {
                    // DMNA: hand the Word RAM over to the sub CPU
                    self.ga.owner = WordOwner::Sub;
                }
                if self.ga.mode_1m {
                    // bit0 selects which bank main sees
                    self.ga.owner = if v & 1 != 0 { WordOwner::Main } else { WordOwner::Sub };
                }
            }
            0x04 => self.ga.cdc_mode = v & 7,
            0x06 => self.ga.hint_vec = (self.ga.hint_vec & 0x00FF) | ((v as u16) << 8),
            0x07 => self.ga.hint_vec = (self.ga.hint_vec & 0xFF00) | v as u16,
            0x0E => self.ga.flag_main = v,
            0x10..=0x1F => self.ga.cmd[r - 0x10] = v,
            _ => {}
        }
    }

    // -------------------------------------------------------------------- sub bus
    fn sub_word_ram_visible(&self, a: u32) -> Option<usize> {
        if self.ga.mode_1m {
            if (0x0C0000..0x0E0000).contains(&a) {
                let bank = if self.ga.owner == WordOwner::Main { 1 } else { 0 };
                return Some(bank * 0x20000 + (a as usize - 0x0C0000));
            }
            None
        } else if (0x080000..0x0C0000).contains(&a) && self.ga.owner == WordOwner::Sub {
            Some(a as usize - 0x080000)
        } else {
            None
        }
    }

    #[inline]
    fn sub_tick(&mut self) {
        self.sub_ops += self.sub_cost as u64;
        self.sub_accesses += 1;
        if self.sub_ops >= self.sub_ops_next {
            if let Some(h) = self.sub_time_hook {
                h(self);
            }
        }
    }

    /// A register-only delay loop on the sub CPU: time passes without bus accesses.
    pub fn sub_delay(&mut self, cycles: u32) {
        self.sub_ops += cycles as u64 * 16;
        if self.sub_ops >= self.sub_ops_next {
            if let Some(h) = self.sub_time_hook {
                h(self);
            }
        }
    }

    pub fn sub_read8(&mut self, a: u32) -> u8 {
        self.sub_tick();
        self.sub_r8(a)
    }

    fn sub_r8(&mut self, a: u32) -> u8 {
        let a = a & 0xFFFFFF;
        match a {
            0x000000..=0x07FFFF => self.prg_ram[a as usize],
            0x080000..=0x0DFFFF => match self.sub_word_ram_visible(a) {
                Some(o) => self.word_ram[o],
                None => 0,
            },
            0xFE0000..=0xFE3FFF => {
                if a & 1 != 0 {
                    self.bram[((a - 0xFE0000) >> 1) as usize]
                } else {
                    0xFF
                }
            }
            0xFF0000..=0xFF7FFF => self.pcm_read8(a),
            0xFF8000..=0xFF81FF => self.sub_ga_read8(a),
            _ => 0,
        }
    }

    pub fn sub_read16(&mut self, a: u32) -> u16 {
        self.sub_tick();
        let a = a & 0xFFFFFF;
        if a < 0x80000 {
            let o = a as usize;
            return u16::from_be_bytes([self.prg_ram[o], self.prg_ram[o + 1]]);
        }
        if a == 0xFF8008 {
            return self.cdc_host_read16();
        }
        ((self.sub_r8(a) as u16) << 8) | self.sub_r8(a + 1) as u16
    }

    pub fn sub_read32(&mut self, a: u32) -> u32 {
        ((self.sub_read16(a) as u32) << 16) | self.sub_read16(a.wrapping_add(2)) as u32
    }

    pub fn sub_write8(&mut self, a: u32, v: u8) {
        self.sub_tick();
        self.sub_w8(a, v);
    }

    fn sub_w8(&mut self, a: u32, v: u8) {
        let a = a & 0xFFFFFF;
        match a {
            0x000000..=0x07FFFF => {
                // write protect: area below wp*0x200 is read-only
                if a >= (self.ga.write_protect as u32) * 0x200 {
                    self.prg_ram[a as usize] = v
                }
            }
            0x080000..=0x0DFFFF => {
                if let Some(o) = self.sub_word_ram_visible(a) {
                    self.word_ram[o] = v;
                }
            }
            0xFE0000..=0xFE3FFF => {
                if a & 1 != 0 {
                    self.bram[((a - 0xFE0000) >> 1) as usize] = v;
                }
            }
            0xFF0000..=0xFF7FFF => self.pcm_write8(a, v),
            0xFF8000..=0xFF81FF => self.sub_ga_write8(a, v),
            _ => {}
        }
    }

    pub fn sub_write16(&mut self, a: u32, v: u16) {
        self.sub_tick();
        self.sub_w8(a, (v >> 8) as u8);
        self.sub_w8(a + 1, v as u8);
    }

    pub fn sub_write32(&mut self, a: u32, v: u32) {
        self.sub_write16(a, (v >> 16) as u16);
        self.sub_write16(a.wrapping_add(2), v as u16);
    }

    fn sub_ga_read8(&mut self, a: u32) -> u8 {
        let r = (a & 0x3F) as usize;
        match r {
            0x00 => 0,
            0x01 => 1,
            0x02 => self.ga.write_protect,
            0x03 => self.mem_mode_byte(),
            0x04 => self.ga.cdc_mode | self.cdc_status_bits(),
            0x0C => (self.ga.stopwatch >> 8) as u8,
            0x0D => self.ga.stopwatch as u8,
            0x0E => self.ga.flag_main,
            0x0F => self.ga.flag_sub,
            0x10..=0x1F => self.ga.cmd[r - 0x10],
            0x20..=0x2F => self.ga.stat[r - 0x20],
            0x31 => self.ga.timer,
            0x33 => self.ga.sub_int_mask,
            _ => 0,
        }
    }

    fn sub_ga_write8(&mut self, a: u32, v: u8) {
        let r = (a & 0x3F) as usize;
        if self.log_mmio {
            self.mmio_log.push(format!("sub GA W8 {:06x} = {:02x}", a, v));
        }
        match r {
            0x00 => self.ga.leds = v,
            0x03 => {
                // sub side: RET (bit0) hands the Word RAM back to main in 2M mode
                if !self.ga.mode_1m && v & 1 != 0 {
                    self.ga.owner = WordOwner::Main;
                }
                if self.ga.mode_1m {
                    // bit1 DMNA doesn't apply; bit0 bank swap by sub: toggles ownership
                    self.ga.owner = if v & 1 != 0 { WordOwner::Sub } else { WordOwner::Main };
                }
            }
            0x04 => {
                self.ga.cdc_mode = v & 7;
                self.cdc_set_dest(v & 7);
            }
            0x0A => self.cd.dma_addr = (self.cd.dma_addr & 0x00FF) | ((v as u16) << 8),
            0x0B => self.cd.dma_addr = (self.cd.dma_addr & 0xFF00) | v as u16,
            0x0C => self.ga.stopwatch = 0,
            0x0F => self.ga.flag_sub = v,
            0x20..=0x2F => self.ga.stat[r - 0x20] = v,
            0x31 => self.ga.timer = v,
            0x33 => self.ga.sub_int_mask = v,
            _ => {}
        }
    }

    // --------------------------------------------------------------- PCM (RF5C164)
    fn pcm_read8(&mut self, a: u32) -> u8 {
        self.pcm.read8(a & 0x7FFF)
    }
    fn pcm_write8(&mut self, a: u32, v: u8) {
        self.pcm.write8(a & 0x7FFF, v)
    }

    // ------------------------------------------------------------------ CDC hooks
    fn cdc_status_bits(&self) -> u8 {
        self.cd.reg8004() & 0xC0
    }
    fn cdc_host_read16(&mut self) -> u16 {
        self.cd.host_read16()
    }
    fn cdc_set_dest(&mut self, dd: u8) {
        self.cd.write_reg8004(dd);
    }

    /// Sector payload (2048 bytes) of the data track.
    fn sector(&self, lba: u32) -> Vec<u8> {
        match &self.disc {
            Some(d) => d.read_data_sector(lba).map(|s| s.to_vec()).unwrap_or_else(|| vec![0; 2048]),
            None => vec![0; 2048],
        }
    }

    /// High-level `_CDBIOS` ($5F22) service. D0.w = function number.
    pub fn bios_cdbios(&mut self, r: &mut BiosRegs) {
        let id = r.d0 as u16;
        r.carry = false;
        match id {
            0x20 => {
                // ROMREADN: A0 -> { start sector (long), sector count (long) }
                let start = self.sub_read32(r.a0);
                let count = self.sub_read32(r.a0 + 4);
                self.cd.start_read(start, count);
            }
            0x03 => {
                // Stop: $14A82 issues this while CD audio plays, then polls for status 0 or $0500
                self.cd.reading = false;
                self.cd.mode = DriveMode::Paused;
            }
            0x08 => {
                // ROM pause
                self.cd.reading = false;
                self.cd.mode = DriveMode::Paused;
            }
            0x10 | 0x84 => {} // DRVINIT / CDBPAUSE: nothing observable beyond the idle status
            0x12 => {
                let no = self.sub_read16(r.a0) as u8;
                let limits = self.disc.as_ref().and_then(|d| {
                    let i = d.tracks.iter().position(|t| t.number == no)?;
                    let end = d.tracks.get(i + 1).map(|t| t.pregap_lba.unwrap_or(t.start_lba)).unwrap_or(d.total_sectors);
                    Some((d.tracks[i].start_lba, end))
                });
                if let Some((start, end)) = limits {
                    self.cd.start_audio(no, start, end);
                }
            }
            0x81 => {
                let b = self.cd.status_block();
                self.prg_ram[0x5E80..0x5E90].copy_from_slice(&b);
                r.a0 = 0x5E80;
            }
            0x89 => {} // CDCSTOP
            0x8A => {
                // CDCSTAT: carry set when no sector is available
                r.carry = self.cd.queue.is_empty();
            }
            0x8B => {
                // CDCREAD: select next sector, return its header, start the transfer
                match self.cd.queue.front().copied() {
                    None => r.carry = true,
                    Some(lba) => {
                        let hdr = cd::lba_to_bcd_msf(lba);
                        r.d0 = u32::from_be_bytes(hdr);
                        self.cd.current = Some(lba);
                        let data = self.sector(lba);
                        match self.cd.dest {
                            4 | 5 | 7 => {
                                let base = (self.cd.dma_addr as u32) << 3;
                                for (i, b) in data.iter().enumerate() {
                                    match self.cd.dest {
                                        5 => self.prg_ram[(base as usize + i) & 0x7FFFF] = *b,
                                        7 => {
                                            let o = (base as usize + i) & 0x3FFFF;
                                            self.word_ram[o] = *b
                                        }
                                        _ => self.pcm.ram[(base as usize + i) & 0xFFFF] = *b,
                                    }
                                }
                                self.cd.edt = true;
                                self.cd.dsr = false;
                            }
                            _ => {
                                self.cd.stream_for(&data, lba);
                                self.cd.dsr = true;
                                self.cd.edt = false;
                            }
                        }
                    }
                }
            }
            0x8C => {
                // CDCTRN: copy 2048 data bytes to (A0), 4 header bytes to (A1)
                match (self.cd.current, self.cd.dsr) {
                    (Some(lba), true) => {
                        let data = self.sector(lba);
                        for (i, b) in data.iter().enumerate() {
                            self.sub_write8(r.a0 + i as u32, *b);
                        }
                        let h = cd::lba_to_bcd_msf(lba);
                        for (i, b) in h.iter().enumerate() {
                            self.sub_write8(r.a1 + i as u32, *b);
                        }
                        self.cd.dsr = false;
                        self.cd.edt = true;
                    }
                    _ => r.carry = true,
                }
            }
            0x8D => {
                // CDCACK
                self.cd.queue.pop_front();
                self.cd.current = None;
                self.cd.dsr = false;
                self.cd.edt = false;
            }
            _ => {
                self.cd.log.push(format!("unhandled CDBIOS {:04x}", id));
            }
        }
    }
}

impl Machine {
    /// Differences between two machine states, for comparing a translated function with its original.
    /// Stack bytes below `sp_floor` are dead by the time a function returned and aren't compared.
    pub fn diff(&self, o: &Machine, sp_floor: u32, is_main: bool) -> Vec<String> {
        fn mem(name: &str, a: &[u8], b: &[u8], skip: Option<std::ops::Range<usize>>, out: &mut Vec<String>) {
            let mut n = 0;
            for i in 0..a.len().min(b.len()) {
                if a[i] != b[i] && !skip.as_ref().is_some_and(|s| s.contains(&i)) {
                    if n < 6 {
                        out.push(format!("{}[{:06x}] {:02x} != {:02x}", name, i, a[i], b[i]));
                    }
                    n += 1;
                }
            }
            if n > 6 {
                out.push(format!("{}: {} bytes differ", name, n));
            }
        }
        let mut out = Vec::new();
        let floor = sp_floor as usize;
        let main_skip = if is_main {
            let f = floor & 0xFFFF;
            Some(f.saturating_sub(0x800)..f)
        } else {
            None
        };
        // (the randomized check puts the sub stack at $7E000, where recursion can run deep without hitting anything)
        let span = if floor == 0x7E000 { 0x1E000 } else { 0x800 };
        let prg_skip = if is_main { None } else { Some(floor.saturating_sub(span)..floor) };
        mem("main_ram", &self.main_ram, &o.main_ram, main_skip, &mut out);
        mem("prg_ram", &self.prg_ram, &o.prg_ram, prg_skip, &mut out);
        mem("word_ram", &self.word_ram, &o.word_ram, None, &mut out);
        mem("z80_ram", &self.z80_ram, &o.z80_ram, None, &mut out);
        mem("vram", &self.vdp.vram, &o.vdp.vram, None, &mut out);
        if self.vdp.cram != o.vdp.cram {
            out.push("cram".into());
        }
        if self.vdp.vsram != o.vdp.vsram {
            out.push("vsram".into());
        }
        if self.vdp.reg != o.vdp.reg {
            out.push(format!("vdp regs {:02x?} != {:02x?}", &self.vdp.reg[..24], &o.vdp.reg[..24]));
        }
        if self.vdp.addr != o.vdp.addr || self.vdp.code != o.vdp.code {
            out.push(format!("vdp addr/code {:04x}/{:02x} != {:04x}/{:02x}", self.vdp.addr, self.vdp.code, o.vdp.addr, o.vdp.code));
        }
        if self.ga.cmd != o.ga.cmd || self.ga.stat != o.ga.stat || self.ga.flag_main != o.ga.flag_main || self.ga.flag_sub != o.ga.flag_sub {
            out.push(format!("gate array cmd {:02x?}/{:02x?} flags {:02x},{:02x} != {:02x},{:02x}", self.ga.cmd, o.ga.cmd, self.ga.flag_main, self.ga.flag_sub, o.ga.flag_main, o.ga.flag_sub));
        }
        if self.ga.owner != o.ga.owner || self.ga.ifl2 != o.ga.ifl2 || self.ga.hint_vec != o.ga.hint_vec {
            out.push("gate array state".into());
        }
        if self.ga.timer != o.ga.timer || self.ga.sub_int_mask != o.ga.sub_int_mask || self.ga.cdc_mode != o.ga.cdc_mode || self.ga.leds != o.ga.leds {
            out.push(format!("gate array sub regs timer {:02x}/{:02x} mask {:02x}/{:02x} cdc {:02x}/{:02x}", self.ga.timer, o.ga.timer, self.ga.sub_int_mask, o.ga.sub_int_mask, self.ga.cdc_mode, o.ga.cdc_mode));
        }
        if self.cd.state_differs(&o.cd) {
            out.push(format!("cd state: queue {:?}/{:?} current {:?}/{:?} left {}/{} next {}/{} mode {:?}/{:?} dest {}/{} dsr {}/{} edt {}/{} dma {:04x}/{:04x}", self.cd.queue, o.cd.queue, self.cd.current, o.cd.current, self.cd.left, o.cd.left, self.cd.next_lba, o.cd.next_lba, self.cd.mode, o.cd.mode, self.cd.dest, o.cd.dest, self.cd.dsr, o.cd.dsr, self.cd.edt, o.cd.edt, self.cd.dma_addr, o.cd.dma_addr));
        }
        if self.ym.regs != o.ym.regs {
            for b in 0..2 {
                for r in 0..256 {
                    if self.ym.regs[b][r] != o.ym.regs[b][r] {
                        out.push(format!("ym {}:{:02x} {:02x} != {:02x}", b, r, self.ym.regs[b][r], o.ym.regs[b][r]));
                    }
                }
            }
        }
        if self.psg.regs != o.psg.regs {
            out.push(format!("psg {:03x?} != {:03x?}", self.psg.regs, o.psg.regs));
        }
        mem("pcm_ram", &self.pcm.ram, &o.pcm.ram, None, &mut out);
        if self.pcm.ch != o.pcm.ch || self.pcm.ctrl != o.pcm.ctrl || self.pcm.onoff != o.pcm.onoff {
            out.push(format!("pcm regs {:02x}/{:02x} {:02x}/{:02x} {:02x?} != {:02x?}", self.pcm.ctrl, o.pcm.ctrl, self.pcm.onoff, o.pcm.onoff, self.pcm.ch, o.pcm.ch));
        }
        mem("bram", &self.bram, &o.bram, None, &mut out);
        if self.io_ctrl != o.io_ctrl || self.io_data != o.io_data {
            out.push(format!("io {:02x?}{:02x?} != {:02x?}{:02x?}", self.io_ctrl, self.io_data, o.io_ctrl, o.io_data));
        }
        out
    }
}

#[cfg(test)]
mod gun_tests {
    use super::*;

    #[test]
    fn the_game_identifies_the_gun_and_reads_its_buttons() {
        let g = LightGun { x: 100, y: 50, trigger: true, second: false };
        // pad_identify's four reads, masked by its table at $FF1386: only the last gives anything, which makes type 1
        let (hi, lo) = (g.read(0x40, 0x40), g.read(0x40, 0x00));
        assert_eq!((hi & 0x0C, hi & 0x03, lo & 0x0C, lo & 0x03), (0, 0, 0, 1));
        // as port2_read_body reads it: inverted, three lines. Trigger is its bit 0, the second button bit 1
        assert_eq!(!g.read(0xB0, 0) & 7, 1);
        assert_eq!(!LightGun { second: true, ..g }.read(0xB0, 0) & 7, 3);
        assert_eq!(!LightGun::default().read(0xB0, 0) & 7, 0);
    }

    #[test]
    fn the_counters_put_the_shot_in_the_grid_cell_under_the_pointer() {
        // sub_12516's grid, as it sees the numbers: H doubled, V as it is
        let cell = |x: u8, y: u8| {
            let (v, h) = LightGun { x, y, ..Default::default() }.counters();
            let (a, b) = (h << 1, v);
            let col = if a >= 0xA0 { 2 } else if a >= 0x60 { 1 } else { 0 };
            let row = if b >= 0x58 { 2 } else if b >= 0x30 { 1 } else { 0 };
            row * 3 + col
        };
        // the middle of each of the cells the pad's cursor shows, from its tables at $11FE0 and $11FE6, a 32 pixel square
        for (i, (x, y)) in [(48, 16), (112, 16), (176, 16), (48, 56), (112, 56), (176, 56), (48, 96), (112, 96), (176, 96)].into_iter().enumerate() {
            assert_eq!(cell(x + 16, y + 16), i, "at {},{}", x + 16, y + 16);
        }
    }
}
