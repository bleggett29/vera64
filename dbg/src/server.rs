//! Debug server for agents: one JSON object per line over TCP.
//!
//! Request:  {"cmd":"step","n":10}
//! Response: {"ok":true, ...} or {"ok":false,"error":"..."}
//!
//! See docs/REFERENCE.md for the full command list.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Licensed under the GNU General Public License v3 or later.

use vera64_core::openroms;
use vera64_core::drive::DriveKind;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use vera64_core::cpu::{disasm, Event};
use vera64_core::C64;

// ---------------------------------------------------------------- keyboard

/// (column = PA bit, row = PB bit) for each key name.
pub fn key_pos(name: &str) -> Option<(usize, u8)> {
    const T: [[&str; 8]; 8] = [
        ["DEL", "RETURN", "RIGHT", "F7", "F1", "F3", "F5", "DOWN"],
        ["3", "W", "A", "4", "Z", "S", "E", "LSHIFT"],
        ["5", "R", "D", "6", "C", "F", "T", "X"],
        ["7", "Y", "G", "8", "B", "H", "U", "V"],
        ["9", "I", "J", "0", "M", "K", "O", "N"],
        ["+", "P", "L", "-", ".", ":", "@", ","],
        ["POUND", "*", ";", "HOME", "RSHIFT", "=", "UP_ARROW", "/"],
        ["1", "LEFT_ARROW", "CTRL", "2", "SPACE", "CBM", "Q", "STOP"],
    ];
    let n = name.to_ascii_uppercase();
    for (c, row) in T.iter().enumerate() {
        for (r, k) in row.iter().enumerate() {
            if *k == n {
                return Some((c, r as u8));
            }
        }
    }
    None
}

/// ASCII character to (key, shifted).
/// Joystick "keys": JOY1_UP … JOY2_FIRE → (index into C64::joy, bit).
pub fn joy_pos(name: &str) -> Option<(usize, u8)> {
    let n = name.to_ascii_uppercase();
    let (port, dir) = n.strip_prefix("JOY")?.split_once('_')?;
    let p = match port { "1" => 0, "2" => 1, _ => return None };
    // the mouse's and paddles' buttons go through the same names: a 1351's left
    // button is FIRE and its right UP, paddle X is LEFT and Y RIGHT
    let b = match dir { "UP" => 1, "DOWN" => 2, "LEFT" => 4, "RIGHT" => 8, "FIRE" => 16, _ => return None };
    Some((p, b))
}

pub fn char_key(ch: char) -> Option<(&'static str, bool)> {
    let up = ch.to_ascii_uppercase();
    let s: &'static str = match up {
        'A'..='Z' | '0'..='9' => {
            const L: [&str; 36] = [
                "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R",
                "S", "T", "U", "V", "W", "X", "Y", "Z", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
            ];
            let i = if up.is_ascii_alphabetic() { up as usize - 'A' as usize } else { 26 + up as usize - '0' as usize };
            return Some((L[i], false));
        }
        ' ' => "SPACE",
        '\n' | '\r' => "RETURN",
        '+' => "+",
        '-' => "-",
        '*' => "*",
        '/' => "/",
        '=' => "=",
        ':' => ":",
        ';' => ";",
        ',' => ",",
        '.' => ".",
        '@' => "@",
        '!' => return Some(("1", true)),
        '"' => return Some(("2", true)),
        '#' => return Some(("3", true)),
        '$' => return Some(("4", true)),
        '%' => return Some(("5", true)),
        '&' => return Some(("6", true)),
        '\'' => return Some(("7", true)),
        '(' => return Some(("8", true)),
        ')' => return Some(("9", true)),
        '<' => return Some((",", true)),
        '>' => return Some((".", true)),
        '?' => return Some(("/", true)),
        '[' => return Some((":", true)),
        ']' => return Some((";", true)),
        _ => return None,
    };
    Some((s, false))
}

#[derive(Clone)]
struct KeyEvent {
    frame: u64,
    keys: Vec<String>,
    down: bool,
}

// ---------------------------------------------------------------- conditions

/// Tiny condition language: `a==$40 && x!=0 && mem[$d012]>=$80 || y<3`.
#[derive(Clone, Debug)]
enum Term {
    Reg(String),
    Mem(u16),
    Num(i64),
}
#[derive(Clone, Debug)]
struct Cmp {
    l: Term,
    op: String,
    r: Term,
}
#[derive(Clone, Debug)]
struct Cond {
    /// OR of ANDs.
    any: Vec<Vec<Cmp>>,
    text: String,
}

fn parse_num(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('$') {
        i64::from_str_radix(h, 16).ok()
    } else if let Some(h) = s.strip_prefix("0x") {
        i64::from_str_radix(h, 16).ok()
    } else if let Some(b) = s.strip_prefix('%') {
        i64::from_str_radix(b, 2).ok()
    } else {
        s.parse().ok()
    }
}

fn parse_term(s: &str, syms: &HashMap<String, u16>) -> Result<Term, String> {
    let s = s.trim();
    if let Some(inner) = s.strip_prefix("mem[").and_then(|t| t.strip_suffix(']')) {
        let a = parse_addr(inner, syms)?;
        return Ok(Term::Mem(a));
    }
    match s.to_ascii_lowercase().as_str() {
        "a" | "x" | "y" | "sp" | "p" | "pc" | "raster" | "cycle" | "clk" => return Ok(Term::Reg(s.to_ascii_lowercase())),
        _ => {}
    }
    if let Some(n) = parse_num(s) {
        return Ok(Term::Num(n));
    }
    if let Some(&a) = syms.get(s) {
        return Ok(Term::Num(a as i64));
    }
    Err(format!("bad term '{}'", s))
}

fn parse_cond(text: &str, syms: &HashMap<String, u16>) -> Result<Cond, String> {
    let mut any = Vec::new();
    for alt in text.split("||") {
        let mut all = Vec::new();
        for c in alt.split("&&") {
            let c = c.trim();
            let ops = ["==", "!=", ">=", "<=", ">", "<", "&"];
            let mut found = None;
            for op in ops {
                if let Some(i) = c.find(op) {
                    found = Some((i, op));
                    break;
                }
            }
            let (i, op) = found.ok_or(format!("no operator in '{}'", c))?;
            all.push(Cmp { l: parse_term(&c[..i], syms)?, op: op.to_string(), r: parse_term(&c[i + op.len()..], syms)? });
        }
        any.push(all);
    }
    Ok(Cond { any, text: text.to_string() })
}

fn term_val(t: &Term, m: &C64) -> i64 {
    match t {
        Term::Num(n) => *n,
        Term::Mem(a) => m.sys.peek(*a) as i64,
        Term::Reg(r) => match r.as_str() {
            "a" => m.cpu.a as i64,
            "x" => m.cpu.x as i64,
            "y" => m.cpu.y as i64,
            "sp" => m.cpu.sp as i64,
            "p" => m.cpu.p as i64,
            "pc" => m.cpu.pc as i64,
            "raster" => m.sys.vic.raster_line as i64,
            "cycle" => m.sys.vic.pal_cycle() as i64,
            "clk" => m.clk() as i64,
            _ => 0,
        },
    }
}

fn eval_cond(c: &Cond, m: &C64) -> bool {
    c.any.iter().any(|all| {
        all.iter().all(|cmp| {
            let l = term_val(&cmp.l, m);
            let r = term_val(&cmp.r, m);
            match cmp.op.as_str() {
                "==" => l == r,
                "!=" => l != r,
                ">=" => l >= r,
                "<=" => l <= r,
                ">" => l > r,
                "<" => l < r,
                "&" => l & r != 0,
                _ => false,
            }
        })
    })
}

fn parse_addr(s: &str, syms: &HashMap<String, u16>) -> Result<u16, String> {
    if let Some(&a) = syms.get(s.trim()) {
        return Ok(a);
    }
    parse_num(s).map(|n| n as u16).ok_or(format!("bad address '{}'", s))
}

fn val_addr(v: &Value, syms: &HashMap<String, u16>) -> Result<u16, String> {
    match v {
        Value::Number(n) => Ok(n.as_u64().unwrap_or(0) as u16),
        Value::String(s) => parse_addr(s, syms),
        _ => Err("address must be a number or string".into()),
    }
}

// ---------------------------------------------------------------- state

#[derive(Clone)]
struct Breakpoint {
    id: u32,
    pc: u16,
    cond: Option<Cond>,
    log_only: bool,
    hits: u64,
    /// For log-only: memory ranges to capture.
    capture: Vec<(u16, u16)>,
}

pub struct Session {
    pub m: C64,
    pub roms: String,
    /// ROM files picked in place of the ROM folder's own (chip -> path)
    pub rom_files: HashMap<String, String>,
    /// The kind of drive device 8 last was.
    pub drive_kind: DriveKind,
    bps: Vec<Breakpoint>,
    bp_map: Box<[bool; 0x10000]>,
    next_id: u32,
    log: VecDeque<Value>,
    keys: VecDeque<KeyEvent>,
    held: Vec<String>,
    snaps: HashMap<String, C64>,
    pub(crate) syms: HashMap<String, u16>,
    pub(crate) rsyms: HashMap<u16, String>,
    trace_on: bool,
    trace_max: usize,
    trace: VecDeque<Value>,
    /// PETSCII bytes waiting to go into the KERNAL keyboard buffer.
    paste: VecDeque<u8>,
    /// source-level debug info (cc65 or KickAssembler), from `debuginfo`
    pub src: Option<crate::srcmap::SourceMap>,
    /// the cycle profiler, from `profile`
    pub prof: Option<Box<crate::profile::Profiler>>,
    /// active C calls (cc65 debug info), innermost last
    pub cframes: Vec<crate::cvars::Frame>,
    /// C function entry address -> index into `src.cfuncs`
    c_entries: HashMap<u16, Vec<usize>>,
    /// zero-page address of cc65's C stack pointer (`sp` / `c_sp`)
    c_sp_zp: u16,
    /// types read from the source, per function
    c_decls: HashMap<usize, crate::cvars::FnDecl>,
    /// typedefs, struct/union/enum tags and constants from all the source files
    c_types: Option<crate::cvars::Types>,
}

const LOG_MAX: usize = 100_000;

impl Session {
    fn push_log(&mut self, v: Value) {
        if self.log.len() >= LOG_MAX {
            self.log.pop_front();
        }
        self.log.push_back(v);
    }

    pub fn regs(&self) -> Value {
        let c = &self.m.cpu;
        let (is, ic, id) = self.m.sys.irq_state();
        let (np, nc, nd) = self.m.sys.nmi_state();
        json!({
            "irq": {"sources": is, "clk": ic, "delay": id},
            "nmi": {"pending": np, "clk": nc, "delay": nd},
            "pc": c.pc, "a": c.a, "x": c.x, "y": c.y, "sp": c.sp, "p": c.p,
            "flags": flags(c.p), "clk": self.m.clk(),
            "raster": self.m.sys.vic.raster_line, "cycle": self.m.sys.vic.pal_cycle(),
            "frame": self.m.sys.vic.frame_count, "jammed": c.jammed,
            "src": self.src_brief(c.pc),
        })
    }

    /// "game.c:120 (enter_map)" for an address, when debug info is loaded.
    pub fn src_brief(&self, addr: u16) -> Value {
        let Some(src) = self.src.as_ref() else { return Value::Null };
        let w = src.lookup(addr, &|a| self.m.sys.peek(a));
        match w.best() {
            Some(l) => {
                let mut t = src.describe(l);
                if let Some(f) = &w.function {
                    t += &format!(" ({})", f);
                }
                json!(t)
            }
            None => Value::Null,
        }
    }

    /// Where an address is in the source, with the source text.
    pub fn where_json(&mut self, addr: u16) -> Result<Value, String> {
        let peek_m = self.m.clone();
        let src = self.src.as_mut().ok_or("no debug info loaded (debuginfo path:FILE.dbg)")?;
        let peek = |a: u16| peek_m.sys.peek(a);
        let w = src.lookup(addr, &peek);
        let mut one = |l: Option<crate::srcmap::Loc>| -> Value {
            match l {
                Some(l) => json!({"file": src.files[l.file].name, "line": l.line, "text": src.source_line(l.file, l.line)}),
                None => Value::Null,
            }
        };
        let c = one(w.c);
        let a = one(w.asm);
        let mut r = json!({"addr": addr, "c": c, "asm": a, "function": w.function, "segment": w.segment, "line_start": w.line_start});
        if addr == self.m.cpu.pc && !self.c_entries.is_empty() {
            if let Ok(l) = self.c_locals(0) {
                r["locals"] = l["vars"].clone();
            }
        }
        Ok(r)
    }

    /// The types the sources define (headers first, then the C files), read once.
    pub fn c_types(&mut self) -> crate::cvars::Types {
        if let Some(t) = &self.c_types {
            return t.clone();
        }
        let mut t = crate::cvars::Types::default();
        if let Some(src) = self.src.as_mut() {
            let mut order: Vec<usize> = (0..src.files.len()).filter(|&i| src.files[i].name.ends_with(".h")).collect();
            order.extend((0..src.files.len()).filter(|&i| src.files[i].name.ends_with(".c")));
            for fi in order {
                if let Some(lines) = src.source_text(fi) {
                    t.scan(&lines);
                }
            }
        }
        self.c_types = Some(t.clone());
        t
    }

    fn c_decl(&mut self, fi: usize) -> crate::cvars::FnDecl {
        if let Some(d) = self.c_decls.get(&fi) {
            return d.clone();
        }
        let types = self.c_types();
        let src = self.src.as_mut().unwrap();
        let f = src.cfuncs[fi].clone();
        let d = match f.loc.and_then(|l| src.source_text(l.file)) {
            Some(lines) => crate::cvars::read_decls(&lines, &f.name, &types),
            None => Default::default(),
        };
        self.c_decls.insert(fi, d.clone());
        d
    }

    fn c_sp_now(&self) -> u16 {
        let zp = self.c_sp_zp;
        self.m.sys.peek(zp) as u16 | (self.m.sys.peek(zp.wrapping_add(1)) as u16) << 8
    }

    /// The C function holding `pc`.
    fn c_func_at(&self, pc: u16) -> Option<usize> {
        let src = self.src.as_ref()?;
        let name = src.lookup(pc, &|a| self.m.sys.peek(a)).function?;
        let n = name.trim_start_matches('_');
        src.cfuncs.iter().position(|f| f.name == n)
    }

    /// Variables of one function: frame = Some(frame index) when its stack frame is known.
    fn c_vars_json(&mut self, fi: usize, frame: Option<usize>, innermost: bool) -> Vec<Value> {
        self.c_vars_typed(fi, frame, innermost).into_iter().map(|(v, _)| v).collect()
    }

    /// Variables of one function, each with its type.
    fn c_vars_typed(&mut self, fi: usize, frame: Option<usize>, innermost: bool) -> Vec<(Value, crate::cvars::CType)> {
        use crate::cvars::{CType, Kind};
        let types = self.c_types();
        let d = self.c_decl(fi);
        let f = self.src.as_ref().unwrap().cfuncs[fi].clone();
        // the callee pushes its last parameter (__fastcall__) — or, in a variadic
        // function, the argument size byte (__argsize__); a __cdecl__ callee pushes nothing
        let variadic = f.vars.iter().any(|v| v.name == "__argsize__");
        let last_param = if variadic { 1 } else { d.params.last().and_then(|(_, t)| t.size).unwrap_or(0) };
        let base = frame.map(|i| {
            let fr = self.cframes[i];
            let has_params = f.vars.iter().any(|v| v.sc == "auto" && v.offs >= 0) || !d.params.is_empty();
            if (variadic || !d.cdecl) && has_params { fr.c_sp.wrapping_sub(last_param as u16) } else { fr.c_sp }
        });
        // variadic: the fixed parameters sit above the variable ones, whose size the
        // callee learns from __argsize__ (all arguments, in bytes)
        let fixed_size: usize = d.params.iter().map(|(_, t)| t.size.unwrap_or(0)).sum();
        let vararg_shift = match (variadic, base) {
            (true, Some(b)) => (self.m.sys.peek(b) as usize).saturating_sub(fixed_size) as u16,
            _ => 0,
        };
        let c_sp = self.c_sp_now();
        let unknown = CType { text: "?".into(), size: None, kind: Kind::Int { bytes: 1, signed: false, chr: false } };
        let mut out = Vec::new();
        for v in &f.vars {
            if v.sc == "ext" || (v.sc == "static" && v.name == f.name) || v.name == "__argsize__" {
                continue;
            }
            let is_param = d.params.iter().any(|(n, _)| *n == v.name);
            let ty = d.params.iter().find(|(n, _)| *n == v.name).map(|(_, t)| t.clone()).or_else(|| d.locals.get(&v.name).cloned());
            let typed = ty.is_some();
            let ty = ty.unwrap_or_else(|| unknown.clone());
            let kind = if is_param { "param" } else if v.sc == "auto" { "local" } else { v.sc.as_str() };
            let mut e = json!({"name": v.name, "kind": kind, "type": ty.text, "size": ty.size});
            if !typed {
                e["type"] = json!("? (not found in the source; shown as one byte)");
            }
            let addr = match v.sc.as_str() {
                "auto" => base.map(|b| b.wrapping_add(v.offs as i16 as u16).wrapping_add(if is_param { vararg_shift } else { 0 })),
                "register" => Some(0x14u16.wrapping_add(v.offs as u16)), // cc65 regbank
                _ => v.addr,
            };
            match addr {
                Some(a) => {
                    e["addr"] = json!(a);
                    let m = &self.m;
                    let val = crate::cvars::value(&ty, a, &|x| m.sys.peek(x), &types);
                    e["value"] = val["value"].clone();
                    e["text"] = val["text"].clone();
                    if v.sc == "auto" && innermost && c_sp > a {
                        e["note"] = json!("not on the stack yet (the function's prologue hasn't pushed it)");
                    }
                    if v.sc == "register" && !innermost {
                        e["note"] = json!("register variable: this is the register bank now, not this frame's saved copy");
                    }
                }
                None => {
                    e["text"] = json!(if v.sc == "auto" { "(stack frame not known: the call began before debug info was loaded)" } else { "(address not known)" });
                }
            }
            out.push((e, ty));
        }
        // static locals: no csym, their labels matched to the declarations in order
        if !d.statics.is_empty() {
            let labels = f.static_labels.clone();
            let same = labels.len() == d.statics.len();
            for (k, (name, ty)) in d.statics.iter().enumerate() {
                let mut e = json!({"name": name, "kind": "static", "type": ty.text, "size": ty.size});
                match labels.get(k).filter(|_| same) {
                    Some(&a) => {
                        let m = &self.m;
                        let val = crate::cvars::value(ty, a, &|x| m.sys.peek(x), &types);
                        e["addr"] = json!(a);
                        e["value"] = val["value"].clone();
                        e["text"] = val["text"].clone();
                    }
                    None => {
                        e["text"] = json!(format!(
                            "(address not known: {} static declarations but {} data labels in the function)",
                            d.statics.len(),
                            labels.len()
                        ));
                    }
                }
                out.push((e, ty.clone()));
            }
        }
        out
    }

    /// Frame index (into cframes) of the given depth: 0 = innermost C call.
    fn c_frame_at_depth(&self, depth: usize) -> Option<usize> {
        self.cframes.len().checked_sub(1 + depth)
    }

    pub fn c_locals(&mut self, depth: usize) -> Result<Value, String> {
        if self.src.as_ref().map_or(true, |s| s.cfuncs.is_empty()) {
            return Err("no C debug info loaded (debuginfo path:FILE.dbg from cl65 -g -Wl --dbgfile,FILE.dbg)".into());
        }
        let pc = self.m.cpu.pc;
        let mut note = None;
        let (fi, frame) = if depth == 0 && self.c_func_at(pc).is_none() {
            // in assembler or library code called from C: the innermost C call
            let i = self.c_frame_at_depth(0).ok_or("the PC is not in a C function, and no C call is known")?;
            note = Some(format!("the PC (${:04X}) is in code without C line info, called from this function", pc));
            (self.cframes[i].func, Some(i))
        } else if depth == 0 {
            let fi = self.c_func_at(pc).ok_or("the PC is not in a C function")?;
            // the innermost tracked frame is this function's, unless it was entered before tracking began
            let fr = self.c_frame_at_depth(0).filter(|&i| self.cframes[i].func == fi);
            (fi, fr)
        } else {
            let i = self.c_frame_at_depth(depth).ok_or(format!("no C frame {} (the call stack has {})", depth, self.cframes.len()))?;
            (self.cframes[i].func, Some(i))
        };
        let vars = self.c_vars_json(fi, frame, depth == 0 && note.is_none());
        let name = self.src.as_ref().unwrap().cfuncs[fi].name.clone();
        let base = frame.map(|i| self.cframes[i].c_sp);
        let mut r = json!({"function": name, "frame": depth, "c_sp_at_entry": base, "c_sp": self.c_sp_now(), "vars": vars});
        if let Some(n) = note {
            r["note"] = json!(n);
        }
        Ok(r)
    }

    pub fn c_var(&mut self, name: &str) -> Result<Value, String> {
        self.c_var_typed(name, None).map(|(v, _)| v)
    }

    /// The function and frame of the C call at `depth` (as c_locals finds them).
    fn c_frame_func(&self, depth: usize) -> Option<(usize, Option<usize>, bool)> {
        let pc = self.m.cpu.pc;
        if depth == 0 {
            match self.c_func_at(pc) {
                Some(fi) => Some((fi, self.c_frame_at_depth(0).filter(|&i| self.cframes[i].func == fi), true)),
                None => self.c_frame_at_depth(0).map(|i| (self.cframes[i].func, Some(i), false)),
            }
        } else {
            self.c_frame_at_depth(depth).map(|i| (self.cframes[i].func, Some(i), false))
        }
    }

    /// A C variable by name, with its type: in frame `only` if given, else the
    /// innermost frame first, then the callers, then the globals.
    pub fn c_var_typed(&mut self, name: &str, only: Option<usize>) -> Result<(Value, crate::cvars::CType), String> {
        if self.src.as_ref().map_or(true, |s| s.cfuncs.is_empty()) {
            return Err("no C debug info loaded (debuginfo path:FILE.dbg from cl65 -g -Wl --dbgfile,FILE.dbg)".into());
        }
        let depths: Vec<usize> = match only {
            Some(f) => vec![f],
            None => (0..self.cframes.len().max(1)).collect(),
        };
        for depth in depths {
            let Some((fi, frame, innermost)) = self.c_frame_func(depth) else {
                if only.is_some() {
                    return Err(format!("no C frame {} (the call stack has {})", depth, self.cframes.len()));
                }
                continue;
            };
            let fname = self.src.as_ref().unwrap().cfuncs[fi].name.clone();
            if let Some((v, t)) = self.c_vars_typed(fi, frame, innermost).into_iter().find(|(v, _)| v["name"] == name) {
                let mut v = v;
                v["function"] = json!(fname);
                v["frame"] = json!(depth);
                return Ok((v, t));
            }
            if only.is_some() {
                return Err(format!("no variable {} in frame {} ({})", name, depth, fname));
            }
        }
        // a global: its label is _name, its type from a file-scope declaration
        let a = self.syms.get(&format!("_{}", name)).copied().ok_or(format!("no C variable {} here or in the callers, and no global _{}", name, name))?;
        let types = self.c_types();
        let mut ty = None;
        if let Some(src) = self.src.as_mut() {
            for fi in 0..src.files.len() {
                if !src.files[fi].name.ends_with(".c") {
                    continue;
                }
                if let Some(lines) = src.source_text(fi) {
                    if let Some(t) = crate::cvars::read_globals(&lines, &types).remove(name) {
                        ty = Some(t);
                        break;
                    }
                }
            }
        }
        let m = &self.m;
        match ty {
            Some(t) => {
                let val = crate::cvars::value(&t, a, &|x| m.sys.peek(x), &types);
                Ok((json!({"name": name, "kind": "global", "addr": a, "type": t.text, "size": t.size, "value": val["value"], "text": val["text"]}), t))
            }
            None => {
                let v = m.sys.peek(a);
                let t = crate::cvars::CType { text: "?".into(), size: Some(1), kind: crate::cvars::Kind::Int { bytes: 1, signed: false, chr: false } };
                Ok((json!({"name": name, "kind": "global", "addr": a, "type": "? (declaration not found in the sources; one byte shown)", "value": v, "text": v.to_string()}), t))
            }
        }
    }

    /// A C expression naming memory: a variable, then `.m`, `->m`, `[i]`, or `*` in front.
    pub fn c_path(&mut self, expr: &str, only: Option<usize>) -> Result<Value, String> {
        let types = self.c_types();
        let (base, steps) = crate::cvars::parse_path(expr, &types)?;
        let (v, ty) = self.c_var_typed(&base, only)?;
        if steps.is_empty() {
            return Ok(v);
        }
        let a = v["addr"].as_u64().ok_or(format!("{}: its address is not known ({})", base, v["text"].as_str().unwrap_or("")))? as u16;
        let m = &self.m;
        let peek = |x: u16| m.sys.peek(x);
        let (t2, a2, bits) = crate::cvars::walk(&ty, a, &steps, &peek, &types)?;
        let val = crate::cvars::value_bits(&t2, a2, bits, &peek, &types);
        let mut r = json!({"name": expr, "kind": v["kind"], "type": t2.text, "size": t2.size, "addr": a2,
            "value": val["value"], "text": val["text"], "function": v["function"], "frame": v["frame"]});
        if let Some((b, w)) = bits {
            r["bits"] = json!({"first": b, "width": w});
        }
        if r["function"].is_null() {
            r.as_object_mut().unwrap().remove("function");
            r.as_object_mut().unwrap().remove("frame");
        }
        Ok(r)
    }

    /// The C call stack, innermost first, with the source line each call is at.
    pub fn c_backtrace(&mut self) -> Result<Value, String> {
        if self.src.as_ref().map_or(true, |s| s.cfuncs.is_empty()) {
            return Err("no C debug info loaded".into());
        }
        let mut out = Vec::new();
        let mut at = self.m.cpu.pc;
        for depth in 0..self.cframes.len() {
            let fr = self.cframes[self.cframes.len() - 1 - depth];
            let name = self.src.as_ref().unwrap().cfuncs[fr.func].name.clone();
            out.push(json!({"frame": depth, "function": name, "at": at, "src": self.src_brief(at)}));
            // the caller continues after its JSR: the return address on the 6502 stack, +1
            let lo = self.m.sys.peek(0x100 + fr.s.wrapping_add(1) as u16) as u16;
            let hi = self.m.sys.peek(0x100 + fr.s.wrapping_add(2) as u16) as u16;
            at = (lo | hi << 8).wrapping_add(1).wrapping_sub(3); // the JSR itself
        }
        if !self.cframes.is_empty() && self.c_func_at(at).is_some() {
            out.push(json!({"note": "the calls further out began before debug info was loaded: not known"}));
        }
        if self.c_func_at(self.m.cpu.pc).is_some() && self.cframes.last().map(|f| Some(f.func) != self.c_func_at(self.m.cpu.pc)).unwrap_or(true) {
            out.insert(0, json!({"note": "the current function was entered before debug info was loaded: its frame is not known"}));
        }
        Ok(json!({"frames": out}))
    }

    /// Source-level stepping. mode: "in" (step into calls), "over" (run calls
    /// to their end), "finish" (run to the end of the current function).
    pub fn step_source(&mut self, mode: &str, level: Option<crate::srcmap::Level>, max: u64) -> Result<Value, String> {
        use crate::srcmap::Level;
        let src = self.src.take().ok_or("no debug info loaded (debuginfo path:FILE.dbg)")?;
        let pc0 = self.m.cpu.pc;
        let sp0 = self.m.cpu.sp;
        let level = level.unwrap_or_else(|| {
            if src.has_c() && src.at_level(pc0, Level::C, &|a| self.m.sys.peek(a)).is_some() { Level::C }
            else if src.at_level(pc0, Level::Asm, &|a| self.m.sys.peek(a)).is_some() { Level::Asm }
            else if src.has_c() { Level::C } else { Level::Asm }
        });
        let loc0 = src.at_level(pc0, level, &|a| self.m.sys.peek(a)).map(|x| x.0);
        let mut last_op = self.m.sys.peek(pc0);
        let mut n = 0u64;
        let mut reason = "steps";
        let mut extra = json!({});
        loop {
            if n >= max {
                break;
            }
            let (r, e) = self.run(None, None, None, Some(1));
            n += 1;
            if r != "steps" {
                reason = if r == "breakpoint" { "breakpoint" } else { "stopped" };
                extra = json!({"stop": r, "detail": e});
                break;
            }
            let pc = self.m.cpu.pc;
            let sp = self.m.cpu.sp;
            let returned = matches!(last_op, 0x60 | 0x40) && sp > sp0;
            last_op = self.m.sys.peek(pc);
            if mode == "finish" {
                if returned {
                    reason = "finished";
                    break;
                }
                continue;
            }
            if mode == "over" && sp < sp0 {
                continue; // inside a call (or an interrupt) below this line
            }
            if let Some((loc, start)) = src.at_level(pc, level, &|a| self.m.sys.peek(a)) {
                if start && (Some(loc) != loc0 || pc <= pc0) {
                    reason = "line";
                    break;
                }
            }
        }
        self.src = Some(src);
        let w = self.where_json(self.m.cpu.pc)?;
        Ok(json!({"stop": reason, "instructions": n, "level": if level == Level::C { "c" } else { "asm" }, "where": w, "regs": self.regs(), "detail": extra}))
    }

    fn apply_keys(&mut self) {
        let f = self.m.sys.vic.frame_count;
        while let Some(e) = self.keys.front() {
            if e.frame > f {
                break;
            }
            let e = self.keys.pop_front().unwrap();
            let _ = &e;
            for k in &e.keys {
                if k.eq_ignore_ascii_case("RESTORE") {
                    self.m.sys.restore_down = e.down;
                    continue;
                }
                if let Some((port, bit)) = joy_pos(k) {
                    if e.down {
                        self.m.sys.joy[port] |= bit;
                    } else {
                        self.m.sys.joy[port] &= !bit;
                    }
                    continue;
                }
                if let Some((c, r)) = key_pos(k) {
                    if e.down {
                        self.m.sys.keys[c] |= 1 << r;
                    } else {
                        self.m.sys.keys[c] &= !(1 << r);
                    }
                }
            }
        }
        let _ = &self.held;
        // keyboard-buffer paste: refill when the KERNAL has emptied it
        if !self.paste.is_empty() && self.m.sys.ram[0xc6] == 0 {
            let n = self.paste.len().min(self.m.sys.ram[0x289].clamp(1, 10) as usize);
            for i in 0..n {
                self.m.sys.ram[0x277 + i] = self.paste.pop_front().unwrap();
            }
            self.m.sys.ram[0xc6] = n as u8;
        }
    }

    pub fn schedule_type(&mut self, text: &str, hold: u64, gap: u64) -> Result<u64, String> {
        let mut f = self.keys.back().map(|e| e.frame + gap).unwrap_or(self.m.sys.vic.frame_count + 1);
        let start = f;
        for ch in text.chars() {
            let (k, sh) = char_key(ch).ok_or(format!("can't type '{}'", ch))?;
            let mut ks = vec![k.to_string()];
            if sh {
                ks.push("LSHIFT".into());
            }
            self.keys.push_back(KeyEvent { frame: f, keys: ks.clone(), down: true });
            self.keys.push_back(KeyEvent { frame: f + hold, keys: ks, down: false });
            f += hold + gap;
        }
        Ok(f - start)
    }

    /// Run until a stop condition. Returns (reason, extra).
    pub fn run(&mut self, max_cycles: Option<u64>, max_frames: Option<u64>, until_pc: Option<u16>, max_instr: Option<u64>) -> (String, Value) {
        let start_clk = self.m.clk();
        let start_frame = self.m.sys.vic.frame_count;
        let mut first = true;
        let mut n: u64 = 0;
        let mut last_frame = start_frame;
        self.m.sys.watch_stop = false;
        loop {
            let pc = self.m.cpu.pc;
            // breakpoints are checked before the instruction executes
            if !first && self.bp_map[pc as usize] {
                if let Some(r) = self.check_bps(pc) {
                    return ("breakpoint".into(), r);
                }
            }
            if !first && until_pc == Some(pc) {
                return ("until".into(), json!({}));
            }
            first = false;
            if !self.c_entries.is_empty() {
                let (m, zp, src) = (&self.m, self.c_sp_zp, &self.src);
                crate::cvars::track(
                    &mut self.cframes,
                    &self.c_entries,
                    pc,
                    m.cpu.sp,
                    || m.sys.peek(zp) as u16 | (m.sys.peek(zp.wrapping_add(1)) as u16) << 8,
                    |fs| {
                        // the program's code must be here (not a loader's), and for
                        // overlays, the function is the one whose code is loaded
                        let src = src.as_ref()?;
                        let peek = |a: u16| m.sys.peek(a);
                        if !src.code_loaded(pc, &peek) {
                            return None;
                        }
                        if fs.len() == 1 {
                            return Some(fs[0]);
                        }
                        let name = src.lookup(pc, &peek).function?;
                        let n = name.trim_start_matches('_');
                        fs.iter().copied().find(|&i| src.cfuncs[i].name == n)
                    },
                );
            }
            let pre_trace = if self.trace_on { Some(self.trace_entry()) } else { None };
            let pre_prof = match self.prof.as_ref() {
                Some(p) if p.on => {
                    let v = &self.m.sys.vic;
                    Some((self.m.sys.peek(pc), self.m.cpu.sp, self.m.clk(), v.raster_line as usize * v.cycles_per_line() + (v.pal_cycle() - 1), v.frame_count))
                }
                _ => None,
            };
            let ev = self.m.step();
            if let Some((op, sp0, clk0, beam, fr)) = pre_prof {
                let (pc1, sp1, clk1) = (self.m.cpu.pc, self.m.cpu.sp, self.m.clk());
                if let Some(p) = self.prof.as_mut() {
                    let v = &self.m.sys.vic;
                    if p.cycles != v.cycles_per_line() || p.lines != v.lines() as usize {
                        p.set_timing(v.lines() as usize, v.cycles_per_line(), v.model.clock() as f64);
                    }
                    p.step(ev, pc, op, sp0, clk0, beam, fr, pc1, sp1, clk1);
                }
            }
            if let Some(t) = pre_trace {
                if ev == Event::Instruction {
                    if self.trace.len() >= self.trace_max {
                        self.trace.pop_front();
                    }
                    self.trace.push_back(t);
                }
            }
            n += 1;
            if !self.m.sys.watch_hits.is_empty() {
                let hits: Vec<_> = self.m.sys.watch_hits.drain(..).collect();
                for h in hits {
                    self.push_log(json!({"type":"watch","addr":h.addr,"value":h.value,"write":h.write,"pc":h.pc,"clk":h.clk}));
                }
                if self.m.sys.watch_stop {
                    self.m.sys.watch_stop = false;
                    return ("watchpoint".into(), json!({}));
                }
            }
            if ev == Event::Jam {
                return ("jam".into(), json!({}));
            }
            if let Some(d) = self.m.sys.drive.as_mut() {
                if let Some((dpc, dclk)) = d.break_hit.take() {
                    return ("drive_breakpoint".into(), json!({"pc":dpc,"drive_clk":dclk,"a":d.cpu.a,"x":d.cpu.x,"y":d.cpu.y,"sp":d.cpu.sp,"p":d.cpu.p}));
                }
            }
            let fc = self.m.sys.vic.frame_count;
            if fc != last_frame {
                last_frame = fc;
                self.apply_keys();
            }
            if let Some(c) = max_cycles {
                if self.m.clk() - start_clk >= c {
                    return ("cycles".into(), json!({}));
                }
            }
            if let Some(f) = max_frames {
                if fc - start_frame >= f {
                    return ("frames".into(), json!({}));
                }
            }
            if let Some(i) = max_instr {
                if n >= i {
                    return ("steps".into(), json!({}));
                }
            }
        }
    }

    fn trace_entry(&self) -> Value {
        let c = &self.m.cpu;
        let (_, txt) = disasm(|a| self.m.sys.peek(a), c.pc);
        json!({"pc":c.pc,"a":c.a,"x":c.x,"y":c.y,"sp":c.sp,"p":c.p,"clk":self.m.clk(),"ins":txt})
    }

    /// Evaluate breakpoints at `pc`. Returns Some(info) to stop.
    fn check_bps(&mut self, pc: u16) -> Option<Value> {
        let mut stop = None;
        let mut logs = Vec::new();
        for i in 0..self.bps.len() {
            if self.bps[i].pc != pc {
                continue;
            }
            let ok = match &self.bps[i].cond {
                Some(c) => eval_cond(c, &self.m),
                None => true,
            };
            if !ok {
                continue;
            }
            self.bps[i].hits += 1;
            let bp = self.bps[i].clone();
            if bp.log_only {
                let mut e = json!({"type":"break","id":bp.id,"regs":self.regs()});
                if !bp.capture.is_empty() {
                    let mut caps = serde_json::Map::new();
                    for (lo, hi) in &bp.capture {
                        let bytes: Vec<u8> = (*lo..=*hi).map(|a| self.m.sys.peek(a)).collect();
                        caps.insert(format!("{:04x}", lo), json!(hex(&bytes)));
                    }
                    e["mem"] = Value::Object(caps);
                }
                logs.push(e);
            } else if stop.is_none() {
                stop = Some(json!({"id":bp.id,"hits":bp.hits}));
            }
        }
        for l in logs {
            self.push_log(l);
        }
        stop
    }

    fn rebuild_bp_map(&mut self) {
        self.bp_map.fill(false);
        for b in &self.bps {
            self.bp_map[b.pc as usize] = true;
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if s.len() % 2 != 0 {
        return Err("odd hex length".into());
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string())).collect()
}

fn flags(p: u8) -> String {
    let n = "NV-BDIZC";
    n.chars().enumerate().map(|(i, c)| if p & (0x80 >> i) != 0 { c } else { '.' }).collect()
}

/// Decode the current text screen (25 lines of 40 chars).
/// The text screen decoded for a game's own font that lays out its characters
/// as ASCII minus `off` (e.g. 32: screen code 0 = space, 0x21 = 'A'). Codes
/// that don't land on printable ASCII decode as '#'.
pub fn screen_text_offset(m: &C64, off: u8) -> String {
    let bank = 3 - (m.sys.cia2.pa_out() & 3) as usize;
    let base = bank * 0x4000 + (((m.sys.vic.regs[0x18] & 0xf0) as usize) << 6);
    let mut out = String::new();
    for row in 0..25 {
        for col in 0..40 {
            let c = (m.sys.ram[(base + row * 40 + col) & 0xffff] & 0x7f).wrapping_add(off);
            out.push(if (0x20..0x7f).contains(&c) { c as char } else { '#' });
        }
        out.push('\n');
    }
    out
}

pub fn screen_text(m: &C64) -> String {
    let bank = 3 - (m.sys.cia2.pa_out() & 3) as usize;
    let d018 = m.sys.vic.regs[0x18];
    let base = bank * 0x4000 + (((d018 & 0xf0) as usize) << 6);
    let lower = d018 & 0x02 != 0;
    let mut out = String::new();
    for row in 0..25 {
        for col in 0..40 {
            let sc = m.sys.ram[(base + row * 40 + col) & 0xffff] & 0x7f;
            let ch = match sc {
                0 => '@',
                1..=26 => {
                    if lower {
                        (b'a' + sc - 1) as char
                    } else {
                        (b'A' + sc - 1) as char
                    }
                }
                27 => '[',
                28 => '\\',
                29 => ']',
                30 => '^',
                31 => '_',
                32..=63 => sc as char,
                65..=90 if lower => (b'A' + sc - 65) as char,
                _ => '#',
            };
            out.push(ch);
        }
        out.push('\n');
    }
    out
}

pub fn load_prg(m: &mut C64, data: &[u8], basic: bool) -> Result<(u16, u16), String> {
    if data.len() < 3 {
        return Err("prg too short".into());
    }
    let start = data[0] as u16 | (data[1] as u16) << 8;
    let body = &data[2..];
    let end = start as usize + body.len();
    if end > 0x10000 {
        return Err("prg too long".into());
    }
    m.sys.ram[start as usize..end].copy_from_slice(body);
    let end = end as u16;
    if basic {
        // like VICE's autostart: set BASIC end pointers
        for z in [0x2d, 0x2f, 0x31, 0xae] {
            m.sys.ram[z] = end as u8;
            m.sys.ram[z + 1] = (end >> 8) as u8;
        }
    }
    Ok((start, end))
}

fn load_symbols(text: &str) -> HashMap<String, u16> {
    // cc65 ld65 -Ln: "al 00080D .main"   VICE: "al C:080d .main"
    let mut h = HashMap::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 && parts[0] == "al" {
            let a = parts[1].trim_start_matches("C:");
            if let Ok(v) = u32::from_str_radix(a, 16) {
                let name = parts[2].trim_start_matches('.').to_string();
                h.insert(name, v as u16);
            }
        }
    }
    h
}

// ---------------------------------------------------------------- dispatch

/// With debug info loaded, "game.c:120" works wherever an address does.
fn resolve_src(s: &Session, req: &Value) -> Result<Option<Value>, String> {
    let Some(src) = s.src.as_ref() else { return Ok(None) };
    let mut out = None;
    for k in ["pc", "addr", "until", "lo", "hi"] {
        if let Some(t) = req[k].as_str() {
            if let Some((f, l)) = crate::srcmap::parse_file_line(t) {
                let (_, addrs, _) = src.line_addrs(f, l, &|a| s.m.sys.peek(a))?;
                let o = out.get_or_insert_with(|| req.clone());
                o[k] = json!(addrs[0]);
            }
        }
    }
    Ok(out)
}

pub fn handle(s: &mut Session, req: &Value) -> Result<Value, String> {
    let resolved = resolve_src(s, req)?;
    let req = resolved.as_ref().unwrap_or(req);
    let cmd = req["cmd"].as_str().ok_or("missing cmd")?;
    if matches!(cmd, "reset" | "snapshot_load" | "cart" | "load_prg") {
        // the machine's C calls no longer match what was recorded
        s.cframes.clear();
    }
    let u = |k: &str| req[k].as_u64();
    match cmd {
        "help" => Ok(json!({"commands": [
            "info","regs","set_regs","step","run","reset",
            "break_add","break_list","break_del","break_clear",
            "watch_add","watch_clear","log",
            "mem","mem_write","disasm","screen_text","screenshot",
            "type","paste","keys","snapshot_save","snapshot_load","snapshot_list","snapshot_prg","cart",
            "load_prg","symbols","profile","profile_report","profile_map","debuginfo","where","source","step_line","finish","trace","vic","sprites","cia","drive","drive_mem","drive_disasm","drive_break_add","drive_break_del","drive_break_list","drive_log","sid","audio","reu","georam","port","userport","roms","pack","tape","quit"]})),
        "info" | "regs" => Ok(s.regs()),
        "set_regs" => {
            let c = &mut s.m.cpu;
            if let Some(v) = u("pc") { c.pc = v as u16; }
            if let Some(v) = u("a") { c.a = v as u8; }
            if let Some(v) = u("x") { c.x = v as u8; }
            if let Some(v) = u("y") { c.y = v as u8; }
            if let Some(v) = u("sp") { c.sp = v as u8; }
            if let Some(v) = u("p") { c.p = v as u8; }
            Ok(s.regs())
        }
        "step" => {
            let n = u("n").unwrap_or(1);
            let (reason, extra) = s.run(None, None, None, Some(n));
            Ok(json!({"stop":reason,"detail":extra,"regs":s.regs()}))
        }
        "run" => {
            let until = match req.get("until") {
                Some(v) if !v.is_null() => Some(val_addr(v, &s.syms)?),
                _ => None,
            };
            let cycles = u("cycles");
            let frames = u("frames");
            let steps = u("steps");
            if cycles.is_none() && frames.is_none() && steps.is_none() && until.is_none() && s.bps.is_empty() && !s.m.sys.watch_any {
                return Err("run needs a limit (cycles/frames/steps/until) or a breakpoint".into());
            }
            // safety net: 60 s of C64 time unless told otherwise
            let cycles = cycles.or(if frames.is_none() && steps.is_none() { Some(s.m.sys.vic.model.clock() as u64 * 60) } else { None });
            let (reason, extra) = s.run(cycles, frames, until, steps);
            Ok(json!({"stop":reason,"detail":extra,"regs":s.regs()}))
        }
        "reset" => {
            // "keep_drive": the drive and the disk in it (with what was written) survive the
            // power cycle, as they do on a desk; without it the machine comes up bare
            let kept = if req["keep_drive"].as_bool() == Some(true) && req["hard"].as_bool().unwrap_or(true) {
                s.m.sys.drive.as_mut().map(|d| {
                    let dirty = d.hw.dirty || d.hw.image.as_ref().is_some_and(|i| i.dirty);
                    (d.kind(), d.image_bytes(), dirty)
                })
            } else {
                None
            };
            if req["hard"].as_bool().unwrap_or(true) {
                // a power cycle keeps the machine model (PAL/NTSC, chips), the live audio tap
                // and the external audio input (an active feed starts over)
                let keep = s.m.model();
                let live = s.m.sys.sid.live_on;
                let collect = s.m.sys.sid.collect;
                // so do a GeoRAM (likewise), a second SID and what's on the control ports
                let geo = s.m.sys.georam.as_ref().map(|g| g.size_kb);
                let sid2 = s.m.sys.sid2.as_ref().map(|x| (s.m.sys.sid2_addr, x.model()));
                let ports = s.m.sys.ports.clone();
                let inp = s.m.sys.sid.take_input();
                // a REU stays plugged in (its RAM comes up in the power-on pattern, as in VICE)
                let reu = s.m.sys.reu.as_ref().map(|r| r.size_kb);
                // and a cartridge stays in its slot, with what was written to its flash;
                // "keep_cart":false takes it out (an autostart needs BASIC, not the cartridge)
                let cart = if req["keep_cart"].as_bool().unwrap_or(true) { s.m.sys.cart.take() } else { None };
                s.m = s.new_machine()?;
                if cart.is_some() {
                    s.m.sys.cart = cart;
                    s.m.hard_reset();
                }
                if let Some(kb) = reu {
                    s.m.sys.reu = Some(Box::new(vera64_core::reu::Reu::new(kb)?));
                    s.m.hard_reset();
                }
                if let Some(kb) = geo {
                    s.m.sys.georam = Some(Box::new(vera64_core::georam::GeoRam::new(kb)?));
                }
                s.m.sys.ports = ports;
                s.m.sys.ports.reset();
                s.m.sys.set_sid2(sid2)?;
                s.m.sys.sound_live(live);
                s.m.sys.sound_collect(collect);
                if let Some(mut feed) = inp {
                    // an active feed starts over from the top of its playlist
                    feed.reset_if_active();
                    s.m.sys.sid.restore_input(feed);
                }
                if keep != s.m.model() {
                    s.m.set_model(keep);
                    s.m.hard_reset();
                }
            } else {
                s.m.hard_reset();
            }
            if let Some(md) = req["model"].as_str() {
                let md = vera64_core::c64::Model::parse(md).ok_or("model must be c64, c64c, ntsc (c64ntsc), newntsc (c64cntsc), oldntsc or drean (paln)")?;
                s.m.set_model(md);
                s.m.hard_reset();
            }
            if let Some((kind, disk, dirty)) = kept {
                let rom = s.drive_rom(kind)?;
                s.m.enable_drive(&rom)?;
                if let Some(b) = disk {
                    s.m.attach_image(&b)?;
                    // writes not saved to a file yet are still unsaved
                    if let Some(i) = s.m.sys.drive.as_mut().and_then(|d| d.hw.image.as_mut()) {
                        i.dirty = dirty;
                    }
                }
            }
            if let Some(model) = req["cia"].as_str() {
                let m = match model {
                    "6526" => vera64_core::cia::CiaModel::Mos6526,
                    "6526a" | "6526A" | "8521" => vera64_core::cia::CiaModel::Mos6526A,
                    _ => return Err("cia must be 6526 or 6526a".into()),
                };
                s.m.sys.cia1.model = m;
                s.m.sys.cia2.model = m;
            }
            s.keys.clear();
            s.paste.clear();
            Ok(s.regs())
        }
        "break_add" => {
            let pc = val_addr(&req["pc"], &s.syms)?;
            let cond = match req["cond"].as_str() {
                Some(t) => Some(parse_cond(t, &s.syms)?),
                None => None,
            };
            let mut capture = Vec::new();
            if let Some(arr) = req["capture"].as_array() {
                for r in arr {
                    let lo = val_addr(&r[0], &s.syms)?;
                    let hi = val_addr(&r[1], &s.syms)?;
                    capture.push((lo, hi));
                }
            }
            let id = s.next_id;
            s.next_id += 1;
            s.bps.push(Breakpoint { id, pc, cond, log_only: req["log"].as_bool().unwrap_or(false), hits: 0, capture });
            s.rebuild_bp_map();
            Ok(json!({"id":id,"pc":pc}))
        }
        "break_list" => Ok(json!({"breakpoints": s.bps.iter().map(|b| json!({
            "id":b.id,"pc":b.pc,"sym":s.rsyms.get(&b.pc),"cond":b.cond.as_ref().map(|c| c.text.clone()),
            "log":b.log_only,"hits":b.hits,"src":s.src_brief(b.pc)})).collect::<Vec<_>>()})),
        "break_del" => {
            let id = u("id").ok_or("id")? as u32;
            s.bps.retain(|b| b.id != id);
            s.rebuild_bp_map();
            Ok(json!({}))
        }
        "break_clear" => {
            s.bps.clear();
            s.rebuild_bp_map();
            Ok(json!({}))
        }
        "watch_add" => {
            let lo = val_addr(&req["lo"], &s.syms)?;
            let hi = match req.get("hi") { Some(v) if !v.is_null() => val_addr(v, &s.syms)?, _ => lo };
            let r = req["read"].as_bool().unwrap_or(false);
            let w = req["write"].as_bool().unwrap_or(true);
            let stop = !req["log"].as_bool().unwrap_or(false);
            s.m.sys.set_watch(lo, hi, r, w, stop);
            Ok(json!({"lo":lo,"hi":hi,"read":r,"write":w,"stop":stop}))
        }
        "watch_clear" => {
            s.m.sys.clear_watches();
            Ok(json!({}))
        }
        "log" => {
            let max = u("max").unwrap_or(1000) as usize;
            let n = max.min(s.log.len());
            let items: Vec<Value> = s.log.drain(..n).collect();
            Ok(json!({"entries":items,"remaining":s.log.len()}))
        }
        "mem" => {
            let a = val_addr(&req["addr"], &s.syms)?;
            let len = u("len").unwrap_or(16).min(0x10000) as usize;
            let ram = req["bank"].as_str() == Some("ram");
            let bytes: Vec<u8> = (0..len)
                .map(|i| {
                    let ad = a.wrapping_add(i as u16);
                    if ram { s.m.sys.ram[ad as usize] } else { s.m.sys.peek(ad) }
                })
                .collect();
            Ok(json!({"addr":a,"hex":hex(&bytes)}))
        }
        "mem_write" => {
            let a = val_addr(&req["addr"], &s.syms)?;
            let bytes = unhex(req["hex"].as_str().ok_or("hex")?)?;
            // "io":true writes through the memory map (VIC, SID, CIA registers, colour RAM);
            // the default writes RAM, also under ROM and I/O
            let io = req["io"].as_bool().unwrap_or(false);
            for (i, b) in bytes.iter().enumerate() {
                let ad = a.wrapping_add(i as u16);
                if io {
                    s.m.sys.mem_write(ad, *b);
                } else {
                    s.m.sys.ram[ad as usize] = *b;
                }
            }
            Ok(json!({"written":bytes.len()}))
        }
        "disasm" => {
            let mut a = match req.get("addr") { Some(v) if !v.is_null() => val_addr(v, &s.syms)?, _ => s.m.cpu.pc };
            let n = u("n").unwrap_or(10);
            let mut lines = Vec::new();
            for _ in 0..n {
                let (b, t) = disasm(|x| s.m.sys.peek(x), a);
                let len = vera64_core::cpu::OPLEN[s.m.sys.peek(a) as usize] as u16;
                let mut ln = json!({"addr":a,"sym":s.rsyms.get(&a),"bytes":b,"text":t});
                if let Some(src) = s.src.as_ref() {
                    let w = src.lookup(a, &|x| s.m.sys.peek(x));
                    if let (true, Some(l)) = (w.line_start, w.best()) {
                        ln["src"] = json!(src.describe(l));
                    }
                }
                lines.push(ln);
                a = a.wrapping_add(len);
            }
            Ok(json!({"lines":lines}))
        }
        "screen_text" => Ok(json!({"text": match u("offset") {
            Some(o) => screen_text_offset(&s.m, o as u8),
            None => screen_text(&s.m),
        }})),
        "screenshot" => {
            let path = req["path"].as_str().unwrap_or("/tmp/vera64.png").to_string();
            crate::shot::save_png(&s.m, &path).map_err(|e| e.to_string())?;
            Ok(json!({"path":path,"width":vera64_core::vic::SCREEN_W,"height":s.m.sys.vic.screen_h()}))
        }
        "type" => {
            let text = req["text"].as_str().ok_or("text")?;
            let hold = u("hold").unwrap_or(2);
            let gap = u("gap").unwrap_or(2);
            let frames = s.schedule_type(text, hold, gap)?;
            Ok(json!({"queued_frames":frames}))
        }
        "paste" => {
            // fast text entry through the KERNAL keyboard buffer ($0277/$C6)
            let text = req["text"].as_str().ok_or("text")?;
            for ch in text.chars() {
                let b = match ch {
                    '\n' | '\r' => 13,
                    'a'..='z' => ch.to_ascii_uppercase() as u8,
                    c if (c as u32) < 256 => c as u8, // 128-255: raw PETSCII (e.g. \u{93} CLR/HOME)
                    _ => return Err(format!("can't paste '{}'", ch)),
                };
                s.paste.push_back(b);
            }
            Ok(json!({"queued":s.paste.len()}))
        }
        "keys" => {
            // {"cmd":"keys","keys":["STOP"],"frames":3}  press, hold N frames, release
            let ks: Vec<String> = req["keys"].as_array().ok_or("keys")?.iter().filter_map(|k| k.as_str().map(String::from)).collect();
            for k in &ks {
                if key_pos(k).is_none() && joy_pos(k).is_none() && !k.eq_ignore_ascii_case("RESTORE") {
                    return Err(format!("unknown key {}", k));
                }
            }
            let hold = u("frames").unwrap_or(2);
            let f = s.keys.back().map(|e| e.frame + 1).unwrap_or(s.m.sys.vic.frame_count + 1);
            s.keys.push_back(KeyEvent { frame: f, keys: ks.clone(), down: true });
            s.keys.push_back(KeyEvent { frame: f + hold, keys: ks, down: false });
            Ok(json!({"press_frame":f,"release_frame":f+hold}))
        }
        "snapshot_save" => {
            // {"name":"x"} in memory; {"path":"x.v64s"} to a file (with "name" too: both)
            let mut out = json!({"clk": s.m.clk()});
            if let Some(path) = req["path"].as_str() {
                let data = vera64_core::snap::save(&s.m)?;
                std::fs::write(path, &data).map_err(|e| format!("{}: {}", path, e))?;
                out["path"] = json!(path);
                out["bytes"] = json!(data.len());
            }
            if req["path"].is_null() || req["name"].is_string() {
                let name = req["name"].as_str().unwrap_or("default").to_string();
                s.snaps.insert(name.clone(), s.m.clone());
                out["name"] = json!(name);
            }
            Ok(out)
        }
        "snapshot_load" => {
            // {"name":"x"} from memory; {"path":"x.v64s"} from a file
            // the external audio input is outside the snapshot: it keeps going
            let mut warn = Vec::new();
            let mut switched = None;
            let inp = s.m.sys.sid.take_input();
            // who is listening belongs to this session, not to the snapshot
            let (live, collect) = (s.m.sys.sid.live_on, s.m.sys.sid.collect);
            if let Some(path) = req["path"].as_str() {
                let data = std::fs::read(path).map_err(|e| format!("{}: {}", path, e))?;
                let mut roms: Vec<Vec<u8>> = [DriveKind::C1541, DriveKind::C1581].into_iter().filter_map(|k| s.drive_rom(k).ok()).collect();
                roms.extend(C64::rom_candidates(&s.roms, "dos1541").iter().filter_map(|p| std::fs::read(p).ok()));
                let roms: Vec<&[u8]> = roms.iter().map(|r| &r[..]).collect();
                switched = s.roms_for_snapshot(&data);
                let l = vera64_core::snap::load(&s.m, &data, &roms)?;
                s.m = l.machine;
                warn = l.rom_mismatch;
            } else {
                let name = req["name"].as_str().unwrap_or("default");
                s.m = s.snaps.get(name).ok_or(format!("no snapshot {}", name))?.clone();
            }
            s.m.sys.sound_live(live);
            if collect != s.m.sys.sid.collect {
                s.m.sys.sound_collect(collect);
            }
            if let Some(feed) = inp {
                s.m.sys.sid.restore_input(feed);
            }
            s.keys.clear();
            s.paste.clear();
            let mut r = s.regs();
            if let Some(n) = switched {
                r["roms"] = json!(n);
            }
            if !warn.is_empty() {
                r["warning"] = json!(format!("these ROMs differ from the ones the snapshot was taken with: {}", warn.join(", ")));
            }
            Ok(r)
        }
        "pack" => {
            // {"cmd":"pack","kind":"audio","in":"x.wav","out":"x.reu","rate":16000}: a REUAUDIO
            // fmt-3 image; {"cmd":"pack","kind":"video","raw":"f.raw","out":"v.reu","fps":24,
            // "audio":"a.wav","size":16777216,"cap":200,"hyst":16,"rawframes":..,"audiodata":..,
            // "verify":true}: a BDV2 image (vera64-pack, as `vera64 pack`). "load":true then puts
            // the image into the REU (one big enough goes in). Returns the report lines.
            // The RADLANDS image converters: {"cmd":"pack","kind":"art","out":"DIR",
            // "images":["a.png",..],"cap":80} (cell art; "preview":"OUT.png" with one image
            // converts it to a preview only); {"cmd":"pack","kind":"plate","in":"x.png",
            // "out":"x.bin","preview":"p.png","bg":0} (multicolour plate); kind "screen" the
            // same as a $A000 loading screen PRG, which "load":true puts into RAM.
            let out = req["out"].as_str().ok_or("pack needs \"out\": the file (or for art, the folder) to write")?.to_string();
            let mut report: Vec<String> = Vec::new();
            match req["kind"].as_str().unwrap_or("") {
                "audio" => {
                    let src = req["in"].as_str().ok_or("pack audio needs \"in\": a WAV")?;
                    let rate = req["rate"].as_u64().unwrap_or(16000) as u32;
                    vera64_pack::pack_audio_log(src, &out, rate, &mut |l| report.push(l))?;
                }
                "video" => {
                    let raw = req["raw"].as_str().ok_or("pack video needs \"raw\": 320x200 8-bit gray frames")?;
                    let mut o = vera64_pack::VideoOpts::new(raw, &out);
                    let n = |k: &str, d: usize| req[k].as_u64().map(|v| v as usize).unwrap_or(d);
                    o.fps = n("fps", o.fps);
                    o.size = n("size", o.size);
                    o.cap = n("cap", o.cap);
                    o.hyst = n("hyst", o.hyst);
                    o.audio = req["audio"].as_str().map(|x| x.to_string());
                    o.rawframes = req["rawframes"].as_str().map(|x| x.to_string());
                    o.audiodata = req["audiodata"].as_str().map(|x| x.to_string());
                    o.verify = req["verify"].as_bool().unwrap_or(true);
                    vera64_pack::pack_video_log(&o, &mut |l| report.push(l))?;
                }
                "art" => {
                    let imgs: Vec<String> = match &req["images"] {
                        Value::String(x) => vec![x.clone()],
                        Value::Array(a) => a.iter().filter_map(|v| v.as_str().map(|x| x.to_string())).collect(),
                        _ => Vec::new(),
                    };
                    if imgs.is_empty() {
                        return Err("pack art needs \"images\": one or more pictures".into());
                    }
                    let mut args: Vec<String> = Vec::new();
                    if let Some(p) = req["preview"].as_str() {
                        // only a preview of one picture
                        args.extend(["--only-preview".to_string(), imgs[0].clone(), p.to_string()]);
                    } else {
                        args.push(out.clone());
                        args.extend(imgs);
                        if let Some(c) = req["cap"].as_u64() {
                            args.extend(["--cap".to_string(), c.to_string()]);
                        }
                    }
                    vera64_pack::img::cmd_art_log(&args, &mut |l| report.push(l))?;
                }
                "plate" | "screen" => {
                    let kind = req["kind"].as_str().unwrap();
                    let src = req["in"].as_str().ok_or(format!("pack {} needs \"in\": a picture", kind))?;
                    let mut args = vec![src.to_string(), out.clone()];
                    if let Some(p) = req["preview"].as_str() {
                        args.extend(["--preview".to_string(), p.to_string()]);
                    }
                    if let Some(b) = req["bg"].as_u64() {
                        args.extend(["--bg".to_string(), b.to_string()]);
                    }
                    if kind == "plate" {
                        vera64_pack::img::cmd_plate_log(&args, &mut |l| report.push(l))?;
                    } else {
                        vera64_pack::img::cmd_screen_log(&args, &mut |l| report.push(l))?;
                    }
                }
                k => return Err(format!("pack kind {:?} (audio, video, art, plate or screen)", k)),
            }
            let kind = req["kind"].as_str().unwrap_or("");
            let bytes = std::fs::metadata(&out).map(|m| if m.is_file() { m.len() } else { 0 }).unwrap_or(0);
            let mut r = json!({"out": out, "bytes": bytes, "report": report});
            if req["load"].as_bool() == Some(true) && kind == "screen" {
                handle(s, &json!({"cmd":"load_prg","path":out,"basic":false}))?;
                r["loaded"] = json!("$A000");
            } else if req["load"].as_bool() == Some(true) && matches!(kind, "art" | "plate") {
                return Err(format!("pack {}: load only works for audio, video (into the REU) and screen (into RAM)", kind));
            } else if req["load"].as_bool() == Some(true) {
                let l = handle(s, &json!({"cmd":"reu","load":out}))?;
                r["reu_kb"] = l["size_kb"].clone();
            }
            Ok(r)
        }
        "userport" => {
            // {"cmd":"userport","device":"sampler8"} plug in a device: sampler8 (VICE's 8-bit
            // stereo sampler: $DD01 reads the audio feed, PA3 picks the channel), sampler4
            // (VICE's 4-bit sampler: PB4-7 while PA2 is low), none; {} what is plugged in.
            // The samplers read the audio feed given with {"cmd":"audio","input":"x.wav"}.
            use vera64_core::c64::Userport;
            if let Some(d) = req["device"].as_str() {
                s.m.sys.userport = match d {
                    "none" | "" => Userport::None,
                    "sampler4" | "4bit" => Userport::Sampler4,
                    "sampler8" | "8bss" | "sampler" => Userport::Sampler8,
                    _ => return Err(format!("user port device {:?} (sampler8, sampler4, none)", d)),
                };
            }
            Ok(json!({"device": s.m.sys.userport.name(), "feed": s.m.sys.sid.input_active()}))
        }
        "roms" => {
            // {"cmd":"roms"}: each chip's ROM in use and the files in the ROM folder that fit it;
            // {"cmd":"roms","kernal":"path"} use that file ("folder": the ROM folder's, "open": the
            // built-in one, "default": what it started with), for
            // basic, kernal, chargen, dos1541, dos1581; then a power cycle ("apply":false: at the next one);
            // a disk in the drive stays in
            let chips = ["basic", "kernal", "chargen", "dos1541", "dos1581"];
            let mut changed = false;
            let before = s.rom_files.clone();
            for c in chips {
                match &req[c] {
                    Value::String(p) if p == "default" || p.is_empty() => {
                        changed |= s.rom_files.remove(c).is_some();
                    }
                    Value::String(p) if p == openroms::PATH => {
                        // the built-in one
                        openroms::image(c).ok_or(format!("there is no built-in {} ROM", c))?;
                        changed |= s.rom_files.insert(c.to_string(), p.clone()).as_deref() != Some(p.as_str());
                    }
                    Value::String(p) => {
                        // "folder": the ROM folder's own
                        let p = &if p == "folder" {
                            let f = C64::rom_candidates(&s.roms, c).into_iter().next();
                            f.ok_or(format!("no {} ROM in the ROM folder", c))?.to_string_lossy().to_string()
                        } else {
                            p.clone()
                        };
                        let d = std::fs::read(p).map_err(|e| format!("{}: {}", p, e))?;
                        if d.len() != C64::rom_size(c) {
                            return Err(format!("{}: {} bytes; a {} ROM has {}", p, d.len(), c, C64::rom_size(c)));
                        }
                        changed |= s.rom_files.insert(c.to_string(), p.clone()).as_deref() != Some(p.as_str());
                    }
                    Value::Null => {}
                    _ => return Err(format!("{}: a file path or \"default\"", c)),
                }
            }
            let mut note = Value::Null;
            if changed {
                match s.pair_roms(req["basic"].is_string() && !req["kernal"].is_string()) {
                    Ok(n) => note = json!(n),
                    Err(e) => {
                        s.rom_files = before;
                        return Err(e);
                    }
                }
            }
            let apply = changed && req["apply"].as_bool() != Some(false);
            if apply {
                // a power cycle with the new ROMs, the disk (and drive) kept
                handle(s, &json!({"cmd":"reset","keep_drive":true}))?;
            }
            let mut out = serde_json::Map::new();
            for c in chips {
                let cur = s.rom(c).map(|(_, p)| p).unwrap_or_default();
                let built_in = openroms::image(c).map(|_| json!({"file": openroms::label(c), "path": openroms::PATH}));
                let files = C64::rom_candidates(&s.roms, c)
                    .into_iter()
                    .map(|p| json!({"file": p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(), "path": p.to_string_lossy()}));
                let first = if c == "dos1541" { !openroms::dos_from_folder(&s.roms) } else { openroms::source(&s.roms).0 };
                let cands: Vec<Value> = if first { built_in.into_iter().chain(files).collect() } else { files.chain(built_in).collect() };
                out.insert(c.to_string(), json!({"current": cur, "custom": s.rom_files.contains_key(c), "candidates": cands}));
            }
            let (open, dir) = openroms::source(&s.roms);
            let mut r = json!({"dir": dir, "default": if open { "open" } else { "folder" }, "chips": out, "applied": apply});
            if !note.is_null() {
                r["note"] = note;
            }
            Ok(r)
        }
        "reu" => {
            // {"cmd":"reu","size":512} plug in a REU (KB: 128 = 1700, 256 = 1764, 512 = 1750,
            // 1024..16384); {"detach":true}; {"save":"x.reu"} / {"load":"x.reu"} its RAM
            // (with no REU, or a smaller one, a REU big enough for the image goes in); {} state
            if let Some(kb) = req["size"].as_u64() {
                s.m.sys.georam = None; // the two would answer at the same addresses
                s.m.sys.reu = Some(Box::new(vera64_core::reu::Reu::new(kb as u32)?));
            }
            if req["detach"].as_bool() == Some(true) {
                s.m.sys.reu = None;
            }
            if let Some(path) = req["load"].as_str() {
                // an image without a REU (or bigger than it) plugs in one that holds it
                let d = std::fs::read(path).map_err(|e| format!("{}: {}", path, e))?;
                let need = [128u32, 256, 512, 1024, 2048, 4096, 8192, 16384]
                    .into_iter()
                    .find(|&k| k as usize * 1024 >= d.len())
                    .ok_or(format!("{}: {} bytes, more than the largest REU (16 MB)", path, d.len()))?;
                if s.m.sys.reu.as_ref().map_or(true, |r| r.ram.len() < d.len()) {
                    s.m.sys.reu = Some(Box::new(vera64_core::reu::Reu::new(need)?));
                    s.m.sys.georam = None;
                }
                let r = s.m.sys.reu.as_mut().unwrap();
                let n = d.len().min(r.ram.len());
                r.ram[..n].copy_from_slice(&d[..n]);
            }
            if let Some(path) = req["save"].as_str() {
                let r = s.m.sys.reu.as_ref().ok_or("no REU")?;
                std::fs::write(path, &r.ram).map_err(|e| format!("{}: {}", path, e))?;
            }
            match s.m.sys.reu.as_ref() {
                Some(r) => {
                    let regs: Vec<String> = (0..11).map(|a| format!("{:02x}", r.peek(a))).collect();
                    Ok(json!({"attached": true, "size_kb": r.size_kb, "registers": regs.join(" "),
                        "status": format!("${:02X}", r.status), "c64_addr": format!("${:04X}", r.base_c64),
                        "reu_addr": format!("${:06X}", (r.bank as u32) << 16 | r.base_reu as u32),
                        "length": r.length, "irq": r.irq}))
                }
                None => Ok(json!({"attached": false})),
            }
        }
        "georam" => {
            // {"cmd":"georam","size":512} plug in a GeoRAM (KB: 64 ... 4096; the real one is
            // 512); {"detach":true}; {"save":"x.bin"} / {"load":"x.bin"} its RAM; {} state.
            // A GeoRAM and a REU can't both be in: plugging one in takes the other out.
            use vera64_core::georam::{GeoRam, SIZES};
            if let Some(kb) = req["size"].as_u64() {
                s.m.sys.georam = Some(Box::new(GeoRam::new(kb as u32)?));
                s.m.sys.reu = None;
            }
            if req["detach"].as_bool() == Some(true) {
                s.m.sys.georam = None;
            }
            if let Some(path) = req["load"].as_str() {
                let d = std::fs::read(path).map_err(|e| format!("{}: {}", path, e))?;
                let need = SIZES
                    .into_iter()
                    .find(|&k| k as usize * 1024 >= d.len())
                    .ok_or(format!("{}: {} bytes, more than the largest GeoRAM (4 MB)", path, d.len()))?;
                if s.m.sys.georam.as_ref().map_or(true, |g| g.ram.len() < d.len()) {
                    s.m.sys.georam = Some(Box::new(GeoRam::new(need.max(512))?));
                    s.m.sys.reu = None;
                }
                s.m.sys.georam.as_mut().unwrap().ram[..d.len()].copy_from_slice(&d);
            }
            if let Some(path) = req["save"].as_str() {
                let g = s.m.sys.georam.as_ref().ok_or("no GeoRAM")?;
                std::fs::write(path, &g.ram).map_err(|e| format!("{}: {}", path, e))?;
            }
            match s.m.sys.georam.as_ref() {
                Some(g) => Ok(json!({"attached": true, "size_kb": g.size_kb, "page": g.page, "block": g.block,
                    "window": format!("${:06X}", g.offset())})),
                None => Ok(json!({"attached": false})),
            }
        }
        "port" => {
            // {"cmd":"port","port":1,"device":"mouse"} a 1351 mouse, "paddles" or "none" (a
            // joystick works either way); {"port":1,"move":[dx,dy]} moves the mouse (counts,
            // two a pixel for most drivers; dy down); {"port":1,"x":128,"y":40} sets the
            // paddles; {"left":true,"right":false} the buttons; {} what both ports have
            use vera64_core::controlport::Device;
            let p = match u("port") {
                None => None,
                Some(n @ (1 | 2)) => Some(n as usize - 1),
                Some(n) => return Err(format!("control port {}: 1 or 2", n)),
            };
            let sets = ["device", "move", "x", "y", "left", "right"].iter().any(|k| !req[*k].is_null());
            if sets {
                let i = p.ok_or("which \"port\", 1 or 2?")?;
                if let Some(d) = req["device"].as_str() {
                    let d = Device::parse(d).ok_or(format!("device {:?}: mouse, paddles or none", d))?;
                    if s.m.sys.ports.port[i].device != d {
                        s.m.sys.ports.port[i] = vera64_core::controlport::Port { device: d, ..Default::default() };
                    }
                }
                let dev = s.m.sys.ports.port[i].device;
                if let Some(m) = req["move"].as_array() {
                    if dev != Device::Mouse1351 {
                        return Err(format!("no mouse in control port {}", i + 1));
                    }
                    let n = |k: usize| m.get(k).and_then(|v| v.as_f64()).ok_or("move: [dx, dy]");
                    s.m.sys.ports.move_mouse(i, n(0)? as i32, n(1)? as i32);
                }
                for (k, is_x) in [("x", true), ("y", false)] {
                    if req[k].is_null() {
                        continue;
                    }
                    if dev != Device::Paddles {
                        return Err(format!("no paddles in control port {}", i + 1));
                    }
                    let v = u(k).filter(|v| *v < 256).ok_or(format!("{}: 0 to 255", k))? as u8;
                    let pd = &mut s.m.sys.ports.port[i].paddle;
                    if is_x { pd.0 = v } else { pd.1 = v }
                }
                for (k, is_left) in [("left", true), ("right", false)] {
                    if let Some(b) = req[k].as_bool() {
                        if dev == Device::None {
                            return Err(format!("no mouse or paddles in control port {}", i + 1));
                        }
                        let bt = &mut s.m.sys.ports.port[i].buttons;
                        if is_left { bt.0 = b } else { bt.1 = b }
                    }
                }
            }
            let pot = s.m.sys.ports.peek();
            let list: Vec<Value> = s.m.sys.ports.port.iter().enumerate().map(|(i, q)| {
                let mut o = json!({"port": i + 1, "device": q.device.name()});
                match q.device {
                    Device::Mouse1351 => {
                        o["position"] = json!([q.mouse.0, -q.mouse.1]);
                        o["pending"] = json!([q.pending.0, -q.pending.1]);
                    }
                    Device::Paddles => {
                        o["x"] = json!(q.paddle.0);
                        o["y"] = json!(q.paddle.1);
                    }
                    Device::None => return o,
                }
                o["left"] = json!(q.buttons.0);
                o["right"] = json!(q.buttons.1);
                o
            }).collect();
            Ok(json!({"ports": list, "pot": [pot.0, pot.1]}))
        }
        "tape" => {
            // {"cmd":"tape","insert":"game.tap"} (or .t64: its file goes straight into memory);
            // {"eject":true}; {"key":"play|stop|forward|rewind"}; {"seek":byte} move at once;
            // {"autostart":"game.tap"} insert, press PLAY, type LOAD + RUN;
            // {"new":"name"} a blank tape (then key record); {"save":"x.tap"} write the image out; {} state
            use vera64_core::tape::Mode;
            let mut loaded = Value::Null;
            for (k, auto) in [("insert", false), ("autostart", true)] {
                if let Some(path) = req[k].as_str() {
                    let data = std::fs::read(path).map_err(|e| format!("{}: {}", path, e))?;
                    let name = std::path::Path::new(path).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                    if path.to_ascii_lowercase().ends_with(".t64") {
                        let files = vera64_core::tape::parse_t64(&data)?;
                        let f = &files[req["file"].as_u64().unwrap_or(0) as usize % files.len()];
                        let (lo, hi) = load_prg(&mut s.m, &f.data, f.start == 0x0801)?;
                        if auto {
                            s.paste.extend(b"RUN\r".iter().copied());
                        }
                        loaded = json!({"t64": name, "file": f.name, "files": files.len(), "start": format!("${:04X}", lo), "end": format!("${:04X}", hi)});
                    } else {
                        let img = vera64_core::tape::parse_tap(&name, &data)?;
                        s.m.sys.tape_insert(Some(img));
                        if auto {
                            s.m.sys.tape_control(Mode::Play);
                            s.paste.extend(b"LOAD\rRUN\r".iter().copied());
                        }
                    }
                }
            }
            if let Some(n) = req["new"].as_str() {
                s.m.sys.tape_insert(Some(vera64_core::tape::TapImage::blank(n)));
            }
            if req["eject"].as_bool() == Some(true) {
                s.m.sys.tape_insert(None);
            }
            if let Some(k) = req["key"].as_str() {
                let mode = match k {
                    "play" => Mode::Play,
                    "stop" => Mode::Stop,
                    "forward" | "ff" => Mode::Forward,
                    "rewind" | "rew" => Mode::Rewind,
                    "record" | "rec" => Mode::Record,
                    _ => return Err(format!("tape key {:?} (play, stop, forward, rewind, record)", k)),
                };
                s.m.sys.tape_control(mode);
            }
            if let Some(p) = req["seek"].as_u64() {
                s.m.sys.tape.seek(p as usize);
            }
            if let Some(path) = req["save"].as_str() {
                let img = s.m.sys.tape.image.as_ref().ok_or("no tape")?;
                std::fs::write(path, img.to_tap()).map_err(|e| format!("{}: {}", path, e))?;
            }
            let t = &s.m.sys.tape;
            let cps = s.m.sys.sid.clock;
            let mut r = json!({"inserted": t.image.is_some(), "key": t.mode.name(), "motor": t.motor, "sense": t.sense,
                "pulses": t.pulses, "last_pulse_clk": t.last_pulse_clk, "motor_changes": t.motor_events,
                "next_event": t.alarm, "written": t.changed, "counter_s": (t.counter_seconds(cps) * 10.0).round() / 10.0});
            if let Some(i) = t.image.as_ref() {
                r["name"] = json!(i.name);
                r["version"] = json!(i.version);
                r["pos"] = json!(i.pos);
                r["bytes"] = json!(i.data.len());
                r["length_s"] = json!(((i.cycle_counter_total as f64 * 8.0 / cps as f64) * 10.0).round() / 10.0);
            }
            if !loaded.is_null() {
                r["loaded"] = loaded;
            }
            Ok(r)
        }
        "cart" => {
            // {"cmd":"cart","attach":"game.crt"} insert and reset; {"detach":true}; {"save":"x.crt"} (with flash writes); {} state
            if let Some(path) = req["attach"].as_str() {
                let data = std::fs::read(path).map_err(|e| format!("{}: {}", path, e))?;
                let c = vera64_core::cart::Cart::from_crt(&data)?;
                s.m.sys.cart = Some(Box::new(c));
                s.m.hard_reset();
                s.keys.clear();
                s.paste.clear();
            }
            if req["detach"].as_bool() == Some(true) {
                s.m.sys.cart = None;
                if req["reset"].as_bool().unwrap_or(true) {
                    s.m.hard_reset();
                }
            }
            if let Some(path) = req["save"].as_str() {
                let c = s.m.sys.cart.as_ref().ok_or("no cartridge")?;
                std::fs::write(path, c.to_crt()).map_err(|e| format!("{}: {}", path, e))?;
            }
            // {"cmd":"cart","freeze":true[,"delay":cycles]} press the freezer's button: it pulls
            // NMI after `delay` cycles (default 1; VICE picks a random delay up to a frame)
            // and maps its ROM/RAM in 3 cycles later; run on to see the freezer menu
            if req["freeze"].as_bool() == Some(true) {
                let at = s.m.sys.clk + req["delay"].as_u64().unwrap_or(1).max(1);
                s.m.sys.cart.as_mut().ok_or("no cartridge")?.press_freeze(at)?;
            }
            match s.m.sys.cart.as_ref() {
                Some(c) => {
                    let (l, h, mode) = c.state();
                    Ok(json!({"attached": true, "type": c.kind.name(), "type_id": c.kind.id(), "name": c.name, "size_kb": c.size_kb(),
                        "mode": mode, "exrom": c.exrom, "game": c.game, "roml_bank": l, "romh_bank": h, "flash_written": c.dirty(),
                        "vic_ultimax": c.vic_ultimax(), "freezer": c.freezer_state(),
                        "flash": c.flash_state().map(|(lo, hi)| json!({"roml_chip": lo, "romh_chip": hi}))}))
                }
                None => Ok(json!({"attached": false})),
            }
        }
        "snapshot_prg" => {
            // {"cmd":"snapshot_prg","path":"game.prg"}: a PRG that carries on from here on any C64
            let path = req["path"].as_str().ok_or("path")?;
            let info = vera64_core::snapprg::build(&s.m)?;
            std::fs::write(path, &info.prg).map_err(|e| format!("{}: {}", path, e))?;
            Ok(json!({"path": path, "bytes": info.prg.len(), "load": "$0801", "end": format!("${:04X}", 0x0801 + info.prg.len() - 2 - 1),
                "packed_ram": info.packed, "restore_code_left": {"addr": format!("${:04X}", info.code_at), "bytes": info.code_left},
                "warnings": info.warnings}))
        }
        "snapshot_list" => Ok(json!({"names": s.snaps.keys().collect::<Vec<_>>()})),
        "load_prg" => {
            let path = req["path"].as_str().ok_or("path")?;
            let data = std::fs::read(path).map_err(|e| e.to_string())?;
            let basic = req["basic"].as_bool().unwrap_or(true);
            let (st, en) = load_prg(&mut s.m, &data, basic)?;
            Ok(json!({"start":st,"end":en}))
        }
        "profile" => {
            // {"cmd":"profile","on":true} start (clears); {"cmd":"profile","on":false} stop; {} status
            if let Some(on) = req["on"].as_bool() {
                if on {
                    let mut p = s.prof.take().unwrap_or_default();
                    let v = &s.m.sys.vic;
                    p.set_timing(v.lines() as usize, v.cycles_per_line(), v.model.clock() as f64);
                    p.start(s.m.cpu.pc, s.m.cpu.sp, s.m.clk());
                    s.prof = Some(p);
                } else if let Some(p) = s.prof.as_mut() {
                    p.on = false;
                }
            }
            match s.prof.as_ref() {
                Some(p) => Ok(json!({"on": p.on, "cycles": p.total, "instructions": p.instructions, "frames": p.frames.len()})),
                None => Ok(json!({"on": false})),
            }
        }
        "profile_report" => {
            // {"cmd":"profile_report","top":20,"sort":"self"|"incl"|"calls","folded":"out.folded"}
            let r = crate::profile::report(s, u("top").unwrap_or(20) as usize, req["sort"].as_str().unwrap_or("self"))?;
            if let Some(path) = req["folded"].as_str() {
                std::fs::write(path, crate::profile::folded(s)?).map_err(|e| e.to_string())?;
            }
            Ok(r)
        }
        "profile_map" => {
            // {"cmd":"profile_map","path":"frame.png","scale":2}: the last whole frame by routine
            let (png, legend) = crate::profile::frame_map(s, u("scale").unwrap_or(2) as usize)?;
            let path = req["path"].as_str().unwrap_or("/tmp/vera64-frame-map.png");
            std::fs::write(path, png).map_err(|e| e.to_string())?;
            let mut v = legend;
            v["path"] = json!(path);
            Ok(v)
        }
        "debuginfo" => {
            // {"cmd":"debuginfo","path":"game.dbg"}: cc65 (ld65 --dbgfile) or KickAssembler (-debugdump)
            let path = req["path"].as_str().ok_or("path")?;
            let sm = crate::srcmap::load(std::path::Path::new(path))?;
            for (n, a) in &sm.labels {
                s.syms.insert(n.clone(), *a);
                s.rsyms.entry(*a).or_insert_with(|| n.clone());
            }
            let mut bps = Vec::new();
            if req["breakpoints"].as_bool().unwrap_or(true) {
                for &a in &sm.breaks {
                    let id = s.next_id;
                    s.next_id += 1;
                    s.bps.push(Breakpoint { id, pc: a, cond: None, log_only: false, hits: 0, capture: Vec::new() });
                    bps.push(json!({"id":id,"pc":a}));
                }
                s.rebuild_bp_map();
            }
            let missing: Vec<&str> = sm.files.iter().filter(|f| f.path.is_none() && !f.name.starts_with('/')).map(|f| f.name.as_str()).collect();
            let found = sm.files.iter().filter(|f| f.path.is_some()).count();
            let r = json!({"format": sm.format, "files": sm.files.len(), "sources_found": found, "sources_missing": missing.iter().take(20).collect::<Vec<_>>(),
                "lines": sm.line_count(), "c_lines": sm.has_c(), "labels": sm.labels.len(), "segments": sm.segs.iter().map(|g| g.name.clone()).collect::<Vec<_>>(), "breakpoints": bps});
            s.c_entries = HashMap::new();
            for (i, f) in sm.cfuncs.iter().enumerate() {
                s.c_entries.entry(f.entry).or_insert_with(Vec::new).push(i);
            }
            s.c_sp_zp = match req["c_sp"].as_str().and_then(|v| parse_num(v)).or(req["c_sp"].as_i64()) {
                Some(a) => a as u16,
                None => sm.c_sp.unwrap_or(2),
            };
            s.c_decls.clear();
            s.c_types = None;
            s.cframes.clear();
            let mut r = r;
            if !sm.cfuncs.is_empty() {
                r["c_functions"] = json!(sm.cfuncs.len());
                r["c_variables"] = json!(sm.cfuncs.iter().map(|f| f.vars.len()).sum::<usize>());
                r["c_stack_pointer"] = json!(format!("${:02X}", s.c_sp_zp));
                r["note"] = json!("C locals are found from the calls made after this point (VERA64 records each C call as it happens): a function already running shows its statics but not its stack variables");
            }
            s.src = Some(sm);
            Ok(r)
        }
        "locals" => {
            // {"cmd":"locals"} the innermost C function's variables; "frame": 1 = its caller, ...
            let depth = req["frame"].as_u64().unwrap_or(0) as usize;
            s.c_locals(depth)
        }
        "var" => {
            // {"cmd":"var","name":"i"}: a C variable by name: innermost frame first, then callers, then globals
            // "frame": N looks only in that call (0 = innermost, 1 = its caller, ...); "k@1" is the same
            // a C path works too: "p->hp", "party[2].name", "*ptr", "cfg.flags.sound" (bit-fields included)
            let name = req["name"].as_str().ok_or("name")?;
            let (name, frame) = match name.split_once('@') {
                Some((n, f)) => (n, f.parse::<usize>().ok()),
                None => (name, req["frame"].as_u64().map(|f| f as usize)),
            };
            // a path: "p->hp", "party[2].name", "*ptr", "cfg.flags.sound"
            s.c_path(name, frame)
        }
        "backtrace" | "bt" => s.c_backtrace(),
        "where" => {
            let a = match req.get("addr") { Some(v) if !v.is_null() => val_addr(v, &s.syms)?, _ => s.m.cpu.pc };
            s.where_json(a)
        }
        "source" => {
            // {"cmd":"source"} the lines around the PC; {"cmd":"source","file":"game.c","line":120,"n":20}
            let n = u("n").unwrap_or(10).min(500) as u32;
            let pc = s.m.cpu.pc;
            let peek_m = s.m.clone();
            let bp_pcs: Vec<u16> = s.bps.iter().map(|b| b.pc).collect();
            let src = s.src.as_mut().ok_or("no debug info loaded (debuginfo path:FILE.dbg)")?;
            let peek = |a: u16| peek_m.sys.peek(a);
            let here = src.lookup(pc, &peek).best();
            let (file, center) = match req["file"].as_str() {
                Some(f) => {
                    let fs = src.find_files(f);
                    let fi = *fs.first().ok_or(format!("no source file '{}'", f))?;
                    (fi, u("line").unwrap_or(1) as u32)
                }
                None => {
                    let l = here.ok_or("the PC is not in any source line")?;
                    (l.file, l.line)
                }
            };
            if !src.source_available(file) {
                return Err(format!("source {} not found on disk", src.files[file].name));
            }
            let addrs = src.file_line_addrs(file, &peek);
            let first = center.saturating_sub(n / 2).max(1);
            let mut out = Vec::new();
            for ln in first..first + n {
                let Some(t) = src.source_line(file, ln) else { break };
                let a = addrs.get(&ln).copied();
                out.push(json!({"line": ln, "text": t, "addr": a,
                    "current": here.is_some_and(|h| h.file == file && h.line == ln),
                    "breakpoint": a.is_some_and(|a| bp_pcs.contains(&a))}));
            }
            Ok(json!({"file": src.files[file].name, "lines": out}))
        }
        "step_line" | "finish" => {
            // {"cmd":"step_line"} into calls; {"cmd":"step_line","over":true}; {"cmd":"finish"}; "level":"c"|"asm"
            let mode = if cmd == "finish" { "finish" } else if req["over"].as_bool().unwrap_or(false) { "over" } else { "in" };
            let level = match req["level"].as_str() {
                Some("c") => Some(crate::srcmap::Level::C),
                Some("asm") => Some(crate::srcmap::Level::Asm),
                Some(o) => return Err(format!("level must be c or asm, not {}", o)),
                None => None,
            };
            s.step_source(mode, level, u("max").unwrap_or(5_000_000))
        }
        "symbols" => {
            let path = req["path"].as_str().ok_or("path")?;
            let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            // added to what is loaded (debug info labels, other label files)
            let new = load_symbols(&text);
            let n = new.len();
            for (k, v) in new {
                s.rsyms.insert(v, k.clone());
                s.syms.insert(k, v);
            }
            Ok(json!({"count":n,"total":s.syms.len()}))
        }
        "trace" => {
            if let Some(on) = req["on"].as_bool() {
                s.trace_on = on;
                s.trace_max = u("max").unwrap_or(10000) as usize;
                if on {
                    s.trace.clear();
                }
                return Ok(json!({"on":on}));
            }
            let n = u("n").unwrap_or(100) as usize;
            let skip = s.trace.len().saturating_sub(n);
            Ok(json!({"entries": s.trace.iter().skip(skip).cloned().collect::<Vec<_>>()}))
        }
        "drive" => {
            // {"cmd":"drive"} state; {"cmd":"drive","enable":true}; {"cmd":"drive","attach":"x.d64"}
            // {"cmd":"drive","type":"1581"}: which drive device 8 is (a new one is switched on, without a disk)
            let kind = match &req["type"] {
                Value::Null => None,
                v => {
                    let t = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
                    Some(DriveKind::parse(&t).ok_or(format!("drive type {} (1541, 1581)", t))?)
                }
            };
            let cur = s.m.sys.drive.as_ref().map(|d| d.kind());
            if kind.is_some() && kind != cur || req["enable"].as_bool() == Some(true) && cur.is_none() {
                let rom = s.drive_rom(kind.unwrap_or(s.drive_kind))?;
                s.m.enable_drive(&rom)?;
            }
            if let Some(path) = req["attach"].as_str() {
                // a .d81 makes device 8 a 1581, a .d64/.g64 a 1541
                let data = std::fs::read(path).map_err(|e| format!("{}: {}", path, e))?;
                let need = DriveKind::for_image(&data)?;
                let rom = if s.m.sys.drive.as_ref().is_none_or(|d| d.kind() != need) { s.drive_rom(need)? } else { Vec::new() };
                s.m.insert_disk(&data, |_| Ok(rom))?;
            }
            if let Some(path) = req["save"].as_str() {
                let d = s.m.sys.drive.as_mut().ok_or("no drive")?;
                let b = d.image_bytes().ok_or("no disk attached")?;
                std::fs::write(path, b).map_err(|e| e.to_string())?;
                if let Some(i) = d.hw.image.as_mut() { i.dirty = false; }
            }
            if req["detach"].as_bool() == Some(true) {
                if let Some(d) = s.m.sys.drive.as_mut() { d.detach(); }
            }
            // a power cycle and "enable" bring the same kind of drive back
            if let Some(d) = s.m.sys.drive.as_ref() { s.drive_kind = d.kind(); }
            let iec = &s.m.sys.iec;
            let iecv = json!({"cpu_bus":iec.cpu_bus,"cpu_port":iec.cpu_port,"drv_port":iec.drv_port,"drv_bus":iec.drv_bus8,
                "atn": iec.cpu_bus & 0x10 == 0, "clk_line": iec.cpu_port & 0x40 != 0, "data_line": iec.cpu_port & 0x80 != 0});
            let Some(d) = s.m.sys.drive.as_ref() else { return Ok(json!({"enabled":false,"iec":iecv})) };
            let c = &d.cpu;
            let (t, half) = d.current_track();
            if let Some(h) = d.hw.c1581.as_ref() {
                let f = &h.wd.fdd;
                return Ok(json!({"enabled":true,"type":"1581","pc":c.pc,"a":c.a,"x":c.x,"y":c.y,"sp":c.sp,"p":c.p,"flags":flags(c.p),
                    "clk":d.hw.clk,"track":t,"side":f.head ^ 1,"motor":f.motor,"led":d.hw.led,"disk":d.hw.image_loaded,"disk_change":f.disk_change,
                    "image":d.hw.image.as_ref().map(|_| "d81"),"image_dirty":d.hw.image.as_ref().map(|i| i.dirty || d.hw.dirty),
                    "cia":{"regs":hex(&h.cia.regs),"ta":h.cia.ta.cnt,"tb":h.cia.tb.cnt,"icr_mask":h.cia.icr_mask(),"icr_flags":h.cia.icr_flags(),"irq":h.cia.irq_out},
                    "wd1772":{"status":h.wd.status,"command":format!("{:?}", h.wd.command),"track":h.wd.track,"sector":h.wd.sector,"data":h.wd.data},
                    "iec":iecv}));
            }
            Ok(json!({"enabled":true,"type":"1541","pc":c.pc,"a":c.a,"x":c.x,"y":c.y,"sp":c.sp,"p":c.p,"flags":flags(c.p),
                "clk":d.hw.clk,"track":t,"half_track":half,"head_offset":d.hw.head_offset,"motor":d.hw.motor,"led":d.hw.led,
                "disk":d.hw.image_loaded,
                "image":d.hw.image.as_ref().map(|i| match i.kind { vera64_core::drive::ImageKind::G64 => "g64", _ => "d64" }),
                "image_dirty":d.hw.image.as_ref().map(|i| i.dirty || d.hw.dirty),"gcr_exact_path":d.hw.complicated,"byte_ready_edge":d.hw.byte_ready_edge,"gcr_read":d.hw.gcr_read,
                "via1":{"regs":hex(&d.hw.via1.regs),"ifr":d.hw.via1.ifr,"ier":d.hw.via1.ier,"irq":d.hw.via1.irq},
                "via2":{"regs":hex(&d.hw.via2.regs),"ifr":d.hw.via2.ifr,"ier":d.hw.via2.ier,"irq":d.hw.via2.irq},
                "iec":iecv}))
        }
        "drive_break_add" => {
            let pc = val_addr(&req["pc"], &s.syms)?;
            let d = s.m.sys.drive.as_mut().ok_or("no drive")?;
            if !d.breaks.contains(&pc) {
                d.breaks.push(pc);
            }
            s.m.sys.drive_lockstep = true;
            Ok(json!({"breaks":d.breaks}))
        }
        "drive_break_del" => {
            let d = s.m.sys.drive.as_mut().ok_or("no drive")?;
            match req.get("pc") {
                Some(v) if !v.is_null() => { let pc = val_addr(v, &s.syms)?; d.breaks.retain(|&b| b != pc) }
                _ => d.breaks.clear(),
            }
            s.m.sys.drive_lockstep = !d.breaks.is_empty();
            Ok(json!({"breaks":d.breaks}))
        }
        "drive_break_list" => {
            let d = s.m.sys.drive.as_ref().ok_or("no drive")?;
            Ok(json!({"breaks":d.breaks}))
        }
        "drive_log" => {
            // {"cmd":"drive_log","on":true} / {"on":false} / {"n":50} / {"clear":true}
            let d = s.m.sys.drive.as_mut().ok_or("no drive")?;
            match req["on"].as_bool() {
                Some(true) => { if d.hw.log.is_none() { d.hw.log = Some(Default::default()) } }
                Some(false) => d.hw.log = None,
                None => {}
            }
            if req["clear"].as_bool() == Some(true) {
                if let Some(l) = d.hw.log.as_mut() { l.clear() }
            }
            let n = u("n").unwrap_or(100) as usize;
            let entries: Vec<Value> = d.hw.log.as_ref().map(|l| {
                let skip = l.len().saturating_sub(n);
                l.iter().skip(skip).map(|(c, w)| json!({"clk":c,"event":w})).collect()
            }).unwrap_or_default();
            Ok(json!({"on":d.hw.log.is_some(),"entries":entries}))
        }
        "sid" => {
            // chip state without side effects. {"second":"$D420"} plugs in a second SID
            // (stereo: $D420-$D7E0 or $DE00-$DFE0; "model" 6581 or 8580, else the first
            // one's), {"second":"off"} takes it out; {"n":2} shows the second
            if !req["second"].is_null() {
                if req["second"].as_str() == Some("off") || req["second"].as_bool() == Some(false) {
                    s.m.sys.set_sid2(None)?;
                } else {
                    let at = val_addr(&req["second"], &s.syms)?;
                    let model = match req["model"].as_str() {
                        Some("6581") => vera64_core::sid::ChipModel::Mos6581,
                        Some("8580") => vera64_core::sid::ChipModel::Mos8580,
                        None => s.m.sys.sid.model(),
                        Some(x) => return Err(format!("SID model {:?}: 6581 or 8580", x)),
                    };
                    s.m.sys.set_sid2(Some((at, model)))?;
                }
            }
            let second = match s.m.sys.sid2.as_ref() {
                Some(_) => json!(format!("${:04X}", s.m.sys.sid2_addr)),
                None => Value::Null,
            };
            let n = u("n").unwrap_or(1);
            let a = match n {
                1 => &s.m.sys.sid,
                2 => s.m.sys.sid2.as_deref().ok_or("no second SID")?,
                _ => return Err("n: 1 or 2".into()),
            };
            let sid = &a.sid;
            let voices: Vec<Value> = (0..3).map(|i| {
                let v = &sid.voice[i];
                json!({"freq":v.wave.freq,"pw":v.wave.pw,"waveform":v.wave.waveform,"test":v.wave.test!=0,
                    "ring_mod":v.wave.ring_mod!=0,"sync":v.wave.sync!=0,"gate":v.envelope.gate!=0,
                    "attack":v.envelope.attack,"decay":v.envelope.decay,"sustain":v.envelope.sustain,"release":v.envelope.release,
                    "env":v.envelope.envelope_counter,"env_state":format!("{:?}", v.envelope.state),
                    "accumulator":v.wave.accumulator,"noise":v.wave.shift_register})
            }).collect();
            let f = &sid.filter;
            Ok(json!({"n": n, "second": second, "model": match sid.model { vera64_core::sid::ChipModel::Mos6581 => "6581", _ => "8580" },
                "enabled":a.enabled,"regs":hex(&a.regs),"voices":voices,
                "filter":{"cutoff":f.fc,"resonance":f.res,"route":f.filt,"mode":f.mode>>4,"volume":f.vol},
                "osc3":sid.peek_osc3(),"env3":sid.peek_env3(),"bus":sid.bus_value,"output":sid.output()}))
        }
        "audio" => {
            // {"cmd":"audio","record":true} start collecting 48 kHz samples
            // {"cmd":"audio","save":"out.wav"} write what was collected (and stop);
            //   optional "rate" (1000..48000 Hz, default 48000) and "bits" (8 or 16, default 16)
            //   sample the capture down, averaged, before writing
            // {"cmd":"audio","record":false} stop and discard
            // {"cmd":"audio","input":"in.wav"} stream a WAV into the SID's EXT IN pin
            //   (channels mixed to mono, resampled to 48 kHz as it is read from disk);
            //   "loop" (default true), "level" (0..2, default 1). $D417 bit 3 (FILTEX) puts
            //   the feed in the filter sum, the $D418 mix bit passes it straight out; the
            //   $D418 volume and the filter modes apply inside the chip.
            // {"cmd":"audio","queue":"b.wav"} (or a list) queues files to follow; looping
            //   repeats the whole playlist; {"cmd":"audio","loop":false} / {"level":0.5};
            // {"cmd":"audio","input_off":true} detaches the feed (the pin is exactly zero).
            let clk = s.m.sys.clk;
            if let Some(r) = req["record"].as_bool() {
                s.m.sys.sound_collect(r);
            }
            if let Some(path) = req["input"].as_str() {
                let lp = req["loop"].as_bool().unwrap_or(true);
                s.m.sys.sid.run(clk);
                s.m.sys.sid.attach_input(&[path.to_string()], lp, 1.0)?;
            }
            if let Some(lp) = req["loop"].as_bool() {
                s.m.sys.sid.set_input_loop(lp);
            }
            match req.get("level") {
                None | Some(Value::Null) => {}
                Some(v) => {
                    let lv = v.as_f64().ok_or("level must be a number 0..2 (1 = unity)")?;
                    s.m.sys.sid.set_input_level(lv)?;
                }
            }
            match req.get("queue") {
                None | Some(Value::Null) => {}
                Some(Value::String(p)) => s.m.sys.sid.queue_input(p)?,
                Some(Value::Array(a)) => {
                    for v in a {
                        let p = v.as_str().ok_or("queue must be a path or a list of paths")?;
                        s.m.sys.sid.queue_input(p)?;
                    }
                }
                Some(_) => return Err("queue must be a path or a list of paths".into()),
            }
            if req["input_off"].as_bool() == Some(true) {
                s.m.sys.sid.detach_input();
            }
            if let Some(path) = req["save"].as_str() {
                // save a WAV; `rate` (1000..48000 Hz) and `bits` (8 or 16) sample it down for a longer,
                // smaller capture: the 48 kHz samples are averaged down to `rate` and written 8- or 16-bit
                let bits = req["bits"].as_u64().unwrap_or(16);
                let rate = req["rate"].as_u64().unwrap_or(48000);
                if bits != 8 && bits != 16 {
                    return Err("bits must be 8 or 16".into());
                }
                if !(1000..=48000).contains(&rate) {
                    return Err("rate must be 1000..48000 Hz".into());
                }
                let rate = rate as u32;
                // two SIDs: a stereo file (left $D400, right the second); "mono":true mixes them
                let mut out = s.m.sys.take_sound();
                if req["mono"].as_bool() == Some(true) {
                    out = vera64_core::audio::Sound { left: out.mono(), right: None };
                }
                if rate != vera64_core::audio::SAMPLE_RATE {
                    out = out.resampled(vera64_core::audio::SAMPLE_RATE, rate);
                }
                let bytes = out.wav(rate, bits as u16);
                std::fs::write(path, &bytes).map_err(|e| e.to_string())?;
                s.m.sys.sound_collect(false);
                return Ok(json!({"saved":path,"samples":out.left.len(),"seconds":out.left.len() as f64 / rate as f64,
                    "rate":rate,"bits":bits,"channels":out.channels(),"bytes":bytes.len()}));
            }
            let sid = &s.m.sys.sid;
            Ok(json!({"recording":sid.collect,"buffered":sid.samples.len(),"rate":48000,
                "input":sid.input_status()}))
        }
        "drive_mem" => {
            let d = s.m.sys.drive.as_ref().ok_or("no drive")?;
            let a = val_addr(&req["addr"], &s.syms)?;
            let len = u("len").unwrap_or(16).min(0x10000) as usize;
            let bytes: Vec<u8> = (0..len).map(|i| d.peek(a.wrapping_add(i as u16))).collect();
            Ok(json!({"addr":a,"hex":hex(&bytes)}))
        }
        "drive_disasm" => {
            let d = s.m.sys.drive.as_ref().ok_or("no drive")?;
            let mut a = match req.get("addr") { Some(v) if !v.is_null() => val_addr(v, &s.syms)?, _ => d.cpu.pc };
            let n = u("n").unwrap_or(10);
            let mut lines = Vec::new();
            for _ in 0..n {
                let (b, t) = disasm(|x| d.peek(x), a);
                let len = vera64_core::cpu::OPLEN[d.peek(a) as usize] as u16;
                lines.push(json!({"addr":a,"bytes":b,"text":t}));
                a = a.wrapping_add(len);
            }
            Ok(json!({"lines":lines}))
        }
        "sprites" => {
            let v = &s.m.sys.vic;
            let r = &v.regs;
            let list: Vec<Value> = (0..8).map(|i| {
                let b = 1u8 << i;
                json!({"n":i,"x":v.sprites[i].x,"y":r[2*i+1],"enabled":r[0x15]&b!=0,"dma":v.sprite_dma&b!=0,
                    "pointer":v.sprites[i].pointer,"color":r[0x27+i]&15,"multicolor":r[0x1c]&b!=0,
                    "expand_x":r[0x1d]&b!=0,"expand_y":r[0x17]&b!=0,"behind_bg":r[0x1b]&b!=0})
            }).collect();
            Ok(json!({"sprites":list,"mc0":r[0x25]&15,"mc1":r[0x26]&15,
                "sprite_sprite":v.sprite_sprite_coll,"sprite_bg":v.sprite_bg_coll}))
        }
        "vic" => {
            let v = &s.m.sys.vic;
            Ok(json!({"model":format!("{:?}",v.model),"machine":s.m.model().name(),"standard":if v.model.ntsc() {"NTSC"} else if v.model == vera64_core::vic::VicModel::Mos6572 {"PAL-N"} else {"PAL"},
                "cycles_per_line":v.cycles_per_line(),"lines":v.lines(),"clock_hz":v.model.clock(),"fps":(v.model.fps()*1000.0).round()/1000.0,"screen":[vera64_core::vic::SCREEN_W, v.screen_h()],
                "cia_model":format!("{:?}",s.m.sys.cia1.model),"regs":hex(&v.regs),"raster":v.raster_line,"cycle":v.pal_cycle(),"badline":v.bad_line,
                "ba_low":v.ba_low,"irq_status":v.irq_status,"raster_irq_line":v.raster_irq_line,"sprite_dma":v.sprite_dma,
                "frame":v.frame_count}))
        }
        "cia" => {
            let c = if u("n") == Some(2) { &s.m.sys.cia2 } else { &s.m.sys.cia1 };
            Ok(json!({"regs":hex(&c.regs),"ta":c.ta.cnt,"ta_latch":c.ta.latch,"tb":c.tb.cnt,"tb_latch":c.tb.latch,
                "icr_mask":c.icr_mask(),"icr_flags":c.icr_flags(),"irq":c.irq_out}))
        }
        _ => Err(format!("unknown command {}", cmd)),
    }
}

impl Session {
    /// The ROM for `chip` (basic, kernal, chargen, dos1541): the file picked
    /// for it, else the ROM folder's own. Returns the bytes and where they came from.
    pub fn rom(&self, chip: &str) -> Result<(Vec<u8>, String), String> {
        if let Some(p) = self.rom_files.get(chip) {
            if let (true, Some(d)) = (p == openroms::PATH, openroms::image(chip)) {
                return Ok((d.to_vec(), openroms::label(chip).into()));
            }
            let d = std::fs::read(p).map_err(|e| format!("{}: {}", p, e))?;
            if d.len() != C64::rom_size(chip) {
                return Err(format!("{}: {} bytes, a {} ROM has {}", p, d.len(), chip, C64::rom_size(chip)));
            }
            return Ok((d, p.clone()));
        }
        let (open, dir) = openroms::source(&self.roms);
        let built_in = if chip == "dos1541" { !openroms::dos_from_folder(&self.roms) || C64::rom_candidates(dir, chip).is_empty() } else { open };
        if let (true, Some(d)) = (built_in, openroms::image(chip)) {
            return Ok((d.to_vec(), openroms::label(chip).into()));
        }
        if let Some(k) = [DriveKind::C1541, DriveKind::C1581].into_iter().find(|k| k.rom_chip() == chip) {
            C64::dos_rom(&self.roms, k)?; // says what is missing, and where to put it
        }
        let p = C64::rom_candidates(dir, chip).into_iter().next().ok_or(format!("no {} ROM in {}", chip, dir))?;
        let d = std::fs::read(&p).map_err(|e| format!("{}: {}", p.display(), e))?;
        Ok((d, p.to_string_lossy().to_string()))
    }

    /// BASIC and KERNAL work only as a pair. If the chosen two are from different
    /// sets, bring the other one into line with the one just picked (`basic`: that
    /// was the BASIC), and say so.
    fn pair_roms(&mut self, basic: bool) -> Result<Option<String>, String> {
        let (b, k) = (self.rom("basic")?.0, self.rom("kernal")?.0);
        if !openroms::mixed(&b, &k) {
            return Ok(None);
        }
        let (lead, img, other, name) = if basic { ("basic", &b, "kernal", "KERNAL") } else { ("kernal", &k, "basic", "BASIC") };
        let open = openroms::is_open(lead, img);
        let own = std::iter::once(openroms::PATH.to_string()).filter(|_| open);
        let files = C64::rom_candidates(&self.roms, other).into_iter().map(|p| p.to_string_lossy().to_string());
        for p in own.chain(files) {
            self.rom_files.insert(other.into(), p.clone());
            if self.rom(other).is_ok_and(|(d, _)| openroms::is_open(other, &d) == open) {
                let f = if p == openroms::PATH { openroms::LABEL.to_string() } else { p };
                return Ok(Some(format!("{} changed with it, to {}: the two work only as a pair", name, f)));
            }
        }
        Err(format!("that needs {} {} too: BASIC and KERNAL work only as a pair", if open { "an Open ROMs" } else { "a Commodore" }, name))
    }

    /// Before a snapshot file is loaded: if it was taken with other ROMs that are
    /// at hand (built in, or in the ROM folder), switch to them.
    fn roms_for_snapshot(&mut self, data: &[u8]) -> Option<String> {
        use vera64_core::snap::{adler, file_sums};
        let sums = file_sums(data)?;
        let mut said = Vec::new();
        for (i, chip) in ["basic", "kernal", "chargen"].into_iter().enumerate() {
            let now: &[u8] = match i {
                0 => &self.m.sys.basic[..],
                1 => &self.m.sys.kernal[..],
                _ => &self.m.sys.chargen[..],
            };
            if adler(now) == sums[i] {
                continue;
            }
            let own = std::iter::once(openroms::PATH.to_string());
            let files = C64::rom_candidates(&self.roms, chip).into_iter().map(|p| p.to_string_lossy().to_string());
            for p in own.chain(files) {
                let d = if p == openroms::PATH { openroms::image(chip).map(|d| d.to_vec()) } else { std::fs::read(&p).ok() };
                let Some(d) = d.filter(|d| adler(d) == sums[i]) else { continue };
                match i {
                    0 => self.m.sys.basic.copy_from_slice(&d),
                    1 => self.m.sys.kernal.copy_from_slice(&d),
                    _ => self.m.sys.chargen.copy_from_slice(&d),
                }
                said.push(if p == openroms::PATH { format!("{} {}", chip, openroms::LABEL) } else { p.clone() });
                self.rom_files.insert(chip.into(), p);
                break;
            }
        }
        (!said.is_empty()).then(|| format!("switched to the ROMs the snapshot was taken with: {}", said.join(", ")))
    }

    /// A fresh machine with the chosen ROMs.
    pub fn new_machine(&self) -> Result<C64, String> {
        let (b, _) = self.rom("basic")?;
        let (k, _) = self.rom("kernal")?;
        let (c, _) = self.rom("chargen")?;
        C64::new(&b, &k, &c).map_err(|e| format!("{:?}", e))
    }

    pub fn drive_rom(&self, kind: DriveKind) -> Result<Vec<u8>, String> {
        self.rom(kind.rom_chip()).map(|(d, _)| d)
    }

    pub fn new(roms: &str) -> Result<Session, String> {
        let m = C64::from_dir(roms).map_err(|e| e.to_string())?;
        Ok(Session {
            m,
            roms: roms.to_string(),
            rom_files: HashMap::new(),
            drive_kind: DriveKind::C1541,
            bps: Vec::new(),
            bp_map: Box::new([false; 0x10000]),
            next_id: 1,
            log: VecDeque::new(),
            keys: VecDeque::new(),
            held: Vec::new(),
            snaps: HashMap::new(),
            syms: HashMap::new(),
            rsyms: HashMap::new(),
            trace_on: false,
            trace_max: 10000,
            trace: VecDeque::new(),
            paste: VecDeque::new(),
            src: None,
            prof: None,
            cframes: Vec::new(),
            c_entries: HashMap::new(),
            c_sp_zp: 2,
            c_decls: HashMap::new(),
            c_types: None,
        })
    }
}

pub fn serve(roms: &str, port: u16) {
    serve_with(roms, port, |_| {});
}

/// Listen on ADDR, or say what is wrong and how to pick another port, and exit.
pub fn listen(addr: &str, option: &str) -> TcpListener {
    TcpListener::bind(addr).unwrap_or_else(|e| {
        if e.kind() == std::io::ErrorKind::AddrInUse {
            eprintln!("vera64: {} is already in use by another program (or another VERA64); choose another port with {}", addr, option);
        } else {
            eprintln!("vera64: can't listen on {}: {}", addr, e);
        }
        std::process::exit(2)
    })
}

/// `serve` with a setup hook for the machine (the CLI's `--model`, `--d64`, `--audio-in`, ...).
pub fn serve_with(roms: &str, port: u16, setup: impl FnOnce(&mut Session)) {
    let mut s = match Session::new(roms) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("vera64: {}", e);
            std::process::exit(2);
        }
    };
    setup(&mut s);
    let l = listen(&format!("127.0.0.1:{}", port), "--port N");
    eprintln!("vera64 debug server on 127.0.0.1:{}", port);
    for conn in l.incoming() {
        let Ok(conn) = conn else { continue };
        let mut w = conn.try_clone().unwrap();
        let r = BufReader::new(conn);
        for line in r.lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            let resp = match serde_json::from_str::<Value>(&line) {
                Ok(req) => {
                    if req["cmd"].as_str() == Some("quit") {
                        let _ = writeln!(w, "{}", json!({"ok":true,"bye":true}));
                        return;
                    }
                    match handle(&mut s, &req) {
                        Ok(mut v) => {
                            if let Value::Object(ref mut o) = v {
                                o.insert("ok".into(), json!(true));
                            }
                            v
                        }
                        Err(e) => json!({"ok":false,"error":e}),
                    }
                }
                Err(e) => json!({"ok":false,"error":format!("bad json: {}", e)}),
            };
            if writeln!(w, "{}", resp).is_err() {
                break;
            }
        }
    }
}
