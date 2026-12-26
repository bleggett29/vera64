# (C) 2026 VERA Labs by Brian Scott. MIT license.
# The exact bytes of LOAD"$" and friends, read with GET#, on two DOS ROMs.
import sys; import os; sys.path[:0]=[os.path.dirname(os.path.abspath(__file__)),os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','openroms')]
import bb,rel
from everyday import *
from petcat import prg
rel.TMO=60
def run(w,port):
    img='/tmp/bt_%s.d64'%w; blank(img); d=bytearray(open(img,'rb').read())
    o=(sum([21]*17)+1)*256
    for i,(ty,n,b) in enumerate([(0x81,b'SEQ1',7),(0x82,b'ONE',12),(0xc2,b'LOCKED',345),(0x02,b'SPLATSIXTEENCHAR',1000)]):
        e=o+32*i; d[e+2:e+5]=bytes([ty,17,i]); d[e+5:e+21]=n+b'\xa0'*(16-len(n)); d[e+30:e+32]=b.to_bytes(2,'little')
        q=16*21*256+i*256; d[q:q+8]=bytes([0,7])+b'\x01\x08ABCD'
    open(img,'wb').write(d); out={}
    m=bb.M(ROMS[w],port); m.reset(); m.c('drive',attach=img); m.c('run',frames=100)
    def rd(name,sa,n):
        prg(['10 OPEN2,8,%d,"%s":A=49152:FORI=0TO%d:GET#2,A$:POKEA+I,ASC(A$+CHR$(0)):S=ST:IFS=0THENNEXT'%(sa,name,n),'20 POKE251,I AND255:POKE252,I/256:POKE253,S:CLOSE2:OPEN15,8,15:INPUT#15,A,A$,B,C:PRINTA;A$;B;C'],'/tmp/bt_%s.prg'%w)
        m.c('load_prg',path='/tmp/bt_%s.prg'%w); m.c('paste',text='\x93RUN\r'); ready(m)
        z=bytes.fromhex(m.c('mem',addr=251,len=3)['hex'].replace(' ','')); k=z[0]+256*z[1]; h=''
        while len(h)<2*min(k+1,900): h+=m.c('mem',addr=49152+len(h)//2,len=256)['hex'].replace(' ','')
        out[name,sa]=(k,z[2],bytes.fromhex(h)[:k+1],[x.strip() for x in m.screen() if x.strip()][1:2])
    for a in (('$',0,600),('$S*',0,300),('$0:S*',0,300),('$0',0,300),('ONE',0,20),('0:*',0,20),('LOCKED',0,20),('SPLATS*',0,20),('$',2,600)): rd(*a)
    m.c('paste',text='OPEN15,8,15,"S:LOCKED":INPUT#15,A,A$,B:PRINTA;A$;B:CLOSE15\r'); ready(m); out['scratch locked']=[x for x in m.screen() if x.strip()][-2]; m.close()
    return out
from rel import ROMS
if __name__=='__main__':
    a=run('ref',8300); b=run('new',8302)
    for k in a:
        print(k,'same' if a[k]==b[k] else 'DIFFERENT\n  ref %s\n  new %s'%(a[k],b[k]))
