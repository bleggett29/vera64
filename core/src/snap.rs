//! Whole-machine snapshots as files, and the serde helpers they need.
//
// Copyright (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team.
// Licensed under the GNU General Public License v3 or later.

/// `#[serde(with = "crate::snap::boxbytes")]` for `Box<[u8; N]>`: stored as bytes.
pub mod boxbytes {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer, const N: usize>(v: &Box<[u8; N]>, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(&v[..])
    }
    pub fn deserialize<'de, D: Deserializer<'de>, const N: usize>(d: D) -> Result<Box<[u8; N]>, D::Error> {
        let v: serde_bytes_vec::Bytes = Deserialize::deserialize(d)?;
        let v = v.0;
        if v.len() != N {
            return Err(serde::de::Error::invalid_length(v.len(), &"the array's size"));
        }
        let mut b = Box::new([0u8; N]);
        b.copy_from_slice(&v);
        Ok(b)
    }
    mod serde_bytes_vec {
        pub struct Bytes(pub Vec<u8>);
        impl<'de> serde::Deserialize<'de> for Bytes {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                struct V;
                impl<'de> serde::de::Visitor<'de> for V {
                    type Value = Bytes;
                    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                        f.write_str("bytes")
                    }
                    fn visit_bytes<E>(self, v: &[u8]) -> Result<Bytes, E> {
                        Ok(Bytes(v.to_vec()))
                    }
                    fn visit_byte_buf<E>(self, v: Vec<u8>) -> Result<Bytes, E> {
                        Ok(Bytes(v))
                    }
                    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut a: A) -> Result<Bytes, A::Error> {
                        let mut v = Vec::new();
                        while let Some(b) = a.next_element::<u8>()? {
                            v.push(b);
                        }
                        Ok(Bytes(v))
                    }
                }
                d.deserialize_byte_buf(V)
            }
        }
    }
}

/// Default for skipped `Box<[u8; N]>` fields (ROMs, watch maps): filled in from the running machine on load.
pub fn zeros<const N: usize>() -> Box<[u8; N]> {
    Box::new([0u8; N])
}

use crate::c64::C64;

/// File format version: bump when any saved structure changes.
pub const VERSION: u16 = 9;
const MAGIC: &[u8; 8] = b"VERA64S\0";

/// The checksum snapshots know a ROM by.
pub fn adler(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in d {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    b << 16 | a
}

/// Checksums of the ROMs a machine runs (BASIC, KERNAL, CHARGEN, drive DOS or 0).
pub fn rom_sums(m: &C64) -> [u32; 4] {
    [adler(&m.sys.basic[..]), adler(&m.sys.kernal[..]), adler(&m.sys.chargen[..]), m.sys.drive.as_ref().map(|d| adler(d.rom())).unwrap_or(0)]
}

/// The whole machine (C64, 1541 with its disk, SID) as a snapshot file.
/// ROMs are not stored, only their checksums: the loader supplies its own.
pub fn save(m: &C64) -> Result<Vec<u8>, String> {
    let body = bincode::serialize(m).map_err(|e| e.to_string())?;
    let z = miniz_oxide::deflate::compress_to_vec(&body, 6);
    let mut out = Vec::with_capacity(z.len() + 64);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    for s in rom_sums(m) {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&z);
    Ok(out)
}

/// The ROM checksums in a snapshot file: BASIC, KERNAL, CHARGEN, drive DOS (0: no drive).
pub fn file_sums(data: &[u8]) -> Option<[u32; 4]> {
    if data.len() < 30 || &data[..8] != MAGIC {
        return None;
    }
    let mut s = [0u32; 4];
    for (i, x) in s.iter_mut().enumerate() {
        *x = u32::from_le_bytes(data[10 + i * 4..14 + i * 4].try_into().ok()?);
    }
    Some(s)
}

pub struct Loaded {
    pub machine: C64,
    /// the ROMs differ from the ones the snapshot was taken with (BASIC, KERNAL, CHARGEN, drive DOS)
    pub rom_mismatch: Vec<&'static str>,
}

/// Read a snapshot. `cur` supplies the ROMs and the tables not stored in the
/// file; `drive_roms` are the DOS ROMs at hand, for a drive `cur` doesn't have.
pub fn load(cur: &C64, data: &[u8], drive_roms: &[&[u8]]) -> Result<Loaded, String> {
    if data.len() < 30 || &data[..8] != MAGIC {
        return Err("not a VERA64 snapshot".into());
    }
    let ver = u16::from_le_bytes([data[8], data[9]]);
    if ver != VERSION {
        return Err(format!("snapshot format {} (this VERA64 reads format {})", ver, VERSION));
    }
    let mut sums = [0u32; 4];
    for (i, s) in sums.iter_mut().enumerate() {
        let o = 10 + i * 4;
        *s = u32::from_le_bytes(data[o..o + 4].try_into().unwrap());
    }
    let n = u32::from_le_bytes(data[26..30].try_into().unwrap()) as usize;
    let body = miniz_oxide::inflate::decompress_to_vec_with_limit(&data[30..], n + 16).map_err(|e| format!("damaged snapshot ({:?})", e))?;
    let mut m: C64 = bincode::deserialize(&body).map_err(|e| format!("damaged snapshot ({})", e))?;
    // what the file doesn't hold
    m.sys.basic = cur.sys.basic.clone();
    m.sys.kernal = cur.sys.kernal.clone();
    m.sys.chargen = cur.sys.chargen.clone();
    m.sys.cia1.name = cur.sys.cia1.name;
    m.sys.cia2.name = cur.sys.cia2.name;
    if cur.sys.sid.clock == m.sys.sid.clock {
        m.sys.sid.sid.share_fir(&cur.sys.sid.sid);
    } else {
        // taken on the other video standard: the resampling FIR is for its clock
        let fresh = crate::audio::SidAudio::new_with_clock(m.sys.sid.model(), m.sys.sid.clock);
        m.sys.sid.sid.share_fir(&fresh.sid);
    }
    let main = m.sys.sid.sid.clone();
    if let Some(s2) = m.sys.sid2.as_mut() {
        s2.sid.share_fir(&main);
    }
    if let Some(d) = m.sys.drive.as_mut() {
        let n = d.rom().len();
        // the one it was taken with if it is at hand (or built in), else any of that size
        let all = || cur.sys.drive.as_ref().map(|c| c.rom()).into_iter().chain(drive_roms.iter().copied()).chain([&crate::openroms::DOS1541[..]]).filter(|r| r.len() == n);
        let rom = all().find(|r| adler(r) == sums[3]).or_else(|| all().next());
        match rom {
            Some(r) => d.set_rom(r),
            None => return Err(format!("the snapshot has a {}: its DOS ROM is needed", d.kind().name())),
        }
    }
    let now = rom_sums(&m);
    let names = ["BASIC", "KERNAL", "CHARGEN", "drive DOS"];
    let rom_mismatch = (0..4).filter(|&i| sums[i] != now[i] && !(i == 3 && sums[3] == 0)).map(|i| names[i]).collect();
    Ok(Loaded { machine: m, rom_mismatch })
}
