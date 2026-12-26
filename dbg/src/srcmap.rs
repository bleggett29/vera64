//! Source-level debug info: which source line an address belongs to, and
//! which addresses a source line compiled to.
//!
//! Reads cc65's `ld65 --dbgfile` output (C and assembler lines, segments,
//! functions, labels; overlays told apart by comparing RAM with the segment's
//! bytes in the output file) and KickAssembler's `-debugdump` `.dbg` XML
//! (assembler lines, labels, `.break` breakpoints).
//
// Copyright (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team.
// Licensed under the GNU General Public License v3 or later.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    /// a C (or other high-level) source line
    C,
    /// an assembler source line
    Asm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Loc {
    pub file: usize,
    pub line: u32,
    pub level: Level,
}

#[derive(Clone, Debug)]
struct Range {
    start: u16,
    /// inclusive
    end: u16,
    loc: Loc,
    seg: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Segment {
    pub name: String,
    pub start: u16,
    pub size: u32,
    /// the segment's bytes from the output file, to tell overlays apart
    image: Option<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub struct SrcFile {
    pub name: String,
    /// where the source was found on disk, if it was
    pub path: Option<PathBuf>,
    lines: Option<Vec<String>>,
}

#[derive(Clone, Debug)]
struct Scope {
    name: String,
    ranges: Vec<(u16, u16, Option<usize>)>,
    size: u32,
}

#[derive(Clone, Debug, Default)]
pub struct SourceMap {
    pub format: &'static str,
    pub files: Vec<SrcFile>,
    ranges: Vec<Range>,
    /// address → indexes into `ranges`
    by_addr: HashMap<u16, Vec<u32>>,
    pub segs: Vec<Segment>,
    scopes: Vec<Scope>,
    pub labels: Vec<(String, u16)>,
    /// KickAssembler `.break` lines
    pub breaks: Vec<u16>,
    /// C functions with their parameters and locals (cc65 `csym` lines)
    pub cfuncs: Vec<crate::cvars::CFunc>,
    /// the C stack pointer's zero-page address, if the debug info names it
    pub c_sp: Option<u16>,
}

/// What the map knows about one address.
#[derive(Clone, Debug, Default)]
pub struct Where {
    pub c: Option<Loc>,
    pub asm: Option<Loc>,
    /// the address is the first byte of the C (or, without one, the asm) line's code
    pub line_start: bool,
    pub function: Option<String>,
    /// the segment the address was found in (an overlay's name tells which one is loaded)
    pub segment: Option<String>,
}

impl Where {
    pub fn best(&self) -> Option<Loc> {
        self.c.or(self.asm)
    }
}

// ---------------------------------------------------------------- cc65

fn kv(rest: &str) -> HashMap<&str, &str> {
    let mut m = HashMap::new();
    // values may be quoted and contain commas
    let b = rest.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let ks = i;
        while i < b.len() && b[i] != b'=' {
            i += 1;
        }
        let k = &rest[ks..i];
        i += 1;
        let vs = i;
        if i < b.len() && b[i] == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += 1;
            }
            m.insert(k, &rest[vs + 1..i.min(b.len())]);
            i += 1;
        } else {
            while i < b.len() && b[i] != b',' {
                i += 1;
            }
            m.insert(k, &rest[vs..i]);
        }
        i += 1;
    }
    m
}

fn num(s: &str) -> Option<u64> {
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix('$')) {
        u64::from_str_radix(h, 16).ok()
    } else {
        s.parse().ok()
    }
}

fn ids(s: &str) -> Vec<usize> {
    s.split('+').filter_map(|x| x.parse().ok()).collect()
}

/// Find a file the debug info names: as written (relative to the current
/// folder and to the debug file's folder and its parents), then by base name.
fn find(name: &str, base: &Path) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() {
        return p.exists().then(|| p.to_path_buf());
    }
    let mut dir = Some(base);
    while let Some(d) = dir {
        let q = d.join(p);
        if q.exists() {
            return Some(q);
        }
        dir = d.parent();
    }
    if p.exists() {
        return Some(p.to_path_buf());
    }
    let b = base.join(p.file_name()?);
    b.exists().then_some(b)
}

pub fn parse_cc65(text: &str, base: &Path) -> Result<SourceMap, String> {
    let mut files: Vec<(usize, String)> = Vec::new();
    let mut segs: HashMap<usize, (String, u16, u32, Option<String>, u64)> = HashMap::new();
    let mut spans: HashMap<usize, (usize, u32, u32)> = HashMap::new();
    let mut lines: Vec<(usize, u32, u8, Vec<usize>)> = Vec::new();
    let mut scopes_raw: Vec<(String, u32, Vec<usize>)> = Vec::new();
    let mut syms: Vec<(String, u16)> = Vec::new();
    let mut sym_val: HashMap<usize, u16> = HashMap::new();
    let mut sym_seg: HashMap<usize, usize> = HashMap::new();
    let mut scope_labels: HashMap<usize, Vec<(String, u16, Option<usize>)>> = HashMap::new();
    // scope id -> (name, sym id of its label)
    let mut scope_sym: HashMap<usize, (String, Option<usize>)> = HashMap::new();
    // name, scope id, storage class, offset, sym id
    let mut csyms: Vec<(String, usize, String, i32, Option<usize>)> = Vec::new();
    let mut c_sp = None;
    let mut saw_version = false;
    for l in text.lines() {
        let (kind, rest) = match l.split_once('\t') {
            Some(x) => x,
            None => continue,
        };
        let m = kv(rest);
        let id = || m.get("id").and_then(|v| v.parse::<usize>().ok());
        match kind {
            "version" => saw_version = true,
            "file" => {
                if let (Some(i), Some(n)) = (id(), m.get("name")) {
                    files.push((i, n.to_string()));
                }
            }
            "seg" => {
                if let Some(i) = id() {
                    let start = m.get("start").and_then(|v| num(v)).unwrap_or(0) as u16;
                    let size = m.get("size").and_then(|v| num(v)).unwrap_or(0) as u32;
                    let oname = m.get("oname").map(|s| s.to_string());
                    let ooffs = m.get("ooffs").and_then(|v| num(v)).unwrap_or(0);
                    segs.insert(i, (m.get("name").unwrap_or(&"").to_string(), start, size, oname, ooffs));
                }
            }
            "span" => {
                if let (Some(i), Some(seg), Some(st), Some(sz)) = (id(), m.get("seg").and_then(|v| v.parse().ok()), m.get("start").and_then(|v| num(v)), m.get("size").and_then(|v| num(v))) {
                    spans.insert(i, (seg, st as u32, sz as u32));
                }
            }
            "line" => {
                let ty = m.get("type").and_then(|v| v.parse().ok()).unwrap_or(0u8);
                if let (Some(f), Some(n), Some(sp)) = (m.get("file").and_then(|v| v.parse().ok()), m.get("line").and_then(|v| v.parse().ok()), m.get("span")) {
                    lines.push((f, n, ty, ids(sp)));
                }
            }
            "csym" => {
                if let (Some(n), Some(sc)) = (m.get("name"), m.get("scope").and_then(|v| v.parse().ok())) {
                    let offs = m.get("offs").and_then(|v| v.parse().ok()).unwrap_or(0);
                    let sym = m.get("sym").and_then(|v| v.parse().ok());
                    csyms.push((n.to_string(), sc, m.get("sc").unwrap_or(&"").to_string(), offs, sym));
                }
            }
            "scope" => {
                if let Some(i) = id() {
                    scope_sym.insert(i, (m.get("name").unwrap_or(&"").to_string(), m.get("sym").and_then(|v| v.parse().ok())));
                }
                if m.get("type") == Some(&"scope") {
                    if let (Some(n), Some(sp)) = (m.get("name"), m.get("span")) {
                        let size = m.get("size").and_then(|v| num(v)).unwrap_or(0) as u32;
                        scopes_raw.push((n.to_string(), size, ids(sp)));
                    }
                }
            }
            "sym" => {
                if m.get("type") == Some(&"lab") || m.get("type") == Some(&"equ") {
                    if let (Some(n), Some(v)) = (m.get("name"), m.get("val").and_then(|v| num(v))) {
                        if v <= 0xffff {
                            syms.push((n.to_string(), v as u16));
                            let seg = m.get("seg").and_then(|v| v.parse::<usize>().ok());
                            if let Some(i) = id() {
                                sym_val.insert(i, v as u16);
                                if let Some(sg) = seg {
                                    sym_seg.insert(i, sg);
                                }
                            }
                            if m.get("type") == Some(&"lab") {
                                if let Some(sc) = m.get("scope").and_then(|v| v.parse::<usize>().ok()) {
                                    scope_labels.entry(sc).or_default().push((n.to_string(), v as u16, seg));
                                }
                            }
                            if *n == "sp" || *n == "c_sp" {
                                c_sp = Some(v as u16);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if !saw_version {
        return Err("not a cc65 debug file (no version line)".into());
    }
    let mut sm = SourceMap { format: "cc65", ..Default::default() };
    // files, in id order
    files.sort_by_key(|f| f.0);
    let mut file_ix = HashMap::new();
    for (id, name) in &files {
        file_ix.insert(*id, sm.files.len());
        sm.files.push(SrcFile { name: name.clone(), path: find(name, base), lines: None });
    }
    // segments, with their bytes for the overlay check
    let mut seg_ix = HashMap::new();
    let mut segv: Vec<_> = segs.into_iter().collect();
    segv.sort_by_key(|s| s.0);
    let mut images: HashMap<String, Option<Vec<u8>>> = HashMap::new();
    for (id, (name, start, size, oname, ooffs)) in segv {
        let image = oname.and_then(|o| {
            let data = images.entry(o.clone()).or_insert_with(|| find(&o, base).and_then(|p| std::fs::read(p).ok()));
            let d = data.as_ref()?;
            let a = ooffs as usize;
            d.get(a..a + size as usize).map(|s| s.to_vec())
        });
        seg_ix.insert(id, sm.segs.len());
        sm.segs.push(Segment { name, start, size, image });
    }
    let span_range = |sp: usize| -> Option<(u16, u16, usize)> {
        let (seg, st, sz) = *spans.get(&sp)?;
        let s = sm.segs.get(*seg_ix.get(&seg)?)?;
        if sz == 0 {
            return None;
        }
        let a = s.start as u32 + st;
        Some((a as u16, (a + sz - 1).min(0xffff) as u16, seg_ix[&seg]))
    };
    let mut ranges = Vec::new();
    for (f, n, ty, sps) in &lines {
        let level = match ty {
            0 => Level::Asm,
            1 => Level::C,
            _ => continue, // macro expansions: the macro's own lines, not useful as locations
        };
        let Some(&fi) = file_ix.get(f) else { continue };
        for sp in sps {
            if let Some((a, b, seg)) = span_range(*sp) {
                ranges.push(Range { start: a, end: b, loc: Loc { file: fi, line: *n, level }, seg: Some(seg) });
            }
        }
    }
    for (name, size, sps) in scopes_raw {
        let rs: Vec<_> = sps.iter().filter_map(|s| span_range(*s)).map(|(a, b, s)| (a, b, Some(s))).collect();
        if !rs.is_empty() {
            sm.scopes.push(Scope { name: name.strip_prefix('_').unwrap_or(&name).to_string(), ranges: rs, size });
        }
    }
    sm.labels = syms;
    sm.set_ranges(ranges);
    sm.c_sp = c_sp;
    sm.cfuncs = crate::cvars::functions(&csyms, &scope_sym, &sym_val, &scope_labels, &sym_seg);
    let locs: Vec<_> = sm.cfuncs.iter().map(|f| sm.lookup(f.entry, &|_| 0).c).collect();
    for (f, l) in sm.cfuncs.iter_mut().zip(locs) {
        f.loc = l;
    }
    Ok(sm)
}

// ---------------------------------------------------------------- KickAssembler

/// The rows of an element like `<Labels values="A,B,C"> rows </Labels>`, as maps.
fn kick_rows<'a>(body: &'a str, tag: &str) -> Vec<(Option<String>, Vec<HashMap<String, &'a str>>)> {
    let mut out = Vec::new();
    let open = format!("<{}", tag);
    let close = format!("</{}>", tag);
    let mut rest = body;
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        let Some(gt) = after.find('>') else { break };
        let attrs = &after[..gt];
        let inner_start = gt + 1;
        let Some(end) = after.find(&close) else { break };
        let inner = &after[inner_start..end];
        let attr = |k: &str| -> Option<String> {
            let p = format!("{}=\"", k);
            let j = attrs.find(&p)? + p.len();
            let e = attrs[j..].find('"')? + j;
            Some(attrs[j..e].to_string())
        };
        // Block rows take their columns from the enclosing Segment's values
        let cols: Vec<String> = attr("values")
            .unwrap_or_else(|| if tag == "Block" { "START,END,FILE_IDX,LINE1,COL1,LINE2,COL2".into() } else { String::new() })
            .split(',')
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect();
        let mut rows = Vec::new();
        for line in inner.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('<') {
                continue;
            }
            // the last column of Sources (a path) may itself hold commas: split only cols-1 times
            let parts: Vec<&str> = line.splitn(cols.len().max(1), ',').collect();
            let mut m = HashMap::new();
            for (c, p) in cols.iter().zip(parts) {
                m.insert(c.clone(), p.trim());
            }
            rows.push(m);
        }
        out.push((attr("name"), rows));
        rest = &after[end + close.len()..];
    }
    out
}

pub fn parse_kick(text: &str, base: &Path) -> Result<SourceMap, String> {
    if !text.contains("<C64debugger") {
        return Err("not a KickAssembler debug dump (no <C64debugger>)".into());
    }
    let mut sm = SourceMap { format: "kickassembler", ..Default::default() };
    let mut file_ix = HashMap::new();
    for (_, rows) in kick_rows(text, "Sources") {
        for r in rows {
            if let (Some(i), Some(f)) = (r.get("INDEX").and_then(|v| v.parse::<usize>().ok()), r.get("FILE")) {
                file_ix.insert(i, sm.files.len());
                let shown = f.strip_prefix("KickAss.jar:").unwrap_or(f);
                let path = if f.starts_with("KickAss.jar:") { None } else { find(f, base) };
                sm.files.push(SrcFile { name: shown.to_string(), path, lines: None });
            }
        }
    }
    let mut ranges = Vec::new();
    // Segment > Block rows: START,END,FILE_IDX,LINE1,COL1,LINE2,COL2
    for (_, rows) in kick_rows(text, "Block") {
        for r in rows {
            let (Some(a), Some(b), Some(f), Some(l)) = (r.get("START").and_then(|v| num(v)), r.get("END").and_then(|v| num(v)), r.get("FILE_IDX").and_then(|v| v.parse::<usize>().ok()), r.get("LINE1").and_then(|v| v.parse::<u32>().ok())) else { continue };
            let Some(&fi) = file_ix.get(&f) else { continue };
            if a > 0xffff || b < a {
                continue;
            }
            ranges.push(Range { start: a as u16, end: b.min(0xffff) as u16, loc: Loc { file: fi, line: l, level: Level::Asm }, seg: None });
        }
    }
    for (_, rows) in kick_rows(text, "Labels") {
        for r in rows {
            if let (Some(n), Some(a)) = (r.get("NAME"), r.get("ADDRESS").and_then(|v| num(v))) {
                if a <= 0xffff {
                    sm.labels.push((n.to_string(), a as u16));
                }
            }
        }
    }
    for (_, rows) in kick_rows(text, "Breakpoints") {
        for r in rows {
            if let Some(a) = r.get("ADDRESS").and_then(|v| num(v)) {
                if a <= 0xffff {
                    sm.breaks.push(a as u16);
                }
            }
        }
    }
    sm.set_ranges(ranges);
    Ok(sm)
}

/// Load either format, telling them apart by content.
pub fn load(path: &Path) -> Result<SourceMap, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {}", path.display(), e))?;
    let base = path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    if text.trim_start().starts_with('<') || text.contains("<C64debugger") {
        parse_kick(&text, &base)
    } else {
        parse_cc65(&text, &base)
    }
}

// ---------------------------------------------------------------- lookups

impl SourceMap {
    fn set_ranges(&mut self, mut ranges: Vec<Range>) {
        ranges.sort_by_key(|r| (r.start, r.end));
        ranges.dedup_by(|a, b| a.start == b.start && a.end == b.end && a.loc == b.loc && a.seg == b.seg);
        let mut by = HashMap::new();
        for (i, r) in ranges.iter().enumerate() {
            let mut a = r.start as u32;
            while a <= r.end as u32 {
                by.entry(a as u16).or_insert_with(Vec::new).push(i as u32);
                a += 1;
            }
        }
        self.ranges = ranges;
        self.by_addr = by;
    }

    pub fn line_count(&self) -> usize {
        let mut s: Vec<_> = self.ranges.iter().map(|r| r.loc).collect();
        s.sort_by_key(|l| (l.file, l.line, l.level as u8));
        s.dedup();
        s.len()
    }

    pub fn has_c(&self) -> bool {
        self.ranges.iter().any(|r| r.loc.level == Level::C)
    }

    /// Is the segment's code what's in memory now? (overlays share addresses)
    fn seg_loaded(&self, seg: Option<usize>, a: u16, b: u16, peek: &dyn Fn(u16) -> u8) -> Option<bool> {
        let s = self.segs.get(seg?)?;
        let img = s.image.as_ref()?;
        let off = a.wrapping_sub(s.start) as usize;
        let n = (b as usize - a as usize + 1).min(img.len().saturating_sub(off)).min(64);
        if n == 0 {
            return None;
        }
        Some((0..n).all(|i| peek(a.wrapping_add(i as u16)) == img[off + i]))
    }

    /// Is the code at `addr` the program's own (some segment holding it has its
    /// linker-output bytes in memory)? True when the bytes aren't known.
    pub fn code_loaded(&self, addr: u16, peek: &dyn Fn(u16) -> u8) -> bool {
        let Some(ix) = self.by_addr.get(&addr) else { return false };
        let mut known = false;
        for &i in ix {
            let r = &self.ranges[i as usize];
            match self.seg_loaded(r.seg, addr, (addr as u32 + 3).min(r.end as u32) as u16, peek) {
                Some(true) => return true,
                Some(false) => known = true,
                None => {}
            }
        }
        !known
    }

    fn candidates(&self, addr: u16, peek: &dyn Fn(u16) -> u8) -> Vec<&Range> {
        let Some(ix) = self.by_addr.get(&addr) else { return Vec::new() };
        let all: Vec<&Range> = ix.iter().map(|&i| &self.ranges[i as usize]).collect();
        let segs: Vec<Option<usize>> = {
            let mut v: Vec<_> = all.iter().map(|r| r.seg).collect();
            v.sort();
            v.dedup();
            v
        };
        if segs.len() <= 1 {
            return all;
        }
        // several segments claim this address: keep the one whose bytes are in memory
        let loaded: Vec<Option<usize>> = segs
            .iter()
            .copied()
            .filter(|&s| {
                let r = all.iter().find(|r| r.seg == s).unwrap();
                self.seg_loaded(s, r.start, r.end, peek).unwrap_or(false)
            })
            .collect();
        if loaded.is_empty() {
            return all;
        }
        all.into_iter().filter(|r| loaded.contains(&r.seg)).collect()
    }

    pub fn lookup(&self, addr: u16, peek: &dyn Fn(u16) -> u8) -> Where {
        let c = self.candidates(addr, peek);
        let pick = |lv: Level| c.iter().filter(|r| r.loc.level == lv).min_by_key(|r| (r.end - r.start, r.start)).copied();
        let rc = pick(Level::C);
        let ra = pick(Level::Asm);
        let best = rc.or(ra);
        let seg = best.and_then(|r| r.seg);
        // the function: the smallest scope holding the address, in the same segment
        let function = self
            .scopes
            .iter()
            .filter(|s| s.ranges.iter().any(|&(a, b, sg)| addr >= a && addr <= b && (seg.is_none() || sg == seg)))
            .min_by_key(|s| s.size)
            .map(|s| s.name.clone());
        Where {
            c: rc.map(|r| r.loc),
            asm: ra.map(|r| r.loc),
            line_start: best.is_some_and(|r| r.start == addr),
            function,
            segment: seg.and_then(|s| self.segs.get(s)).map(|s| s.name.clone()),
        }
    }

    /// Location at one level, and whether `addr` starts a range of it.
    pub fn at_level(&self, addr: u16, level: Level, peek: &dyn Fn(u16) -> u8) -> Option<(Loc, bool)> {
        let c = self.candidates(addr, peek);
        let r = c.iter().filter(|r| r.loc.level == level).min_by_key(|r| (r.end - r.start, r.start))?;
        // any range of this line starting here counts as the line's start
        let start = c.iter().any(|x| x.loc == r.loc && x.start == addr);
        Some((r.loc, start))
    }

    /// Files whose name is `name` or ends with `/name`.
    pub fn find_files(&self, name: &str) -> Vec<usize> {
        let n = name.replace('\\', "/");
        let exact: Vec<usize> = (0..self.files.len()).filter(|&i| self.files[i].name.replace('\\', "/") == n).collect();
        if !exact.is_empty() {
            return exact;
        }
        (0..self.files.len()).filter(|&i| self.files[i].name.replace('\\', "/").ends_with(&format!("/{}", n))).collect()
    }

    /// The addresses `file:line` compiled to: the start of each of its
    /// ranges, lowest first. Overlay copies all come back; `peek` picks the
    /// loaded one first. If the line has no code, the next line with code
    /// (within 20 lines) is used, as debuggers do; its number is returned.
    pub fn line_addrs(&self, file: &str, line: u32, peek: &dyn Fn(u16) -> u8) -> Result<(u32, Vec<u16>, String), String> {
        let fs = self.find_files(file);
        if fs.is_empty() {
            return Err(format!("no source file '{}' in the debug info", file));
        }
        if fs.len() > 1 {
            return Err(format!("'{}' matches several files: {}", file, fs.iter().map(|&i| self.files[i].name.as_str()).collect::<Vec<_>>().join(", ")));
        }
        let f = fs[0];
        for l in line..line + 20 {
            let mut rs: Vec<&Range> = self.ranges.iter().filter(|r| r.loc.file == f && r.loc.line == l).collect();
            if rs.is_empty() {
                continue;
            }
            rs.sort_by_key(|r| {
                let loaded = self.seg_loaded(r.seg, r.start, r.end, peek).unwrap_or(true);
                (!loaded, r.start)
            });
            let mut a: Vec<u16> = rs.iter().map(|r| r.start).collect();
            a.dedup();
            return Ok((l, a, self.files[f].name.clone()));
        }
        Err(format!("{}:{} has no code (nor do the 20 lines after it)", self.files[f].name, line))
    }

    pub fn source_line(&mut self, file: usize, line: u32) -> Option<String> {
        let f = self.files.get_mut(file)?;
        if f.lines.is_none() {
            let p = f.path.as_ref()?;
            let t = std::fs::read(p).ok()?;
            f.lines = Some(String::from_utf8_lossy(&t).lines().map(|s| s.to_string()).collect());
        }
        f.lines.as_ref()?.get(line.checked_sub(1)? as usize).cloned()
    }

    /// The whole text of a source file, if it was found.
    pub fn source_text(&mut self, file: usize) -> Option<Vec<String>> {
        self.source_line(file, 1)?;
        self.files.get(file)?.lines.clone()
    }

    pub fn source_available(&self, file: usize) -> bool {
        self.files.get(file).is_some_and(|f| f.path.is_some())
    }

    pub fn describe(&self, l: Loc) -> String {
        format!("{}:{}", self.files.get(l.file).map(|f| f.name.as_str()).unwrap_or("?"), l.line)
    }

    /// The first address of each line of a file that has code (for listings).
    pub fn file_line_addrs(&self, file: usize, peek: &dyn Fn(u16) -> u8) -> HashMap<u32, u16> {
        let mut m: HashMap<u32, (bool, u16)> = HashMap::new();
        for r in self.ranges.iter().filter(|r| r.loc.file == file) {
            let loaded = self.seg_loaded(r.seg, r.start, r.end, peek).unwrap_or(true);
            let e = m.entry(r.loc.line).or_insert((loaded, r.start));
            if (loaded && !e.0) || (loaded == e.0 && r.start < e.1) {
                *e = (loaded, r.start);
            }
        }
        m.into_iter().map(|(k, v)| (k, v.1)).collect()
    }
}

/// "game.c:120" → ("game.c", 120)
pub fn parse_file_line(s: &str) -> Option<(&str, u32)> {
    let (f, l) = s.rsplit_once(':')?;
    if f.is_empty() || !f.contains('.') {
        return None;
    }
    Some((f, l.trim().parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kick() {
        let x = r#"<C64debugger version="1.0">
	<Sources values="INDEX,FILE">
		0,KickAss.jar:/include/autoinclude.asm
		1,/nonexistent/dir/main.asm
	</Sources>
	<Segment name="Default" dest="" values="START,END,FILE_IDX,LINE1,COL1,LINE2,COL2">
		<Block name="Basic">
			$0801,$080c,0,10,1,10,20
		</Block>
		<Block name="Unnamed">
			$0810,$0811,1,4,5,4,13
			$0812,$0814,1,5,5,5,15
			$0815,$0815,1,7,5,7,8
		</Block>
	</Segment>
	<Labels values="SEGMENT,ADDRESS,NAME,START,END,FILE_IDX,LINE1,COL1,LINE2,COL2">
		Default,$0810,start,1,3,1,3,6
		Default,$0815,loop,1,7,1,7,5
	</Labels>
	<Breakpoints values="SEGMENT,ADDRESS,ARGUMENT">
		Default,$0812,
	</Breakpoints>
</C64debugger>"#;
        let m = parse_kick(x, Path::new(".")).unwrap();
        let peek = |_| 0u8;
        let w = m.lookup(0x0813, &peek);
        assert_eq!(m.describe(w.asm.unwrap()), "/nonexistent/dir/main.asm:5");
        assert!(!w.line_start);
        assert!(m.lookup(0x0812, &peek).line_start);
        assert_eq!(m.line_addrs("main.asm", 6, &peek).unwrap().0, 7);
        assert_eq!(m.labels, vec![("start".to_string(), 0x0810), ("loop".to_string(), 0x0815)]);
        assert_eq!(m.breaks, vec![0x0812]);
    }

    #[test]
    fn cc65_overlays() {
        let x = "version\tmajor=2,minor=0\n\
file\tid=0,name=\"a.c\",size=1,mtime=0x0,mod=0\n\
seg\tid=0,name=\"OV1\",start=0x008000,size=0x0004,addrsize=absolute,type=ro\n\
seg\tid=1,name=\"OV2\",start=0x008000,size=0x0004,addrsize=absolute,type=ro\n\
span\tid=0,seg=0,start=0,size=4\n\
span\tid=1,seg=1,start=0,size=2\n\
span\tid=2,seg=1,start=2,size=2\n\
line\tid=0,file=0,line=10,type=1,span=0\n\
line\tid=1,file=0,line=20,type=1,span=1\n\
line\tid=2,file=0,line=21,type=1,span=2\n";
        let mut m = parse_cc65(x, Path::new(".")).unwrap();
        m.segs[0].image = Some(vec![1, 2, 3, 4]);
        m.segs[1].image = Some(vec![9, 9, 8, 8]);
        let ov2 = |a: u16| [9u8, 9, 8, 8][(a - 0x8000) as usize & 3];
        let ov1 = |a: u16| [1u8, 2, 3, 4][(a - 0x8000) as usize & 3];
        assert_eq!(m.lookup(0x8002, &ov2).c.unwrap().line, 21);
        assert_eq!(m.lookup(0x8002, &ov1).c.unwrap().line, 10);
        assert_eq!(m.lookup(0x8002, &ov2).segment.as_deref(), Some("OV2"));
    }
}
