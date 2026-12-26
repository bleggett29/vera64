//! Streaming WAV feed for the SID's EXT IN pin.
//!
//! A playlist of WAV files (any of PCM 8/16/24/32-bit or IEEE float 32/64-bit,
//! plain or WAVE_FORMAT_EXTENSIBLE, any sample rate, 1-8 channels) decoded on
//! demand from disk: channels are averaged to mono and the result is resampled
//! to the 48 kHz SID output grid as it is read (one fed sample per output
//! sample). With `looping` the playlist repeats for ever (the last file is
//! followed by the first, or a single file rewinds in place); without it the
//! feed falls silent after the last file. `level` is a gain (0..=2, 1 = unity).
//!
//! Copyright (C) 2026 VERA Labs by Brian Scott.
//! Licensed under the GNU General Public License v3 or later.

use serde::Serialize;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

/// The SID output sample rate the feed is resampled to.
pub const OUT_RATE: u32 = 48000;
/// Source frames decoded per file read.
const CHUNK_FRAMES: usize = 16384;

#[derive(Clone, Debug)]
pub struct WavInfo {
    /// Format tag: 1 = PCM, 3 = IEEE float (after resolving EXTENSIBLE).
    pub tag: u16,
    pub channels: u32,
    pub rate: u32,
    pub bits: u32,
    /// Bytes per channel sample.
    width: u32,
    /// Bytes per frame (all channels).
    block: u32,
    /// Offset of the first data byte in the file.
    data_start: u64,
    /// Frames of audio in the data chunk.
    frames: u64,
    /// The file's own tags (LIST/INFO, id3 chunk, ID3v1): the track info the
    /// SID EXT IN mailbox shows. Empty when the file carries none.
    pub tags: WavTags,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WavTags {
    pub title: String,
    pub artist: String,
    pub album: String,
}

impl WavTags {
    pub fn any(&self) -> bool {
        !self.title.is_empty() || !self.artist.is_empty() || !self.album.is_empty()
    }
}

fn u16le(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}
fn u32le(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

fn trim_text(mut s: String) -> String {
    while s.ends_with('\0') || s.ends_with(' ') || s.ends_with('\t') {
        s.pop();
    }
    while s.starts_with(' ') || s.starts_with('\0') {
        s.remove(0);
    }
    s
}

/// A byte string: UTF-8 when it is valid, Latin-1 otherwise, cut at a NUL.
fn decode_8bit(b: &[u8]) -> String {
    let b = match b.iter().position(|&c| c == 0) {
        Some(i) => &b[..i],
        None => b,
    };
    match std::str::from_utf8(b) {
        Ok(s) => trim_text(s.to_string()),
        Err(_) => trim_text(b.iter().map(|&c| c as char).collect()),
    }
}

fn decode_utf16(b: &[u8], big_endian_default: bool) -> String {
    let (mut i, be) = if b.len() >= 2 && b[0] == 0xfe && b[1] == 0xff {
        (2, true)
    } else if b.len() >= 2 && b[0] == 0xff && b[1] == 0xfe {
        (2, false)
    } else {
        (0, big_endian_default)
    };
    let mut units = Vec::new();
    while i + 1 < b.len() {
        let u = if be {
            u16::from_be_bytes([b[i], b[i + 1]])
        } else {
            u16::from_le_bytes([b[i], b[i + 1]])
        };
        if u == 0 {
            break;
        }
        units.push(u);
        i += 2;
    }
    trim_text(String::from_utf16_lossy(&units))
}

/// A text frame body: the first byte says the encoding.
fn decode_id3_text(enc: u8, b: &[u8]) -> String {
    match enc {
        1 => decode_utf16(b, false),
        2 => decode_utf16(b, true),
        0 | 3 => decode_8bit(b),
        _ => decode_8bit(b),
    }
}

fn syncsafe(b: &[u8]) -> usize {
    ((b[0] as usize & 0x7f) << 21)
        | ((b[1] as usize & 0x7f) << 14)
        | ((b[2] as usize & 0x7f) << 7)
        | (b[3] as usize & 0x7f)
}

/// ID3v2.2 / 2.3 / 2.4 tag: title (TIT2/TT2), artist (TPE1/TP1), album (TALB/TAL).
fn parse_id3v2(buf: &[u8], tags: &mut WavTags) {
    if buf.len() < 10 || &buf[..3] != b"ID3" {
        return;
    }
    let ver = buf[3];
    let flags = buf[5];
    let size = syncsafe(&buf[6..10]);
    let end = (10 + size).min(buf.len());
    let mut p = 10usize;
    if flags & 0x40 != 0 && p + 4 <= end {
        // extended header (its size counts itself in v2.4, not before)
        let es = if ver >= 4 {
            syncsafe(&buf[p..p + 4])
        } else {
            u32::from_be_bytes([buf[p], buf[p + 1], buf[p + 2], buf[p + 3]]) as usize
        };
        p += if ver >= 4 { es.max(4) } else { es + 4 };
    }
    while p < end {
        if buf[p] == 0 {
            break;
        }
        let (id, sz, hdr) = if ver <= 2 {
            if p + 6 > end {
                break;
            }
            (
                String::from_utf8_lossy(&buf[p..p + 3]).to_string(),
                ((buf[p + 3] as usize) << 16) | ((buf[p + 4] as usize) << 8) | buf[p + 5] as usize,
                6,
            )
        } else {
            if p + 10 > end {
                break;
            }
            (
                String::from_utf8_lossy(&buf[p..p + 4]).to_string(),
                if ver >= 4 {
                    syncsafe(&buf[p + 4..p + 8])
                } else {
                    u32::from_be_bytes([buf[p + 4], buf[p + 5], buf[p + 6], buf[p + 7]]) as usize
                },
                10,
            )
        };
        let start = p + hdr;
        if sz == 0 {
            p = start;
            continue;
        }
        if start + sz > end {
            break;
        }
        let data = &buf[start..start + sz];
        let dst = match id.as_str() {
            "TIT2" | "TT2" => Some(&mut tags.title),
            "TPE1" | "TP1" => Some(&mut tags.artist),
            "TALB" | "TAL" => Some(&mut tags.album),
            _ => None,
        };
        if let Some(d) = dst {
            if d.is_empty() && !data.is_empty() {
                let txt = decode_id3_text(data[0], &data[1..]);
                if !txt.is_empty() {
                    *d = txt;
                }
            }
        }
        p = start + sz;
    }
}

/// A RIFF LIST chunk of type INFO: INAM title, IART artist, IPRD album.
fn parse_list_info(buf: &[u8], tags: &mut WavTags) {
    if buf.len() < 4 || &buf[..4] != b"INFO" {
        return;
    }
    let mut p = 4usize;
    while p + 8 <= buf.len() {
        let id = &buf[p..p + 4];
        let len = u32le(&buf[p + 4..p + 8]) as usize;
        let start = p + 8;
        let end = start.saturating_add(len).min(buf.len());
        if end <= start {
            break;
        }
        let dst = match id {
            b"INAM" => Some(&mut tags.title),
            b"IART" => Some(&mut tags.artist),
            b"IPRD" => Some(&mut tags.album),
            _ => None,
        };
        if let Some(d) = dst {
            if d.is_empty() {
                let txt = decode_8bit(&buf[start..end]);
                if !txt.is_empty() {
                    *d = txt;
                }
            }
        }
        let next = start.saturating_add(len).saturating_add(len & 1);
        if next <= p {
            break;
        }
        p = next;
    }
}

/// Read the RIFF/WAVE header of an open file and return its audio format and
/// data range, plus any tags it carries (LIST/INFO, an id3 chunk, ID3v1 at the
/// end). Other chunks (bext, JUNK, ...) are skipped; the file's position
/// afterwards is unspecified.
pub fn parse_wav(file: &mut File) -> Result<WavInfo, String> {
    let file_len = file.metadata().map_err(|e| e.to_string())?.len();
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut h = [0u8; 12];
    file.read_exact(&mut h).map_err(|_| "not a RIFF/WAVE file".to_string())?;
    if &h[0..4] != b"RIFF" || &h[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    // (tag, channels, sample rate, bits per sample)
    let mut fmt: Option<(u16, u32, u32, u32)> = None;
    let mut data: Option<(u64, u64)> = None;
    let mut tags = WavTags::default();
    let mut p: u64 = 12;
    while p + 8 <= file_len {
        file.seek(SeekFrom::Start(p)).map_err(|e| e.to_string())?;
        let mut ch = [0u8; 8];
        if file.read_exact(&mut ch).is_err() {
            break;
        }
        let id = [ch[0], ch[1], ch[2], ch[3]];
        let len = u32le(&ch[4..8]) as u64;
        let body = p + 8;
        if &id == b"fmt " && len >= 16 && body + 16 <= file_len {
            let n = len.min(40) as usize;
            let mut b = [0u8; 40];
            file.read_exact(&mut b[..n]).map_err(|e| e.to_string())?;
            let mut tag = u16le(&b[0..2]);
            let channels = u16le(&b[2..4]) as u32;
            let rate = u32le(&b[4..8]);
            let bits = u16le(&b[14..16]) as u32;
            if tag == 0xfffe && n >= 26 {
                // WAVE_FORMAT_EXTENSIBLE: the real tag is the first word of the subformat GUID
                tag = u16le(&b[24..26]);
            }
            fmt = Some((tag, channels, rate, bits));
        } else if &id == b"data" && data.is_none() {
            let avail = file_len.saturating_sub(body);
            // 0 / $FFFFFFFF in the header (streaming writers) means "to the end of the file"
            let dlen = if len == 0 || len == 0xffff_ffff || len > avail { avail } else { len };
            data = Some((body, dlen));
        } else if &id == b"LIST" && len >= 4 && len <= 1 << 20 && body + len <= file_len {
            let mut b = vec![0u8; len as usize];
            if file.read_exact(&mut b).is_ok() {
                parse_list_info(&b, &mut tags);
            }
        } else if (&id == b"id3 " || &id == b"ID3 ") && len >= 10 && len <= 4 << 20 && body + len <= file_len {
            let mut b = vec![0u8; len as usize];
            if file.read_exact(&mut b).is_ok() {
                parse_id3v2(&b, &mut tags);
            }
        }
        let next = body.saturating_add(len).saturating_add(len & 1);
        if next <= p {
            break;
        }
        p = next;
    }
    let (tag, channels, rate, bits) = fmt.ok_or("WAV: no fmt chunk")?;
    let (data_start, data_len) = data.ok_or("WAV: no data chunk")?;
    let width = bits / 8;
    if channels == 0 || channels > 8 || width == 0 || bits % 8 != 0
        || !matches!((tag, bits), (1, 8 | 16 | 24 | 32) | (3, 32 | 64))
    {
        return Err(format!("WAV: unsupported format (tag {}, {} channels, {} bits)", tag, channels, bits));
    }
    if rate == 0 {
        return Err("WAV: sample rate is 0".into());
    }
    let block = width * channels;
    let frames = data_len / block as u64;
    if frames == 0 {
        return Err("WAV: no audio frames".into());
    }
    // ID3v1: the last 128 bytes, if they start with TAG
    if file_len >= 128 {
        let mut v1 = [0u8; 128];
        if file.seek(SeekFrom::Start(file_len - 128)).is_ok() && file.read_exact(&mut v1).is_ok() && &v1[..3] == b"TAG" {
            let t = decode_8bit(&v1[3..33]);
            let a = decode_8bit(&v1[33..63]);
            let al = decode_8bit(&v1[63..93]);
            if tags.title.is_empty() && !t.is_empty() {
                tags.title = t;
            }
            if tags.artist.is_empty() && !a.is_empty() {
                tags.artist = a;
            }
            if tags.album.is_empty() && !al.is_empty() {
                tags.album = al;
            }
        }
    }
    Ok(WavInfo { tag, channels, rate, bits, width, block, data_start, frames, tags })
}

/// Check that `path` is a WAV the feed can play, without keeping it open.
pub fn check_wav(path: &str) -> Result<WavInfo, String> {
    let mut f = File::open(path).map_err(|e| format!("{}: {}", path, e))?;
    parse_wav(&mut f).map_err(|e| format!("{}: {}", path, e))
}

/// One WAV file being streamed: a decoded-source frame buffer, filled from the
/// file as the resampler walks it, and the resampler state.
struct WavStream {
    path: String,
    file: File,
    info: WavInfo,
    /// Decoded mono (averaged) source frames, `buf[0]` is source frame `buf_base`.
    buf: Vec<f32>,
    buf_base: u64,
    /// Source frames handed to the buffer so far (the file's read position).
    decoded: u64,
    eof: bool,
    /// Source-frame position of the next output sample.
    pos: f64,
    /// Source frames per output frame (source rate / 48000).
    step: f64,
    /// Output samples this file yields.
    out_total: u64,
    /// Output samples produced so far.
    produced: u64,
    error: Option<String>,
}

impl WavStream {
    fn open(path: &str) -> Result<WavStream, String> {
        let mut file = File::open(path).map_err(|e| format!("{}: {}", path, e))?;
        let info = parse_wav(&mut file).map_err(|e| format!("{}: {}", path, e))?;
        file.seek(SeekFrom::Start(info.data_start)).map_err(|e| format!("{}: {}", path, e))?;
        let step = info.rate as f64 / OUT_RATE as f64;
        let out_total = if step > 1.0 {
            (info.frames as f64 / step).floor() as u64
        } else {
            (info.frames as f64 / step).round() as u64
        }
        .max(1);
        Ok(WavStream {
            path: path.to_string(),
            file,
            info,
            buf: Vec::new(),
            buf_base: 0,
            decoded: 0,
            eof: false,
            pos: 0.0,
            step,
            out_total,
            produced: 0,
            error: None,
        })
    }

    /// Back to the first sample, keeping the file open.
    fn rewind(&mut self) {
        let _ = self.file.seek(SeekFrom::Start(self.info.data_start));
        self.buf.clear();
        self.buf_base = 0;
        self.decoded = 0;
        self.eof = false;
        self.pos = 0.0;
        self.produced = 0;
        self.error = None;
    }

    /// A copy positioned at the same output sample (reopens the file): the
    /// machine is cloned for snapshots, and the feed stays outside them.
    fn reopened_at(&self) -> Option<WavStream> {
        let mut s = WavStream::open(&self.path).ok()?;
        let frame = (self.produced as f64 * s.step).floor().min((s.info.frames - 1) as f64) as u64;
        s.file.seek(SeekFrom::Start(s.info.data_start + frame * s.info.block as u64)).ok()?;
        s.decoded = frame;
        s.buf_base = frame;
        s.pos = self.produced as f64 * s.step;
        s.produced = self.produced;
        Some(s)
    }

    fn decode_more(&mut self) {
        if self.eof || self.decoded >= self.info.frames {
            self.eof = true;
            return;
        }
        let n = ((self.info.frames - self.decoded) as usize).min(CHUNK_FRAMES);
        let block = self.info.block as usize;
        let mut bytes = vec![0u8; n * block];
        if let Err(e) = self.file.read_exact(&mut bytes) {
            // truncated file: play what is there and stop
            self.error = Some(format!("{}: {}", self.path, e));
            self.eof = true;
            return;
        }
        let ch = self.info.channels as usize;
        let width = self.info.width as usize;
        let tag = self.info.tag;
        self.buf.reserve(n);
        for f in 0..n {
            let base = f * block;
            let mut sum = 0.0f64;
            for c in 0..ch {
                let s = &bytes[base + c * width..base + c * width + width];
                let v: f64 = match (tag, width) {
                    (1, 1) => (s[0] as f64 - 128.0) / 128.0,
                    (1, 2) => i16::from_le_bytes([s[0], s[1]]) as f64 / 32768.0,
                    (1, 3) => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f64 / 8388608.0,
                    (1, 4) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f64 / 2147483648.0,
                    (3, 4) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f64,
                    (3, 8) => f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]),
                    _ => 0.0,
                };
                sum += if v.is_finite() { v } else { 0.0 };
            }
            self.buf.push((sum / ch as f64) as f32);
        }
        self.decoded += n as u64;
        if self.decoded >= self.info.frames {
            self.eof = true;
        }
    }

    /// Decode until source frame `need` (inclusive) is in the buffer, or EOF.
    fn ensure(&mut self, need: u64) {
        while !self.eof && self.buf_base + self.buf.len() as u64 <= need {
            self.decode_more();
        }
    }

    fn get(&self, i: u64) -> f64 {
        if i < self.buf_base {
            return 0.0;
        }
        self.buf.get((i - self.buf_base) as usize).copied().unwrap_or(0.0) as f64
    }

    /// Drop decoded frames well behind the resampler.
    fn compact(&mut self) {
        let want = (self.pos.floor() as u64).saturating_sub(self.buf_base);
        if want > 0 && (want as usize) <= self.buf.len() {
            self.buf.drain(..want as usize);
            self.buf_base += want;
        }
    }

    /// Next 48 kHz sample of this file, or None at its end.
    fn next_output(&mut self) -> Option<i16> {
        if self.produced >= self.out_total {
            return None;
        }
        if self.pos.floor() as u64 > self.buf_base + 32768 {
            self.compact();
        }
        let pos = self.pos;
        let step = self.step;
        let idx = pos.floor() as u64;
        let val: f64;
        if step > 1.0 {
            // downsampling: average the source over this output sample's span (a box low-pass)
            let end = pos + step;
            let need = ((end.ceil() as u64).saturating_sub(1)).min(self.info.frames - 1);
            self.ensure(need);
            let mut sum = 0.0f64;
            let mut k = idx;
            while (k as f64) < end && k < self.info.frames {
                let a = (k as f64).max(pos);
                let b = ((k + 1) as f64).min(end).min(self.info.frames as f64);
                if b > a {
                    sum += self.get(k) * (b - a);
                }
                k += 1;
            }
            val = sum / step;
        } else if step < 1.0 {
            // upsampling: linear interpolation
            self.ensure(idx);
            let a = self.get(idx);
            let b = if idx + 1 < self.info.frames {
                self.ensure(idx + 1);
                self.get(idx + 1)
            } else {
                a
            };
            val = a + (b - a) * (pos - idx as f64);
        } else {
            self.ensure(idx);
            val = self.get(idx);
        }
        self.pos += step;
        self.produced += 1;
        Some((val * 32768.0).round().clamp(-32768.0, 32767.0) as i16)
    }
}

/// What the SID's EXT IN feed is doing (the debug server / MCP `audio` reply).
#[derive(Clone, Debug, Serialize)]
pub struct InputStatus {
    pub attached: bool,
    pub active: bool,
    pub finished: bool,
    /// Current file, its playlist position and the files queued after it.
    pub file: Option<String>,
    pub files: Vec<String>,
    pub index: usize,
    pub queued: usize,
    #[serde(rename = "loop")]
    pub looping: bool,
    pub level: f64,
    /// Position in the current file and its length, in seconds.
    pub seconds: f64,
    pub duration: f64,
    /// The current file's format.
    pub rate: u32,
    pub channels: u32,
    pub bits: u32,
    /// The track's title, artist and album: the file's own tags (LIST/INFO,
    /// id3), or the file name as the title when it has none.
    pub title: String,
    pub artist: String,
    pub album: String,
    /// True when the title/artist/album came from the file's own tags.
    pub tags: bool,
    /// What plays next: the next queued file (or the first, when looping),
    /// as a file name without folder or extension; empty when nothing follows.
    pub next: String,
    /// Output level meter 0..255: a peak envelope with decay over 60 dB.
    pub vu: u8,
    /// Output samples fed to the SID since the feed was attached.
    pub fed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The EXT IN feed: a playlist of WAV files, looping on/off, a level, and the
/// sample currently held at the pin.
pub struct AudioFeed {
    /// The playlist: `files[index]` plays now, the rest are queued.
    pub files: Vec<String>,
    pub index: usize,
    cur: Option<WavStream>,
    pub looping: bool,
    pub level: f64,
    /// Raw (pre-level) sample at the pin.
    raw: i16,
    /// Feeding samples right now.
    playing: bool,
    /// A one-shot playlist ran to its end.
    finished: bool,
    /// Last error (a queued file that could not be opened while playing).
    pub error: Option<String>,
    /// Output samples latched since attach.
    pub fed: u64,
    /// Peak envelope of the (level-gained) output, 0..1, for the level meter.
    vu: f32,
}

pub const MAX_LEVEL: f64 = 2.0;

/// A path's file name without folder or extension (for display).
pub fn file_stem(path: &str) -> String {
    let name = path.rsplit(|c| c == '/' || c == '\\').next().unwrap_or(path);
    match name.rfind('.') {
        Some(i) if i > 0 => name[..i].to_string(),
        _ => name.to_string(),
    }
}

fn check_level(level: f64) -> Result<f64, String> {
    if !level.is_finite() || !(0.0..=MAX_LEVEL).contains(&level) {
        return Err(format!("level must be between 0 and {} (1 = unity)", MAX_LEVEL));
    }
    Ok(level)
}

impl AudioFeed {
    /// A new feed playing `paths[0]` with the rest queued (all validated).
    pub fn new(paths: &[String], looping: bool, level: f64) -> Result<AudioFeed, String> {
        let level = check_level(level)?;
        if paths.is_empty() {
            return Err("no WAV file given".into());
        }
        for p in paths {
            check_wav(p)?;
        }
        let mut f = AudioFeed {
            files: paths.to_vec(),
            index: 0,
            cur: None,
            looping,
            level,
            raw: 0,
            playing: false,
            finished: false,
            error: None,
            fed: 0,
            vu: 0.0,
        };
        f.start_current()?;
        Ok(f)
    }

    fn start_current(&mut self) -> Result<(), String> {
        let path = self.files.get(self.index).cloned().ok_or("no WAV file to play")?;
        let st = WavStream::open(&path)?;
        self.cur = Some(st);
        self.playing = false;
        self.finished = false;
        self.raw = 0;
        if self.advance() {
            Ok(())
        } else {
            Err(self.error.clone().unwrap_or_else(|| format!("{}: no audio", path)))
        }
    }

    /// Feeding samples right now.
    pub fn active(&self) -> bool {
        self.playing
    }

    /// The sample at the pin after the level gain.
    pub fn scaled(&self) -> i16 {
        if self.level == 1.0 {
            self.raw
        } else {
            ((self.raw as f64) * self.level).round().clamp(-32768.0, 32767.0) as i16
        }
    }

    /// Advance one output sample: fetch the next sample from the current file,
    /// or carry straight on into the next queued file (or the first, when
    /// looping). Returns false when a one-shot playlist has run out: the pin
    /// falls silent. The first sample is fetched too: a new feed calls this
    /// once before any sample is latched.
    pub fn advance(&mut self) -> bool {
        let more = self.advance_one();
        // peak meter on what the pin actually gets (after the level gain)
        let a = (self.scaled() as f32).abs() / 32768.0;
        self.vu = (self.vu * 0.99985).max(a);
        more
    }

    fn advance_one(&mut self) -> bool {
        if let Some(cur) = self.cur.as_mut() {
            if let Some(s) = cur.next_output() {
                self.raw = s;
                self.playing = true;
                self.finished = false;
                self.fed += 1;
                return true;
            }
        }
        if self.cur.as_ref().and_then(|c| c.error.clone()).is_some() {
            self.error = self.cur.as_ref().and_then(|c| c.error.clone());
        }
        // the current file ended: next queued file, or round to the start if looping
        let n = self.files.len();
        let next = if self.index + 1 < n {
            Some(self.index + 1)
        } else if self.looping {
            Some(0)
        } else {
            None
        };
        let Some(j) = next else {
            self.playing = false;
            self.finished = true;
            self.raw = 0;
            return false;
        };
        // the same file again (a single-file loop): rewind in place
        if j == self.index {
            if let Some(cur) = self.cur.as_mut() {
                cur.rewind();
                if let Some(s) = cur.next_output() {
                    self.raw = s;
                    self.playing = true;
                    self.fed += 1;
                    return true;
                }
            }
        }
        self.index = j;
        match WavStream::open(&self.files[j]) {
            Ok(mut st) => {
                if let Some(s) = st.next_output() {
                    self.cur = Some(st);
                    self.raw = s;
                    self.playing = true;
                    self.finished = false;
                    self.fed += 1;
                    return true;
                }
                self.error = st.error.clone().or_else(|| Some(format!("{}: no audio", self.files[j])));
            }
            Err(e) => self.error = Some(e),
        }
        self.playing = false;
        self.finished = true;
        self.raw = 0;
        false
    }

    /// Back to the top of the playlist.
    pub fn restart(&mut self) {
        self.index = 0;
        self.finished = false;
        self.error = None;
        self.cur = None;
        self.playing = false;
        self.fed = 0;
        self.vu = 0.0;
        let _ = self.start_current();
    }

    /// A reset starts an active feed over; a finished one-shot stays finished.
    pub fn reset_if_active(&mut self) {
        if self.playing {
            self.restart();
        }
    }

    pub fn set_level(&mut self, level: f64) -> Result<(), String> {
        self.level = check_level(level)?;
        Ok(())
    }

    pub fn set_loop(&mut self, lp: bool) {
        self.looping = lp;
    }

    /// Queue a file to play after the current playlist. With no playlist
    /// playing (a finished one-shot) the new file starts at once.
    pub fn queue(&mut self, path: &str) -> Result<(), String> {
        check_wav(path)?;
        self.files.push(path.to_string());
        if !self.playing {
            self.index = self.files.len() - 1;
            self.finished = false;
            self.error = None;
            self.start_current()?;
        }
        Ok(())
    }

    pub fn status(&self, attached: bool) -> InputStatus {
        let cur = self.cur.as_ref();
        let file = self.files.get(self.index).cloned();
        let mut title = String::new();
        let mut artist = String::new();
        let mut album = String::new();
        let mut has_tags = false;
        if let Some(c) = cur {
            title = c.info.tags.title.clone();
            artist = c.info.tags.artist.clone();
            album = c.info.tags.album.clone();
            has_tags = c.info.tags.any();
        }
        if title.is_empty() {
            if let Some(f) = &file {
                title = file_stem(f);
            }
        }
        let n = self.files.len();
        let next_idx = if self.index + 1 < n {
            Some(self.index + 1)
        } else if self.looping && n > 0 {
            Some(0)
        } else {
            None
        };
        let next = next_idx
            .and_then(|i| self.files.get(i))
            .map(|p| file_stem(p))
            .unwrap_or_default();
        let vu = if self.vu <= 1.0e-4 {
            0
        } else {
            let db = 20.0 * self.vu.log10();
            ((((db + 60.0) / 60.0).clamp(0.0, 1.0)) * 255.0).round() as u8
        };
        InputStatus {
            attached,
            active: self.playing,
            finished: self.finished,
            file,
            files: self.files.clone(),
            index: self.index,
            queued: self.files.len().saturating_sub(self.index + 1),
            looping: self.looping,
            level: self.level,
            seconds: cur.map(|c| c.produced as f64 / OUT_RATE as f64).unwrap_or(0.0),
            duration: cur.map(|c| c.out_total as f64 / OUT_RATE as f64).unwrap_or(0.0),
            rate: cur.map(|c| c.info.rate).unwrap_or(0),
            channels: cur.map(|c| c.info.channels).unwrap_or(0),
            bits: cur.map(|c| c.info.bits).unwrap_or(0),
            title,
            artist,
            album,
            tags: has_tags,
            next,
            vu,
            fed: self.fed,
            error: self.error.clone(),
        }
    }
}

impl Clone for AudioFeed {
    fn clone(&self) -> AudioFeed {
        // the machine is cloned for snapshots: reopen the current file at the
        // same output sample (a feed that cannot be reopened comes back stopped)
        let cur = self.cur.as_ref().and_then(|c| c.reopened_at());
        let playing = self.playing && cur.is_some();
        AudioFeed {
            files: self.files.clone(),
            index: self.index,
            cur,
            looping: self.looping,
            level: self.level,
            raw: if playing { self.raw } else { 0 },
            playing,
            finished: self.finished || !playing,
            error: self.error.clone(),
            fed: self.fed,
            vu: self.vu,
        }
    }
}
