//! The track-info mailbox for the SID EXT IN feed.
//!
//! VERA64 writes what the feed is playing into a small block of C64 RAM once
//! per frame, but only while the program that wants it has put a signature at
//! the block's start (and only while a WAV is attached). No signature, no
//! writes: the block is ordinary RAM to every other program.
//!
//! Layout (little-endian, base $C900, 148 bytes):
//!   0  signature, 8 bytes "V64MAIL1" (written by the C64 program, not here)
//!   8  u16 sequence: written odd while updating, even when the block is valid;
//!      a reader takes a copy and checks the sequence did not change
//!   10 u8  flags: bit0 active/playing, bit1 finished, bit2 loop, bit3 tags used
//!   11 u8  feed level x100 (0..200)
//!   12 u8  level meter 0..255 (peak envelope, 60 dB range) for a VU bar
//!   13 u8  layout version = 1
//!   14 u16 elapsed seconds, 16 u16 total seconds
//!   18..20 reserved (0)
//!   20 title  [32] screen codes, centred, space padded
//!   52 artist [32]
//!   84 album  [32]
//!  116 next   [32] screen codes, left aligned (file name of the next file)
//!
//! Copyright (C) 2026 VERA Labs by Brian Scott.
//! Licensed under the GNU General Public License v3 or later.

use crate::audio::SidAudio;

pub const ADDR: u16 = 0xC900;
pub const SIGNATURE: [u8; 8] = *b"V64MAIL1";
pub const SIZE: usize = 148;
pub const FIELD: usize = 32;
pub const VERSION: u8 = 1;

pub const OFF_SEQ: usize = 8;
pub const OFF_FLAGS: usize = 10;
pub const OFF_GAIN: usize = 11;
pub const OFF_VU: usize = 12;
pub const OFF_VER: usize = 13;
pub const OFF_ELAPSED: usize = 14;
pub const OFF_TOTAL: usize = 16;
pub const OFF_TITLE: usize = 20;
pub const OFF_ARTIST: usize = 52;
pub const OFF_ALBUM: usize = 84;
pub const OFF_NEXT: usize = 116;

pub const FLAG_ACTIVE: u8 = 1;
pub const FLAG_FINISHED: u8 = 2;
pub const FLAG_LOOP: u8 = 4;
pub const FLAG_TAGS: u8 = 8;

/// Letters with accents, ligatures and the like: the plain letter behind them.
fn unaccent(c: char) -> Option<char> {
    Some(match c {
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'Æ' | 'æ' => 'A',
        'Ç' | 'ç' => 'C',
        'È' | 'É' | 'Ê' | 'Ë' | 'è' | 'é' | 'ê' | 'ë' => 'E',
        'Ì' | 'Í' | 'Î' | 'Ï' | 'ì' | 'í' | 'î' | 'ï' => 'I',
        'Ð' | 'ð' => 'D',
        'Ñ' | 'ñ' => 'N',
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'O',
        'Ù' | 'Ú' | 'Û' | 'Ü' | 'ù' | 'ú' | 'û' | 'ü' => 'U',
        'Ý' | 'ý' | 'ÿ' => 'Y',
        'Þ' | 'þ' => 'T',
        'ß' => 'S',
        _ => return None,
    })
}

/// One character as a C64 screen code. Lowercase becomes uppercase (the
/// default upper/graphics character set has no lowercase); typographic
/// quotes and dashes, accents, symbols and anything else unknown are swapped
/// for the nearest sensible glyph the C64 has.
fn screen_char(c: char) -> u8 {
    let c = unaccent(c).unwrap_or(c);
    match c {
        '\n' | '\r' | '\t' => 32,
        ' '..='?' => c as u8, // 0x20..0x3F are the same screen codes
        '@' => 0,
        'A'..='Z' => (c as u8) - 64, // 1..26
        'a'..='z' => (c as u8) - 96,
        '[' => 27,
        '£' => 28,
        ']' => 29,
        '↑' => 30,
        '←' => 31,
        '’' | '‘' | '‚' | '‛' | '`' | '´' | '′' => 39, // '
        '“' | '”' | '„' | '‟' | '″' => 34,              // "
        '–' | '—' | '−' | '‒' | '―' => 45,              // -
        '…' => 46,                                     // .
        '•' => 42,                                     // *
        '·' | '‧' => 46,
        '×' => (b'X' - 64) as u8,
        '÷' | '⁄' => 47, // /
        '°' => (b'O' - 64) as u8,
        '©' => (b'C' - 64) as u8,
        '®' => (b'R' - 64) as u8,
        '™' => (b'T' - 64) as u8,
        '¢' => (b'C' - 64) as u8,
        '€' => (b'E' - 64) as u8,
        '¥' => (b'Y' - 64) as u8,
        '_' | '~' | '^' | '¯' | '±' => 45,
        '\\' => 47,
        '|' => 33, // !
        '{' => 40,
        '}' => 41,
        _ => 63, // ?
    }
}

/// Up to 32 screen codes, space padded: centred for titles and names, left
/// aligned otherwise. Text longer than 32 characters is cut, ending in "..".
pub fn field(s: &str, center: bool) -> [u8; FIELD] {
    let chars: Vec<char> = s.chars().filter(|&c| c != '\0').collect();
    let mut out = [32u8; FIELD];
    let cut = chars.len() > FIELD;
    let take = if cut { FIELD - 2 } else { chars.len() };
    let mut v: Vec<u8> = chars[..take].iter().map(|&c| screen_char(c)).collect();
    if cut {
        v.push(46);
        v.push(46);
    }
    let n = v.len().min(FIELD);
    let off = if center { (FIELD - n) / 2 } else { 0 };
    out[off..off + n].copy_from_slice(&v[..n]);
    out
}

fn write_seq(ram: &mut [u8], base: usize, seq: u16) {
    let b = seq.to_le_bytes();
    ram[base + OFF_SEQ] = b[0];
    ram[base + OFF_SEQ + 1] = b[1];
}

/// Once per frame: if the C64 program's signature is at `ADDR` and a WAV is
/// attached, write the feed's state into the block, with the sequence odd
/// while it is being written and even again afterwards. Returns true if it
/// wrote.
pub fn update(ram: &mut [u8], sid: &SidAudio) -> bool {
    let base = ADDR as usize;
    if ram.len() < base + SIZE {
        return false;
    }
    if &ram[base..base + 8] != &SIGNATURE[..] {
        return false;
    }
    let Some(feed) = sid.input.as_ref() else {
        return false;
    };
    let st = feed.status(true);
    let seq = u16::from_le_bytes([ram[base + OFF_SEQ], ram[base + OFF_SEQ + 1]]);
    // an untouched block (or one caught mid-update) carries on at the next even count
    let odd = if seq & 1 == 1 {
        seq.wrapping_add(2)
    } else {
        seq.wrapping_add(1)
    };
    write_seq(ram, base, odd);
    let total = st.duration.round().clamp(0.0, 65535.0) as u16;
    let elapsed = if st.finished {
        total
    } else {
        (st.seconds.floor().max(0.0) as u16).min(total)
    };
    let mut flags = 0u8;
    if st.active {
        flags |= FLAG_ACTIVE;
    }
    if st.finished {
        flags |= FLAG_FINISHED;
    }
    if st.looping {
        flags |= FLAG_LOOP;
    }
    if st.tags {
        flags |= FLAG_TAGS;
    }
    ram[base + OFF_FLAGS] = flags;
    ram[base + OFF_GAIN] = (st.level * 100.0).round().clamp(0.0, 200.0) as u8;
    ram[base + OFF_VU] = st.vu;
    ram[base + OFF_VER] = VERSION;
    ram[base + OFF_ELAPSED..base + OFF_ELAPSED + 2].copy_from_slice(&elapsed.to_le_bytes());
    ram[base + OFF_TOTAL..base + OFF_TOTAL + 2].copy_from_slice(&total.to_le_bytes());
    ram[base + 18] = 0;
    ram[base + 19] = 0;
    ram[base + OFF_TITLE..base + OFF_TITLE + FIELD].copy_from_slice(&field(&st.title, true));
    ram[base + OFF_ARTIST..base + OFF_ARTIST + FIELD].copy_from_slice(&field(&st.artist, true));
    ram[base + OFF_ALBUM..base + OFF_ALBUM + FIELD].copy_from_slice(&field(&st.album, true));
    ram[base + OFF_NEXT..base + OFF_NEXT + FIELD].copy_from_slice(&field(&st.next, false));
    write_seq(ram, base, odd.wrapping_add(1));
    true
}
