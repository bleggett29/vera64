# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later. See README.md here.
import os; os.makedirs("test-out",exist_ok=True)
import json,socket,subprocess,sys,time,os,importlib
V=os.environ.get('VERA64','./target/release/vera64')
CBM=os.environ.get('CBM_ROMS','roms')            # a folder with Commodore's ROMs and the 1541's
NEW=os.environ.get('NEW_ROMS','open:'+CBM)       # the built-in ones
class M:
    def __init__(s,roms,port):
        s.p=subprocess.Popen([V,'serve','--roms',roms,'--port',str(port)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        for i in range(100):
            try: s.s=socket.create_connection(('127.0.0.1',port)); break
            except OSError: time.sleep(.05)
        s.f=s.s.makefile('rw')
        s.boot=None
    def c(s,cmd,**k):
        k['cmd']=cmd; s.f.write(json.dumps(k)+'\n'); s.f.flush(); r=json.loads(s.f.readline())
        if not r.get('ok',True): raise Exception((cmd,r))
        return r
    def screen(s):
        r=s.c('screen_text'); t=r.get('text',r.get('screen',r.get('lines')))
        return t if isinstance(t,list) else t.split('\n')
    def reset(s):
        s.c('reset'); s.c('run',frames=170)
    def idle(s):   # at the direct-mode prompt or waiting for a key
        a=s.screen(); s.c('run',frames=25); return a==s.screen()
    def line(s,t,maxf=6000):
        s.c('paste',text=t+'\r'); s.c('run',frames=15)
        n=0
        while n<maxf:
            if s.idle(): return
            s.c('run',frames=40); n+=65
    def close(s): s.p.kill()
def norm(l): return [x.rstrip() for x in l]
def run(m,lines,settle=0):
    m.reset(); m.c('paste',text='\x93'); m.c('run',frames=10); out=[]
    for l in lines:
        m.line(l.replace('~','\xff' if False else '~'))
    if settle: m.c('run',frames=settle)
    return norm(m.screen())
