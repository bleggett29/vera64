#!/usr/bin/env python3
# Builds tone440.wav: 0.1 s of a 440 Hz sine at half scale, 48 kHz mono 16-bit.
# The audioin.v64t test feeds it into the SID's EXT IN pin (it loops, so the
# 0.25 s recordings cross the loop point twice).
import math, struct, wave, os
here = os.path.dirname(os.path.abspath(__file__))
with wave.open(os.path.join(here, "tone440.wav"), "wb") as w:
    w.setnchannels(1); w.setsampwidth(2); w.setframerate(48000)
    n = 4800
    w.writeframes(b"".join(struct.pack("<h", round(16384 * math.sin(2 * math.pi * 440 * i / 48000))) for i in range(n)))
