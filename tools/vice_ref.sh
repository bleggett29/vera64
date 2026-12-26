#!/bin/sh
# (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team. GPL-3.0-or-later.
# Record a VICE x64sc reference trace for lockstep comparison.
#   tools/vice_ref.sh ROMDIR OUTDIR [PRG ENTRY_HEX N]
# Without a PRG: traces 983040 instructions from power-on (boot to READY and beyond).
# With a PRG: boots 983040 instructions, loads PRG, jumps to ENTRY, traces N instructions.
# Set VICE_WAV=path to run with sound on and record it.
# Writes OUTDIR/ram.bin (VICE's power-on RAM, with its random bits) and OUTDIR/trace.txt.
set -e
R=$1; O=$2; PRG=$3; ENTRY=$4; N=${5:-500000}
mkdir -p "$O"
{
  echo 'bank ram'; echo "bsave \"$O/ram.bin\" 0 0000 ffff"; echo 'bank cpu'
  if [ -n "$PRG" ]; then
    echo 'z f0000'; echo "l \"$PRG\" 0"; echo "r pc = $ENTRY"
    printf 'z %x\nchis %d\n' "$N" "$N"
  else
    echo 'z f0000'; echo 'chis 983040'
  fi
  echo quit
} > "$O/cmds.txt"
rm -f "$O/mon.log"
# VICE_WAV=file: sound on, recorded to file (VICE writes no samples in warp, so no warp)
if [ -n "$VICE_WAV" ]; then SND="-sounddev wav -soundarg $VICE_WAV"; WARP=""; else SND="+sound"; WARP="-warp"; fi
x64sc -default +easyflashcrtwrite $VICE_ARGS -kernal "$R/kernal-901227-03.bin" -basic "$R/basic-901226-01.bin" \
  -chargen "$R/chargen-901225-01.bin" $SND -initbreak reset -moncommands "$O/cmds.txt" \
  -monlog -monlogname "$O/mon.log" -monchislines 2000000 $WARP >/dev/null 2>&1 || true
if [ -n "$PRG" ]; then skip=3; else skip=1; fi
grep '^\.C:' "$O/mon.log" | sed "1,${skip}d" > "$O/trace.txt"
wc -l "$O/trace.txt"
