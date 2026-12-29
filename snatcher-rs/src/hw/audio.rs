//! Mixes FM, PSG, PCM and CD audio to one 44100 Hz stereo stream. The chips run once per video line.
//!
//! All rates are exact ratios of their clocks. A source that ran even slightly fast would pile up behind the
//! others and be heard later and later, since a sample only goes out when all four have one for it.

use super::cd::DriveMode;
use crate::game::main_sound;
use crate::pce_music::{self, PceMusic};
use super::{LINE_MCLK, MASTER_CLOCK, Machine, SUB_CLOCK};

pub const OUTPUT_RATE: u32 = 44100;
/// master clocks per FM sample (144 main-CPU clocks) and per PSG step (16 PSG clocks)
const FM_MCLK: u64 = 144 * 7;
const PSG_MCLK: u64 = 16 * 15;
/// sub clocks per PCM sample
const PCM_SUB: u64 = 384;
/// master clocks per sample of the PC Engine's sound chip, whose clock is a fifteenth of this console's
const PCE_MCLK: u64 = 15 * pce_music::DIV;

const LOWPASS: f32 = 0.782;

/// Half the span of the resampling filter, in output samples. Every source uses the same span in time, so all of
/// them come out this many samples late together, and the mixer keeps them in step with CD audio, which needs no
/// filter (see `audio_line`).
const SPAN: i64 = 24;
/// Points per side in the filter's lookup table.
const TABLE: usize = 4096;
/// Kaiser window shape: about 80 dB of stopband.
const KAISER_BETA: f64 = 8.0;

/// A source at the rate `clock / div`, converted to the output rate by a windowed-sinc filter: one that passes
/// everything below half the lower of the two rates and removes what's above, which would otherwise fold back into
/// the audible band (from FM and PSG, sampled above the output rate) or be heard as images (from PCM, below it).
#[derive(Clone, Default)]
struct Rate {
    /// the filter from its middle out to the edge of its span, at `TABLE` points
    table: Vec<f32>,
    /// input samples still within reach of the next output, oldest first
    hist: std::collections::VecDeque<(f32, f32)>,
    /// the next output's time, from the oldest input kept. Time is counted in units of 1 / (clock * output rate)
    /// seconds, so that both rates' sample periods are whole numbers: `div * OUTPUT_RATE` per input sample and
    /// `clock` per output sample.
    next: i64,
}

impl Rate {
    fn table(clock: u64, div: u64) -> Vec<f32> {
        // the cutoff: half the lower rate, as a fraction of the output rate
        let cutoff = (clock as f64 / div as f64).min(OUTPUT_RATE as f64) / 2.0 / OUTPUT_RATE as f64;
        let i0 = |x: f64| {
            // the modified Bessel function of the first kind, order 0, by its series
            let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
            while term > sum * 1e-12 {
                term *= (x / 2.0) * (x / 2.0) / (k * k);
                sum += term;
                k += 1.0;
            }
            sum
        };
        (0..=TABLE)
            .map(|i| {
                let u = i as f64 / TABLE as f64;
                // t in output samples from the filter's middle
                let x = 2.0 * cutoff * u * SPAN as f64 * std::f64::consts::PI;
                let sinc = if x == 0.0 { 1.0 } else { x.sin() / x };
                (sinc * i0(KAISER_BETA * (1.0 - u * u).sqrt()) / i0(KAISER_BETA)) as f32
            })
            .collect()
    }

    /// Takes one input sample; pushes the output samples it completes. A mono source is filtered once, for both sides.
    fn push(&mut self, clock: u64, div: u64, mono: bool, s: (i32, i32), out: &mut Vec<(i32, i32)>) {
        if self.table.is_empty() {
            self.table = Rate::table(clock, div);
        }
        let step_in = (div * OUTPUT_RATE as u64) as i64;
        let step_out = clock as i64;
        let reach = SPAN * step_out;
        self.hist.push_back((s.0 as f32, s.1 as f32));
        let newest = (self.hist.len() as i64 - 1) * step_in;
        // an output needs every input up to the far edge of its span
        while self.next + reach <= newest {
            let (mut l, mut r, mut w) = (0.0f32, 0.0f32, 0.0f32);
            let first = ((self.next - reach).div_euclid(step_in) + 1).max(0);
            let mut t = first * step_in - self.next;
            for &(a, b) in self.hist.iter().skip(first as usize) {
                if t >= reach {
                    break;
                }
                let x = t.unsigned_abs() as f32 * (TABLE as f32 / reach as f32);
                let i = (x as usize).min(TABLE - 1);
                let f = x - i as f32;
                let k = self.table[i] + (self.table[i + 1] - self.table[i]) * f;
                l += a * k;
                if !mono {
                    r += b * k;
                }
                w += k;
                t += step_in;
            }
            // divided by the weights' sum, so that a steady level comes out unchanged whatever the phase
            let l = (l / w).round() as i32;
            out.push((l, if mono { l } else { (r / w).round() as i32 }));
            self.next += step_out;
        }
        // inputs no output can reach any more
        while self.hist.len() > 1 && step_in <= self.next - reach {
            self.hist.pop_front();
            self.next -= step_in;
        }
    }
}

/// The player's sound settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mix {
    pub master: f32,
    pub cd: f32,
    pub fm_psg: f32,
    pub pcm: f32,
    pub output_filter: bool,
    pub mono: bool,
}

impl Default for Mix {
    fn default() -> Mix {
        Mix { master: 1.0, cd: 1.0, fm_psg: 1.0, pcm: 1.0, output_filter: true, mono: false }
    }
}

#[derive(Clone, Default)]
pub struct Audio {
    pub enabled: bool,
    pub mix: Mix,
    /// finished 44100 Hz stereo samples, taken by the frontend
    pub out: Vec<(i16, i16)>,
    /// the host throws the sound away (fast-forward, quick load): the chips run on, but nothing is converted or mixed
    pub discard: bool,
    /// the PC Engine version's music, if the player has its disc, and whether it's wanted
    pub pce: Option<Box<PceMusic>>,
    pub pce_on: bool,
    /// the song the game is playing, as the PC Engine version numbers it, if that has it too
    pub pce_song: Option<u8>,
    /// the one `pce` is playing
    pce_now: Option<u8>,
    pce_acc: u64,
    pce_rate: Rate,
    pce_buf: Vec<(i32, i32)>,
    lp: (f32, f32),
    fm_acc: u64,
    psg_acc: u64,
    cd_acc: u64,
    cd_lba: u32,
    cd_frame: u32,
    fm_rate: Rate,
    psg_rate: Rate,
    pcm_rate: Rate,
    fm_buf: Vec<(i32, i32)>,
    psg_buf: Vec<(i32, i32)>,
    pcm_buf: Vec<(i32, i32)>,
    cd_buf: Vec<(i32, i32)>,
}

impl Audio {
    /// Samples waiting per source (FM, PSG, PCM, CD) for the others to catch up. Stays small if the rates agree; CD
    /// keeps about `SPAN` more, the filter's delay on the others.
    pub fn backlog(&self) -> [usize; 4] {
        [self.fm_buf.len(), self.psg_buf.len(), self.pcm_buf.len(), self.cd_buf.len()]
    }
}

impl Machine {
    /// The game starts a song. The PC Engine's starts too if it's wanted, or can later, while this one plays.
    pub fn song_started(&mut self, id: u8) {
        self.audio.pce_song = pce_music::same_song(id);
        self.audio.pce_now = None;
    }

    /// Plays the PC Engine version's song instead of the game's own, which goes on unheard so that nothing else changes.
    /// How loud it is now, if it is.
    fn pce_level(&mut self) -> Option<f32> {
        let playing = (0..8).any(|i| self.main_ram[main_sound::CHANNELS as usize - 0xFF0000 + i * 0x80] != 0);
        let a = &mut self.audio;
        // not one that has ended: the setting can change afterwards
        if !playing && a.pce_now != a.pce_song {
            a.pce_song = None;
        }
        let wanted = a.pce_song.filter(|_| a.pce_on);
        if let (Some(p), true) = (&mut a.pce, a.pce_now != wanted) {
            match wanted {
                Some(song) => p.play(song),
                None => p.stop(),
            }
            a.pce_now = wanted;
        }
        self.ym.unheard = 0;
        self.pcm.no_drums = false;
        if self.audio.pce.is_none() || wanted.is_none() {
            return None;
        }
        // sound effects borrow the last two FM channels
        self.ym.unheard = 0x3F;
        for (record, channel) in [(8, 4), (9, 5)] {
            if self.main_ram[main_sound::CHANNELS as usize - 0xFF0000 + record * 0x80] != 0 {
                self.ym.unheard &= !(1 << channel);
            }
        }
        self.pcm.no_drums = true;
        // the game's two volumes, in the FM chip's steps of 0.75 dB for a voice at a usual level
        let volume = |at: usize| (self.main_ram[at] >> 1) as f32 / 127.0;
        let v = volume(0x7F5E) * volume(0x7F5F);
        // the two versions' songs come out about as loud as each other as they are
        Some(10f32.powf((v - 1.0) * 100.0 * 0.75 / 20.0))
    }

    /// Runs the sound chips for one video line and mixes what is ready.
    pub fn audio_line(&mut self) {
        if !self.audio.enabled {
            return;
        }
        let level = self.pce_level();
        let a = &mut self.audio;
        if let Some(p) = a.pce.as_mut() {
            a.pce_acc += LINE_MCLK;
            while a.pce_acc >= PCE_MCLK {
                a.pce_acc -= PCE_MCLK;
                let s = level.map_or((0, 0), |v| {
                    let (l, r) = p.step();
                    ((l as f32 * v) as i32, (r as f32 * v) as i32)
                });
                if !a.discard {
                    a.pce_rate.push(MASTER_CLOCK, PCE_MCLK, false, s, &mut a.pce_buf);
                }
            }
        }
        a.fm_acc += LINE_MCLK;
        while a.fm_acc >= FM_MCLK {
            a.fm_acc -= FM_MCLK;
            let s = self.ym.sample();
            if !a.discard {
                a.fm_rate.push(MASTER_CLOCK, FM_MCLK, false, s, &mut a.fm_buf);
            }
        }
        a.psg_acc += LINE_MCLK;
        while a.psg_acc >= PSG_MCLK {
            a.psg_acc -= PSG_MCLK;
            let s = self.psg.step();
            if !a.discard {
                a.psg_rate.push(MASTER_CLOCK, PSG_MCLK, true, (s, s), &mut a.psg_buf);
            }
        }
        // PCM: the chip has already run for this line; its capture buffer holds the samples
        for &(l, r) in self.pcm.out.iter().filter(|_| !a.discard) {
            a.pcm_rate.push(SUB_CLOCK, PCM_SUB, false, (l as i32, r as i32), &mut a.pcm_buf);
        }
        self.pcm.out.clear();
        // CD audio: 588 stereo frames per sector, 75 sectors per second
        a.cd_acc += OUTPUT_RATE as u64 * LINE_MCLK;
        while a.cd_acc >= MASTER_CLOCK {
            a.cd_acc -= MASTER_CLOCK;
            let mut s = (0, 0);
            if self.cd.mode == DriveMode::Playing {
                if a.cd_lba != self.cd.play_lba {
                    a.cd_lba = self.cd.play_lba;
                    a.cd_frame = 0;
                }
                if let Some(raw) = self.disc.as_ref().and_then(|d| d.read_raw_sector(a.cd_lba)) {
                    let o = a.cd_frame.min(587) as usize * 4;
                    s = (i16::from_le_bytes([raw[o], raw[o + 1]]) as i32, i16::from_le_bytes([raw[o + 2], raw[o + 3]]) as i32);
                }
                a.cd_frame += 1;
            }
            a.cd_buf.push(s);
        }
        if a.discard {
            // started again afterwards from nothing, all four together, so they stay in step
            for r in [&mut a.fm_rate, &mut a.psg_rate, &mut a.pcm_rate, &mut a.pce_rate] {
                r.hist.clear();
                r.next = 0;
            }
            for b in [&mut a.fm_buf, &mut a.psg_buf, &mut a.pcm_buf, &mut a.cd_buf, &mut a.pce_buf] {
                b.clear();
            }
            return;
        }
        // mix what all four have
        let mut n = a.fm_buf.len().min(a.psg_buf.len()).min(a.pcm_buf.len()).min(a.cd_buf.len());
        if a.pce.is_some() {
            n = n.min(a.pce_buf.len());
        }
        for i in 0..n {
            // the main unit's sound chips go through an output filter: one pole, about 10.7 kHz, measured on the reference
            let (gl, gr) = ((a.fm_buf[i].0 + a.psg_buf[i].0) as f32, (a.fm_buf[i].1 + a.psg_buf[i].1) as f32);
            a.lp.0 += LOWPASS * (gl - a.lp.0);
            a.lp.1 += LOWPASS * (gr - a.lp.1);
            let m = a.mix;
            let (gl, gr) = if m.output_filter { a.lp } else { (gl, gr) };
            let (pl, pr) = a.pce_buf.get(i).copied().unwrap_or_default();
            let (gl, gr) = (gl + pl as f32, gr + pr as f32);
            let mut l = (gl * m.fm_psg + a.pcm_buf[i].0 as f32 * m.pcm + a.cd_buf[i].0 as f32 * m.cd) * m.master;
            let mut r = (gr * m.fm_psg + a.pcm_buf[i].1 as f32 * m.pcm + a.cd_buf[i].1 as f32 * m.cd) * m.master;
            if m.mono {
                l = (l + r) / 2.0;
                r = l;
            }
            a.out.push((l.clamp(-32768.0, 32767.0) as i16, r.clamp(-32768.0, 32767.0) as i16));
        }
        a.fm_buf.drain(..n);
        a.psg_buf.drain(..n);
        a.pcm_buf.drain(..n);
        a.cd_buf.drain(..n);
        a.pce_buf.drain(..n.min(a.pce_buf.len()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second of a sine at `hz` through a source's rate conversion: the output's RMS level against the input's.
    fn gain(clock: u64, div: u64, hz: f64) -> f64 {
        let rate = clock as f64 / div as f64;
        let n = rate as usize;
        let mut r = Rate::default();
        let mut out = Vec::new();
        for i in 0..n {
            let v = (10000.0 * (2.0 * std::f64::consts::PI * hz * i as f64 / rate).sin()) as i32;
            r.push(clock, div, false, (v, v), &mut out);
        }
        // past the start, where the filter is still filling
        let tail = &out[1000..];
        let rms = (tail.iter().map(|s| (s.0 as f64).powi(2)).sum::<f64>() / tail.len() as f64).sqrt();
        rms / (10000.0 / 2f64.sqrt())
    }

    #[test]
    fn the_audible_band_passes_and_what_would_fold_back_doesnt() {
        for (clock, div) in [(MASTER_CLOCK, FM_MCLK), (MASTER_CLOCK, PSG_MCLK)] {
            for hz in [100.0, 1000.0, 10000.0, 18000.0] {
                let g = gain(clock, div, hz);
                assert!((g - 1.0).abs() < 0.02, "{} Hz at {} Hz: {}", hz, clock / div, g);
            }
            // these would come out at 44100 - f: heard, with the old averaging. (FM can't hold more than 26.6 kHz.)
            for hz in [25000.0, 26000.0] {
                let g = gain(clock, div, hz);
                assert!(g < 0.001, "{} Hz at {} Hz: {}", hz, clock / div, g);
            }
        }
        // PCM, below the output rate: passed up to near its own Nyquist frequency
        for hz in [100.0, 1000.0, 10000.0] {
            let g = gain(SUB_CLOCK, PCM_SUB, hz);
            assert!((g - 1.0).abs() < 0.02, "PCM {} Hz: {}", hz, g);
        }
    }

    #[test]
    fn pcm_leaves_no_images() {
        // an 8 kHz tone at PCM's 32552 Hz also stands for one at 24552 Hz, which would come out at 19548 Hz
        let rate = SUB_CLOCK as f64 / PCM_SUB as f64;
        let mut r = Rate::default();
        let mut out = Vec::new();
        for i in 0..rate as usize {
            let v = (10000.0 * (2.0 * std::f64::consts::PI * 8000.0 * i as f64 / rate).sin()) as i32;
            r.push(SUB_CLOCK, PCM_SUB, false, (v, v), &mut out);
        }
        let tail = &out[1000..];
        let level = |hz: f64| {
            let w = 2.0 * std::f64::consts::PI * hz / OUTPUT_RATE as f64;
            let (c, s) = tail.iter().enumerate().fold((0.0, 0.0), |(c, s), (i, x)| (c + x.0 as f64 * (w * i as f64).cos(), s + x.0 as f64 * (w * i as f64).sin()));
            2.0 * (c * c + s * s).sqrt() / tail.len() as f64 / 10000.0
        };
        assert!((level(8000.0) - 1.0).abs() < 0.02, "8000 Hz: {}", level(8000.0));
        assert!(level(19548.0) < 0.001, "image: {}", level(19548.0));
    }

    #[test]
    fn every_source_keeps_its_exact_rate() {
        // a minute of each: exactly a minute of output, less the filter's delay, so none drifts against CD audio
        for (clock, div) in [(MASTER_CLOCK, FM_MCLK), (MASTER_CLOCK, PSG_MCLK), (SUB_CLOCK, PCM_SUB)] {
            let mut out = Vec::new();
            let n = clock * 60 / div;
            let mut total = 0;
            let mut r = Rate::default();
            for _ in 0..n {
                r.push(clock, div, false, (1, 1), &mut out);
                total += out.len();
                out.clear();
            }
            let expected = (n * OUTPUT_RATE as u64 * div / clock) as i64;
            let delay = expected - total as i64;
            assert!((SPAN - 1..=SPAN + 1).contains(&delay), "{} Hz: {} for {}", clock / div, total, expected);
            assert!(r.hist.len() <= 250, "{} Hz keeps {} samples", clock / div, r.hist.len());
        }
    }

    #[test]
    fn only_a_song_the_pc_engine_has_is_replaced() {
        let mut m = Machine::new(None);
        m.audio.pce_on = true;
        m.main_ram[0x7A00] = 0x58;
        m.song_started(0x58);
        assert_eq!(m.audio.pce_song, Some(0x8C));
        // without the disc the game's own is heard
        assert_eq!((m.pce_level(), m.ym.unheard), (None, 0));
        m.song_started(0x5A);
        assert_eq!(m.audio.pce_song, None);
        // one that ended before it was wanted isn't started late
        m.audio.pce_on = false;
        m.song_started(0x73);
        m.main_ram[0x7A00] = 0;
        m.pce_level();
        assert_eq!(m.audio.pce_song, None);
        m.song_started(0x58);
        m.power_on();
        assert_eq!(m.audio.pce_song, None);
    }
}
