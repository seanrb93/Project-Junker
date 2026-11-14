//! Disc image access: BIN/CUE parsing and ISO9660 file lookup.
//!
//! The port never ships game data: it reads the user's own `Snatcher (USA).cue/.bin`.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const RAW_SECTOR: usize = 2352;
pub const DATA_SECTOR: usize = 2048;

#[derive(Debug, Clone)]
pub struct Track {
    pub number: u8,
    pub is_audio: bool,
    /// Absolute sector of INDEX 01 (LBA, where LBA 0 is the first sector of the image file).
    pub start_lba: u32,
    /// Sector of INDEX 00 (pregap start) if present.
    pub pregap_lba: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct IsoEntry {
    pub lba: u32,
    pub size: u32,
    pub is_dir: bool,
}

pub struct Disc {
    data: Image,
    pub tracks: Vec<Track>,
    pub total_sectors: u32,
    files: HashMap<String, IsoEntry>,
}

fn msf_to_lba(m: u32, s: u32, f: u32) -> u32 {
    (m * 60 + s) * 75 + f
}

/// The disc image, mapped into memory: opening it costs nothing, and only what the game reads gets loaded.
struct Image {
    ptr: *const u8,
    len: usize,
}

// read-only mapping, never unmapped
unsafe impl Send for Image {}
unsafe impl Sync for Image {}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileMappingW(file: *mut std::ffi::c_void, attrs: *mut std::ffi::c_void, protect: u32, hi: u32, lo: u32, name: *const u16) -> *mut std::ffi::c_void;
    fn MapViewOfFile(map: *mut std::ffi::c_void, access: u32, hi: u32, lo: u32, bytes: usize) -> *const u8;
}

#[cfg(unix)]
unsafe extern "C" {
    fn mmap(addr: *mut std::ffi::c_void, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut std::ffi::c_void;
}

impl Image {
    #[cfg(unix)]
    fn open(path: &Path) -> io::Result<Image> {
        use std::os::fd::AsRawFd;
        const PROT_READ: i32 = 1;
        const MAP_PRIVATE: i32 = 2;
        let f = fs::File::open(path)?;
        let len = f.metadata()?.len() as usize;
        // the mapping outlives the file descriptor
        let ptr = unsafe { mmap(std::ptr::null_mut(), len, PROT_READ, MAP_PRIVATE, f.as_raw_fd(), 0) };
        if ptr as isize == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(Image { ptr: ptr as *const u8, len })
    }

    #[cfg(windows)]
    fn open(path: &Path) -> io::Result<Image> {
        use std::os::windows::io::AsRawHandle;
        const PAGE_READONLY: u32 = 2;
        const FILE_MAP_READ: u32 = 4;
        let f = fs::File::open(path)?;
        let len = f.metadata()?.len() as usize;
        let ptr = unsafe {
            let map = CreateFileMappingW(f.as_raw_handle() as *mut _, std::ptr::null_mut(), PAGE_READONLY, 0, 0, std::ptr::null());
            if map.is_null() {
                return Err(io::Error::last_os_error());
            }
            MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0)
        };
        if ptr.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Image { ptr, len })
    }
}

impl std::ops::Deref for Image {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Disc {
    pub fn open(cue: &Path) -> io::Result<Disc> {
        let text = fs::read_to_string(cue)?;
        let mut bin: Option<PathBuf> = None;
        let mut tracks: Vec<Track> = Vec::new();
        for line in text.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("FILE ") {
                let name = rest.split('"').nth(1).unwrap_or("");
                bin = Some(cue.parent().unwrap_or(Path::new(".")).join(name));
            } else if let Some(rest) = t.strip_prefix("TRACK ") {
                let mut it = rest.split_whitespace();
                let number: u8 = it.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                let ty = it.next().unwrap_or("");
                tracks.push(Track { number, is_audio: ty == "AUDIO", start_lba: 0, pregap_lba: None });
            } else if let Some(rest) = t.strip_prefix("INDEX ") {
                let mut it = rest.split_whitespace();
                let idx: u32 = it.next().and_then(|n| n.parse().ok()).unwrap_or(1);
                let msf: Vec<u32> = it.next().unwrap_or("0:0:0").split(':').filter_map(|v| v.parse().ok()).collect();
                if msf.len() == 3 {
                    let lba = msf_to_lba(msf[0], msf[1], msf[2]);
                    if let Some(tr) = tracks.last_mut() {
                        if idx == 1 {
                            tr.start_lba = lba;
                        } else if idx == 0 {
                            tr.pregap_lba = Some(lba);
                        }
                    }
                }
            }
        }
        let bin = bin.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "cue has no FILE"))?;
        let data = Image::open(&bin)?;
        let total_sectors = (data.len() / RAW_SECTOR) as u32;
        let mut d = Disc { data, tracks, total_sectors, files: HashMap::new() };
        d.parse_iso()?;
        Ok(d)
    }

    /// 2048-byte user data of a MODE1 sector in the data track.
    pub fn read_data_sector(&self, lba: u32) -> Option<&[u8]> {
        let o = lba as usize * RAW_SECTOR + 16;
        self.data.get(o..o + DATA_SECTOR)
    }

    /// Raw 2352-byte sector (CD-DA PCM for audio tracks).
    pub fn read_raw_sector(&self, lba: u32) -> Option<&[u8]> {
        let o = lba as usize * RAW_SECTOR;
        self.data.get(o..o + RAW_SECTOR)
    }

    pub fn file(&self, name: &str) -> Option<&IsoEntry> {
        self.files.get(&name.to_ascii_uppercase())
    }

    pub fn read_file(&self, name: &str) -> Option<Vec<u8>> {
        let e = self.file(name)?;
        let mut out = Vec::with_capacity(e.size as usize);
        for i in 0..e.size.div_ceil(2048) {
            out.extend_from_slice(self.read_data_sector(e.lba + i)?);
        }
        out.truncate(e.size as usize);
        Some(out)
    }

    /// The 32 KiB system area (sectors 0..16): disc header, IP and SP.
    pub fn system_area(&self) -> Vec<u8> {
        (0..16).flat_map(|s| self.read_data_sector(s).unwrap().to_vec()).collect()
    }

    fn parse_iso(&mut self) -> io::Result<()> {
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "bad ISO9660");
        let pvd = self.read_data_sector(16).ok_or_else(bad)?.to_vec();
        if &pvd[1..6] != b"CD001" {
            return Err(bad());
        }
        let root = &pvd[156..190];
        let (lba, len) = (le32(&root[2..6]), le32(&root[10..14]));
        let mut stack = vec![(lba, len, String::new())];
        while let Some((lba, len, path)) = stack.pop() {
            let mut buf = Vec::new();
            for i in 0..len.div_ceil(2048) {
                buf.extend_from_slice(self.read_data_sector(lba + i).ok_or_else(bad)?);
            }
            let mut p = 0usize;
            while p < len as usize {
                let l = buf[p] as usize;
                if l == 0 {
                    p = (p / 2048 + 1) * 2048;
                    continue;
                }
                let rec = &buf[p..p + l];
                p += l;
                let nl = rec[32] as usize;
                let nm = &rec[33..33 + nl];
                if nm == [0] || nm == [1] {
                    continue;
                }
                let mut name = String::from_utf8_lossy(nm).to_string();
                if let Some(i) = name.find(';') {
                    name.truncate(i);
                }
                let full = format!("{}/{}", path, name).to_ascii_uppercase();
                let e = IsoEntry { lba: le32(&rec[2..6]), size: le32(&rec[10..14]), is_dir: rec[25] & 2 != 0 };
                if e.is_dir {
                    stack.push((e.lba, e.size, full.clone()));
                }
                self.files.insert(full.trim_start_matches('/').to_string(), e.clone());
                self.files.insert(full, e);
            }
        }
        Ok(())
    }
}

fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}
