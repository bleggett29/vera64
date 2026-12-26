// (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team.
// GPL-3.0-or-later.
//
//! `vera64 ctl`: drive a running VERA64 from a shell, one command per call
//! (or a batch). It talks to `vera64 serve` (JSON lines, 127.0.0.1:6510) by
//! default, or with --mcp to an MCP endpoint over HTTP (`vera64 mcp --http`
//! or the GUI's --mcp, 127.0.0.1:6464/mcp), so the same commands work on a
//! headless server and on the machine you're watching in the GUI.

use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;

pub const USAGE: &str = "\
usage: vera64 ctl [--port N | --mcp [HOST:PORT]] [--token T] [--json] COMMAND [ARGS]

  target   default: vera64 serve on 127.0.0.1:6510 (--port, or $VERA64_PORT)
           --mcp: an MCP endpoint, default 127.0.0.1:6464 (vera64 mcp --http,
           vera64-gui --mcp); or $VERA64_MCP=HOST:PORT. --token T (or
           $VERA64_TOKEN) sends 'Authorization: Bearer T'
  --json   print the reply as JSON instead of text

  regs                      CPU registers, clock, raster
  peek ADDR [LEN]           hex dump (LEN default 64); ADDR: $hex, 0xhex, decimal or a symbol
  poke ADDR BYTE...         write RAM (bytes in hex; --io writes through the I/O map)
  dis [ADDR] [N]            disassemble (default at PC, 12 lines)
  screen                    the text screen
  shot FILE [SCALE]         save a screenshot (PNG)
  type TEXT                 type on the keyboard (\\r RETURN, \\n, \\\\, \\xNN PETSCII)
  paste TEXT                the same through the keyboard buffer (faster)
  run [N | Nf | Nc | Ns]    run N frames (default 50), cycles (c) or seconds (s, PAL)
  step [N]                  N instructions, then the next lines
  wait TEXT [FRAMES]        run until TEXT is on the screen (default 3000 frames)
  break ADDR [COND]         add a breakpoint (COND e.g. \"a==$20\")
  breaks                    list breakpoints
  unbreak ID | all          delete one, or all
  reset [soft]              power cycle (soft: reset line only)
  load FILE                 load a PRG into memory
  disk FILE                 insert a .d64/.g64 (1541) or .d81 (1581)
  tape FILE | play | stop | rewind | forward | record | eject | state
  call NAME [KEY=VALUE...]  any server command / MCP tool, e.g. call sid, call mem addr=$d000 len=47
  raw JSON                  send a request as it is, e.g. raw '{\"cmd\":\"vic\"}'
  batch FILE | -            one command per line (# comments), one connection
";

enum Target {
    Serve { port: u16, conn: Option<(BufReader<TcpStream>, TcpStream)> },
    Mcp { host: String, port: u16, path: String, token: Option<String>, id: u64 },
}

impl Target {
    /// Send one request ({"cmd":..} form) and return the reply object.
    fn call(&mut self, req: &Value) -> Result<Value, String> {
        match self {
            Target::Serve { port, conn } => {
                if conn.is_none() {
                    let s = TcpStream::connect(("127.0.0.1", *port))
                        .map_err(|e| format!("can't reach vera64 serve on 127.0.0.1:{} ({}); start it with `vera64 serve --roms DIR --port {}`", port, e, port))?;
                    let r = BufReader::new(s.try_clone().map_err(|e| e.to_string())?);
                    *conn = Some((r, s));
                }
                let (r, w) = conn.as_mut().unwrap();
                writeln!(w, "{}", req).map_err(|e| e.to_string())?;
                let mut line = String::new();
                r.read_line(&mut line).map_err(|e| e.to_string())?;
                if line.is_empty() {
                    return Err("the server closed the connection".into());
                }
                let v: Value = serde_json::from_str(&line).map_err(|e| format!("bad reply: {}", e))?;
                if v["ok"] == json!(false) {
                    return Err(v["error"].as_str().unwrap_or("error").to_string());
                }
                Ok(v)
            }
            Target::Mcp { host, port, path, token, id } => {
                let mut args = req.as_object().cloned().unwrap_or_default();
                let name = args.remove("cmd").and_then(|v| v.as_str().map(|s| s.to_string())).ok_or("missing cmd")?;
                *id += 1;
                let body = json!({"jsonrpc":"2.0","id":*id,"method":"tools/call","params":{"name":name,"arguments":Value::Object(args)}}).to_string();
                let mut s = TcpStream::connect((host.as_str(), *port))
                    .map_err(|e| format!("can't reach the MCP server on {}:{} ({}); start it with `vera64 mcp --roms DIR --http {}:{}` or `vera64-gui --mcp {}:{}`", host, port, e, host, port, host, port))?;
                let auth = token.as_ref().map(|t| format!("Authorization: Bearer {}\r\n", t)).unwrap_or_default();
                write!(s, "POST {} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/json\r\nAccept: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}", path, host, port, auth, body.len(), body)
                    .map_err(|e| e.to_string())?;
                let mut resp = String::new();
                s.read_to_string(&mut resp).map_err(|e| e.to_string())?;
                let (head, body) = resp.split_once("\r\n\r\n").ok_or("bad HTTP reply")?;
                let status = head.lines().next().unwrap_or("");
                if !status.contains(" 200 ") {
                    return Err(format!("MCP server: {} {}", status, body.trim()));
                }
                let v: Value = serde_json::from_str(body).map_err(|e| format!("bad reply: {}", e))?;
                if let Some(e) = v.get("error") {
                    return Err(e["message"].as_str().unwrap_or("error").to_string());
                }
                let res = &v["result"];
                let text = res["content"].as_array().and_then(|c| c.iter().find(|x| x["type"] == "text")).and_then(|x| x["text"].as_str()).unwrap_or("");
                if res["isError"] == json!(true) {
                    return Err(text.to_string());
                }
                // the tools answer with their JSON as text
                Ok(serde_json::from_str(text).unwrap_or_else(|_| json!({"text": text})))
            }
        }
    }
    fn is_mcp(&self) -> bool {
        matches!(self, Target::Mcp { .. })
    }
}

/// \r \n \t \\ \xNN in typed text
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('r') => out.push('\r'),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some('x') => {
                let h: String = it.by_ref().take(2).collect();
                match u8::from_str_radix(&h, 16) {
                    Ok(b) => out.push(b as char),
                    Err(_) => {
                        out.push_str("\\x");
                        out.push_str(&h)
                    }
                }
            }
            Some(o) => {
                out.push('\\');
                out.push(o)
            }
            None => out.push('\\'),
        }
    }
    out
}

/// KEY=VALUE value: true/false/null, numbers ($hex and 0x too stay strings for
/// addresses the server resolves), JSON arrays/objects/strings, else text.
fn value(v: &str) -> Value {
    match v {
        "true" => return json!(true),
        "false" => return json!(false),
        "null" => return Value::Null,
        _ => {}
    }
    if let Ok(n) = v.parse::<u64>() {
        return json!(n);
    }
    if let Ok(n) = v.parse::<i64>() {
        return json!(n);
    }
    if let Ok(f) = v.parse::<f64>() {
        if v.contains('.') {
            return json!(f);
        }
    }
    if v.starts_with('[') || v.starts_with('{') || v.starts_with('"') {
        if let Ok(j) = serde_json::from_str::<Value>(v) {
            return j;
        }
    }
    json!(v)
}

fn num(s: &str) -> Result<u64, String> {
    let t = s.trim();
    let r = if let Some(h) = t.strip_prefix('$').or_else(|| t.strip_prefix("0x")) { u64::from_str_radix(h, 16) } else { t.parse() };
    r.map_err(|_| format!("{:?} isn't a number", s))
}

fn hex2(v: &Value) -> String {
    v.as_u64().map(|x| format!("{:02X}", x)).unwrap_or_else(|| "--".into())
}

fn regs_line(r: &Value) -> String {
    let mut s = format!(
        "PC=${:04X} A=${} X=${} Y=${} SP=${} {} clk {} frame {} raster {} cycle {}",
        r["pc"].as_u64().unwrap_or(0),
        hex2(&r["a"]),
        hex2(&r["x"]),
        hex2(&r["y"]),
        hex2(&r["sp"]),
        r["flags"].as_str().unwrap_or(""),
        r["clk"],
        r["frame"],
        r["raster"],
        r["cycle"]
    );
    if r["jammed"] == json!(true) {
        s.push_str("  JAMMED");
    }
    if let Some(src) = r["src"].as_object() {
        if let (Some(f), Some(l)) = (src.get("file").and_then(|v| v.as_str()), src.get("line")) {
            s.push_str(&format!("  [{}:{}]", f, l));
        }
    }
    s
}

fn dis_lines(v: &Value) -> String {
    let mut out = String::new();
    for l in v["lines"].as_array().into_iter().flatten() {
        let sym = l["sym"].as_str().map(|s| format!("{}:", s)).unwrap_or_default();
        out.push_str(&format!("{:<14}${:04X}  {:<9} {}\n", sym, l["addr"].as_u64().unwrap_or(0), l["bytes"].as_str().unwrap_or(""), l["text"].as_str().unwrap_or("")));
    }
    out
}

fn hexdump(addr: u64, hex: &str) -> String {
    let bytes: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()).collect();
    let mut out = String::new();
    for (i, row) in bytes.chunks(16).enumerate() {
        let a = (addr + i as u64 * 16) & 0xffff;
        let h: Vec<String> = row.iter().map(|b| format!("{:02X}", b)).collect();
        // screen codes and PETSCII both read sensibly through this
        let t: String = row
            .iter()
            .map(|&b| {
                let c = match b {
                    0x01..=0x1a => (b + 0x40) as char, // screen code letters
                    0x20..=0x3f => b as char,
                    0x41..=0x5a => b as char,
                    _ => '.',
                };
                c
            })
            .collect();
        out.push_str(&format!("${:04X}  {:<48} {}\n", a, h.join(" "), t));
    }
    out
}

fn run_reply(v: &Value) -> String {
    let mut s = format!("stopped: {}", v["stop"].as_str().unwrap_or("?"));
    if let Some(d) = v["detail"].as_object() {
        if !d.is_empty() {
            s.push_str(&format!(" {}", Value::Object(d.clone())));
        }
    }
    format!("{}\n{}\n", s, regs_line(&v["regs"]))
}

/// Run one ctl command; the text to print (or the reply as JSON).
fn command(t: &mut Target, w: &[String], as_json: bool) -> Result<String, String> {
    let a = |i: usize| w.get(i).map(|s| s.as_str());
    let need = |i: usize, what: &str| -> Result<&str, String> { w.get(i).map(|s| s.as_str()).ok_or(format!("{}: needs {}", w[0], what)) };
    let out = |v: &Value, text: String| -> String {
        if as_json {
            serde_json::to_string_pretty(v).unwrap_or_default() + "\n"
        } else {
            text
        }
    };
    match w[0].as_str() {
        "regs" | "r" => {
            let v = t.call(&json!({"cmd":"regs"}))?;
            Ok(out(&v, regs_line(&v) + "\n"))
        }
        "peek" | "m" | "mem" => {
            let addr = need(1, "an address")?;
            let len = a(2).map(num).transpose()?.unwrap_or(64);
            let v = t.call(&json!({"cmd":"mem","addr":addr,"len":len}))?;
            let base = v["addr"].as_u64().unwrap_or(0);
            Ok(out(&v, hexdump(base, v["hex"].as_str().unwrap_or(""))))
        }
        "poke" => {
            let addr = need(1, "an address")?;
            let io = w.iter().any(|x| x == "--io");
            let bytes: Vec<&String> = w[2..].iter().filter(|x| *x != "--io").collect();
            if bytes.is_empty() {
                return Err("poke: needs bytes (hex)".into());
            }
            let mut hex = String::new();
            for b in bytes {
                let b = b.trim_start_matches('$').trim_start_matches("0x");
                if b.len() % 2 != 0 || u64::from_str_radix(b, 16).is_err() {
                    return Err(format!("poke: {:?} isn't hex bytes", b));
                }
                hex.push_str(b);
            }
            let v = t.call(&json!({"cmd":"mem_write","addr":addr,"hex":hex,"io":io}))?;
            Ok(out(&v, format!("wrote {} bytes at {}\n", hex.len() / 2, addr)))
        }
        "dis" | "d" | "disasm" => {
            let mut req = json!({"cmd":"disasm","n":a(2).map(num).transpose()?.unwrap_or(12)});
            if let Some(ad) = a(1) {
                req["addr"] = json!(ad);
            } else {
                let r = t.call(&json!({"cmd":"regs"}))?;
                req["addr"] = r["pc"].clone();
            }
            let v = t.call(&req)?;
            Ok(out(&v, dis_lines(&v)))
        }
        "screen" | "s" => {
            let v = t.call(&json!({"cmd":"screen_text"}))?;
            let text: Vec<&str> = v["text"].as_str().unwrap_or("").lines().map(|l| l.trim_end()).collect();
            Ok(out(&v, text.join("\n").trim_end().to_string() + "\n"))
        }
        "shot" => {
            let f = need(1, "a file name")?;
            let p = std::path::absolute(f).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| f.to_string());
            let mut req = json!({"cmd":"screenshot","path":p});
            if let Some(sc) = a(2) {
                req["scale"] = json!(num(sc)?);
            }
            let v = t.call(&req)?;
            Ok(out(&v, format!("saved {}\n", p)))
        }
        "type" | "paste" => {
            let text = unescape(&w[1..].join(" "));
            if text.is_empty() {
                return Err(format!("{}: needs text", w[0]));
            }
            let v = t.call(&json!({"cmd":w[0],"text":text}))?;
            Ok(out(&v, String::new()))
        }
        "run" | "g" | "go" => {
            let mut req = json!({"cmd":"run"});
            match a(1) {
                None => req["frames"] = json!(50),
                Some(x) if x.ends_with('s') => req["frames"] = json!((x[..x.len() - 1].parse::<f64>().map_err(|_| format!("run: {:?}", x))? * 50.0).round() as u64),
                Some(x) if x.ends_with('c') => req["cycles"] = json!(num(&x[..x.len() - 1])?),
                Some(x) => req["frames"] = json!(num(x.trim_end_matches('f'))?),
            }
            let v = t.call(&req)?;
            Ok(out(&v, run_reply(&v)))
        }
        "step" | "n" => {
            let n = a(1).map(num).transpose()?.unwrap_or(1);
            let v = t.call(&json!({"cmd":"step","n":n}))?;
            let pc = v["regs"]["pc"].clone();
            let d = t.call(&json!({"cmd":"disasm","addr":pc,"n":3}))?;
            Ok(out(&v, format!("{}\n{}", regs_line(&v["regs"]), dis_lines(&d))))
        }
        "wait" => {
            let text = need(1, "text to wait for")?.to_string();
            let max = a(2).map(num).transpose()?.unwrap_or(3000);
            if t.is_mcp() {
                let v = t.call(&json!({"cmd":"run_until_text","text":text,"max_frames":max}))?;
                let found = v["found"] == json!(true);
                return if found { Ok(out(&v, format!("found {:?} after {} frames\n", text, v["frames"]))) } else { Err(format!("{:?} not on the screen after {} frames", text, max)) };
            }
            let want = text.to_ascii_uppercase();
            let mut frames = 0;
            loop {
                let s = t.call(&json!({"cmd":"screen_text"}))?;
                if s["text"].as_str().unwrap_or("").to_ascii_uppercase().contains(&want) {
                    return Ok(out(&json!({"found":true,"frames":frames}), format!("found {:?} after {} frames\n", text, frames)));
                }
                if frames >= max {
                    return Err(format!("{:?} not on the screen after {} frames", text, max));
                }
                let r = t.call(&json!({"cmd":"run","frames":5}))?;
                frames += 5;
                if r["stop"] != json!("frames") {
                    return Err(format!("stopped while waiting: {}", run_reply(&r).trim_end()));
                }
            }
        }
        "break" | "b" => {
            let pc = need(1, "an address")?;
            let mut req = json!({"cmd":"break_add","pc":pc});
            if w.len() > 2 {
                req["cond"] = json!(w[2..].join(" "));
            }
            let v = t.call(&req)?;
            Ok(out(&v, format!("breakpoint {} at ${:04X}\n", v["id"], v["pc"].as_u64().unwrap_or(0))))
        }
        "breaks" => {
            let v = t.call(&json!({"cmd":"break_list"}))?;
            let mut s = String::new();
            for b in v["breakpoints"].as_array().into_iter().flatten() {
                s.push_str(&format!(
                    "{:>3}  ${:04X}  hits {}{}{}\n",
                    b["id"],
                    b["pc"].as_u64().unwrap_or(0),
                    b["hits"],
                    b["sym"].as_str().map(|x| format!("  {}", x)).unwrap_or_default(),
                    b["cond"].as_str().map(|x| format!("  if {}", x)).unwrap_or_default()
                ));
            }
            if s.is_empty() {
                s = "no breakpoints\n".into();
            }
            Ok(out(&v, s))
        }
        "unbreak" => {
            let id = need(1, "an id or all")?;
            let v = if id == "all" { t.call(&json!({"cmd":"break_clear"}))? } else { t.call(&json!({"cmd":"break_del","id":num(id)?}))? };
            Ok(out(&v, String::new()))
        }
        "reset" => {
            let v = t.call(&json!({"cmd":"reset","hard": a(1) != Some("soft")}))?;
            Ok(out(&v, String::new()))
        }
        "load" => {
            let f = need(1, "a PRG")?;
            let p = std::path::absolute(f).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| f.to_string());
            let v = t.call(&json!({"cmd":"load_prg","path":p}))?;
            Ok(out(&v, format!("loaded {}\n", p)))
        }
        "disk" => {
            let f = need(1, "a .d64/.g64/.d81")?;
            let p = std::path::absolute(f).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| f.to_string());
            let v = t.call(&json!({"cmd":"drive","attach":p}))?;
            Ok(out(&v, format!("inserted {}\n", p)))
        }
        "tape" => {
            let x = need(1, "a .tap or a key")?;
            let req = match x {
                "play" | "stop" | "rewind" | "forward" | "record" => json!({"cmd":"tape","key":x}),
                "eject" => json!({"cmd":"tape","eject":true}),
                "state" => json!({"cmd":"tape"}),
                f => {
                    let p = std::path::absolute(f).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| f.to_string());
                    json!({"cmd":"tape","insert":p})
                }
            };
            let v = t.call(&req)?;
            Ok(out(
                &v,
                format!(
                    "tape: key {} motor {} counter {:.1} s{}\n",
                    v["key"].as_str().unwrap_or("?"),
                    if v["motor"] == json!(true) { "on" } else { "off" },
                    v["counter_s"].as_f64().unwrap_or(0.0),
                    if v["inserted"] == json!(false) { " (no tape)" } else { "" }
                ),
            ))
        }
        "call" => {
            let name = need(1, "a command name")?;
            let mut m = Map::new();
            m.insert("cmd".into(), json!(name));
            for kv in &w[2..] {
                let (k, v) = kv.split_once('=').ok_or(format!("call: {:?} isn't KEY=VALUE", kv))?;
                // these are text whatever they look like: hex=02 isn't the number 2
                let text = matches!(k, "hex" | "text" | "name" | "path" | "file" | "cond" | "attach" | "save" | "input");
                m.insert(k.to_string(), if text && !v.starts_with('"') { json!(v) } else { value(v) });
            }
            let v = t.call(&Value::Object(m))?;
            Ok(serde_json::to_string_pretty(&v).unwrap_or_default() + "\n")
        }
        "raw" => {
            let j: Value = serde_json::from_str(&w[1..].join(" ")).map_err(|e| format!("raw: {}", e))?;
            let v = t.call(&j)?;
            Ok(serde_json::to_string_pretty(&v).unwrap_or_default() + "\n")
        }
        "help" => Ok(USAGE.to_string()),
        c => Err(format!("unknown command {:?} (vera64 ctl help)", c)),
    }
}

/// Split a batch line into words: spaces separate, '..' and \"..\" quote.
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut q: Option<char> = None;
    let mut any = false;
    for c in line.chars() {
        match q {
            Some(qc) if c == qc => q = None,
            Some(_) => cur.push(c),
            None if c == '\'' || c == '"' => {
                q = Some(c);
                any = true;
            }
            None if c.is_whitespace() => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            None => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn main(args: &[String]) -> i32 {
    let mut port: u16 = std::env::var("VERA64_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(6510);
    let mut mcp: Option<String> = std::env::var("VERA64_MCP").ok();
    let mut token = std::env::var("VERA64_TOKEN").ok();
    let mut as_json = false;
    let mut rest: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let x = args[i].as_str();
        if !rest.is_empty() {
            rest.push(args[i].clone());
        } else if x == "--port" && i + 1 < args.len() {
            port = match args[i + 1].parse() {
                Ok(p) => p,
                Err(_) => {
                    eprintln!("--port {:?}", args[i + 1]);
                    return 2;
                }
            };
            i += 1;
        } else if x == "--mcp" {
            // optional HOST:PORT after it
            if i + 1 < args.len() && args[i + 1].contains(':') && !args[i + 1].starts_with('-') {
                mcp = Some(args[i + 1].clone());
                i += 1;
            } else {
                mcp = Some("127.0.0.1:6464".into());
            }
        } else if x == "--token" && i + 1 < args.len() {
            token = Some(args[i + 1].clone());
            i += 1;
        } else if x == "--json" {
            as_json = true;
        } else if x == "-h" || x == "--help" {
            print!("{}", USAGE);
            return 0;
        } else {
            rest.push(args[i].clone());
        }
        i += 1;
    }
    if rest.is_empty() {
        eprint!("{}", USAGE);
        return 2;
    }
    let mut t = match mcp {
        Some(m) => {
            let m = m.trim_start_matches("http://");
            let (hp, path) = match m.find('/') {
                Some(k) => (&m[..k], m[k..].to_string()),
                None => (m, "/mcp".to_string()),
            };
            let (host, p) = hp.rsplit_once(':').unwrap_or((hp, "6464"));
            Target::Mcp { host: host.to_string(), port: p.parse().unwrap_or(6464), path, token, id: 0 }
        }
        None => Target::Serve { port, conn: None },
    };
    if rest[0] == "batch" {
        let src = rest.get(1).map(|s| s.as_str()).unwrap_or("-");
        let text = if src == "-" {
            let mut s = String::new();
            let _ = std::io::stdin().read_to_string(&mut s);
            s
        } else {
            match std::fs::read_to_string(src) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("{}: {}", src, e);
                    return 1;
                }
            }
        };
        for (n, line) in text.lines().enumerate() {
            let l = line.trim();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            let w = words(l);
            match command(&mut t, &w, as_json) {
                Ok(s) => print!("{}", s),
                Err(e) => {
                    eprintln!("line {}: {}: {}", n + 1, l, e);
                    return 1;
                }
            }
        }
        return 0;
    }
    match command(&mut t, &rest, as_json) {
        Ok(s) => {
            print!("{}", s);
            0
        }
        Err(e) => {
            eprintln!("vera64 ctl: {}", e);
            1
        }
    }
}
