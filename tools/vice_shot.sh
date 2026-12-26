#!/bin/sh
# (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team. GPL-3.0-or-later.
# VICE screenshot of a PRG at an absolute cycle count (VICE -limitcycles).
#   tools/vice_shot.sh ROMDIR OUTDIR PRG ENTRY_HEX CYCLES
# Writes OUTDIR/ram.bin and OUTDIR/vice.png.
R=$1; O=$2; PRG=$3; ENTRY=$4; C=$5
mkdir -p "$O"
printf 'bank ram\nbsave "%s/ram.bin" 0 0000 ffff\nbank cpu\nz f0000\nl "%s" 0\nr pc = %s\nx\n' "$O" "$PRG" "$ENTRY" > "$O/cmds.txt"
rm -f "$O/vice.png"
x64sc -default +easyflashcrtwrite $VICE_ARGS -kernal "$R/kernal-901227-03.bin" -basic "$R/basic-901226-01.bin" \
  -chargen "$R/chargen-901225-01.bin" +sound -initbreak reset -moncommands "$O/cmds.txt" \
  -limitcycles "$C" -exitscreenshot "$O/vice.png" -warp >/dev/null 2>&1 || true
ls -l "$O/vice.png"
