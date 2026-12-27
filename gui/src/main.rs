//! VERA64 desktop GUI: the emulator in a window with sound, keyboard and
//! joystick, disk/PRG handling, snapshots, a debugger panel, and an optional
//! MCP server so Vera can drive the very machine you are looking at.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Licensed under the GNU General Public License v3 or later.

// no console window behind the GUI on Windows
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod audio;
mod keys;

use eframe::egui;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use vera64_core::openroms;
use vera64_core::vic::{SCREEN_H, SCREEN_W};
use vera64_core::vic::VicModel;
use vera64_core::controlport::Device;
use vera64_dbg::server::{handle, Session};
use vera64_dbg::shot::PALETTE;


#[derive(PartialEq, Clone, Copy)]
enum Autostart {
    Idle,
    WaitReady(u32),
    WaitLoaded(u32, bool),
    /// a PRG to load once BASIC is up (loading it before then, the cold start wipes it)
    WaitReadyPrg(u32),
}

struct App {
    /// the last profiler report, refreshed twice a second while the panel shows it
    prof_cache: Option<(Instant, Value)>,
    /// the PRG that Autostart::WaitReadyPrg will load
    prg_pending: Option<String>,
    sess: Arc<Mutex<Session>>,
    roms: String,
    tex: Option<egui::TextureHandle>,
    rgba: Vec<u8>,
    /// the C call whose variables the debugger shows (0 = innermost)
    var_frame: usize,
    /// canvas height (272 PAL, 247 NTSC) and frames per second of the machine
    screen_h: usize,
    paln: bool,
    fps: f64,
    paused: bool,
    warp: bool,
    started: Instant,
    frames_run: f64,
    speed_window: (Instant, u64),
    speed: f64,
    audio: Option<audio::AudioOut>,
    audio_err: Option<String>,
    show_debug: bool,
    show_keys: bool,
    show_roms: bool,
    show_about: bool,
    conv: Convert,
    /// the ROMs window: the server's last answer, and the files picked but not applied yet
    rom_state: Value,
    rom_pick: std::collections::BTreeMap<String, String>,
    mem_addr: String,
    bp_addr: String,
    held: Vec<(egui::Key, Vec<&'static str>, u64)>,
    /// Releases held back so a quick tap lasts at least a few frames.
    pending_release: Vec<(u64, Vec<&'static str>)>,
    /// the picture on screen, and the size of a C64 pixel in it
    view: (egui::Rect, f32),
    /// the pointer is on it, with no menu or window in between
    over_view: bool,
    /// the host's pointer belongs to the C64's mouse (Alt+M or middle click lets go)
    grabbed: bool,
    /// mouse movement too small for a count yet
    mouse_rest: (f32, f32),
    joy_cursor: bool,
    joy_port: usize,
    joy_state: u8,
    message: (String, Instant),
    mcp_addr: Option<String>,
    mcp_token: Option<String>,
    disk: Option<PathBuf>,
    autostart: Autostart,
    last_dir: Option<PathBuf>,
    recording: bool,
    busy: bool,
    last_nudge: Instant,
    pal_aspect: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, opts: Opts) -> App {
        let stored = |k: &str| cc.storage.and_then(|s| s.get_string(k));
        // The C64 starts on the built-in Open ROMs, unless --roms or $VERA64_ROMS
        // names a folder. A remembered folder (if it is still there) gives the
        // choices in the ROMs window, and the 1581's ROM.
        let remembered = stored("roms").filter(|r| !r.is_empty()).map(|r| resolve_roms(&r)).filter(|r| Path::new(r).is_dir());
        let explicit = opts.roms.is_some() || std::env::var("VERA64_ROMS").is_ok_and(|v| !v.is_empty());
        let roms = match (&opts.roms, remembered) {
            (Some(r), _) => resolve_roms(r),
            (None, Some(d)) if !explicit => format!("open?{}", d),
            _ => vera64_dbg::default_roms(),
        };
        let mut start_err = None;
        let sess = Session::new(&roms).or_else(|e| {
            start_err = Some(format!("{} (started on the built-in ROMs)", e));
            Session::new(openroms::PATH)
        });
        let sess = match sess {
            Ok(s) => s,
            Err(e) => {
                eprintln!("vera64-gui: {}", e);
                std::process::exit(1);
            }
        };
        let sess = Arc::new(Mutex::new(sess));
        let audio = audio::AudioOut::open();
        let (audio, audio_err) = match audio {
            Ok(a) => (Some(a), None),
            Err(e) => (None, Some(e)),
        };
        {
            let mut s = sess.lock().unwrap();
            s.m.sys.sound_live(audio.is_some());
            if let Some(m) = &opts.model {
                let _ = handle(&mut s, &json!({"cmd":"reset","model":m}));
            }
        }
        let mut app = App {
            sess,
            roms,
            tex: None,
            rgba: vec![0; SCREEN_W * SCREEN_H * 4],
            var_frame: 0,
            screen_h: SCREEN_H,
            paln: false,
            fps: 985248.0 / (312.0 * 63.0),
            paused: false,
            warp: false,
            started: Instant::now(),
            frames_run: 0.0,
            speed_window: (Instant::now(), 0),
            speed: 0.0,
            audio,
            audio_err,
            show_debug: false,
            show_keys: false,
            show_roms: false,
            show_about: false,
            conv: Convert::default(),
            rom_state: Value::Null,
            rom_pick: Default::default(),
            mem_addr: "$0400".into(),
            bp_addr: String::new(),
            held: Vec::new(),
            pending_release: Vec::new(),
            view: (egui::Rect::NOTHING, 1.0),
            over_view: false,
            grabbed: false,
            mouse_rest: (0.0, 0.0),
            joy_cursor: false,
            joy_port: 2,
            joy_state: 0,
            message: (String::new(), Instant::now()),
            mcp_addr: None,
            mcp_token: opts.token.clone(),
            disk: None,
            autostart: Autostart::Idle,
            last_dir: stored("last_dir").map(PathBuf::from),
            recording: false,
            busy: false,
            last_nudge: Instant::now(),
            pal_aspect: stored("pal_aspect").map(|v| v == "1").unwrap_or(false),
            prof_cache: None,
            prg_pending: None,
        };
        if let Some(e) = start_err {
            app.say(e);
        }
        // ROMs picked in an earlier run (those still there); a folder on the command line goes first
        if let Some(j) = stored("rom_files").filter(|_| !explicit).and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            let mut req = json!({"cmd":"roms"});
            for c in ["basic", "kernal", "chargen", "dos1541", "dos1581"] {
                if let Some(p) = j[c].as_str().filter(|p| *p == openroms::PATH || Path::new(p).is_file()) {
                    req[c] = json!(p);
                }
            }
            if let Err(e) = app.cmd(req) {
                app.say(format!("The ROMs picked last time didn't load: {}", e));
            }
            app.after_reset();
        }
        app.rom_state = app.cmd(json!({"cmd":"roms"})).unwrap_or(Value::Null);
        if let Some(addr) = &opts.mcp {
            app.start_mcp(addr.clone());
        }
        if let Some(f) = &opts.file {
            app.open_file(Path::new(f), true);
        }
        if let Some(d) = &opts.dbg {
            match app.cmd(json!({"cmd":"debuginfo","path":d})) {
                Ok(r) => app.say(format!("Debug info: {} lines in {} files", r["lines"], r["files"])),
                Err(e) => app.say(format!("Cannot load debug info: {}", e)),
            }
        }
        app
    }

    fn say(&mut self, m: impl Into<String>) {
        self.message = (m.into(), Instant::now());
    }

    fn cmd(&mut self, v: Value) -> Result<Value, String> {
        let mut s = self.sess.lock().unwrap_or_else(|e| e.into_inner());
        handle(&mut s, &v)
    }

    fn start_mcp(&mut self, addr: String) {
        match std::net::TcpListener::bind(&addr) {
            Ok(l) => {
                let sess = self.sess.clone();
                let token = self.mcp_token.clone();
                std::thread::spawn(move || vera64_dbg::mcp::serve_http_shared(sess, l, token));
                self.say(format!("MCP server on http://{}/mcp", addr));
                self.mcp_addr = Some(addr);
            }
            Err(e) => self.say(format!("MCP: cannot listen on {}: {}", addr, e)),
        }
    }

    /// Open a disk image or PRG (attach + autostart, or load + RUN).
    fn open_file(&mut self, p: &Path, autostart: bool) {
        let resolved = resolve_input(p);
        let p = resolved.as_path();
        let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if let Some(d) = p.parent() {
            if !d.as_os_str().is_empty() && d.is_dir() {
                self.last_dir = Some(d.to_path_buf());
            }
        }
        let path = p.to_string_lossy().to_string();
        match ext.as_str() {
            "d64" | "g64" | "d81" => {
                if autostart {
                    let _ = self.cmd(json!({"cmd":"reset","keep_cart":false}));
                    self.after_reset();
                }
                match self.cmd(json!({"cmd":"drive","attach":path})) {
                    Ok(_) => {
                        self.disk = Some(p.to_path_buf());
                        if autostart {
                            self.autostart = Autostart::WaitReady(0);
                            self.say(format!("Autostarting {}", file_name(p)));
                        } else {
                            self.say(format!("Inserted {}", file_name(p)));
                        }
                    }
                    Err(e) => self.say(format!("Cannot attach {}: {}", path, e)),
                }
            }
            "v64s" => self.load_snapshot_file(p),
            "tap" | "t64" => {
                let k = if autostart { "autostart" } else { "insert" };
                match self.cmd(json!({"cmd":"tape", k: path})) {
                    Ok(_) => self.say(format!("{} {}", if autostart { "Autostarting" } else { "Tape in:" }, file_name(p))),
                    Err(e) => self.say(format!("Cannot use {}: {}", file_name(p), e)),
                }
            }
            "crt" => match self.cmd(json!({"cmd":"cart","attach":path})) {
                Ok(r) => self.say(format!("{} cartridge \"{}\" ({} KB) inserted", r["type"].as_str().unwrap_or(""), r["name"].as_str().unwrap_or(""), r["size_kb"])),
                Err(e) => self.say(format!("Cannot attach {}: {}", file_name(p), e)),
            },
            "prg" | "p00" if autostart && !self.screen_ready() => {
                // still booting: load and RUN once READY. is up
                self.prg_pending = Some(path.clone());
                self.autostart = Autostart::WaitReadyPrg(0);
                self.say(format!("Starting {}", file_name(p)));
            }
            "prg" | "p00" => {
                match self.cmd(json!({"cmd":"load_prg","path":path})) {
                    Ok(_) => {
                        if autostart {
                            let _ = self.cmd(json!({"cmd":"paste","text":"RUN\r"}));
                        }
                        self.say(format!("Loaded {}", file_name(p)));
                    }
                    Err(e) => self.say(format!("Cannot load {}: {}", path, e)),
                }
            }
            _ => self.say(format!("Don't know what to do with {}", file_name(p))),
        }
    }

    fn after_reset(&mut self) {
        let live = self.audio.is_some();
        let mut s = self.sess.lock().unwrap_or_else(|e| e.into_inner());
        s.m.sys.sound_live(live);
        self.held.clear();
        self.pending_release.clear();
        s.m.sys.keys = [0; 8];
        s.m.sys.joy = [0; 2];
        // the frame rate may have changed (PAL/NTSC): restart the pacing clock
        self.fps = s.m.sys.vic.model.fps();
        self.started = Instant::now();
        self.frames_run = 0.0;
    }

    /// Run emulation for this UI frame. Returns false if the session was busy (MCP).
    fn emulate(&mut self) -> bool {
        let Ok(mut s) = self.sess.try_lock() else {
            self.busy = true;
            return false;
        };
        self.busy = false;
        let now = Instant::now();
        let mut to_run: u32 = 0;
        if !self.paused {
            if self.warp {
                to_run = u32::MAX; // bounded by time below
            } else {
                // wall clock at the machine's speed (PAL 50.12, NTSC 59.83 frames/s), nudged by the sound queue so the
                // two clocks can't drift apart (short queue: one frame more,
                // long queue: one frame less)
                let due = now.duration_since(self.started).as_secs_f64() * self.fps;
                let n = (due - self.frames_run).floor();
                if n > 4.0 {
                    self.frames_run = due - 1.0;
                }
                let mut n = n.clamp(0.0, 4.0) as i64;
                if let (Some(a), true) = (&self.audio, self.last_nudge.elapsed().as_millis() >= 200) {
                    self.last_nudge = now;
                    let q = a.queued_ms();
                    if q < 25.0 {
                        n += 1;
                        self.frames_run -= 1.0;
                    } else if q > 120.0 && n > 0 {
                        n -= 1;
                        self.frames_run += 1.0;
                    }
                }
                to_run = n.max(0) as u32;
            }
        } else {
            self.started = now;
            self.frames_run = 0.0;
        }
        let t0 = Instant::now();
        let mut ran = 0u64;
        while ran < to_run as u64 {
            let (why, detail) = s.run(None, Some(1), None, None);
            ran += 1;
            if why != "frames" {
                self.paused = true;
                self.show_debug = true;
                let d = if detail.is_null() || detail == json!({}) { String::new() } else { format!(" {}", detail) };
                self.message = (format!("Stopped: {}{}", why, d), Instant::now());
                break;
            }
            if self.warp && t0.elapsed().as_secs_f64() > 0.014 {
                break;
            }
        }
        if !self.warp {
            self.frames_run += ran as f64;
        }
        // speed meter
        self.speed_window.1 += ran;
        let el = self.speed_window.0.elapsed().as_secs_f64();
        if el > 0.5 {
            self.speed = self.speed_window.1 as f64 / el / self.fps * 100.0;
            self.speed_window = (Instant::now(), 0);
        }
        // joystick
        let port = self.joy_port - 1;
        s.m.sys.joy[port] = self.joy_state;
        s.m.sys.joy[1 - port] = 0;
        // sound
        let smp = s.m.sys.take_live();
        if let Some(a) = &self.audio {
            if !self.warp && !self.paused {
                a.push(&smp);
            }
        }
        // picture
        self.fps = s.m.sys.vic.model.fps();
        self.paln = s.m.sys.vic.model == VicModel::Mos6572;
        if self.screen_h != s.m.sys.vic.screen_h() {
            self.screen_h = s.m.sys.vic.screen_h();
            self.rgba = vec![0; SCREEN_W * self.screen_h * 4];
        }
        for (i, &c) in s.m.sys.vic.frame.iter().enumerate() {
            let p = PALETTE[(c & 15) as usize];
            self.rgba[i * 4..i * 4 + 4].copy_from_slice(&[p[0], p[1], p[2], 255]);
        }
        let f = s.m.sys.vic.frame_count;
        drop(s);
        let due: Vec<_> = self.pending_release.iter().filter(|(d, _)| *d <= f).map(|(_, k)| k.clone()).collect();
        self.pending_release.retain(|(d, _)| *d > f);
        for k in due {
            self.press(&k, false);
        }
        self.step_autostart();
        true
    }

    fn load_snapshot_file(&mut self, p: &Path) {
        match self.cmd(json!({"cmd":"snapshot_load","path":p.to_string_lossy()})) {
            Ok(r) => {
                let w = r["warning"].as_str().map(|w| format!(" ({})", w)).unwrap_or_default();
                self.say(format!("Loaded {}{}", file_name(p), w));
            }
            Err(e) => self.say(format!("Cannot load {}: {}", file_name(p), e)),
        }
    }

    fn screen_ready(&self) -> bool {
        let s = self.sess.lock().unwrap_or_else(|e| e.into_inner());
        vera64_dbg::server::screen_text(&s.m).contains("READY.")
    }

    fn step_autostart(&mut self) {
        let st = self.autostart;
        if st == Autostart::Idle {
            return;
        }
        let text = {
            let s = self.sess.lock().unwrap_or_else(|e| e.into_inner());
            vera64_dbg::server::screen_text(&s.m)
        };
        match st {
            Autostart::WaitReady(n) => {
                if text.contains("READY.") {
                    let _ = self.cmd(json!({"cmd":"paste","text":"LOAD\"*\",8,1\r"}));
                    self.autostart = Autostart::WaitLoaded(0, false);
                } else if n > 600 {
                    self.autostart = Autostart::Idle;
                } else {
                    self.autostart = Autostart::WaitReady(n + 1);
                }
            }
            Autostart::WaitLoaded(n, seen) => {
                let seen = seen || text.contains("LOADING") || text.contains("SEARCHING");
                if seen && text.trim_end().ends_with("READY.") {
                    let _ = self.cmd(json!({"cmd":"paste","text":"RUN\r"}));
                    self.autostart = Autostart::Idle;
                } else if n > 50 * 300 || (!seen && n > 50 * 20) {
                    self.autostart = Autostart::Idle;
                    self.say("Autostart gave up (no LOADING/READY.)");
                } else {
                    self.autostart = Autostart::WaitLoaded(n + 1, seen);
                }
            }
            Autostart::WaitReadyPrg(n) => {
                if text.contains("READY.") {
                    self.autostart = Autostart::Idle;
                    if let Some(path) = self.prg_pending.take() {
                        match self.cmd(json!({"cmd":"load_prg","path":path})) {
                            Ok(_) => {
                                let _ = self.cmd(json!({"cmd":"paste","text":"RUN\r"}));
                            }
                            Err(e) => self.say(format!("Cannot load {}: {}", path, e)),
                        }
                    }
                } else if n > 600 {
                    self.autostart = Autostart::Idle;
                } else {
                    self.autostart = Autostart::WaitReadyPrg(n + 1);
                }
            }
            Autostart::Idle => {}
        }
    }

    /// What each control port has (from the running machine; nothing while it's busy).
    fn mouse_ports(&self) -> [Device; 2] {
        match self.sess.try_lock() {
            Ok(s) => [s.m.sys.ports.port[0].device, s.m.sys.ports.port[1].device],
            Err(_) => [Device::None; 2],
        }
    }

    fn grab(&mut self, ctx: &egui::Context, on: bool) {
        if self.grabbed == on {
            return;
        }
        self.grabbed = on;
        self.mouse_rest = (0.0, 0.0);
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(!on));
        if on {
            // not every system can lock the pointer in place: confining it will do then
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(egui::CursorGrab::Confined));
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(egui::CursorGrab::Locked));
            self.say("The mouse is the C64's now: Alt+M or a middle click gives it back");
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(egui::CursorGrab::None));
        }
    }

    /// The host's mouse as a 1351 (once a click on the picture has captured it)
    /// or as a pair of paddles (where the pointer is over the picture).
    fn pointer_input(&mut self, ctx: &egui::Context) {
        let dev = self.mouse_ports();
        if dev == [Device::None; 2] {
            if self.grabbed {
                let free = self.sess.try_lock().is_ok();
                if free {
                    self.grab(ctx, false);
                }
            }
            return;
        }
        let has_mouse = dev.contains(&Device::Mouse1351);
        let (rect, k) = self.view;
        let x11 = cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_none();
        let (pos, down, middle, pressed, moved, focused) = ctx.input(|i| {
            let mv: Vec<egui::Vec2> = i.events.iter().filter_map(|e| if let egui::Event::MouseMoved(d) = e { Some(*d) } else { None }).collect();
            let mut raw = mv.iter().fold(egui::Vec2::ZERO, |a, b| a + *b);
            // while a client holds the pointer, X11 hands it every raw motion twice
            if self.grabbed && x11 && mv.len() % 2 == 0 && mv.chunks(2).all(|c| c[0] == c[1]) {
                raw *= 0.5;
            }
            (
                i.pointer.latest_pos(),
                (i.pointer.primary_down(), i.pointer.secondary_down()),
                i.pointer.button_pressed(egui::PointerButton::Middle),
                i.pointer.primary_pressed(),
                raw,
                i.focused,
            )
        });
        let over = self.over_view && pos.is_some_and(|p| rect.contains(p));
        if self.grabbed && (middle || !focused || !has_mouse) {
            self.grab(ctx, false);
        } else if !self.grabbed && has_mouse && over && pressed {
            // this click only captures
            self.grab(ctx, true);
            return;
        }
        let mut step = (0, 0);
        if self.grabbed {
            // two counts are one C64 pixel
            let v = (self.mouse_rest.0 + moved.x * 2.0 / k, self.mouse_rest.1 + moved.y * 2.0 / k);
            step = (v.0.trunc() as i32, v.1.trunc() as i32);
            self.mouse_rest = (v.0.fract(), v.1.fract());
        }
        let grabbed = self.grabbed;
        if let Ok(mut s) = self.sess.try_lock() {
            for p in 0..2 {
                match dev[p] {
                    Device::Mouse1351 if grabbed => {
                        s.m.sys.ports.move_mouse(p, step.0, step.1);
                        s.m.sys.ports.port[p].buttons = down;
                    }
                    Device::Paddles if over => {
                        let q = pos.unwrap();
                        let f = |v: f32, lo: f32, len: f32| (255.0 - ((v - lo) / len).clamp(0.0, 1.0) * 255.0) as u8;
                        s.m.sys.ports.port[p].paddle = (f(q.x, rect.left(), rect.width()), f(q.y, rect.top(), rect.height()));
                        s.m.sys.ports.port[p].buttons = down;
                    }
                    _ => {}
                }
            }
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        let (events, dropped, wants_kb) = ctx.input(|i| (i.events.clone(), i.raw.dropped_files.clone(), false || i.focused == false));
        let typing_in_ui = ctx.egui_wants_keyboard_input();
        let _ = wants_kb;
        for f in dropped {
            let p = f.path().to_path_buf();
            if !p.as_os_str().is_empty() {
                self.open_file(&p, true);
            }
        }
        for e in events {
            match e {
                egui::Event::Key { key, pressed, repeat, modifiers, .. } => {
                    if repeat {
                        continue;
                    }
                    // host shortcuts
                    if pressed && modifiers.alt && key == egui::Key::M {
                        let g = !self.grabbed && self.mouse_ports().iter().any(|d| *d == Device::Mouse1351);
                        self.grab(ctx, g);
                        continue;
                    }
                    if pressed {
                        match key {
                            egui::Key::F9 => { self.paused = !self.paused; continue; }
                            egui::Key::F10 => { self.warp = !self.warp; continue; }
                            egui::Key::F11 => { self.show_debug = !self.show_debug; continue; }
                            egui::Key::F12 => { let _ = self.cmd(json!({"cmd":"reset","hard": modifiers.shift,"keep_drive":true})); self.after_reset(); continue; }
                            _ => {}
                        }
                    }
                    if typing_in_ui {
                        continue;
                    }
                    if self.joy_cursor {
                        if let Some(bit) = keys::joy_bit(key) {
                            if pressed { self.joy_state |= bit } else { self.joy_state &= !bit }
                            continue;
                        }
                    }
                    if key == egui::Key::PageUp {
                        let mut s = self.sess.lock().unwrap_or_else(|e| e.into_inner());
                        s.m.sys.restore_down = pressed;
                        continue;
                    }
                    if pressed {
                        if let Some(ck) = keys::map_key(key, modifiers) {
                            let f = self.press(&ck, true);
                            self.held.push((key, ck, f));
                        }
                    } else if let Some(i) = self.held.iter().position(|(k, _, _)| *k == key) {
                        let (_, ck, f) = self.held.remove(i);
                        let now = self.sess.lock().map(|s| s.m.sys.vic.frame_count).unwrap_or(0);
                        if now < f + 3 {
                            self.pending_release.push((f + 3, ck));
                        } else {
                            self.press(&ck, false);
                        }
                    }
                }
                egui::Event::Text(t) => {
                    if typing_in_ui {
                        continue;
                    }
                    // symbols are typed as their C64 key (with the C64's own shift)
                    let sym: String = t.chars().filter(|c| !c.is_ascii_alphanumeric() && *c != ' ').collect();
                    if !sym.is_empty() {
                        let mut s = self.sess.lock().unwrap_or_else(|e| e.into_inner());
                        let _ = s.schedule_type(&sym, 2, 1);
                    }
                }
                egui::Event::WindowFocused(false) => {
                    // release everything so no key sticks
                    let held = std::mem::take(&mut self.held);
                    for (_, ck, _) in held {
                        self.press(&ck, false);
                    }
                    self.joy_state = 0;
                }
                _ => {}
            }
        }
    }

    /// Press or release C64 keys; returns the current frame number.
    fn press(&mut self, ck: &[&'static str], down: bool) -> u64 {
        let mut s = self.sess.lock().unwrap_or_else(|e| e.into_inner());
        for k in ck {
            if let Some((c, r)) = vera64_dbg::server::key_pos(k) {
                if down {
                    s.m.sys.keys[c] |= 1 << r;
                } else {
                    s.m.sys.keys[c] &= !(1 << r);
                }
            }
        }
        s.m.sys.vic.frame_count
    }

    fn pick(&self, title: &str, exts: &[&str]) -> Option<PathBuf> {
        let mut d = rfd::FileDialog::new().set_title(title).add_filter(exts.join("/"), exts);
        if let Some(dir) = self.start_dir() { d = d.set_directory(dir); }
        d.pick_file()
    }

    fn save_dialog(&self, title: &str, name: &str, exts: &[&str]) -> Option<PathBuf> {
        let mut d = rfd::FileDialog::new().set_title(title).set_file_name(name).add_filter(exts.join("/"), exts);
        if let Some(dir) = self.start_dir() { d = d.set_directory(dir); }
        d.save_file()
    }

    /// Where the file dialogs start: the last folder actually used if it still
    /// exists, otherwise the folder the program is in (where the disk images
    /// and ROMs usually sit).
    fn start_dir(&self) -> Option<PathBuf> {
        self.last_dir.clone().filter(|d| d.is_dir()).or_else(exe_dir)
    }

    fn menus(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("Autostart disk or PRG…").clicked() {
                    ui.close();
                    if let Some(p) = self.pick("Autostart", &["d64", "g64", "d81", "prg", "p00", "tap", "t64"]) {
                        self.open_file(&p, true);
                    }
                }
                if ui.button("Insert disk…").clicked() {
                    ui.close();
                    if let Some(p) = self.pick("Insert disk", &["d64", "g64", "d81"]) {
                        self.open_file(&p, false);
                    }
                }
                if ui.button("Load PRG into memory…").clicked() {
                    ui.close();
                    if let Some(p) = self.pick("Load PRG", &["prg", "p00"]) {
                        self.open_file(&p, false);
                    }
                }
                ui.separator();
                if ui.button("Attach cartridge…").clicked() {
                    ui.close();
                    if let Some(p) = self.pick("Attach cartridge", &["crt"]) {
                        self.open_file(&p, true);
                    }
                }
                let has_cart = self.cmd(json!({"cmd":"cart"})).map(|r| r["attached"] == true).unwrap_or(false);
                if ui.add_enabled(has_cart, egui::Button::new("Save cartridge image as…")).clicked() {
                    ui.close();
                    if let Some(p) = self.save_dialog("Save cartridge", "cartridge.crt", &["crt"]) {
                        match self.cmd(json!({"cmd":"cart","save":p.to_string_lossy()})) {
                            Ok(_) => self.say(format!("Saved {}", file_name(&p))),
                            Err(e) => self.say(e),
                        }
                    }
                }
                if ui.add_enabled(has_cart, egui::Button::new("Detach cartridge")).clicked() {
                    ui.close();
                    let _ = self.cmd(json!({"cmd":"cart","detach":true}));
                    self.say("Cartridge removed");
                }
                // freezers (Action Replay, Atomic Power, Retro Replay, Final Cartridge III)
                if ui.add_enabled(has_cart, egui::Button::new("Freeze (cartridge button)")).clicked() {
                    ui.close();
                    match self.cmd(json!({"cmd":"cart","freeze":true})) {
                        Ok(_) => self.say("Freeze button pressed"),
                        Err(e) => self.say(e),
                    }
                }
                ui.separator();
                let reu = self.cmd(json!({"cmd":"reu"})).ok().and_then(|r| r["size_kb"].as_u64());
                ui.menu_button(match reu { Some(k) => format!("REU: {} KB", k), None => "REU: none".into() }, |ui| {
                    ui.menu_button("Create REU", |ui| {
                        for (label, kb) in [("1700 (128 KB)", 128u64), ("1764 (256 KB)", 256), ("1750 (512 KB)", 512), ("1 MB", 1024), ("2 MB", 2048), ("4 MB", 4096), ("8 MB", 8192), ("16 MB", 16384)] {
                            if ui.radio(reu == Some(kb), label).clicked() {
                                ui.close();
                                match self.cmd(json!({"cmd":"reu","size":kb})) {
                                    Ok(_) => self.say(format!("A blank {} REU plugged in (reset to let programs find it)", label)),
                                    Err(e) => self.say(e),
                                }
                            }
                        }
                    });
                    if ui.button("Load REU image…").clicked() {
                        ui.close();
                        if let Some(p) = self.pick("Load REU image", &["reu", "bin", "raw"]) {
                            match self.cmd(json!({"cmd":"reu","load":p.to_string_lossy()})) {
                                Ok(r) => self.say(format!("{} loaded into a {} KB REU", file_name(&p), r["size_kb"])),
                                Err(e) => self.say(format!("Cannot load {}: {}", file_name(&p), e)),
                            }
                        }
                    }
                    if ui.add_enabled(reu.is_some(), egui::Button::new("Save REU image as…")).clicked() {
                        ui.close();
                        let name = format!("reu-{}k.reu", reu.unwrap_or(0));
                        if let Some(p) = self.save_dialog("Save REU image", &name, &["reu"]) {
                            match self.cmd(json!({"cmd":"reu","save":p.to_string_lossy()})) {
                                Ok(_) => self.say(format!("Saved {}", file_name(&p))),
                                Err(e) => self.say(e),
                            }
                        }
                    }
                    if ui.add_enabled(reu.is_some(), egui::Button::new("Remove REU")).clicked() {
                        ui.close();
                        let _ = self.cmd(json!({"cmd":"reu","detach":true}));
                        self.say("REU removed");
                    }
                });
                let geo = self.cmd(json!({"cmd":"georam"})).ok().and_then(|r| r["size_kb"].as_u64());
                ui.menu_button(match geo { Some(k) => format!("GeoRAM: {} KB", k), None => "GeoRAM: none".into() }, |ui| {
                    for kb in [512u64, 1024, 2048, 4096] {
                        let label = if kb == 512 { "Plug in 512 KB (the original)".to_string() } else { format!("Plug in {} MB", kb / 1024) };
                        if ui.radio(geo == Some(kb), label).clicked() {
                            ui.close();
                            match self.cmd(json!({"cmd":"georam","size":kb})) {
                                Ok(_) => self.say(format!("A blank {} KB GeoRAM plugged in{}", kb, if reu.is_some() { " in the REU's place" } else { "" })),
                                Err(e) => self.say(e),
                            }
                        }
                    }
                    if ui.button("Load GeoRAM image…").clicked() {
                        ui.close();
                        if let Some(p) = self.pick("Load GeoRAM image", &["bin", "raw", "geo"]) {
                            match self.cmd(json!({"cmd":"georam","load":p.to_string_lossy()})) {
                                Ok(r) => self.say(format!("{} loaded into a {} KB GeoRAM", file_name(&p), r["size_kb"])),
                                Err(e) => self.say(format!("Cannot load {}: {}", file_name(&p), e)),
                            }
                        }
                    }
                    if ui.add_enabled(geo.is_some(), egui::Button::new("Save GeoRAM image as…")).clicked() {
                        ui.close();
                        if let Some(p) = self.save_dialog("Save GeoRAM image", "georam.bin", &["bin"]) {
                            match self.cmd(json!({"cmd":"georam","save":p.to_string_lossy()})) {
                                Ok(_) => self.say(format!("Saved {}", file_name(&p))),
                                Err(e) => self.say(e),
                            }
                        }
                    }
                    if ui.add_enabled(geo.is_some(), egui::Button::new("Remove GeoRAM")).clicked() {
                        ui.close();
                        let _ = self.cmd(json!({"cmd":"georam","detach":true}));
                        self.say("GeoRAM removed");
                    }
                });
                ui.separator();
                if ui.button("Load debug info (cc65 / KickAssembler .dbg)…").clicked() {
                    ui.close();
                    if let Some(p) = self.pick("Load debug info", &["dbg"]) {
                        match self.cmd(json!({"cmd":"debuginfo","path":p.to_string_lossy()})) {
                            Ok(r) => {
                                self.say(format!("Debug info: {} lines in {} files ({} sources found)", r["lines"], r["files"], r["sources_found"]));
                                self.show_debug = true;
                            }
                            Err(e) => self.say(format!("Cannot load debug info: {}", e)),
                        }
                    }
                }
                ui.separator();
                let has_disk = self.disk.is_some();
                if ui.add_enabled(has_disk, egui::Button::new("Save disk image as…")).clicked() {
                    ui.close();
                    let name = self.disk.as_ref().map(|p| file_name(p)).unwrap_or_else(|| "disk.d64".into());
                    if let Some(p) = self.save_dialog("Save disk image", &name, if name.to_ascii_lowercase().ends_with(".d81") { &["d81"] } else { &["d64", "g64"] }) {
                        match self.cmd(json!({"cmd":"drive","save":p.to_string_lossy()})) {
                            Ok(_) => self.say(format!("Saved {}", file_name(&p))),
                            Err(e) => self.say(format!("Save failed: {}", e)),
                        }
                    }
                }
                if ui.add_enabled(has_disk, egui::Button::new("Eject disk")).clicked() {
                    ui.close();
                    let _ = self.cmd(json!({"cmd":"drive","detach":true}));
                    self.disk = None;
                    self.say("Disk ejected");
                }
                ui.separator();
                if ui.button("Screenshot…").clicked() {
                    ui.close();
                    if let Some(p) = self.save_dialog("Screenshot", "vera64.png", &["png"]) {
                        let _ = self.cmd(json!({"cmd":"screenshot","path":p.to_string_lossy()}));
                        self.say(format!("Saved {}", file_name(&p)));
                    }
                }
                let rec = if self.recording { "Stop recording sound…" } else { "Record sound" };
                if ui.button(rec).clicked() {
                    ui.close();
                    if self.recording {
                        if let Some(p) = self.save_dialog("Save recording", "vera64.wav", &["wav"]) {
                            match self.cmd(json!({"cmd":"audio","save":p.to_string_lossy()})) {
                                Ok(v) => self.say(format!("Saved {:.1} s to {}", v["seconds"].as_f64().unwrap_or(0.0), file_name(&p))),
                                Err(e) => self.say(e),
                            }
                        } else {
                            let _ = self.cmd(json!({"cmd":"audio","record":false}));
                        }
                        self.recording = false;
                    } else {
                        let _ = self.cmd(json!({"cmd":"audio","record":true}));
                        self.recording = true;
                        self.say("Recording sound…");
                    }
                }
                ui.separator();
                let audio_in = self.cmd(json!({"cmd":"audio"})).ok().map(|r| r["input"].clone()).unwrap_or(Value::Null);
                let attached = audio_in["attached"].as_bool().unwrap_or(false);
                if ui.button("Audio in (WAV)…").clicked() {
                    ui.close();
                    if let Some(p) = self.pick("Audio in (WAV)", &["wav"]) {
                        match self.cmd(json!({"cmd":"audio","input":p.to_string_lossy()})) {
                            Ok(v) => self.say(format!("Audio in: {} ({:.1} s, SID EXT IN)", file_name(&p), v["input"]["duration"].as_f64().unwrap_or(0.0))),
                            Err(e) => self.say(format!("Cannot feed {}: {}", file_name(&p), e)),
                        }
                    }
                }
                if ui.button("Queue audio in (WAV)…").clicked() {
                    ui.close();
                    if let Some(p) = self.pick("Queue audio in (WAV)", &["wav"]) {
                        match self.cmd(json!({"cmd":"audio","queue":p.to_string_lossy()})) {
                            Ok(v) => self.say(format!("Queued {} for audio in ({} queued)", file_name(&p), v["input"]["queued"].as_u64().unwrap_or(0))),
                            Err(e) => self.say(format!("Cannot queue {}: {}", file_name(&p), e)),
                        }
                    }
                }
                if attached {
                    let cur = audio_in["file"].as_str().map(|f| file_name(Path::new(f))).unwrap_or_default();
                    ui.label(format!("EXT IN  {}  {:.1}/{:.1} s{}", cur,
                        audio_in["seconds"].as_f64().unwrap_or(0.0), audio_in["duration"].as_f64().unwrap_or(0.0),
                        match audio_in["queued"].as_u64().unwrap_or(0) { 0 => String::new(), n => format!(" (+{} queued)", n) }));
                    let mut lp = audio_in["loop"].as_bool().unwrap_or(true);
                    if ui.checkbox(&mut lp, "Loop audio in (playlist)").changed() {
                        let _ = self.cmd(json!({"cmd":"audio","loop":lp}));
                    }
                    let mut lv = audio_in["level"].as_f64().unwrap_or(1.0) as f32;
                    if ui.add(egui::Slider::new(&mut lv, 0.0..=2.0).text("Audio in level")).changed() {
                        let _ = self.cmd(json!({"cmd":"audio","level":lv as f64}));
                    }
                }
                if ui.add_enabled(attached, egui::Button::new("Stop audio in")).clicked() {
                    ui.close();
                    let _ = self.cmd(json!({"cmd":"audio","input_off":true}));
                    self.say("Audio in stopped");
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            let tape = self.cmd(json!({"cmd":"tape"})).unwrap_or(Value::Null);
            let inserted = tape["inserted"] == true;
            let label = if inserted {
                format!("Tape: {} {:.0}s", tape["key"].as_str().unwrap_or(""), tape["counter_s"].as_f64().unwrap_or(0.0))
            } else {
                "Tape".to_string()
            };
            ui.menu_button(label, |ui| {
                if ui.button("Insert tape (.tap / .t64)…").clicked() {
                    ui.close();
                    if let Some(p) = self.pick("Insert tape", &["tap", "t64"]) {
                        self.open_file(&p, false);
                    }
                }
                if ui.button("Autostart tape…").clicked() {
                    ui.close();
                    if let Some(p) = self.pick("Autostart tape", &["tap", "t64"]) {
                        self.open_file(&p, true);
                    }
                }
                if ui.button("New blank tape").clicked() {
                    ui.close();
                    let _ = self.cmd(json!({"cmd":"tape","new":"blank"}));
                    self.say("Blank tape in: press Record, then SAVE");
                }
                ui.separator();
                for (name, key) in [("Play", "play"), ("Stop", "stop"), ("Rewind", "rewind"), ("Fast forward", "forward"), ("Record", "record")] {
                    if ui.add_enabled(inserted, egui::Button::new(name).selected(tape["key"] == key && key != "stop")).clicked() {
                        ui.close();
                        let _ = self.cmd(json!({"cmd":"tape","key":key}));
                    }
                }
                ui.separator();
                if ui.add_enabled(inserted, egui::Button::new("Save tape as…")).clicked() {
                    ui.close();
                    if let Some(p) = self.save_dialog("Save tape", "tape.tap", &["tap"]) {
                        match self.cmd(json!({"cmd":"tape","save":p.to_string_lossy()})) {
                            Ok(_) => self.say(format!("Saved {}", file_name(&p))),
                            Err(e) => self.say(e),
                        }
                    }
                }
                if ui.add_enabled(inserted, egui::Button::new("Eject tape")).clicked() {
                    ui.close();
                    let _ = self.cmd(json!({"cmd":"tape","eject":true}));
                    self.say("Tape ejected");
                }
                if inserted {
                    ui.separator();
                    ui.label(format!("{} · motor {} · {:.1}/{:.1}s", tape["name"].as_str().unwrap_or(""),
                        if tape["motor"] == true { "on" } else { "off" }, tape["counter_s"].as_f64().unwrap_or(0.0), tape["length_s"].as_f64().unwrap_or(0.0)));
                }
            });
            ui.menu_button("Machine", |ui| {
                if ui.button(if self.paused { "Resume  (F9)" } else { "Pause  (F9)" }).clicked() {
                    self.paused = !self.paused;
                    ui.close();
                }
                if ui.checkbox(&mut self.warp, "Warp  (F10)").clicked() {
                    ui.close();
                }
                ui.separator();
                if ui.button("Reset  (F12)").clicked() {
                    let _ = self.cmd(json!({"cmd":"reset","hard":false}));
                    self.after_reset();
                    ui.close();
                }
                if ui.button("Power cycle  (Shift+F12)").clicked() {
                    let _ = self.cmd(json!({"cmd":"reset","keep_drive":true}));
                    self.after_reset();
                    ui.close();
                }
                let up = self.cmd(json!({"cmd":"userport"})).ok().and_then(|r| r["device"].as_str().map(|x| x.to_string())).unwrap_or_default();
                ui.menu_button("User port", |ui| {
                    for (label, dev) in [("Nothing", "none"), ("8-bit stereo sampler", "sampler8"), ("4-bit sampler", "sampler4")] {
                        if ui.radio(up == dev, label).clicked() {
                            ui.close();
                            let _ = self.cmd(json!({"cmd":"userport","device":dev}));
                            self.say(if dev == "none" { "User port: nothing plugged in".to_string() } else { format!("User port: {} (it hears File > Audio in)", label) });
                        }
                    }
                });
                let ports = self.cmd(json!({"cmd":"port"})).unwrap_or(Value::Null);
                let kind = self.sess.try_lock().ok().and_then(|s| s.m.sys.drive.as_ref().map(|d| d.kind().name())).unwrap_or("none");
                ui.menu_button(format!("Drive 8: {}", kind), |ui| {
                    ui.small("A disk image brings the drive it needs:\n.d64 and .g64 a 1541, .d81 a 1581.");
                    for t in ["1541", "1581"] {
                        if ui.radio(kind == t, t).clicked() && kind != t {
                            ui.close();
                            match self.cmd(json!({"cmd":"drive","type":t})) {
                                Ok(_) => {
                                    self.disk = None;
                                    self.say(format!("Device 8 is now a {}, switched on without a disk", t));
                                }
                                Err(e) => self.say(e),
                            }
                        }
                    }
                });
                ui.menu_button("Control ports", |ui| {
                    for p in 1..=2usize {
                        ui.label(format!("Port {}", p));
                        let now = ports["ports"][p - 1]["device"].as_str().unwrap_or("none").to_string();
                        for (label, dev) in [("Joystick only", "none"), ("Mouse (1351)", "mouse"), ("Paddles", "paddles")] {
                            if ui.radio(now == dev, label).clicked() {
                                ui.close();
                                let _ = self.cmd(json!({"cmd":"port","port":p,"device":dev}));
                                self.say(match dev {
                                    "mouse" => format!("1351 mouse in port {}: click the picture to use it, Alt+M lets go", p),
                                    "paddles" => format!("Paddles in port {}: they follow the pointer over the picture", p),
                                    _ => format!("Port {}: joystick only", p),
                                });
                            }
                        }
                        if p == 1 {
                            ui.separator();
                        }
                    }
                });
                let second = self.cmd(json!({"cmd":"sid"})).ok().and_then(|r| r["second"].as_str().map(|x| x.to_string())).unwrap_or_default();
                ui.menu_button(if second.is_empty() { "Second SID: none".to_string() } else { format!("Second SID: {}", second) }, |ui| {
                    if ui.radio(second.is_empty(), "None (mono)").clicked() {
                        ui.close();
                        let _ = self.cmd(json!({"cmd":"sid","second":"off"}));
                        self.say("One SID");
                    }
                    for at in ["$D420", "$D500", "$DE00", "$DF00"] {
                        if ui.radio(second == at, format!("At {} (stereo)", at)).clicked() {
                            ui.close();
                            match self.cmd(json!({"cmd":"sid","second":at})) {
                                Ok(_) => self.say(format!("Second SID at {}: left is $D400, right is {}", at, at)),
                                Err(e) => self.say(e),
                            }
                        }
                    }
                });
                if ui.button("ROMs…").clicked() {
                    ui.close();
                    self.open_roms();
                }
                ui.separator();
                let model = { self.sess.lock().map(|s| s.m.sys.vic.model).ok() };
                for (vm, name, label) in [
                    (VicModel::Mos8565, "c64c", "C64C PAL (8565 / 6526A / 8580)"),
                    (VicModel::Mos6569, "c64", "C64 PAL (6569 / 6526 / 6581)"),
                    (VicModel::Mos8562, "c64cntsc", "C64C NTSC (8562 / 6526A / 8580)"),
                    (VicModel::Mos6567R8, "c64ntsc", "C64 NTSC (6567R8 / 6526 / 6581)"),
                    (VicModel::Mos6567R56A, "c64oldntsc", "Early C64 NTSC (6567R56A, 64 cycles)"),
                    (VicModel::Mos6572, "c64paln", "C64 PAL-N, Drean (6572 / 6526 / 6581)"),
                ] {
                    if ui.radio(model == Some(vm), label).clicked() {
                        let _ = self.cmd(json!({"cmd":"reset","model":name,"keep_drive":true}));
                        self.after_reset();
                        ui.close();
                    }
                }
                ui.separator();
                ui.label("Joystick");
                ui.radio_value(&mut self.joy_port, 2, "Port 2");
                ui.radio_value(&mut self.joy_port, 1, "Port 1");
                ui.checkbox(&mut self.joy_cursor, "Cursor keys + Space as joystick");
            });
            ui.menu_button("Snapshot", |ui| {
                if ui.button("Quick save").clicked() {
                    let _ = self.cmd(json!({"cmd":"snapshot_save","name":"quick"}));
                    self.say("Snapshot saved");
                    ui.close();
                }
                if ui.button("Quick load").clicked() {
                    match self.cmd(json!({"cmd":"snapshot_load","name":"quick"})) {
                        Ok(_) => self.say("Snapshot loaded"),
                        Err(e) => self.say(e),
                    }
                    ui.close();
                }
                ui.separator();
                if ui.button("Save snapshot file…").clicked() {
                    ui.close();
                    if let Some(p) = self.save_dialog("Save snapshot", "snapshot.v64s", &["v64s"]) {
                        match self.cmd(json!({"cmd":"snapshot_save","path":p.to_string_lossy()})) {
                            Ok(r) => self.say(format!("Saved {} ({} KB)", file_name(&p), r["bytes"].as_u64().unwrap_or(0) / 1024)),
                            Err(e) => self.say(e),
                        }
                    }
                }
                if ui.button("Load snapshot file…").clicked() {
                    ui.close();
                    if let Some(p) = self.pick("Load snapshot", &["v64s"]) {
                        self.load_snapshot_file(&p);
                    }
                }
                if ui.button("Save as runnable PRG…").clicked() {
                    ui.close();
                    if let Some(p) = self.save_dialog("Save runnable PRG", "snapshot.prg", &["prg"]) {
                        match self.cmd(json!({"cmd":"snapshot_prg","path":p.to_string_lossy()})) {
                            Ok(r) => {
                                let w = r["warnings"].as_array().and_then(|v| v.first()).and_then(|v| v.as_str()).map(|w| format!(" — {}", w)).unwrap_or_default();
                                self.say(format!("Saved {} ({} bytes, $0801-{}): LOAD and RUN it{}", file_name(&p), r["bytes"], r["end"].as_str().unwrap_or(""), w));
                            }
                            Err(e) => self.say(format!("Cannot make a PRG: {}", e)),
                        }
                    }
                }
            });
            ui.menu_button("View", |ui| {
                ui.checkbox(&mut self.show_debug, "Debugger  (F11)");
                ui.checkbox(&mut self.pal_aspect, "TV pixel aspect (PAL 0.94, NTSC 0.75)");
                ui.checkbox(&mut self.show_keys, "Keyboard help");
            });
            ui.menu_button("Tools", |ui| {
                if ui.button("Convert media…  (REU audio/video, RADLANDS images)").clicked() {
                    ui.close();
                    self.conv.open = true;
                }
            });
            ui.menu_button("Vera", |ui| {
                match self.mcp_addr.clone() {
                    Some(a) => {
                        ui.label(format!("MCP server: http://{}/mcp", a));
                        ui.label("Vera drives this machine through it.");
                    }
                    None => {
                        if ui.button("Start MCP server on 127.0.0.1:6464").clicked() {
                            self.start_mcp("127.0.0.1:6464".into());
                            ui.close();
                        }
                    }
                }
            });
            if ui.button("About").clicked() {
                self.show_about = !self.show_about;
                if self.show_about {
                    self.rom_state = self.cmd(json!({"cmd":"roms"})).unwrap_or(Value::Null);
                }
            }
        });
    }

    /// Tools → Convert: vera64-pack in a window, on a thread of its own.
    fn convert_window(&mut self, ctx: &egui::Context) {
        // a finished run: its report, and the image into the REU if asked
        let done = self.conv.result.lock().ok().and_then(|mut r| r.take());
        if let Some(r) = done {
            self.conv.running = false;
            match r {
                Ok(lines) => {
                    self.conv.report = lines;
                    if self.conv.load_after && self.conv.kind == ConvKind::Screen {
                        match self.cmd(json!({"cmd":"load_prg","path":self.conv.out,"basic":false})) {
                            Ok(_) => {
                                self.conv.report.push("loaded into RAM at $A000".to_string());
                                self.say(format!("{} is in RAM at $A000", file_name(Path::new(&self.conv.out))));
                            }
                            Err(e) => self.conv.report.push(format!("load failed: {}", e)),
                        }
                    } else if self.conv.load_after {
                        match self.cmd(json!({"cmd":"reu","load":self.conv.out})) {
                            Ok(x) => {
                                self.conv.report.push(format!("loaded into a {} KB REU", x["size_kb"]));
                                self.say(format!("{} is in the REU", file_name(Path::new(&self.conv.out))));
                            }
                            Err(e) => self.conv.report.push(format!("REU load failed: {}", e)),
                        }
                    } else {
                        self.say(format!("Wrote {}", file_name(Path::new(&self.conv.out))));
                    }
                }
                Err(e) => {
                    self.conv.report.push(format!("failed: {}", e));
                    self.say(format!("Convert failed: {}", e));
                }
            }
        }
        if self.conv.running {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let mut open = self.conv.open;
        let mut start: Option<bool> = None;
        let mut pick_src = false;
        let mut pick_out = false;
        let mut pick_audio = false;
        let c = &mut self.conv;
        egui::Window::new("Convert media").open(&mut open).resizable(true).default_width(560.0).show(ctx, |ui| {
            ui.add_enabled_ui(!c.running, |ui| {
                ui.horizontal(|ui| {
                    ui.label("REU:");
                    ui.radio_value(&mut c.kind, ConvKind::Audio, "Audio: WAV to REUAUDIO (4-bit)");
                    ui.radio_value(&mut c.kind, ConvKind::Video, "Video: raw frames to BDV2");
                });
                ui.horizontal(|ui| {
                    ui.label("RADLANDS:");
                    ui.radio_value(&mut c.kind, ConvKind::Plate, "Plate (multicolour .bin)");
                    ui.radio_value(&mut c.kind, ConvKind::Screen, "Loading screen ($A000 .prg)");
                    ui.radio_value(&mut c.kind, ConvKind::Art, "Cell art (folder)");
                });
                egui::Grid::new("conv").num_columns(3).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label(match c.kind {
                        ConvKind::Video => "Frames (320x200 8-bit gray .raw)",
                        ConvKind::Audio => "WAV",
                        _ => "Picture (PNG, BMP, PPM/PGM)",
                    });
                    ui.add_sized([340.0, 20.0], egui::TextEdit::singleline(&mut c.src));
                    if ui.button("Browse…").clicked() {
                        pick_src = true;
                    }
                    ui.end_row();
                    ui.label(match c.kind {
                        ConvKind::Audio | ConvKind::Video => "REU image to write",
                        ConvKind::Plate => "Plate file to write (.bin)",
                        ConvKind::Screen => "Loading screen to write (.prg)",
                        ConvKind::Art => "Folder for the art",
                    });
                    ui.add_sized([340.0, 20.0], egui::TextEdit::singleline(&mut c.out));
                    if ui.button("Save as…").clicked() {
                        pick_out = true;
                    }
                    ui.end_row();
                    if c.kind == ConvKind::Video {
                        ui.label("Soundtrack WAV (optional)");
                        ui.add_sized([340.0, 20.0], egui::TextEdit::singleline(&mut c.audio));
                        if ui.button("Browse…").clicked() {
                            pick_audio = true;
                        }
                        ui.end_row();
                    }
                });
                ui.horizontal(|ui| {
                    if matches!(c.kind, ConvKind::Plate | ConvKind::Screen) {
                        ui.label("background colour").on_hover_text("0-15; the loading screen needs 0 (BOOT sets $D021 = 0)");
                        ui.add(egui::DragValue::new(&mut c.bg).range(0..=15));
                        ui.checkbox(&mut c.preview, "write a preview PNG beside it");
                    } else if c.kind == ConvKind::Art {
                        ui.label("tile pool cap").on_hover_text("most distinct 8x8 tiles shared across all the art (RADLANDS uses 80)");
                        ui.add(egui::DragValue::new(&mut c.art_cap).range(1..=255));
                    } else if c.kind == ConvKind::Video {
                        ui.label("fps");
                        ui.add(egui::DragValue::new(&mut c.fps).range(1..=60));
                        ui.label("REU");
                        egui::ComboBox::from_id_salt("convsize").selected_text(format!("{} MB", c.size_mb)).show_ui(ui, |ui| {
                            for m in [1u32, 2, 4, 8, 16] {
                                ui.selectable_value(&mut c.size_mb, m, format!("{} MB", m));
                            }
                        });
                        ui.label("cap").on_hover_text("most changed bytes a frame may cost before merging (higher: sharper, bigger)");
                        ui.add(egui::DragValue::new(&mut c.cap).range(1..=8000));
                        ui.label("hyst").on_hover_text("dither hysteresis: how much a pixel must change before it flips");
                        ui.add(egui::DragValue::new(&mut c.hyst).range(0..=255));
                        ui.checkbox(&mut c.verify, "verify");
                    } else {
                        ui.label("rate (Hz)");
                        ui.add(egui::DragValue::new(&mut c.rate).range(4000..=48000));
                    }
                });
                ui.horizontal(|ui| {
                    let ready = !c.src.is_empty() && !c.out.is_empty();
                    if ui.add_enabled(ready, egui::Button::new("Convert")).clicked() {
                        start = Some(false);
                    }
                    let load_label = match c.kind {
                        ConvKind::Audio | ConvKind::Video => Some("Convert and load into the REU"),
                        ConvKind::Screen => Some("Convert and load into RAM"),
                        _ => None,
                    };
                    if let Some(t) = load_label {
                        if ui.add_enabled(ready, egui::Button::new(t)).clicked() {
                            start = Some(true);
                        }
                    }
                });
            });
            if c.running {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("converting…");
                });
            }
            if !c.report.is_empty() {
                ui.separator();
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for l in &c.report {
                        ui.monospace(l);
                    }
                });
            }
        });
        self.conv.open = open;
        if pick_src {
            let k = self.conv.kind;
            let exts: &[&str] = match k {
                ConvKind::Video => &["raw"],
                ConvKind::Audio => &["wav"],
                _ => &["png", "bmp", "ppm", "pgm"],
            };
            if let Some(p) = self.pick("Source", exts) {
                self.conv.src = p.to_string_lossy().to_string();
                if self.conv.out.is_empty() {
                    self.conv.out = match k {
                        ConvKind::Plate => p.with_extension("bin"),
                        ConvKind::Screen => p.with_extension("prg"),
                        ConvKind::Art => p.parent().map(|d| d.join("art")).unwrap_or_else(|| PathBuf::from("art")),
                        _ => p.with_extension("reu"),
                    }
                    .to_string_lossy()
                    .to_string();
                }
            }
        }
        if pick_out {
            let picked = match self.conv.kind {
                ConvKind::Art => rfd::FileDialog::new().set_title("Folder for the art").pick_folder(),
                ConvKind::Plate => self.save_dialog("Plate", "plate.bin", &["bin"]),
                ConvKind::Screen => self.save_dialog("Loading screen", "screen.prg", &["prg"]),
                _ => self.save_dialog("REU image", "media.reu", &["reu", "bin"]),
            };
            if let Some(p) = picked {
                self.conv.out = p.to_string_lossy().to_string();
            }
        }
        if pick_audio {
            if let Some(p) = self.pick("Soundtrack", &["wav"]) {
                self.conv.audio = p.to_string_lossy().to_string();
            }
        }
        if let Some(load) = start {
            let c = &mut self.conv;
            c.running = true;
            c.load_after = load;
            c.report.clear();
            let slot = c.result.clone();
            let (kind, src, out, rate) = (c.kind, c.src.clone(), c.out.clone(), c.rate);
            let mut img_args: Vec<String> = Vec::new();
            match kind {
                ConvKind::Plate | ConvKind::Screen => {
                    img_args = vec![src.clone(), out.clone(), "--bg".into(), c.bg.to_string()];
                    if c.preview {
                        let p = Path::new(&out).with_extension("").to_string_lossy().to_string() + "_preview.png";
                        img_args.extend(["--preview".into(), p]);
                    }
                }
                ConvKind::Art => img_args = vec![out.clone(), src.clone(), "--cap".into(), c.art_cap.to_string()],
                _ => {}
            }
            let mut o = vera64_pack::VideoOpts::new(&src, &out);
            o.fps = c.fps as usize;
            o.size = c.size_mb as usize * 1024 * 1024;
            o.cap = c.cap as usize;
            o.hyst = c.hyst as usize;
            o.verify = c.verify;
            o.audio = Some(c.audio.clone()).filter(|a| !a.is_empty());
            std::thread::spawn(move || {
                let mut lines = Vec::new();
                let r = match kind {
                    ConvKind::Video => vera64_pack::pack_video_log(&o, &mut |l| lines.push(l)),
                    ConvKind::Audio => vera64_pack::pack_audio_log(&src, &out, rate, &mut |l| lines.push(l)),
                    ConvKind::Plate => vera64_pack::img::cmd_plate_log(&img_args, &mut |l| lines.push(l)),
                    ConvKind::Screen => vera64_pack::img::cmd_screen_log(&img_args, &mut |l| lines.push(l)),
                    ConvKind::Art => vera64_pack::img::cmd_art_log(&img_args, &mut |l| lines.push(l)),
                };
                if let Ok(mut s) = slot.lock() {
                    *s = Some(r.map(|_| lines));
                }
            });
        }
    }

    fn open_roms(&mut self) {
        self.rom_state = self.cmd(json!({"cmd":"roms"})).unwrap_or(Value::Null);
        self.rom_pick.clear();
        self.show_roms = true;
    }

    /// The ROMs window: a file for each chip, from the ROM folder or anywhere.
    fn roms_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_roms;
        let st = self.rom_state.clone();
        let mut apply = false;
        let mut folder = false;
        let mut browse: Option<&'static str> = None;
        let on_open = st["default"] == "open";
        // the folder's own C64 ROMs, for the button that takes them all
        let set: Vec<(&str, String)> = ["kernal", "basic", "chargen"]
            .into_iter()
            .filter_map(|c| {
                let a = st["chips"][c]["candidates"].as_array()?;
                Some((c, a.iter().find_map(|x| x["path"].as_str().filter(|p| *p != openroms::PATH))?.to_string()))
            })
            .collect();
        egui::Window::new("ROMs").open(&mut open).resizable(true).default_width(520.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("ROM folder: {}", st["dir"].as_str().filter(|d| !d.is_empty()).unwrap_or("none")));
                if ui.button("Change…").clicked() {
                    folder = true;
                }
            });
            ui.separator();
            egui::Grid::new("roms").num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
                for (chip, label) in [("kernal", "KERNAL"), ("basic", "BASIC"), ("chargen", "Character ROM"), ("dos1541", "1541 DOS"), ("dos1581", "1581 DOS")] {
                    let c = &st["chips"][chip];
                    let cur = c["current"].as_str().unwrap_or("").to_string();
                    let picked = self.rom_pick.get(chip).cloned();
                    let shown = picked.clone().unwrap_or_else(|| if c["custom"] == true { cur.clone() } else { "default".into() });
                    let first = c["candidates"][0]["file"].as_str().unwrap_or("none").to_string();
                    let name = |p: &str| if p == "default" { first.clone() } else if p == openroms::PATH { openroms::label(chip).to_string() } else { Path::new(p).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or(p.to_string()) };
                    ui.label(label);
                    egui::ComboBox::from_id_salt(chip).width(260.0).selected_text(name(&shown)).show_ui(ui, |ui| {
                        let built_in = first == openroms::label(chip);
                        let what = if built_in { format!("Default: {}", first) } else { format!("Folder default ({})", first) };
                        if ui.selectable_label(shown == "default", what).clicked() {
                            self.rom_pick.insert(chip.to_string(), "default".into());
                        }
                        for cand in c["candidates"].as_array().cloned().unwrap_or_default() {
                            let p = cand["path"].as_str().unwrap_or("").to_string();
                            if ui.selectable_label(shown == p, cand["file"].as_str().unwrap_or("")).clicked() {
                                self.rom_pick.insert(chip.to_string(), p);
                            }
                        }
                        if shown != "default" && !c["candidates"].as_array().is_some_and(|a| a.iter().any(|x| x["path"] == shown.as_str())) {
                            let _ = ui.selectable_label(true, name(&shown));
                        }
                    });
                    if ui.button("Browse…").clicked() {
                        browse = Some(chip);
                    }
                    ui.end_row();
                    ui.label("");
                    ui.small(if cur.is_empty() { "none (only .d81 disks need it)".to_string() } else { format!("in use: {}", cur) });
                    ui.end_row();
                }
            });
            ui.separator();
            ui.small("The C64 has its ROMs built in (Open ROMs), and so has the 1541 (Pascual DOS). Files in the ROM folder are used only when you pick them here. Fast loaders mostly need Commodore's 1541 DOS. The 1581 needs its ROM from you. BASIC and KERNAL work only as a pair: change one and the other follows.");
            ui.small("Files in the ROM folder whose names start with the chip's (kernal…, basic…, chargen…, dos1541…, dos1581…) and have its size are listed. Browse takes any file of the right size. The machine power cycles with the new ROMs; a disk in the drive stays in.");
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.rom_pick.is_empty(), egui::Button::new("Apply (power cycle)")).clicked() {
                    apply = true;
                }
                if set.len() == 3 && on_open && ui.button("Use the folder's C64 ROMs").on_hover_text("KERNAL, BASIC and characters from the ROM folder, in place of the built-in ones").clicked() {
                    for (c, p) in &set {
                        self.rom_pick.insert(c.to_string(), p.clone());
                    }
                }
                if ui.button("All defaults").clicked() {
                    for c in ["basic", "kernal", "chargen", "dos1541", "dos1581"] {
                        self.rom_pick.insert(c.into(), "default".into());
                    }
                }
            });
        });
        self.show_roms = open;
        if let Some(chip) = browse {
            if let Some(p) = self.pick("Pick a ROM file", &["bin", "rom", "*"]) {
                self.rom_pick.insert(chip.to_string(), p.to_string_lossy().to_string());
            }
        }
        if folder {
            if let Some(d) = rfd::FileDialog::new().set_title("Pick the ROM folder").pick_folder() {
                let d = d.to_string_lossy().to_string();
                // started with --roms DIR: the folder has to hold a whole set
                let on_open = self.sess.lock().map(|s| openroms::source(&s.roms).0).unwrap_or(true);
                let any = ["kernal", "basic", "chargen", "dos1541", "dos1581"].iter().any(|c| !vera64_core::C64::rom_candidates(&d, c).is_empty());
                let ok = if on_open { any } else { vera64_core::C64::from_dir(&d).is_ok() };
                if ok {
                    let d = if on_open { format!("open?{}", d) } else { d };
                    self.roms = d.clone();
                    if let Ok(mut s) = self.sess.lock() {
                        s.roms = d;
                    }
                    let _ = self.cmd(json!({"cmd":"reset","keep_drive":true}));
                    self.after_reset();
                    self.rom_state = self.cmd(json!({"cmd":"roms"})).unwrap_or(Value::Null);
                    self.say("ROM folder changed");
                } else {
                    self.say(if on_open { "That folder has no C64 or drive ROMs" } else { "That folder has no complete set of C64 ROMs (kernal, basic, chargen)" });
                }
            }
        }
        if apply {
            let mut req = json!({"cmd":"roms"});
            for (c, p) in &self.rom_pick {
                req[c.as_str()] = json!(p);
            }
            match self.cmd(req) {
                Ok(r) => {
                    let note = r["note"].as_str().map(|n| format!("ROMs changed: power cycled. {}", n));
                    self.rom_state = r;
                    self.rom_pick.clear();
                    self.after_reset();
                    self.say(note.unwrap_or("ROMs changed: power cycled".into()));
                }
                Err(e) => self.say(format!("Cannot use that ROM: {}", e)),
            }
        }
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_about;
        let st = self.rom_state.clone();
        let model = self.sess.lock().map(|s| format!("{:?}", s.m.model())).unwrap_or_default();
        let mcp = self.mcp_addr.clone();
        egui::Window::new("About VERA64").open(&mut open).resizable(false).collapsible(false).default_width(440.0).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.heading("VERA64");
                ui.label(format!("version {} · stage 34", env!("CARGO_PKG_VERSION")));
                ui.add_space(4.0);
                ui.label("A Commodore 64 with a 1541 or 1581 for developers, with a debugger, a debug server and an MCP server for agents.");
            });
            ui.separator();
            ui.label("(C) 2026 VERA Labs by Brian Scott.");
            ui.label("Derived from VICE 3.7.1 (x64sc), (C) the VICE Team, and reSID by Dag Lem.");
            ui.label("Free software under the GNU General Public License, version 3 or later. It comes with no warranty.");
            ui.label("C64 ROMs: Open ROMs, GNU LGPL version 3 or later, with Microsoft's 6502 BASIC (MIT license). No Commodore ROMs are included.");
            ui.separator();
            egui::Grid::new("about").num_columns(2).spacing([10.0, 3.0]).show(ui, |ui| {
                ui.label("Machine");
                ui.label(model);
                ui.end_row();
                for (chip, label) in [("kernal", "KERNAL"), ("basic", "BASIC"), ("chargen", "Characters"), ("dos1541", "1541 DOS"), ("dos1581", "1581 DOS")] {
                    ui.label(label);
                    let p = st["chips"][chip]["current"].as_str().unwrap_or("?");
                    ui.label(Path::new(p).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string()));
                    ui.end_row();
                }
                ui.label("ROM folder");
                ui.label(st["dir"].as_str().filter(|d| !d.is_empty()).unwrap_or("none"));
                ui.end_row();
                ui.label("MCP server");
                ui.label(match mcp { Some(a) => format!("http://{}/mcp", a), None => "off".into() });
                ui.end_row();
            });
        });
        self.show_about = open;
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let (led, track, motor, drive, model, audio_in) = match self.sess.try_lock() {
                Ok(s) => {
                    let d = s.m.sys.drive.as_ref().map(|d| (d.hw.led, d.current_track().0, d.hw.motor, d.kind().name()));
                    let model = match s.m.sys.vic.model {
                        VicModel::Mos6569 => "C64 PAL",
                        VicModel::Mos8565 => "C64C PAL",
                        VicModel::Mos6567R8 => "C64 NTSC",
                        VicModel::Mos8562 => "C64C NTSC",
                        VicModel::Mos6567R56A => "C64 NTSC (old)",
                        VicModel::Mos6572 => "C64 PAL-N",
                    };
                    let ext = match s.m.sys.sid.input.as_ref() {
                        Some(f) if f.active() => Some(f.files.get(f.index).map(|p| file_name(Path::new(p))).unwrap_or_default()),
                        _ => None,
                    };
                    (d.map(|x| x.0), d.map(|x| x.1), d.map(|x| x.2), d.map_or("", |x| x.3), model, ext)
                }
                Err(_) => (None, None, None, "", "…", None),
            };
            ui.label(model);
            ui.separator();
            if let Some(t) = track {
                let c = if led == Some(true) { egui::Color32::from_rgb(230, 40, 30) } else { egui::Color32::from_rgb(60, 20, 20) };
                let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 5.0, c);
                ui.label(format!("{} T{}{}", drive, t, if motor == Some(true) { " motor" } else { "" }));
                if let Some(d) = &self.disk {
                    ui.label(file_name(d));
                }
                ui.separator();
            }
            let cart = self.sess.try_lock().ok().and_then(|s| s.m.sys.cart.as_ref().map(|c| {
                let (_, _, mode) = c.state();
                format!("{} cart ({})", c.kind.name(), mode)
            }));
            if let Some(c) = cart {
                ui.label(c);
                ui.separator();
            }
            let state = if self.busy {
                "Vera is driving".to_string()
            } else if self.paused {
                "Paused".to_string()
            } else if self.warp {
                format!("Warp {:.0}%", self.speed)
            } else {
                format!("{:.0}%", self.speed)
            };
            ui.label(state);
            if let Some(a) = &self.mcp_addr {
                ui.separator();
                ui.label(format!("MCP {}", a));
            }
            if self.recording {
                ui.separator();
                ui.colored_label(egui::Color32::from_rgb(230, 40, 30), "● REC");
            }
            if let Some(a) = &self.audio {
                ui.separator();
                ui.label(format!("sound {} Hz", a.device_rate)).on_hover_text(a.name.clone());
            }
            if let Some(f) = &audio_in {
                ui.separator();
                ui.label(format!("SID EXT IN: {}", f));
            }
            if self.audio.is_none() {
                ui.separator();
                ui.label(format!("no sound: {}", self.audio_err.clone().unwrap_or_default()));
            }
            if self.message.1.elapsed().as_secs() < 6 && !self.message.0.is_empty() {
                ui.separator();
                ui.label(self.message.0.clone());
            }
        });
    }

    fn debugger(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button(if self.paused { "Run" } else { "Pause" }).clicked() {
                self.paused = !self.paused;
            }
            if ui.button("Step").clicked() {
                self.paused = true;
                let _ = self.cmd(json!({"cmd":"step","n":1}));
            }
            if ui.button("Step 100").clicked() {
                self.paused = true;
                let _ = self.cmd(json!({"cmd":"step","n":100}));
            }
            if ui.button("Frame").clicked() {
                self.paused = true;
                let _ = self.cmd(json!({"cmd":"run","frames":1}));
            }
        });
        let has_src = self.cmd(json!({"cmd":"where"})).is_ok();
        if has_src {
            ui.horizontal(|ui| {
                for (label, req) in [
                    ("Step line", json!({"cmd":"step_line"})),
                    ("Next line", json!({"cmd":"step_line","over":true})),
                    ("Finish", json!({"cmd":"finish"})),
                ] {
                    if ui.button(label).clicked() {
                        self.paused = true;
                        if let Err(e) = self.cmd(req) {
                            self.say(e);
                        }
                    }
                }
            });
        }
        let Ok(r) = self.cmd(json!({"cmd":"regs"})) else { return };
        let mono = |t: String| egui::RichText::new(t).monospace();
        ui.label(mono(format!(
            "PC {:04X}  A {:02X}  X {:02X}  Y {:02X}  SP {:02X}  {}",
            r["pc"].as_u64().unwrap_or(0), r["a"].as_u64().unwrap_or(0), r["x"].as_u64().unwrap_or(0),
            r["y"].as_u64().unwrap_or(0), r["sp"].as_u64().unwrap_or(0), r["flags"].as_str().unwrap_or("")
        )));
        ui.label(mono(format!(
            "clk {}  line {}  cycle {}  frame {}",
            r["clk"], r["raster"].as_u64().or(r["line"].as_u64()).unwrap_or(0), r["cycle"], r["frame"]
        )));
        if let Some(t) = r["src"].as_str() {
            ui.label(mono(format!("at {}", t)));
        }
        ui.separator();
        if has_src {
            egui::CollapsingHeader::new("Source").default_open(true).show(ui, |ui| {
                match self.cmd(json!({"cmd":"source","n":14})) {
                    Ok(sv) => {
                        ui.label(egui::RichText::new(sv["file"].as_str().unwrap_or("")).small());
                        let mut toggle = None;
                        for l in sv["lines"].as_array().into_iter().flatten() {
                            let cur = l["current"].as_bool().unwrap_or(false);
                            let bp = l["breakpoint"].as_bool().unwrap_or(false);
                            let t = format!("{}{}{:>5}  {}", if cur { "▶" } else { " " }, if bp { "●" } else { " " }, l["line"], l["text"].as_str().unwrap_or(""));
                            let mut rt = mono(t);
                            if cur {
                                rt = rt.strong();
                            }
                            if l["addr"].is_u64() {
                                // click a line with code: breakpoint on / off
                                if ui.add(egui::Label::new(rt).truncate().sense(egui::Sense::click())).on_hover_text("click: breakpoint").clicked() {
                                    toggle = l["addr"].as_u64();
                                }
                            } else {
                                ui.add(egui::Label::new(rt.weak()).truncate());
                            }
                        }
                        if let Some(a) = toggle {
                            let existing = self.cmd(json!({"cmd":"break_list"})).ok().and_then(|l| {
                                l["breakpoints"].as_array().and_then(|v| v.iter().find(|b| b["pc"].as_u64() == Some(a)).and_then(|b| b["id"].as_u64()))
                            });
                            let _ = match existing {
                                Some(id) => self.cmd(json!({"cmd":"break_del","id":id})),
                                None => self.cmd(json!({"cmd":"break_add","pc":a})),
                            };
                        }
                    }
                    Err(e) => {
                        ui.label(e);
                    }
                }
            });
        }
        if has_src {
            if let Ok(bt) = self.cmd(json!({"cmd":"backtrace"})) {
                egui::CollapsingHeader::new("C variables").default_open(true).show(ui, |ui| {
                    // the C call stack: click a call to see its variables
                    let frames: Vec<Value> = bt["frames"].as_array().cloned().unwrap_or_default();
                    for f in &frames {
                        if let Some(n) = f["note"].as_str() {
                            ui.label(egui::RichText::new(n).small().weak());
                            continue;
                        }
                        let i = f["frame"].as_u64().unwrap_or(0) as usize;
                        let t = format!("#{} {} at {}", i, f["function"].as_str().unwrap_or("?"), f["src"].as_str().unwrap_or(""));
                        if ui.selectable_label(self.var_frame == i, mono(t)).clicked() {
                            self.var_frame = i;
                        }
                    }
                    if self.var_frame > frames.len().saturating_sub(1) {
                        self.var_frame = 0;
                    }
                    match self.cmd(json!({"cmd":"locals","frame":self.var_frame})) {
                        Ok(l) => {
                            for v in l["vars"].as_array().into_iter().flatten() {
                                let t = format!("{:<10} {:<14} {}", v["name"].as_str().unwrap_or(""), v["type"].as_str().unwrap_or("").chars().take(14).collect::<String>(), v["text"].as_str().unwrap_or(""));
                                let lab = ui.add(egui::Label::new(mono(t)).truncate());
                                let mut hover = format!("{} {}", v["kind"].as_str().unwrap_or(""), v["type"].as_str().unwrap_or(""));
                                if let Some(a) = v["addr"].as_u64() {
                                    hover += &format!(" at ${:04X}", a);
                                }
                                if let Some(n) = v["note"].as_str() {
                                    hover += &format!("\n{}", n);
                                }
                                lab.on_hover_text(hover);
                            }
                        }
                        Err(e) => {
                            ui.label(egui::RichText::new(e).small().weak());
                        }
                    }
                });
            }
        }
        egui::CollapsingHeader::new("Disassembly").default_open(true).show(ui, |ui| {
            if let Ok(d) = self.cmd(json!({"cmd":"disasm","n":16})) {
                let pc = r["pc"].as_u64().unwrap_or(0);
                for l in d["lines"].as_array().into_iter().flatten() {
                    let a = l["addr"].as_u64().unwrap_or(0);
                    let sym = l["sym"].as_str().map(|s| format!("{}: ", s)).unwrap_or_default();
                    let srcl = l["src"].as_str().map(|s| format!("   ; {}", s)).unwrap_or_default();
                    let t = format!("{} {:04X}  {:<9} {}{}{}", if a == pc { "▶" } else { " " }, a, l["bytes"].as_str().unwrap_or(""), sym, l["text"].as_str().unwrap_or(""), srcl);
                    ui.add(egui::Label::new(mono(t)).truncate());
                }
            }
        });
        egui::CollapsingHeader::new("Breakpoints").default_open(true).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.bp_addr).desired_width(120.0).hint_text("$c000 or game.c:120"));
                if ui.button("Add").clicked() && !self.bp_addr.is_empty() {
                    let a = self.bp_addr.clone();
                    match self.cmd(json!({"cmd":"break_add","pc":a})) {
                        Ok(_) => self.bp_addr.clear(),
                        Err(e) => self.say(e),
                    }
                }
            });
            if let Ok(l) = self.cmd(json!({"cmd":"break_list"})) {
                let mut del = None;
                for b in l["breakpoints"].as_array().into_iter().flatten() {
                    ui.horizontal(|ui| {
                        let at = b["src"].as_str().map(|t| format!("  {}", t)).unwrap_or_default();
                        ui.add(egui::Label::new(mono(format!("#{} ${:04X} hits {}{}", b["id"], b["pc"].as_u64().unwrap_or(0), b["hits"], at))).truncate());
                        if ui.small_button("x").clicked() {
                            del = b["id"].as_u64();
                        }
                    });
                }
                if let Some(id) = del {
                    let _ = self.cmd(json!({"cmd":"break_del","id":id}));
                }
            }
        });
        egui::CollapsingHeader::new("Memory").default_open(true).show(ui, |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.mem_addr).desired_width(90.0));
            let a = self.mem_addr.clone();
            match self.cmd(json!({"cmd":"mem","addr":a,"len":128})) {
                Ok(m) => {
                    let base = m["addr"].as_u64().unwrap_or(0);
                    let hex = m["hex"].as_str().unwrap_or("");
                    let bytes: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()).collect();
                    for (row, chunk) in bytes.chunks(8).enumerate() {
                        let h: Vec<String> = chunk.iter().map(|b| format!("{:02X}", b)).collect();
                        let asc: String = chunk.iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '.' }).collect();
                        ui.label(mono(format!("{:04X}  {}  {}", (base + row as u64 * 8) & 0xffff, h.join(" "), asc)));
                    }
                }
                Err(e) => {
                    ui.label(e);
                }
            }
        });
        egui::CollapsingHeader::new("Profiler").default_open(false).show(ui, |ui| {
            let st = self.cmd(json!({"cmd":"profile"})).unwrap_or_default();
            let on = st["on"].as_bool().unwrap_or(false);
            ui.horizontal(|ui| {
                if ui.button(if on { "Stop" } else { "Start" }).clicked() {
                    let _ = self.cmd(json!({"cmd":"profile","on":!on}));
                    self.prof_cache = None;
                }
                if ui.button("Save frame map…").clicked() {
                    if let Some(p) = self.save_dialog("Save frame map", "frame-map.png", &["png"]) {
                        match self.cmd(json!({"cmd":"profile_map","path":p.to_string_lossy()})) {
                            Ok(_) => self.say(format!("Saved {}", file_name(&p))),
                            Err(e) => self.say(e),
                        }
                    }
                }
                if ui.button("Save report…").clicked() {
                    if let Some(p) = self.save_dialog("Save profile report", "profile.json", &["json"]) {
                        let folded = p.with_extension("folded");
                        match self.cmd(json!({"cmd":"profile_report","top":200,"folded":folded.to_string_lossy()})) {
                            Ok(r) => {
                                let _ = std::fs::write(&p, serde_json::to_string_pretty(&r).unwrap_or_default());
                                self.say(format!("Saved {} and {}", file_name(&p), file_name(&folded)));
                            }
                            Err(e) => self.say(e),
                        }
                    }
                }
            });
            let stale = self.prof_cache.as_ref().is_none_or(|(t, _)| t.elapsed().as_millis() > 500);
            if stale && st["cycles"].as_u64().unwrap_or(0) > 0 {
                if let Ok(r) = self.cmd(json!({"cmd":"profile_report","top":12})) {
                    self.prof_cache = Some((Instant::now(), r));
                }
            }
            if let Some((_, r)) = &self.prof_cache {
                ui.label(mono(format!("{:.1} s profiled", r["seconds"].as_f64().unwrap_or(0.0))));
                ui.label(mono(format!("IRQ {} lines/frame, worst {}", r["frames"]["irq_lines_avg"], r["frames"]["irq_lines_max"])));
                ui.label(mono(format!("{:<17}{:>6}{:>6}{:>6}", "routine", "self%", "incl%", "lines")));
                for f in r["functions"].as_array().into_iter().flatten() {
                    let mut n = f["name"].as_str().unwrap_or("").to_string();
                    n.truncate(16);
                    ui.add(egui::Label::new(mono(format!("{:<17}{:>6.1}{:>6.1}{:>6.1}", n, f["self_pct"].as_f64().unwrap_or(0.0), f["incl_pct"].as_f64().unwrap_or(0.0), f["lines_per_frame"].as_f64().unwrap_or(0.0)))).truncate());
                }
            } else {
                ui.label("Start, let it run, and the busiest routines show here.");
            }
        });
        egui::CollapsingHeader::new("Drive 8").default_open(false).show(ui, |ui| {
            if let Ok(d) = self.cmd(json!({"cmd":"drive"})) {
                if d["enabled"].as_bool() == Some(true) {
                    ui.label(mono(format!(
                        "PC {:04X}  A {:02X}  X {:02X}  Y {:02X}  {}\n{}  track {}  {} {}  motor {}  led {}",
                        d["pc"].as_u64().unwrap_or(0), d["a"].as_u64().unwrap_or(0), d["x"].as_u64().unwrap_or(0), d["y"].as_u64().unwrap_or(0),
                        d["flags"].as_str().unwrap_or(""), d["type"].as_str().unwrap_or(""), d["track"],
                        if d["side"].is_null() { "head" } else { "side" }, if d["side"].is_null() { &d["head_offset"] } else { &d["side"] }, d["motor"], d["led"]
                    )));
                } else {
                    ui.label("no drive");
                }
            }
        });
        egui::CollapsingHeader::new("SID").default_open(false).show(ui, |ui| {
            if let Ok(s) = self.cmd(json!({"cmd":"sid"})) {
                for (i, v) in s["voices"].as_array().into_iter().flatten().enumerate() {
                    ui.label(mono(format!(
                        "V{} f {:04X} pw {:03X} wav {:X} {} ADSR {:X}{:X}{:X}{:X} env {:02X} {}",
                        i + 1, v["freq"].as_u64().unwrap_or(0), v["pw"].as_u64().unwrap_or(0), v["waveform"].as_u64().unwrap_or(0),
                        if v["gate"].as_bool() == Some(true) { "G" } else { "-" },
                        v["attack"].as_u64().unwrap_or(0), v["decay"].as_u64().unwrap_or(0), v["sustain"].as_u64().unwrap_or(0), v["release"].as_u64().unwrap_or(0),
                        v["env"].as_u64().unwrap_or(0), v["env_state"].as_str().unwrap_or("")
                    )));
                }
                ui.label(mono(format!("filter {} model {}", s["filter"], s["model"])));
            }
        });
    }
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf()))
}

/// A relative ROM folder (from the command line, a remembered setting or the
/// default "roms") is tried against the working directory first, then the
/// program's own folder.
fn resolve_roms(s: &str) -> String {
    match openroms::source(s) {
        (true, "") => return s.to_string(),
        (true, d) => return format!("{}{}", &s[..5], resolve_roms(d)), // open: or open?
        _ => {}
    }
    let p = PathBuf::from(s);
    if p.is_dir() {
        return s.to_string();
    }
    if let Some(d) = exe_dir() {
        let q = d.join(&p);
        if q.is_dir() {
            return q.to_string_lossy().to_string();
        }
    }
    s.to_string()
}

/// A relative name on the command line or from a drop/shortcut is looked up
/// in the working directory first, then in the program's own folder: Explorer
/// and shortcuts do not always set the working directory to the exe's folder.
fn resolve_input(p: &Path) -> PathBuf {
    if p.is_absolute() || p.exists() {
        return p.to_path_buf();
    }
    if let Some(d) = exe_dir() {
        let q = d.join(p);
        if q.exists() {
            return q;
        }
    }
    p.to_path_buf()
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_input(&ctx);
        self.pointer_input(&ctx);
        self.emulate();
        let img = egui::ColorImage::from_rgba_unmultiplied([SCREEN_W, self.screen_h], &self.rgba);
        match &mut self.tex {
            Some(t) => t.set(img, egui::TextureOptions::NEAREST),
            None => self.tex = Some(ctx.load_texture("screen", img, egui::TextureOptions::NEAREST)),
        }
        egui::Panel::top("menu").show(ui, |ui| self.menus(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        if self.show_debug {
            egui::Panel::right("debugger").default_size(360.0).show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.debugger(ui));
            });
        }
        egui::CentralPanel::no_frame().frame(egui::Frame::new().fill(egui::Color32::BLACK)).show(ui, |ui| {
            let avail = ui.available_size();
            let ntsc = self.screen_h != SCREEN_H;
            let aspect = if !self.pal_aspect { 1.0 } else if ntsc { 0.75 } else if self.paln { 0.9077 } else { 0.9365 };
            let w = SCREEN_W as f32 * aspect;
            let h = self.screen_h as f32;
            let k = (avail.x / w).min(avail.y / h).max(0.1);
            let k = if k >= 1.0 { k.floor().max(1.0).min(k) } else { k };
            let size = egui::vec2(w * k, h * k);
            let rect = egui::Rect::from_center_size(ui.max_rect().center(), size);
            self.view = (rect, k);
            self.over_view = ui.interact(rect, ui.scope_id().with("picture"), egui::Sense::hover()).contains_pointer();
            if let Some(t) = &self.tex {
                ui.painter().image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
        });
        if self.show_keys {
            egui::Window::new("Keyboard").open(&mut self.show_keys).resizable(false).show(&ctx, |ui| {
                ui.label(keys::HELP);
            });
        }
        if self.show_roms {
            self.roms_window(&ctx);
        }
        if self.conv.open {
            self.convert_window(&ctx);
        }
        if self.show_about {
            self.about_window(&ctx);
        }
        ctx.request_repaint();
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string("roms", openroms::source(&self.roms).1.to_string());
        let picked = self.sess.lock().map(|s| json!(s.rom_files).to_string()).unwrap_or_default();
        storage.set_string("rom_files", picked);
        if let Some(d) = &self.last_dir {
            storage.set_string("last_dir", d.to_string_lossy().to_string());
        }
        storage.set_string("pal_aspect", if self.pal_aspect { "1".into() } else { "0".into() });
    }
}

#[derive(Default, Clone)]
struct Opts {
    roms: Option<String>,
    mcp: Option<String>,
    token: Option<String>,
    model: Option<String>,
    file: Option<String>,
    dbg: Option<String>,
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let mut o = Opts::default();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--roms" => { o.roms = args.get(i + 1).cloned(); i += 1; }
            "--mcp" => { o.mcp = args.get(i + 1).cloned(); i += 1; }
            "--token" => { o.token = args.get(i + 1).cloned(); i += 1; }
            "--model" => { o.model = args.get(i + 1).cloned(); i += 1; }
            "--dbg" => { o.dbg = args.get(i + 1).cloned(); i += 1; }
            "-h" | "--help" => {
                println!("vera64-gui [--roms DIR] [--model c64c|c64|ntsc|newntsc|oldntsc|drean] [--dbg game.dbg] [--mcp 127.0.0.1:6464 [--token T]] [disk.d64|disk.d81|game.prg]");
                return Ok(());
            }
            f => o.file = Some(f.to_string()),
        }
        i += 1;
    }
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("VERA64")
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../../assets/vera64-logo-256.png")).expect("icon"))
            .with_inner_size([SCREEN_W as f32 * 2.0, SCREEN_H as f32 * 2.0 + 50.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("VERA64", native, Box::new(move |cc| Ok(Box::new(App::new(cc, o)))))
}

/// The Convert window's settings and its run.
/// What the Convert window makes (vera64-pack).
#[derive(Clone, Copy, PartialEq, Eq)]
enum ConvKind {
    Audio,
    Video,
    Plate,
    Screen,
    Art,
}

struct Convert {
    open: bool,
    kind: ConvKind,
    /// plate/screen: background colour; art: tile pool cap
    bg: u32,
    art_cap: u32,
    preview: bool,
    src: String,
    out: String,
    audio: String,
    rate: u32,
    fps: u32,
    size_mb: u32,
    cap: u32,
    hyst: u32,
    verify: bool,
    load_after: bool,
    running: bool,
    report: Vec<String>,
    result: std::sync::Arc<std::sync::Mutex<Option<Result<Vec<String>, String>>>>,
}

impl Default for Convert {
    fn default() -> Self {
        Convert {
            open: false,
            kind: ConvKind::Audio,
            bg: 0,
            art_cap: 80,
            preview: true,
            src: String::new(),
            out: String::new(),
            audio: String::new(),
            rate: 16000,
            fps: 24,
            size_mb: 16,
            cap: 200,
            hyst: 16,
            verify: true,
            load_after: false,
            running: false,
            report: Vec::new(),
            result: Default::default(),
        }
    }
}
