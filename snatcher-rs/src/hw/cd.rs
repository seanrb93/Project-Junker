//! Native replacement for the Sega CD BIOS drive services and the CDC/CDD hardware.
//!
//! The original sub-CPU program (SP/SUBCODE) calls the BIOS through `jsr $5F22` (CDBIOS),
//! `$5F10` (wait for next BIOS tick), `$5F16` (backup RAM), and drives the CDC host registers
//! `$FF8004`/`$FF8008`/`$FF800A` directly. This module reproduces the *behaviour the game relies on*:
//! sector delivery with BCD MSF headers, DMA/host-data transfers and drive status words.

use std::collections::VecDeque;

/// Register image handed to / returned from a BIOS call (D0, D1, A0, A1 + carry).
#[derive(Clone, Copy, Debug, Default)]
pub struct BiosRegs {
    pub d0: u32,
    pub d1: u32,
    pub a0: u32,
    pub a1: u32,
    pub carry: bool,
}

/// Drive state as seen through the CDBSTAT status word (values observed on the reference, BIOS `$5AD2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveMode {
    Idle,          // $0000
    SeekRom,       // $0808, before ROM data arrives
    Reading,       // $0101
    Paused,        // $0500: ROM pause, or audio stopped by command 3
    SeekAudio,     // $0800
    Playing,       // $0100
}

const LINES_PER_SECTOR: u32 = 209;

#[derive(Clone)]
pub struct Cd {
    /// How many times faster than a real drive data is read and heads seek (1 = as on the console). Audio always plays at 1x.
    pub load_speed: u32,
    /// scanlines until the next sector is decoded
    pub latency: u32,
    // ---- data reading (ROMREADN)
    pub next_lba: u32,
    pub left: u32,
    pub reading: bool,
    /// sectors the CDC has decoded and not yet acknowledged (LBA)
    pub queue: VecDeque<u32>,
    /// sector selected by CDCREAD, being transferred
    pub current: Option<u32>,
    /// $FF8004 destination (DD2..DD0)
    pub dest: u8,
    pub dsr: bool,
    pub edt: bool,
    /// $FF800A DMA address register
    pub dma_addr: u16,
    host_stream: Vec<u8>,
    host_pos: usize,
    // ---- drive status
    pub mode: DriveMode,
    /// audio: current sector, track limits (LBA) and number
    pub play_lba: u32,
    pub track_start: u32,
    pub track_end: u32,
    pub track_no: u8,
    play_lines: u32,
    pub status_word: u16,
    pub last_cmd: u16,
    pub ticks: u64,
    pub log: Vec<String>,
}

impl Default for Cd {
    fn default() -> Self {
        Self::new()
    }
}

pub fn lba_to_bcd_msf(lba: u32) -> [u8; 4] {
    let abs = lba + 150;
    let (m, s, f) = (abs / 4500, (abs / 75) % 60, abs % 75);
    let bcd = |v: u32| (((v / 10) << 4) | (v % 10)) as u8;
    [bcd(m), bcd(s), bcd(f), 1]
}

impl Cd {
    pub fn new() -> Cd {
        Cd {
            load_speed: 1,
            latency: 0,
            next_lba: 0,
            left: 0,
            reading: false,
            queue: VecDeque::new(),
            current: None,
            dest: 0,
            dsr: false,
            edt: false,
            dma_addr: 0,
            host_stream: Vec::new(),
            host_pos: 0,
            mode: DriveMode::Idle,
            play_lba: 0,
            track_start: 0,
            track_end: 0,
            track_no: 0,
            play_lines: 0,
            status_word: 0x0000,
            last_cmd: 0,
            ticks: 0,
            log: Vec::new(),
        }
    }

    /// Whether two drive states differ in anything the game can observe (for comparison runs).
    pub fn state_differs(&self, o: &Cd) -> bool {
        self.next_lba != o.next_lba
            || self.left != o.left
            || self.reading != o.reading
            || self.queue != o.queue
            || self.current != o.current
            || self.dest != o.dest
            || self.dsr != o.dsr
            || self.edt != o.edt
            || self.dma_addr != o.dma_addr
            || self.host_pos != o.host_pos
            || self.mode != o.mode
            || self.play_lba != o.play_lba
            || self.track_no != o.track_no
            || self.latency != o.latency
    }

    /// Called once per scanline. A 1x drive delivers 75 sectors/s, one per 209 lines (262 lines at 59.92 Hz).
    /// The game relies on this pace: an instant drive lets the sub CPU end a scene while a
    /// main-CPU raster effect is still running, which real hardware never does.
    pub fn tick(&mut self) {
        self.ticks += 1;
        match self.mode {
            DriveMode::SeekAudio => {
                if self.latency > 0 {
                    self.latency -= 1;
                } else {
                    self.mode = DriveMode::Playing;
                    self.play_lines = 0;
                }
            }
            DriveMode::Playing => {
                // exactly 75 sectors per second
                self.play_lines += 75 * super::LINE_MCLK as u32;
                if self.play_lines >= super::MASTER_CLOCK as u32 {
                    self.play_lines -= super::MASTER_CLOCK as u32;
                    self.play_lba += 1;
                    if self.play_lba >= self.track_end {
                        // Command $12 plays one track: when the track number changes, the BIOS ($32A6) goes to
                        // state 3, the pause. Scenes timed by the CD wait for exactly this.
                        self.mode = DriveMode::Paused;
                    }
                }
            }
            DriveMode::SeekRom | DriveMode::Reading => {
                if !self.reading || self.left == 0 {
                    return;
                }
                if self.latency > 0 {
                    self.latency -= 1;
                    return;
                }
                self.mode = DriveMode::Reading;
                if self.queue.len() < 4 {
                    self.queue.push_back(self.next_lba);
                    self.next_lba += 1;
                    self.left -= 1;
                    self.latency = LINES_PER_SECTOR / self.load_speed;
                    if self.left == 0 {
                        // the BIOS pauses by itself after the last sector ($0500 on the reference)
                        self.reading = false;
                        self.mode = DriveMode::Paused;
                    }
                }
            }
            _ => {}
        }
    }

    /// Command $12: play one track, then pause. Seek timing is approximate.
    pub fn start_audio(&mut self, no: u8, start: u32, end: u32) {
        let dist = start.abs_diff(self.next_lba);
        self.latency = (11 + dist * 120 / 270000) * LINES_PER_SECTOR / self.load_speed;
        self.reading = false;
        self.queue.clear();
        self.track_no = no;
        self.track_start = start;
        self.track_end = end;
        self.play_lba = start;
        self.next_lba = start;
        self.mode = DriveMode::SeekAudio;
    }

    /// The 16-byte CDBSTAT block (format taken from the reference at `$5E80`).
    pub fn status_block(&self) -> [u8; 16] {
        let msf = |lba: u32, last: u8| -> [u8; 4] {
            let (m, s, f) = (lba / 4500, (lba / 75) % 60, lba % 75);
            let bcd = |v: u32| (((v / 10) << 4) | (v % 10)) as u8;
            [bcd(m), bcd(s), bcd(f), last]
        };
        let w = self.status_word().to_be_bytes();
        let bcd = |v: u8| ((v / 10) << 4) | (v % 10);
        let mut b = [0u8; 16];
        b[0] = w[0];
        b[1] = w[1];
        match self.mode {
            DriveMode::Playing => {
                b[2..8].copy_from_slice(&[3, 2, 1, 0, 0, bcd(self.track_no)]);
                b[8..12].copy_from_slice(&msf(self.play_lba + 150, 0));
                b[12..16].copy_from_slice(&msf(self.play_lba - self.track_start, 0));
            }
            DriveMode::SeekAudio | DriveMode::SeekRom => {
                b[2..8].copy_from_slice(&[2, 1, 2, 0x0F, 0xFF, 0xFF]);
                b[8..16].fill(0xFF);
            }
            _ => {
                let lba = self.next_lba;
                b[2..8].copy_from_slice(&[2, 1, 4, 2, 0, 1]);
                b[8..12].copy_from_slice(&msf(lba + 150, 4));
                b[12..16].copy_from_slice(&msf(lba, 4));
            }
        }
        b
    }

    /// ROMREADN: seek time grows with distance (*approximate*, not measured on hardware).
    pub fn start_read(&mut self, start: u32, count: u32) {
        let dist = start.abs_diff(self.next_lba);
        self.latency = (11 + dist * 120 / 270000) * LINES_PER_SECTOR / self.load_speed;
        self.next_lba = start;
        self.left = count;
        self.reading = count > 0;
        self.queue.clear();
        self.current = None;
        self.dsr = false;
        self.edt = false;
        self.mode = DriveMode::SeekRom;
    }

    /// First word of the CDBSTAT block. Values come from the BIOS writes to its status word ($5AD2)
    /// and from the observed reference state (0x0500 after ROMREADN/ROM pause).
    pub fn status_word(&self) -> u16 {
        match self.mode {
            DriveMode::Idle => 0x0000,
            DriveMode::SeekRom => 0x0808,
            DriveMode::Reading => 0x0101,
            DriveMode::Paused => 0x0500,
            DriveMode::SeekAudio => 0x0800,
            DriveMode::Playing => 0x0100,
        }
    }

    /// Host-data register ($FF8008) read, used in CPU-read destinations (DD=2/3).
    pub fn host_read16(&mut self) -> u16 {
        if self.host_pos + 1 < self.host_stream.len() {
            let w = u16::from_be_bytes([self.host_stream[self.host_pos], self.host_stream[self.host_pos + 1]]);
            self.host_pos += 2;
            if self.host_pos >= self.host_stream.len() {
                self.edt = true;
                self.dsr = false;
            }
            w
        } else {
            0
        }
    }

    pub fn reg8004(&self) -> u8 {
        (self.dest & 7) | ((self.dsr as u8) << 6) | ((self.edt as u8) << 7)
    }

    pub fn write_reg8004(&mut self, v: u8) {
        self.dest = v & 7;
    }

    pub fn stream_for(&mut self, sector: &[u8], lba: u32) {
        let mut s = Vec::with_capacity(2052);
        s.extend_from_slice(&lba_to_bcd_msf(lba));
        s.extend_from_slice(sector);
        self.host_stream = s;
        self.host_pos = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_plays_once_then_pauses() {
        let mut c = Cd::new();
        c.start_audio(2, 1000, 1010);
        for _ in 0..200_000 {
            c.tick();
            if c.mode == DriveMode::Paused {
                break;
            }
        }
        assert_eq!(c.mode, DriveMode::Paused);
        assert_eq!(c.status_word(), 0x0500);
        assert_eq!(c.play_lba, 1010);
    }
}
