#!/bin/sh
# (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team. GPL-3.0-or-later.
# Run all checks (stages 1-34). Usage: tools/check.sh ROMDIR [TESTDIR]
#  TESTDIR may contain: klaus/6502_functional_test.bin, lorenz/ (the 2.15 suite files)
# VICE lockstep checks run when x64sc is on PATH (needs an X display, e.g. xvfb-run).
set -e
R=${1:?rom dir}; T=${2:-tests/data}
cargo build --release
B=./target/release/vera64
# The lockstep checks below compare with x64sc 3.7.1, so VERA64 runs its SID
# with 3.7.1's exact oscillator read-back (see core sid::VICE371); its own
# test scripts and the MCP check run without it, on the default behaviour.
export VERA64_SID_VICE371=1
if [ -f "$T/klaus/6502_functional_test.bin" ]; then
  KLAUS_BIN="$T/klaus/6502_functional_test.bin" cargo test --release --test klaus -- --nocapture
fi
if [ -d "$T/lorenz" ]; then
  $B lorenz --roms "$R" --dir "$T/lorenz" --cia-old | tail -n 30
fi
if command -v x64sc >/dev/null; then
  tools/vice_ref.sh "$R" /tmp/v64ref
  $B trace --roms "$R" --ram /tmp/v64ref/ram.bin --n 983040 --out /tmp/v64ref/vera.txt
  python3 tools/cmptrace.py /tmp/v64ref/trace.txt /tmp/v64ref/vera.txt
  ca65 -o /tmp/vicstress.o tests/vicstress.s && ld65 -t none -o /tmp/vicstress.bin /tmp/vicstress.o
  python3 -c "b=open('/tmp/vicstress.bin','rb').read();open('/tmp/vicstress.prg','wb').write(bytes([0x10,0x08])+b)"
  tools/vice_ref.sh "$R" /tmp/v64ref2 /tmp/vicstress.prg 0810 500000
  $B trace --roms "$R" --ram /tmp/v64ref2/ram.bin --skip 983041 --pad 2 --load /tmp/vicstress.prg --pc 0810 --n 500000 --out /tmp/v64ref2/vera.txt
  python3 tools/cmptrace.py /tmp/v64ref2/trace.txt /tmp/v64ref2/vera.txt
  ca65 -o /tmp/gfxtest.o tests/gfxtest.s && ld65 -t none -o /tmp/gfxtest.bin /tmp/gfxtest.o
  python3 -c "b=open('/tmp/gfxtest.bin','rb').read();open('/tmp/gfxtest.prg','wb').write(bytes([0x10,0x08])+b)"
  for model in c64c c64; do
    if [ $model = c64 ]; then export VICE_ARGS="-model c64"; else export VICE_ARGS=""; fi
    for C in 4500000 6123457; do
      tools/vice_shot.sh "$R" /tmp/v64shot_$model$C /tmp/gfxtest.prg 0810 $C >/dev/null
      $B trace --roms "$R" --model $model --ram /tmp/v64shot_$model$C/ram.bin --skip 983041 --pad 2 \
        --load /tmp/gfxtest.prg --pc 0810 --until-clk $C --png /tmp/v64shot_$model$C/vera.png 2>/dev/null
      echo "$model @$C: $(python3 tools/cmpshot.py /tmp/v64shot_$model$C/vice.png /tmp/v64shot_$model$C/vera.png | head -1)"
    done
    tools/vice_ref.sh "$R" /tmp/v64gfx_$model /tmp/gfxtest.prg 0810 1500000 >/dev/null
    $B trace --roms "$R" --model $model --ram /tmp/v64gfx_$model/ram.bin --skip 983041 --pad 2 \
      --load /tmp/gfxtest.prg --pc 0810 --n 1500000 --out /tmp/v64gfx_$model/vera.txt
    python3 tools/cmptrace.py /tmp/v64gfx_$model/trace.txt /tmp/v64gfx_$model/vera.txt
  done
fi
# stage 3: true-drive 1541 LOAD from a .d64, both CPUs in lockstep with VICE
if command -v x64sc >/dev/null && command -v c1541 >/dev/null; then
  python3 -c "import random;random.seed(7);open('/tmp/v64big.prg','wb').write(bytes([0,0x20])+bytes(random.getrandbits(8) for _ in range(20000)))"
  rm -f /tmp/v64test.d64
  c1541 -format "vera64,v6" d64 /tmp/v64test.d64 -write /tmp/vicstress.prg vicstress \
    -write /tmp/gfxtest.prg gfxtest -write /tmp/v64big.prg big >/dev/null
  unset VICE_ARGS
  tools/vice_drive_ref.sh "$R" /tmp/v64drv /tmp/v64test.d64 2000000
  $B trace --roms "$R" --d64 /tmp/v64test.d64 --ram /tmp/v64drv/ram.bin --skip 983040 \
    --poke 0277=4c4f4144222a222c380d,00c6=0a --n 2000000 \
    --out /tmp/v64drv/vera.txt --dtrace /tmp/v64drv/vera_d.txt
  echo "1541:"; python3 tools/cmptrace.py /tmp/v64drv/dtrace.txt /tmp/v64drv/vera_d.txt
  echo "C64 during LOAD:"; python3 tools/cmptrace.py /tmp/v64drv/trace.txt /tmp/v64drv/vera.txt
fi
# stage 30: a 1581 with a .d81: LOAD in lockstep, then format, write, read, SAVE, scratch, validate
if command -v x64sc >/dev/null && command -v c1541 >/dev/null && [ -f "$R/dos1581-318045-02.bin" ]; then
  rm -f /tmp/v64test.d81
  c1541 -format "vera81,81" d81 /tmp/v64test.d81 -write /tmp/vicstress.prg vicstress -write /tmp/v64big.prg big >/dev/null
  tools/vice_drive_ref.sh "$R" /tmp/v64d81 /tmp/v64test.d81 2000000
  $B trace --roms "$R" --d64 /tmp/v64test.d81 --ram /tmp/v64d81/ram.bin --skip 983040 \
    --poke 0277=4c4f4144222a222c380d,00c6=0a --n 2000000 \
    --out /tmp/v64d81/vera.txt --dtrace /tmp/v64d81/vera_d.txt
  echo "1581:"; python3 tools/cmptrace.py /tmp/v64d81/dtrace.txt /tmp/v64d81/vera_d.txt
  echo "C64 during 1581 LOAD:"; python3 tools/cmptrace.py /tmp/v64d81/trace.txt /tmp/v64d81/vera.txt
  rm -f /tmp/v64d81/*trace.txt /tmp/v64d81/vera*.txt
  if command -v petcat >/dev/null; then
    petcat -w2 -o /tmp/v64d81.prg -- tests/d81.bas
    for md in c64c ntsc drean; do
      echo "1581 format/write/read/scratch ($md):"
      python3 tools/vice_cp.py --model $md --roms "$R" --disk /tmp/v64test.d81 --prg /tmp/v64d81.prg \
        --keys '0:RUN\r' --n 12000000 --every 40000 --out /tmp/v64cp81 --vera $B
    done
  fi
fi
# stage 4: G64 (VICE's flux-level GCR path) and disk writes
if command -v x64sc >/dev/null && command -v c1541 >/dev/null; then
  rm -f /tmp/v64test.g64
  c1541 -format "vera64,v6" g64 /tmp/v64test.g64 -write /tmp/vicstress.prg vicstress \
    -write /tmp/gfxtest.prg gfxtest -write /tmp/v64big.prg big >/dev/null
  cp /tmp/v64test.g64 /tmp/v64test_vice.g64
  tools/vice_drive_ref.sh "$R" /tmp/v64g /tmp/v64test_vice.g64 2000000
  $B trace --roms "$R" --d64 /tmp/v64test.g64 --ram /tmp/v64g/ram.bin --skip 983040 \
    --poke 0277=4c4f4144222a222c380d,00c6=0a --n 2000000 \
    --out /tmp/v64g/vera.txt --dtrace /tmp/v64g/vera_d.txt
  echo "1541 (G64):"; python3 tools/cmptrace.py /tmp/v64g/dtrace.txt /tmp/v64g/vera_d.txt
  echo "C64 during G64 LOAD:"; python3 tools/cmptrace.py /tmp/v64g/trace.txt /tmp/v64g/vera.txt
  if command -v petcat >/dev/null; then
    petcat -w2 -o /tmp/v64writelog.prg -- tests/writelog.bas
    echo "disk write (SEQ file, D64):"
    python3 tools/vice_cp.py --roms "$R" --disk /tmp/v64test.d64 --prg /tmp/v64writelog.prg \
      --keys '0:RUN\r' --n 20000000 --every 40000 --out /tmp/v64cpw --vera $B
  fi
  # a real game with a fast loader: RADLANDS=path/to/radlands.d64 tools/check.sh ...
  if [ -n "$RADLANDS" ]; then
    echo "Radlands boot (D64):"
    python3 tools/vice_cp.py --roms "$R" --disk "$RADLANDS" --keys '0:LOAD"*",8,1\r' --keys '1000000:RUN\r' \
      --n 16000000 --every 20000 --out /tmp/v64cpr --vera $B
    $B convert "$RADLANDS" /tmp/v64rad.g64
    echo "Radlands boot (G64):"
    python3 tools/vice_cp.py --roms "$R" --disk /tmp/v64rad.g64 --keys '0:LOAD"*",8,1\r' --keys '1000000:RUN\r' \
      --n 16000000 --every 20000 --out /tmp/v64cprg --vera $B
  fi
fi
# stage 5: SID (reSID port) — register reads in lockstep and the 48 kHz output, sample for sample
if command -v x64sc >/dev/null; then
  ca65 -o /tmp/sidtest.o tests/sidtest.s && ld65 -t none -o /tmp/sidtest.bin /tmp/sidtest.o
  python3 -c "b=open('/tmp/sidtest.bin','rb').read();open('/tmp/sidtest.prg','wb').write(bytes([0x01,0x08])+b)"
  for model in c64c c64; do
    if [ $model = c64 ]; then export VICE_ARGS="-model c64"; else export VICE_ARGS=""; fi
    rm -rf /tmp/v64sid_$model
    VICE_WAV=/tmp/v64sid_$model.wav tools/vice_ref.sh "$R" /tmp/v64sid_$model /tmp/sidtest.prg 0810 1500000 >/dev/null
    $B trace --roms "$R" --model $model --ram /tmp/v64sid_$model/ram.bin --skip 983041 --pad 2 \
      --load /tmp/sidtest.prg --pc 0810 --n 1500000 --out /tmp/v64sid_$model/vera.txt --wav /tmp/v64sid_$model/vera.wav
    echo "SID ($model) trace:"; python3 tools/cmptrace.py /tmp/v64sid_$model/trace.txt /tmp/v64sid_$model/vera.txt
    echo "SID ($model) audio:"; python3 tools/cmpwav.py /tmp/v64sid_$model.wav /tmp/v64sid_$model/vera.wav
  done
  unset VICE_ARGS
  if [ -n "$RADLANDS" ]; then
    echo "Radlands boot with sound (title music):"
    python3 tools/vice_cp.py --roms "$R" --disk "$RADLANDS" --keys '0:LOAD"*",8,1\r' --keys '1000000:RUN\r' \
      --n 20000000 --every 20000 --out /tmp/v64cprs --vera $B --sound
  fi
fi
# stage 6: MCP server
if [ -f /tmp/v64test.d64 ]; then D=/tmp/v64test.d64; else D=; fi
# commercial tapes with their own loaders: TAPES=folder (see tools/tape_games.sh)
if command -v x64sc >/dev/null && [ -n "$TAPES" ]; then
  sh tools/tape_games.sh "$R" "$TAPES" $B
fi
# stage 29: two SIDs (stereo and VICE's mono mix) and a 1351 mouse in each port
if command -v x64sc >/dev/null; then
  for a in d420 de00; do
    ca65 -D SID2=\$$a -o /tmp/st_$a.o tests/stereotest.s && ld65 -t none -o /tmp/st_$a.bin /tmp/st_$a.o
    python3 -c "b=open('/tmp/st_$a.bin','rb').read();open('/tmp/st_$a.prg','wb').write(b'\x01\x08'+b)"
  done
  stereo() { # NAME ADDR MODEL VICE-SOUNDOUTPUT [VERA64 OPTION]
    O=/tmp/v64st_$1; rm -rf $O $O.wav
    VICE_ARGS="-model $3 -sidextra 1 -sid2address 0x$2 -soundoutput $4" VICE_WAV=$O.wav tools/vice_ref.sh "$R" $O /tmp/st_$2.prg 0810 1500000 >/dev/null
    $B trace --roms "$R" --model $3 --sid2 $2 --ram $O/ram.bin --skip 983041 --pad 2 --load /tmp/st_$2.prg --pc 0810 \
      --n 1500000 --out $O/vera.txt --wav $O/vera.wav $5 >/dev/null
    echo "two SIDs, $1: $(python3 tools/cmptrace.py $O/trace.txt $O/vera.txt | tail -n 1); $(python3 tools/cmpwav.py $O.wav $O/vera.wav | tail -n 1)"
  }
  stereo 8580-d420 d420 c64c 2
  stereo 8580-de00 de00 c64c 2
  stereo 6581-d420 d420 c64 2
  stereo 8580-mono d420 c64c 1 --wav-mono
  ca65 -o /tmp/pt.o tests/pottest.s && ld65 -t none -o /tmp/pt.bin /tmp/pt.o
  python3 -c "b=open('/tmp/pt.bin','rb').read();open('/tmp/pottest.prg','wb').write(b'\x01\x08'+b)"
  for p in 1 2; do
    O=/tmp/v64pt_$p; rm -rf $O
    VICE_ARGS="-controlport${p}device 3 -mouse" tools/vice_ref.sh "$R" $O /tmp/pottest.prg 0810 300000 >/dev/null
    $B trace --roms "$R" --port$p mouse --ram $O/ram.bin --skip 983041 --pad 2 --load /tmp/pottest.prg --pc 0810 --n 300000 --out $O/vera.txt >/dev/null
    echo "mouse in port $p: $(python3 tools/cmptrace.py $O/trace.txt $O/vera.txt | tail -n 1)"
  done
fi
echo "MCP:"; env -u VERA64_SID_VICE371 python3 tools/mcp_smoke.py "$R" "$D" $B
echo "ctl:"; env -u VERA64_SID_VICE371 sh tools/ctl_smoke.sh "$R" $B
# stage 9: test scripts (RADLANDS set: the Radlands script runs too)
echo "Test scripts:"; env -u VERA64_SID_VICE371 $B test --roms "$R" --out /tmp/v64test-out tests/scripts
# stage 10: cartridges boot instruction for instruction like VICE
if command -v x64sc >/dev/null; then
  C=tests/scripts/data/carts
  for c in normal8k normal16k ultimax ocean magicdesk easyflash efsave freezer-ar freezer-rr fc3; do
    VICE_ARGS="-cartcrt $C/$c.crt" tools/vice_ref.sh "$R" /tmp/v64cart_$c >/dev/null
    $B trace --roms "$R" --ram /tmp/v64cart_$c/ram.bin --cart $C/$c.crt --n 983040 --out /tmp/v64cart_$c/vera.txt >/dev/null
    echo "cartridge $c:"; python3 tools/cmptrace.py /tmp/v64cart_$c/trace.txt /tmp/v64cart_$c/vera.txt | tail -n 1
  done
fi
# stage 11: NTSC (6567R8 C64, 8562 C64C, 6567R56A) and PAL-N (6572, the Drean) — boot, VIC-II stress, graphics, SID and 1541 against VICE
if command -v x64sc >/dev/null; then
  for md in ntsc newntsc oldntsc drean; do
    export VICE_ARGS="-model $md"
    tools/vice_ref.sh "$R" /tmp/v64n_$md >/dev/null
    $B trace --roms "$R" --model $md --ram /tmp/v64n_$md/ram.bin --n 983040 --out /tmp/v64n_$md/vera.txt >/dev/null
    echo "$md boot: $(python3 tools/cmptrace.py /tmp/v64n_$md/trace.txt /tmp/v64n_$md/vera.txt | tail -n 1)"
    tools/vice_ref.sh "$R" /tmp/v64nv_$md /tmp/vicstress.prg 0810 500000 >/dev/null
    $B trace --roms "$R" --model $md --ram /tmp/v64nv_$md/ram.bin --skip 983041 --pad 2 --load /tmp/vicstress.prg --pc 0810 --n 500000 --out /tmp/v64nv_$md/vera.txt >/dev/null
    echo "$md VIC-II stress: $(python3 tools/cmptrace.py /tmp/v64nv_$md/trace.txt /tmp/v64nv_$md/vera.txt | tail -n 1)"
    for C in 4500000 6123457; do
      tools/vice_shot.sh "$R" /tmp/v64ns_$md$C /tmp/gfxtest.prg 0810 $C >/dev/null
      $B trace --roms "$R" --model $md --ram /tmp/v64ns_$md$C/ram.bin --skip 983041 --pad 2 \
        --load /tmp/gfxtest.prg --pc 0810 --until-clk $C --png /tmp/v64ns_$md$C/vera.png 2>/dev/null >/dev/null
      echo "$md screen @$C: $(python3 tools/cmpshot.py /tmp/v64ns_$md$C/vice.png /tmp/v64ns_$md$C/vera.png | head -1)"
    done
    if [ $md != oldntsc ]; then
      rm -rf /tmp/v64nsid_$md
      VICE_WAV=/tmp/v64nsid_$md.wav tools/vice_ref.sh "$R" /tmp/v64nsid_$md /tmp/sidtest.prg 0810 1500000 >/dev/null
      $B trace --roms "$R" --model $md --ram /tmp/v64nsid_$md/ram.bin --skip 983041 --pad 2 \
        --load /tmp/sidtest.prg --pc 0810 --n 1500000 --out /tmp/v64nsid_$md/vera.txt --wav /tmp/v64nsid_$md/vera.wav >/dev/null
      echo "$md SID audio: $(python3 tools/cmpwav.py /tmp/v64nsid_$md.wav /tmp/v64nsid_$md/vera.wav | tail -n 1)"
    fi
    if [ -f /tmp/v64test.d64 ]; then
      tools/vice_drive_ref.sh "$R" /tmp/v64nd_$md /tmp/v64test.d64 2000000 >/dev/null
      $B trace --roms "$R" --model $md --d64 /tmp/v64test.d64 --ram /tmp/v64nd_$md/ram.bin --skip 983040 \
        --poke 0277=4c4f4144222a222c380d,00c6=0a --n 2000000 --out /tmp/v64nd_$md/vera.txt --dtrace /tmp/v64nd_$md/vera_d.txt >/dev/null
      echo "$md 1541 LOAD: $(python3 tools/cmptrace.py /tmp/v64nd_$md/dtrace.txt /tmp/v64nd_$md/vera_d.txt | tail -n 1)"
    fi
  done
  unset VICE_ARGS
  if [ -n "$RADLANDS" ]; then
    echo "Radlands boot on NTSC:"
    python3 tools/vice_cp.py --model ntsc --roms "$R" --disk "$RADLANDS" --keys '0:LOAD"*",8,1\r' --keys '1000000:RUN\r' \
      --n 16000000 --every 20000 --out /tmp/v64cpn --vera $B
  fi
fi
# stage 21: the datasette — LOAD, PRESS PLAY, STOP/REW/FF/PLAY, and recording, against VICE
# (TESTPROGS=a VICE testprogs checkout adds its tape-writing test)
if command -v x64sc >/dev/null; then
  TD=tests/scripts/data/tape
  echo "Tape LOAD (v1, then v0) with the 1541 on the bus:"
  for f in hello hello-v0; do
    python3 tools/vice_cp.py --roms "$R" --disk tests/scripts/data/blank.d64 --tape $TD/$f.tap --n 22000000 --every 20000 \
      --keys '0:LOAD\r' --keys '21000000:RUN\r' --out /tmp/v64tape_$f --vera $B | grep -E "C64 mismatch|checkpoints"
  done
  echo "Tape keys (PRESS PLAY, STOP, REW, FF, PLAY):"
  python3 tools/vice_cp.py --no-drive --play-late --roms "$R" --disk tests/scripts/data/blank.d64 --tape $TD/hello.tap \
    --tape-at 0:stop --tape-at 300000:play --tape-at 23000000:stop --tape-at 23200000:rewind --tape-at 26000000:stop \
    --tape-at 26200000:forward --tape-at 28000000:stop --tape-at 28200000:play \
    --n 31000000 --every 10000 --keys '0:LOAD\r' --keys '21000000:RUN\r' --out /tmp/v64tkeys --vera $B
  if [ -d "$TESTPROGS/tape/tap204060" ]; then
    python3 -c "open('/tmp/v64blank.tap','wb').write(b'C64-TAPE-RAW'+bytes([1,0,0,0,4,0,0,0])+bytes([0x30]*4))"
    for v in "" inv once invonce; do
      echo "Tape recording, VICE's tap204060$v:"
      python3 tools/vice_cp.py --no-drive --play-late --roms "$R" --disk tests/scripts/data/blank.d64 --tape /tmp/v64blank.tap \
        --tape-at 0:record --prg "$TESTPROGS/tape/tap204060/tap204060$v.prg" --keys '0:RUN\r' --n 3000000 --every 10000 \
        --out /tmp/v64trec$v --vera $B
    done
  fi
fi

echo "Built-in ROMs (Open ROMs), made from open-roms/ and run without ROM files:"
if command -v g++ >/dev/null 2>&1; then sh tools/build_roms.sh --check; else echo "  skipped the rebuild: no g++"; fi
$B test --roms open tests/scripts
$B test --roms "open:$R" tests/scripts
for s in cmp disk misc keys; do
  echo "Built-in ROMs against Commodore's, $s (tests/openroms/README.md lists the expected differences):"
  CBM_ROMS="$R" VERA64=$B python3 tests/openroms/$s.py | tail -4
done
echo "The built-in 1541 DOS against Commodore's (docs/REFERENCE.md, \"The 1541's built-in DOS\", lists the expected differences):"
CBM_ROMS="$R" VERA64=$B python3 tests/dos1541/rel.py cmp rec5 rec100 seq pos over exact reopen short getpart len254 grow valid scr scrbig | tail -1
CBM_ROMS="$R" VERA64=$B python3 tests/dos1541/everyday.py names dirpat many types newq new dirchan splat repl long wscr dev mr r3 | tail -1
CBM_ROMS="$R" VERA64=$B python3 tests/dos1541/dirbytes.py | grep -v " same$" || echo "directory bytes: all same"
