//! `vera64 test`: run C64 test scripts and check what the machine does.
//!
//! A script (`*.v64t`) is a list of steps, one per line. Each script gets a
//! fresh machine. Steps drive the machine (disk, type, keys, run, wait …) and
//! `expect` lines check it (screen text, memory, registers, a screenshot
//! against a golden PNG, sound against a golden WAV). See docs/REFERENCE.md, "Tests".
//
// Copyright (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team.
// Licensed under the GNU General Public License v3 or later.

use crate::server::{handle, Session};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;
use vera64_core::openroms;
use vera64_core::vic::SCREEN_W;


pub struct Options {
    pub roms: String,
    pub update: bool,
    pub fail_fast: bool,
    pub out: PathBuf,
    pub verbose: bool,
}

#[derive(Debug)]
pub enum Outcome {
    Pass,
    Fail(Vec<String>),
    Skip(String),
    Error(String),
}

pub struct Report {
    pub name: String,
    pub path: PathBuf,
    pub outcome: Outcome,
    pub seconds: f64,
    pub steps: usize,
    pub checks: usize,
    pub frames: u64,
    /// C64 time run, in seconds
    pub emu_seconds: f64,
}

// ---------------------------------------------------------------- parsing

#[derive(Clone, Debug)]
struct Line {
    no: usize,
    words: Vec<String>,
    raw: String,
}

/// Split a line into words; "quoted strings" keep spaces and take \r \n \" \\ \xNN.
fn split(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut it = line.chars().peekable();
    loop {
        while it.peek().is_some_and(|c| c.is_whitespace()) {
            it.next();
        }
        let Some(&c) = it.peek() else { break };
        if c == '#' {
            break;
        }
        let mut w = String::new();
        if c == '"' {
            it.next();
            loop {
                match it.next() {
                    None => return Err("unclosed quote".into()),
                    Some('"') => break,
                    Some('\\') => match it.next() {
                        Some('r') => w.push('\r'),
                        Some('n') => w.push('\n'),
                        Some('"') => w.push('"'),
                        Some('\\') => w.push('\\'),
                        Some('x') => {
                            let h: String = [it.next(), it.next()].iter().flatten().collect();
                            let v = u8::from_str_radix(&h, 16).map_err(|_| "bad \\x escape")?;
                            w.push(v as char);
                        }
                        Some(o) => return Err(format!("unknown escape \\{}", o)),
                        None => return Err("unclosed quote".into()),
                    },
                    Some(o) => w.push(o),
                }
            }
            out.push(w);
        } else {
            while let Some(&c) = it.peek() {
                if c.is_whitespace() {
                    break;
                }
                w.push(c);
                it.next();
            }
            out.push(w);
        }
    }
    Ok(out)
}

/// ${VAR} from the environment; a missing variable is an error unless the
/// script said `require VAR` (then the script is skipped before this runs).
fn expand(s: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("${") {
        out.push_str(&rest[..i]);
        let j = rest[i..].find('}').ok_or("unclosed ${")? + i;
        let name = &rest[i + 2..j];
        out.push_str(&std::env::var(name).map_err(|_| format!("${{{}}} is not set", name))?);
        rest = &rest[j + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn parse(text: &str) -> Result<Vec<Line>, String> {
    let mut lines = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let words = split(raw).map_err(|e| format!("line {}: {}", i + 1, e))?;
        if !words.is_empty() {
            lines.push(Line { no: i + 1, words, raw: raw.trim().to_string() });
        }
    }
    Ok(lines)
}

/// "150" frames, "3s" seconds, "2000c" cycles → frames (cycles stay cycles).
enum Dur {
    Frames(u64),
    Cycles(u64),
}

fn dur(w: &str, fps: f64) -> Result<Dur, String> {
    let bad = || format!("bad duration '{}' (use 150, 3s or 20000c)", w);
    if let Some(s) = w.strip_suffix('s') {
        let v: f64 = s.parse().map_err(|_| bad())?;
        Ok(Dur::Frames((v * fps).round() as u64))
    } else if let Some(c) = w.strip_suffix('c') {
        Ok(Dur::Cycles(c.parse().map_err(|_| bad())?))
    } else {
        Ok(Dur::Frames(w.parse().map_err(|_| bad())?))
    }
}

fn frames_of(w: &str, fps: f64) -> Result<u64, String> {
    match dur(w, fps)? {
        Dur::Frames(f) => Ok(f),
        Dur::Cycles(_) => Err("a frame count or seconds here, not cycles".into()),
    }
}

/// $c000, 0xc000, 49152, or a symbol (passed through to the server).
fn addr_val(w: &str) -> Value {
    if let Some(h) = w.strip_prefix('$').or_else(|| w.strip_prefix("0x")) {
        if let Ok(v) = u16::from_str_radix(h, 16) {
            return json!(v);
        }
    }
    if let Ok(v) = w.parse::<u16>() {
        return json!(v);
    }
    json!(w)
}

fn num(w: &str) -> Result<u64, String> {
    let r = if let Some(h) = w.strip_prefix('$').or_else(|| w.strip_prefix("0x")) {
        u64::from_str_radix(h, 16)
    } else if let Some(b) = w.strip_prefix('%') {
        u64::from_str_radix(b, 2)
    } else {
        w.parse()
    };
    r.map_err(|_| format!("bad number '{}'", w))
}

// ---------------------------------------------------------------- running

struct Run<'a> {
    s: Session,
    opt: &'a Options,
    dir: PathBuf,
    stem: String,
    failures: Vec<String>,
    checks: usize,
    audio: vera64_core::audio::Sound,
    recording: bool,
    start_frame: u64,
    start_clk: u64,
    /// `textmap offset N`: decode the screen as ASCII minus N (games with their own font)
    text_offset: Option<u8>,
    /// a breakpoint stopped the last running step; the step ended there
    paused: bool,
}

/// A step that stops the script (as opposed to a failed check, which is noted and the script goes on).
struct Abort(String);

impl<'a> Run<'a> {
    /// A 1541 on device 8, if there is a DOS ROM for it.
    fn drive_on(&mut self) -> Result<(), Abort> {
        if self.s.drive_rom(vera64_core::drive::DriveKind::C1541).is_ok() {
            self.cmd(json!({"cmd":"drive","enable":true}))?;
        }
        Ok(())
    }

    fn screen(&self) -> String {
        match self.text_offset {
            Some(o) => crate::server::screen_text_offset(&self.s.m, o),
            None => crate::server::screen_text(&self.s.m),
        }
    }

    fn cmd(&mut self, v: Value) -> Result<Value, Abort> {
        handle(&mut self.s, &v).map_err(|e| Abort(format!("{} failed: {}", v["cmd"].as_str().unwrap_or("?"), e)))
    }

    fn path(&self, w: &str) -> Result<PathBuf, Abort> {
        // ${OUT} is the --out folder (to read back what a script saved)
        let out = std::env::current_dir().map(|d| d.join(&self.opt.out)).unwrap_or_else(|_| self.opt.out.clone());
        let w = w.replace("${OUT}", &out.to_string_lossy());
        let p = PathBuf::from(expand(&w).map_err(Abort)?);
        Ok(if p.is_absolute() { p } else { self.dir.join(p) })
    }

    fn check(&mut self, ok: bool, line: &Line, why: impl FnOnce() -> String) {
        self.checks += 1;
        if !ok {
            let why: Vec<String> = why().lines().map(|x| if x.starts_with("      ") { x.to_string() } else { format!("      {}", x) }).collect();
            self.failures.push(format!("line {}: {}\n{}", line.no, line.raw, why.join("\n")));
        }
    }

    fn jam_check(&self) -> Result<(), Abort> {
        if self.s.m.cpu.jammed {
            return Err(Abort(format!("the CPU jammed at ${:04x}", self.s.m.cpu.pc)));
        }
        Ok(())
    }

    /// Frames per second of the machine (PAL 50.12, NTSC 59.83).
    fn fps(&self) -> f64 {
        self.s.m.sys.vic.model.fps()
    }

    fn run_frames(&mut self, n: u64) -> Result<Value, Abort> {
        let r = self.cmd(json!({"cmd":"run","frames":n}))?;
        self.collect_audio();
        self.jam_check()?;
        if r["stop"] == "breakpoint" || r["stop"] == "watchpoint" {
            // the running step ends here; the script goes on (expect src …, step, continue)
            self.paused = true;
        }
        Ok(r)
    }

    fn collect_audio(&mut self) {
        if self.recording {
            let smp = self.s.m.sys.take_sound();
            self.audio.append(smp);
        }
    }

    /// Run until `text` is on the screen; Ok(frames) or Err(frames) on timeout.
    fn wait_text(&mut self, text: &str, max: u64) -> Result<Result<u64, u64>, Abort> {
        let want = text.to_ascii_uppercase();
        let mut n = 0;
        if self.screen().to_ascii_uppercase().contains(&want) {
            return Ok(Ok(0));
        }
        while n < max {
            let step = 5.min(max - n);
            self.run_frames(step)?;
            n += step;
            if self.paused {
                return Ok(Ok(n));
            }
            if self.screen().to_ascii_uppercase().contains(&want) {
                return Ok(Ok(n));
            }
        }
        Ok(Err(n))
    }

    /// Output files (shot, save) go under --out unless the path is absolute.
    fn out_path(&self, w: &str) -> Result<PathBuf, Abort> {
        let p = PathBuf::from(expand(w).map_err(Abort)?);
        let p = if p.is_absolute() { p } else { self.opt.out.join(p) };
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        Ok(p)
    }

    fn artifact(&self, suffix: &str) -> PathBuf {
        let _ = std::fs::create_dir_all(&self.opt.out);
        self.opt.out.join(format!("{}{}", self.stem, suffix))
    }

    fn rgb(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(self.s.m.sys.vic.frame.len() * 3);
        for &c in self.s.m.sys.vic.frame.iter() {
            v.extend_from_slice(&crate::shot::PALETTE[(c & 15) as usize]);
        }
        v
    }

    fn step(&mut self, l: &Line) -> Result<(), Abort> {
        let w: Vec<&str> = l.words.iter().map(|s| s.as_str()).collect();
        let need = |n: usize| -> Result<(), Abort> {
            if w.len() < n { Err(Abort(format!("line {}: '{}' needs more arguments", l.no, w[0]))) } else { Ok(()) }
        };
        let kw = |k: &str| -> Option<&str> { w.iter().position(|x| x.eq_ignore_ascii_case(k)).and_then(|i| w.get(i + 1)).copied() };
        match w[0].to_ascii_lowercase().as_str() {
            "name" | "require" | "roms" => {}
            "textmap" => {
                // textmap petscii | textmap ascii (= offset 32) | textmap offset N
                need(2)?;
                self.text_offset = match w[1].to_ascii_lowercase().as_str() {
                    "petscii" => None,
                    "ascii" => Some(32),
                    "offset" => { need(3)?; Some(num(w[2]).map_err(Abort)? as u8) }
                    _ => return Err(Abort(format!("line {}: textmap petscii|ascii|offset N", l.no))),
                };
            }
            "model" => {
                need(2)?;
                self.cmd(json!({"cmd":"reset","model":w[1]}))?;
            }
            "reset" => {
                let hard = w.get(1).is_none_or(|x| !x.eq_ignore_ascii_case("soft"));
                self.cmd(json!({"cmd":"reset","hard":hard}))?;
            }
            "debuginfo" => {
                // debuginfo FILE.dbg: cc65 (ld65 --dbgfile) or KickAssembler (-debugdump);
                // then "file.c:123" works wherever an address does
                need(2)?;
                let p = self.path(w[1])?;
                self.cmd(json!({"cmd":"debuginfo","path":p}))?;
            }
            "break" => {
                // break game.c:120 | break $c000 | break label [if COND]
                need(2)?;
                let mut v = json!({"cmd":"break_add","pc":addr_val(w[1])});
                if let Some(c) = kw("if") {
                    v["cond"] = json!(c);
                }
                self.cmd(v)?;
            }
            "continue" => {
                // continue [timeout 30s]: run to the next breakpoint
                let max = kw("timeout").map(|t| frames_of(t, self.fps())).transpose().map_err(Abort)?.unwrap_or(3000);
                let r = self.cmd(json!({"cmd":"run","cycles":(max as f64 * self.s.m.sys.vic.model.cycles_per_frame() as f64) as u64}))?;
                self.collect_audio();
                self.jam_check()?;
                if r["stop"] != "breakpoint" {
                    return Err(Abort(format!("line {}: no breakpoint was hit (stopped: {}, pc ${:04x} {})", l.no, r["stop"], self.s.m.cpu.pc, self.s.src_brief(self.s.m.cpu.pc))));
                }
            }
            "step" | "next" | "finish" => {
                // step: one source line, into calls; next: over calls; finish: out of the function
                let mut v = match w[0].to_ascii_lowercase().as_str() {
                    "step" => json!({"cmd":"step_line"}),
                    "next" => json!({"cmd":"step_line","over":true}),
                    _ => json!({"cmd":"finish"}),
                };
                // timeout in C64 time (default about 5 s); counted in instructions, at most 20000 a frame
                if let Some(t) = kw("timeout") {
                    v["max"] = json!(frames_of(t, self.fps()).map_err(Abort)? * 20000);
                }
                if let Some(lv) = kw("level") {
                    v["level"] = json!(lv.to_ascii_lowercase());
                }
                let r = self.cmd(v)?;
                self.collect_audio();
                self.jam_check()?;
                if r["stop"] == "steps" {
                    return Err(Abort(format!("line {}: no new source line within the step limit", l.no)));
                }
            }
            "profile" => {
                // profile on | profile off | profile report FILE.json | profile map FILE.png | profile folded FILE
                need(2)?;
                match w[1].to_ascii_lowercase().as_str() {
                    "on" => { self.cmd(json!({"cmd":"profile","on":true}))?; }
                    "off" => { self.cmd(json!({"cmd":"profile","on":false}))?; }
                    "report" => {
                        need(3)?;
                        let p = self.out_path(w[2])?;
                        let r = self.cmd(json!({"cmd":"profile_report","top":50}))?;
                        std::fs::write(&p, serde_json::to_string_pretty(&r).unwrap_or_default()).map_err(|e| Abort(e.to_string()))?;
                    }
                    "map" => {
                        need(3)?;
                        let p = self.out_path(w[2])?;
                        self.cmd(json!({"cmd":"profile_map","path":p}))?;
                    }
                    "folded" => {
                        need(3)?;
                        let p = self.out_path(w[2])?;
                        self.cmd(json!({"cmd":"profile_report","top":1,"folded":p}))?;
                    }
                    _ => return Err(Abort(format!("line {}: profile on|off|report FILE|map FILE|folded FILE", l.no))),
                }
            }
            "symbols" => {
                need(2)?;
                let p = self.path(w[1])?;
                self.cmd(json!({"cmd":"symbols","path":p}))?;
            }
            "disk" => {
                // disk FILE            insert (no reset)
                // disk FILE autostart  reset, LOAD"*",8,1, RUN
                // disk FILE autostart "NAME"
                need(2)?;
                let p = self.path(w[1])?;
                if w.get(2).is_some_and(|x| x.eq_ignore_ascii_case("autostart")) {
                    let mut a = Map::new();
                    a.insert("path".into(), json!(p));
                    if let Some(f) = w.get(3) {
                        a.insert("file".into(), json!(f));
                    }
                    if let Some(t) = kw("timeout") {
                        a.insert("max_frames".into(), json!(frames_of(t, self.fps()).map_err(Abort)?));
                    }
                    let r = crate::mcp::call_tool(&mut self.s, "load_disk", &a).map_err(|e| Abort(format!("line {}: {}", l.no, e)))?;
                    self.collect_audio();
                    self.jam_check()?;
                    if r["structuredContent"]["loaded"] != true {
                        return Err(Abort(format!("line {}: the disk did not load\n      screen:\n{}", l.no, indent(&self.screen()))));
                    }
                } else {
                    self.cmd(json!({"cmd":"drive","attach":p}))?;
                }
            }
            "cart" => {
                // cart FILE.crt (insert and reset) | cart off
                need(2)?;
                if w[1].eq_ignore_ascii_case("off") {
                    self.cmd(json!({"cmd":"cart","detach":true}))?;
                    self.cmd(json!({"cmd":"reset","hard":true,"keep_cart":false}))?;
                    self.drive_on()?;
                } else {
                    // a power cycle first, so nothing on screen is left from before
                    let p = self.path(w[1])?;
                    self.cmd(json!({"cmd":"reset","hard":true,"keep_cart":false}))?;
                    self.drive_on()?;
                    self.cmd(json!({"cmd":"cart","attach":p}))?;
                }
            }
            "reu" => {
                // reu 512 (plug in a REU of that many KB and power cycle) | reu off
                need(2)?;
                if w[1].eq_ignore_ascii_case("off") {
                    self.cmd(json!({"cmd":"reu","detach":true}))?;
                } else {
                    let kb = num(w[1]).map_err(Abort)?;
                    self.cmd(json!({"cmd":"reu","size":kb}))?;
                }
                self.cmd(json!({"cmd":"reset","hard":true}))?;
            }
            "georam" => {
                // georam 512 (plug in a GeoRAM of that many KB and power cycle) | georam off
                need(2)?;
                if w[1].eq_ignore_ascii_case("off") {
                    self.cmd(json!({"cmd":"georam","detach":true}))?;
                } else {
                    let kb = num(w[1]).map_err(Abort)?;
                    self.cmd(json!({"cmd":"georam","size":kb}))?;
                }
                self.cmd(json!({"cmd":"reset","hard":true}))?;
            }
            "sid2" => {
                // sid2 $d420 [6581|8580] (a second SID) | sid2 off
                need(2)?;
                let mut req = json!({"cmd":"sid","second":w[1]});
                if let Some(m) = w.get(2) {
                    req["model"] = json!(m);
                }
                self.cmd(req)?;
            }
            "mouse" | "paddles" => {
                // mouse PORT | mouse PORT move DX DY | mouse PORT left|right [up]
                // paddles PORT [X Y] | paddles PORT left|right [up]
                need(2)?;
                let port = num(w[1]).map_err(Abort)?;
                let what = w[0].to_ascii_lowercase();
                let mut req = json!({"cmd":"port","port":port,"device":what});
                let int = |i: usize| -> Result<i64, Abort> {
                    w.get(i).and_then(|x| x.parse::<i64>().ok()).ok_or(Abort(format!("line {}: {}: a number is missing", l.no, w[0])))
                };
                match w.get(2).copied() {
                    None => {}
                    Some("off") => req["device"] = json!("none"),
                    Some("move") => req["move"] = json!([int(3)?, int(4)?]),
                    Some(b @ ("left" | "right")) => req[b] = json!(w.get(3).copied() != Some("up")),
                    Some(_) => {
                        req["x"] = json!(int(2)?);
                        req["y"] = json!(int(3)?);
                    }
                }
                self.cmd(req)?;
            }
            "pack" => {
                // pack audio IN.wav OUT [rate N] [load]
                // pack video IN.raw OUT [fps N] [audio WAV] [cap N] [hyst N] [size N] [load]
                // (OUT goes into the output dir; load puts the image into the REU)
                // pack art OUTDIR IMG... [cap N]    (RADLANDS cell art; OUTDIR in the output dir)
                // pack plate IMG OUT [preview P] [bg N] | pack screen IMG OUT [preview P] [load]
                need(4)?;
                let kind = w[1].to_ascii_lowercase();
                if kind == "art" {
                    let out = self.out_path(w[2])?;
                    let mut imgs = Vec::new();
                    let mut req = json!({"cmd":"pack","kind":"art","out":out.to_string_lossy()});
                    let mut i = 3;
                    while i < w.len() {
                        if w[i] == "cap" && i + 1 < w.len() {
                            req["cap"] = json!(num(w[i + 1]).map_err(Abort)?);
                            i += 2;
                        } else {
                            imgs.push(json!(self.path(w[i])?.to_string_lossy()));
                            i += 1;
                        }
                    }
                    req["images"] = json!(imgs);
                    self.cmd(req)?;
                    return Ok(());
                }
                let src = self.path(w[2])?;
                let out = self.out_path(w[3])?;
                let mut req = json!({"cmd":"pack","kind":kind,"out":out.to_string_lossy()});
                req[if kind == "video" { "raw" } else { "in" }] = json!(src.to_string_lossy());
                let mut i = 4;
                while i < w.len() {
                    match w[i] {
                        "load" => req["load"] = json!(true),
                        "noverify" => req["verify"] = json!(false),
                        "preview" if i + 1 < w.len() => {
                            req["preview"] = json!(self.out_path(w[i + 1])?.to_string_lossy());
                            i += 1;
                        }
                        "bg" if i + 1 < w.len() => {
                            req["bg"] = json!(num(w[i + 1]).map_err(Abort)?);
                            i += 1;
                        }
                        "audio" if i + 1 < w.len() => {
                            req["audio"] = json!(self.path(w[i + 1])?.to_string_lossy());
                            i += 1;
                        }
                        k @ ("rate" | "fps" | "cap" | "hyst" | "size") if i + 1 < w.len() => {
                            req[k] = json!(num(w[i + 1]).map_err(Abort)?);
                            i += 1;
                        }
                        x => return Err(Abort(format!("line {}: pack: unknown option {:?}", l.no, x))),
                    }
                    i += 1;
                }
                self.cmd(req)?;
            }
            "userport" => {
                // userport sampler8 | sampler4 | none
                need(2)?;
                self.cmd(json!({"cmd":"userport","device":w[1]}))?;
            }
            "tape" => {
                // tape FILE (insert) | tape FILE autostart (PLAY, LOAD, RUN)
                // tape play|stop|forward|rewind|record | tape eject | tape seek N
                // tape new [NAME] (a blank tape) | tape save FILE (into the output dir)
                need(2)?;
                match w[1].to_ascii_lowercase().as_str() {
                    k @ ("play" | "stop" | "forward" | "rewind" | "record") => {
                        self.cmd(json!({"cmd":"tape","key":k}))?;
                    }
                    "eject" => {
                        self.cmd(json!({"cmd":"tape","eject":true}))?;
                    }
                    "new" => {
                        self.cmd(json!({"cmd":"tape","new":w.get(2).copied().unwrap_or("blank")}))?;
                    }
                    "save" => {
                        need(3)?;
                        let p = self.out_path(w[2])?;
                        self.cmd(json!({"cmd":"tape","save":p.to_string_lossy()}))?;
                    }
                    "seek" => {
                        need(3)?;
                        let n = num(w[2]).map_err(Abort)?;
                        self.cmd(json!({"cmd":"tape","seek":n}))?;
                    }
                    _ => {
                        let p = self.path(w[1])?;
                        let auto = w.get(2).is_some_and(|x| x.eq_ignore_ascii_case("autostart"));
                        self.cmd(json!({"cmd":"tape", if auto { "autostart" } else { "insert" }: p.to_string_lossy()}))?;
                    }
                }
            }
            "freeze" => {
                // freeze [delay N]: press the freezer cartridge's button
                let delay = if w.get(1).map(|x| x.eq_ignore_ascii_case("delay")) == Some(true) {
                    need(3)?;
                    num(w[2]).map_err(Abort)?
                } else {
                    1
                };
                self.cmd(json!({"cmd":"cart","freeze":true,"delay":delay}))?;
            }
            "drive" => {
                // drive 1541 | drive 1581 (device 8 becomes that drive, switched on without a disk)
                need(2)?;
                self.cmd(json!({"cmd":"drive","type":w[1]}))?;
            }
            "eject" => {
                self.cmd(json!({"cmd":"drive","detach":true}))?;
            }
            "prg" => {
                // prg FILE [run]: wait for READY., load into RAM, optionally RUN
                need(2)?;
                let p = self.path(w[1])?;
                if let Err(n) = self.wait_text("READY.", 600)? {
                    return Err(Abort(format!("line {}: no READY. after {} frames", l.no, n)));
                }
                self.cmd(json!({"cmd":"load_prg","path":p}))?;
                if w.get(2).is_some_and(|x| x.eq_ignore_ascii_case("run")) {
                    self.cmd(json!({"cmd":"type","text":"RUN\r"}))?;
                }
            }
            "run" => {
                // run 150 | run 3s | run 20000c | run until $addr [timeout 10s]
                need(2)?;
                if w[1].eq_ignore_ascii_case("until") {
                    need(3)?;
                    let max = kw("timeout").map(|t| frames_of(t, self.fps())).transpose().map_err(Abort)?.unwrap_or(3000);
                    let cycles = (max as f64 * self.s.m.sys.vic.model.cycles_per_frame() as f64) as u64;
                    let r = self.cmd(json!({"cmd":"run","until":addr_val(w[2]),"cycles":cycles}))?;
                    self.collect_audio();
                    self.jam_check()?;
                    if r["stop"] != "until" {
                        return Err(Abort(format!("line {}: PC never reached {} (stopped: {}, pc ${:04x})", l.no, w[2], r["stop"], self.s.m.cpu.pc)));
                    }
                } else {
                    match dur(w[1], self.fps()).map_err(Abort)? {
                        Dur::Frames(f) => {
                            self.run_frames(f)?;
                        }
                        Dur::Cycles(c) => {
                            self.cmd(json!({"cmd":"run","cycles":c}))?;
                            self.collect_audio();
                            self.jam_check()?;
                        }
                    }
                }
            }
            "wait" if w.get(1).is_some_and(|x| x.eq_ignore_ascii_case("drive")) => {
                // wait drive idle [timeout 120s]: motor and LED off
                let max = kw("timeout").map(|t| frames_of(t, self.fps())).transpose().map_err(Abort)?.unwrap_or(3000);
                let mut n = 0;
                loop {
                    let idle = self.s.m.sys.drive.as_ref().is_none_or(|d| !d.hw.motor && !d.hw.led);
                    if idle {
                        break;
                    }
                    if self.paused {
                        break;
                    }
                    if n >= max {
                        return Err(Abort(format!("line {}: the drive was still busy after {} frames", l.no, n)));
                    }
                    self.run_frames(5)?;
                    n += 5;
                }
            }
            "wait" => {
                // wait "TEXT" [timeout 30s]
                need(2)?;
                let max = kw("timeout").map(|t| frames_of(t, self.fps())).transpose().map_err(Abort)?.unwrap_or(3000);
                if let Err(n) = self.wait_text(w[1], max)? {
                    return Err(Abort(format!("line {}: \"{}\" did not appear within {} frames\n      screen:\n{}", l.no, w[1], n, indent(&self.screen()))));
                }
            }
            "type" => {
                need(2)?;
                let mut v = json!({"cmd":"type","text":w[1]});
                if let Some(h) = kw("hold") { v["hold"] = json!(num(h).map_err(Abort)?); }
                if let Some(g) = kw("gap") { v["gap"] = json!(num(g).map_err(Abort)?); }
                self.cmd(v)?;
            }
            "paste" => {
                need(2)?;
                self.cmd(json!({"cmd":"paste","text":w[1]}))?;
            }
            "key" | "keys" | "joy" => {
                // key RETURN | key LSHIFT CLR/HOME frames 4 | joy 2 up+fire 10
                need(2)?;
                let (names, hold): (Vec<String>, u64) = if w[0].eq_ignore_ascii_case("joy") {
                    need(3)?;
                    let port = w[1];
                    let names = w[2].split('+').map(|d| format!("JOY{}_{}", port, d.to_ascii_uppercase())).collect();
                    (names, w.get(3).map(|x| frames_of(x, self.fps())).transpose().map_err(Abort)?.unwrap_or(2))
                } else {
                    let mut names = Vec::new();
                    let mut hold = 2;
                    let mut i = 1;
                    while i < w.len() {
                        if w[i].eq_ignore_ascii_case("frames") {
                            hold = frames_of(w.get(i + 1).copied().unwrap_or(""), self.fps()).map_err(Abort)?;
                            i += 2;
                        } else {
                            names.push(w[i].to_string());
                            i += 1;
                        }
                    }
                    (names, hold)
                };
                self.cmd(json!({"cmd":"keys","keys":names,"frames":hold}))?;
                // let the press and release happen before the next step
                self.run_frames(hold + 2)?;
            }
            "press" => {
                // press SPACE until "TEXT" [timeout 60s]: tap a key, give the screen a second, repeat
                need(4)?;
                if !w[2].eq_ignore_ascii_case("until") {
                    return Err(Abort(format!("line {}: press KEY until \"TEXT\"", l.no)));
                }
                let max = kw("timeout").map(|t| frames_of(t, self.fps())).transpose().map_err(Abort)?.unwrap_or(3000);
                let mut n = 0;
                loop {
                    if self.paused || self.wait_text(w[3], 0)?.is_ok() {
                        break;
                    }
                    if n >= max {
                        return Err(Abort(format!("line {}: \"{}\" did not appear within {} frames\n      screen:\n{}", l.no, w[3], n, indent(&self.screen()))));
                    }
                    self.cmd(json!({"cmd":"keys","keys":[w[1]],"frames":3}))?;
                    match self.wait_text(w[3], 50)? {
                        Ok(_) => break,
                        Err(k) => n += k,
                    }
                }
            }
            "poke" => {
                // poke $d020 0 | poke $c000 a9 00 60
                need(3)?;
                // bytes are numbers: 42, $2a, %00101010; written through the memory map, so $d020 is the VIC
                let bytes: Result<Vec<u8>, _> = w[2..].iter().map(|b| num(b).map(|v| v as u8)).collect();
                let bytes = bytes.map_err(Abort)?;
                let hex: String = bytes.iter().map(|b| format!("{:02x}", b)).collect();
                self.cmd(json!({"cmd":"mem_write","addr":addr_val(w[1]),"hex":hex,"io":true}))?;
            }
            "snapshot" => {
                self.cmd(json!({"cmd":"snapshot_save","name":w.get(1).copied().unwrap_or("default")}))?;
            }
            "load" => {
                // load snapshot FILE (${OUT}/x for one this script saved)
                need(3)?;
                if !w[1].eq_ignore_ascii_case("snapshot") {
                    return Err(Abort(format!("line {}: load snapshot FILE", l.no)));
                }
                let p = self.path(w[2])?;
                self.cmd(json!({"cmd":"snapshot_load","path":p}))?;
            }
            "restore" => {
                self.cmd(json!({"cmd":"snapshot_load","name":w.get(1).copied().unwrap_or("default")}))?;
            }
            "audioin" => {
                // audioin FILE: feed a WAV file into the SID's EXT IN pin (looping)
                need(2)?;
                let p = self.path(w[1])?;
                self.cmd(json!({"cmd":"audio","input":p.to_string_lossy()}))?;
            }
            "record" => {
                self.s.m.sys.sound_collect(true);
                self.recording = true;
                self.audio = Default::default();
            }
            "shot" => {
                need(2)?;
                let p = self.out_path(w[1])?;
                self.cmd(json!({"cmd":"screenshot","path":p}))?;
            }
            "save" => {
                // save disk FILE | save audio FILE | save snapshot FILE | save prg FILE
                need(3)?;
                let p = self.out_path(w[2])?;
                match w[1] {
                    "disk" => { self.cmd(json!({"cmd":"drive","save":p}))?; }
                    "cart" => { self.cmd(json!({"cmd":"cart","save":p}))?; }
                    "snapshot" => { self.cmd(json!({"cmd":"snapshot_save","path":p}))?; }
                    "prg" => {
                        let r = self.cmd(json!({"cmd":"snapshot_prg","path":p}))?;
                        if self.opt.verbose {
                            eprintln!("    {}", r);
                        }
                    }
                    "audio" => {
                        self.collect_audio();
                        std::fs::write(&p, self.audio.wav(vera64_core::audio::SAMPLE_RATE, 16)).map_err(|e| Abort(e.to_string()))?;
                    }
                    _ => return Err(Abort(format!("line {}: save disk|audio|snapshot|prg|cart FILE", l.no))),
                }
            }
            "cmd" => {
                // cmd {"cmd":"...", ...}: any debug-server command
                let j = l.raw.splitn(2, char::is_whitespace).nth(1).unwrap_or("");
                let v: Value = serde_json::from_str(j).map_err(|e| Abort(format!("line {}: bad JSON: {}", l.no, e)))?;
                self.cmd(v)?;
            }
            "show" => {
                // show {JSON} | show locals [FRAME] | show var NAME | show backtrace | show regs: print a result
                let rest = l.raw.splitn(2, char::is_whitespace).nth(1).unwrap_or("").trim();
                let v: Value = if rest.starts_with('{') {
                    serde_json::from_str(rest).map_err(|e| Abort(format!("line {}: bad JSON: {}", l.no, e)))?
                } else {
                    match w.get(1).copied() {
                        Some("locals") => json!({"cmd":"locals","frame": w.get(2).and_then(|f| f.parse::<u64>().ok()).unwrap_or(0)}),
                        Some("var") => json!({"cmd":"var","name": w.get(2).copied().unwrap_or("")}),
                        Some("backtrace") | Some("bt") => json!({"cmd":"backtrace"}),
                        Some(c) => json!({"cmd": c}),
                        None => return Err(Abort(format!("line {}: show what?", l.no))),
                    }
                };
                let r = self.cmd(v)?;
                println!("      line {}: {}", l.no, serde_json::to_string(&r).unwrap_or_default());
            }
            "expect" => {
                need(2)?;
                self.expect(l, &w)?;
            }
            other => return Err(Abort(format!("line {}: unknown step '{}'", l.no, other))),
        }
        Ok(())
    }

    fn expect(&mut self, l: &Line, w: &[&str]) -> Result<(), Abort> {
        let need = |n: usize| -> Result<(), Abort> {
            if w.len() < n { Err(Abort(format!("line {}: 'expect {}' needs more arguments", l.no, w[1]))) } else { Ok(()) }
        };
        match w[1].to_ascii_lowercase().as_str() {
            "text" | "no-text" => {
                need(3)?;
                let scr = self.screen();
                let has = scr.to_ascii_uppercase().contains(&w[2].to_ascii_uppercase());
                let want = w[1].eq_ignore_ascii_case("text");
                self.check(has == want, l, || format!("screen:\n{}", indent(&scr)));
            }
            "line" => {
                // expect line 3 "READY."  (row 0-24, trailing spaces ignored, case-insensitive)
                need(4)?;
                let row = num(w[2]).map_err(Abort)? as usize;
                let scr = self.screen();
                let got = scr.lines().nth(row).unwrap_or("").trim_end().to_string();
                self.check(got.eq_ignore_ascii_case(w[3].trim_end()), l, || format!("line {} is \"{}\"", row, got));
            }
            "file" => {
                // expect file OUT same REF   (OUT in the output dir, REF beside the script):
                // the two files are byte-identical. expect file OUT size N
                need(5)?;
                let out = self.opt.out.join(w[2]);
                let got = std::fs::read(&out);
                match w[3].to_ascii_lowercase().as_str() {
                    "same" => {
                        let r = self.path(w[4])?;
                        let want = std::fs::read(&r);
                        let ok = matches!((&got, &want), (Ok(g), Ok(x)) if g == x);
                        self.check(ok, l, || match (&got, &want) {
                            (Err(e), _) => format!("{}: {}", out.display(), e),
                            (_, Err(e)) => format!("{}: {}", r.display(), e),
                            (Ok(g), Ok(x)) => {
                                let first = g.iter().zip(x.iter()).position(|(a, b)| a != b).unwrap_or(g.len().min(x.len()));
                                format!("{} ({} bytes) and {} ({} bytes) differ, first at byte {}", out.display(), g.len(), r.display(), x.len(), first)
                            }
                        });
                    }
                    "size" => {
                        let n = num(w[4]).map_err(Abort)? as usize;
                        let len = got.as_ref().map(|g| g.len()).unwrap_or(usize::MAX);
                        self.check(len == n, l, || match &got {
                            Err(e) => format!("{}: {}", out.display(), e),
                            Ok(g) => format!("{} is {} bytes", out.display(), g.len()),
                        });
                    }
                    x => return Err(Abort(format!("line {}: expect file: same or size, not {:?}", l.no, x))),
                }
            }
            "mem" => {
                // expect mem $0400 08 05 0c 0c 0f   or   expect mem $d020 & $0f == 6
                need(4)?;
                if let Some(eq) = w.iter().position(|x| *x == "==" || *x == "!=") {
                    let mask = if w.get(3) == Some(&"&") { num(w[4]).map_err(Abort)? as u8 } else { 0xff };
                    let want = num(w.get(eq + 1).copied().unwrap_or("")).map_err(Abort)? as u8;
                    let r = self.cmd(json!({"cmd":"mem","addr":addr_val(w[2]),"len":1}))?;
                    let got = u8::from_str_radix(&r["hex"].as_str().unwrap_or("00")[..2], 16).unwrap_or(0) & mask;
                    let ok = (got == want) == (w[eq] == "==");
                    self.check(ok, l, || format!("{} is ${:02x}", w[2], got));
                } else {
                    let want: Result<Vec<u8>, _> = w[3..].iter().map(|b| u8::from_str_radix(b.trim_start_matches('$'), 16).map_err(|_| format!("bad byte '{}'", b))).collect();
                    let want = want.map_err(Abort)?;
                    let r = self.cmd(json!({"cmd":"mem","addr":addr_val(w[2]),"len":want.len()}))?;
                    let got = r["hex"].as_str().unwrap_or("").to_string();
                    let wanthex: String = want.iter().map(|b| format!("{:02x}", b)).collect();
                    self.check(got.replace(' ', "") == wanthex, l, || format!("memory at {} is {}", w[2], got));
                }
            }
            "cart" => {
                // expect cart flash erasing | expect cart flash idle | expect cart mode 16K | expect cart bank 3
                need(4)?;
                let r = self.cmd(json!({"cmd":"cart"}))?;
                let (ok, what) = match w[2] {
                    "flash" => {
                        let st = format!("{} {}", r["flash"]["roml_chip"].as_str().unwrap_or(""), r["flash"]["romh_chip"].as_str().unwrap_or(""));
                        let busy = st.contains("Erase");
                        (if w[3] == "erasing" { busy } else { !busy }, format!("the flash chips are {}", st.trim()))
                    }
                    "mode" => (r["mode"].as_str() == Some(w[3]), format!("the cartridge is in {} mode", r["mode"])),
                    "bank" => (r["roml_bank"].as_u64() == num(w[3]).ok(), format!("the ROML bank is {}", r["roml_bank"])),
                    _ => return Err(Abort(format!("line {}: expect cart flash|mode|bank", l.no))),
                };
                self.check(ok, l, || what.clone());
            }
            "backtrace" => {
                // expect backtrace fact fact main: the C call stack, innermost first (as many as given)
                need(3)?;
                let r = self.cmd(json!({"cmd":"backtrace"}))?;
                let got: Vec<String> = r["frames"].as_array().map(|a| a.iter().filter_map(|f| f["function"].as_str().map(String::from)).collect()).unwrap_or_default();
                let want: Vec<String> = w[2..].iter().map(|x| x.to_string()).collect();
                self.check(got.len() >= want.len() && got[..want.len()] == want[..], l, || format!("the C call stack is {}", got.join(" ")));
            }
            "var" => {
                // expect var i == 3 | expect var sign < 0 | expect var name "VERA" | expect var points type score_t
                // expect var party size 69 | expect var p->hp == 10 | expect var party[1].name "ZED" (C paths)
                need(4)?;
                let r = self.cmd(json!({"cmd":"var","name":w[2]}))?;
                let ok;
                let what;
                if w[3] == "type" {
                    need(5)?;
                    let got = r["type"].as_str().unwrap_or("").to_string();
                    ok = got == w[4..].join(" ");
                    what = format!("{} is a {}", w[2], got);
                } else if w[3] == "size" {
                    // expect var party size 69 (bytes, as VERA64 lays the type out)
                    need(5)?;
                    let want = num(w[4]).map_err(Abort)? as u64;
                    ok = r["size"].as_u64() == Some(want);
                    what = format!("{} takes {} bytes", w[2], r["size"]);
                } else if ["==", "!=", "<", ">", "<=", ">="].contains(&w[3]) {
                    need(5)?;
                    let want: i64 = match w[4].strip_prefix('-') {
                        Some(n) => -(num(n).map_err(Abort)? as i64),
                        None => num(w[4]).map_err(Abort)? as i64,
                    };
                    let got = r["value"].as_i64().ok_or_else(|| Abort(format!("line {}: {} has no single value ({})", l.no, w[2], r["text"])))?;
                    ok = match w[3] {
                        "==" => got == want,
                        "!=" => got != want,
                        "<" => got < want,
                        ">" => got > want,
                        "<=" => got <= want,
                        _ => got >= want,
                    };
                    what = format!("{} is {}", w[2], got);
                } else {
                    // the value as VERA64 shows it ("VERA" for a string, {1, 2} for an array)
                    let got = r["text"].as_str().unwrap_or("").to_string();
                    let want = w[3..].join(" ");
                    ok = got == want || got.trim_matches('"') == want;
                    what = format!("{} is {}", w[2], got);
                }
                let note = r["note"].as_str().map(|n| format!(" ({})", n)).unwrap_or_default();
                self.check(ok, l, || format!("{}{}", what, note));
            }
            "reg" => {
                // expect reg pc $e5cd | expect reg a 0 | expect reg pc in $c000 $c0ff
                need(4)?;
                let r = self.cmd(json!({"cmd":"regs"}))?;
                let name = w[2].to_ascii_lowercase();
                let got = r[&name].as_u64().ok_or_else(|| Abort(format!("line {}: no register {}", l.no, w[2])))?;
                let ok = if w[3].eq_ignore_ascii_case("in") {
                    need(6)?;
                    (num(w[4]).map_err(Abort)?..=num(w[5]).map_err(Abort)?).contains(&got)
                } else {
                    got == num(w[3]).map_err(Abort)?
                };
                self.check(ok, l, || format!("{} is ${:x}", name, got));
            }
            "border" | "background" => {
                // expect border 14 (VIC colour register $d020/$d021, low nibble)
                need(3)?;
                let reg = if w[1].eq_ignore_ascii_case("border") { 0x20 } else { 0x21 };
                let got = self.s.m.sys.vic.regs[reg] & 15;
                let want = num(w[2]).map_err(Abort)? as u8;
                self.check(got == want, l, || format!("{} colour is {}", w[1], got));
            }
            "screen" => {
                // expect screen golden.png [tolerance N] [region X Y W H]
                need(3)?;
                let p = self.path(w[2])?;
                let tol = kw(w, "tolerance").map(num).transpose().map_err(Abort)?.unwrap_or(0) as usize;
                let region = match w.iter().position(|x| x.eq_ignore_ascii_case("region")) {
                    Some(i) => {
                        let v: Result<Vec<u64>, _> = (1..=4).map(|k| num(w.get(i + k).copied().unwrap_or(""))).collect();
                        let v = v.map_err(Abort)?;
                        (v[0] as usize, v[1] as usize, v[2] as usize, v[3] as usize)
                    }
                    None => (0, 0, SCREEN_W, self.s.m.sys.vic.screen_h()),
                };
                let actual = self.rgb();
                if self.opt.update || !p.exists() {
                    if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
                    crate::shot::save_png(&self.s.m, &p.to_string_lossy()).map_err(|e| Abort(e.to_string()))?;
                    self.checks += 1;
                    if !self.opt.update {
                        eprintln!("    note: wrote new golden {}", p.display());
                    }
                    return Ok(());
                }
                let golden = read_png_rgb(&p, self.s.m.sys.vic.screen_h()).map_err(|e| Abort(format!("line {}: {}: {}", l.no, p.display(), e)))?;
                let (x0, y0, rw, rh) = region;
                let mut diff = 0usize;
                let mut dimg = vec![0u8; actual.len()];
                for y in 0..self.s.m.sys.vic.screen_h() {
                    for x in 0..SCREEN_W {
                        let i = (y * SCREEN_W + x) * 3;
                        let inside = x >= x0 && x < x0 + rw && y >= y0 && y < y0 + rh;
                        let same = actual[i..i + 3] == golden[i..i + 3];
                        if inside && !same {
                            diff += 1;
                            dimg[i..i + 3].copy_from_slice(&[255, 0, 64]);
                        } else {
                            let g = (actual[i] as u16 + actual[i + 1] as u16 + actual[i + 2] as u16) / 9;
                            let g = if inside { g as u8 } else { (g / 2) as u8 };
                            dimg[i..i + 3].copy_from_slice(&[g, g, g]);
                        }
                    }
                }
                if diff > tol {
                    let a = self.artifact(&format!("-line{}-actual.png", l.no));
                    let d = self.artifact(&format!("-line{}-diff.png", l.no));
                    let _ = crate::shot::save_png(&self.s.m, &a.to_string_lossy());
                    let _ = write_png_rgb(&d, &dimg, self.s.m.sys.vic.screen_h());
                    self.check(false, l, || format!("{} pixels differ (tolerance {}); actual: {}, diff: {}", diff, tol, a.display(), d.display()));
                } else {
                    self.checks += 1;
                }
            }
            "audio" => {
                // expect audio nonsilent | expect audio silent | expect audio golden.wav [tolerance N]
                need(3)?;
                if !self.recording {
                    return Err(Abort(format!("line {}: 'expect audio' needs a 'record' step first", l.no)));
                }
                self.collect_audio();
                // two SIDs: the samples of both, interleaved as in the WAV
                let pcm = self.audio.interleaved();
                if let (side @ ("left" | "right"), Some(what)) = (w[2].to_ascii_lowercase().as_str(), w.get(3)) {
                    // expect audio left|right silent|nonsilent
                    let ch = if side == "left" { Some(&self.audio.left) } else { self.audio.right.as_ref() };
                    let peak = ch.map(|c| c.iter().map(|s| (*s as i32).abs()).max().unwrap_or(0));
                    let ok = match (peak, *what) {
                        (Some(p), "silent") => p <= 256,
                        (Some(p), "nonsilent") => p > 256,
                        _ => false,
                    };
                    self.check(ok, l, || format!("{} channel peak: {}", side, peak.map(|p| p.to_string()).unwrap_or("there is none (one SID)".into())));
                    return Ok(());
                }
                let peak = pcm.iter().map(|s| (*s as i32).abs()).max().unwrap_or(0);
                match w[2].to_ascii_lowercase().as_str() {
                    "nonsilent" => {
                        let n = pcm.len();
                        self.check(peak > 256, l, || format!("peak level {} over {} samples", peak, n));
                    }
                    "silent" => self.check(peak <= 256, l, || format!("peak level {}", peak)),
                    _ => {
                        let p = self.path(w[2])?;
                        let tol = kw(w, "tolerance").map(num).transpose().map_err(Abort)?.unwrap_or(0) as i32;
                        if self.opt.update || !p.exists() {
                            std::fs::write(&p, self.audio.wav(vera64_core::audio::SAMPLE_RATE, 16)).map_err(|e| Abort(e.to_string()))?;
                            self.checks += 1;
                            if !self.opt.update {
                                eprintln!("    note: wrote new golden {}", p.display());
                            }
                            return Ok(());
                        }
                        let gold = read_wav(&p).map_err(|e| Abort(format!("line {}: {}: {}", l.no, p.display(), e)))?;
                        let n = gold.len().min(pcm.len());
                        let first = (0..n).find(|&i| (gold[i] as i32 - pcm[i] as i32).abs() > tol);
                        let lens = gold.len() == pcm.len();
                        let got = pcm.len();
                        if first.is_some() || !lens {
                            let a = self.artifact(&format!("-line{}-actual.wav", l.no));
                            let _ = std::fs::write(&a, self.audio.wav(vera64_core::audio::SAMPLE_RATE, 16));
                            let why = match first {
                                Some(i) => format!("first difference at sample {} ({:.3} s): {} vs {}; actual: {}", i, i as f64 / 48000.0, pcm[i], gold[i], a.display()),
                                None => format!("{} samples, golden has {}; actual: {}", got, gold.len(), a.display()),
                            };
                            self.check(false, l, || why);
                        } else {
                            self.checks += 1;
                        }
                    }
                }
            }
            "time" => {
                // expect time NAME < 40 lines        (average raster lines per frame, with what it calls)
                // expect time NAME max < 40 lines    (the worst frame)
                // expect time irq max < 12 lines    (all interrupt handlers)
                // expect time NAME < 30%             (share of all cycles)
                need(5)?;
                let worst = w[3].eq_ignore_ascii_case("max");
                let o = if worst { 4 } else { 3 };
                if w.len() < o + 2 {
                    return Err(Abort(format!("line {}: expect time NAME [max] < N lines|%", l.no)));
                }
                let op = w[o];
                let (lim, unit) = if let Some(p) = w[o + 1].strip_suffix('%') { (p, "%") } else { (w[o + 1], w.get(o + 2).copied().unwrap_or("lines")) };
                let lim: f64 = lim.parse().map_err(|_| Abort(format!("line {}: bad limit {}", l.no, w[o + 1])))?;
                let r = self.cmd(json!({"cmd":"profile_report","top":100000,"sort":"incl"}))?;
                let got = if w[2].eq_ignore_ascii_case("irq") {
                    if unit == "%" {
                        return Err(Abort(format!("line {}: irq time is in lines", l.no)));
                    }
                    r["frames"][if worst { "irq_lines_max" } else { "irq_lines_avg" }].as_f64().unwrap_or(0.0)
                } else {
                    let f = r["functions"].as_array().and_then(|v| v.iter().find(|f| f["name"].as_str().is_some_and(|n| n == w[2] || n.ends_with(&format!(" {}", w[2])))).cloned());
                    let Some(f) = f else {
                        self.check(false, l, || format!("no routine '{}' ran while profiling", w[2]));
                        return Ok(());
                    };
                    if unit == "%" { f["incl_pct"].as_f64().unwrap_or(0.0) } else { f[if worst { "max_lines_per_frame" } else { "lines_per_frame" }].as_f64().unwrap_or(0.0) }
                };
                let ok = match op { "<" => got < lim, "<=" => got <= lim, ">" => got > lim, ">=" => got >= lim, _ => return Err(Abort(format!("line {}: use < <= > >=", l.no))) };
                self.check(ok, l, || format!("{} took {}{}", w[2], got, if unit == "%" { "%" } else { " lines" }));
            }
            "src" | "function" => {
                // expect src "game.c:120" (file matched by its end) | expect function enter_map
                need(3)?;
                let r = self.cmd(json!({"cmd":"where"}))?;
                let best = if r["c"].is_null() { &r["asm"] } else { &r["c"] };
                if w[1].eq_ignore_ascii_case("function") {
                    let got = r["function"].as_str().unwrap_or("").to_string();
                    self.check(got == w[2], l, || format!("in function '{}'", got));
                } else {
                    let got = format!("{}:{}", best["file"].as_str().unwrap_or("?"), best["line"]);
                    let ok = match crate::srcmap::parse_file_line(w[2]) {
                        Some((f, n)) => best["line"].as_u64() == Some(n as u64) && (got.starts_with(f) || best["file"].as_str().unwrap_or("").ends_with(&format!("/{}", f)) || best["file"].as_str() == Some(f)),
                        None => false,
                    };
                    let pc = self.s.m.cpu.pc;
                    self.check(ok, l, || format!("PC ${:04x} is at {}{}", pc, got, best["text"].as_str().map(|t| format!(": {}", t.trim())).unwrap_or_default()));
                }
            }
            "drive" => {
                // expect drive led on|off | expect drive motor on|off | expect drive track 18
                need(4)?;
                let r = self.cmd(json!({"cmd":"drive"}))?;
                if r["enabled"] != true {
                    self.check(false, l, || "no drive".into());
                    return Ok(());
                }
                let what = w[2].to_ascii_lowercase();
                let ok = match what.as_str() {
                    "led" | "motor" => r[&what].as_bool() == Some(w[3].eq_ignore_ascii_case("on")),
                    "track" => r["track"].as_u64() == Some(num(w[3]).map_err(Abort)?),
                    "type" => r["type"].as_str() == Some(w[3]),
                    "written" => r["image_dirty"].as_bool() == Some(w[3].eq_ignore_ascii_case("yes")),
                    _ => return Err(Abort(format!("line {}: expect drive led|motor|track|type|written", l.no))),
                };
                let got = r[&what].to_string();
                self.check(ok, l, || format!("drive {} is {}", what, if what == "written" { r["image_dirty"].to_string() } else { got }));
            }
            other => return Err(Abort(format!("line {}: unknown check 'expect {}'", l.no, other))),
        }
        Ok(())
    }
}

fn kw<'b>(w: &[&'b str], k: &str) -> Option<&'b str> {
    w.iter().position(|x| x.eq_ignore_ascii_case(k)).and_then(|i| w.get(i + 1)).copied()
}

fn indent(s: &str) -> String {
    s.lines().map(|l| format!("      | {}", l.trim_end())).collect::<Vec<_>>().join("\n")
}

fn read_png_rgb(p: &Path, screen_h: usize) -> Result<Vec<u8>, String> {
    let f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let dec = png::Decoder::new(std::io::BufReader::new(f));
    let mut r = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    if info.width as usize != SCREEN_W || info.height as usize != screen_h || info.bit_depth != png::BitDepth::Eight {
        return Err(format!("golden must be a {}x{} 8-bit PNG for this machine (got {}x{}; PAL screens are 272 high, NTSC 247)", SCREEN_W, screen_h, info.width, info.height));
    }
    let px = &buf[..info.buffer_size()];
    Ok(match info.color_type {
        png::ColorType::Rgb => px.to_vec(),
        png::ColorType::Rgba => px.chunks(4).flat_map(|c| [c[0], c[1], c[2]]).collect(),
        t => return Err(format!("golden PNG must be RGB or RGBA (got {:?})", t)),
    })
}

fn write_png_rgb(p: &Path, rgb: &[u8], screen_h: usize) -> std::io::Result<()> {
    let f = std::fs::File::create(p)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), SCREEN_W as u32, screen_h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(std::io::Error::other)?;
    w.write_image_data(rgb).map_err(std::io::Error::other)
}

fn read_wav(p: &Path) -> Result<Vec<i16>, String> {
    let d = std::fs::read(p).map_err(|e| e.to_string())?;
    let i = d.windows(4).position(|x| x == b"data").ok_or("no data chunk")? + 8;
    Ok(d[i..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect())
}

/// Run one script on a fresh machine.
pub fn run_script(path: &Path, opt: &Options) -> Report {
    let t0 = Instant::now();
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "test".into());
    let mut rep = Report { name: stem.clone(), path: path.to_path_buf(), outcome: Outcome::Pass, seconds: 0.0, steps: 0, checks: 0, frames: 0, emu_seconds: 0.0 };
    let finish = |mut rep: Report, o: Outcome| {
        rep.outcome = o;
        rep.seconds = t0.elapsed().as_secs_f64();
        rep
    };
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return finish(rep, Outcome::Error(format!("can't read {}: {}", path.display(), e))),
    };
    let lines = match parse(&text) {
        Ok(l) => l,
        Err(e) => return finish(rep, Outcome::Error(e)),
    };
    // `roms open`: this script runs on the built-in ROMs, whatever --roms says
    let mut roms = opt.roms.clone();
    if lines.iter().any(|l| l.words[0].eq_ignore_ascii_case("roms") && l.words.get(1).is_some_and(|w| w == "open")) {
        roms = openroms::built_in_with(&opt.roms);
    }
    for l in &lines {
        match l.words[0].to_ascii_lowercase().as_str() {
            "roms" if l.words.len() != 2 || l.words[1] != "open" => return finish(rep, Outcome::Error(format!("line {}: roms open", l.no))),
            "name" if l.words.len() > 1 => rep.name = l.words[1].clone(),
            // require rom dos1581: skip where the ROM folder doesn't have it;
            // require rom commodore: skip on the built-in Open ROMs;
            // require rom commodore-dos: skip when the 1541 runs the built-in DOS
            "require" if l.words.get(1).is_some_and(|w| w == "rom") => {
                for c in &l.words[2..] {
                    if c == "commodore" {
                        if openroms::source(&roms).0 {
                            return finish(rep, Outcome::Skip("for Commodore's ROMs: give their folder with --roms".into()));
                        }
                    } else if c == "commodore-dos" {
                        if !openroms::dos_from_folder(&roms) || vera64_core::C64::rom_candidates(&roms, "dos1541").is_empty() {
                            return finish(rep, Outcome::Skip("for Commodore's 1541 DOS: name its folder with --roms".into()));
                        }
                    } else if c != "dos1541" && vera64_core::C64::rom_candidates(&roms, c).is_empty() {
                        return finish(rep, Outcome::Skip(format!("no {} ROM in the ROM folder", c)));
                    }
                }
            }
            "require" => {
                for v in &l.words[1..] {
                    if std::env::var(v).map(|x| x.is_empty()).unwrap_or(true) {
                        return finish(rep, Outcome::Skip(format!("${} is not set", v)));
                    }
                }
            }
            _ => {}
        }
    }
    let s = match Session::new(&roms) {
        Ok(s) => s,
        Err(e) => return finish(rep, Outcome::Error(format!("can't start the machine: {}", e))),
    };
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let mut r = Run { s, opt, dir, stem, failures: Vec::new(), checks: 0, audio: Default::default(), recording: false, start_frame: 0, start_clk: 0, text_offset: None, paused: false };
    // the 1541 is always there, as on a real setup with a drive
    // (without a DOS ROM the script runs without one)
    if let Err(Abort(e)) = r.drive_on() {
        return finish(rep, Outcome::Error(e));
    }
    r.start_frame = r.s.m.sys.vic.frame_count;
    r.start_clk = r.s.m.clk();
    let mut abort = None;
    for l in &lines {
        if opt.verbose {
            eprintln!("    {:>4}  {}", l.no, l.raw);
        }
        rep.steps += 1;
        if !l.words[0].eq_ignore_ascii_case("expect") {
            r.paused = false;
        }
        if let Err(Abort(e)) = r.step(l) {
            abort = Some(if e.starts_with("line ") { e } else { format!("line {}: {}\n      {}", l.no, l.raw, e) });
            break;
        }
        if opt.fail_fast && !r.failures.is_empty() {
            break;
        }
    }
    rep.checks = r.checks;
    rep.frames = r.s.m.sys.vic.frame_count.saturating_sub(r.start_frame);
    rep.emu_seconds = r.s.m.clk().saturating_sub(r.start_clk) as f64 / r.s.m.sys.vic.model.clock() as f64;
    let mut fails = r.failures;
    if let Some(a) = abort {
        fails.push(a);
    }
    if fails.is_empty() {
        finish(rep, Outcome::Pass)
    } else {
        finish(rep, Outcome::Fail(fails))
    }
}

/// Every *.v64t under the given files and folders, sorted.
pub fn collect(paths: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        let p = PathBuf::from(p);
        if p.is_dir() {
            let mut stack = vec![p];
            while let Some(d) = stack.pop() {
                if let Ok(rd) = std::fs::read_dir(&d) {
                    for e in rd.flatten() {
                        let q = e.path();
                        if q.is_dir() {
                            stack.push(q);
                        } else if q.extension().is_some_and(|x| x == "v64t") {
                            out.push(q);
                        }
                    }
                }
            }
        } else {
            out.push(p);
        }
    }
    out.sort();
    out.dedup();
    out
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn junit(reports: &[Report]) -> String {
    let fails = reports.iter().filter(|r| matches!(r.outcome, Outcome::Fail(_))).count();
    let errs = reports.iter().filter(|r| matches!(r.outcome, Outcome::Error(_))).count();
    let skips = reports.iter().filter(|r| matches!(r.outcome, Outcome::Skip(_))).count();
    let total: f64 = reports.iter().map(|r| r.seconds).sum();
    let mut o = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuite name=\"vera64\" tests=\"{}\" failures=\"{}\" errors=\"{}\" skipped=\"{}\" time=\"{:.3}\">\n", reports.len(), fails, errs, skips, total);
    for r in reports {
        o += &format!("  <testcase classname=\"vera64\" name=\"{}\" file=\"{}\" time=\"{:.3}\">", xml(&r.name), xml(&r.path.to_string_lossy()), r.seconds);
        match &r.outcome {
            Outcome::Pass => {}
            Outcome::Fail(f) => o += &format!("<failure message=\"{} check(s) failed\">{}</failure>", f.len(), xml(&f.join("\n"))),
            Outcome::Error(e) => o += &format!("<error message=\"{}\">{}</error>", xml(e.lines().next().unwrap_or("")), xml(e)),
            Outcome::Skip(s) => o += &format!("<skipped message=\"{}\"/>", xml(s)),
        }
        o += "</testcase>\n";
    }
    o += "</testsuite>\n";
    o
}

/// `vera64 test [--roms DIR] [--update] [--fail-fast] [-j N] [--junit FILE] [--out DIR] [-v] PATHS…`
pub fn main(args: &[String]) -> i32 {
    let mut roms = crate::default_roms();
    let mut opt_update = false;
    let mut fail_fast = false;
    let mut jobs = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let mut junit_path = None;
    let mut out = PathBuf::from("test-out");
    let mut verbose = false;
    let mut paths = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let val = |i: usize| args.get(i + 1).cloned().unwrap_or_else(|| { eprintln!("{} needs a value", a); std::process::exit(2) });
        match a {
            "--roms" => { roms = val(i); i += 1; }
            "--update" => opt_update = true,
            "--fail-fast" => fail_fast = true,
            "-j" | "--jobs" => { jobs = val(i).parse().unwrap_or(1).max(1); i += 1; }
            "--junit" => { junit_path = Some(val(i)); i += 1; }
            "--out" => { out = PathBuf::from(val(i)); i += 1; }
            "-v" | "--verbose" => { verbose = true; jobs = 1; }
            "-h" | "--help" => {
                eprintln!("usage: vera64 test [--roms DIR] [--update] [--fail-fast] [-j N] [--junit FILE] [--out DIR] [-v] SCRIPT.v64t|DIR …");
                return 0;
            }
            _ if a.starts_with('-') => { eprintln!("unknown option {}", a); return 2; }
            _ => paths.push(args[i].clone()),
        }
        i += 1;
    }
    if paths.is_empty() {
        paths.push("tests/scripts".into());
    }
    let files = collect(&paths);
    if files.is_empty() {
        eprintln!("no .v64t scripts found in {}", paths.join(", "));
        return 2;
    }
    let opt = Options { roms, update: opt_update, fail_fast, out, verbose };
    let t0 = Instant::now();
    let jobs = jobs.min(files.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for _ in 0..jobs {
            sc.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some(f) = files.get(k) else { break };
                let rep = run_script(f, &opt);
                print_report(&rep);
                results.lock().unwrap().push((k, rep));
            });
        }
    });
    let mut reports: Vec<(usize, Report)> = results.into_inner().unwrap();
    reports.sort_by_key(|r| r.0);
    let reports: Vec<Report> = reports.into_iter().map(|r| r.1).collect();
    let pass = reports.iter().filter(|r| matches!(r.outcome, Outcome::Pass)).count();
    let fail = reports.iter().filter(|r| matches!(r.outcome, Outcome::Fail(_))).count();
    let err = reports.iter().filter(|r| matches!(r.outcome, Outcome::Error(_))).count();
    let skip = reports.iter().filter(|r| matches!(r.outcome, Outcome::Skip(_))).count();
    let checks: usize = reports.iter().map(|r| r.checks).sum();
    println!("\n{} passed, {} failed, {} errors, {} skipped — {} checks in {:.1} s", pass, fail, err, skip, checks, t0.elapsed().as_secs_f64());
    if let Some(j) = junit_path {
        if let Err(e) = std::fs::write(&j, junit(&reports)) {
            eprintln!("can't write {}: {}", j, e);
        }
    }
    if fail + err > 0 { 1 } else { 0 }
}

fn print_report(r: &Report) {
    let emu = r.emu_seconds;
    let speed = if r.seconds > 0.0 { emu / r.seconds } else { 0.0 };
    match &r.outcome {
        Outcome::Pass => println!("PASS  {}  ({} checks, {:.1} s C64 time in {:.1} s, {:.0}×)", r.name, r.checks, emu, r.seconds, speed),
        Outcome::Skip(s) => println!("SKIP  {}  ({})", r.name, s),
        Outcome::Error(e) => println!("ERROR {}  {}", r.name, e),
        Outcome::Fail(f) => {
            println!("FAIL  {}  ({} of {} checks failed, at {:.1} s C64 time)", r.name, f.len(), r.checks.max(f.len()), emu);
            for x in f {
                println!("    {}", x);
            }
        }
    }
}
