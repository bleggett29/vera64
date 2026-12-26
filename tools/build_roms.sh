#!/bin/sh
# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
# Build the built-in ROMs and put them in core/roms/: the C64's from open-roms/, the 1541's
# DOS from dos1541/ (that one needs cc65's ca65 and ld65, and is left alone without them).
# Needs make, gcc and g++ (the Open ROMs tree brings its own assembler).
#   tools/build_roms.sh           build and copy; then cargo build compiles them in
#   tools/build_roms.sh --check   build and only say whether core/roms/ matches the source
set -e
cd "$(dirname "$0")/.."
if ! make -C open-roms build/kernal_c64.rom build/basic_c64.rom >open-roms/build.log 2>&1; then
  tail -n 20 open-roms/build.log; exit 1
fi
rm -f open-roms/build.log
rc=0
for f in basic_c64.rom kernal_c64.rom; do
  if cmp -s open-roms/build/$f core/roms/$f; then echo "$f: up to date"
  elif [ "$1" = --check ]; then echo "$f: core/roms/ differs from the source"; rc=1
  else cp open-roms/build/$f core/roms/$f; echo "$f: updated"; fi
done
cmp -s open-roms/bin/chargen_openroms.rom core/roms/chargen_openroms.rom && echo "chargen_openroms.rom: up to date" || { echo "chargen_openroms.rom: differs from open-roms/bin"; rc=1; }
if command -v ca65 >/dev/null 2>&1; then
  T=$(mktemp -d)
  ca65 -o "$T/dos.o" dos1541/src/dos.s && ld65 -C dos1541/src/dos1541.cfg -o "$T/dos.bin" "$T/dos.o"
  if cmp -s "$T/dos.bin" core/roms/dos1541_pascual.rom; then echo "dos1541_pascual.rom: up to date"
  elif [ "$1" = --check ]; then echo "dos1541_pascual.rom: core/roms/ differs from the source"; rc=1
  else cp "$T/dos.bin" core/roms/dos1541_pascual.rom; cp "$T/dos.bin" dos1541/dos.bin; echo "dos1541_pascual.rom: updated"; fi
  rm -f "$T/dos.o" "$T/dos.bin"; rmdir "$T"
else echo "dos1541_pascual.rom: not checked (no ca65)"; fi
exit $rc
