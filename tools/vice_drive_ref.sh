#!/bin/sh
# (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team. GPL-3.0-or-later.
# Record VICE x64sc reference traces of a true-drive LOAD for lockstep comparison:
# a 1541, or a 1581 for a .d81.
#   tools/vice_drive_ref.sh ROMDIR OUTDIR DISK [N]
# Boots 983040 instructions, puts LOAD"*",8 + RETURN in the keyboard buffer,
# runs N more instructions (default 2000000), then writes:
#   OUTDIR/ram.bin     VICE's power-on RAM (load it into vera64 with --ram)
#   OUTDIR/trace.txt   the C64's last N instructions
#   OUTDIR/dtrace.txt  every drive instruction since the drive's reset (second run)
# Needs an X display (e.g. Xvfb) like the other VICE scripts.
set -e
R=$1; O=$2; D=$3; N=${4:-2000000}
mkdir -p "$O"
case "$D" in *.d81) T=1581 ;; *) T=1541 ;; esac
DRV="-dos1541 $R/dos1541-325302-01_901229-05.bin -dos1581 $R/dos1581-318045-02.bin -drive8type $T -drive8truedrive +virtualdev8 -8 $D"
ROMS="-kernal $R/kernal-901227-03.bin -basic $R/basic-901226-01.bin -chargen $R/chargen-901225-01.bin"
KEYS='> 0277 4c 4f 41 44 22 2a 22 2c 38 0d
> 00c6 0a'
Z=$(printf '%x' "$N")
# run 1: C64 history (drive entries share the buffer, so keep it large)
printf 'bank ram\nbsave "%s/ram.bin" 0 0000 ffff\nbank cpu\nz f0000\n%s\nz %s\nchis %d\nquit\n' \
  "$O" "$KEYS" "$Z" 8000000 > "$O/cmds_c64.txt"
rm -f "$O/mon_c64.log"
x64sc -default +easyflashcrtwrite $VICE_ARGS $ROMS +sound $DRV -initbreak reset -moncommands "$O/cmds_c64.txt" \
  -monlog -monlogname "$O/mon_c64.log" -monchislines 8000000 -warp >/dev/null 2>&1 || true
grep '^\.C:' "$O/mon_c64.log" | tail -n "$N" > "$O/trace.txt"
# run 2: drive history (the history buffer is shared, so the drive gets its own run)
printf 'z f0000\n%s\nz %s\ndevice 8:\nchis 8000000\nquit\n' "$KEYS" "$Z" > "$O/cmds_drv.txt"
rm -f "$O/mon_drv.log"
x64sc -default +easyflashcrtwrite $VICE_ARGS $ROMS +sound $DRV -initbreak reset -moncommands "$O/cmds_drv.txt" \
  -monlog -monlogname "$O/mon_drv.log" -monchislines 8000000 -warp >/dev/null 2>&1 || true
grep '^\.8:' "$O/mon_drv.log" > "$O/dtrace.txt"
rm -f "$O/mon_c64.log" "$O/mon_drv.log"
wc -l "$O/trace.txt" "$O/dtrace.txt"
