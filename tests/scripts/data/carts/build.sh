#!/bin/sh
# Build the cartridge test images (cc65's cl65, Python 3).
# (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
set -e
cd "$(dirname "$0")"
MK="python3 ../../../../tools/mkcrt.py"
pad() { python3 -c "
import sys; d=bytearray(open('$1','rb').read()); d+=b'\xff'*($2-len(d))
for a in '${3:-}'.split(','):
    if a: o,v=a.split('='); d[int(o,16)]=int(v,16)
open('$1','wb').write(d)"; }
# font.bin: a small font for the Ultimax test (made by the Python in mkfont.py)
python3 mkfont.py
for f in normal8k normal16k ocean magicdesk ultimax easyflash efsave freezer fc3; do cl65 -t none -o $f.bin $f.s; done
rm -f *.o
$MK normal8k.crt  --type 0 --exrom 0 --game 1 --name "VERA64 8K"  0:8000:normal8k.bin
$MK normal16k.crt --type 0 --exrom 0 --game 0 --name "VERA64 16K" 0:8000:normal16k.bin
pad ultimax.bin 8192
$MK ultimax.crt   --type 0 --exrom 1 --game 0 --name "VERA64 ULTIMAX" 0:e000:ultimax.bin
pad ocean.bin 8192 1ff0=00
python3 -c "
for n in range(1,16):
    b=bytearray([0xff]*0x2000); b[0x1ff0]=n; open('ocean%d.bin'%n,'wb').write(b)"
$MK ocean.crt --type 5 --exrom 0 --game 0 --name "VERA64 OCEAN" 0:8000:ocean.bin $(for n in $(seq 1 15); do printf '%d:8000:ocean%d.bin ' $n $n; done)
pad magicdesk.bin 8192 1ff0=00
python3 -c "
for n in range(1,8):
    b=bytearray([0xff]*0x2000); b[0x1ff0]=n; open('md%d.bin'%n,'wb').write(b)"
$MK magicdesk.crt --type 19 --exrom 0 --game 1 --name "VERA64 MAGIC DESK" 0:8000:magicdesk.bin $(for n in $(seq 1 7); do printf '%d:8000:md%d.bin ' $n $n; done)
pad easyflash.bin 8192 1ffa=03,1ffb=e0,1ffc=00,1ffd=e0,1ffe=03,1fff=e0
python3 -c "
b=bytearray([0xff]*0x2000); b[0x1ff0]=0x42; open('ef1l.bin','wb').write(b)"
$MK easyflash.crt --type 32 --exrom 1 --game 0 --chiptype 2 --name "VERA64 EASYFLASH" 0:a000:easyflash.bin 1:8000:ef1l.bin
pad efsave.bin 8192 1ffa=03,1ffb=e0,1ffc=00,1ffd=e0,1ffe=03,1fff=e0
$MK efsave.crt --type 32 --exrom 1 --game 0 --chiptype 2 --name "VERA64 EF SAVE" 0:a000:efsave.bin
# freezers: one 8 KB bank (AR and RR map it at $8000, and at $E000 when frozen)
# (VICE wants all 4 of an AR's 8 KB banks, and 4, 8 or 16 of an RR's; the rest are empty)
python3 -c "open('empty8k.bin','wb').write(b'\xff'*0x2000)"
$MK freezer-ar.crt --type 1 --exrom 0 --game 1 --name "VERA64 AR FREEZE" 0:8000:freezer.bin 1:8000:empty8k.bin 2:8000:empty8k.bin 3:8000:empty8k.bin
$MK freezer-rr.crt --type 36 --exrom 0 --game 1 --name "VERA64 RR FREEZE" 0:8000:freezer.bin 1:8000:empty8k.bin 2:8000:empty8k.bin 3:8000:empty8k.bin
rm -f empty8k.bin
# Final Cartridge III: 4 banks of 16 KB, each with its number at ROML $1FF0
python3 -c "
for n in range(1,4):
    b=bytearray([0xff]*0x4000); b[0x1ff0]=n; open('fc3b%d.bin'%n,'wb').write(b)"
$MK fc3.crt --type 3 --exrom 0 --game 0 --name "VERA64 FC3" 0:8000:fc3.bin 1:8000:fc3b1.bin 2:8000:fc3b2.bin 3:8000:fc3b3.bin
rm -f fc3b?.bin ocean?.bin ocean??.bin md?.bin ef1l.bin *.bin
ls -l *.crt
