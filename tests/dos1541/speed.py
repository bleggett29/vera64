# (C) 2026 VERA Labs by Brian Scott. MIT license. C64 seconds for common disk jobs on two DOS ROMs.
import sys; import os; sys.path[:0]=[os.path.dirname(os.path.abspath(__file__)),os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','openroms')]
import bb,rel
from everyday import blank,P,Q,ready
from petcat import prg
J=[('SAVE 41 blocks',P(*['%d REM%s'%(10+i,'Y'*66) for i in range(140)]),'SAVE"BIG",8'),('LOAD it',None,'LOAD"BIG",8'),
 ('$ with 1 file',None,'LOAD"$",8'),
 ('write 10 SEQ files',Q('FORJ=1TO10:OPEN2,8,2,"F"+CHR$(64+J)+",S,W":PRINT#2,J:CLOSE2:NEXT'),'RUN'),
 ('REL: 100 records of 50',Q('OPEN2,8,2,"R,L,"+CHR$(50):FORJ=1TO100:PRINT#2,"REC"J:NEXT:CLOSE2'),'RUN'),
 ('REL: 30 random reads',Q('OPEN2,8,2,"R":FORJ=1TO30:R=INT(100*RND(1))+1:PRINT#15,"P"CHR$(98)CHR$(R)CHR$(0)CHR$(1):INPUT#2,A$:NEXT:CLOSE2'),'RUN'),
 ('scratch 10',Q('PRINT#15,"S:F?":GOSUB2'),'RUN'),('N0:X,01',Q('PRINT#15,"N0:X,01":GOSUB2'),'RUN')]
def go(w,port):
    img='/tmp/sp_%s.d64'%w; blank(img); m=bb.M(ROMS[w],port); m.reset(); m.c('drive',attach=img); m.c('run',frames=100); o=[]
    for n,p,l in J:
        if p: prg(p[1],'/tmp/sp_%s.prg'%w); m.c('load_prg',path='/tmp/sp_%s.prg'%w)
        m.c('paste',text='\x93'+l+'\r'); m.c('run',frames=20); k=20; t0=0
        while k<9000:
            m.c('run',frames=15); k+=15
            x=[q for q in m.screen() if q.strip()]
            if x and x[-1].strip()=='READY.': break
        o.append((n,k/50)); print(w,o[-1],flush=True)
    m.close(); return o
from rel import ROMS
if __name__=='__main__':
    a=go('ref',8310); b=go('new',8311)
    print('%-26s %8s %8s'%('','1541','new'))
    for (n,x),(_,y) in zip(a,b): print('%-26s %7.1fs %7.1fs'%(n,x,y))
