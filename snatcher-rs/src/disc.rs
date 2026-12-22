//! Disc image access: BIN/CUE or CHD, and ISO9660 file lookup.
//!
//! The port never ships game data: it reads the user's own `Snatcher (USA).cue/.bin`, or the same disc as a CHD
//! (MAME's compressed format, as `chdman createcd` makes it).

use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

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
    data: Source,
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

// a read-only mapping
unsafe impl Send for Image {}
unsafe impl Sync for Image {}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileMappingW(file: *mut std::ffi::c_void, attrs: *mut std::ffi::c_void, protect: u32, hi: u32, lo: u32, name: *const u16) -> *mut std::ffi::c_void;
    fn MapViewOfFile(map: *mut std::ffi::c_void, access: u32, hi: u32, lo: u32, bytes: usize) -> *const u8;
    fn UnmapViewOfFile(ptr: *const u8) -> i32;
    fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
}

#[cfg(unix)]
unsafe extern "C" {
    fn mmap(addr: *mut std::ffi::c_void, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut std::ffi::c_void;
    fn munmap(addr: *mut std::ffi::c_void, len: usize) -> i32;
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
            let ptr = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
            // the view keeps the mapping
            CloseHandle(map);
            ptr
        };
        if ptr.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Image { ptr, len })
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: mapped by `open`, whole
        #[cfg(unix)]
        unsafe {
            munmap(self.ptr as *mut _, self.len)
        };
        #[cfg(windows)]
        unsafe {
            UnmapViewOfFile(self.ptr)
        };
    }
}

impl std::ops::Deref for Image {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

/// The disc images in `dir`: any `.cue` (with its `.bin`) first, then any `.chd`.
pub fn find_images(dir: &Path) -> Vec<PathBuf> {
    let files: Vec<PathBuf> = fs::read_dir(dir).map(|d| d.flatten().map(|f| f.path()).collect()).unwrap_or_default();
    let with = |ext: &'static str| files.iter().filter(move |p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext))).cloned();
    with("cue").chain(with("chd")).collect()
}

/// The files a `.cue` names, in order.
pub fn files_in_cue(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| l.trim().strip_prefix("FILE ")?.split('"').nth(1).map(String::from)).collect()
}

/// Where the sectors come from.
enum Source {
    /// the `.bin`s, mapped into memory, one after the other: often one, or one a track. Sector n of each is at n * 2352
    Bin(Vec<Image>),
    Chd(Mutex<ChdImage>),
}

/// A CHD: the disc in hunks of whole frames (2352 bytes of sector and 96 of subcode), compressed one hunk at a time.
/// Each track starts on a multiple of four frames; its pregap is stored when its type starts with V.
struct ChdImage {
    chd: chd::Chd<io::BufReader<fs::File>>,
    tracks: Vec<ChdTrack>,
    hunk_bytes: usize,
    compressed: Vec<u8>,
    /// the hunks read last, newest first
    cache: Vec<(u32, Vec<u8>)>,
}

/// A track's frames: where they start on the disc (as the `.bin` numbers sectors) and in the CHD.
#[derive(Debug, Clone, PartialEq)]
struct ChdTrack {
    first_lba: u32,
    frames: u32,
    first_frame: u32,
    audio: bool,
    /// 2352-byte sectors with the header (MODE1_RAW, AUDIO); otherwise 2048 bytes of data alone (MODE1)
    raw: bool,
}

const CHD_FRAME: usize = 2352 + 96;
const CHD_CACHE: usize = 4;

/// The tracks from a CHD's track metadata, `CHT2` (or the older `CHTR`): text such as
/// `TRACK:2 TYPE:AUDIO SUBTYPE:NONE FRAMES:1234 PREGAP:150 PGTYPE:VAUDIO PGSUB:RW POSTGAP:0`.
fn chd_tracks(entries: &[String]) -> Option<(Vec<Track>, Vec<ChdTrack>)> {
    let mut found: Vec<(u8, String, u32, u32, bool)> = Vec::new();
    for e in entries {
        let field = |name: &str| {
            e.split_whitespace().find_map(|f| f.strip_prefix(name).and_then(|v| v.strip_prefix(':'))).map(|v| v.trim_end_matches('\0').to_string())
        };
        let number: u8 = field("TRACK")?.parse().ok()?;
        let kind = field("TYPE")?;
        let frames: u32 = field("FRAMES")?.parse().ok()?;
        let pregap: u32 = field("PREGAP").and_then(|v| v.parse().ok()).unwrap_or(0);
        // a pregap whose type starts with V is in the CHD; otherwise it was never on the image
        let stored = field("PGTYPE").is_some_and(|t| t.starts_with('V'));
        found.push((number, kind, frames, pregap, stored));
    }
    found.sort_by_key(|t| t.0);
    let (mut lba, mut frame) = (0u32, 0u32);
    let (mut tracks, mut layout) = (Vec::new(), Vec::new());
    for (number, kind, frames, pregap, stored) in found {
        let audio = kind == "AUDIO";
        let pregap = if stored { pregap.min(frames) } else { 0 };
        tracks.push(Track { number, is_audio: audio, start_lba: lba + pregap, pregap_lba: (pregap > 0).then_some(lba) });
        layout.push(ChdTrack { first_lba: lba, frames, first_frame: frame, audio, raw: audio || kind.ends_with("_RAW") });
        lba += frames;
        frame += frames.div_ceil(4) * 4;
    }
    (!tracks.is_empty()).then_some((tracks, layout))
}

impl ChdImage {
    fn open(path: &Path) -> io::Result<(ChdImage, Vec<Track>)> {
        let bad = |e: chd::Error| io::Error::new(io::ErrorKind::InvalidData, format!("CHD: {e}"));
        let f = io::BufReader::new(fs::File::open(path)?);
        let mut chd = chd::Chd::open(f, None).map_err(bad)?;
        let hunk_bytes = chd.header().hunk_size() as usize;
        if hunk_bytes == 0 || hunk_bytes % CHD_FRAME != 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "CHD isn't a CD"));
        }
        let metadata: Vec<chd::metadata::Metadata> = chd.metadata_refs().try_into().map_err(bad)?;
        let cht2 = u32::from_be_bytes(*b"CHT2");
        let chtr = u32::from_be_bytes(*b"CHTR");
        let entries: Vec<String> = metadata.iter().filter(|m| m.metatag == cht2 || m.metatag == chtr).map(|m| String::from_utf8_lossy(&m.value).into_owned()).collect();
        let (tracks, layout) = chd_tracks(&entries).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "CHD has no CD track list"))?;
        Ok((ChdImage { chd, tracks: layout, hunk_bytes, compressed: Vec::new(), cache: Vec::new() }, tracks))
    }

    fn total_sectors(&self) -> u32 {
        self.tracks.last().map_or(0, |t| t.first_lba + t.frames)
    }

    /// The 2352 bytes of sector `lba` as a `.bin` has them: audio in little-endian samples (a CHD keeps them
    /// big-endian), and a data track's 2048 bytes at 16 when only those are stored.
    fn sector(&mut self, lba: u32) -> Option<Vec<u8>> {
        let t = self.tracks.iter().find(|t| lba >= t.first_lba && lba < t.first_lba + t.frames)?.clone();
        let at = (t.first_frame + lba - t.first_lba) as usize * CHD_FRAME;
        let (hunk, offset) = ((at / self.hunk_bytes) as u32, at % self.hunk_bytes);
        let i = match self.cache.iter().position(|c| c.0 == hunk) {
            Some(i) => i,
            None => {
                let mut buf = vec![0u8; self.hunk_bytes];
                self.chd.hunk(hunk).ok()?.read_hunk_in(&mut self.compressed, &mut buf).ok()?;
                self.cache.insert(0, (hunk, buf));
                self.cache.truncate(CHD_CACHE);
                0
            }
        };
        let frame = &self.cache[i].1[offset..offset + 2352];
        let mut out = vec![0u8; 2352];
        if t.raw {
            out.copy_from_slice(frame);
        } else {
            out[16..16 + DATA_SECTOR].copy_from_slice(&frame[..DATA_SECTOR]);
        }
        if t.audio {
            for s in out.chunks_exact_mut(2) {
                s.swap(0, 1);
            }
        }
        Some(out)
    }
}

impl Disc {
    /// The disc from a `.cue` (with its `.bin`) or a `.chd`.
    pub fn open(path: &Path) -> io::Result<Disc> {
        if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("chd")) {
            let (image, tracks) = ChdImage::open(path)?;
            let total_sectors = image.total_sectors();
            let mut d = Disc { data: Source::Chd(Mutex::new(image)), tracks, total_sectors, files: HashMap::new() };
            d.parse_iso()?;
            return Ok(d);
        }
        let cue = path;
        let text = fs::read_to_string(cue)?;
        let mut bins: Vec<Image> = Vec::new();
        let sectors = |bins: &[Image]| bins.iter().map(|b| (b.len() / RAW_SECTOR) as u32).sum::<u32>();
        // the tracks' positions count from the start of the file they're in
        let mut base = 0;
        let mut tracks: Vec<Track> = Vec::new();
        for line in text.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("FILE ") {
                let name = rest.split('"').nth(1).unwrap_or("");
                // compressed tracks would play as noise
                if !rest.trim_end().to_ascii_uppercase().ends_with("BINARY") {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{name} isn't a BINARY file in the .cue")));
                }
                base = sectors(&bins);
                bins.push(Image::open(&cue.parent().unwrap_or(Path::new(".")).join(name))?);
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
                    let lba = base + msf_to_lba(msf[0], msf[1], msf[2]);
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
        if bins.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "cue has no FILE"));
        }
        let total_sectors = sectors(&bins);
        let mut d = Disc { data: Source::Bin(bins), tracks, total_sectors, files: HashMap::new() };
        d.parse_iso()?;
        Ok(d)
    }

    /// 2048-byte user data of a MODE1 sector in the data track.
    pub fn read_data_sector(&self, lba: u32) -> Option<Cow<'_, [u8]>> {
        Some(match self.read_raw_sector(lba)? {
            Cow::Borrowed(s) => Cow::Borrowed(&s[16..16 + DATA_SECTOR]),
            Cow::Owned(s) => Cow::Owned(s[16..16 + DATA_SECTOR].to_vec()),
        })
    }

    /// Raw 2352-byte sector (CD-DA PCM for audio tracks, little-endian samples).
    pub fn read_raw_sector(&self, lba: u32) -> Option<Cow<'_, [u8]>> {
        match &self.data {
            Source::Bin(images) => {
                let mut o = lba as usize;
                for image in images {
                    let n = image.len() / RAW_SECTOR;
                    if o < n {
                        return Some(Cow::Borrowed(&image[o * RAW_SECTOR..][..RAW_SECTOR]));
                    }
                    o -= n;
                }
                None
            }
            Source::Chd(image) => image.lock().ok()?.sector(lba).map(Cow::Owned),
        }
    }

    pub fn file(&self, name: &str) -> Option<&IsoEntry> {
        self.files.get(&name.to_ascii_uppercase())
    }

    pub fn read_file(&self, name: &str) -> Option<Vec<u8>> {
        let e = self.file(name)?;
        let mut out = Vec::with_capacity(e.size as usize);
        for i in 0..e.size.div_ceil(2048) {
            out.extend_from_slice(&self.read_data_sector(e.lba + i)?);
        }
        out.truncate(e.size as usize);
        Some(out)
    }

    /// Whether this is the disc the port is made from, by the product number in its header.
    pub fn is_snatcher_usa(&self) -> bool {
        self.read_data_sector(0).is_some_and(|s| s[0x180..0x190].starts_with(b"GM T-95035 -00"))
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
                buf.extend_from_slice(&self.read_data_sector(lba + i).ok_or_else(bad)?);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cue_is_found_first_then_a_chd() {
        let dir = std::env::temp_dir().join(format!("snatcher_find_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(find_images(&dir).is_empty());
        fs::write(dir.join("Disc.CHD"), b"").unwrap();
        assert_eq!(find_images(&dir), [dir.join("Disc.CHD")]);
        fs::write(dir.join("Disc.cue"), b"").unwrap();
        assert_eq!(find_images(&dir), [dir.join("Disc.cue"), dir.join("Disc.CHD")]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn chd_tracks_line_up_as_the_cue_numbers_them() {
        let entries = [
            "TRACK:1 TYPE:MODE1_RAW SUBTYPE:NONE FRAMES:1001 PREGAP:0 PGTYPE:MODE1 PGSUB:RW POSTGAP:0\0".to_string(),
            "TRACK:3 TYPE:AUDIO SUBTYPE:NONE FRAMES:300 PREGAP:150 PGTYPE:VAUDIO PGSUB:RW POSTGAP:0".to_string(),
            "TRACK:2 TYPE:AUDIO SUBTYPE:NONE FRAMES:500 PREGAP:150 PGTYPE:VAUDIO PGSUB:RW POSTGAP:0".to_string(),
            "TRACK:4 TYPE:AUDIO SUBTYPE:NONE FRAMES:10 PREGAP:2 PGTYPE:AUDIO PGSUB:RW POSTGAP:0".to_string(),
        ];
        let (tracks, layout) = chd_tracks(&entries).unwrap();
        let starts: Vec<(u8, u32, Option<u32>)> = tracks.iter().map(|t| (t.number, t.start_lba, t.pregap_lba)).collect();
        // track 2's pregap is stored, so it's in the sectors; track 4's isn't
        assert_eq!(starts, [(1, 0, None), (2, 1151, Some(1001)), (3, 1651, Some(1501)), (4, 1801, None)]);
        // in the CHD each track starts on a multiple of four frames
        assert_eq!(layout.iter().map(|t| t.first_frame).collect::<Vec<_>>(), [0, 1004, 1504, 1804]);
        assert!(layout[0].raw && !layout[0].audio && layout[1].audio);
    }
}
