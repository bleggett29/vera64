#!/bin/sh
# (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team. GPL-3.0-or-later.
# Commercial tapes with their own loaders, loaded in VERA64 and x64sc in
# lockstep (checkpoint every K instructions), each up to its title screen.
# The tapes aren't part of VERA64: point TAPES at a folder holding any of
#   ghostbusters.tap   (Activision 1984: KERNAL header, then its own loader)
#   giana_sisters.tap  (Time Warp loader; waits twice on SPACE)
#   airwolf2.tap       (Novaload)
# from the Ultimate Tape Archive. Usage: tools/tape_games.sh ROMDIR TAPES [BINARY]
# Needs x64sc and an X display.
R=${1:?rom dir}; T=${2:?folder with the .tap files}; B=${3:-./target/release/vera64}
D=tests/scripts/data/blank.d64
rc=0
run() { # NAME FILE ARGS...
  n=$1; f=$2; shift 2
  [ -f "$T/$f" ] || { echo "$n: $T/$f not there, skipped"; return; }
  echo "$n:"
  python3 tools/vice_cp.py --no-drive --roms "$R" --disk $D --tape "$T/$f" --out /tmp/v64game_$n --vera $B "$@" \
    | grep -E "mismatch|checkpoints" || rc=1
}
run ghostbusters ghostbusters.tap --n 120000000 --every 150000 --keys '0:LOAD\r'
# RUN once the boot file "LADER" is in; SPACE for the loader's waits is CIA 1
# port B bit 4 driven low (DDR bit 4 out, data 0), the same in both, then let go
run giana giana_sisters.tap --n 300000000 --every 150000 --keys '0:LOAD\r' --keys '49950000:RUN\r' \
  --poke-at '109950000:dc03=10,dc01=00' --poke-at '112050000:dc03=00'
run airwolf2 airwolf2.tap --n 450000000 --every 300000 --keys '0:LOAD\r'
exit $rc
