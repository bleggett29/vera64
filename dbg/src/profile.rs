//! Cycle profiler: where the C64's time goes.
//!
//! Hooked into the debug session's run loop, it charges every instruction's
//! cycles to its address, to the routine that is running (a shadow call
//! stack follows JSR/RTS and interrupts by the stack pointer) and to the beam
//! position it ran at. From that come: cycles per routine (self and with
//! what it calls, calls, per-frame raster time), hot addresses and source
//! lines, a "frame map" picture of a whole frame coloured by routine, and
//! folded stacks for flame graphs.
//
// Copyright (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team.
// Licensed under the GNU General Public License v3 or later.

use std::collections::{HashMap, VecDeque};
use vera64_core::cpu::Event;

/// PAL frame geometry; the profiler takes the machine's own with `set_timing`.
pub const LINES: usize = 312;
pub const CYCLES: usize = 63;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// code entered by JSR
    Call,
    Irq,
    Nmi,
    /// what was running when profiling started (no JSR seen)
    Top,
}

#[derive(Clone, Debug)]
struct Frame {
    fid: u32,
    /// node in the call tree (for folded stacks)
    node: u32,
    /// SP after the return address (or interrupt frame) was pushed
    sp: u8,
    #[allow(dead_code)]
    clk: u64,
}

#[derive(Clone, Debug, Default)]
pub struct FnStat {
    pub entry: u16,
    pub kind: Option<Kind>,
    pub calls: u64,
    pub self_cycles: u64,
    pub incl_cycles: u64,
    /// on the shadow stack now (for recursion: inclusive counted once)
    depth: u32,
    mark: u64,
}

#[derive(Clone, Debug, Default)]
pub struct FrameStat {
    pub frame: u64,
    pub cycles: u64,
    pub irq_cycles: u64,
    /// per function id: cycles spent with it on the stack this frame (inclusive)
    pub incl: HashMap<u32, u64>,
}

#[derive(Clone)]
pub struct Profiler {
    pub on: bool,
    pub per_pc: Box<[u64; 0x10000]>,
    pub per_pc_count: Box<[u32; 0x10000]>,
    pub fns: Vec<FnStat>,
    fn_ix: HashMap<(u16, Kind), u32>,
    stack: Vec<Frame>,
    pub total: u64,
    pub instructions: u64,
    pub start_clk: u64,
    /// the call tree: node → (parent node, function id), and cycles spent in each node
    pub nodes: Vec<(u32, u32)>,
    node_ix: HashMap<(u32, u32), u32>,
    pub node_cycles: Vec<u64>,
    irq_depth: u32,
    gen: u64,
    /// per function id, this frame's inclusive cycles
    frame_incl: Vec<u64>,
    pub frames: VecDeque<FrameStat>,
    cur: FrameStat,
    cur_frame: u64,
    /// function id running at each beam position of the current and the last whole frame
    map_cur: Vec<u32>,
    pub map_last: Option<Vec<u32>>,
    pub map_last_frame: u64,
    pub keep_frames: usize,
    /// raster lines and cycles per line of the machine profiled, and its clock
    pub lines: usize,
    pub cycles: usize,
    pub clock: f64,
}

const NONE: u32 = u32::MAX;

impl Profiler {
    pub fn new() -> Profiler {
        Profiler {
            on: false,
            per_pc: Box::new([0; 0x10000]),
            per_pc_count: Box::new([0; 0x10000]),
            fns: Vec::new(),
            fn_ix: HashMap::new(),
            stack: Vec::new(),
            total: 0,
            instructions: 0,
            start_clk: 0,
            nodes: Vec::new(),
            node_ix: HashMap::new(),
            node_cycles: Vec::new(),
            irq_depth: 0,
            gen: 0,
            frame_incl: Vec::new(),
            frames: VecDeque::new(),
            cur: FrameStat::default(),
            cur_frame: u64::MAX,
            map_cur: vec![NONE; LINES * CYCLES],
            map_last: None,
            map_last_frame: 0,
            keep_frames: 3000,
            lines: LINES,
            cycles: CYCLES,
            clock: 985248.0,
        }
    }

    /// Frame geometry and clock of the machine (PAL 312 x 63, NTSC 263 x 65, old NTSC 262 x 64).
    pub fn set_timing(&mut self, lines: usize, cycles: usize, clock: f64) {
        if (lines, cycles) != (self.lines, self.cycles) {
            self.map_cur = vec![NONE; lines * cycles];
            self.map_last = None;
        }
        self.lines = lines;
        self.cycles = cycles;
        self.clock = clock;
    }

    fn frame_len(&self) -> usize {
        self.lines * self.cycles
    }

    fn fid(&mut self, entry: u16, kind: Kind) -> u32 {
        if let Some(&i) = self.fn_ix.get(&(entry, kind)) {
            return i;
        }
        let i = self.fns.len() as u32;
        self.fns.push(FnStat { entry, kind: Some(kind), ..Default::default() });
        self.frame_incl.push(0);
        self.fn_ix.insert((entry, kind), i);
        i
    }

    fn node(&mut self, parent: u32, fid: u32) -> u32 {
        if let Some(&n) = self.node_ix.get(&(parent, fid)) {
            return n;
        }
        let n = self.nodes.len() as u32;
        self.nodes.push((parent, fid));
        self.node_cycles.push(0);
        self.node_ix.insert((parent, fid), n);
        n
    }

    fn push(&mut self, fid: u32, sp: u8, clk: u64) {
        // an interrupt starts its own tree: its time isn't the interrupted code's
        let irq = matches!(self.fns[fid as usize].kind, Some(Kind::Irq) | Some(Kind::Nmi));
        let parent = if irq { NONE } else { self.stack.last().map(|f| f.node).unwrap_or(NONE) };
        let node = self.node(parent, fid);
        let f = &mut self.fns[fid as usize];
        f.calls += 1;
        f.depth += 1;
        if matches!(f.kind, Some(Kind::Irq) | Some(Kind::Nmi)) {
            self.irq_depth += 1;
        }
        self.stack.push(Frame { fid, node, sp, clk });
    }

    fn pop(&mut self, clk: u64) {
        if let Some(fr) = self.stack.pop() {
            let _ = clk;
            let f = &mut self.fns[fr.fid as usize];
            f.depth -= 1;
            if matches!(f.kind, Some(Kind::Irq) | Some(Kind::Nmi)) {
                self.irq_depth -= 1;
            }
        }
    }

    /// The folded stack ("a;b;c") of a call-tree node, as function ids from the root.
    pub fn node_path(&self, mut n: u32) -> Vec<u32> {
        let mut v = Vec::new();
        while n != NONE {
            let (p, f) = self.nodes[n as usize];
            v.push(f);
            n = p;
        }
        v.reverse();
        v
    }

    /// Start (or restart) at this machine state.
    pub fn start(&mut self, pc: u16, sp: u8, clk: u64) {
        let (l, c, k) = (self.lines, self.cycles, self.clock);
        *self = Profiler { keep_frames: self.keep_frames, ..Profiler::new() };
        self.set_timing(l, c, k);
        self.on = true;
        self.start_clk = clk;
        let top = self.fid(pc, Kind::Top);
        self.push(top, sp, clk);
    }

    /// Inclusive cycles of each routine (with what it calls, without interrupts).
    pub fn snapshot_incl(&self, _clk: u64) -> Vec<u64> {
        self.fns.iter().map(|f| f.incl_cycles).collect()
    }

    /// One CPU step. `pc`, `op`, `sp0`, `clk0`, `beam0` (raster line * cycles per line + cycle)
    /// are from before it; `pc1`, `sp1`, `clk1`, `frame1` after.
    #[allow(clippy::too_many_arguments)]
    pub fn step(&mut self, ev: Event, pc: u16, op: u8, sp0: u8, clk0: u64, beam0: usize, frame0: u64, pc1: u16, sp1: u8, clk1: u64) {
        let dc = clk1.saturating_sub(clk0);
        // a new frame: keep the last whole one
        if frame0 != self.cur_frame {
            if self.cur_frame != u64::MAX {
                let mut done = std::mem::take(&mut self.cur);
                for (i, c) in self.frame_incl.iter_mut().enumerate() {
                    if *c != 0 {
                        done.incl.insert(i as u32, *c);
                        *c = 0;
                    }
                }
                if self.frames.len() >= self.keep_frames {
                    self.frames.pop_front();
                }
                self.frames.push_back(done);
                let n = self.frame_len();
                self.map_last = Some(std::mem::replace(&mut self.map_cur, vec![NONE; n]));
                self.map_last_frame = self.cur_frame;
            }
            self.cur_frame = frame0;
            self.cur.frame = frame0;
        }
        // interrupts: the step was the 7-cycle entry sequence; it belongs to the handler
        match ev {
            Event::Irq | Event::Nmi => {
                let k = if ev == Event::Irq { Kind::Irq } else { Kind::Nmi };
                let f = self.fid(pc1, k);
                self.push(f, sp1, clk0);
            }
            _ => {}
        }
        let top = self.stack.last().map(|f| f.fid).unwrap_or(NONE);
        let top_node = self.stack.last().map(|f| f.node).unwrap_or(NONE);
        if ev == Event::Instruction || ev == Event::Jam {
            self.per_pc[pc as usize] += dc;
            self.per_pc_count[pc as usize] += 1;
            self.instructions += 1;
        }
        if top != NONE {
            self.fns[top as usize].self_cycles += dc;
            self.node_cycles[top_node as usize] += dc;
            // inclusive time: every routine on the stack, down to the interrupt
            // (if any) this is running in; once each, for recursion
            self.gen += 1;
            for fr in self.stack.iter().rev() {
                let f = &mut self.fns[fr.fid as usize];
                if f.mark != self.gen {
                    f.mark = self.gen;
                    f.incl_cycles += dc;
                    self.frame_incl[fr.fid as usize] += dc;
                }
                if matches!(f.kind, Some(Kind::Irq) | Some(Kind::Nmi)) {
                    break;
                }
            }
            if self.irq_depth > 0 {
                self.cur.irq_cycles += dc;
            }
        }
        self.cur.cycles += dc;
        self.total += dc;
        // the frame map: what ran at each beam position
        let mut b = beam0;
        let frame = self.frame_len();
        for _ in 0..dc.min(frame as u64) {
            if b < frame {
                self.map_cur[b] = top;
            }
            b += 1;
        }
        if ev != Event::Instruction {
            return;
        }
        // calls and returns, by the stack pointer
        if op == 0x20 && sp1 == sp0.wrapping_sub(2) {
            let f = self.fid(pc1, Kind::Call);
            self.push(f, sp1, clk1);
            return;
        }
        // anything that lifted the stack above a frame's return address ended it (RTS, RTI, PLA PLA …)
        while let Some(fr) = self.stack.last() {
            if self.stack.len() > 1 && sp1 > fr.sp && sp1.wrapping_sub(fr.sp) < 0x80 {
                self.pop(clk1);
            } else {
                break;
            }
        }
    }
}

impl Default for Profiler {
    fn default() -> Self {
        Profiler::new()
    }
}

/// 16 distinct colours for the frame map (index 0 = nothing / idle black).
pub const MAP_COLOURS: [[u8; 3]; 16] = [
    [0xe6, 0x19, 0x4b],
    [0x3c, 0xb4, 0x4b],
    [0xff, 0xe1, 0x19],
    [0x43, 0x63, 0xd8],
    [0xf5, 0x82, 0x31],
    [0x91, 0x1e, 0xb4],
    [0x42, 0xd4, 0xf4],
    [0xf0, 0x32, 0xe6],
    [0xbf, 0xef, 0x45],
    [0xfa, 0xbe, 0xd4],
    [0x46, 0x99, 0x90],
    [0xdc, 0xbe, 0xff],
    [0x9a, 0x63, 0x24],
    [0xff, 0xfa, 0xc8],
    [0x80, 0x00, 0x00],
    [0xaa, 0xff, 0xc3],
];
pub const OTHER_COLOUR: [u8; 3] = [0x80, 0x80, 0x80];

// ---------------------------------------------------------------- reports

use crate::server::Session;
use serde_json::{json, Value};

/// A routine's display name: source function, label, or ROM / address.
pub fn name_of(s: &Session, entry: u16, kind: Kind) -> String {
    let base = || -> String {
        if let Some(src) = s.src.as_ref() {
            let w = src.lookup(entry, &|a| s.m.sys.peek(a));
            if let Some(f) = w.function {
                if w.line_start || src.lookup(entry.wrapping_sub(1), &|a| s.m.sys.peek(a)).function.as_deref() != Some(f.as_str()) {
                    return f;
                }
            }
        }
        if let Some(n) = s.rsyms.get(&entry) {
            return n.strip_prefix('_').unwrap_or(n).to_string();
        }
        let rom = s.m.sys.peek(entry) != s.m.sys.ram[entry as usize];
        match entry {
            0xe000..=0xffff if rom => format!("KERNAL ${:04X}", entry),
            0xa000..=0xbfff if rom => format!("BASIC ${:04X}", entry),
            _ => format!("${:04X}", entry),
        }
    };
    match kind {
        Kind::Irq => format!("IRQ {}", base()),
        Kind::Nmi => format!("NMI {}", base()),
        Kind::Top => format!("(start) {}", base()),
        Kind::Call => base(),
    }
}

/// Which routine code at `addr` belongs to, by the source map's functions or the nearest label before it.
fn code_owner(s: &Session, labels: &[(u16, String)], addr: u16) -> String {
    if let Some(src) = s.src.as_ref() {
        if let Some(f) = src.lookup(addr, &|a| s.m.sys.peek(a)).function {
            return f;
        }
    }
    let i = labels.partition_point(|(a, _)| *a <= addr);
    if i > 0 && addr - labels[i - 1].0 < 0x100 {
        let n = &labels[i - 1].1;
        return n.strip_prefix('_').unwrap_or(n).to_string();
    }
    let rom = s.m.sys.peek(addr) != s.m.sys.ram[addr as usize];
    match addr {
        0xe000..=0xffff if rom => "KERNAL".into(),
        0xa000..=0xbfff if rom => "BASIC".into(),
        _ => format!("${:02X}xx", addr >> 8),
    }
}

fn pct(a: u64, b: u64) -> f64 {
    if b == 0 { 0.0 } else { (a as f64 * 1000.0 / b as f64).round() / 10.0 }
}

fn lines(c: f64, cycles: usize) -> f64 {
    (c / cycles as f64 * 10.0).round() / 10.0
}

pub fn report(s: &Session, top: usize, sort: &str) -> Result<Value, String> {
    let p = s.prof.as_ref().ok_or("the profiler is off: {\"cmd\":\"profile\",\"on\":true}")?;
    let clk = s.m.clk();
    let incl = p.snapshot_incl(clk);
    let total = p.total;
    let nframes = p.frames.len().max(1) as f64;
    // per-frame inclusive cycles of each function, over the kept whole frames
    let mut fmax: HashMap<u32, u64> = HashMap::new();
    let mut fsum: HashMap<u32, u64> = HashMap::new();
    for f in &p.frames {
        for (&k, &v) in &f.incl {
            *fsum.entry(k).or_insert(0) += v;
            let m = fmax.entry(k).or_insert(0);
            *m = (*m).max(v);
        }
    }
    let mut order: Vec<usize> = (0..p.fns.len()).collect();
    match sort {
        "incl" => order.sort_by_key(|&i| std::cmp::Reverse(incl[i])),
        "calls" => order.sort_by_key(|&i| std::cmp::Reverse(p.fns[i].calls)),
        _ => order.sort_by_key(|&i| std::cmp::Reverse(p.fns[i].self_cycles)),
    }
    let fns: Vec<Value> = order
        .iter()
        .take(top)
        .map(|&i| {
            let f = &p.fns[i];
            let k = f.kind.unwrap_or(Kind::Call);
            json!({
                "name": name_of(s, f.entry, k),
                "entry": format!("${:04X}", f.entry),
                "kind": match k { Kind::Call => "call", Kind::Irq => "irq", Kind::Nmi => "nmi", Kind::Top => "top" },
                "calls": f.calls,
                "self_cycles": f.self_cycles, "self_pct": pct(f.self_cycles, total),
                "incl_cycles": incl[i], "incl_pct": pct(incl[i], total),
                "lines_per_frame": lines(*fsum.get(&(i as u32)).unwrap_or(&0) as f64 / nframes, p.cycles),
                "max_lines_per_frame": lines(*fmax.get(&(i as u32)).unwrap_or(&0) as f64, p.cycles),
            })
        })
        .collect();
    // hot addresses
    let mut pcs: Vec<u16> = (0..=0xffffu16).filter(|&a| p.per_pc[a as usize] > 0).collect();
    pcs.sort_by_key(|&a| std::cmp::Reverse(p.per_pc[a as usize]));
    let hot: Vec<Value> = pcs
        .iter()
        .take(top)
        .map(|&a| {
            let (_, t) = vera64_core::cpu::disasm(|x| s.m.sys.peek(x), a);
            json!({"addr": format!("${:04X}", a), "cycles": p.per_pc[a as usize], "pct": pct(p.per_pc[a as usize], total),
                "count": p.per_pc_count[a as usize], "ins": t, "src": s.src_brief(a)})
        })
        .collect();
    // by routine, from where the code is (independent of the call tracking)
    let mut labels: Vec<(u16, String)> = s.rsyms.iter().map(|(a, n)| (*a, n.clone())).collect();
    labels.sort();
    let mut owner: HashMap<String, u64> = HashMap::new();
    let mut by_line: HashMap<String, u64> = HashMap::new();
    for &a in &pcs {
        let c = p.per_pc[a as usize];
        *owner.entry(code_owner(s, &labels, a)).or_insert(0) += c;
        if let Some(src) = s.src.as_ref() {
            if let Some(l) = src.lookup(a, &|x| s.m.sys.peek(x)).best() {
                *by_line.entry(src.describe(l)).or_insert(0) += c;
            }
        }
    }
    let rank = |m: HashMap<String, u64>| -> Vec<Value> {
        let mut v: Vec<(String, u64)> = m.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v.into_iter().take(top).map(|(n, c)| json!({"name": n, "cycles": c, "pct": pct(c, total)})).collect()
    };
    let mut src_lines = rank(by_line);
    if let Some(src) = s.src.as_ref() {
        // add the line's text
        let mut sm = src.clone();
        for v in src_lines.iter_mut() {
            if let Some((f, l)) = v["name"].as_str().and_then(crate::srcmap::parse_file_line) {
                if let Some(&fi) = sm.find_files(f).first() {
                    v["text"] = json!(sm.source_line(fi, l).map(|t| t.trim().to_string()));
                }
            }
        }
    }
    let fr: Vec<&FrameStat> = p.frames.iter().collect();
    let irq: Vec<u64> = fr.iter().map(|f| f.irq_cycles).collect();
    let frames = json!({
        "whole_frames": fr.len(),
        "irq_lines_avg": lines(irq.iter().sum::<u64>() as f64 / nframes, p.cycles),
        "irq_lines_max": lines(irq.iter().copied().max().unwrap_or(0) as f64, p.cycles),
        "cycles_per_frame": p.frame_len(), "lines_per_frame": p.lines, "cycles_per_line": p.cycles,
    });
    Ok(json!({
        "cycles": total, "instructions": p.instructions, "seconds": (total as f64 / p.clock * 100.0).round() / 100.0,
        "profiling": p.on,
        "functions": fns, "code": rank(owner), "lines": src_lines, "hot": hot, "frames": frames,
    }))
}

/// Folded stacks for flame graphs (Brendan Gregg's format: `a;b;c cycles`).
pub fn folded(s: &Session) -> Result<String, String> {
    let p = s.prof.as_ref().ok_or("the profiler is off")?;
    let mut names: HashMap<u32, String> = HashMap::new();
    let mut out = Vec::new();
    for (n, &c) in p.node_cycles.iter().enumerate() {
        if c == 0 {
            continue;
        }
        let path = p.node_path(n as u32);
        let parts: Vec<String> = path
            .iter()
            .map(|&f| {
                names
                    .entry(f)
                    .or_insert_with(|| {
                        let st = &p.fns[f as usize];
                        name_of(s, st.entry, st.kind.unwrap_or(Kind::Call)).replace(';', ":").replace(' ', "_")
                    })
                    .clone()
            })
            .collect();
        out.push(format!("{} {}", parts.join(";"), c));
    }
    out.sort();
    Ok(out.join("\n") + "\n")
}

fn glyph(s: &Session, ch: char) -> [u8; 8] {
    let sc = match ch {
        '@' => 0,
        'A'..='Z' => ch as u8 - b'A' + 1,
        'a'..='z' => ch as u8 - b'a' + 1,
        '[' => 27,
        '_' => 100,
        ']' => 29,
        ' '..='?' => ch as u8,
        _ => b'?',
    } as usize;
    let mut g = [0u8; 8];
    g.copy_from_slice(&s.m.sys.chargen[sc * 8..sc * 8 + 8]);
    g
}

/// The last whole frame as a picture: one row per raster line, one cell per cycle, each cycle
/// coloured by the routine running then, with a legend in the C64's own font.
pub fn frame_map(s: &Session, scale: usize) -> Result<(Vec<u8>, Value), String> {
    let p = s.prof.as_ref().ok_or("the profiler is off")?;
    let map = p.map_last.as_ref().ok_or("no whole frame profiled yet: run at least two frames")?;
    let scale = scale.clamp(1, 4);
    // the routines in this frame, most cycles first
    let mut count: HashMap<u32, u64> = HashMap::new();
    for &f in map.iter() {
        if f != u32::MAX {
            *count.entry(f).or_insert(0) += 1;
        }
    }
    let mut ranked: Vec<(u32, u64)> = count.into_iter().collect();
    // interrupt handlers first (raster time is what they are watched for), then by cycles
    let is_irq = |f: u32| matches!(p.fns[f as usize].kind, Some(Kind::Irq) | Some(Kind::Nmi));
    ranked.sort_by(|a, b| is_irq(b.0).cmp(&is_irq(a.0)).then(b.1.cmp(&a.1)).then(a.0.cmp(&b.0)));
    let colour: HashMap<u32, [u8; 3]> = ranked.iter().take(MAP_COLOURS.len()).enumerate().map(|(i, (f, _))| (*f, MAP_COLOURS[i])).collect();
    let cw = 4 * scale;
    let lh = 2 * scale;
    let (nl, nc) = (p.lines, p.cycles);
    let map_w = nc * cw;
    let map_h = nl * lh;
    let legend_w = 8 * scale * 38;
    let w = map_w + 16 * scale + legend_w;
    let h = map_h.max((ranked.len().min(17) + 3) * 10 * scale);
    let mut img = vec![0x18u8; w * h * 3];
    let put = |img: &mut Vec<u8>, x: usize, y: usize, c: [u8; 3]| {
        if x < w && y < h {
            let i = (y * w + x) * 3;
            img[i..i + 3].copy_from_slice(&c);
        }
    };
    for line in 0..nl {
        for cyc in 0..nc {
            let f = map[line * nc + cyc];
            let c = if f == u32::MAX { [0, 0, 0] } else { *colour.get(&f).unwrap_or(&OTHER_COLOUR) };
            for dy in 0..lh {
                for dx in 0..cw {
                    // a dark gap between lines keeps them readable
                    let c = if dy == lh - 1 && lh > 2 { [c[0] / 2, c[1] / 2, c[2] / 2] } else { c };
                    put(&mut img, cyc * cw + dx, line * lh + dy, c);
                }
            }
        }
    }
    // the visible screen's first and last lines (51, 250) as ticks on the left edge
    for &l in &[51usize, 251] {
        for x in 0..cw {
            put(&mut img, x, l * lh, [255, 255, 255]);
        }
    }
    let text = |img: &mut Vec<u8>, x0: usize, y0: usize, t: &str, c: [u8; 3]| {
        for (i, ch) in t.chars().enumerate() {
            let g = glyph(s, ch);
            for (r, bits) in g.iter().enumerate() {
                for b in 0..8 {
                    if bits & (0x80 >> b) != 0 {
                        for sy in 0..scale {
                            for sx in 0..scale {
                                put(img, x0 + (i * 8 + b) * scale + sx, y0 + r * scale + sy, c);
                            }
                        }
                    }
                }
            }
        }
    };
    let lx = map_w + 16 * scale;
    let total: u64 = ranked.iter().map(|r| r.1).sum();
    text(&mut img, lx, 2 * scale, &format!("FRAME {}  {:.1} OF {} LINES BUSY", p.map_last_frame, total as f64 / nc as f64, nl), [255, 255, 255]);
    let mut legend = Vec::new();
    for (i, (f, c)) in ranked.iter().enumerate() {
        let st = &p.fns[*f as usize];
        let name = name_of(s, st.entry, st.kind.unwrap_or(Kind::Call));
        let col = colour.get(f).copied().unwrap_or(OTHER_COLOUR);
        legend.push(json!({"name": name, "cycles": c, "lines": lines(*c as f64, nc), "colour": format!("#{:02x}{:02x}{:02x}", col[0], col[1], col[2])}));
        if i < MAP_COLOURS.len() {
            let y = (i + 2) * 10 * scale;
            for yy in 0..8 * scale {
                for xx in 0..8 * scale {
                    put(&mut img, lx + xx, y + yy, col);
                }
            }
            let mut n: String = name.to_ascii_uppercase();
            n.truncate(24);
            text(&mut img, lx + 10 * scale, y, &format!("{:<24}{:>6.1}", n, *c as f64 / nc as f64), [230, 230, 230]);
        }
    }
    if ranked.len() > MAP_COLOURS.len() {
        let rest: u64 = ranked[MAP_COLOURS.len()..].iter().map(|r| r.1).sum();
        let y = (MAP_COLOURS.len() + 2) * 10 * scale;
        for yy in 0..8 * scale {
            for xx in 0..8 * scale {
                put(&mut img, lx + xx, y + yy, OTHER_COLOUR);
            }
        }
        text(&mut img, lx + 10 * scale, y, &format!("{:<24}{:>6.1}", "OTHERS", rest as f64 / nc as f64), [230, 230, 230]);
    }
    let mut png_out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(&img).map_err(|e| e.to_string())?;
    }
    Ok((png_out, json!({"frame": p.map_last_frame, "busy_lines": lines(total as f64, nc), "routines": legend})))
}
