//! Yamaha YM2612 (OPN2) FM synthesizer, one sample every 144 main-CPU clocks (53267 Hz).
//!
//! Log-sin and exponential tables, envelope rates, detune and SSG-EG follow the chip as documented by
//! die-shot and hardware test work (Nemesis, Nuked-OPN2); the structure is the usual per-sample model.

use std::f64::consts::PI;
use std::sync::OnceLock;

const FREQ_SH: u32 = 16;
const SIN_BITS: u32 = 10;
const SIN_LEN: usize = 1 << SIN_BITS;
const SIN_MASK: u32 = SIN_LEN as u32 - 1;
const TL_RES_LEN: usize = 256;
const TL_TAB_LEN: usize = 13 * 2 * TL_RES_LEN;
const ENV_BITS: u32 = 10;
const ENV_LEN: i32 = 1 << ENV_BITS;
const ENV_STEP: f64 = 128.0 / ENV_LEN as f64;
const MAX_ATT: i32 = ENV_LEN - 1;
const ENV_QUIET: u32 = (TL_TAB_LEN >> 3) as u32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Eg {
    Off,
    Rel,
    Sus,
    Dec,
    Att,
}

const EG_INC: [u8; 19 * 8] = [
    0, 1, 0, 1, 0, 1, 0, 1, // 0: rates 00..11, 0
    0, 1, 0, 1, 1, 1, 0, 1, // 1
    0, 1, 1, 1, 0, 1, 1, 1, // 2
    0, 1, 1, 1, 1, 1, 1, 1, // 3
    1, 1, 1, 1, 1, 1, 1, 1, // 4: rate 12
    2, 1, 1, 1, 2, 1, 1, 1, // 5
    2, 1, 2, 1, 2, 1, 2, 1, // 6
    2, 2, 2, 1, 2, 2, 2, 1, // 7
    2, 2, 2, 2, 2, 2, 2, 2, // 8: rate 13
    4, 2, 2, 2, 4, 2, 2, 2, // 9
    4, 2, 4, 2, 4, 2, 4, 2, // 10
    4, 4, 4, 2, 4, 4, 4, 2, // 11
    4, 4, 4, 4, 4, 4, 4, 4, // 12: rate 14
    8, 4, 4, 4, 8, 4, 4, 4, // 13
    8, 4, 8, 4, 8, 4, 8, 4, // 14
    8, 8, 8, 4, 8, 8, 8, 4, // 15
    8, 8, 8, 8, 8, 8, 8, 8, // 16: rate 15
    16, 16, 16, 16, 16, 16, 16, 16, // 17: rates 15 2, 15 3 for attack
    0, 0, 0, 0, 0, 0, 0, 0, // 18: infinite
];

fn eg_rate_select(i: usize) -> u32 {
    let row = if i < 32 {
        18
    } else if i < 32 + 48 {
        let r = i - 32;
        match r {
            0 | 1 => 18,
            2 | 3 => 0,
            4 | 5 => 0,
            6 | 7 => 2,
            _ => r & 3,
        }
    } else if i < 32 + 60 {
        let r = i - 32 - 48;
        4 + r
    } else {
        16
    };
    row as u32 * 8
}

fn eg_rate_shift(i: usize) -> u32 {
    if i < 32 {
        11
    } else if i < 32 + 48 {
        11 - ((i - 32) / 4) as u32
    } else {
        0
    }
}

const DT_TAB: [[u8; 32]; 4] = [
    [0; 32],
    [0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 6, 6, 7, 8, 8, 8, 8],
    [1, 1, 1, 1, 2, 2, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 6, 6, 7, 8, 8, 9, 10, 11, 12, 13, 14, 16, 16, 16, 16],
    [2, 2, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 6, 6, 7, 8, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 20, 22, 22, 22, 22],
];
const FK_TABLE: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 3, 3, 3, 3, 3, 3];
const LFO_STEPS: [u32; 8] = [108, 77, 71, 67, 62, 44, 8, 5];
const AMS_SHIFT: [u32; 4] = [8, 3, 1, 0];
const PG_LFO_SH1: [[u32; 8]; 8] = [
    [7, 7, 7, 7, 7, 7, 7, 7],
    [7, 7, 7, 7, 7, 7, 7, 7],
    [7, 7, 7, 7, 7, 7, 1, 1],
    [7, 7, 7, 7, 1, 1, 1, 1],
    [7, 7, 7, 1, 1, 1, 1, 0],
    [7, 7, 1, 1, 0, 0, 0, 0],
    [7, 7, 1, 1, 0, 0, 0, 0],
    [7, 7, 1, 1, 0, 0, 0, 0],
];
const PG_LFO_SH2: [[u32; 8]; 8] = [
    [7, 7, 7, 7, 7, 7, 7, 7],
    [7, 7, 7, 7, 2, 2, 2, 2],
    [7, 7, 7, 2, 2, 2, 7, 7],
    [7, 7, 2, 2, 7, 7, 2, 2],
    [7, 7, 2, 7, 7, 7, 2, 7],
    [7, 7, 7, 2, 7, 7, 2, 1],
    [7, 7, 7, 2, 7, 7, 2, 1],
    [7, 7, 7, 2, 7, 7, 2, 1],
];

/// One step of the 9-bit DAC, in the operators' 14-bit units.
const DAC_STEP: i32 = 32;

/// What of an operator's output reaches the DAC.
#[inline]
fn dac_bits(v: i32) -> i32 {
    v & !(DAC_STEP - 1)
}

/// A carrier added to the channel's sum, which the chip keeps in 9 bits and clips after every addition
/// (Nuked-OPN2 ChGenerate: -256..255, here in steps of `DAC_STEP`).
#[inline]
fn clip_sum(sum: i32, v: i32) -> i32 {
    (sum + v).clamp(-256 * DAC_STEP, 255 * DAC_STEP)
}

/// About 4 Hz at the FM sample rate.
const DC_POLE: f32 = 0.9995;
/// All six channels at rest, 4 steps above zero.
const SILENT_DAC: f32 = (6 * 4 * DAC_STEP) as f32;

#[derive(Clone, Copy)]
struct DcBlock {
    x_l: f32,
    x_r: f32,
    y_l: f32,
    y_r: f32,
}

struct Tables {
    tl: Vec<i32>,
    sin: Vec<u32>,
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let mut tl = vec![0i32; TL_TAB_LEN];
        for x in 0..TL_RES_LEN {
            let m = (65536.0 / 2f64.powf((x as f64 + 1.0) * (ENV_STEP / 4.0) / 8.0)).floor();
            let mut n = m as i32;
            n >>= 4;
            n = if n & 1 != 0 { (n >> 1) + 1 } else { n >> 1 };
            n <<= 2;
            tl[x * 2] = n;
            tl[x * 2 + 1] = -n;
            for i in 1..13 {
                tl[x * 2 + i * 2 * TL_RES_LEN] = tl[x * 2] >> i;
                tl[x * 2 + i * 2 * TL_RES_LEN + 1] = -tl[x * 2 + i * 2 * TL_RES_LEN];
            }
        }
        let mut sin = vec![0u32; SIN_LEN];
        for (i, s) in sin.iter_mut().enumerate() {
            let m = (((i * 2 + 1) as f64) * PI / SIN_LEN as f64).sin();
            let o = 8.0 * (1.0 / m.abs()).log2() / (ENV_STEP / 4.0);
            let n = (2.0 * o) as i32;
            let n = (n >> 1) + (n & 1);
            *s = (n * 2) as u32 + if m >= 0.0 { 0 } else { 1 };
        }
        Tables { tl, sin }
    })
}

#[derive(Clone)]
struct Slot {
    dt: u8,
    ksr_shift: u32,
    ar: u32,
    d1r: u32,
    d2r: u32,
    rr: u32,
    ksr: u32,
    mul: u32,
    phase: u32,
    tl: i32,
    state: Eg,
    sl: i32,
    volume: i32,
    vol_out: u32,
    sh_ar: u32,
    sel_ar: u32,
    sh_d1r: u32,
    sel_d1r: u32,
    sh_d2r: u32,
    sel_d2r: u32,
    sh_rr: u32,
    sel_rr: u32,
    ssg: u8,
    ssgn: u8,
    key: bool,
    /// What the key was last told to do. It obeys at the end of a sample.
    want: bool,
    /// The envelope's next step is taken already, or missed.
    skip: bool,
    am_on: bool,
}

impl Slot {
    fn new() -> Slot {
        Slot {
            dt: 0,
            ksr_shift: 3,
            ar: 0,
            d1r: 0,
            d2r: 0,
            rr: 0,
            ksr: 0,
            mul: 1,
            phase: 0,
            tl: 0,
            state: Eg::Off,
            sl: 0,
            volume: MAX_ATT,
            vol_out: MAX_ATT as u32,
            sh_ar: 0,
            sel_ar: 18 * 8,
            sh_d1r: 0,
            sel_d1r: 18 * 8,
            sh_d2r: 0,
            sel_d2r: 18 * 8,
            sh_rr: 0,
            sel_rr: 18 * 8,
            ssg: 0,
            ssgn: 0,
            key: false,
            want: false,
            skip: false,
            am_on: false,
        }
    }

    fn update_out(&mut self) {
        let inverted = self.ssg & 8 != 0 && (self.ssgn ^ (self.ssg & 4)) != 0;
        self.vol_out = if inverted {
            ((0x200 - self.volume) as u32 & MAX_ATT as u32) + self.tl as u32
        } else {
            self.volume as u32 + self.tl as u32
        };
    }

    fn rates(&mut self) {
        let k = self.ksr as usize;
        if self.ar as usize + k < 32 + 62 {
            self.sh_ar = eg_rate_shift(self.ar as usize + k);
            self.sel_ar = eg_rate_select(self.ar as usize + k);
        } else {
            self.sh_ar = 0;
            self.sel_ar = 18 * 8;
        }
        self.sh_d1r = eg_rate_shift(self.d1r as usize + k);
        self.sel_d1r = eg_rate_select(self.d1r as usize + k);
        self.sh_d2r = eg_rate_shift(self.d2r as usize + k);
        self.sel_d2r = eg_rate_select(self.d2r as usize + k);
        self.sh_rr = eg_rate_shift(self.rr as usize + k);
        self.sel_rr = eg_rate_select(self.rr as usize + k);
    }

    fn press(&mut self, on: bool) {
        // The chip would miss the first of two changes in one sample. Here a whole line's writes arrive at once, so writes
        // that were samples apart on the console can share one, and both have to count.
        if on != self.want {
            self.obey(3, 0);
        }
        self.want = on;
    }

    /// Does what the key was told, `wait` samples before the envelope's next step, `cnt`. True if it went down.
    fn obey(&mut self, wait: u32, cnt: u32) -> bool {
        if self.want == self.key {
            return false;
        }
        self.skip = wait == 0;
        if self.want {
            self.key_on();
            // At full level already, leaving attack takes a sample, and so does leaving decay.
            self.skip |= self.volume == 0 && (wait == 1 || wait == 2 && self.sl == 0);
        } else {
            // A step in this very sample is still at the old rate.
            if wait == 0 && self.state != Eg::Att {
                self.skip = false;
                self.eg_step(cnt);
                self.skip = true;
            }
            self.key_off();
        }
        self.key
    }

    fn key_on(&mut self) {
        self.key = true;
        self.phase = 0;
        self.ssgn = 0;
        self.after_ssg_restart();
        self.update_out();
    }

    fn after_ssg_restart(&mut self) {
        if self.ar + self.ksr < 32 + 62 {
            self.state = Eg::Att;
        } else {
            self.volume = 0;
            self.state = Eg::Dec;
        }
        self.settle();
    }

    /// The changes of state that hang on the level alone. Decay ends only on the sustain level's own 16 steps, so one that's
    /// made louder on the way down is missed, and a level in the last 16 steps drops to silence (Nuked-OPN2 EnvelopeADSR).
    fn settle(&mut self) {
        if self.state == Eg::Att && self.volume == 0 {
            self.state = Eg::Dec;
        }
        if self.state == Eg::Dec && self.volume & 0x3F0 == self.sl {
            self.state = Eg::Sus;
        }
        let silent = if self.ssg & 8 == 0 { self.volume & 0x3F0 == 0x3F0 } else { self.state == Eg::Rel && self.volume >= 0x200 };
        if silent && self.state != Eg::Att && self.state != Eg::Off {
            self.state = Eg::Off;
            self.volume = MAX_ATT;
            self.update_out();
        }
    }

    fn key_off(&mut self) {
        self.key = false;
        if self.state as u8 > Eg::Rel as u8 {
            self.state = Eg::Rel;
            if self.ssg & 8 != 0 {
                if self.ssgn ^ (self.ssg & 4) != 0 {
                    self.volume = (0x200 - self.volume) & MAX_ATT;
                }
                if self.volume >= 0x200 {
                    self.volume = MAX_ATT;
                    self.state = Eg::Off;
                }
                self.vol_out = self.volume as u32 + self.tl as u32;
            }
        }
    }

    fn eg_step(&mut self, cnt: u32) {
        if std::mem::take(&mut self.skip) {
            return;
        }
        self.settle(); // a register may have changed
        let inc = |sel: u32, sh: u32| EG_INC[(sel + ((cnt >> sh) & 7)) as usize] as i32;
        match self.state {
            Eg::Att => {
                if cnt & ((1 << self.sh_ar) - 1) == 0 {
                    self.volume += (!self.volume * inc(self.sel_ar, self.sh_ar)) >> 4;
                    self.update_out();
                }
            }
            Eg::Dec => {
                if cnt & ((1 << self.sh_d1r) - 1) == 0 {
                    if self.ssg & 8 != 0 {
                        if self.volume < 0x200 {
                            self.volume += 4 * inc(self.sel_d1r, self.sh_d1r);
                            self.update_out();
                        }
                    } else {
                        self.volume += inc(self.sel_d1r, self.sh_d1r);
                        self.update_out();
                    }
                }
            }
            Eg::Sus => {
                if cnt & ((1 << self.sh_d2r) - 1) == 0 {
                    if self.ssg & 8 != 0 {
                        if self.volume < 0x200 {
                            self.volume += 4 * inc(self.sel_d2r, self.sh_d2r);
                            self.update_out();
                        }
                    } else {
                        self.volume += inc(self.sel_d2r, self.sh_d2r);
                        self.update_out();
                    }
                }
            }
            Eg::Rel => {
                if cnt & ((1 << self.sh_rr) - 1) == 0 {
                    self.volume += inc(self.sel_rr, self.sh_rr) * if self.ssg & 8 != 0 { 4 } else { 1 };
                    self.update_out();
                }
            }
            Eg::Off => {}
        }
        self.settle();
    }

    fn ssg_step(&mut self) {
        if self.ssg & 8 != 0 && self.volume >= 0x200 && self.state as u8 > Eg::Rel as u8 {
            if self.ssg & 1 != 0 {
                if self.ssg & 2 != 0 {
                    self.ssgn = 4;
                }
                if self.state != Eg::Att && (self.ssgn ^ (self.ssg & 4)) == 0 {
                    self.volume = MAX_ATT;
                }
            } else {
                if self.ssg & 2 != 0 {
                    self.ssgn ^= 4;
                } else {
                    self.phase = 0;
                }
                if self.state != Eg::Att {
                    self.after_ssg_restart();
                }
            }
            self.update_out();
        }
    }
}

#[derive(Clone)]
struct Chan {
    slot: [Slot; 4],
    algo: u8,
    fb: u32,
    op1: [i32; 2],
    mem_value: i32,
    ams: u32,
    pms: u32,
    pan_l: bool,
    pan_r: bool,
    fnum: u32,
    block: u32,
    kc: u32,
}

impl Chan {
    fn new() -> Chan {
        Chan {
            slot: [Slot::new(), Slot::new(), Slot::new(), Slot::new()],
            algo: 0,
            fb: 0,
            op1: [0; 2],
            mem_value: 0,
            ams: 8,
            pms: 0,
            pan_l: true,
            pan_r: true,
            fnum: 0,
            block: 0,
            kc: 0,
        }
    }
}

#[derive(Clone)]
pub struct Ym2612 {
    /// channels left out of the sound, a bit each, though they run on
    pub unheard: u8,
    ch: Vec<Chan>,
    /// channel 3 special mode: per-operator frequency
    sl3_fnum: [u32; 3],
    sl3_block: [u32; 3],
    sl3_kc: [u32; 3],
    sl3_latch: u8,
    /// the frequency's high byte from $A4-$A6, waiting for the low byte: one latch for every channel of both banks, as on the
    /// chip (Nuked-OPN2 `reg_a4`), not one per channel
    fnum_latch: u8,
    mode: u8,
    addr: [u8; 2],
    pub regs: [[u8; 256]; 2],
    dac_on: bool,
    dac: i32,
    lfo_on: bool,
    lfo_step: u32,
    lfo_timer: u32,
    lfo_cnt: u32,
    eg_cnt: u32,
    eg_timer: u32,
    ta: u32,
    ta_cnt: u32,
    tb: u32,
    tb_cnt: u32,
    tb_div: u32,
    status: u8,
    dc: DcBlock,
    /// every register write, when asked for (diagnostics)
    pub log_writes: bool,
    pub log: Vec<(u8, u8, u8)>,
}

impl Default for Ym2612 {
    fn default() -> Self {
        Self::new()
    }
}

impl Ym2612 {
    pub fn new() -> Ym2612 {
        tables();
        Ym2612 {
            unheard: 0,
            ch: vec![Chan::new(); 6],
            sl3_fnum: [0; 3],
            sl3_block: [0; 3],
            sl3_kc: [0; 3],
            sl3_latch: 0,
            fnum_latch: 0,
            mode: 0,
            addr: [0; 2],
            regs: [[0; 256]; 2],
            dac_on: false,
            dac: 0,
            lfo_on: false,
            lfo_step: LFO_STEPS[0],
            lfo_timer: 1,
            lfo_cnt: 0,
            eg_cnt: 0,
            eg_timer: 0,
            ta: 0,
            ta_cnt: 0,
            tb: 0,
            tb_cnt: 0,
            tb_div: 0,
            status: 0,
            dc: DcBlock { x_l: SILENT_DAC, x_r: SILENT_DAC, y_l: 0.0, y_r: 0.0 },
            log_writes: false,
            log: Vec::new(),
        }
    }

    pub fn read_status(&self) -> u8 {
        self.status
    }

    /// `port` = 0..3: address 0, data 0, address 1, data 1.
    pub fn write(&mut self, port: u8, v: u8) {
        let bank = (port >> 1) as usize & 1;
        if port & 1 == 0 {
            self.addr[bank] = v;
            return;
        }
        let r = self.addr[bank];
        if self.log_writes {
            self.log.push((bank as u8, r, v));
        }
        self.regs[bank][r as usize] = v;
        if r < 0x30 {
            if bank == 0 {
                self.write_mode(r, v);
            }
        } else {
            self.write_ch(bank, r, v);
        }
    }

    fn write_mode(&mut self, r: u8, v: u8) {
        match r {
            0x22 => {
                self.lfo_on = v & 8 != 0;
                self.lfo_step = LFO_STEPS[(v & 7) as usize];
                if !self.lfo_on {
                    self.lfo_cnt = 0;
                }
                self.lfo_clock();
            }
            0x24 => self.ta = (self.ta & 3) | ((v as u32) << 2),
            0x25 => self.ta = (self.ta & 0x3FC) | (v as u32 & 3),
            0x26 => self.tb = v as u32,
            0x27 => {
                let old = self.mode;
                self.mode = v;
                if v & 1 != 0 && old & 1 == 0 {
                    self.ta_cnt = 1024 - self.ta;
                }
                if v & 2 != 0 && old & 2 == 0 {
                    self.tb_cnt = (256 - self.tb) * 16;
                    self.tb_div = 0;
                }
                if v & 0x10 != 0 {
                    self.status &= !1;
                }
                if v & 0x20 != 0 {
                    self.status &= !2;
                }
            }
            0x28 => {
                let mut c = (v & 3) as usize;
                if c == 3 {
                    return;
                }
                if v & 4 != 0 {
                    c += 3;
                }
                let ch = &mut self.ch[c];
                for (bit, s) in [(0x10u8, 0usize), (0x20, 2), (0x40, 1), (0x80, 3)] {
                    ch.slot[s].press(v & bit != 0);
                }
            }
            0x2A => self.dac = (v as i32 - 0x80) << 6,
            0x2B => self.dac_on = v & 0x80 != 0,
            _ => {}
        }
    }

    fn write_ch(&mut self, bank: usize, r: u8, v: u8) {
        let c3 = (r & 3) as usize;
        if c3 == 3 {
            return;
        }
        let c = c3 + bank * 3;
        let s = ((r >> 2) & 3) as usize;
        match r & 0xF0 {
            0x30 => {
                let sl = &mut self.ch[c].slot[s];
                sl.mul = if v & 0xF != 0 { (v as u32 & 0xF) * 2 } else { 1 };
                sl.dt = (v >> 4) & 7;
            }
            0x40 => {
                let sl = &mut self.ch[c].slot[s];
                sl.tl = (v as i32 & 0x7F) << (ENV_BITS - 7);
                sl.update_out();
            }
            0x50 => {
                let sl = &mut self.ch[c].slot[s];
                sl.ar = if v & 0x1F != 0 { 32 + ((v as u32 & 0x1F) << 1) } else { 0 };
                sl.ksr_shift = 3 - (v as u32 >> 6);
                sl.rates();
            }
            0x60 => {
                let sl = &mut self.ch[c].slot[s];
                sl.am_on = v & 0x80 != 0;
                sl.d1r = if v & 0x1F != 0 { 32 + ((v as u32 & 0x1F) << 1) } else { 0 };
                sl.rates();
            }
            0x70 => {
                let sl = &mut self.ch[c].slot[s];
                sl.d2r = if v & 0x1F != 0 { 32 + ((v as u32 & 0x1F) << 1) } else { 0 };
                sl.rates();
            }
            0x80 => {
                let sl = &mut self.ch[c].slot[s];
                let d = (v >> 4) as i32;
                sl.sl = (if d == 15 { 31 } else { d }) << (ENV_BITS - 5);
                sl.rr = 34 + ((v as u32 & 0xF) << 2);
                sl.rates();
            }
            0x90 => {
                let sl = &mut self.ch[c].slot[s];
                sl.ssg = v & 0x0F;
                sl.update_out();
            }
            0xA0 => match r & 0xFC {
                0xA0 => {
                    let latch = self.fnum_latch as u32;
                    let ch = &mut self.ch[c];
                    ch.fnum = ((latch & 7) << 8) | v as u32;
                    ch.block = (latch >> 3) & 7;
                    ch.kc = (ch.block << 2) | FK_TABLE[(ch.fnum >> 7) as usize] as u32;
                }
                0xA4 => self.fnum_latch = v & 0x3F,
                0xA8 => {
                    if bank == 0 {
                        self.sl3_fnum[c3] = ((self.sl3_latch as u32 & 7) << 8) | v as u32;
                        self.sl3_block[c3] = (self.sl3_latch as u32 >> 3) & 7;
                        self.sl3_kc[c3] = (self.sl3_block[c3] << 2) | FK_TABLE[(self.sl3_fnum[c3] >> 7) as usize] as u32;
                    }
                }
                // one latch for both banks, as $A4's is (Nuked-OPN2 reg_ac); only bank 0's $A8-$AA use it
                0xAC => self.sl3_latch = v & 0x3F,
                _ => {}
            },
            0xB0 => match r & 0xFC {
                0xB0 => {
                    let ch = &mut self.ch[c];
                    ch.algo = v & 7;
                    ch.fb = v as u32 >> 3 & 7;
                }
                0xB4 => {
                    let ch = &mut self.ch[c];
                    ch.pan_l = v & 0x80 != 0;
                    ch.pan_r = v & 0x40 != 0;
                    ch.ams = AMS_SHIFT[(v as usize >> 4) & 3];
                    ch.pms = v as u32 & 7;
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// LFO pitch modulation and detune applied to one operator; advances its phase.
    fn phase_step(lfo_pm: u32, pms: u32, fnum: u32, block: u32, kc: u32, s: &mut Slot) {
        let lfo_l = {
            let l = lfo_pm & 0x0F;
            if l & 8 != 0 { (l ^ 0x0F) as usize } else { l as usize }
        };
        // the vibrato's depth comes from the 11-bit number, before it's doubled (Nuked-OPN2 PhaseCalcIncrement)
        let fh = fnum >> 4;
        let fnum = fnum << 1;
        let p = pms as usize;
        let mut fm = (fh >> PG_LFO_SH1[p][lfo_l]) + (fh >> PG_LFO_SH2[p][lfo_l]);
        if pms > 5 {
            fm <<= pms - 5;
        }
        fm >>= 2;
        let f = if lfo_pm & 0x10 != 0 { fnum.wrapping_sub(fm) } else { fnum.wrapping_add(fm) } & 0xFFF;
        let base = ((f << block) >> 2) as i32;
        let d = DT_TAB[(s.dt & 3) as usize][kc as usize & 31] as i32;
        let inc = if s.dt & 4 != 0 { base - d } else { base + d };
        let inc = (inc as u32) & 0x1FFFF;
        s.phase = s.phase.wrapping_add(((inc * s.mul) >> 1) << (FREQ_SH - 10));
    }

    /// An operator's output, its phase moved by `pm` steps. The chip cuts both down to whole steps before it adds them
    /// (Nuked-OPN2 FMGenerate).
    fn op(t: &Tables, phase: u32, env: u32, pm: i32) -> i32 {
        let idx = (phase >> FREQ_SH).wrapping_add(pm as u32) & SIN_MASK;
        let p = (env << 3) + t.sin[idx as usize];
        if p as usize >= TL_TAB_LEN { 0 } else { t.tl[p as usize] }
    }

    fn chan_calc(t: &Tables, ch: &mut Chan, lfo_am: [u32; 2]) -> i32 {
        let ams = ch.ams;
        let vol = |s: &Slot, am: u32| s.vol_out + if s.am_on { am >> ams } else { 0 };
        let (mut m2, mut c1, mut c2, mut mem, mut out) = (0i32, 0i32, 0i32, 0i32, 0i32);
        // the delayed sample goes back in first
        match ch.algo {
            0..=2 | 5 => m2 = ch.mem_value,
            3 => c2 = ch.mem_value,
            _ => mem = ch.mem_value,
        }
        let fb_in = ch.op1[0] + ch.op1[1];
        ch.op1[0] = ch.op1[1];
        let o1 = ch.op1[0];
        match ch.algo {
            0 | 3 | 4 | 6 => c1 += o1,
            1 => mem += o1,
            2 => c2 += o1,
            5 => {
                mem += o1;
                c1 += o1;
                c2 += o1;
            }
            _ => out = clip_sum(out, dac_bits(o1)),
        }
        ch.op1[1] = 0;
        let e = vol(&ch.slot[0], lfo_am[0]);
        if e < ENV_QUIET {
            let fb = if ch.fb != 0 { fb_in >> (10 - ch.fb) } else { 0 };
            ch.op1[1] = Self::op(t, ch.slot[0].phase, e, fb);
        }
        // register offset 4 takes the delayed modulator, register offset 8 the first one
        let e = vol(&ch.slot[1], lfo_am[1]);
        if e < ENV_QUIET {
            let v = Self::op(t, ch.slot[1].phase, e, m2 >> 1);
            match ch.algo {
                0..=4 => c2 += v,
                _ => out = clip_sum(out, dac_bits(v)),
            }
        }
        let e = vol(&ch.slot[2], lfo_am[1]);
        if e < ENV_QUIET {
            let v = Self::op(t, ch.slot[2].phase, e, c1 >> 1);
            match ch.algo {
                0..=3 => mem += v,
                _ => out = clip_sum(out, dac_bits(v)),
            }
        }
        let e = vol(&ch.slot[3], lfo_am[1]);
        if e < ENV_QUIET {
            out = clip_sum(out, dac_bits(Self::op(t, ch.slot[3].phase, e, c2 >> 1)));
        }
        ch.mem_value = mem;
        out
    }

    fn timers(&mut self) {
        if self.mode & 1 != 0 {
            self.ta_cnt = self.ta_cnt.saturating_sub(1);
            if self.ta_cnt == 0 {
                self.ta_cnt = 1024 - self.ta;
                if self.mode & 4 != 0 {
                    self.status |= 1;
                }
                if self.mode & 0xC0 == 0x80 {
                    for s in 0..4 {
                        self.ch[2].slot[s].press(true);
                    }
                }
            }
        }
        if self.mode & 2 != 0 {
            self.tb_cnt = self.tb_cnt.saturating_sub(1);
            if self.tb_cnt == 0 {
                self.tb_cnt = (256 - self.tb) * 16;
                if self.mode & 8 != 0 {
                    self.status |= 2;
                }
            }
        }
    }

    /// The chip looks for the step's bits in its count, so a new speed can tick at once, or miss and go round
    /// (Nuked-OPN2 UpdateLFO). The clock runs on while the LFO is off.
    fn lfo_clock(&mut self) {
        if self.lfo_timer & self.lfo_step == self.lfo_step {
            self.lfo_timer = 0;
            if self.lfo_on {
                self.lfo_cnt = (self.lfo_cnt + 1) & 127;
            }
        }
    }

    /// One output sample (53267 Hz), stereo, 16-bit range.
    pub fn sample(&mut self) -> (i32, i32) {
        let t = tables();
        self.timers();
        // The chip's pipeline has the envelope, tremolo and vibrato of each channel's first operator a sample ahead of the others.
        let am = |cnt: u32| if cnt < 64 { (cnt ^ 63) << 1 } else { (cnt & 63) << 1 };
        let lfo_pm = self.lfo_cnt >> 2;
        let lfo_am = am(self.lfo_cnt);
        self.lfo_timer = (self.lfo_timer + 1) & 127;
        self.lfo_clock();
        let lfo_am = [am(self.lfo_cnt), lfo_am];
        let lfo_pm = [self.lfo_cnt >> 2, lfo_pm];
        let special = self.mode & 0xC0 != 0;
        let wait = 2 - self.eg_timer;
        let next = if self.eg_cnt >= 4095 { 1 } else { self.eg_cnt + 1 };
        let (mut l, mut r) = (0i32, 0i32);
        for c in 0..6 {
            let ch = &mut self.ch[c];
            for s in 0..4 {
                ch.slot[s].ssg_step();
            }
            let mut out = Self::chan_calc(t, ch, lfo_am);
            if c == 5 && self.dac_on {
                out = self.dac;
            }
            if self.unheard >> c & 1 != 0 && !(c == 5 && self.dac_on) {
                out = 0;
            }
            let out = out.clamp(-8192, 8191);
            // The DAC: each channel's time slot holds its 9-bit value for one step and just its sign for the other three, on
            // both outputs, and a channel panned away still sends the sign. So everything sits 4 steps from zero:
            // this is the distortion that quiet notes have on the real chip.
            let (with_pan, without_pan) = if out >= 0 { (out + 4 * DAC_STEP, 4 * DAC_STEP) } else { (out - 3 * DAC_STEP, -4 * DAC_STEP) };
            l += if ch.pan_l { with_pan } else { without_pan };
            r += if ch.pan_r { with_pan } else { without_pan };
            let (pms, fnum, block, kc) = (ch.pms, ch.fnum, ch.block, ch.kc);
            for s in 0..4 {
                let sl = &mut ch.slot[s];
                let (f, b, k) = if c == 2 && special && s < 3 {
                    // $A8 is for register offset 4, $A9 for offset 0, $AA for offset 8
                    let i = [1usize, 0, 2][s];
                    (self.sl3_fnum[i], self.sl3_block[i], self.sl3_kc[i])
                } else {
                    (fnum, block, kc)
                };
                let new_ksr = k >> sl.ksr_shift;
                if new_ksr != sl.ksr {
                    sl.ksr = new_ksr;
                    sl.rates();
                }
                if !sl.obey(if s == 0 { (wait + 2) % 3 } else { wait }, next) {
                    Self::phase_step(lfo_pm[(s > 0) as usize], pms, f, b, k, sl);
                }
            }
        }
        for ch in self.ch.iter_mut() {
            match wait {
                1 => ch.slot[0].eg_step(next),
                0 => ch.slot[1..].iter_mut().for_each(|s| s.eg_step(next)),
                _ => {}
            }
        }
        self.eg_timer += 1;
        if self.eg_timer >= 3 {
            self.eg_timer = 0;
            self.eg_cnt = next;
        }
        // The output capacitor: the DAC's offset, even with every channel silent, never reaches the speakers.
        let (x_l, x_r) = (l as f32, r as f32);
        self.dc.y_l = x_l - self.dc.x_l + DC_POLE * self.dc.y_l;
        self.dc.y_r = x_r - self.dc.x_r + DC_POLE * self.dc.y_r;
        self.dc.x_l = x_l;
        self.dc.x_r = x_r;
        (self.dc.y_l as i32, self.dc.y_r as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vibrato at its deepest (PMS 7) and at the LFO's peak bends F-number 1084 by about 78 cents, as on the chip
    /// (Nuked-OPN2), not twice that.
    #[test]
    fn vibrato_has_the_chips_depth() {
        let step = |lfo_pm: u32| {
            let mut s = Slot::new();
            s.mul = 2;
            Ym2612::phase_step(lfo_pm, 7, 1084, 4, 0, &mut s);
            s.phase as f64
        };
        let cents = 1200.0 * (step(7) / step(0)).log2();
        assert!((cents - 78.0).abs() < 4.0, "{cents} cents");
        // the other way at the LFO's negative half
        assert!(step(7 | 0x10) < step(0));
    }

    /// Two carriers that overflow the channel's 9-bit sum are clipped as they're added, as on the chip.
    #[test]
    fn the_channel_sum_clips_at_each_addition() {
        let big = 200 * DAC_STEP;
        assert_eq!(clip_sum(clip_sum(0, big), big), 255 * DAC_STEP);
        // clipped first, so a negative carrier brings it down from the limit, not from 400
        assert_eq!(clip_sum(clip_sum(clip_sum(0, big), big), -big), 55 * DAC_STEP);
    }

    /// The frequency's high byte is one latch for all channels: written for one, it's used by the next low byte
    /// whichever channel that is for.
    #[test]
    fn the_frequency_latch_is_shared() {
        let mut y = Ym2612::new();
        let w = |y: &mut Ym2612, r: u8, v: u8| {
            y.write(0, r);
            y.write(1, v);
        };
        w(&mut y, 0xA4, 0x22);
        w(&mut y, 0xA1, 0x69);
        assert_eq!((y.ch[1].block, y.ch[1].fnum), (4, 0x269));
        // across the banks too: $A4 through port 0, then channel 4's low byte through port 1
        w(&mut y, 0xA4, 0x1B);
        y.write(2, 0xA0);
        y.write(3, 0x40);
        assert_eq!((y.ch[3].block, y.ch[3].fnum), (3, 0x340));
    }

    /// One carrier at full level: a sine of the right pitch and full 14-bit amplitude.
    fn tone(tl: u8) -> Vec<i32> {
        let mut y = Ym2612::new();
        let w = |y: &mut Ym2612, r: u8, v: u8| {
            y.write(0, r);
            y.write(1, v);
        };
        w(&mut y, 0xB0, 7); // algorithm 7, no feedback
        w(&mut y, 0xB4, 0xC0);
        for s in [0x30u8, 0x34, 0x38, 0x3C] {
            w(&mut y, s, 1); // MUL 1
        }
        for s in [0x40u8, 0x44, 0x48] {
            w(&mut y, s, 0x7F);
        }
        w(&mut y, 0x4C, tl);
        for s in [0x50u8, 0x54, 0x58, 0x5C] {
            w(&mut y, s, 0x1F); // instant attack
        }
        w(&mut y, 0xA4, 0x24); // block 4, F-number 1084 (0x43C): A4
        w(&mut y, 0xA0, 0x3C);
        w(&mut y, 0x28, 0xF0);
        (0..53267).map(|_| y.sample().0).collect()
    }

    #[test]
    fn a4_has_the_right_pitch() {
        let t = tone(0);
        let crossings = t.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count() as i32;
        assert!((crossings - 440).abs() <= 2, "{} Hz", crossings);
        let peak = t.iter().map(|v| v.abs()).max().unwrap();
        assert!(peak > 7000, "peak {}", peak);
    }

    /// Total level is 0.75 dB per step, over the whole range: 8 steps = 6 dB = half.
    #[test]
    fn total_level_scales_by_decibels() {
        // the DAC's offset around zero doesn't scale with level
        let span = |tl| {
            let t = tone(tl);
            // 7 steps between positive and negative, and what the capacitor has done to the first moments doesn't matter here
            (*t[2000..].iter().max().unwrap() - *t[2000..].iter().min().unwrap()) as f64 - (7 * DAC_STEP) as f64
        };
        let peak = span;
        let p0 = peak(0);
        for (tl, div) in [(8u8, 2.0), (16, 4.0), (32, 16.0), (48, 64.0)] {
            let r = p0 / peak(tl);
            assert!((r / div - 1.0).abs() < 0.1, "TL {} gives ratio {}", tl, r);
        }
    }

    /// Notes struck and let go at every distance from the envelope's steps, with full feedback and tremolo. Nuked-OPN2, given
    /// the same writes, puts out these very samples.
    #[test]
    fn sounds_as_the_chip_does_sample_for_sample() {
        for (algo, sum) in [(0u8, 0xBB0DA1F9u32), (4, 0xED2E52D0), (7, 0xE651DE4D)] {
            let mut w = vec![(0usize, 0x22u8, 8u8)];
            for o in 0..4u8 {
                let attack = [31, 20, 24, 31][o as usize];
                for (r, v) in [(0x30, 0x31 + o), (0x40, 12), (0x50, attack), (0x60, 0x8E), (0x70, 6), (0x80, 0x3C), (0x90, 0)] {
                    w.push((0, r + o * 4, v));
                }
            }
            w.extend([(0, 0xB0, 0x38 | algo), (0, 0xB4, 0xE0), (0, 0xA4, 0x22), (0, 0xA0, 0x84)]);
            for i in 0..40 {
                let t = 400 + i * 607;
                w.extend([(t, 0x28, 0xF0), (t + 4 + i * 7, 0x28, 0)]);
            }
            let (mut ym, mut w, mut got) = (Ym2612::new(), w.into_iter().peekable(), 0x811C_9DC5u32);
            for t in 0..25990usize {
                if t % 4 == 0 {
                    if let Some((_, r, v)) = w.next_if(|x| x.0 <= t) {
                        ym.write(0, r);
                        ym.write(1, v);
                    }
                }
                got = (got ^ ym.sample().0 as u32).wrapping_mul(0x0100_0193);
            }
            assert_eq!(got, sum, "algorithm {algo}");
        }
    }

    /// Random patches, panning and LFO speeds, with a sustain level changed under every note: again Nuked-OPN2's samples.
    #[test]
    fn random_patches_sound_as_the_chip_does() {
        let mut got = 0x811C_9DC5u32;
        for seed in 29..=48u32 {
            let mut x = seed.wrapping_mul(0x9E37_79B9) | 1;
            let mut rnd = move |n: u32| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x >> 8) % n
            };
            let mut w = vec![];
            for r in 0..4u8 {
                for (base, mask, set) in [(0x30u8, 0x7F, 0), (0x40, 0x1F, 0), (0x50, 0xDF, 8), (0x60, 0x9F, 0), (0x70, 0x1F, 0), (0x80, 0xFF, 0)] {
                    w.push((0, base + r * 4, (rnd(256) & mask | set) as u8));
                }
                w.push((0, 0x90 + r * 4, 0));
            }
            w.extend([(0, 0xB0, rnd(64) as u8), (0, 0xB4, 0x40 | rnd(192) as u8)]);
            w.extend([(0, 0xA4, 0x18 | rnd(16) as u8), (0, 0xA0, rnd(256) as u8)]);
            let mut t = 700;
            for i in 0..12 {
                w.extend([(t, 0x22, 8 | rnd(8) as u8), (t + 4, 0x28, 0xF0)]);
                t += 44 + rnd(900) as usize;
                w.push((t, 0x80 + 4 * rnd(4) as u8, rnd(256) as u8));
                t += 60 + rnd(400) as usize;
                w.push((t, 0x28, if i % 3 == 0 { 0x50 } else { 0 }));
                t += 4 + rnd(300) as usize;
            }
            let (mut ym, mut w) = (Ym2612::new(), w.into_iter().peekable());
            for t in 0..13990usize {
                if t % 4 == 0 {
                    if let Some((_, r, v)) = w.next_if(|x| x.0 <= t) {
                        ym.write(0, r);
                        ym.write(1, v);
                    }
                }
                let (l, r) = ym.sample();
                got = (got ^ l as u32).wrapping_mul(0x0100_0193);
                got = (got ^ r as u32).wrapping_mul(0x0100_0193);
            }
        }
        assert_eq!(got, 0x8F15_F7C2);
    }

    /// A key let go and struck again between two samples still starts the note afresh.
    #[test]
    fn a_key_struck_twice_in_a_sample_sounds_again() {
        let mut ym = Ym2612::new();
        for (r, v) in [(0x3C, 1), (0x4C, 0), (0x5C, 31), (0x6C, 20), (0x7C, 20), (0x8C, 0xFF), (0xB0, 7), (0xB4, 0xC0), (0xA4, 0x22), (0xA0, 0x84), (0x28, 0x80)] {
            ym.write(0, r);
            ym.write(1, v);
        }
        let mut peak = |ym: &mut Ym2612| (0..500).map(|_| ym.sample().0.abs()).max().unwrap();
        let first = peak(&mut ym);
        (0..40).for_each(|_| _ = peak(&mut ym));
        let faded = peak(&mut ym);
        for v in [0, 0x80] {
            ym.write(0, 0x28);
            ym.write(1, v);
        }
        let again = peak(&mut ym);
        assert!(faded * 4 < first && again * 5 > first * 4, "{first} {faded} {again}");
    }
}
