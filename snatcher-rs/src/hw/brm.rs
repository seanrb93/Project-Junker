//! Native replacement for the BIOS backup-RAM manager (BRM).
//!
//! The real BIOS keeps files in battery RAM with a Reed-Solomon coded layout ($FE0000 odd bytes on
//! the sub side). The game only ever goes through the BRM entry points, so this models the API
//! contract read from the BIOS code (sub BIOS $443A..$53F0) rather than the on-chip byte layout:
//! a directory of named files and the same free-block accounting.
//!
//!   0 BRMINIT  1 BRMSTAT  2 BRMSERCH  3 BRMREAD  4 BRMWRITE  5 BRMDEL  6 BRMFORMAT  7 BRMDIR  8 BRMVERIFY
//!
//! A file with flag != 0 is ECC protected: each 0x40-byte block carries 0x20 bytes of data.

use super::cd::BiosRegs;
use super::Machine;

/// Free block count of a freshly formatted 8 KiB internal RAM (BIOS constant $7D at $538E).
pub const INTERNAL_BLOCKS: u16 = 0x7D;

#[derive(Clone, Debug)]
pub struct BrmFile {
    pub name: [u8; 11],
    pub flag: u8,
    pub start: u16,
    pub blocks: u16,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct BrmStore {
    pub files: Vec<BrmFile>,
    pub free: i16,
    /// the slot the last automatic save went to, and a hash of what it wrote. If the player has saved there since, the
    /// hash won't match and the slot is theirs. Kept after the files, where earlier builds don't look.
    pub auto_mark: Option<([u8; 11], u64)>,
}

/// FNV-1a.
fn hash(d: &[u8]) -> u64 {
    d.iter().fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01B3))
}

impl Default for BrmStore {
    fn default() -> Self {
        BrmStore { files: Vec::new(), free: INTERNAL_BLOCKS as i16, auto_mark: None }
    }
}

fn block_bytes(flag: u8) -> usize {
    if flag != 0 {
        0x20
    } else {
        0x40
    }
}

impl BrmStore {
    /// The store as a file: free blocks, file count, then each file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut o = Vec::new();
        o.extend_from_slice(b"SNATCHERBRM1");
        o.extend_from_slice(&self.free.to_le_bytes());
        o.extend_from_slice(&(self.files.len() as u16).to_le_bytes());
        for f in &self.files {
            o.extend_from_slice(&f.name);
            o.push(f.flag);
            o.extend_from_slice(&f.start.to_le_bytes());
            o.extend_from_slice(&f.blocks.to_le_bytes());
            o.extend_from_slice(&(f.data.len() as u32).to_le_bytes());
            o.extend_from_slice(&f.data);
        }
        if let Some((name, h)) = &self.auto_mark {
            o.extend_from_slice(b"AUTO");
            o.extend_from_slice(name);
            o.extend_from_slice(&h.to_le_bytes());
        }
        o
    }

    /// Takes the contents written by `to_bytes`; keeps the store as it is if they don't parse.
    pub fn load_bytes(&mut self, d: &[u8]) {
        fn parse(d: &[u8]) -> Option<BrmStore> {
            let d = d.strip_prefix(b"SNATCHERBRM1")?;
            let free = i16::from_le_bytes(d.get(0..2)?.try_into().ok()?);
            let n = u16::from_le_bytes(d.get(2..4)?.try_into().ok()?);
            let mut p = 4;
            let mut files = Vec::new();
            for _ in 0..n {
                let name: [u8; 11] = d.get(p..p + 11)?.try_into().ok()?;
                let flag = *d.get(p + 11)?;
                let start = u16::from_le_bytes(d.get(p + 12..p + 14)?.try_into().ok()?);
                let blocks = u16::from_le_bytes(d.get(p + 14..p + 16)?.try_into().ok()?);
                let len = u32::from_le_bytes(d.get(p + 16..p + 20)?.try_into().ok()?) as usize;
                let data = d.get(p + 20..p + 20 + len)?.to_vec();
                p += 20 + len;
                files.push(BrmFile { name, flag, start, blocks, data });
            }
            let auto_mark = d.get(p..p + 23).filter(|t| t.starts_with(b"AUTO")).map(|t| {
                let name: [u8; 11] = t[4..15].try_into().unwrap();
                (name, u64::from_le_bytes(t[15..23].try_into().unwrap()))
            });
            Some(BrmStore { files, free, auto_mark })
        }
        if let Some(s) = parse(d) {
            *self = s;
        }
    }

    /// Whether saving to this choice of slot would replace a save the player made.
    pub fn auto_save_overwrites(&self, choice: u8) -> bool {
        if !(1..=4).contains(&choice) {
            return false;
        }
        let mut n = *b"SNATCHER_00";
        n[10] = b'0' + choice;
        let own = self.auto_mark.as_ref().is_some_and(|(m, h)| *m == n && self.find(&n).is_some_and(|i| hash(&self.files[i].data) == *h));
        self.find(&n).is_some() && !own
    }

    /// Where an automatic save may go. `choice` 1 to 4 is that slot, whatever's in it: the player chose it, and the settings
    /// said what it would replace. 0 is the slot it wrote last or otherwise the last one free, and never touches the player's.
    pub fn auto_save_slot(&self, choice: u8) -> Option<usize> {
        const BLOCKS_WITH_DIRECTORY: i16 = 15;
        let name = |slot: usize| {
            let mut n = *b"SNATCHER_00";
            n[10] = b'1' + slot as u8;
            n
        };
        let own = |slot: usize| {
            let n = name(slot);
            self.auto_mark.as_ref().is_some_and(|(m, h)| *m == n && self.find(&n).is_some_and(|i| hash(&self.files[i].data) == *h))
        };
        let free = |slot: usize| self.find(&name(slot)).is_none() && self.free >= BLOCKS_WITH_DIRECTORY;
        if (1..=4).contains(&choice) {
            let slot = choice as usize - 1;
            return (self.find(&name(slot)).is_some() || free(slot)).then_some(slot);
        }
        (0..4).find(|&s| own(s)).or_else(|| (0..4).rev().find(|&s| free(s)))
    }

    /// Writes an automatic save to a slot, laid out just as the game's own save leaves one.
    pub fn write_auto_save(&mut self, slot: usize, data: Vec<u8>) {
        let mut name = *b"SNATCHER_00";
        name[10] = b'1' + slot as u8;
        self.auto_mark = Some((name, hash(&data)));
        match self.find(&name) {
            // last, as the game's own save leaves it
            Some(i) => {
                let mut f = self.files.remove(i);
                f.data = data;
                self.files.push(f);
            }
            None => self.add(BrmFile { name, flag: 0xFF, start: 0, blocks: 0xE, data }),
        }
    }

    /// The slot (0 to 3) saved to last: a save goes after the other files.
    pub fn latest_save(&self) -> Option<usize> {
        self.files.iter().rev().find_map(|f| match f.name {
            [b'S', b'N', b'A', b'T', b'C', b'H', b'E', b'R', b'_', b'0', d @ b'1'..=b'4'] => Some((d - b'1') as usize),
            _ => None,
        })
    }

    fn find(&self, name: &[u8; 11]) -> Option<usize> {
        self.files.iter().position(|f| &f.name == name)
    }

    /// BIOS $51B2 with D0=0: one more directory block is charged for every second file.
    fn add(&mut self, mut f: BrmFile) {
        f.start = self.files.last().map(|l| l.start + l.blocks).unwrap_or(1);
        self.free -= f.blocks as i16;
        self.files.push(f);
        if self.files.len() % 2 == 0 {
            self.free -= 1;
        }
    }

    /// BIOS $4902: following files move down so the data area stays contiguous.
    fn remove(&mut self, i: usize) {
        if self.files.len() % 2 == 0 {
            self.free += 1;
        }
        let f = self.files.remove(i);
        self.free += f.blocks as i16;
        for g in self.files[i..].iter_mut() {
            g.start -= f.blocks;
        }
    }
}

impl Machine {
    fn brm_name(&mut self, a: u32) -> [u8; 11] {
        let mut n = [0u8; 11];
        for (i, b) in n.iter_mut().enumerate() {
            *b = self.sub_read8(a + i as u32);
        }
        n
    }

    /// `jsr $5F16`, D0.w = function.
    pub fn bios_brm_sub(&mut self, r: &mut BiosRegs) {
        let id = r.d0 as u16;
        r.carry = false;
        match id {
            0 => {
                // formatted RAM: volume name copied to (A1), D0 = address-space size >> 13
                for (i, b) in b"___________\0".iter().enumerate() {
                    self.sub_write8(r.a1 + i as u32, *b);
                }
                r.d0 = 0x4000 >> 13;
            }
            1 => {
                for (i, b) in b"___________\0".iter().enumerate() {
                    self.sub_write8(r.a1 + i as u32, *b);
                }
                r.d0 = self.brm.free.max(0) as u32;
                r.d1 = self.brm.files.len() as u32;
            }
            2 => {
                let n = self.brm_name(r.a0);
                match self.brm.find(&n) {
                    Some(i) => {
                        r.d0 = self.brm.files[i].blocks as u32;
                        r.d1 = (r.d1 & !0xFF) | self.brm.files[i].flag as u32;
                    }
                    None => r.carry = true,
                }
            }
            3 => {
                let n = self.brm_name(r.a0);
                match self.brm.find(&n) {
                    Some(i) => {
                        let f = self.brm.files[i].clone();
                        for (k, b) in f.data.iter().enumerate() {
                            self.sub_write8(r.a1 + k as u32, *b);
                        }
                        r.d0 = f.blocks as u32;
                        r.d1 = (r.d1 & !0xFF) | f.flag as u32;
                    }
                    None => r.carry = true,
                }
            }
            4 => {
                let name = self.brm_name(r.a0);
                let flag = self.sub_read8(r.a0 + 0xB);
                let blocks = self.sub_read16(r.a0 + 0xC);
                let existing = self.brm.find(&name);
                let avail = self.brm.free + existing.map(|i| self.brm.files[i].blocks as i16).unwrap_or(0);
                if blocks as i16 <= 0 || avail < blocks as i16 {
                    r.carry = true;
                    return;
                }
                if let Some(i) = existing {
                    self.brm.remove(i);
                }
                let mut data = vec![0u8; blocks as usize * block_bytes(flag)];
                for (k, b) in data.iter_mut().enumerate() {
                    *b = self.sub_read8(r.a1 + k as u32);
                }
                self.brm.add(BrmFile { name, flag, start: 0, blocks, data });
            }
            5 => {
                let n = self.brm_name(r.a0);
                match self.brm.find(&n) {
                    Some(i) => self.brm.remove(i),
                    None => r.carry = true,
                }
            }
            6 => self.brm = BrmStore::default(),
            7 => {
                // A0 = pattern ('*' ends it), D1.hi = entries to skip, D1.lo = capacity of (A1)
                let pat = self.brm_name(r.a0);
                let plen = pat.iter().position(|&c| c == b'*').unwrap_or(11);
                let mut skip = (r.d1 >> 16) as u16 as i16;
                let mut room = r.d1 as u16 as i16;
                let mut out = r.a1;
                for f in self.brm.files.clone().iter().rev() {
                    if f.name[..plen] != pat[..plen] {
                        continue;
                    }
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    if room <= 0 {
                        r.carry = true;
                        return;
                    }
                    for (k, b) in f.name.iter().enumerate() {
                        self.sub_write8(out + k as u32, *b);
                    }
                    self.sub_write8(out + 0xB, f.flag);
                    self.sub_write16(out + 0xC, f.start);
                    self.sub_write16(out + 0xE, f.blocks);
                    out += 0x10;
                    room -= 1;
                }
            }
            8 => {
                let n = self.brm_name(r.a0);
                match self.brm.find(&n) {
                    None => {
                        r.d0 = 0;
                        r.carry = true;
                    }
                    Some(i) => {
                        let d = self.brm.files[i].data.clone();
                        for (k, b) in d.iter().enumerate() {
                            if self.sub_read8(r.a1 + k as u32) != *b {
                                r.d0 = 0xFFFF;
                                r.carry = true;
                                return;
                            }
                        }
                    }
                }
            }
            _ => r.carry = true,
        }
    }

    /// `jsr $FFFFFDAE`: the main-side BRM drives the optional RAM cartridge only. A standard
    /// console has none: BRMINIT reports NOT_EXIST (D1=0) and the overlay at $FFE2C0 leaves the
    /// cartridge paths disabled.
    pub fn bios_brm_main_no_cart(&mut self, r: &mut BiosRegs) {
        r.carry = true;
        match r.d0 as u16 {
            0 => {
                for (i, b) in b"NOT_EXIST__\0U".iter().enumerate() {
                    self.main_write8(r.a1 + i as u32, *b);
                }
                r.d0 = 0;
                r.d1 = 0;
            }
            1 => {
                r.d0 = 0xFFFF;
                r.d1 = 0xFFFF;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_file_round_trip() {
        let mut s = BrmStore::default();
        s.add(BrmFile { name: *b"SNATCHER_01", flag: 0, start: 0, blocks: 4, data: vec![1, 2, 3] });
        s.add(BrmFile { name: *b"SNATCHER_02", flag: 1, start: 0, blocks: 2, data: vec![9; 64] });
        let d = s.to_bytes();
        let mut t = BrmStore::default();
        t.load_bytes(&d);
        assert_eq!(t.to_bytes(), d);
        assert_eq!(t.free, s.free);
        let before = t.to_bytes();
        t.load_bytes(b"garbage");
        assert_eq!(t.to_bytes(), before);
    }

    fn slot_name(slot: u8) -> [u8; 11] {
        let mut n = *b"SNATCHER_00";
        n[10] = b'1' + slot;
        n
    }

    fn player_save(t: &mut BrmStore, slot: u8) {
        t.add(BrmFile { name: slot_name(slot), flag: 0xFF, start: 0, blocks: 0xE, data: vec![slot; 0x1C0] });
    }

    #[test]
    fn auto_save_takes_the_last_free_slot_and_keeps_to_it() {
        let mut t = BrmStore::default();
        player_save(&mut t, 0);
        assert_eq!(t.auto_save_slot(0), Some(3));
        t.write_auto_save(3, vec![1; 0x1C0]);
        assert_eq!(t.auto_save_slot(0), Some(3));
        let free = t.free;
        t.write_auto_save(3, vec![2; 0x1C0]);
        assert_eq!(t.free, free, "writing over its own slot takes no more room");
        assert_eq!(t.files.len(), 2);
        assert_eq!(t.files[0].data, vec![0; 0x1C0], "the player's save is left alone");
    }

    #[test]
    fn a_slot_the_player_saved_over_is_theirs() {
        let mut t = BrmStore::default();
        t.write_auto_save(3, vec![1; 0x1C0]);
        let i = t.find(&slot_name(3)).unwrap();
        t.files[i].data = vec![9; 0x1C0];
        assert_eq!(t.auto_save_slot(0), Some(2));
    }

    #[test]
    fn no_free_slot_means_no_auto_save() {
        let mut t = BrmStore::default();
        for s in 0..4 {
            player_save(&mut t, s);
        }
        assert_eq!(t.auto_save_slot(0), None);
    }

    #[test]
    fn a_chosen_slot_is_used_whatever_is_in_it_and_says_so() {
        let mut t = BrmStore::default();
        player_save(&mut t, 0);
        assert_eq!(t.auto_save_slot(1), Some(0));
        assert!(t.auto_save_overwrites(1), "slot 1 holds the player's save");
        assert!(!t.auto_save_overwrites(2), "slot 2 is empty");
        assert!(!t.auto_save_overwrites(0), "the last free slot never replaces anything");
        let free = t.free;
        t.write_auto_save(0, vec![1; 0x1C0]);
        assert_eq!(t.free, free);
        assert_eq!(t.files.len(), 1);
        assert_eq!(t.files[0].data, vec![1; 0x1C0]);
        assert!(!t.auto_save_overwrites(1), "its own now");
        t.write_auto_save(2, vec![2; 0x1C0]);
        assert!(t.auto_save_overwrites(1), "what it left behind is an ordinary save");
        assert_eq!(t.files.len(), 2);
    }

    #[test]
    fn with_no_room_an_empty_chosen_slot_cant_be_used() {
        let mut t = BrmStore::default();
        t.free = 14;
        assert_eq!(t.auto_save_slot(2), None);
    }

    #[test]
    fn the_mark_survives_the_file_and_older_files_load() {
        let mut t = BrmStore::default();
        player_save(&mut t, 0);
        let old = t.to_bytes();
        t.write_auto_save(3, vec![1; 0x1C0]);
        let mut back = BrmStore::default();
        back.load_bytes(&t.to_bytes());
        assert_eq!(back.auto_save_slot(0), Some(3));
        let mut older = BrmStore::default();
        older.load_bytes(&old);
        assert_eq!(older.files.len(), 1);
        assert!(older.auto_mark.is_none());
    }
}
