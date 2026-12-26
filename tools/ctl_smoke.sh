#!/bin/sh
# (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team. GPL-3.0-or-later.
# vera64 ctl against a fresh `vera64 serve`: a batch that boots, types, checks
# the screen, pokes and peeks, sets a breakpoint and hits it.
# Usage: tools/ctl_smoke.sh ROMDIR [BINARY]
set -e
R=${1:?rom dir}; B=${2:-./target/release/vera64}
P=6597
$B serve --roms "$R" --port $P >/dev/null 2>&1 &
S=$!
trap 'kill $S 2>/dev/null' EXIT
sleep 1
OUT=$($B ctl --port $P batch - <<'BATCH'
# boot, then a line of BASIC typed in
wait READY.
type 'PRINT "VERA" ; 6*7\r'
run 3s
screen
poke $c000 a9 2a 8d 00 04 00
peek $c000 6
break $c005
call mem_write addr=$c010 hex=ea
breaks
BATCH
)
echo "$OUT" | grep -q "VERA 42" || { echo "ctl smoke: screen check failed"; echo "$OUT"; exit 1; }
echo "$OUT" | grep -q '^\$C000  A9 2A 8D 00 04 00' || { echo "ctl smoke: peek check failed"; echo "$OUT"; exit 1; }
echo "$OUT" | grep -q 'C005  hits 0' || { echo "ctl smoke: breakpoint list failed"; echo "$OUT"; exit 1; }
# run the poked code: SYS 49152 stops at the breakpoint after LDA #$2A / STA $0400
$B ctl --port $P type 'SYS49152\r' >/dev/null
R2=$($B ctl --port $P run 5s)
echo "$R2" | grep -q "stopped: breakpoint" || { echo "ctl smoke: breakpoint not hit"; echo "$R2"; exit 1; }
echo "$R2" | grep -q 'PC=\$C005 A=\$2A' || { echo "ctl smoke: wrong state at the breakpoint"; echo "$R2"; exit 1; }
$B ctl --port $P --json regs | grep -q '"pc": 49157' || { echo "ctl smoke: --json failed"; exit 1; }
if $B ctl --port $P bogus 2>/dev/null; then echo "ctl smoke: bad command accepted"; exit 1; fi
echo "ctl smoke test passed"
