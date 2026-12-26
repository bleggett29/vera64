# (C) 2026 VERA Labs by Brian Scott. MIT license.
# Random disk work, the same on two DOS ROMs: seed count. Compares what the programs print and the files left.
import sys,random; import os; sys.path[:0]=[os.path.dirname(os.path.abspath(__file__)),os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','openroms')]
import everyday as e, rel
from chains import chains
rel.TMO=250
def prog(seed):
    r=random.Random(seed); names=['F%d'%i for i in range(9)]; L=[]; rl=r.choice([13,40,64,100,254])
    L.append('OPEN2,8,2,"R,L,"+CHR$(%d):CLOSE2'%rl)
    for i in range(26):
        n=r.choice(names); k=r.random()
        if k<.33: L.append('OPEN2,8,2,"%s,%s,W":FORI=1TO%d:PRINT#2,"%s"I:NEXT:CLOSE2:GOSUB2'%(n,r.choice('SPU'),r.choice([1,5,40,150]),n))
        elif k<.45: L.append('OPEN2,8,2,"%s,A":FORI=1TO%d:PRINT#2,"APP"I:NEXT:CLOSE2:GOSUB2'%(n,r.choice([1,30])))
        elif k<.6: L.append('PRINT#15,"S:%s":GOSUB2'%(n if r.random()<.8 else 'F%d,F%d'%(r.randrange(9),r.randrange(9))))
        elif k<.67: L.append('PRINT#15,"R:%s=%s":GOSUB2'%(r.choice(names),n))
        elif k<.72: L.append('PRINT#15,"V":GOSUB2')
        elif k<.78: L.append('OPEN2,8,2,"%s":Z=5:GOSUB4:CLOSE2:GOSUB2'%n)
        elif k<.92: L.append('OPEN2,8,2,"R":FORI=1TO%d:R=INT(%d*RND(1))+1:P=1:GOSUB3:PRINT#2,"R%d"I:NEXT:CLOSE2:GOSUB2'%(r.choice([1,4]),r.choice([5,30,90]),i))
        else: L.append('OPEN2,8,2,"R":R=%d:P=1:GOSUB3:Z=9:GOSUB4:CLOSE2:GOSUB2'%r.randrange(1,60))
    return [('prog',['1 X=RND(-%d):GOTO10'%seed]+e.SUB[:1]+['3 PRINT#15,"P"CHR$(98)CHR$(R)CHR$(0)CHR$(P):RETURN']+e.SUB[1:]+['10 Z=60:OPEN15,8,15']+['%d %s'%(20+10*i,x) for i,x in enumerate(L)]),'\x93RUN']
if __name__=='__main__':
    s,n=int(sys.argv[1]),int(sys.argv[2])
    for i in range(s,s+n): e.G['soak%d'%i]=prog(i)
    e.cmp(['soak%d'%i for i in range(s,s+n)])
