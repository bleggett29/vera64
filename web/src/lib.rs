//! VERA64 for the browser: the emulator core behind a small C ABI that a
//! page drives from JavaScript (no wasm-bindgen; see www/index.html).
//!
//! All state lives in one global; the page calls `v64_init` with the ROMs,
//! then `v64_frame` once per frame, reads the picture with
//! `v64_frame_ptr` (palette indices, 384×272 PAL or 384×247 NTSC, see `v64_screen_h`) and the sound with
//! `v64_audio_ptr`/`v64_audio_len` (48 kHz mono i16).
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Licensed under the GNU General Public License v3 or later.

use std::collections::VecDeque;
use vera64_core::c64::Model;
use vera64_core::cpu::Event;
use vera64_core::C64;

struct Web {
    m: C64,
    dos: Vec<u8>,
    dos81: Vec<u8>,
    paste: VecDeque<u8>,
    taps: VecDeque<(u64, Vec<(usize, u8)>, bool)>,
    snap: Option<Box<C64>>,
    out: Vec<u8>,
    audio: Vec<i16>,
    text: Vec<u8>,
}

static mut W: Option<Web> = None;

#[allow(static_mut_refs)]
fn w() -> Option<&'static mut Web> {
    unsafe { W.as_mut() }
}

fn slice<'a>(p: *const u8, n: usize) -> &'a [u8] {
    if n == 0 {
        return &[];
    }
    unsafe { std::slice::from_raw_parts(p, n) }
}

// ---------------------------------------------------------------- memory for JS

#[no_mangle]
pub extern "C" fn v64_alloc(n: usize) -> *mut u8 {
    let mut v = vec![0u8; n.max(1)];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

#[no_mangle]
pub extern "C" fn v64_free(p: *mut u8, n: usize) {
    if !p.is_null() {
        unsafe { drop(Vec::from_raw_parts(p, n.max(1), n.max(1))) }
    }
}

// ---------------------------------------------------------------- machine

/// 0 = ok, 1 = bad BASIC/KERNAL/CHARGEN, 2 = bad 1541 ROM (machine runs without drive),
/// 3 = BASIC and KERNAL from different ROM sets. An empty image: the built-in one.
#[no_mangle]
pub extern "C" fn v64_init(bp: *const u8, bn: usize, kp: *const u8, kn: usize, cp: *const u8, cn: usize, dp: *const u8, dn: usize) -> i32 {
    // an empty image: the built-in one (Open ROMs); BASIC and KERNAL only as a pair
    use vera64_core::openroms;
    let or = |p, n, d: &'static [u8]| if n == 0 { d } else { slice(p, n) };
    let (b, k, c) = (or(bp, bn, openroms::BASIC), or(kp, kn, openroms::KERNAL), or(cp, cn, openroms::CHARGEN));
    if b.len() == 0x2000 && k.len() == 0x2000 && openroms::mixed(b, k) {
        return 3;
    }
    let m = match C64::new(b, k, c) {
        Ok(m) => m,
        Err(_) => return 1,
    };
    let mut web = Web { m, dos: or(dp, dn, openroms::DOS1541).to_vec(), dos81: Vec::new(), paste: VecDeque::new(), taps: VecDeque::new(), snap: None, out: Vec::new(), audio: Vec::new(), text: vec![0; 1025] };
    let mut rc = 0;
    if web.m.enable_drive(&web.dos).is_err() {
        rc = 2;
    }
    web.m.sys.sid.live_on = true;
    unsafe { W = Some(web) };
    rc
}

/// model 0 = C64C PAL (8565/6526A/8580), 1 = C64 PAL (6569/6526/6581),
/// 2 = C64C NTSC (8562), 3 = C64 NTSC (6567R8), 4 = early C64 NTSC (6567R56A),
/// 5 = C64 PAL-N (Drean, 6572); -1 keeps it.
#[no_mangle]
pub extern "C" fn v64_reset(model: i32, hard: i32) {
    let Some(w) = w() else { return };
    if model >= 0 {
        w.m.set_model(match model {
            1 => Model::C64,
            2 => Model::C64CNtsc,
            3 => Model::C64Ntsc,
            4 => Model::C64OldNtsc,
            5 => Model::C64PalN,
            _ => Model::C64C,
        });
    }
    if hard != 0 {
        w.m.sys.ram.copy_from_slice(&vera64_core::c64::default_ram_pattern());
    }
    w.m.hard_reset();
    w.m.sys.keys = [0; 8];
    w.m.sys.joy = [0; 2];
    w.paste.clear();
    w.taps.clear();
    w.m.sys.sid.live.clear();
}

/// The machine model now (as v64_reset numbers it), e.g. after loading a snapshot.
#[no_mangle]
pub extern "C" fn v64_model() -> i32 {
    let Some(w) = w() else { return 0 };
    match w.m.model() {
        Model::C64C => 0,
        Model::C64 => 1,
        Model::C64CNtsc => 2,
        Model::C64Ntsc => 3,
        Model::C64OldNtsc => 4,
        Model::C64PalN => 5,
    }
}

/// Canvas height: 272 lines PAL, 247 NTSC (width is always 384).
#[no_mangle]
pub extern "C" fn v64_screen_h() -> i32 {
    w().map(|w| w.m.sys.vic.screen_h() as i32).unwrap_or(272)
}

/// Frames per second × 1000 (PAL 50125, NTSC 59826).
#[no_mangle]
pub extern "C" fn v64_fps_milli() -> i32 {
    w().map(|w| (w.m.sys.vic.model.fps() * 1000.0).round() as i32).unwrap_or(50125)
}

/// Run one frame. Returns 1 if the CPU jammed.
#[no_mangle]
pub extern "C" fn v64_frame() -> i32 {
    let Some(w) = w() else { return 0 };
    let f = w.m.sys.vic.frame_count;
    // keyboard buffer feed and timed taps
    if !w.paste.is_empty() && w.m.sys.ram[0xc6] == 0 {
        let n = w.paste.len().min(10);
        for i in 0..n {
            w.m.sys.ram[0x277 + i] = w.paste.pop_front().unwrap();
        }
        w.m.sys.ram[0xc6] = n as u8;
    }
    while let Some((at, keys, down)) = w.taps.front() {
        if *at > f {
            break;
        }
        for &(c, r) in keys {
            if *down {
                w.m.sys.keys[c] |= 1 << r;
            } else {
                w.m.sys.keys[c] &= !(1 << r);
            }
        }
        w.taps.pop_front();
    }
    while w.m.sys.vic.frame_count == f {
        if w.m.step() == Event::Jam {
            return 1;
        }
    }
    let c = w.m.sys.clk;
    w.m.sys.sound_run(c);
    let s = w.m.sys.take_live().mono();
    w.audio = s;
    0
}

#[no_mangle]
pub extern "C" fn v64_frame_ptr() -> *const u8 {
    match w() {
        Some(w) => w.m.sys.vic.frame.as_ptr(),
        None => std::ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn v64_audio_ptr() -> *const i16 {
    match w() {
        Some(w) => w.audio.as_ptr(),
        None => std::ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn v64_audio_len() -> usize {
    w().map(|w| w.audio.len()).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn v64_clk_lo() -> u32 {
    w().map(|w| w.m.sys.clk as u32).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn v64_pc() -> u32 {
    w().map(|w| w.m.cpu.pc as u32).unwrap_or(0)
}

// ---------------------------------------------------------------- input

#[no_mangle]
pub extern "C" fn v64_key(col: u32, row: u32, down: i32) {
    let Some(w) = w() else { return };
    let (c, r) = ((col & 7) as usize, (row & 7) as u8);
    if down != 0 {
        w.m.sys.keys[c] |= 1 << r;
    } else {
        w.m.sys.keys[c] &= !(1 << r);
    }
}

#[no_mangle]
pub extern "C" fn v64_restore(down: i32) {
    if let Some(w) = w() {
        w.m.sys.restore_down = down != 0;
    }
}

/// port 1 or 2; bits: 1 up, 2 down, 4 left, 8 right, 16 fire.
#[no_mangle]
pub extern "C" fn v64_joy(port: u32, bits: u32) {
    if let Some(w) = w() {
        let p = if port == 1 { 0 } else { 1 };
        w.m.sys.joy[p] = (bits & 0x1f) as u8;
    }
}

/// Tap a key (col,row) for `frames` frames, optionally with SHIFT.
#[no_mangle]
pub extern "C" fn v64_tap(col: u32, row: u32, shift: i32, frames: u32) {
    let Some(w) = w() else { return };
    let start = w.taps.back().map(|t| t.0 + 1).unwrap_or(0).max(w.m.sys.vic.frame_count);
    let mut keys = vec![((col & 7) as usize, (row & 7) as u8)];
    if shift != 0 {
        keys.push((1, 7)); // LSHIFT
    }
    w.taps.push_back((start, keys.clone(), true));
    w.taps.push_back((start + frames.max(2) as u64, keys, false));
}

/// Put PETSCII bytes into the KERNAL keyboard buffer as it empties.
#[no_mangle]
pub extern "C" fn v64_paste(p: *const u8, n: usize) {
    if let Some(w) = w() {
        w.paste.extend(slice(p, n).iter().copied());
    }
}

// ---------------------------------------------------------------- media

/// Insert a .crt cartridge and reset. 0 ok, 1 not usable (reason in the export buffer).
#[no_mangle]
pub extern "C" fn v64_cart_attach(p: *const u8, n: usize) -> i32 {
    let Some(w) = w() else { return 1 };
    match vera64_core::cart::Cart::from_crt(slice(p, n)) {
        Ok(c) => {
            w.out = format!("{} cartridge \"{}\", {} KB", c.kind.name(), c.name, c.size_kb()).into_bytes();
            w.m.sys.cart = Some(Box::new(c));
            w.m.hard_reset();
            w.m.sys.sid.live.clear();
            0
        }
        Err(e) => {
            w.out = e.into_bytes();
            1
        }
    }
}

/// Remove the cartridge and reset.
#[no_mangle]
pub extern "C" fn v64_cart_detach() {
    if let Some(w) = w() {
        w.m.sys.cart = None;
        w.m.hard_reset();
    }
}

/// Press a freezer cartridge's button; 1 = pressed, 0 = no freezer.
#[no_mangle]
pub extern "C" fn v64_cart_freeze() -> i32 {
    if let Some(w) = w() {
        let at = w.m.sys.clk + 1;
        if let Some(c) = w.m.sys.cart.as_mut() {
            return c.press_freeze(at).is_ok() as i32;
        }
    }
    0
}

/// Plug in a REU of kb KB (0 removes it) and power cycle; 1 = done.
#[no_mangle]
pub extern "C" fn v64_reu(kb: u32) -> i32 {
    if let Some(w) = w() {
        if kb == 0 {
            w.m.sys.reu = None;
        } else {
            match vera64_core::reu::Reu::new(kb) {
                Ok(r) => w.m.sys.reu = Some(Box::new(r)),
                Err(_) => return 0,
            }
        }
        w.m.hard_reset();
        return 1;
    }
    0
}

/// The cartridge as a .crt (with flash writes) in the export buffer; returns its length (0: none).
#[no_mangle]
pub extern "C" fn v64_cart_save() -> usize {
    let Some(w) = w() else { return 0 };
    match w.m.sys.cart.as_ref() {
        Some(c) => {
            w.out = c.to_crt();
            w.out.len()
        }
        None => 0,
    }
}

/// Insert a .tap (the export buffer says what went in). 0 ok, 1 not a TAP.
#[no_mangle]
pub extern "C" fn v64_tape_insert(p: *const u8, n: usize) -> i32 {
    let Some(w) = w() else { return 1 };
    match vera64_core::tape::parse_tap("tape", slice(p, n)) {
        Ok(img) => {
            w.m.sys.tape_insert(Some(img));
            let cps = w.m.sys.sid.clock;
            if let Some(i) = w.m.sys.tape.image.as_ref() {
                w.out = format!("TAP v{}, {:.0} s", i.version, i.cycle_counter_total as f64 * 8.0 / cps as f64).into_bytes();
            }
            0
        }
        Err(e) => {
            w.out = e.into_bytes();
            1
        }
    }
}

/// The first program in a .t64, as a PRG in the export buffer; returns its length (0: not a T64).
#[no_mangle]
pub extern "C" fn v64_t64_prg(p: *const u8, n: usize) -> usize {
    let Some(w) = w() else { return 0 };
    match vera64_core::tape::parse_t64(slice(p, n)) {
        Ok(f) => {
            w.out = f[0].data.clone();
            w.out.len()
        }
        Err(_) => 0,
    }
}

/// A datasette key: 0 stop, 1 play, 2 forward, 3 rewind, 4 record.
#[no_mangle]
pub extern "C" fn v64_tape_key(k: u32) {
    use vera64_core::tape::Mode;
    if let Some(w) = w() {
        let m = match k {
            1 => Mode::Play,
            2 => Mode::Forward,
            3 => Mode::Rewind,
            4 => Mode::Record,
            _ => Mode::Stop,
        };
        w.m.sys.tape_control(m);
    }
}

/// A blank tape to record onto.
#[no_mangle]
pub extern "C" fn v64_tape_new() {
    if let Some(w) = w() {
        w.m.sys.tape_insert(Some(vera64_core::tape::TapImage::blank("blank")));
    }
}

#[no_mangle]
pub extern "C" fn v64_tape_eject() {
    if let Some(w) = w() {
        w.m.sys.tape_insert(None);
    }
}

/// Datasette state: bits 0-2 the key (as v64_tape_key), bit 3 motor, bit 4 a tape in,
/// bits 8-31 the counter in tenths of a second.
#[no_mangle]
pub extern "C" fn v64_tape_state() -> u32 {
    use vera64_core::tape::Mode;
    let Some(w) = w() else { return 0 };
    let t = &w.m.sys.tape;
    let k = match t.mode {
        Mode::Stop => 0,
        Mode::Play => 1,
        Mode::Forward => 2,
        Mode::Rewind => 3,
        Mode::Record => 4,
    };
    let c = (t.counter_seconds(w.m.sys.sid.clock) * 10.0) as u32;
    k | (t.motor as u32) << 3 | (t.image.is_some() as u32) << 4 | c << 8
}

/// The tape (with anything recorded) as a .tap in the export buffer; returns its length (0: none).
#[no_mangle]
pub extern "C" fn v64_tape_save() -> usize {
    let Some(w) = w() else { return 0 };
    match w.m.sys.tape.image.as_ref() {
        Some(i) => {
            w.out = i.to_tap();
            w.out.len()
        }
        None => 0,
    }
}

/// The 1581's DOS ROM, for .d81 images. 0 ok, 1 wrong size.
#[no_mangle]
pub extern "C" fn v64_dos1581(p: *const u8, n: usize) -> i32 {
    let Some(w) = w() else { return 1 };
    if n != 0x8000 {
        return 1;
    }
    w.dos81 = slice(p, n).to_vec();
    0
}

/// Which drive device 8 is: 1541, 1581, or 0 for none.
#[no_mangle]
pub extern "C" fn v64_drive_type() -> i32 {
    w().and_then(|w| w.m.sys.drive.as_ref()).map_or(0, |d| if d.kind() == vera64_core::drive::DriveKind::C1581 { 1581 } else { 1541 })
}

/// Insert a disk image; device 8 becomes the drive it needs. 0 ok, 1 not an
/// image, 2 that drive's DOS ROM is missing.
#[no_mangle]
pub extern "C" fn v64_attach(p: *const u8, n: usize) -> i32 {
    let Some(w) = w() else { return 2 };
    use vera64_core::drive::DriveKind;
    let d = slice(p, n);
    let Ok(kind) = DriveKind::for_image(d) else { return 1 };
    let rom = if kind == DriveKind::C1581 { &w.dos81 } else { &w.dos };
    if rom.is_empty() {
        return 2;
    }
    match w.m.insert_disk(d, |_| Ok(rom.clone())) {
        Ok(_) => 0,
        Err(_) => 1,
    }
}

#[no_mangle]
pub extern "C" fn v64_detach() {
    if let Some(d) = w().and_then(|w| w.m.sys.drive.as_mut()) {
        d.detach();
    }
}

/// Copy the disk image (with anything written) to an internal buffer; returns its length.
#[no_mangle]
pub extern "C" fn v64_disk_save() -> usize {
    let Some(w) = w() else { return 0 };
    let b = w.m.sys.drive.as_mut().and_then(|d| d.image_bytes()).unwrap_or_default();
    w.out = b;
    w.out.len()
}

#[no_mangle]
pub extern "C" fn v64_out_ptr() -> *const u8 {
    w().map(|w| w.out.as_ptr()).unwrap_or(std::ptr::null())
}

/// Load a PRG into RAM and set the BASIC pointers. Returns the start address.
#[no_mangle]
pub extern "C" fn v64_load_prg(p: *const u8, n: usize) -> i32 {
    let Some(w) = w() else { return -1 };
    let d = slice(p, n);
    if d.len() < 3 {
        return -1;
    }
    let start = d[0] as usize | (d[1] as usize) << 8;
    let end = (start + d.len() - 2).min(0x10000);
    w.m.sys.ram[start..end].copy_from_slice(&d[2..2 + (end - start)]);
    let e = end as u16;
    for a in [0x2d, 0x2f, 0x31, 0xae] {
        w.m.sys.ram[a] = e as u8;
        w.m.sys.ram[a + 1] = (e >> 8) as u8;
    }
    start as i32
}

/// Drive status: bit 0 LED, bit 1 motor, bits 8.. half-track (2 = track 1); -1 = no drive.
#[no_mangle]
pub extern "C" fn v64_drive_status() -> i32 {
    match w().and_then(|w| w.m.sys.drive.as_ref()) {
        Some(d) => (d.hw.led as i32) | (d.hw.motor as i32) << 1 | (d.hw.current_half_track as i32) << 8,
        None => -1,
    }
}

// ---------------------------------------------------------------- snapshots

#[no_mangle]
pub extern "C" fn v64_snapshot_save() {
    if let Some(w) = w() {
        w.snap = Some(Box::new(w.m.clone()));
    }
}

#[no_mangle]
pub extern "C" fn v64_snapshot_load() -> i32 {
    let Some(w) = w() else { return 0 };
    match &w.snap {
        Some(s) => {
            w.m = (**s).clone();
            w.m.sys.sound_live(true);
            1
        }
        None => 0,
    }
}

/// The machine as a .v64s snapshot file in the export buffer; returns its length (0 on error).
#[no_mangle]
pub extern "C" fn v64_snapshot_file() -> usize {
    let Some(w) = w() else { return 0 };
    match vera64_core::snap::save(&w.m) {
        Ok(b) => {
            w.out = b;
            w.out.len()
        }
        Err(e) => {
            w.out = e.into_bytes();
            0
        }
    }
}

/// Load a .v64s snapshot file. 0 ok, 1 not a snapshot (error text in the export buffer), 2 ROMs differ (loaded anyway).
#[no_mangle]
pub extern "C" fn v64_snapshot_file_load(p: *const u8, n: usize) -> i32 {
    let Some(w) = w() else { return 1 };
    match vera64_core::snap::load(&w.m, slice(p, n), &[&w.dos, &w.dos81]) {
        Ok(l) => {
            w.m = l.machine;
            w.m.sys.sound_live(true);
            if l.rom_mismatch.is_empty() { 0 } else { 2 }
        }
        Err(e) => {
            w.out = e.into_bytes();
            1
        }
    }
}

/// A runnable PRG of the machine as it is now, in the export buffer; returns its length (0 on error, text in the buffer).
#[no_mangle]
pub extern "C" fn v64_snapshot_prg() -> usize {
    let Some(w) = w() else { return 0 };
    match vera64_core::snapprg::build(&w.m) {
        Ok(i) => {
            w.out = i.prg;
            w.out.len()
        }
        Err(e) => {
            w.out = e.into_bytes();
            0
        }
    }
}

/// Length of the export buffer (for error texts).
#[no_mangle]
pub extern "C" fn v64_out_len() -> usize {
    w().map(|w| w.out.len()).unwrap_or(0)
}

// ---------------------------------------------------------------- screen text

/// The text screen as 25 lines of 40 ASCII characters (+ NUL); for autostart.
#[no_mangle]
pub extern "C" fn v64_screen_text() -> *const u8 {
    let Some(w) = w() else { return std::ptr::null() };
    let m = &w.m;
    let bank = 3 - (m.sys.cia2.pa_out() & 3) as usize;
    let d018 = m.sys.vic.regs[0x18];
    let base = bank * 0x4000 + (((d018 & 0xf0) as usize) << 6);
    for i in 0..1000 {
        let sc = m.sys.ram[(base + i) & 0xffff] & 0x7f;
        w.text[i] = match sc {
            0 => b'@',
            1..=26 => b'A' + sc - 1,
            32..=63 => sc,
            _ => b'#',
        };
    }
    w.text[1000] = 0;
    w.text.as_ptr()
}
