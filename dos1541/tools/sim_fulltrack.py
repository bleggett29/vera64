#!/usr/bin/env python3
"""Full-track write simulation: disk_format_track's exact instruction sequence.

Compares the simulated slot stream with the emulator's /tmp/fmt-out.g64 stream.
"""
import struct, sys

ZONE = 3
BIT_REF = 4 * (16 - ZONE)
CPU = 16


class Shift:
    def __init__(self, phase):
        self.t = 0
        self.next_bit = phase
        self.bits = 0
        self.gwv = 0xFF
        self.edge = False
        self.edge_at = None
        self.out = []            # byte loaded at each boundary
        self.cycle_index = 0

    def advance(self, t):
        while True:
            nb = self.next_bit
            ne = self.edge_at
            nxt = nb if ne is None or nb <= ne else ne
            if nxt > t:
                break
            if ne is not None and ne == nxt:
                self.edge = True
                self.edge_at = None
                continue
            self.bits += 1
            self.cycle_index = (self.cycle_index + BIT_REF) & 0xFFFFFFFF
            self.next_bit += BIT_REF
            if self.bits == 8:
                self.bits = 0
                self.out.append(self.gwv)
                d = 16 - ((self.cycle_index - 1) & 15)
                if d < 10:
                    d += 16
                self.edge_at = nb + d
        self.t = t

    def poll(self, t):
        self.advance(t)
        if self.edge:
            self.edge = False
            return True
        return False

    def clv(self, t):
        self.advance(t)
        self.edge = False
        self.edge_at = None

    def store(self, t, v):
        self.advance(t)
        self.gwv = v


class Cpu:
    def __init__(self, sh, phase_ref=0):
        self.sh = sh
        self.t = 0

    def step(self, cyc):
        self.t += cyc * CPU

    def bvc(self):
        # returns when the branch is NOT taken (edge seen)
        while True:
            if self.sh.poll(self.t):
                self.step(2)
                return
            self.step(3)

    def wait_store(self, v, lda_before=4):
        # `lda xx` already happened (lda_before cycles) before this call
        self.bvc()
        self.step(2)                 # clv
        self.sh.clv(self.t)
        self.step(4)                 # sta abs
        self.sh.store(self.t, v)


def build_table(nsec, track, id2=0x31, id1=0x30):
    GCR = [0x0A,0x0B,0x12,0x13,0x0E,0x0F,0x16,0x17,0x09,0x19,0x1A,0x1B,
           0x0D,0x1D,0x1E,0x15]
    out = bytearray()
    for s in range(nsec):
        b = [0x08, s ^ track ^ id2 ^ id1, s, track, id2, id1, 0x0f, 0x0f]
        bits = ''.join(format(GCR[n >> 4], '05b') + format(GCR[n & 15], '05b') for n in b)
        out += bytes(int(bits[i:i+8], 2) for i in range(0, 80, 8))
    return bytes(out)


def run_track(phase, nsec=21, gap=8, rem=86, verbose=False):
    sh = Shift(phase)
    c = Cpu(sh)
    tbl = build_table(nsec, 1)
    gcr = bytearray(325)
    gcr[0] = 0x07          # 07 + 256 zeros + 00 + 00  (GCR-encoded zeros are not 0;
    #                        but here GCR_BLK is the *encoded* data; encode properly)
    # encode 260 data bytes: 07, 256 x 00, 00, 00  -> 325 GCR bytes
    GCR = [0x0A,0x0B,0x12,0x13,0x0E,0x0F,0x16,0x17,0x09,0x19,0x1A,0x1B,
           0x0D,0x1D,0x1E,0x15]
    data = bytes([0x07]) + bytes(256) + bytes([0x00, 0x00])
    bits = ''.join(format(GCR[n >> 4], '05b') + format(GCR[n & 15], '05b') for n in data)
    gcr = bytes(int(bits[i:i+8], 2) for i in range(0, 2600, 8))
    assert len(gcr) == 325 and bits[:8] == format(gcr[0], '08b')

    # Entry: `sta VIA2_PA` with FF executed at t=0, then clv, ldx #FF_SYNC0-1 (=8)
    c.step(2)                    # clv
    c.step(2)                    # ldx #8
    for _ in range(8):
        c.bvc()
        c.step(2)                # clv
        c.step(2)                # dex
        c.step(3)                # bne taken
    c.step(2)                    # last bne not taken

    sec = 0
    while True:
        # @sec
        c.step(3)                # ldy ff_hidx
        c.step(2)                # ldx #10
        c.step(4)                # lda DIR_BUF,y
        for i in range(10):
            c.wait_store(tbl[sec * 10 + i], 0)
            c.step(2)            # iny
            c.step(2)            # dex
            if i < 9:
                c.step(3)        # bne taken
                c.step(4)        # lda next
            else:
                c.step(2)        # bne not taken
        c.step(3)                # sty ff_hidx
        c.step(2)                # ldx #9
        c.step(2)                # lda #$55
        for i in range(9):
            c.wait_store(0x55, 0)
            c.step(2)            # dex
            if i < 8:
                c.step(3); c.step(2)   # bne, lda #$55
            else:
                c.step(2)
        # sync 5 FF
        c.step(2)                # ldx #5
        c.step(2)                # lda #$FF
        for i in range(5):
            c.wait_store(0xFF, 0)
            c.step(2)            # dex
            if i < 4:
                c.step(3); c.step(2)
            else:
                c.step(2)
        # data 325
        c.step(2)                # ldy #0
        c.step(4)                # lda GCR_BLK,y
        for i in range(256):
            c.wait_store(gcr[i], 0)
            c.step(2)            # iny
            c.step(3) if i < 255 else c.step(2)
            if i < 255:
                c.step(4)
        c.step(2)                # ldy #0
        c.step(4)                # lda GCR_BLK+256,y
        for i in range(69):
            c.wait_store(gcr[256 + i], 0)
            c.step(2)            # iny
            c.step(2)            # cpy #$45
            c.step(3) if i < 68 else c.step(2)
            if i < 68:
                c.step(4)
        c.step(6)                # inc $85
        c.step(3)                # ldx $87 (ff_gap)
        c.step(2)                # lda #$55
        for i in range(gap):
            c.wait_store(0x55, 0)
            c.step(2)            # dex
            if i < gap - 1:
                c.step(3); c.step(2)
            else:
                c.step(2)
        c.step(3)                # lda $85
        c.step(3)                # cmp $86
        sec += 1
        if sec == nsec:
            c.step(3)            # beq taken
            # tail
            c.step(3)            # ldx $88 (ff_rem)
            c.step(2)            # lda #$55
            for i in range(rem):
                c.wait_store(0x55, 0)
                c.step(2)
                if i < rem - 1:
                    c.step(3); c.step(2)
                else:
                    c.step(2)
            break
        c.step(2)                # beq not taken
        c.step(2)                # ldx #5
        c.step(2)                # lda #$FF
        for i in range(5):
            c.wait_store(0xFF, 0)
            c.step(2)            # dex
            if i < 4:
                c.step(3); c.step(2)
            else:
                c.step(2)
        c.step(3)                # jmp @sec
    return sh


if __name__ == '__main__':
    # find the phase that reproduces the emulator stream: compare slot stream to file
    d = open('/tmp/fmt-out.g64', 'rb').read()
    off = struct.unpack_from('<I', d, 12)[0]
    ln = struct.unpack_from('<H', d, off)[0]
    raw = d[off + 2:off + 2 + ln]
    obs = ''.join(format(b, '08b') for b in raw)
    for ph in range(0, 416, 1):
        sh = run_track(ph)
        s = ''.join(format(b, '08b') for b in sh.out)
        # compare a 400-bit window at offset 1200
        w = s[1200:1600]
        if w == obs[1200:1600]:
            print("MATCH phase", ph, "slots", len(sh.out))
            break
    else:
        print("no phase matched exactly; showing best")
        best = None
        sh = run_track(0)
        s = ''.join(format(b, '08b') for b in sh.out)
        mism = sum(a != b for a, b in zip(s, obs))
        print("phase0 mismatches vs full track:", mism, "len sim", len(s))
        print("sim :", s[1229:1461])
        print("obs :", obs[1229:1461])
