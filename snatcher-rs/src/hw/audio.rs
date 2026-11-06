//! Mixes FM, PSG, PCM and CD audio to one 44100 Hz stereo stream. The chips run once per video line.
//!
//! All rates are exact ratios of their clocks. A source that ran even slightly fast would pile up behind the
//! others and be heard later and later, since a sample only goes out when all four have one for it.

use super::cd::DriveMode;
use super::{LINE_MCLK, MASTER_CLOCK, Machine, SUB_CLOCK};

pub const OUTPUT_RATE: u32 = 44100;
/// master clocks per FM sample (144 main-CPU clocks) and per PSG step (16 PSG clocks)
const FM_MCLK: u64 = 144 * 7;
const PSG_MCLK: u64 = 16 * 15;
/// sub clocks per PCM sample
const PCM_SUB: u64 = 384;

const LOWPASS: f32 = 0.782;

/// A source at the rate `clock / div`, converted to the output rate by averaging (down) or interpolation (up).
#[derive(Clone, Default)]
struct Rate {
    frac: u64,
    sum: (i64, i64),
    n: i64,
    last: (i32, i32),
}

impl Rate {
    /// Takes one input sample; pushes the output samples it completes.
    fn push(&mut self, clock: u64, div: u64, s: (i32, i32), out: &mut Vec<(i32, i32)>) {
        self.sum.0 += s.0 as i64;
        self.sum.1 += s.1 as i64;
        self.n += 1;
        self.frac += OUTPUT_RATE as u64 * div;
        while self.frac >= clock {
            self.frac -= clock;
            if self.n > 0 {
                self.last = ((self.sum.0 / self.n) as i32, (self.sum.1 / self.n) as i32);
                self.sum = (0, 0);
                self.n = 0;
                out.push(self.last);
            } else {
                // upsampling: halfway to this sample
                out.push(((self.last.0 + s.0) / 2, (self.last.1 + s.1) / 2));
                self.last = s;
            }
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
    /// Samples waiting per source (FM, PSG, PCM, CD) for the others to catch up. Stays small if the rates agree.
    pub fn backlog(&self) -> [usize; 4] {
        [self.fm_buf.len(), self.psg_buf.len(), self.pcm_buf.len(), self.cd_buf.len()]
    }
}

impl Machine {
    /// Runs the sound chips for one video line and mixes what is ready.
    pub fn audio_line(&mut self) {
        if !self.audio.enabled {
            return;
        }
        let a = &mut self.audio;
        a.fm_acc += LINE_MCLK;
        while a.fm_acc >= FM_MCLK {
            a.fm_acc -= FM_MCLK;
            let s = self.ym.sample();
            a.fm_rate.push(MASTER_CLOCK, FM_MCLK, s, &mut a.fm_buf);
        }
        a.psg_acc += LINE_MCLK;
        while a.psg_acc >= PSG_MCLK {
            a.psg_acc -= PSG_MCLK;
            let s = self.psg.step();
            a.psg_rate.push(MASTER_CLOCK, PSG_MCLK, (s, s), &mut a.psg_buf);
        }
        // PCM: the chip has already run for this line; its capture buffer holds the samples
        for &(l, r) in self.pcm.out.iter() {
            a.pcm_rate.push(SUB_CLOCK, PCM_SUB, (l as i32, r as i32), &mut a.pcm_buf);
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
        // mix what all four have
        let n = a.fm_buf.len().min(a.psg_buf.len()).min(a.pcm_buf.len()).min(a.cd_buf.len());
        for i in 0..n {
            // the main unit's sound chips go through an output filter: one pole, about 10.7 kHz, measured on the reference
            let (gl, gr) = ((a.fm_buf[i].0 + a.psg_buf[i].0) as f32, (a.fm_buf[i].1 + a.psg_buf[i].1) as f32);
            a.lp.0 += LOWPASS * (gl - a.lp.0);
            a.lp.1 += LOWPASS * (gr - a.lp.1);
            let m = a.mix;
            let (gl, gr) = if m.output_filter { a.lp } else { (gl, gr) };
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
    }
}
