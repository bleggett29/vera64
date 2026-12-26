#!/usr/bin/env python3
"""Event-accurate model of VERA64's 1541 write shift register vs a store loop.

Time unit: ref cycles (16 per drive CPU cycle).  Bit time = 4*(16-zone) ref.
At each 8th bit (boundary) the shifter loads gcr_write_value and schedules
byte_ready after 10..25 ref (VICE viacore.so_delay formula).
so_poll (bvc) sets V at opcode fetch; clv drops a pending edge (so_cleared).

Outputs per-slot bytes (what lands in the image bit by bit).
"""
ZONE = 3
BIT_REF = 4 * (16 - ZONE)
CPU = 16


class Shift:
    def __init__(self, phase):
        self.t = 0
        self.next_bit = phase
        self.bits = 0
        self.gwv = 0xFF          # gcr_write_value
        self.lwd = 0xFF          # last_write_data
        self.edge = False
        self.edge_at = None
        self.out = []            # one byte per 8-bit slot
        self.cycle_index = 0
        self.log = []

    def advance(self, t):
        while True:
            nb = self.next_bit
            ne = self.edge_at
            nxt = nb if ne is None or nb <= ne else ne
            if nxt > t:
                break
            self.t = nxt
            if ne is not None and ne == nxt:
                self.edge = True
                self.edge_at = None
                continue
            # a bit is emitted at nb
            self.bits += 1
            self.cycle_index = (self.cycle_index + BIT_REF) & 0xFFFFFFFF
            self.next_bit += BIT_REF
            if self.bits == 8:
                self.bits = 0
                self.lwd = self.gwv
                self.out.append(self.gwv)
                d = 16 - ((self.cycle_index - 1) & 15)
                if d < 10:
                    d += 16
                self.edge_at = self.next_bit - BIT_REF + d + BIT_REF  # after this bit time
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


def run(phase, loop_kind='header', table=None, n=10):
    sh = Shift(phase)
    t = 0
    trace = []

    def step(cyc):
        nonlocal t
        t += cyc * CPU

    def wait_store(v, tag=None):
        # bvc loop
        while True:
            if sh.poll(t):        # so_poll at opcode fetch
                step(2)           # not taken
                break
            step(3)           # taken
        step(2)               # clv
        sh.clv(t)
        step(4)               # sta abs
        sh.store(t, v)
        trace.append((t // CPU, v))

    # 5 FF sync stores (like @s2/@s3: lda #$FF / bvc / clv / sta / dex / bne)
    for _ in range(5):
        step(2)               # lda #$FF
        wait_store(0xFF)
        step(2)               # dex
        step(3)               # bne
    if loop_kind == 'header':
        step(3 + 2 + 4)       # ldy ff_hidx, ldx #10, lda DIR_BUF,y
        for i in range(n):
            wait_store(table[i])
            step(2)           # iny
            step(2)           # dex
            step(3)           # bne
            step(4)           # lda DIR_BUF,y
    else:
        step(2 + 4)           # ldy #0, lda GCR_BLK,y
        for i in range(n):
            wait_store(table[i])
            step(2)           # iny
            step(3)           # bne
            step(4)           # lda
    return sh, trace


def report(label, phase, out, n):
    # first non-FF slot index
    i = next((k for k, x in enumerate(out) if x != 0xFF), None)
    seg = out[i:i + n]
    print(f"{label} phase {phase:4d} ff={i} :", ' '.join(f'{x:02x}' for x in seg))
    return seg


if __name__ == '__main__':
    hdr = bytes.fromhex('5254a5294b9ae6a55555')
    for kind in ('header', 'data'):
        for phase in (0, 100, 200, 300, 400):
            sh, tr = run(phase, kind, hdr, 10)
            seg = report(kind, phase, sh.out, 10)
            times = [x[0] for x in tr]
            print("   store clk:", times[:14], "deltas", [b - a for a, b in zip(times, times[1:])][:12])
