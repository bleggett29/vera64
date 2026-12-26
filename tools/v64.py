#!/usr/bin/env python3
# (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team. GPL-3.0-or-later.
"""Minimal client for the vera64 debug server: v64.py '{"cmd":"regs"}' ..."""
import socket, json, sys
class V64:
    def __init__(self, host='127.0.0.1', port=6510):
        self.s = socket.create_connection((host, port)); self.f = self.s.makefile('rw')
    def __call__(self, cmd, **kw):
        kw['cmd'] = cmd; self.f.write(json.dumps(kw)+'\n'); self.f.flush()
        return json.loads(self.f.readline())
if __name__ == '__main__':
    v = V64()
    for a in sys.argv[1:]:
        r = json.loads(a); c = r.pop('cmd'); print(json.dumps(v(c, **r)))
