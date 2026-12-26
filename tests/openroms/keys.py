# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later. See README.md here.
import bb,sys
def sweep(r,port):
    m=bb.M(r,port); o={}
    K=list('ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789')+['+','-','*','@',':',';','=',',','.','/','POUND','UP','LEFT','SPACE','RETURN','DEL','HOME','DOWN','RIGHT','F1','F3','F5','F7','STOP']
    m.reset()
    # a tiny program: loop: JSR GETIN; BEQ loop; STA $033C; JMP loop
    m.c('mem_write',addr='$c000',hex='20e4fff0fb8d3c034c00c0'); m.c('paste',text='SYS49152\r'); m.c('run',frames=20)
    bad=[]
    for mod in (None,'LSHIFT','CBM','CTRL'):
        for k in K:
            if mod and k=='STOP': continue
            m.c('mem_write',addr='$033c',hex='00')
            ks=[k] if not mod else [mod,k]
            try: m.c('keys',keys=ks,frames=4)
            except Exception as e: bad.append(k); continue
            m.c('run',frames=int(sys.argv[1]) if len(sys.argv)>1 else 9); o[(mod,k)]=m.c('mem',addr='$033c',len=1)['hex']
    m.close(); return o,sorted(set(bad))
a,b1=sweep(bb.NEW,7331); c,b2=sweep(bb.CBM,7332)
print('unknown key names',b1)
d=[(k,a[k],c[k]) for k in a if a[k]!=c[k]]; print(len(a),'combinations,',len(d),'differ'); 
for x in d: print(x[0],'new',x[1],'cbm',x[2],end=' ; ')
print()
