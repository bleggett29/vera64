# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later. See README.md here.
import sys,json
from concurrent.futures import ThreadPoolExecutor
import bb,cases
importlib=__import__('importlib')
T=bb.NEW
names=sys.argv[1:] or list(cases.C)
def hist(m,lines):
    m.reset(); m.c('paste',text='\x93'); m.c('run',frames=10); h=[]
    for l in lines:
        m.line(l.replace('~','\xde')); h.append(bb.norm(m.screen()))
    return h
try: cache=json.load(open('test-out/cbm.json'))
except Exception: cache={}
def a():
    m=bb.M(T,7011); r={}
    for n in names: r[n]=hist(m,cases.C[n])
    m.close(); return r
def b():
    need=[n for n in names if cache.get(n,{}).get('src')!=cases.C[n]]
    if need:
        m=bb.M(bb.CBM,7012)
        for n in need: cache[n]={'src':cases.C[n],'h':hist(m,cases.C[n])}
        m.close(); json.dump(cache,open('test-out/cbm.json','w'))
    return {n:cache[n]['h'] for n in names}
with ThreadPoolExecutor(2) as ex:
    fa=ex.submit(a); fb=ex.submit(b); A=fa.result(); B=fb.result()
json.dump(A,open('test-out/new.json','w'))
bad=0
for n in names:
    for i,(x,y) in enumerate(zip(A[n],B[n])):
        if x!=y:
            bad+=1; print('=====',n,'after line',i,repr(cases.C[n][i]))
            for p,q in zip(x,y):
                if p!=q: print('  NEW |%s\n  CBM |%s'%(p,q))
            break
print(len(names)-bad,'of',len(names),'same')
