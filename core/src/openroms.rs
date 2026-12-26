//! The built-in ROMs: Open ROMs for the C64 and a clean-room DOS for the 1541.
//! They are what runs unless other ROMs are selected.
//!
//! A ROM source is a string, as `--roms` takes it:
//! * `open`: every ROM the built-in one (there is none for the 1581)
//! * `open?DIR`: the same; DIR is only where the 1581's ROM and other choices are
//!   (the default, with the `roms` folder it finds)
//! * `open:DIR`: BASIC, KERNAL and characters built in, the drives' DOS ROMs from DIR
//! * `DIR`: everything from the folder DIR
//! In the last two a folder without a 1541 DOS leaves the built-in one.
//!
//! BASIC doesn't fit in its 8 KB chip and goes on in the KERNAL's, so the two
//! have to come from the same set (see `mixed`).
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Licensed under the GNU General Public License v3 or later.
// The ROM images: LGPL-3.0-or-later, in part MIT; see core/roms/README.md.

pub static BASIC: &[u8; 0x2000] = include_bytes!("../roms/basic_c64.rom");
pub static KERNAL: &[u8; 0x2000] = include_bytes!("../roms/kernal_c64.rom");
/// The 1541's DOS: Pascual Candel Palazon's clean-room DOS, finished here (dos1541/, MIT).
pub static DOS1541: &[u8; 0x4000] = include_bytes!("../roms/dos1541_pascual.rom");
pub static CHARGEN: &[u8; 0x1000] = include_bytes!("../roms/chargen_openroms.rom");

/// The path that stands for a built-in ROM.
pub const PATH: &str = "open";
/// How it is shown.
pub const LABEL: &str = "Open ROMs (built in)";

/// How the built-in 1541 DOS is shown.
pub const DOS_LABEL: &str = "Pascual DOS (built in)";

pub fn label(chip: &str) -> &'static str {
    if chip == "dos1541" { DOS_LABEL } else { LABEL }
}

/// The built-in image for a chip (there is none for the 1581).
pub fn image(chip: &str) -> Option<&'static [u8]> {
    match chip {
        "basic" => Some(&BASIC[..]),
        "kernal" => Some(&KERNAL[..]),
        "chargen" => Some(&CHARGEN[..]),
        "dos1541" => Some(&DOS1541[..]),
        _ => None,
    }
}

/// A ROM source as (built-in C64 ROMs?, folder); the folder may be empty.
pub fn source(s: &str) -> (bool, &str) {
    if s == PATH {
        return (true, "");
    }
    match s.strip_prefix("open:").or_else(|| s.strip_prefix("open?")) {
        Some(d) => (true, d),
        None => (false, s),
    }
}

/// Is the folder of this source selected for the 1541's DOS (and not just a list of choices)?
pub fn dos_from_folder(s: &str) -> bool {
    s != PATH && !s.starts_with("open?")
}

/// The same folder, with every ROM the built-in one until another is picked.
pub fn built_in_with(s: &str) -> String {
    match source(s).1 {
        "" => PATH.into(),
        d => format!("open?{}", d),
    }
}

/// The source to use when none is asked for: the built-in ROMs, with the first of
/// these folders that has any ROM as the place to pick others from.
pub fn default_source<S: AsRef<str>>(dirs: &[S]) -> String {
    let has = |d: &str| ["dos1581", "dos1541", "kernal", "basic", "chargen"].iter().any(|c| !crate::C64::rom_candidates(d, c).is_empty());
    match dirs.iter().map(|d| d.as_ref()).find(|d| has(d)) {
        Some(d) => format!("open?{}", d),
        None => PATH.into(),
    }
}

/// Is this BASIC or KERNAL image an Open ROMs one (any build)? They carry the
/// letters OR where the project promises them.
pub fn is_open(chip: &str, d: &[u8]) -> bool {
    let at = match chip {
        "basic" => 0x1f52,
        "kernal" => 0x04b9,
        _ => return false,
    };
    d.len() == 0x2000 && &d[at..at + 2] == b"OR"
}

/// BASIC and KERNAL from different sets can't work together.
pub fn mixed(basic: &[u8], kernal: &[u8]) -> bool {
    is_open("basic", basic) != is_open("kernal", kernal)
}
