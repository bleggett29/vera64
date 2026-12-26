//! vera64 command-line tool: run, trace and (later) serve the debug API.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Licensed under the GNU General Public License v3 or later.

use vera64_core::drive::DriveKind;
use std::io::Write;
use vera64_core::cpu::Event;
use vera64_core::C64;

use vera64_dbg::{mcp, server, shot};

fn usage_text() -> String {
    format!(
        "usage:\n\
  vera64 boot [--roms DIR] [--model M] [--d64 FILE.d64|.g64|.d81] [--cart FILE] [--reu KB] [--type TEXT] [--frames N] [--png FILE] [--wav FILE]\n\
                [--audio-in WAV]... [--audio-once] [--audio-level X]   (stream WAVs to the SID EXT IN; repeats queue)\n\
  vera64 serve [--roms DIR] [--port 6510]   (JSON-lines debug server)\n\
  vera64 ctl [--port N | --mcp [HOST:PORT]] COMMAND ...   (drive a running serve/MCP from a shell; ctl help)\n\
  vera64 mcp [--roms DIR] [--d64 FILE] [--model M] [--http ADDR:PORT [--token T]]   (MCP server, stdio or HTTP)\n\
  vera64 test [--roms DIR] [--update] [-j N] [--junit FILE] [--out DIR] [-v] SCRIPT.v64t|DIR ...   (test scripts)\n\
  vera64 testprog [--roms DIR] [--model M] [--cia 0|1] [--sid 0|1] [--d64|--cart|--prg FILE] [--reu KB] --cycles N [--png FILE]\n\
                  (one VICE test program; exit 0 pass, 255 fail, 1 timeout, 3 unsupported)\n\
  vera64 trace [--roms DIR] [--ram FILE] [--cart FILE] --n COUNT --out FILE   (instruction trace, for lockstep with VICE)\n\
  vera64 lorenz [--roms DIR] --dir DIR [--only NAME] [--cia-old]   (Wolfgang Lorenz suite)\n\
  vera64 convert IN.d64 OUT.g64   (the GCR VICE builds from a D64)\n\
  vera64 sidtest MODEL METHOD EVENTS OUT READS   (replay SID register events, for checking against reSID)\n\
  vera64 pack audio IN.wav OUT.bin [--rate HZ]   (REUAUDIO fmt-3 REU pack)\n\
  vera64 pack video --raw IN.raw --fps N --out OUT.reu [--audio WAV] [--size BYTES] [--cap N] [--hyst N]\n\
                    [--rawframes FILE] [--audiodata FILE] [--no-verify]   (BDV2 image)\n\
ROMs: built in unless others are selected. A roms folder is only a list to pick from (roms command, GUI), and\n\
  where the 1581's ROM is. --roms DIR (or $VERA64_ROMS): the C64's and the drives' ROMs from DIR.\n\
  --roms open:DIR: only the drives' from DIR. --roms open: nothing but the built-in ones.\n\
models M: c64c (default) c64 ntsc newntsc oldntsc drean"
    )
}

fn usage() -> ! {
    eprintln!("{}", usage_text());
    std::process::exit(2)
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

fn flags_str(p: u8) -> String {
    let n = ['N', 'V', '-', 'B', 'D', 'I', 'Z', 'C'];
    (0..8)
        .map(|i| {
            let bit = 0x80 >> i;
            if i == 2 {
                '-'
            } else if p & bit != 0 {
                n[i]
            } else {
                '.'
            }
        })
        .collect()
}

/// `--d64 FILE` or `--disk FILE`: any disk image VERA64 reads.
fn disk_arg(args: &[String]) -> Option<String> {
    arg(args, "--d64").or_else(|| arg(args, "--disk"))
}

fn or_exit<T>(r: Result<T, String>) -> T {
    r.unwrap_or_else(|e| {
        eprintln!("{}", e);
        std::process::exit(2)
    })
}

/// Common machine options: --model, --drive [1541|1581] (on 8), --d64/--disk FILE
/// (a .d81 brings a 1581).
fn setup_machine(m: &mut C64, args: &[String], roms: &str) {
    if let Some(md) = arg(args, "--model") {
        m.set_model(vera64_core::c64::Model::parse(&md).expect("--model c64c, c64, ntsc, newntsc, oldntsc or drean"));
    }
    if let Some(c) = arg(args, "--cia") {
        let cm = if c.eq_ignore_ascii_case("6526") { vera64_core::cia::CiaModel::Mos6526 } else { vera64_core::cia::CiaModel::Mos6526A };
        m.sys.cia1.model = cm;
        m.sys.cia2.model = cm;
    }
    if args.iter().any(|a| a == "--drive") {
        let kind = arg(args, "--drive").and_then(|k| DriveKind::parse(&k)).unwrap_or(DriveKind::C1541);
        or_exit(C64::dos_rom(roms, kind).and_then(|r| m.enable_drive(&r)));
    }
    if let Some(f) = disk_arg(args) {
        or_exit(std::fs::read(&f).map_err(|e| format!("{}: {}", f, e)).and_then(|d| m.insert_disk(&d, |k| C64::dos_rom(roms, k))));
    }
    if let Some(f) = arg(args, "--cart") {
        let data = std::fs::read(&f).expect("cartridge file");
        m.sys.cart = Some(Box::new(vera64_core::cart::Cart::from_crt(&data).expect("cartridge")));
    }
    if let Some(kb) = arg(args, "--reu") {
        let kb: u32 = kb.parse().expect("--reu KB");
        m.sys.reu = Some(Box::new(vera64_core::reu::Reu::new(kb).expect("--reu")));
    }
    plug_in(m, args).unwrap_or_else(|e| panic!("{}", e));
    m.hard_reset();
    // --tape FILE: a .tap in the datasette; --tape-play: with PLAY down
    // --tape-wobble AMP[,FREQ]: VICE's tape wobble (default 1000,1000; 0 = a perfect tape)
    if let Some(w) = arg(args, "--tape-wobble") {
        let mut it = w.split(',').map(|x| x.parse::<u32>().expect("--tape-wobble AMP[,FREQ]"));
        m.sys.tape.wobble_amp = it.next().unwrap_or(1000);
        m.sys.tape.wobble_freq = it.next().unwrap_or(1000);
    }
    if let Some(f) = arg(args, "--tape") {
        let data = std::fs::read(&f).expect("tape file");
        m.sys.tape_insert(Some(vera64_core::tape::parse_tap(&f, &data).expect("tape")));
    }
    tape_play(m, args);
    // --audio-in FILE (repeatable: the rest are queued): stream a WAV into the SID's
    // EXT IN pin (looping the playlist unless --audio-once); --audio-level X is the gain (0..2)
    let audio_in: Vec<String> = args.iter().enumerate()
        .filter(|(i, a)| *a == "--audio-in" && i + 1 < args.len())
        .map(|(i, _)| args[i + 1].clone())
        .collect();
    let level = arg(args, "--audio-level").map(|x| x.parse::<f64>().expect("--audio-level X (0..2)"));
    if !audio_in.is_empty() {
        m.sys.sid.attach_input(&audio_in, !args.iter().any(|a| a == "--audio-once"), level.unwrap_or(1.0))
            .unwrap_or_else(|e| panic!("audio-in WAV file: {}", e));
    } else if level.is_some() {
        panic!("--audio-level needs --audio-in");
    }
}

/// --wav-mono: two SIDs mixed into one channel, as VICE's mono output
fn mono_if(s: vera64_core::audio::Sound, args: &[String]) -> vera64_core::audio::Sound {
    if args.iter().any(|a| a == "--wav-mono") {
        return vera64_core::audio::Sound { left: s.mono(), right: None };
    }
    s
}

/// --georam KB; --sid2 ADDR[,6581|8580] (a second SID, stereo); --port1 / --port2
/// mouse | paddles[,X,Y]
fn plug_in(m: &mut C64, args: &[String]) -> Result<(), String> {
    if let Some(kb) = arg(args, "--georam") {
        let kb: u32 = kb.parse().map_err(|_| "--georam KB".to_string())?;
        m.sys.georam = Some(Box::new(vera64_core::georam::GeoRam::new(kb)?));
    }
    if let Some(v) = arg(args, "--sid2") {
        let (a, md) = v.split_once(',').unwrap_or((&v, ""));
        let at = u16::from_str_radix(a.trim_start_matches('$').trim_start_matches("0x"), 16).map_err(|_| format!("--sid2 {}: a hex address", a))?;
        let model = match md {
            "6581" => vera64_core::sid::ChipModel::Mos6581,
            "8580" => vera64_core::sid::ChipModel::Mos8580,
            "" => m.sys.sid.model(),
            x => return Err(format!("--sid2 model {}: 6581 or 8580", x)),
        };
        m.sys.set_sid2(Some((at, model)))?;
    }
    for (i, k) in ["--port1", "--port2"].iter().enumerate() {
        if let Some(v) = arg(args, k) {
            let mut w = v.split(',');
            let d = w.next().unwrap_or("");
            let p = &mut m.sys.ports.port[i];
            p.device = vera64_core::controlport::Device::parse(d).ok_or(format!("{} {}: mouse, paddles or none", k, d))?;
            let mut n = || w.next().and_then(|x| x.parse::<u8>().ok()).unwrap_or(0xff);
            p.paddle = (n(), n());
        }
    }
    Ok(())
}

fn tape_play(m: &mut C64, args: &[String]) {
    if args.iter().any(|a| a == "--tape-play") {
        m.sys.tape_control(vera64_core::tape::Mode::Play);
    }
}

fn main() {
    // exact x64sc 3.7.1 reSID read-back for lockstep checks (see core sid::VICE371)
    if std::env::var_os("VERA64_SID_VICE371").map_or(false, |v| v != "0") {
        vera64_core::sid::VICE371.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        usage();
    }
    // help asked for is no error: to stdout, and nothing is started. `ctl` and `test` have
    // their own (and in `ctl` it could be part of what is typed).
    if matches!(args[1].as_str(), "help" | "--help" | "-h") || (!matches!(args[1].as_str(), "ctl" | "test") && args[2..].iter().any(|a| a == "--help" || a == "-h")) {
        println!("{}", usage_text());
        return;
    }
    // --roms, else $VERA64_ROMS, else the built-in Open ROMs (drive ROMs from ./roms)
    let roms = arg(&args, "--roms").unwrap_or_else(vera64_dbg::default_roms);
    match args[1].as_str() {
        "test" => std::process::exit(vera64_dbg::test::main(&args[2..])),
        "pack" => std::process::exit(vera64_pack::main(&args[2..])),
        "ctl" => std::process::exit(vera64_dbg::ctl::main(&args[2..])),
        "testprog" => {
            // One program from VICE's testprogs, the way x64sc's testbench runs it:
            // power on (a 1541 on device 8, as VICE's default), optionally a disk or a
            // cartridge, autostart the PRG (put in memory at READY, then RUN), and run
            // until it writes its result to $D7FF (VICE's debug cartridge: $00 pass,
            // $FF fail) or until --cycles from power-on. Exit code: 0 pass, 255 fail,
            // 1 cycle limit reached (the result of a screenshot test, with --png),
            // 3 a disk image or cartridge VERA64 doesn't support.
            //   vera64 testprog --roms D [--model M] [--cia 6526|6526a] [--sid 6581|8580]
            //     [--d64 F] [--cart F] [--prg F] --cycles N [--png OUT]
            let limit: u64 = arg(&args, "--cycles").and_then(|s| s.parse().ok()).unwrap_or(10_000_000);
            let mut m = or_exit(C64::from_dir(&roms).map_err(|e| e.to_string()));
            if let Some(md) = arg(&args, "--model") {
                m.set_model(vera64_core::c64::Model::parse(&md).expect("--model"));
            }
            if let Some(c) = arg(&args, "--cia") {
                let cm = if c.eq_ignore_ascii_case("6526") { vera64_core::cia::CiaModel::Mos6526 } else { vera64_core::cia::CiaModel::Mos6526A };
                m.sys.cia1.model = cm;
                m.sys.cia2.model = cm;
            }
            if let Some(sm) = arg(&args, "--sid") {
                let cm = if sm == "6581" { vera64_core::sid::ChipModel::Mos6581 } else { vera64_core::sid::ChipModel::Mos8580 };
                m.sys.sid.configure(cm);
            }
            or_exit(C64::dos_rom(&roms, DriveKind::C1541).and_then(|r| m.enable_drive(&r)));
            // exit code 3: something the test needs that VERA64 doesn't have
            if let Some(f) = disk_arg(&args) {
                if let Err(e) = std::fs::read(&f).map_err(|e| e.to_string()).and_then(|d| m.insert_disk(&d, |k| C64::dos_rom(&roms, k))) {
                    eprintln!("unsupported disk image: {}", e);
                    std::process::exit(3);
                }
            }
            if let Some(f) = arg(&args, "--cart") {
                match std::fs::read(&f).map_err(|e| e.to_string()).and_then(|d| vera64_core::cart::Cart::from_crt(&d)) {
                    Ok(c) => m.sys.cart = Some(Box::new(c)),
                    Err(e) => {
                        eprintln!("unsupported cartridge: {}", e);
                        std::process::exit(3);
                    }
                }
            }
            if let Some(kb) = arg(&args, "--reu") {
                match kb.parse::<u32>().map_err(|e| e.to_string()).and_then(vera64_core::reu::Reu::new) {
                    Ok(r) => m.sys.reu = Some(Box::new(r)),
                    Err(e) => {
                        eprintln!("unsupported REU: {}", e);
                        std::process::exit(3);
                    }
                }
            }
            if let Err(e) = plug_in(&mut m, &args) {
                eprintln!("unsupported: {}", e);
                std::process::exit(3);
            }
            m.hard_reset();
            m.sys.debugcart = true;
            let prg = arg(&args, "--prg").map(|f| {
                std::fs::read(&f).unwrap_or_else(|e| {
                    eprintln!("{}: {}", f, e);
                    std::process::exit(2)
                })
            });
            let mut pending = prg;
            let mut run_typed = false;
            let mut result: Option<u8> = None;
            while m.clk() < limit {
                m.step();
                if let Some(v) = m.sys.debugcart_hit.take() {
                    result = Some(v);
                    break;
                }
                // autostart: once BASIC waits for input (READY. and the cursor on), put
                // the program in memory with its BASIC pointers and type RUN
                if pending.is_some() && ((0xe5cd..=0xe5d6).contains(&m.cpu.pc) || vera64_core::openroms::is_open("kernal", &m.sys.kernal[..]) && m.cpu.pc >= 0xe000 && m.sys.ram[0xcc] == 0) && m.sys.ram[0xc6] == 0 {
                    let data = pending.take().unwrap();
                    vera64_dbg::server::load_prg(&mut m, &data, true).expect("prg");
                    run_typed = true;
                    for (i, b) in b"RUN\r".iter().enumerate() {
                        m.sys.ram[0x277 + i] = *b;
                    }
                    m.sys.ram[0xc6] = 4;
                }
            }
            let _ = run_typed;
            if let Some(p) = arg(&args, "--png") {
                shot::save_png(&m, &p).expect("png");
            }
            let code = match result {
                Some(0) => 0,
                Some(v) => {
                    eprintln!("result ${:02X} at cycle {}", v, m.clk());
                    255
                }
                None => 1,
            };
            if code == 0 {
                eprintln!("pass at cycle {}", m.clk());
            } else if code == 1 {
                eprintln!("no result by cycle {}", limit);
            }
            std::process::exit(code);
        }
        "trace" => {
            let n: usize = arg(&args, "--n").and_then(|s| s.parse().ok()).unwrap_or(1000);
            let out = arg(&args, "--out").unwrap_or_else(|| "/dev/null".into());
            let mut m = or_exit(C64::from_dir(&roms).map_err(|e| e.to_string()));
            setup_machine(&mut m, &args, &roms);
            if let Some(ram) = arg(&args, "--ram") {
                let r = std::fs::read(ram).expect("ram file");
                m.sys.ram.copy_from_slice(&r[..0x10000]);
                m.hard_reset();
                tape_play(&mut m, &args);
            }
            // --wav FILE: record the SID output (48 kHz mono) from power-on;
            // --no-sound: behave like VICE with +sound (SID not emulated)
            let wav = arg(&args, "--wav");
            m.sys.sound_collect(wav.is_some());
            let sidlog = arg(&args, "--sid-log");
            if sidlog.is_some() {
                m.sys.sid.write_log = Some(Vec::new());
            }
            if args.iter().any(|a| a == "--no-sound") {
                m.sys.sound_enable(false);
            }
            // --lockstep: catch the drive up after every C64 instruction
            m.sys.drive_lockstep = args.iter().any(|a| a == "--lockstep");
            let dtrace = arg(&args, "--dtrace");
            if dtrace.is_some() {
                if let Some(d) = m.sys.drive.as_mut() {
                    d.trace = Some(Vec::new());
                }
            }
            // optional: run N instructions, then load a PRG and jump to it
            if let Some(skip) = arg(&args, "--skip").and_then(|s| s.parse::<usize>().ok()) {
                let mut k = 0;
                while k < skip {
                    if m.step() == Event::Instruction {
                        k += 1;
                    }
                }
            }
            // --tape-play-late: press PLAY here, after the --skip
            if args.iter().any(|a| a == "--tape-play-late") {
                m.sys.tape_control(vera64_core::tape::Mode::Play);
            }
            if let Some(pk) = arg(&args, "--poke") {
                // --poke 0277=4c4f41,00c6=0a
                poke(&mut m, &pk);
            }
            if let Some(prg) = arg(&args, "--load") {
                let d = std::fs::read(prg).expect("prg");
                let st = d[0] as usize | (d[1] as usize) << 8;
                m.sys.ram[st..st + d.len() - 2].copy_from_slice(&d[2..]);
            }
            if let Some(pad) = arg(&args, "--pad").and_then(|s| s.parse::<u32>().ok()) {
                // burn bus cycles (VICE's monitor PC change costs two)
                for _ in 0..pad {
                    use vera64_core::cpu::Bus;
                    let pc = m.cpu.pc;
                    m.sys.read(pc);
                }
            }
            if let Some(pc) = arg(&args, "--pc") {
                m.cpu.pc = u16::from_str_radix(pc.trim_start_matches('$'), 16).expect("pc");
            }
            if let Some(lim) = arg(&args, "--until-clk").and_then(|s| s.parse::<u64>().ok()) {
                // like VICE -limitcycles: stop at the first boundary with clk > limit
                while m.clk() <= lim {
                    m.step();
                }
                if let Some(p) = arg(&args, "--png") {
                    shot::save_png(&m, &p).unwrap();
                }
                eprintln!("stopped at clk {}", m.clk());
                return;
            }
            // --at N:ADDR=HEX[,...]  poke after N traced instructions (e.g. type RUN later)
            let ats: Vec<(usize, String)> = args.iter().enumerate()
                .filter(|(_, a)| *a == "--at").filter_map(|(i, _)| args.get(i + 1))
                .map(|v| { let (n, p) = v.split_once(':').expect("N:ADDR=HEX"); (n.parse().expect("N"), p.to_string()) })
                .collect();
            // --checkpoint K: every K instructions write one line with the C64's last
            // instruction and the drive's last instruction (VICE: z K / chis 1 / device 8: / chis 1)
            if let Some(k) = arg(&args, "--checkpoint").and_then(|s| s.parse::<usize>().ok()) {
                if let Some(d) = m.sys.drive.as_mut() { d.trace = Some(Vec::new()); }
                let mut f = std::io::BufWriter::new(std::fs::File::create(out).unwrap());
                let mut done = 0;
                let mut last = String::new();
                // --tape-at N:play|stop|forward|rewind  press a datasette key after N instructions
                let tapes: Vec<(usize, String)> = args.iter().enumerate()
                    .filter(|(_, a)| *a == "--tape-at").filter_map(|(i, _)| args.get(i + 1))
                    .map(|v| { let (n, k) = v.split_once(':').expect("N:KEY"); (n.parse().expect("N"), k.to_string()) })
                    .collect();
                while done < n {
                    for (an, pk) in &ats {
                        if *an == done { poke(&mut m, pk); }
                    }
                    for (an, k) in &tapes {
                        if *an == done {
                            use vera64_core::tape::Mode;
                            let mode = match k.as_str() { "play" => Mode::Play, "forward" => Mode::Forward, "rewind" => Mode::Rewind, "record" => Mode::Record, _ => Mode::Stop };
                            m.sys.tape_control(mode);
                        }
                    }
                    let c = &m.cpu;
                    let (pc, a, x, y, sp, p) = (c.pc, c.a, c.x, c.y, c.sp, c.p);
                    if matches!(m.step(), Event::Instruction | Event::Jam) {
                        done += 1;
                        if done % k == 0 {
                            last = format!("{:04x} {:02x} {:02x} {:02x} {:02x} {} {}", pc, a, x, y, sp, flags_str(p), m.sys.fetch_clk);
                            // VICE's monitor catches the drive up when it stops
                            let clk = m.sys.clk;
                            if let Some(d) = m.sys.drive.as_mut() { d.execute(clk, &mut m.sys.iec); }
                            let dl = m.sys.drive.as_mut().and_then(|d| {
                                let t = d.trace.as_mut().unwrap();
                                let e = t.last().cloned();
                                t.clear();
                                e
                            });
                            let ds = match dl {
                                Some((pc, a, x, y, sp, pp, c)) => format!("{:04x} {:02x} {:02x} {:02x} {:02x} {} {}", pc, a, x, y, sp, flags_str(pp), c),
                                None => "-".into(),
                            };
                            writeln!(f, "{} {} | {}", done, last, ds).unwrap();
                        }
                    }
                }
                let _ = last;
                if let Some(p) = arg(&args, "--png") { shot::save_png(&m, &p).unwrap(); }
                if let Some(p) = arg(&args, "--dump-ram") { std::fs::write(p, &m.sys.ram[..]).unwrap(); }
                if let Some(p) = arg(&args, "--save-tape") {
                    if let Some(i) = m.sys.tape.image.as_ref() { std::fs::write(p, i.to_tap()).unwrap(); }
                }
                if let Some(p) = arg(&args, "--save-image") {
                    let b = m.sys.drive.as_mut().and_then(|d| d.image_bytes()).expect("no disk");
                    std::fs::write(p, b).unwrap();
                }
                if let Some(p) = &wav {
                    let c = m.sys.clk;
                    let _ = c;
                    let s = mono_if(m.sys.take_sound(), &args);
                    std::fs::write(p, s.wav(vera64_core::audio::SAMPLE_RATE, 16)).unwrap();
                }
                return;
            }
            let mut f = std::io::BufWriter::new(std::fs::File::create(out).unwrap());
            // --last K: write only the final K instructions (long runs)
            let last = arg(&args, "--last").and_then(|s| s.parse::<usize>().ok()).unwrap_or(n);
            let quiet_until = n.saturating_sub(last);
            let mut done = 0;
            while done < quiet_until {
                if matches!(m.step(), Event::Instruction | Event::Jam) {
                    done += 1;
                }
            }
            while done < n {
                for (an, pk) in &ats {
                    if *an == done { poke(&mut m, pk); }
                }
                let c = &m.cpu;
                let (pc, a, x, y, sp, p) = (c.pc, c.a, c.x, c.y, c.sp, c.p);
                let ev = m.step();
                if ev == Event::Instruction || ev == Event::Jam {
                    writeln!(
                        f,
                        "{:04x} {:02x} {:02x} {:02x} {:02x} {} {}",
                        pc,
                        a,
                        x,
                        y,
                        sp,
                        flags_str(p),
                        m.sys.fetch_clk
                    )
                    .unwrap();
                    done += 1;
                }
            }
            if let Some(p) = arg(&args, "--dump-ram") {
                std::fs::write(p, &m.sys.ram[..]).unwrap();
            }
            if let (Some(p), Some(l)) = (&sidlog, m.sys.sid.write_log.as_ref()) {
                // events for `sidtest`: u16 delta, reg, value (long gaps split)
                let mut out = Vec::new();
                let mut last = 0u64;
                for &(c, r, v) in l {
                    let mut d = c - last;
                    while d > 0xffff {
                        out.extend_from_slice(&[0xff, 0xff, 0x9d, 0]);
                        d -= 0xffff;
                    }
                    out.extend_from_slice(&[(d & 0xff) as u8, (d >> 8) as u8, r, v]);
                    last = c;
                }
                std::fs::write(p, out).unwrap();
            }
            if let Some(p) = &wav {
                let c = m.sys.clk;
                let _ = c;
                let s = mono_if(m.sys.take_sound(), &args);
                std::fs::write(p, s.wav(vera64_core::audio::SAMPLE_RATE, 16)).unwrap();
            }
            if let (Some(p), Some(d)) = (dtrace, m.sys.drive.as_ref()) {
                let mut g = std::io::BufWriter::new(std::fs::File::create(p).unwrap());
                for (pc, a, x, y, sp, pp, c) in d.trace.as_ref().unwrap() {
                    writeln!(g, "{:04x} {:02x} {:02x} {:02x} {:02x} {} {}", pc, a, x, y, sp, flags_str(*pp), c).unwrap();
                }
            }
        }
        "sidtest" => {
            // vera64 sidtest MODEL METHOD EVENTS OUT READS: replay register events
            // (u16 delta, reg|0x80 for read, value) through the SID; for checking
            // against reSID itself
            use vera64_core::sid::{ChipModel, Sampling, Sid};
            let model = if args[2] == "1" { ChipModel::Mos8580 } else { ChipModel::Mos6581 };
            let method = match args[3].as_str() { "0" => Sampling::Fast, "1" => Sampling::Interpolate, "2" => Sampling::Resample, _ => Sampling::ResampleFastmem };
            let ev = std::fs::read(&args[4]).expect("events");
            let mut sid = Sid::new();
            sid.set_chip_model(model);
            sid.set_voice_mask(0x07);
            sid.input(0);
            sid.enable_filter(true);
            sid.adjust_filter_bias(if model == ChipModel::Mos8580 { 0.0 } else { 0.5 });
            sid.enable_external_filter(true);
            assert!(sid.set_sampling_parameters(985248.0, method, 48000.0, 48000.0 * 90.0 / 200.0, 0.97));
            sid.reset();
            let mut out: Vec<u8> = Vec::new();
            let mut rd: Vec<u8> = Vec::new();
            let mut buf = vec![0i16; 100000];
            for e in ev.chunks(4) {
                let mut delta = e[0] as i32 | (e[1] as i32) << 8;
                while delta > 0 {
                    let n = sid.clock_samples(&mut delta, &mut buf, 100000);
                    for v in &buf[..n] { out.extend_from_slice(&v.to_le_bytes()); }
                }
                if e[2] & 0x80 != 0 { rd.push(sid.read((e[2] & 0x1f) as u32)); } else { sid.write(e[2] as u32, e[3] as u32); }
            }
            std::fs::write(&args[5], out).unwrap();
            std::fs::write(&args[6], rd).unwrap();
        }
        "mcp" => {
            let a2 = args.clone();
            let r2 = roms.clone();
            if let Some(bind) = arg(&args, "--http") {
                // --http 127.0.0.1:6464 (or 0.0.0.0:6464 for the LAN)
                // --token SECRET: require "Authorization: Bearer SECRET" (use it off localhost)
                let token = arg(&args, "--token");
                mcp::serve_http(&roms, &bind, token, move |s| setup_machine(&mut s.m, &a2, &r2));
            } else {
                mcp::serve_stdio(&roms, move |s| setup_machine(&mut s.m, &a2, &r2));
            }
        }
        "convert" => {
            // vera64 convert IN.d64 OUT.g64: the GCR VICE builds from a D64, as a G64
            let (inp, outp) = (args.get(2).expect("IN.d64"), args.get(3).expect("OUT.g64"));
            let d = std::fs::read(inp).expect("read d64");
            let tracks = vera64_core::drive::d64_to_gcr(&d).expect("d64");
            let n = tracks.len();
            let maxlen = 7928usize;
            let mut g = b"GCR-1541".to_vec();
            g.push(0);
            g.push(n as u8);
            g.extend_from_slice(&(maxlen as u16).to_le_bytes());
            let table = g.len();
            g.resize(table + n * 8, 0);
            for (ht, t) in tracks.iter().enumerate() {
                let track = (ht + 2) / 2;
                if ht % 2 == 1 || track > (if d.len() >= 196608 { 40 } else { 35 }) {
                    continue;
                }
                let off = g.len() as u32;
                g[table + ht * 4..table + ht * 4 + 4].copy_from_slice(&off.to_le_bytes());
                let zone: u32 = if track < 18 { 3 } else if track < 25 { 2 } else if track < 31 { 1 } else { 0 };
                g[table + (n + ht) * 4..table + (n + ht) * 4 + 4].copy_from_slice(&zone.to_le_bytes());
                g.extend_from_slice(&(t.len() as u16).to_le_bytes());
                g.extend_from_slice(t);
                g.resize(g.len() + maxlen - t.len(), 0);
            }
            std::fs::write(outp, g).expect("write");
        }
        "boot" => {
            let frames: u64 = arg(&args, "--frames").and_then(|s| s.parse().ok()).unwrap_or(150);
            let mut m = or_exit(C64::from_dir(&roms).map_err(|e| e.to_string()));
            setup_machine(&mut m, &args, &roms);
            // optional text typed into the keyboard buffer after boot
            if let Some(t) = arg(&args, "--type") {
                let target = m.sys.vic.frame_count + 150;
                while m.sys.vic.frame_count < target {
                    m.step();
                }
                let t = t.replace("\\r", "\r");
                let bytes: Vec<u8> = t.bytes().map(|b| if b == b'\n' { 13 } else { b.to_ascii_uppercase() }).collect();
                let mut q: std::collections::VecDeque<u8> = bytes.into();
                let target = m.sys.vic.frame_count + frames;
                while m.sys.vic.frame_count < target {
                    if !q.is_empty() && m.sys.ram[0xc6] == 0 {
                        let n = q.len().min(10);
                        for i in 0..n { m.sys.ram[0x277 + i] = q.pop_front().unwrap(); }
                        m.sys.ram[0xc6] = n as u8;
                    }
                    m.step();
                }
                println!("{}", server::screen_text(&m));
                if let Some(p) = arg(&args, "--png") { shot::save_png(&m, &p).unwrap(); }
                if let Some(p) = arg(&args, "--dump") { std::fs::write(p, &m.sys.ram[..]).unwrap(); }
                eprintln!("clk {}", m.clk());
                return;
            }
            let wav = arg(&args, "--wav");
            m.sys.sound_collect(wav.is_some());
            let t = std::time::Instant::now();
            let target = m.sys.vic.frame_count + frames;
            while m.sys.vic.frame_count < target {
                m.step();
            }
            let el = t.elapsed().as_secs_f64();
            if let Some(p) = &wav {
                let c = m.sys.clk;
                let _ = c;
                let s = mono_if(m.sys.take_sound(), &args);
                std::fs::write(p, s.wav(vera64_core::audio::SAMPLE_RATE, 16)).unwrap();
            }
            eprintln!(
                "{} frames, {} cycles in {:.3}s = {:.1}x real time",
                frames,
                m.clk(),
                el,
                m.clk() as f64 / m.sys.vic.model.clock() as f64 / el
            );
            println!("{}", server::screen_text(&m));
            if let Some(p) = arg(&args, "--png") {
                shot::save_png(&m, &p).unwrap();
            }
        }
        "lorenz" => {
            // Wolfgang Lorenz test suite runner: each test is run on a freshly
            // booted machine; reaching LOAD ($FFD5) = pass, GETIN ($FFE4) = fail.
            let dir = arg(&args, "--dir").unwrap_or_else(|| usage());
            let only = arg(&args, "--only");
            let mut base = or_exit(C64::from_dir(&roms).map_err(|e| e.to_string()));
            if args.iter().any(|a| a == "--cia-old") {
                base.sys.cia1.model = vera64_core::cia::CiaModel::Mos6526;
                base.sys.cia2.model = vera64_core::cia::CiaModel::Mos6526;
            }
            let target = base.sys.vic.frame_count + 150;
            while base.sys.vic.frame_count < target {
                base.step();
            }
            let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| !n.trim().is_empty() && n.trim() != "start" && n.trim() != "finish")
                .collect();
            names.sort();
            if let Some(o) = &only {
                names.retain(|n| n.split(',').next() == Some(o.as_str()) || o.split(',').any(|x| x == n));
            }
            let (mut pass, mut fail, mut timeout) = (0, 0, 0);
            let mut failed = Vec::new();
            for n in &names {
                let data = std::fs::read(format!("{}/{}", dir, n)).unwrap();
                let mut m = base.clone();
                let start = data[0] as usize | (data[1] as usize) << 8;
                let end = start + data.len() - 2;
                m.sys.ram[start..end].copy_from_slice(&data[2..]);
                for z in [0x2du16, 0x2f, 0x31, 0xae] {
                    m.sys.ram[z as usize] = end as u8;
                    m.sys.ram[z as usize + 1] = (end >> 8) as u8;
                }
                // "RUN" + RETURN into the keyboard buffer
                for (i, b) in b"RUN\r".iter().enumerate() {
                    m.sys.ram[0x277 + i] = *b;
                }
                m.sys.ram[0xc6] = 4;
                let limit = m.clk() + m.sys.vic.model.clock() as u64 * 120;
                let mut result = "timeout";
                let mut seen_run = false;
                while m.clk() < limit {
                    let pc = m.cpu.pc;
                    let kernal_in = m.sys.port.data_read & 2 != 0;
                    if pc == 0xffd5 && seen_run && kernal_in { result = "ok"; break; }
                    if pc == 0xffe4 && seen_run && kernal_in && m.sys.ram[0xc6] == 0 {
                        // waiting for a key after printing an error
                        result = "FAIL"; break;
                    }
                    if pc >= 0x0801 && pc < 0xa000 { seen_run = true; }
                    if m.step() == Event::Jam { result = "JAM"; break; }
                }
                match result {
                    "ok" => pass += 1,
                    "timeout" => { timeout += 1; failed.push((n.clone(), result, server::screen_text(&m))); }
                    _ => { fail += 1; failed.push((n.clone(), result, server::screen_text(&m))); }
                }
                println!("{:10} {} ({:.1}s)", n, result, (m.clk() - base.clk()) as f64 / m.sys.vic.model.clock() as f64);
            }
            println!("\npassed {} failed {} timeout {} of {}", pass, fail, timeout, names.len());
            for (n, r, scr) in failed {
                println!("--- {} {}", n, r);
                for l in scr.lines().filter(|l| !l.trim().is_empty()) {
                    println!("  {}", l.trim_end());
                }
            }
        }
        "serve" => {
            let port: u16 = arg(&args, "--port").and_then(|s| s.parse().ok()).unwrap_or(6510);
            let a2 = args.clone();
            let r2 = roms.clone();
            server::serve_with(&roms, port, move |s| setup_machine(&mut s.m, &a2, &r2));
        }
        _ => usage(),
    }
}

/// Apply `ADDR=HEX,ADDR=HEX` to RAM.
/// ADDR=HEX[,...] into RAM; io:ADDR=HEX writes through the memory map (CIA,
/// VIC-II and SID registers take it), as the VICE monitor's `>` does.
fn poke(m: &mut C64, spec: &str) {
    for item in spec.split(',') {
        let (io, item) = match item.strip_prefix("io:") {
            Some(r) => (true, r),
            None => (false, item),
        };
        let (a, h) = item.split_once('=').expect("ADDR=HEX");
        let mut a = u16::from_str_radix(a, 16).expect("addr") as usize;
        for i in (0..h.len()).step_by(2) {
            let v = u8::from_str_radix(&h[i..i + 2], 16).expect("hex");
            if io {
                m.sys.mem_write(a as u16, v);
            } else {
                m.sys.ram[a] = v;
            }
            a += 1;
        }
    }
}
