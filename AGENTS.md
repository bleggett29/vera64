# AGENTS.md

VERA64 is a cycle-exact Commodore 64 (with true-drive 1541 and 1581) made to be driven by
programs like you. Part 1 is for using it to run, test and debug C64 software. Part 2 is for
changing VERA64 itself.

Every command, option and test step is in `docs/REFERENCE.md`. It is long: search it, don't read it whole.

## Part 1: using VERA64

### Get it

Ready-made programs: https://github.com/bleggett29/vera64/releases/latest (Linux x86-64 and
ARM64, Windows). From source: `cargo build --release -p vera64-dbg` gives `target/release/vera64`.
No ROM files are needed. The web page is the emulator only and can't be driven.

### Pick a way in

| You have | Use |
|---|---|
| an MCP client | `vera64 mcp` (stdio), or `vera64 mcp --http 127.0.0.1:6464` |
| a shell | `vera64 serve --port 6510`, then `vera64 ctl COMMAND` |
| your own code | the same server: one JSON object per line over TCP, one reply per line |
| a person watching | `vera64-gui --mcp 127.0.0.1:6464`: you both work on the same machine |
| a check to repeat | a `.v64t` script and `vera64 test` |

### A first session from a shell

Run this in the folder where you unpacked a download; `examples/hello.prg` comes with it (in the
source tree it is `tests/scripts/data/tape/hello.prg`). Put the folder on the PATH or write
`./vera64` (`.\vera64.exe` on Windows).

```
vera64 serve --port 6510 &
vera64 ctl wait READY.                  # run until this text is on the screen
vera64 ctl load examples/hello.prg      # a PRG into RAM; for a disk: ctl disk FILE.d64
vera64 ctl break '$ffd2'                # stop where the KERNAL prints a character. Quote $ or the shell eats it
vera64 ctl paste 'RUN\r'                # \r is RETURN. Nothing happens yet: time stands still
vera64 ctl run 5s                       # says "stopped: breakpoint" long before the 5 seconds are over
vera64 ctl regs                         # A holds the character to be printed
vera64 ctl dis                          # the code at the PC
vera64 ctl call snapshot_save name=here # come back to this moment with: call snapshot_load name=here
vera64 ctl unbreak all
vera64 ctl run 1s                       # says "stopped: frames": the time was up
vera64 ctl screen                       # the text screen as text: TAPE LOAD OK
vera64 ctl shot now.png                 # the picture
vera64 ctl call quit
```

For your own program, break at an address of its code, or at a label once you have loaded its symbols (below).
If a port is taken, use another one: `serve --port 6610`, then `ctl --port 6610 COMMAND` or set `VERA64_PORT=6610`.

`vera64 ctl help` lists the rest. `ctl call NAME key=value` reaches every command of the debug server.

### What to know before you start

- **Time stands still between your commands.** With `serve` and `mcp` the machine moves only when you
  `run`, `step` or wait for something. After typing, you have to run it to see an effect. In the
  window (`vera64-gui`) it runs by itself.
- **It is deterministic.** The same steps give the same result to the cycle. So don't retry a
  failure hoping for luck; take a snapshot before the trouble and branch from there.
- **Wait for a condition, not a guess.** Use wait-for-text or `run` with `until` or a breakpoint. A `run`
  without a limit stops after 60 seconds of C64 time.
- **`paste` needs the KERNAL.** It fills the KERNAL's keyboard buffer. A game that scans the keyboard
  itself needs `type` or `keys` (real key presses). Joysticks are keys too: `JOY2_FIRE`.
- **`screen_text` reads the KERNAL's font.** For a game with its own font or a bitmap, look at the
  picture (`frame` in MCP, `ctl shot`), or give `screen_text` an `offset`.
- **Memory is seen as the CPU sees it**, so BASIC or KERNAL ROM may cover what you look for. Add
  `bank:"ram"` for the RAM underneath. `mem_write` writes RAM; to reach a chip such as `$d020`, add `io:true`
  (from a shell: `ctl peek`, `ctl poke`, and `ctl poke '$d020' 02 --io`).
- **Load symbols early.** `symbols` takes cc65 (`ld65 -Ln`) or VICE labels. `debuginfo` takes cc65
  (`ld65 --dbgfile`, compiled with `-g`) or KickAssembler debug info, and then `game.c:120` works as an address.
- **Paths are on the machine where VERA64 runs**, relative to the folder it was started in.
- **Disk writes stay in memory** until you save the image (`drive` with `save`). Your file is never changed behind your back.

### When something doesn't load

- A fast loader that hangs or is slow: the built-in 1541 DOS is not Commodore's, and many fast
  loaders need the original. If the user has one, put it in a folder and use `--roms open:FOLDER`.
- `.d81` disks need the 1581's ROM from the user, in the same way.
- Never download Commodore ROMs or commit them. Ask the user for their own.
- A crash when a loader falls back to the KERNAL: see "A KERNAL fallback needs the interrupt under
  control" in the reference.

### Leave a test behind

When you fix something, write it down as a script, so it stays fixed. To try this one, save it as
`examples/hello.v64t`, next to `hello.prg`; file names in a script are relative to the script:

```
# hello.v64t
name "prints its greeting"
prg hello.prg run
wait "TAPE LOAD OK" timeout 10s
expect text "READY."
expect border 6
```

`vera64 test examples/hello.v64t` exits with 0 when everything passed and 1 when something failed. A missing golden picture or sound is written on the first run, so look at it before you
trust it.

### Safety

The debug server has no password and can read and write files. It listens on 127.0.0.1; leave it there and use
SSH from elsewhere. For MCP on a network, set `--token`.

## Part 2: changing VERA64

### Where things are

| Folder | What |
|---|---|
| `core/` | the machine: CPU, VIC-II, SID, CIAs, drives, cartridges, tape. No I/O, also builds to WebAssembly |
| `dbg/` | the `vera64` program: debug server, `ctl`, MCP, test runner, profiler |
| `gui/` | the window |
| `web/` | the web page |
| `pack/` | converters for REU audio, video and pictures. Keep them out of `core/` |
| `open-roms/`, `dos1541/` | source of the built-in ROMs, assembled into `core/roms/` |
| `tests/scripts/` | test scripts, the first thing to run and to add to |

### Build and check

```
cargo build --release
./target/release/vera64 test --roms open tests/scripts
tools/build_roms.sh --check
```

The scripts must end with 0 failed. Skipped ones need ROMs or disks that aren't in this repository.
On Debian and Ubuntu the window needs `libasound2-dev` and `pkg-config`.
`tools/check.sh` is the long run: it also needs Commodore ROMs and, for the timing comparison, VICE 3.7.1.

### Rules

1. **No Commodore ROMs, no commercial games or tapes**, not in the repository, a test, a release or an issue.
2. **The built-in ROMs are clean-room.** For `open-roms/` and `dos1541/`, don't read or copy
   Commodore's ROMs or a disassembly of them. Work from documentation and from how the originals behave
   from the outside.
3. **Don't edit `core/roms/*.rom`.** Change the source and run `tools/build_roms.sh`.
4. **VICE 3.7.1 is the judge of timing.** Don't change a cycle count to make one program work; find
   out what VICE does.
5. **Don't use `test --update` to turn a failure green.** Update a golden file only when the new
   output is right and you can say why.
6. A new debug-server command also goes into `dbg/src/mcp.rs` and the table in `docs/REFERENCE.md`.
7. A fixed bug gets a test script.
8. New files start with a copyright and `GPL-3.0-or-later` line like their neighbours.
9. No personal data, machine names or absolute home paths in files or commit messages.

### Releases

Pushing a tag `stage-N` builds, tests and publishes the downloads (`.github/workflows/release.yml`).
Tags, releases, the `gh-pages` branch and rewriting history are the maintainer's call: ask first.
