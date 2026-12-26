#!/usr/bin/env python3
# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
"""Smoke test for `vera64 mcp` with plain JSON-RPC over stdio (no SDK needed).
  tools/mcp_smoke.py ROMDIR [DISK.d64] [VERA64_BINARY]"""
import base64, json, subprocess, sys

roms = sys.argv[1]
disk = sys.argv[2] if len(sys.argv) > 2 and sys.argv[2] else None
exe = sys.argv[3] if len(sys.argv) > 3 else './target/release/vera64'
p = subprocess.Popen([exe, 'mcp', '--roms', roms], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                     stderr=subprocess.DEVNULL, text=True, bufsize=1)
n = 0
def rpc(method, params=None, notify=False):
    global n
    msg = {'jsonrpc': '2.0', 'method': method}
    if params is not None:
        msg['params'] = params
    if not notify:
        n += 1
        msg['id'] = n
    p.stdin.write(json.dumps(msg) + '\n'); p.stdin.flush()
    if notify:
        return None
    r = json.loads(p.stdout.readline())
    assert r.get('id') == n, r
    if 'error' in r:
        raise SystemExit(f'{method}: {r["error"]}')
    return r['result']
def tool(name, **args):
    r = rpc('tools/call', {'name': name, 'arguments': args})
    if r.get('isError'):
        raise SystemExit(f'{name}: {r["content"][0]["text"]}')
    return r

init = rpc('initialize', {'protocolVersion': '2025-06-18', 'capabilities': {}, 'clientInfo': {'name': 'smoke', 'version': '1'}})
rpc('notifications/initialized', notify=True)
tools = rpc('tools/list')['tools']
print(f"server {init['serverInfo']['name']} protocol {init['protocolVersion']}, {len(tools)} tools")
r = tool('run_until_text', text='READY.', max_frames=400)
print('boot:', json.loads(r['content'][0]['text'])['found'])
r = tool('frame', scale=1)
png = base64.b64decode(next(c for c in r['content'] if c['type'] == 'image')['data'])
assert png[:8] == b'\x89PNG\r\n\x1a\n'
print('frame: PNG', len(png), 'bytes')
if disk:
    r = tool('load_disk', path=disk)
    print('load_disk:', json.loads(r['content'][0]['text'])['loaded'])
r = tool('mem', addr='$0400', len=8)
print('mem:', json.loads(r['content'][0]['text'])['hex'])
bad = rpc('tools/call', {'name': 'mem', 'arguments': {'addr': 'no_such_symbol'}})
assert bad.get('isError'), bad
print('errors come back as tool errors: ok')
p.stdin.close(); p.wait(timeout=10)
print('mcp smoke test passed')
