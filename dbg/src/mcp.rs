//! MCP server: VERA64 as Model Context Protocol tools over stdio, so an
//! agent (Vera via OpenClaw, Claude Code, any MCP client) can drive the
//! emulator directly. JSON-RPC 2.0, one message per line on stdin/stdout;
//! logging goes to stderr.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Licensed under the GNU General Public License v3 or later.

use crate::server::{handle, Session};
use serde_json::{json, Map, Value};
use std::io::{BufRead, Write};

const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

struct Tool {
    name: &'static str,
    desc: &'static str,
    props: Value,
    required: &'static [&'static str],
    read_only: bool,
}

fn addr() -> Value {
    json!({"type": ["integer", "string"], "description": "number, \"$d020\", \"0xd020\" or a symbol name"})
}

fn tools() -> Vec<Tool> {
    let t = |name, desc, props: Value, required, read_only| Tool { name, desc, props, required, read_only };
    vec![
        // --- high level
        t("load_disk", "Insert a .d64/.g64 (into a 1541) or .d81 (into a 1581; device 8 becomes the drive the image needs) with true drive emulation, optionally reset first, and with autostart type LOAD\"*\",8,1 and RUN once READY appears. Returns the screen text and how many frames it took.",
          json!({"path": {"type": "string"}, "autostart": {"type": "boolean", "default": true}, "reset": {"type": "boolean", "default": true},
                 "file": {"type": "string", "description": "file name to load instead of *"}, "max_frames": {"type": "integer", "default": 6000}}),
          &["path"], false),
        t("run_until_text", "Run until the text screen contains the given text (case-insensitive) or max_frames pass. Text screens only (bitmap screens decode as noise).",
          json!({"text": {"type": "string"}, "max_frames": {"type": "integer", "default": 3000}}), &["text"], false),
        t("frame", "Look at the machine now: a screenshot image (384x272 with borders, Pepto palette), the decoded text screen and the CPU registers.",
          json!({"scale": {"type": "integer", "default": 2, "description": "1-4"}}), &[], true),
        // --- CPU / execution
        t("regs", "CPU registers, flags, clock, raster line/cycle, frame number and IRQ/NMI state.", json!({}), &[], true),
        t("set_regs", "Set CPU registers.", json!({"pc": addr(), "a": {"type": "integer"}, "x": {"type": "integer"}, "y": {"type": "integer"}, "sp": {"type": "integer"}, "p": {"type": "integer"}}), &[], false),
        t("step", "Execute n instructions.", json!({"n": {"type": "integer", "default": 1}}), &[], false),
        t("run", "Run until a limit: cycles, frames, steps (instructions) or until a PC; also stops at breakpoints and stopping watchpoints. Returns why it stopped. Defaults to 60 s of C64 time.",
          json!({"cycles": {"type": "integer"}, "frames": {"type": "integer"}, "steps": {"type": "integer"}, "until": addr()}), &[], false),
        t("reset", "Power-cycle (hard, default) or reset. A power cycle keeps the model. model: c64c (PAL 8565 VIC, 6526A CIA, 8580 SID; default), c64 (PAL 6569, 6526, 6581), ntsc (C64 NTSC: 6567R8, 65 cycles x 263 lines, 6526, 6581), newntsc (C64C NTSC: 8562, 6526A, 8580) oldntsc (6567R56A, 64 cycles x 262 lines) or drean (PAL-N: 6572, 65 cycles x 312 lines, 1023440 Hz, 50.47 frames/s, 6526, 6581). NTSC runs at 1022730 Hz, 59.83 frames/s, with a 384x247 screen and 60 Hz TOD clocks. cia: 6526 or 6526a.",
          json!({"keep_drive": {"type": "boolean", "description": "a power cycle keeps the drive and its disk plugged in"}, "keep_cart": {"type": "boolean", "default": true, "description": "a power cycle keeps the cartridge plugged in; false takes it out"}, "hard": {"type": "boolean", "default": true}, "model": {"type": "string", "enum": ["c64c", "c64", "ntsc", "newntsc", "oldntsc", "drean"]}, "cia": {"type": "string", "enum": ["6526", "6526a"]}}), &[], false),
        // --- breakpoints / watches
        t("break_add", "Breakpoint before the instruction at pc. cond: e.g. \"a==$40 && mem[$d012]>=$80 || x<3\" (terms a x y sp p pc raster cycle clk mem[addr]; ops == != < <= > >= &). log:true records a hit and continues; capture adds memory ranges to the log entry.",
          json!({"pc": addr(), "cond": {"type": "string"}, "log": {"type": "boolean"}, "capture": {"type": "array", "items": {"type": "array", "items": addr(), "minItems": 2, "maxItems": 2}}}), &["pc"], false),
        t("break_list", "List breakpoints with hit counts.", json!({}), &[], true),
        t("break_del", "Delete a breakpoint by id.", json!({"id": {"type": "integer"}}), &["id"], false),
        t("break_clear", "Delete all breakpoints.", json!({}), &[], false),
        t("watch_add", "Watch a memory range for reads and/or writes; stops after the instruction unless log:true.",
          json!({"lo": addr(), "hi": addr(), "read": {"type": "boolean"}, "write": {"type": "boolean"}, "log": {"type": "boolean"}}), &["lo"], false),
        t("watch_clear", "Remove all watchpoints.", json!({}), &[], false),
        t("log", "Drain logged breakpoint and watch hits.", json!({"max": {"type": "integer"}}), &[], false),
        t("trace", "Instruction ring buffer: on:true/false to record, n to read the last n entries.", json!({"on": {"type": "boolean"}, "max": {"type": "integer"}, "n": {"type": "integer"}}), &[], false),
        // --- memory
        t("mem", "Read memory as hex without side effects (CPU view; bank:\"ram\" for RAM under ROM/IO).", json!({"addr": addr(), "len": {"type": "integer", "default": 16}, "bank": {"type": "string", "enum": ["cpu", "ram"]}}), &["addr"], true),
        t("mem_write", "Write bytes (hex string). Default: to RAM (also under ROM and I/O). With io:true through the memory map, so $D020 sets the border, $D400.. the SID.", json!({"addr": addr(), "hex": {"type": "string"}, "io": {"type": "boolean"}}), &["addr", "hex"], false),
        t("disasm", "Disassemble n instructions (default from PC), with symbol names and, with debug info, the source line each line starts.", json!({"addr": addr(), "n": {"type": "integer", "default": 10}}), &[], true),
        t("load_prg", "Load a PRG file into RAM (sets BASIC pointers unless basic:false).", json!({"path": {"type": "string"}, "basic": {"type": "boolean"}}), &["path"], false),
        t("symbols", "Load cc65 ld65 -Ln labels or VICE 'al C:xxxx .name' files; symbol names then work wherever an address is taken.", json!({"path": {"type": "string"}}), &["path"], false),
        // --- profiling
        t("profile", "Cycle profiler: on:true starts (and clears) it, on:false stops it; with no arguments the status. While on, every instruction's cycles are charged to its address, to the running routine (calls and interrupts followed by the stack pointer) and to the beam position. Costs about 5% speed.", json!({"on": {"type": "boolean"}}), &[], false),
        t("profile_report", "What the profiler saw: routines by self or inclusive cycles (calls, % of time, raster lines per frame, average and worst), cycles by code region, hot source lines (with debuginfo) and hot instructions, interrupt raster time. folded:path also writes folded stacks for flame graph tools.", json!({"top": {"type": "integer", "default": 20}, "sort": {"type": "string", "enum": ["self", "incl", "calls"]}, "folded": {"type": "string"}}), &[], true),
        t("profile_map", "The last whole profiled frame as a picture: one row per raster line, one cell per cycle (312 x 63 on PAL, 263 x 65 on NTSC), each cycle coloured by the routine running then (interrupt handlers first in the legend), with how many raster lines each took.", json!({"scale": {"type": "integer", "default": 2}}), &[], true),
        // --- source-level debugging
        t("debuginfo", "Load source-level debug info: cc65 (ld65 --dbgfile, with cc65 -g for C lines) or KickAssembler (-debugdump .dbg). Labels become symbols, KickAssembler .break lines become breakpoints, and \"file.c:LINE\" then works wherever an address is taken (break_add pc, run until, disasm addr, mem addr). Overlays sharing addresses are told apart by comparing memory with the linker output.", json!({"path": {"type": "string"}, "breakpoints": {"type": "boolean", "default": true}}), &["path"], false),
        t("where", "Where an address (default: the PC) is in the source: the C line and the assembler line with their text, the function, the segment (an overlay's name), and whether it is the line's first byte. At the PC in a C function it also lists the function's variables (see locals).", json!({"addr": addr()}), &[], true),
        t("locals", "The C variables of the current function (frame 0) or of a caller (frame 1, 2, ...): parameters, locals, register variables and statics (local statics too, which cc65's debug info leaves out: found by their labels), each with its type (read from the C source: cc65's debug info has none), address on the C stack and value — ints signed or unsigned, chars with their letter, pointers, arrays, strings (PETSCII), typedefs. Stack frames are recorded as C functions are entered after debuginfo is loaded, so recursion shows each call's own variables.", json!({"frame": {"type": "integer", "default": 0}}), &[], true),
        t("var", "One C variable by name: the innermost call first, then its callers, then the globals (typed from their declarations). Also a C path: p->hp, party[2].name, (*p).st.agi, *ptr, cfg.flags.sound (bit-fields too). Structs, unions, enums (shown with their constant), arrays of structs and pointers to structs show member by member; types, tags and #define sizes come from the program's headers and C files, laid out as cc65 does (no padding). name@N or frame:N looks only in call N.", json!({"name": {"type": "string"}, "frame": {"type": "integer"}}), &["name"], true),
        t("backtrace", "The C call stack, innermost first: each call's function, the address it is at (for callers: the JSR) and its source line.", json!({}), &[], true),
        t("source", "Source lines around the PC (or file+line), each with its first address, a current-line mark and a breakpoint mark.", json!({"file": {"type": "string"}, "line": {"type": "integer"}, "n": {"type": "integer", "default": 10}}), &[], true),
        t("step_line", "Run to the start of the next source line: into calls, or with over:true over them (calls and interrupts run to their end). C lines when the PC is in C, else assembler lines; level forces one. Stops early at a breakpoint. Returns where it stopped, with the source text.", json!({"over": {"type": "boolean"}, "level": {"type": "string", "enum": ["c", "asm"]}, "max": {"type": "integer", "description": "instruction limit, default 5000000"}}), &[], false),
        t("finish", "Run until the current function returns (an RTS/RTI that leaves it), then report where.", json!({"max": {"type": "integer"}}), &[], false),
        // --- screen / input
        t("screen_text", "The text screen decoded to ASCII (follows the VIC bank and $D018).", json!({}), &[], true),
        t("screenshot", "Save a PNG of the current frame to path.", json!({"path": {"type": "string"}}), &["path"], false),
        t("type", "Type text as real key presses, frame-timed (\\r for RETURN).", json!({"text": {"type": "string"}, "hold": {"type": "integer"}, "gap": {"type": "integer"}}), &["text"], false),
        t("paste", "Put text into the KERNAL keyboard buffer (fast; only works while the KERNAL reads keys).", json!({"text": {"type": "string"}}), &["text"], false),
        t("keys", "Hold keys down for some frames, e.g. [\"SPACE\"], [\"RUN/STOP\",\"RESTORE\"], [\"F1\"], [\"CRSR DOWN\"]; joystick: [\"JOY2_UP\",\"JOY2_FIRE\"] (JOY1_/JOY2_ + UP DOWN LEFT RIGHT FIRE).", json!({"keys": {"type": "array", "items": {"type": "string"}}, "frames": {"type": "integer"}}), &["keys"], false),
        // --- state
        t("snapshot_save", "Save the whole machine (C64, drive with its disk, SID): in memory under a name, and/or with path to a .v64s file (ROMs are not stored; loading uses yours).", json!({"name": {"type": "string"}, "path": {"type": "string"}}), &[], false),
        t("snapshot_load", "Restore a snapshot from memory (name) or a .v64s file (path); it carries on exactly, cycle for cycle.", json!({"name": {"type": "string"}, "path": {"type": "string"}}), &[], false),
        t("snapshot_prg", "Write a runnable PRG of the machine as it is now: LOAD and RUN it on any C64 (or emulator) and the program carries on from here. Holds all 64 KB of RAM compressed, colour RAM, VIC-II, SID and CIA registers and the CPU state; not the 1541, SID envelopes or the exact raster position.", json!({"path": {"type": "string"}}), &["path"], false),
        t("cart", "The expansion port: attach inserts a .crt and resets (8K, 16K, Ultimax, Ocean, Magic Desk, EasyFlash, Simons' BASIC, Fun Play, Super Games, Epyx FastLoad, C64 Game System, Dinamic, and the freezers Action Replay, Atomic/Nordic Power, Retro/Nordic Replay); detach removes it; save writes the image back with what was written to its flash (EasyFlash); freeze:true presses a freezer's button (it pulls NMI after delay cycles, default 1, and maps itself in; run on to see its menu). Returns type, mode (8K/16K/Ultimax/off), banks, what the VIC-II sees, the freezer's state.", json!({"attach": {"type": "string"}, "detach": {"type": "boolean"}, "save": {"type": "string"}, "freeze": {"type": "boolean"}, "delay": {"type": "integer"}}), &[], false),
        t("snapshot_list", "List snapshots.", json!({}), &[], true),
        t("georam", "GeoRAM: paged RAM in the expansion port (VICE's; no DMA). 256 bytes show at $DE00-$DEFF; $DFFE picks the page (0-63) in a 16 KB block, $DFFF the block. size (KB: 64, 128, 256, 512, 1024, 2048, 4096; the original is 512) plugs one in, detach removes it, save/load write and read its RAM as a file. Takes a REU out (both answer at $DFxx). Returns size, page, block and the window's offset.", json!({"size": {"type": "integer"}, "detach": {"type": "boolean"}, "save": {"type": "string"}, "load": {"type": "string"}}), &[], false),
        t("port", "Control ports: plug a 1351 mouse or a pair of paddles into port 1 or 2 (device mouse, paddles, none), read through the SID's POT X/Y ($D419/$D41A, sampled every 512 cycles; CIA 1 PA6/7 pick the port). move [dx, dy] moves the mouse in counts (most drivers take two for a pixel; dy down), fed in at most 62 a frame. x/y (0-255) set the paddles. left/right hold the buttons down or release them until changed. Without arguments: both ports' state. Joysticks need no device here: use keys (JOY2_UP ...).", json!({"port": {"type": "integer", "enum": [1, 2]}, "device": {"type": "string", "enum": ["mouse", "paddles", "none"]}, "move": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "x": {"type": "integer", "minimum": 0, "maximum": 255}, "y": {"type": "integer", "minimum": 0, "maximum": 255}, "left": {"type": "boolean"}, "right": {"type": "boolean"}}), &[], false),
        t("reu", "RAM Expansion Unit at $DF00 (VICE's REU: 1700/1764/1750 and bigger; DMA on the C64's clock, cycle-exact against VIC-II DMA). size (KB: 128, 256, 512, 1024 ... 16384) plugs one in, detach removes it, save/load write and read its RAM as a file. Returns size, the REC registers, status, addresses, length, IRQ.", json!({"size": {"type": "integer"}, "detach": {"type": "boolean"}, "save": {"type": "string"}, "load": {"type": "string"}}), &[], false),
        t("pack", "Convert media into REU images (vera64-pack, the same as `vera64 pack`). kind audio: a WAV (in) into a REUAUDIO fmt-3 image (4-bit, rate Hz, 16000 default). kind video: 320x200 8-bit gray frames (raw) and an optional WAV (audio, 8 kHz 4-bit) into a BDV2 image for the BDVIDEO player: fps (24), size (16 MiB), cap (200), hyst (16), rawframes/audiodata (byte-identical replays), verify (default on: the finished image is decoded back and every frame compared). load:true puts the image straight into the REU (a big enough one goes in), ready for the player. The RADLANDS image converters (byte-identical to mkart.py / mc16.py / mkloadmc.py): kind art turns pictures (images: one path or a list) into 128x80 cell art in the folder out (art/N.rec, previews, arts.bin, art_off.bin, art.h; cap = tile pool, 80); with preview set it only converts the first picture to that preview PNG. kind plate: a picture (in) into a 160x200 multicolour plate (out: bg + bitmap + screen + colour RAM, 10,001 bytes; preview PNG, bg 0-15). kind screen: the same as the $A000 loading-screen PRG (10,002 bytes; bg must be 0); load:true puts it into RAM. Input PNG, BMP or PPM/PGM. Returns the report lines, the file and its size.", json!({"kind": {"type": "string", "enum": ["audio", "video", "art", "plate", "screen"]}, "in": {"type": "string"}, "images": {"anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}]}, "preview": {"type": "string"}, "bg": {"type": "integer", "minimum": 0, "maximum": 15}, "raw": {"type": "string"}, "out": {"type": "string"}, "rate": {"type": "integer"}, "fps": {"type": "integer"}, "audio": {"type": "string"}, "size": {"type": "integer"}, "cap": {"type": "integer"}, "hyst": {"type": "integer"}, "rawframes": {"type": "string"}, "audiodata": {"type": "string"}, "verify": {"type": "boolean"}, "load": {"type": "boolean"}}), &["kind", "out"], false),
        t("userport", "The user port: plug in sampler8 (VICE's 8-bit stereo sampler: $DD01 reads the audio feed as an 8-bit sample, silence $80; PA3 picks the channel, both carry the mono feed), sampler4 (VICE's 4-bit sampler: PB4-7 carry the top four bits while PA2 is driven low) or none. The samplers hear the WAV given to the audio tool as input (the same feed as the SID's EXT IN). Returns the device and whether a feed is playing.", json!({"device": {"type": "string", "enum": ["sampler8", "sampler4", "none"]}}), &[], false),
        t("roms", "The ROMs in use (basic, kernal, chargen, dos1541, dos1581) and the choices for each: the built-in ones (path \"open\": Open ROMs for basic, kernal and chargen, Pascual DOS for dos1541; fast loaders mostly need Commodore's) and the files in the ROM folder that fit (standard names first, then any file starting with the chip's name that has its size: a JiffyDOS kernal, a 1541-II DOS, a patched chargen). Give a chip a file path to use it, \"open\" for the built-in one, \"folder\" for the ROM folder's, or \"default\" for what VERA64 was started with (the built-in ones, or --roms DIR's own). basic and kernal work only as a pair: picking one from the other set moves the other too, and the reply's note says so. The machine then power cycles with them (apply:false waits for the next power cycle) and a disk in the drive stays in.", json!({"basic": {"type": "string"}, "kernal": {"type": "string"}, "chargen": {"type": "string"}, "dos1541": {"type": "string"}, "dos1581": {"type": "string"}, "apply": {"type": "boolean"}}), &[], false),
        t("tape", "The datasette (VICE's, cycle-exact: motor delays, wobble, long gaps; pulses on CIA 1 FLAG, sense on $01 bit 4). insert a .tap (or a .t64, whose file goes straight into memory); autostart inserts, presses PLAY and types LOAD + RUN; key play/stop/forward/rewind/record (the KERNAL turns the motor on itself while a key is down; release with stop first, as on a real C2N); new makes a blank tape to record onto (SAVE), save writes the image out as a .tap; seek moves to a byte of the pulse data at once; eject. Returns key, motor, sense, position, counter and length in seconds, pulses sent.", json!({"insert": {"type": "string"}, "autostart": {"type": "string"}, "key": {"type": "string", "enum": ["play", "stop", "forward", "rewind", "record"]}, "new": {"type": "string"}, "save": {"type": "string"}, "seek": {"type": "integer"}, "eject": {"type": "boolean"}, "file": {"type": "integer"}}), &[], false),
        // --- chips
        t("vic", "VIC-II state and model (with its cycles per line, lines per frame, clock and frame rate).", json!({}), &[], true),
        t("sprites", "All 8 sprites: position, enable, DMA, pointer, colour, multicolour, expansion, priority, collision registers.", json!({}), &[], true),
        t("cia", "CIA state (n = 1 or 2).", json!({"n": {"type": "integer", "enum": [1, 2]}}), &[], true),
        t("sid", "SID state without side effects: registers, per voice frequency/pulse/waveform/gate/ADSR/envelope level and state, filter, OSC3/ENV3, output. second plugs in a second SID for stereo at an address ($D420-$D7E0 or $DE00-$DFE0 in steps of $20; model 6581 or 8580, else the same as the first) or takes it out (\"off\"); recordings are then stereo WAVs, left $D400, right the second. n: 2 shows the second one's state.", json!({"second": {"anyOf": [addr(), {"type": "boolean"}]}, "model": {"type": "string", "enum": ["6581", "8580"]}, "n": {"type": "integer", "enum": [1, 2]}}), &[], false),
        t("audio", "The SID's sound. record:true starts collecting the 48 kHz output, save writes it as a WAV (and stops) — optional rate (1000..48000 Hz) and bits (8 or 16, default 16) sample the capture down, box-averaged, for a longer/smaller file; record:false discards. input:\"in.wav\" attaches a WAV to the SID's external audio input (EXT IN) and streams it from disk: PCM 8/16/24/32-bit or float, any rate, 1-8 channels mixed to mono, resampled to 48 kHz as it is read; loop (default true) repeats the playlist, level (0..2, default 1) is the gain; $D417 bit 3 (FILTEX) routes it into the filter sum and the $D418 mix bit passes it straight out, while the $D418 volume and filter modes apply inside the SID. queue names a file (or a list) to play next; with loop on the whole playlist repeats for ever. loop and level change them live; input_off detaches it (exactly zero input again). Returns the feed: attached, active, finished, file, files, index, queued, loop, level, seconds, duration, rate, channels, bits, fed, error.",
          json!({"record": {"type": "boolean"}, "save": {"type": "string"}, "rate": {"type": "integer", "minimum": 1000, "maximum": 48000}, "bits": {"type": "integer", "enum": [8, 16]}, "mono": {"type": "boolean"}, "input": {"type": "string"}, "queue": {"anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}]}, "loop": {"type": "boolean"}, "level": {"type": "number", "minimum": 0, "maximum": 2}, "input_off": {"type": "boolean"}}), &[], false),
        // --- the drive
        t("drive", "Drive state on device 8 (CPU, track, head, motor, IEC lines, and the VIAs of a 1541 or the CIA and WD1772 of a 1581). enable turns a drive on, type makes it a 1541 or 1581 (switched on fresh, no disk), attach inserts a .d64/.g64 or .d81 and brings the drive it needs, save writes the image with anything the drive wrote, detach removes the disk.",
          json!({"enable": {"type": "boolean"}, "type": {"type": "string", "enum": ["1541", "1581"]}, "attach": {"type": "string"}, "save": {"type": "string"}, "detach": {"type": "boolean"}}), &[], false),
        t("drive_mem", "Drive memory without side effects. 1541: RAM $0000-07FF, VIAs $1800/$1C00, ROM $C000. 1581: RAM $0000-1FFF, CIA $4000, WD1772 $6000, ROM $8000.", json!({"addr": addr(), "len": {"type": "integer"}}), &["addr"], true),
        t("drive_disasm", "Disassemble the drive's code (default from the drive PC).", json!({"addr": addr(), "n": {"type": "integer"}}), &[], true),
        t("drive_break_add", "Breakpoint in the drive's CPU; run then stops with stop=drive_breakpoint. Timing stays exact.", json!({"pc": addr()}), &["pc"], false),
        t("drive_break_del", "Delete a drive breakpoint (or all without pc).", json!({"pc": addr()}), &[], false),
        t("drive_break_list", "List drive breakpoints.", json!({}), &[], true),
        t("drive_log", "Drive event log with drive clocks: motor, head steps, speed zone, ATN. on/clear/n.", json!({"on": {"type": "boolean"}, "clear": {"type": "boolean"}, "n": {"type": "integer"}}), &[], false),
    ]
}

fn tool_list() -> Value {
    let list: Vec<Value> = tools()
        .into_iter()
        .map(|t| {
            let mut schema = json!({"type": "object", "properties": t.props});
            if !t.required.is_empty() {
                schema["required"] = json!(t.required);
            }
            json!({"name": t.name, "description": t.desc, "inputSchema": schema,
                   "annotations": {"readOnlyHint": t.read_only}})
        })
        .collect();
    json!({"tools": list})
}

fn b64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(A[(n >> 18) as usize & 63] as char);
        s.push(A[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { A[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { A[n as usize & 63] as char } else { '=' });
    }
    s
}

fn call(s: &mut Session, name: &str, args: &Map<String, Value>) -> Result<Value, String> {
    let mut req = Value::Object(args.clone());
    req["cmd"] = json!(name);
    handle(s, &req)
}

fn text_result(v: Value) -> Value {
    if v.is_object() {
        json!({"content": [{"type": "text", "text": v.to_string()}], "structuredContent": v})
    } else {
        json!({"content": [{"type": "text", "text": v.to_string()}]})
    }
}

fn screen(s: &mut Session) -> String {
    crate::server::screen_text(&s.m)
}

pub(crate) fn run_until_text(s: &mut Session, text: &str, max_frames: u64) -> Result<(bool, u64), String> {
    let want = text.to_ascii_uppercase();
    let mut n = 0;
    while n < max_frames {
        let r = handle(s, &json!({"cmd": "run", "frames": 5}))?;
        n += 5;
        if screen(s).to_ascii_uppercase().contains(&want) {
            return Ok((true, n));
        }
        if r["stop"] != "frames" {
            return Ok((false, n));
        }
    }
    Ok((false, n))
}

pub(crate) fn call_tool(s: &mut Session, name: &str, args: &Map<String, Value>) -> Result<Value, String> {
    let get_u = |k: &str, d: u64| args.get(k).and_then(|v| v.as_u64()).unwrap_or(d);
    let get_b = |k: &str, d: bool| args.get(k).and_then(|v| v.as_bool()).unwrap_or(d);
    match name {
        "profile_map" => {
            let (png, legend) = crate::profile::frame_map(s, get_u("scale", 2) as usize)?;
            Ok(json!({"content": [
                {"type": "image", "data": b64(&png), "mimeType": "image/png"},
                {"type": "text", "text": legend.to_string()}
            ]}))
        }
        "frame" => {
            let scale = get_u("scale", 2) as usize;
            let png = crate::shot::png_bytes(&s.m, scale).map_err(|e| e.to_string())?;
            let regs = handle(s, &json!({"cmd": "regs"}))?;
            let text = screen(s);
            Ok(json!({"content": [
                {"type": "image", "data": b64(&png), "mimeType": "image/png"},
                {"type": "text", "text": format!("screen:\n{}\nregs: {}", text, regs)}
            ]}))
        }
        "run_until_text" => {
            let text = args.get("text").and_then(|v| v.as_str()).ok_or("text")?;
            let (found, frames) = run_until_text(s, text, get_u("max_frames", 3000))?;
            Ok(text_result(json!({"found": found, "frames": frames, "screen": screen(s)})))
        }
        "load_disk" => {
            let path = args.get("path").and_then(|v| v.as_str()).ok_or("path")?;
            if get_b("reset", true) {
                handle(s, &json!({"cmd": "reset", "keep_cart": false}))?;
            }
            handle(s, &json!({"cmd": "drive", "attach": path}))?;
            let max = get_u("max_frames", 6000);
            let mut frames = 0;
            if get_b("autostart", true) {
                let (ok, n) = run_until_text(s, "READY.", 400)?;
                frames += n;
                if !ok {
                    return Err("no READY. prompt after reset".into());
                }
                let file = args.get("file").and_then(|v| v.as_str()).unwrap_or("*");
                handle(s, &json!({"cmd": "type", "text": format!("LOAD\"{}\",8,1\r", file)}))?;
                // wait for LOADING, then the next READY.
                let (_, n) = run_until_text(s, "LOADING", max)?;
                frames += n;
                let (ok, n) = run_until_text(s, "READY.", max)?;
                frames += n;
                if !ok {
                    return Ok(text_result(json!({"loaded": false, "frames": frames, "screen": screen(s)})));
                }
                handle(s, &json!({"cmd": "type", "text": "RUN\r"}))?;
                handle(s, &json!({"cmd": "run", "frames": 50}))?;
                frames += 50;
            }
            Ok(text_result(json!({"loaded": true, "frames": frames, "screen": screen(s)})))
        }
        _ => {
            if !tools().iter().any(|t| t.name == name) {
                return Err(format!("unknown tool {}", name));
            }
            call(s, name, args).map(text_result)
        }
    }
}

/// Handle one JSON-RPC message; None for notifications.
fn dispatch(s: &mut Session, msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned()?;
    let method = msg["method"].as_str().unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(json!({}));
    let result: Result<Value, (i64, String)> = match method {
        "initialize" => {
            let want = params["protocolVersion"].as_str().unwrap_or("");
            let ver = if PROTOCOLS.contains(&want) { want } else { PROTOCOLS[1] };
            Ok(json!({
                "protocolVersion": ver,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "vera64", "title": "VERA64 C64 emulator", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "VERA64 is a cycle-exact C64 + 1541/1581 + SID emulator (matched against VICE 3.7.1). Start with load_disk (or reset + run_until_text READY.), look with frame (an image: games with their own fonts don't decode as text), then use breakpoints/watches, mem, disasm and snapshots to debug. Addresses accept $hex, 0xhex, loaded symbol names, and file.c:LINE after debuginfo (cc65 or KickAssembler debug info: then where, source, step_line and finish debug at the source level)."
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(tool_list()),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = params["arguments"].as_object().cloned().unwrap_or_default();
            match call_tool(s, name, &args) {
                Ok(v) => Ok(v),
                Err(e) => Ok(json!({"content": [{"type": "text", "text": e}], "isError": true})),
            }
        }
        _ => Err((-32601, format!("method not found: {}", method))),
    };
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err((code, m)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": m}}),
    })
}

pub fn new_session(roms: &str, setup: impl FnOnce(&mut Session)) -> Session {
    let mut s = match Session::new(roms) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("vera64 mcp: {}", e);
            std::process::exit(1);
        }
    };
    setup(&mut s);
    s
}

/// Run the MCP server on stdin/stdout.
pub fn serve_stdio(roms: &str, setup: impl FnOnce(&mut Session)) {
    let mut s = new_session(roms, setup);
    eprintln!("vera64 MCP server ready (stdio)");
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => dispatch(&mut s, &msg),
            Err(e) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("parse error: {}", e)}})),
        };
        if let Some(r) = reply {
            if writeln!(out, "{}", r).is_err() {
                break;
            }
            let _ = out.flush();
        }
    }
}

/// MCP Streamable HTTP (POST /mcp, JSON responses), for agents on another
/// machine. One emulator shared by all clients; bind to 127.0.0.1 unless told.
pub fn serve_http(roms: &str, bind: &str, token: Option<String>, setup: impl FnOnce(&mut Session)) {
    let s = new_session(roms, setup);
    let l = crate::server::listen(bind, "--http ADDR:PORT");
    serve_http_shared(std::sync::Arc::new(std::sync::Mutex::new(s)), l, token);
}

/// Serve an emulator that someone else (the GUI) also runs. The session is
/// locked for each request.
pub fn serve_http_shared(sess: std::sync::Arc<std::sync::Mutex<Session>>, l: std::net::TcpListener, token: Option<String>) {
    use std::io::Read;
    let bind = l.local_addr().map(|a| a.to_string()).unwrap_or_default();
    eprintln!("vera64 MCP server on http://{}/mcp", bind);
    for conn in l.incoming() {
        let Ok(mut conn) = conn else { continue };
        let mut r = std::io::BufReader::new(conn.try_clone().unwrap());
        loop {
            // request line + headers
            let mut line = String::new();
            if r.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 2 {
                break;
            }
            let (method, path) = (parts[0].to_string(), parts[1].to_string());
            let mut len = 0usize;
            let mut keep = true;
            let mut origin_ok = true;
            let mut auth_ok = token.is_none();
            loop {
                let mut h = String::new();
                if r.read_line(&mut h).unwrap_or(0) == 0 {
                    keep = false;
                    break;
                }
                let h = h.trim_end();
                if h.is_empty() {
                    break;
                }
                if let Some((k, v)) = h.split_once(':') {
                    let k = k.trim().to_ascii_lowercase();
                    if k == "content-length" {
                        len = v.trim().parse().unwrap_or(0);
                    } else if k == "connection" && v.trim().eq_ignore_ascii_case("close") {
                        keep = false;
                    } else if k == "origin" {
                        // DNS-rebinding guard: browsers send Origin; only local pages may talk to us
                        let o = v.trim();
                        origin_ok = o.starts_with("http://127.0.0.1") || o.starts_with("http://localhost") || o == "null";
                    } else if k == "authorization" {
                        if let Some(t) = &token {
                            auth_ok = v.trim() == format!("Bearer {}", t);
                        }
                    }
                }
            }
            let mut body = vec![0u8; len];
            if r.read_exact(&mut body).is_err() {
                break;
            }
            let (status, ctype, out): (&str, &str, String) = if !origin_ok {
                ("403 Forbidden", "text/plain", "origin not allowed".into())
            } else if !auth_ok {
                ("401 Unauthorized", "text/plain", "bearer token required".into())
            } else if !path.starts_with("/mcp") {
                ("404 Not Found", "text/plain", "not found".into())
            } else if method != "POST" {
                ("405 Method Not Allowed", "text/plain", "POST JSON-RPC to /mcp".into())
            } else {
                match serde_json::from_slice::<Value>(&body) {
                    Ok(Value::Array(batch)) => {
                        let mut g = sess.lock().unwrap_or_else(|e| e.into_inner());
                        let rs: Vec<Value> = batch.iter().filter_map(|m| dispatch(&mut g, m)).collect();
                        if rs.is_empty() { ("202 Accepted", "application/json", String::new()) } else { ("200 OK", "application/json", Value::Array(rs).to_string()) }
                    }
                    Ok(msg) => match dispatch(&mut sess.lock().unwrap_or_else(|e| e.into_inner()), &msg) {
                        Some(rv) => ("200 OK", "application/json", rv.to_string()),
                        None => ("202 Accepted", "application/json", String::new()),
                    },
                    Err(e) => ("400 Bad Request", "application/json",
                               json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("parse error: {}", e)}}).to_string()),
                }
            };
            let head = format!("HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{}\r\n",
                               status, ctype, out.len(), if keep { "" } else { "Connection: close\r\n" });
            if conn.write_all(head.as_bytes()).is_err() || conn.write_all(out.as_bytes()).is_err() {
                break;
            }
            if !keep {
                break;
            }
        }
    }
}
