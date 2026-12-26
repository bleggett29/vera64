#!/usr/bin/env python3
"""Simulate the 1541 write shift register against a CPU byte-store loop.

Models VERA64/core/src/drive.rs write path (which mirrors VICE):
  - ref cycles = 16 per drive CPU cycle
  - bit period: 4 * (16 - zone) ref cycles  (zone 3 -> 52 ref = 3.25 cycles)
  - at the 8th bit of a byte (bit_counter==8):
        last_write_data = gcr_write_value
        so_delay = 10..25 ref cycles (depending on cycle_index & 15)
    when so_delay hits 0: byte_ready_edge = True (V flag set at next bvc)
  - `sta VIA2_PA` (executed in its 4th cycle) sets gcr_write_value
  - `clv` clears a pending edge (VICE: so_cleared)

The question: does the header loop
    @hloop: lda DIR_BUF,y / @hwait: bvc @hwait / clv / sta VIA2_PA / iny / dex / bne @hloop
produce a clean byte stream, given the byte period and the loop's cycle counts?
"""
import sys

ZONE = 3
BIT_REF = 4 * (16 - ZONE)      # 52 ref cycles per bit
BYTE_REF = 8 * BIT_REF         # 416 ref cycles per byte (26 CPU cycles)
CPU = 16                        # ref cycles per CPU cycle


class Shifter:
    def __init__(self, phase_ref):
        self.ref = 0
        self.bits = 0
        self.last_write_data = 0xff
        self.gcr_write_value = 0xff
        self.edge_at = None         # ref time when byte_ready_edge fires
        self.edge = False
        self.out = []               # emitted bytes per slot
        self.bitpos = 0             # bits emitted
        self.next_bit_ref = phase_ref
        self.next_boundary_ref = phase_ref + BIT_REF  # after 1st bit
        self.cycle_index = 0

    def advance(self, t_ref):
        """Advance shifter to t_ref; emit bits/boundaries passed."""
        while self.next_bit_ref <= t_ref:
            self.ref = self.next_bit_ref
            if self.edge_at is not None and self.edge_at <= self.ref:
                self.edge = True
                self.edge_at = None
            self.bits += 1
            self.bitpos += 1
            self.next_bit_ref += BIT_REF
            if self.bits == 8:
                self.bits = 0
                # boundary: load next byte and schedule byte-ready
                self.last_write_data = self.gcr_write_value
                self.out.append(self.gcr_write_value)
                # emulate so_delay = 16 - ((cycle_index + todo - 1) & 15); <10 -> +16
                # the boundary time in CPU cycles is self.next_bit_ref/CPU
                d = 16 - ((self.next_bit_ref // CPU) & 15)
                if d < 10:
                    d += 16
                self.edge_at = self.next_bit_ref + d

    def poll(self, t_ref):
        """bvc so_poll: returns True if an edge is pending."""
        self.advance(t_ref)
        if self.edge:
            self.edge = False
            return True
        return False

    def clv(self, t_ref):
        self.advance(t_ref)
        self.edge = False           # so_cleared: VICE drops a pending edge

    def store(self, t_ref, v):
        self.advance(t_ref)
        self.gcr_write_value = v


def run_sector0_header(phase_ref, verbose=False):
    """After the 5 FF sync stores, run the 10-byte header loop + 9 gap bytes."""
    sh = Shifter(phase_ref)
    t = 0

    def cyc(n):
        nonlocal t
        t += n * CPU

    # Initial state: we are right after a `sta VIA2_PA` (sync FF) executed at t=0.
    # Model: ldx #5 / lda #FF / bvc ... (5 x store FF) then the header loop.
    table = bytes.fromhex('5254a5294b9ae6a55555')
    hdr = list(table)
    gap = [0x55] * 9

    def wait_store(v):
        # bvc loop at the current position
        while True:
            cyc(0)
            if sh.poll(t):
                cyc(2)              # bvc not taken
                break
            cyc(3)                  # bvc taken -> loop
        cyc(2)                      # clv
        sh.clv(t)
        cyc(4)                      # sta abs
        sh.store(t, v)

    # sync store at t=0 happened before this function; simulate the 5 header sync stores
    for _ in range(5):
        cyc(2)          # lda #$FF
        wait_store(0xFF)
        cyc(2)          # dex
        cyc(3)          # bne taken
        cyc(2)          # lda #$FF next iter (approx)

    # now at @sec: ldy ff_hidx (3), ldx #10 (2), lda DIR_BUF,y (4)
    cyc(3 + 2 + 4)
    for i in range(10):
        wait_store(hdr[i])
        cyc(2)          # iny
        cyc(2)          # dex
        cyc(3)          # bne taken (last one 2, close enough)
        cyc(4)          # lda DIR_BUF,y
    # gap 9 bytes
    cyc(2)              # ldx #9
    for i in range(9):
        cyc(2)          # lda #$55
        wait_store(0x55)
        cyc(2)
        cyc(3)
        cyc(2)
    return sh


def show(b, label):
    print(label, ' '.join(f'{x:02x}' for x in b))


if __name__ == '__main__':
    print("byte period CPU cycles:", BYTE_REF / CPU)
    for phase in range(0, BYTE_REF, 8):
        sh = run_sector0_header(phase)
        b = sh.out
        # find the 07 boundary: look for 5 FF before... just print the stream around the header
        # locate 10 header bytes: search for first byte != 0xFF
        idx = next((i for i, x in enumerate(b) if x != 0xFF), None)
        seg = b[idx:idx + 19]
        want = bytes.fromhex('5254a5294b9ae6a55555') + b'\x55' * 9
        ok = bytes(seg) == want
        print(f"phase {phase:4d} first_non_ff at {idx}: {'OK ' if ok else 'BAD'} "
              + ' '.join(f'{x:02x}' for x in seg[:19]))
