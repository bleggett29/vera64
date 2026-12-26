//! C variables by name for cc65 programs: parameters, locals, statics and
//! register variables, with their types and values.
//!
//! cc65's debug info (`csym` lines) gives each variable's name, function,
//! storage class and, for parameters and locals, its offset on the C stack,
//! but no types (cc65 2.19 writes `type=0` for every symbol). The types come
//! from the C source: the function's parameter list and the declarations in
//! its body are read with a small C declaration scanner.
//!
//! Stack offsets are relative to the function's frame base: the C stack
//! pointer after the function's prologue has pushed its last parameter
//! (`__fastcall__`, cc65's default) — or the stack pointer at entry for
//! `__cdecl__` and variadic functions. The debug server records the C stack
//! pointer each time a C function is entered (`Frame`), so the frames of all
//! active calls are known, recursion included.
//!
//! (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team.
//! Licensed under the GNU General Public License v3 or later.

use serde_json::{json, Value};
use std::collections::HashMap;

/// One `csym` in a function.
#[derive(Clone, Debug)]
pub struct CVar {
    pub name: String,
    /// auto, static, register, ext
    pub sc: String,
    pub offs: i32,
    /// address of a static (from its label)
    pub addr: Option<u16>,
}

#[derive(Clone, Debug)]
pub struct CFunc {
    pub name: String,
    pub entry: u16,
    pub vars: Vec<CVar>,
    /// where the function starts in the source
    pub loc: Option<crate::srcmap::Loc>,
    /// the storage of its `static` locals: cc65 gives them no `csym`, only
    /// local labels (L0032 ...) in the function's scope outside its code
    /// segment, numbered in declaration order
    pub static_labels: Vec<u16>,
}

/// Build the functions from the parsed `csym`, `scope` and `sym` lines.
pub fn functions(
    csyms: &[(String, usize, String, i32, Option<usize>)],
    scopes: &HashMap<usize, (String, Option<usize>)>,
    sym_val: &HashMap<usize, u16>,
    // labels by scope: (name, value, segment), and each label symbol's segment
    labels: &HashMap<usize, Vec<(String, u16, Option<usize>)>>,
    sym_seg: &HashMap<usize, usize>,
) -> Vec<CFunc> {
    let mut by_scope: HashMap<usize, CFunc> = HashMap::new();
    for (name, scope, sc, offs, sym) in csyms {
        let Some((sname, ssym)) = scopes.get(scope) else { continue };
        // csyms in the file scope (scope with no label) are globals and functions
        let Some(entry) = ssym.and_then(|i| sym_val.get(&i)).copied() else { continue };
        let f = by_scope.entry(*scope).or_insert_with(|| CFunc {
            name: sname.trim_start_matches('_').to_string(),
            entry,
            vars: Vec::new(),
            loc: None,
            static_labels: {
                let code_seg = ssym.and_then(|i| sym_seg.get(&i)).copied();
                let mut ls: Vec<(u32, u16)> = labels
                    .get(scope)
                    .into_iter()
                    .flatten()
                    .filter(|(n, _, seg)| seg.is_some() && *seg != code_seg && n.len() > 1 && n.starts_with('L') && n[1..].chars().all(|c| c.is_ascii_hexdigit()))
                    .filter_map(|(n, v, _)| u32::from_str_radix(&n[1..], 16).ok().map(|k| (k, *v)))
                    .collect();
                ls.sort();
                ls.into_iter().map(|(_, v)| v).collect()
            },
        });
        f.vars.push(CVar {
            name: name.clone(),
            sc: sc.clone(),
            offs: *offs,
            addr: sym.and_then(|i| sym_val.get(&i)).copied(),
        });
    }
    let mut v: Vec<CFunc> = by_scope.into_values().collect();
    v.sort_by_key(|f| f.entry);
    v
}

/// An active call of a C function, recorded when its first instruction runs.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// index into `SourceMap::cfuncs`
    pub func: usize,
    /// C stack pointer at entry
    pub c_sp: u16,
    /// 6502 stack pointer at entry (the frame ends when S rises above it)
    pub s: u8,
}

/// Keep `frames` up to date; called before each instruction at `pc` with the 6502 S.
/// `entries` maps an entry address to the functions starting there (overlays
/// can share one); `resolve` picks the one whose code is in memory, or none
/// when other code is there (a loader running where the program will be).
#[inline]
pub fn track(frames: &mut Vec<Frame>, entries: &HashMap<u16, Vec<usize>>, pc: u16, s: u8, c_sp: impl Fn() -> u16, resolve: impl Fn(&[usize]) -> Option<usize>) {
    while frames.last().is_some_and(|f| s > f.s) {
        frames.pop();
    }
    if let Some(fs) = entries.get(&pc) {
        let Some(func) = resolve(fs) else { return };
        // entered at the same depth: a tail call (cc65 turns a last `jsr f / rts`
        // into `jmp f`), which takes the caller's place
        if frames.last().is_some_and(|f| s == f.s) {
            frames.pop();
        }
        if frames.len() >= 256 {
            frames.remove(0);
        }
        frames.push(Frame { func, c_sp: c_sp(), s });
    }
}

// ------------------------------------------------------------ C declarations

/// A C type as written in the source, with what VERA64 needs to show a value.
#[derive(Clone, Debug, PartialEq)]
pub struct CType {
    pub text: String,
    /// size in bytes, if known
    pub size: Option<usize>,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Int { bytes: usize, signed: bool, chr: bool },
    Float,
    /// a pointer, to this type
    Ptr(Box<CType>),
    Array { elem: Box<CType>, n: usize },
    /// a struct or union; cc65 lays members out with no padding
    Struct { fields: Vec<Field>, union: bool },
    /// an enum (an int in cc65), with its constants
    Enum { names: Vec<(String, i64)> },
    /// a function (what a function pointer points at)
    Func,
    Other,
}

/// A member of a struct or union.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub offs: usize,
    pub ty: CType,
    /// a bit-field: (first bit, width), counted from bit 0 of the byte at `offs`
    pub bits: Option<(u32, u32)>,
}

/// What the sources define: typedefs, struct/union/enum tags, enum constants
/// and `#define NAME number` constants (for array sizes).
#[derive(Clone, Debug, Default)]
pub struct Types {
    pub typedefs: HashMap<String, CType>,
    pub tags: HashMap<String, CType>,
    pub consts: HashMap<String, i64>,
}

impl Types {
    /// Read every file-scope typedef, tag definition, enum and #define in a source file.
    pub fn scan(&mut self, lines: &[String]) {
        for l in lines {
            let t = l.trim_start();
            if let Some(r) = t.strip_prefix('#').map(str::trim_start).and_then(|r| r.strip_prefix("define")) {
                // #define NAME expr (not a macro with parameters): the rest of the line, comments dropped
                let r = r.trim_start();
                let n: String = r.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                let rest = &r[n.len()..];
                if is_ident(&n) && !rest.starts_with('(') {
                    if let Some(x) = eval_expr(&tokens(rest), self) {
                        self.consts.insert(n, x);
                    }
                }
            }
        }
        let toks = tokens(&lines.join("\n"));
        for st in statements(&toks) {
            if st.first().map(|s| s.as_str()) == Some("typedef") {
                if let Some((_, ds)) = decl_parts(&st[1..], self) {
                    for (n, ty, _) in ds {
                        self.typedefs.insert(n, ty);
                    }
                }
            } else if st.iter().any(|t| t == "struct" || t == "union" || t == "enum") {
                // a definition (perhaps with variables): decl_parts registers the tags
                let _ = decl_parts(&st, self);
            }
        }
    }

    /// A struct or union known only by its tag (a pointer declared before the
    /// definition, or a definition in another file): its full type, if known.
    pub fn resolve<'a>(&'a self, ty: &'a CType) -> &'a CType {
        if let Kind::Other = ty.kind {
            let w: Vec<&str> = ty.text.split_whitespace().filter(|w| !QUALIFIERS.contains(w)).collect();
            if w.len() == 2 && (w[0] == "struct" || w[0] == "union" || w[0] == "enum") {
                if let Some(t) = self.tags.get(&format!("{} {}", w[0], w[1])) {
                    return t;
                }
            }
            if w.len() == 1 {
                if let Some(t) = self.typedefs.get(w[0]) {
                    return t;
                }
            }
        }
        ty
    }
}

/// File-scope statements: split at `;` outside braces, function bodies dropped.
fn statements(toks: &[String]) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut st: Vec<String> = Vec::new();
    let mut d = 0;
    let mut i = 0;
    while i < toks.len() {
        let t = toks[i].as_str();
        match t {
            "{" => {
                // a function body: `) {` (or `) const {`) at file scope, not an initializer or a struct body
                if d == 0 && st.last().map(|s| s.as_str()) == Some(")") && !st.iter().any(|x| x == "=") {
                    let mut k = i;
                    let mut dd = 0;
                    while k < toks.len() {
                        if toks[k] == "{" {
                            dd += 1;
                        } else if toks[k] == "}" {
                            dd -= 1;
                            if dd == 0 {
                                break;
                            }
                        }
                        k += 1;
                    }
                    st.clear();
                    i = k + 1;
                    continue;
                }
                d += 1;
                st.push(toks[i].clone());
            }
            "}" => {
                d -= 1;
                st.push(toks[i].clone());
            }
            ";" if d == 0 => out.push(std::mem::take(&mut st)),
            _ => st.push(toks[i].clone()),
        }
        i += 1;
    }
    out
}

fn tokens(src: &str) -> Vec<String> {
    let b = src.as_bytes();
    let mut t = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') || c == b'#' {
            while i < b.len() && b[i] != b'\n' {
                // a preprocessor line continued with a backslash
                if b[i] == b'\\' && b.get(i + 1) == Some(&b'\n') {
                    i += 1;
                }
                i += 1;
            }
        } else if c == b'"' || c == b'\'' {
            let q = c;
            i += 1;
            while i < b.len() && b[i] != q {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i += 1;
            t.push("\"\"".into());
        } else if c == b'-' && b.get(i + 1) == Some(&b'>') {
            t.push("->".into());
            i += 2;
        } else if c.is_ascii_alphanumeric() || c == b'_' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            t.push(src[s..i].to_string());
        } else if c.is_ascii_whitespace() {
            i += 1;
        } else {
            t.push((c as char).to_string());
            i += 1;
        }
    }
    t
}

const QUALIFIERS: &[&str] = &["const", "volatile", "static", "register", "auto", "extern", "__near__", "__far__", "__fastcall__", "__cdecl__", "__zp__", "__zeropage__"];
const BASE: &[&str] = &["unsigned", "signed", "char", "short", "int", "long", "float", "double", "void", "_Bool"];
const NOT_TYPES: &[&str] = &["return", "if", "else", "for", "while", "do", "switch", "case", "goto", "break", "continue", "default", "sizeof", "typedef"];

fn base_type(words: &[String], types: &Types) -> CType {
    let w: Vec<&str> = words.iter().map(|s| s.as_str()).filter(|s| !QUALIFIERS.contains(s)).collect();
    let text = w.join(" ");
    if let Some(t) = w.first().and_then(|n| types.typedefs.get(*n)) {
        if w.len() == 1 {
            return CType { text, ..t.clone() };
        }
    }
    let has = |k: &str| w.contains(&k);
    let int = |bytes: usize, signed: bool, chr: bool| CType { text: text.clone(), size: Some(bytes), kind: Kind::Int { bytes, signed, chr } };
    if (has("struct") || has("union") || has("enum")) && w.len() >= 2 {
        if let Some(t) = types.tags.get(&format!("{} {}", w[0], w[1])) {
            return CType { text, ..t.clone() };
        }
        if has("enum") {
            return CType { text, size: Some(2), kind: Kind::Enum { names: vec![] } };
        }
        // not defined (yet): a pointer to it still works, resolved when followed
        return CType { text, size: None, kind: Kind::Other };
    }
    if has("float") || has("double") {
        return CType { text, size: Some(4), kind: Kind::Float };
    }
    if has("char") {
        // cc65's plain char is unsigned
        return int(1, has("signed"), true);
    }
    if has("_Bool") {
        return int(1, false, false);
    }
    if has("long") {
        return int(4, !has("unsigned"), false);
    }
    if has("short") || has("int") || has("unsigned") || has("signed") {
        return int(2, !has("unsigned"), false);
    }
    if has("void") {
        return CType { text, size: None, kind: Kind::Other };
    }
    match w.first().copied() {
        Some("uint8_t") | Some("u8") | Some("BYTE") | Some("byte") | Some("bool") => int(1, false, false),
        Some("int8_t") | Some("i8") | Some("s8") => int(1, true, false),
        Some("uint16_t") | Some("u16") | Some("WORD") | Some("word") | Some("size_t") => int(2, false, false),
        Some("int16_t") | Some("i16") | Some("s16") => int(2, true, false),
        Some("uint32_t") | Some("u32") | Some("DWORD") => int(4, false, false),
        Some("int32_t") | Some("i32") | Some("s32") => int(4, true, false),
        Some("va_list") => {
            // cc65: unsigned char *
            let to = CType { text: "unsigned char".into(), size: Some(1), kind: Kind::Int { bytes: 1, signed: false, chr: false } };
            CType { text, size: Some(2), kind: Kind::Ptr(Box::new(to)) }
        }
        _ => CType { text, size: None, kind: Kind::Other },
    }
}

/// A constant expression: numbers, enum constants, #defines, + - * / % << >> and parentheses.
fn eval_expr(t: &[String], types: &Types) -> Option<i64> {
    fn num(s: &str) -> Option<i64> {
        let s = s.trim_end_matches(['u', 'U', 'l', 'L']);
        if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
            return i64::from_str_radix(h, 16).ok();
        }
        if s.len() > 1 && s.starts_with('0') {
            return i64::from_str_radix(&s[1..], 8).ok();
        }
        s.parse().ok()
    }
    struct P<'a> {
        t: &'a [String],
        i: usize,
        ty: &'a Types,
    }
    impl P<'_> {
        fn peek(&self) -> Option<&str> {
            self.t.get(self.i).map(|s| s.as_str())
        }
        fn atom(&mut self) -> Option<i64> {
            let s = self.peek()?.to_string();
            self.i += 1;
            match s.as_str() {
                "(" => {
                    let v = self.add()?;
                    (self.peek() == Some(")")).then(|| self.i += 1)?;
                    Some(v)
                }
                "-" => self.atom().map(|v| -v),
                "+" => self.atom(),
                "~" => self.atom().map(|v| !v),
                _ => num(&s).or_else(|| self.ty.consts.get(&s).copied()),
            }
        }
        fn mul(&mut self) -> Option<i64> {
            let mut v = self.atom()?;
            while let Some(o) = self.peek() {
                let o = o.to_string();
                if !matches!(o.as_str(), "*" | "/" | "%") {
                    break;
                }
                self.i += 1;
                let r = self.atom()?;
                v = match o.as_str() {
                    "*" => v.wrapping_mul(r),
                    "/" => v.checked_div(r)?,
                    _ => v.checked_rem(r)?,
                };
            }
            Some(v)
        }
        fn add(&mut self) -> Option<i64> {
            let mut v = self.mul()?;
            loop {
                match self.peek() {
                    Some("+") => {
                        self.i += 1;
                        v = v.wrapping_add(self.mul()?);
                    }
                    Some("-") => {
                        self.i += 1;
                        v = v.wrapping_sub(self.mul()?);
                    }
                    Some("<") if self.t.get(self.i + 1).map(|s| s.as_str()) == Some("<") => {
                        self.i += 2;
                        v = v.checked_shl(self.mul()? as u32)?;
                    }
                    Some(">") if self.t.get(self.i + 1).map(|s| s.as_str()) == Some(">") => {
                        self.i += 2;
                        v = v.checked_shr(self.mul()? as u32)?;
                    }
                    _ => return Some(v),
                }
            }
        }
    }
    let mut p = P { t, i: 0, ty: types };
    let v = p.add()?;
    (p.i == t.len()).then_some(v)
}

/// The members of a struct or union body, laid out as cc65 does: no padding;
/// bit-fields from bit 0 up in units of their type's size (an int's 16 bits),
/// a field that doesn't fit in the unit's remaining bits starting the next
/// byte after the bits used, and the unit taking only the bytes it uses.
fn members(body: &[String], union: bool, types: &mut Types) -> (Vec<Field>, usize) {
    let mut fields = Vec::new();
    let mut offs = 0usize; // next free byte (struct)
    let mut size = 0usize;
    // the open bit-field unit: (its first byte, its size in bits, bits used)
    let mut unit: Option<(usize, u32, u32)> = None;
    let mut d = 0;
    let mut st: Vec<String> = Vec::new();
    let mut stmts = Vec::new();
    for t in body {
        match t.as_str() {
            "{" | "(" | "[" => d += 1,
            "}" | ")" | "]" => d -= 1,
            ";" if d == 0 => {
                stmts.push(std::mem::take(&mut st));
                continue;
            }
            _ => {}
        }
        st.push(t.clone());
    }
    let close = |unit: &mut Option<(usize, u32, u32)>, offs: &mut usize| {
        if let Some((b, _, used)) = unit.take() {
            *offs = b + used.div_ceil(8) as usize;
        }
    };
    for s in stmts {
        let Some((base, ds)) = decl_parts(&s, types) else { continue };
        let ds = if ds.is_empty() {
            // an anonymous struct or union member: its members are this one's
            match &base.kind {
                Kind::Struct { .. } => vec![(String::new(), base.clone(), None)],
                _ => continue,
            }
        } else {
            ds
        };
        for (name, ty, width) in ds {
            let at;
            let mut bits = None;
            if let Some(w) = width {
                let ubits = (ty.size.unwrap_or(2) * 8) as u32;
                if union {
                    at = 0;
                    bits = Some((0, w));
                    size = size.max(w.div_ceil(8) as usize);
                } else {
                    if w == 0 {
                        close(&mut unit, &mut offs);
                        continue;
                    }
                    match unit {
                        Some((b, ub, used)) if used + w <= ub => {
                            bits = Some((used, w));
                            unit = Some((b, ub, used + w));
                            at = b;
                        }
                        _ => {
                            close(&mut unit, &mut offs);
                            unit = Some((offs, ubits, w));
                            bits = Some((0, w));
                            at = offs;
                        }
                    }
                    let (b, _, used) = unit.unwrap();
                    size = size.max(b + used.div_ceil(8) as usize);
                }
            } else {
                if !union {
                    close(&mut unit, &mut offs);
                }
                at = if union { 0 } else { offs };
                let n = ty.size.unwrap_or(0);
                if union {
                    size = size.max(n);
                } else {
                    offs += n;
                    size = size.max(offs);
                }
            }
            if name.is_empty() {
                if let Kind::Struct { fields: inner, .. } = &ty.kind {
                    for f in inner {
                        fields.push(Field { offs: f.offs + at, ..f.clone() });
                    }
                }
            } else {
                fields.push(Field { name, offs: at, ty, bits });
            }
        }
    }
    if !union {
        close(&mut unit, &mut offs);
        size = size.max(offs);
    }
    (fields, size)
}

/// Parse one declaration statement (or parameter, or struct member): its base
/// type and its declarators as (name, type, bit-field width). A struct, union
/// or enum defined here is registered in `types`.
fn decl_parts(t: &[String], types: &mut Types) -> Option<(CType, Vec<(String, CType, Option<u32>)>)> {
    let first = t.first()?;
    if NOT_TYPES.contains(&first.as_str()) {
        return None;
    }
    let mut i = 0;
    let mut words = Vec::new();
    let mut defined: Option<CType> = None;
    while i < t.len() {
        let w = t[i].as_str();
        if QUALIFIERS.contains(&w) || BASE.contains(&w) {
            words.push(t[i].clone());
            i += 1;
        } else if (w == "struct" || w == "union" || w == "enum") && i + 1 < t.len() {
            let kw = w.to_string();
            i += 1;
            let tag = if is_ident(&t[i]) {
                i += 1;
                Some(t[i - 1].clone())
            } else {
                None
            };
            let text = format!("{} {}", kw, tag.clone().unwrap_or_else(|| "{…}".into()));
            words.push(kw.clone());
            words.push(tag.clone().unwrap_or_else(|| "{…}".into()));
            if t.get(i).map(|s| s.as_str()) == Some("{") {
                let mut d = 0;
                let mut k = i;
                while k < t.len() {
                    if t[k] == "{" {
                        d += 1;
                    } else if t[k] == "}" {
                        d -= 1;
                        if d == 0 {
                            break;
                        }
                    }
                    k += 1;
                }
                let body = &t[i + 1..k.min(t.len())];
                let ty = if kw == "enum" {
                    let mut names = Vec::new();
                    let mut next = 0i64;
                    for e in body.split(|x| x == ",") {
                        let Some(n) = e.first().filter(|n| is_ident(n)) else { continue };
                        if e.get(1).map(|s| s.as_str()) == Some("=") {
                            if let Some(v) = eval_expr(&e[2..], types) {
                                next = v;
                            }
                        }
                        types.consts.insert(n.clone(), next);
                        names.push((n.clone(), next));
                        next += 1;
                    }
                    CType { text: text.clone(), size: Some(2), kind: Kind::Enum { names } }
                } else {
                    let (fields, size) = members(body, kw == "union", types);
                    CType { text: text.clone(), size: Some(size), kind: Kind::Struct { fields, union: kw == "union" } }
                };
                if let Some(tg) = &tag {
                    types.tags.insert(format!("{} {}", kw, tg), ty.clone());
                }
                defined = Some(ty);
                i = k + 1;
            }
        } else if words.iter().all(|x| QUALIFIERS.contains(&x.as_str())) && is_ident(w) && t.get(i + 1).is_some_and(|n| is_ident(n) || n == "*" || n == "(") {
            words.push(t[i].clone()); // typedef name
            i += 1;
            break;
        } else {
            break;
        }
    }
    if words.iter().all(|x| QUALIFIERS.contains(&x.as_str())) {
        return None;
    }
    let base = match defined {
        Some(d) => d,
        None => base_type(&words, types),
    };
    // declarators, split at top-level commas
    let mut depth = 0i32;
    let mut cur: Vec<String> = Vec::new();
    let mut parts = Vec::new();
    for tok in &t[i.min(t.len())..] {
        match tok.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            "," if depth == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(tok.clone());
    }
    parts.push(cur);
    let mut out = Vec::new();
    for d in parts {
        let d: Vec<String> = d.into_iter().take_while(|x| x != "=").collect();
        // a bit-field width
        let (d, width) = match d.iter().position(|x| x == ":") {
            Some(p) => (d[..p].to_vec(), eval_expr(&d[p + 1..], types).map(|w| w as u32)),
            None => (d, None),
        };
        let stars = d.iter().take_while(|x| *x == "*" || QUALIFIERS.contains(&x.as_str())).filter(|x| *x == "*").count();
        let rest: Vec<String> = d.into_iter().skip_while(|x| *x == "*" || QUALIFIERS.contains(&x.as_str())).collect();
        let mut ty = base.clone();
        for _ in 0..stars {
            ty = ptr_to(ty);
        }
        // a function pointer: (*name)(params), or an array of them: (*name[N])(params)
        if rest.first().map(|s| s.as_str()) == Some("(") && rest.get(1).map(|s| s.as_str()) == Some("*") {
            let Some(name) = rest.get(2).filter(|n| is_ident(n)) else { continue };
            let close = rest.iter().position(|x| x == ")").unwrap_or(rest.len());
            let f = CType { text: format!("{} ()", ty.text), size: None, kind: Kind::Func };
            let mut p = CType { text: format!("{} (*)()", ty.text), size: Some(2), kind: Kind::Ptr(Box::new(f)) };
            let mut dims = Vec::new();
            let mut j = 3;
            while j < close && rest.get(j).map(|s| s.as_str()) == Some("[") {
                let k = rest[j..].iter().position(|x| x == "]").map(|q| q + j).unwrap_or(rest.len());
                dims.push(eval_expr(&rest[j + 1..k], types).map(|v| v as usize));
                j = k + 1;
            }
            for dim in dims.into_iter().rev() {
                p = array_of(p, dim.unwrap_or(0));
            }
            out.push((name.clone(), p, width));
            continue;
        }
        let Some(name) = rest.first().filter(|n| is_ident(n)) else { continue };
        if rest.get(1).map(|s| s.as_str()) == Some("(") {
            continue; // a function prototype
        }
        // array dimensions, innermost last
        let mut dims = Vec::new();
        let mut j = 1;
        while rest.get(j).map(|s| s.as_str()) == Some("[") {
            let k = rest[j..].iter().position(|x| x == "]").map(|p| p + j).unwrap_or(rest.len());
            dims.push(eval_expr(&rest[j + 1..k], types).map(|v| v as usize));
            j = k + 1;
        }
        for dim in dims.into_iter().rev() {
            ty = array_of(ty, dim.unwrap_or(0));
        }
        out.push((name.clone(), ty, width));
    }
    Some((base, out))
}

fn ptr_to(ty: CType) -> CType {
    let text = if ty.text.ends_with('*') { format!("{}*", ty.text) } else { format!("{} *", ty.text) };
    CType { text, size: Some(2), kind: Kind::Ptr(Box::new(ty)) }
}

fn array_of(ty: CType, n: usize) -> CType {
    let text = format!("{}[{}]", ty.text, if n > 0 { n.to_string() } else { String::new() });
    CType { text, size: ty.size.map(|s| s * n).filter(|_| n > 0), kind: Kind::Array { elem: Box::new(ty), n } }
}

/// Parse "type decl, decl" tokens (one declaration statement or parameter) into (name, type).
fn declaration(t: &[String], types: &mut Types) -> Vec<(String, CType)> {
    decl_parts(t, types).map(|(_, ds)| ds.into_iter().map(|(n, t, _)| (n, t)).collect()).unwrap_or_default()
}

fn is_ident(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// What a function's source says about its variables.
#[derive(Clone, Debug, Default)]
pub struct FnDecl {
    pub params: Vec<(String, CType)>,
    pub locals: HashMap<String, CType>,
    /// the `static` locals, in the order they are declared (cc65 numbers their labels in this order)
    pub statics: Vec<(String, CType)>,
    /// arguments all pushed by the caller (variadic or __cdecl__)
    pub cdecl: bool,
    pub found: bool,
}

/// Read the declarations of function `name` from its source file, with the
/// types the sources define.
pub fn read_decls(lines: &[String], name: &str, types: &Types) -> FnDecl {
    let mut types = types.clone();
    let text = lines.join("\n");
    let toks = tokens(&text);
    // the function definition: NAME ( ... ) {
    let mut best = None;
    let mut i = 0;
    while i + 1 < toks.len() {
        if toks[i] == name && toks[i + 1] == "(" {
            let mut d = 0;
            let mut k = i + 1;
            while k < toks.len() {
                if toks[k] == "(" {
                    d += 1;
                } else if toks[k] == ")" {
                    d -= 1;
                    if d == 0 {
                        break;
                    }
                }
                k += 1;
            }
            if toks.get(k + 1).map(|s| s.as_str()) == Some("{") {
                best = Some((i, k));
            }
        }
        i += 1;
    }
    let Some((ni, close)) = best else { return FnDecl::default() };
    let mut fd = FnDecl { found: true, ..Default::default() };
    // header words before the name
    let mut h = ni;
    while h > 0 && !matches!(toks[h - 1].as_str(), ";" | "}" | "{") {
        h -= 1;
    }
    if toks[h..ni].iter().any(|t| t == "__cdecl__") {
        fd.cdecl = true;
    }
    // parameters
    let ptoks = &toks[ni + 2..close];
    let mut depth = 0;
    let mut cur = Vec::new();
    let mut plist = Vec::new();
    for t in ptoks {
        match t.as_str() {
            "(" | "[" => depth += 1,
            ")" | "]" => depth -= 1,
            "," if depth == 0 => {
                plist.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(t.clone());
    }
    plist.push(cur);
    for p in plist {
        if p.iter().any(|t| t == ".") {
            fd.cdecl = true; // ... : variadic
            continue;
        }
        if p.len() == 1 && p[0] == "void" || p.is_empty() {
            continue;
        }
        // an array parameter is a pointer
        for (n, t) in declaration(&p, &mut types) {
            let t = match t.kind {
                Kind::Array { elem, .. } => ptr_to(*elem),
                _ => t,
            };
            fd.params.push((n, t));
        }
    }
    // body: declarations up to the matching brace (a struct defined in the body included)
    let mut d = 0;
    let mut k = close + 1;
    let mut st: Vec<String> = Vec::new();
    let mut inner = 0; // braces inside the statement being collected (a struct body)
    while k < toks.len() {
        let t = &toks[k];
        match t.as_str() {
            // a struct body or an initializer: part of the statement
            "{" if inner > 0
                || st.last().is_some_and(|x| x == "=" || x == "struct" || x == "union" || x == "enum")
                || st.len() >= 2 && matches!(st[st.len() - 2].as_str(), "struct" | "union" | "enum") =>
            {
                inner += 1;
                st.push(t.clone());
            }
            "}" if inner > 0 => {
                inner -= 1;
                st.push(t.clone());
            }
            "{" => {
                d += 1;
                st.clear();
            }
            "}" => {
                d -= 1;
                st.clear();
                if d == 0 {
                    break;
                }
            }
            ";" if inner == 0 => {
                let is_static = st.first().is_some_and(|f| f == "static");
                if st.first().map(|s| s.as_str()) == Some("typedef") {
                    if let Some((_, ds)) = decl_parts(&st[1..], &mut types) {
                        for (n, ty, _) in ds {
                            types.typedefs.insert(n, ty);
                        }
                    }
                } else {
                    for (n, ty) in declaration(&st, &mut types) {
                        if is_static {
                            fd.statics.push((n.clone(), ty.clone()));
                        }
                        fd.locals.entry(n).or_insert(ty);
                    }
                }
                st.clear();
            }
            "(" if st.first().is_some_and(|f| f == "for") && st.len() == 1 => {
                st.clear(); // for (int i = 0; ...
            }
            _ => st.push(t.clone()),
        }
        k += 1;
    }
    fd
}

/// Variables declared at file scope (globals and file statics).
pub fn read_globals(lines: &[String], types: &Types) -> HashMap<String, CType> {
    let mut types = types.clone();
    let toks = tokens(&lines.join("\n"));
    let mut out = HashMap::new();
    for st in statements(&toks) {
        if st.first().map(|s| s.as_str()) == Some("typedef") {
            if let Some((_, ds)) = decl_parts(&st[1..], &mut types) {
                for (n, ty, _) in ds {
                    types.typedefs.insert(n, ty);
                }
            }
        } else if !st.iter().any(|x| x == "extern") {
            for (n, ty) in declaration(&st, &mut types) {
                out.insert(n, ty);
            }
        }
    }
    out
}

// ------------------------------------------------------------------ values

/// A char as cc65's c64 target stores it (PETSCII: "a" is $41, "A" is $C1), back to ASCII.
fn petscii(b: u8) -> Option<char> {
    match b {
        0x20..=0x40 | 0x5b | 0x5d => Some(b as char),
        0x41..=0x5a => Some((b + 0x20) as char),
        0xc1..=0xda => Some((b - 0x80) as char),
        0x61..=0x7a => Some((b - 0x20) as char),
        _ => None,
    }
}

/// Format a value of type `ty` at `addr`.
pub fn value(ty: &CType, addr: u16, peek: &dyn Fn(u16) -> u8, types: &Types) -> Value {
    value_d(ty, addr, None, peek, types, 0)
}

/// ... or of a bit-field (first bit, width) at `addr`.
pub fn value_bits(ty: &CType, addr: u16, bits: Option<(u32, u32)>, peek: &dyn Fn(u16) -> u8, types: &Types) -> Value {
    value_d(ty, addr, bits, peek, types, 0)
}

fn int_text(v: i64, chr: bool, bytes: usize) -> String {
    match (chr, bytes, petscii(v as u8)) {
        (true, 1, Some(c)) => format!("{} '{}'", v, c),
        _ => v.to_string(),
    }
}

fn value_d(ty: &CType, addr: u16, bits: Option<(u32, u32)>, peek: &dyn Fn(u16) -> u8, types: &Types, depth: usize) -> Value {
    let ty = types.resolve(ty);
    let rd = |n: usize| -> u64 { (0..n).fold(0u64, |a, i| a | (peek(addr.wrapping_add(i as u16)) as u64) << (8 * i)) };
    if let Some((first, width)) = bits {
        let raw = rd(((first + width).div_ceil(8)) as usize) >> first & ((1u64 << width) - 1);
        let signed = matches!(ty.kind, Kind::Int { signed: true, .. } | Kind::Enum { .. });
        let v = if signed && width < 64 && raw >> (width - 1) & 1 == 1 { raw as i64 - (1i64 << width) } else { raw as i64 };
        if let Kind::Enum { names } = &ty.kind {
            if let Some((n, _)) = names.iter().find(|(_, x)| *x == v) {
                return json!({"value": v, "text": format!("{} ({})", n, v)});
            }
        }
        return json!({"value": v, "text": v.to_string()});
    }
    match &ty.kind {
        Kind::Int { bytes, signed, chr } => {
            let raw = rd(*bytes);
            let v: i64 = if *signed { (raw << (64 - 8 * bytes)) as i64 >> (64 - 8 * bytes) } else { raw as i64 };
            json!({"value": v, "text": int_text(v, *chr, *bytes)})
        }
        Kind::Enum { names } => {
            let v = rd(2) as u16 as i16 as i64;
            match names.iter().find(|(_, x)| *x == v) {
                Some((n, _)) => json!({"value": v, "text": format!("{} ({})", n, v)}),
                None => json!({"value": v, "text": v.to_string()}),
            }
        }
        Kind::Ptr(to) => {
            let p = rd(2) as u16;
            let to = types.resolve(to);
            // a char pointer: the text it points at, when it is text
            if matches!(to.kind, Kind::Int { bytes: 1, chr: true, .. }) && to.text.contains("char") && p != 0 {
                let bytes: Vec<u8> = (0..40u16).map(|i| peek(p.wrapping_add(i))).collect();
                let len = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
                if len > 0 && bytes[..len].iter().all(|&b| petscii(b).is_some()) {
                    let s: String = bytes[..len].iter().filter_map(|&b| petscii(b)).collect();
                    return json!({"value": p, "text": format!("${:04X} \"{}\"{}", p, s, if len == 40 { "…" } else { "" })});
                }
            }
            let mut text = if p == 0 { "NULL".to_string() } else { format!("${:04X}", p) };
            // a pointer to a struct: what it points at, one level deep
            if p != 0 && depth == 0 && matches!(to.kind, Kind::Struct { .. }) {
                text = format!("{} → {}", text, value_d(to, p, None, peek, types, depth + 2)["text"].as_str().unwrap_or(""));
            }
            json!({"value": p, "text": text})
        }
        Kind::Float => {
            let raw = rd(4);
            json!({"value": Value::Null, "text": format!("float bytes ${:08X}", raw)})
        }
        Kind::Array { elem, n } => {
            let elem = types.resolve(elem);
            let es = elem.size.unwrap_or(1).max(1);
            let shown = (*n).min(if depth > 0 { 8 } else { 16 });
            if matches!(elem.kind, Kind::Int { bytes: 1, chr: true, .. }) && elem.text.contains("char") {
                // char arrays holding text: as a string up to the first 0 (PETSCII, as cc65's c64 target writes it)
                let bytes: Vec<u8> = (0..(*n).min(64)).map(|i| peek(addr.wrapping_add(i as u16))).collect();
                let len = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
                if len > 0 && bytes[..len].iter().all(|&b| petscii(b).is_some()) {
                    let s: String = bytes[..len].iter().filter_map(|&b| petscii(b)).collect();
                    return json!({"value": bytes, "text": format!("\"{}\"", s)});
                }
            }
            let items: Vec<Value> = (0..shown).map(|i| value_d(elem, addr.wrapping_add((i * es) as u16), None, peek, types, depth + 1)).collect();
            let plain = matches!(elem.kind, Kind::Int { .. });
            let text = format!(
                "{{{}{}}}",
                items.iter().map(|v| if plain { v["value"].to_string() } else { v["text"].as_str().unwrap_or("").to_string() }).collect::<Vec<_>>().join(", "),
                if *n > shown { ", …" } else { "" }
            );
            json!({"value": items.iter().map(|v| v["value"].clone()).collect::<Vec<_>>(), "text": text})
        }
        Kind::Struct { fields, .. } => {
            if depth > 3 {
                return json!({"value": Value::Null, "text": "{…}"});
            }
            let mut obj = serde_json::Map::new();
            let mut parts = Vec::new();
            for f in fields {
                let v = value_d(&f.ty, addr.wrapping_add(f.offs as u16), f.bits, peek, types, depth + 1);
                parts.push(format!("{} = {}", f.name, v["text"].as_str().unwrap_or("")));
                obj.insert(f.name.clone(), v["value"].clone());
            }
            json!({"value": Value::Object(obj), "text": format!("{{{}}}", parts.join(", "))})
        }
        Kind::Func => json!({"value": Value::Null, "text": "(function)"}),
        Kind::Other => {
            let n = ty.size.unwrap_or(8).min(16);
            let bytes: Vec<u8> = (0..n).map(|i| peek(addr.wrapping_add(i as u16))).collect();
            json!({"value": Value::Null, "text": bytes.iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(" ") + " (bytes; type not known)"})
        }
    }
}

// ------------------------------------------------------------------ paths

/// One step of a C lvalue path: `.m`, `->m`, `[i]`, or a leading `*`.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Field(String),
    Arrow(String),
    Index(i64),
    Deref,
}

/// Split `*p`, `party[2].name`, `p->next->hp` into the variable's name and the steps after it.
pub fn parse_path(expr: &str, types: &Types) -> Result<(String, Vec<Step>), String> {
    let t = tokens(expr);
    let (name, steps, i) = path_at(&t, 0, expr, types)?;
    if i < t.len() {
        return Err(format!("{:?}: unexpected {:?}", expr, t[i]));
    }
    Ok((name, steps))
}

/// A path from token `i`: `*`s, then a name or a (path) in brackets, then
/// postfix steps; C's precedence: `*p->x` is `*(p->x)`, `(*p).x` follows `p` first.
fn path_at(t: &[String], mut i: usize, expr: &str, types: &Types) -> Result<(String, Vec<Step>, usize), String> {
    let mut derefs = 0;
    while t.get(i).map(|s| s.as_str()) == Some("*") {
        derefs += 1;
        i += 1;
    }
    let (name, mut steps) = if t.get(i).map(|s| s.as_str()) == Some("(") {
        let (n, st, j) = path_at(t, i + 1, expr, types)?;
        if t.get(j).map(|s| s.as_str()) != Some(")") {
            return Err(format!("{:?}: no )", expr));
        }
        i = j + 1;
        (n, st)
    } else {
        let n = t.get(i).filter(|n| is_ident(n)).ok_or(format!("{:?}: expected a variable name", expr))?.clone();
        i += 1;
        (n, Vec::new())
    };
    while i < t.len() {
        match t[i].as_str() {
            "." | "->" => {
                let m = t.get(i + 1).filter(|n| is_ident(n)).ok_or(format!("{:?}: a member name after {}", expr, t[i]))?;
                steps.push(if t[i] == "." { Step::Field(m.clone()) } else { Step::Arrow(m.clone()) });
                i += 2;
            }
            "[" => {
                let k = t[i..].iter().position(|x| x == "]").map(|p| p + i).ok_or(format!("{:?}: no ]", expr))?;
                let n = eval_expr(&t[i + 1..k], types).ok_or(format!("{:?}: the index must be a number", expr))?;
                steps.push(Step::Index(n));
                i = k + 1;
            }
            _ => break,
        }
    }
    for _ in 0..derefs {
        steps.push(Step::Deref);
    }
    Ok((name, steps, i))
}

/// Follow `steps` from a value of type `ty` at `addr`: the type, address and
/// (for a bit-field) bits it ends at.
pub fn walk(ty: &CType, addr: u16, steps: &[Step], peek: &dyn Fn(u16) -> u8, types: &Types) -> Result<(CType, u16, Option<(u32, u32)>), String> {
    let mut ty = types.resolve(ty).clone();
    let mut addr = addr;
    let mut bits = None;
    let rd2 = |a: u16| peek(a) as u16 | (peek(a.wrapping_add(1)) as u16) << 8;
    for s in steps {
        if bits.is_some() {
            return Err("a bit-field has no members".into());
        }
        match s {
            Step::Field(m) | Step::Arrow(m) => {
                if let Step::Arrow(_) = s {
                    let Kind::Ptr(to) = &ty.kind else { return Err(format!("->{}: {} is not a pointer", m, ty.text)) };
                    let p = rd2(addr);
                    if p == 0 {
                        return Err(format!("->{}: the pointer is NULL", m));
                    }
                    let to = types.resolve(to).clone();
                    ty = to;
                    addr = p;
                }
                let Kind::Struct { fields, .. } = &ty.kind else {
                    return Err(format!(".{}: {} is not a struct or union{}", m, ty.text, if matches!(ty.kind, Kind::Other) { " (its definition wasn't found in the sources)" } else { "" }));
                };
                let f = fields.iter().find(|f| f.name == *m).ok_or(format!("{} has no member {} (it has {})", ty.text, m, fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ")))?.clone();
                addr = addr.wrapping_add(f.offs as u16);
                bits = f.bits;
                ty = types.resolve(&f.ty).clone();
            }
            Step::Index(i) => match &ty.kind {
                Kind::Array { elem, .. } => {
                    let e = types.resolve(elem).clone();
                    addr = addr.wrapping_add((*i as i64 * e.size.unwrap_or(1) as i64) as u16);
                    ty = e;
                }
                Kind::Ptr(to) => {
                    let e = types.resolve(to).clone();
                    addr = rd2(addr).wrapping_add((*i as i64 * e.size.unwrap_or(1) as i64) as u16);
                    ty = e;
                }
                _ => return Err(format!("[{}]: {} is not an array or pointer", i, ty.text)),
            },
            Step::Deref => match &ty.kind {
                Kind::Ptr(to) => {
                    addr = rd2(addr);
                    ty = types.resolve(to).clone();
                }
                _ => return Err(format!("*: {} is not a pointer", ty.text)),
            },
        }
    }
    Ok((ty, addr, bits))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(|l| l.to_string()).collect()
    }

    #[test]
    fn layout() {
        let mut t = Types::default();
        t.scan(&lines(
            "#define N 3\nstruct bf { unsigned a:3; unsigned b:5; unsigned c:4; unsigned char d; };\n\
             struct bf2 { unsigned char x; unsigned a:3; unsigned b:7; unsigned c:9; };\n\
             typedef struct { int x, y; } point;\n\
             struct node { int v; struct node *next; char tag[N + 1]; union { int i; unsigned char b[3]; } u; };\n\
             enum dir { UP, DOWN = 5, LEFT };",
        ));
        let sz = |k: &str| t.tags[k].size;
        assert_eq!(sz("struct bf"), Some(3));
        assert_eq!(sz("struct bf2"), Some(5));
        assert_eq!(t.typedefs["point"].size, Some(4));
        assert_eq!(sz("struct node"), Some(2 + 2 + 4 + 3));
        assert_eq!(t.consts["LEFT"], 6);
        let Kind::Struct { fields, .. } = &t.tags["struct bf2"].kind else { panic!() };
        assert_eq!((fields[3].offs, fields[3].bits), (3, Some((0, 9))));
        let (n, s) = parse_path("p->next->tag[2]", &t).unwrap();
        assert_eq!(n, "p");
        assert_eq!(s, vec![Step::Arrow("next".into()), Step::Arrow("tag".into()), Step::Index(2)]);
        let (_, s) = parse_path("(*p).v", &t).unwrap();
        assert_eq!(s, vec![Step::Deref, Step::Field("v".into())]);
        let (_, s) = parse_path("*p->next", &t).unwrap();
        assert_eq!(s, vec![Step::Arrow("next".into()), Step::Deref]);
    }
}
