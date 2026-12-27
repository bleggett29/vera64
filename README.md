<p align="center"><img src="assets/vera64-logo.png" width="112" alt="VERA64 logo"></p>

# VERA64

A cycle-exact Commodore 64 for developers and their AI agents, written in Rust and
ported from VICE's x64sc. It is a debugger first. The emulator is the byproduct.

**[Try the emulator in your browser](https://bleggett29.github.io/vera64/)**: no install and no ROMs to find.
The web page is the emulator only. The debugger, MCP server, profiler and scripted tests are
in the desktop build; see [Build and run](#build-and-run).

![VERA64 at its start screen](docs/boot.png)

## What makes it different

- **Built to be driven by a program.** A JSON debug server, a command-line client and an MCP
  server give an agent breakpoints, watches, memory, disassembly, the 1541's own CPU,
  screenshots and the decoded text screen.
- **Source-level debugging and profiling** for cc65 and KickAssembler programs.
- **Scripted tests** for C64 software: type, wait for text, and check memory, pictures and sound.
- **Runs out of the box.** The C64 and 1541 ROMs are built in and free. No Commodore ROMs are included.
- **Checked against VICE 3.7.1**, down to the clock cycle.

It emulates the 6510, VIC-II (PAL, NTSC, PAL-N), CIAs, SID (reSID 1.0, one or two chips),
true-drive 1541 and 1581, datasette, cartridges including EasyFlash and freezers, REU, GeoRAM,
mouse and paddles.

## Download

Ready-made programs are under [Releases](https://github.com/bleggett29/vera64/releases/latest):
Linux x86-64, Linux ARM64 (Raspberry Pi 4 and 5 with a 64-bit system, DGX Spark and the like), 64-bit
Windows, Windows 11 ARM, and macOS on Apple Silicon and Intel.
Unpack and run; there is nothing to install. The Windows programs are not signed, so SmartScreen may
warn the first time. The macOS programs are not notarized, so macOS blocks them after a download. To
allow them, run this in Terminal, in the unpacked folder: `xattr -dr com.apple.quarantine .`

## Build and run

You need a current Rust toolchain.

```
git clone https://github.com/bleggett29/vera64.git
cd vera64
cargo build --release
./target/release/vera64-gui                    # the desktop emulator
./target/release/vera64 serve --port 6510      # the debug server
./target/release/vera64 mcp                    # MCP over stdio
./target/release/vera64 test --roms open tests/scripts    # the test scripts
```

On Debian or Ubuntu the GUI also needs `libasound2-dev` and `pkg-config`. For the command-line
tools alone, use `cargo build --release -p vera64-dbg`.

To give it to an MCP client:

```json
{
  "mcpServers": {
    "vera64": { "command": "/path/to/vera64", "args": ["mcp"] }
  }
}
```

## ROMs

The built-in set starts without any files. Many fast loaders need Commodore's own 1541 DOS, and
`.d81` disks need the 1581's ROM. Neither is supplied. If you have them, put them in a folder
called `roms`; see "The built-in ROMs" in the [reference](docs/REFERENCE.md).

## Documentation

- [AGENTS.md](AGENTS.md): start here if you are an AI agent, or point yours at it
- [Reference](docs/REFERENCE.md): every command, option and file format, what was checked
  against VICE, and what each feature needs on real hardware
- [Guide (PDF)](https://github.com/bleggett29/vera64/releases/latest/download/vera64-guide.pdf): driving VERA64 from an agent or by hand ([HTML source](docs/vera64-guide.html))

## Credits and license

(C) 2026 VERA Labs by Brian Scott. Derived from [VICE](https://vice-emu.sourceforge.io/),
(C) the VICE Team. Licensed under the GNU GPL v3 or later; see [COPYING](COPYING).

- C64 ROMs: [Open ROMs](https://github.com/MEGA65/open-roms) (LGPL v3 or later, in part MIT),
  with the BASIC finished from Microsoft's 6502 BASIC source (MIT)
- 1541 DOS: Pascual Candel Palazón's clean-room DOS (MIT), finished by VERA Labs
- SID: reSID by Dag Lem
