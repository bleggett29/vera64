# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later. See README.md here.
import random,bb,sys,json
from concurrent.futures import ThreadPoolExecutor
from disk import T
R=random.Random(int(sys.argv[1]) if len(sys.argv)>1 else 1)
def num():
    k=R.random()
    if k<.4: return str(R.randint(0,300))
    if k<.6: return '%.*f'%(R.randint(1,6),R.uniform(0,1000))
    if k<.7: return '%d.%dE%s%d'%(R.randint(0,9),R.randint(0,99999),R.choice(['','-','+']),R.randint(0,15))
    return R.choice(['A','B','C','I%','X(1)','X(2)'])
def e(d):
    if d<=0 or R.random()<.15: return num()
    k=R.random()
    if k<.55: return e(d-1)+R.choice('+-*/')+e(d-1)
    if k<.62: return '('+e(d-1)+')'
    if k<.68: return e(d-1)+R.choice(['=','<','>','<=','>=','<>'])+e(d-1)
    if k<.72: return '('+e(d-1)+R.choice(['AND','OR'])+num()+')'
    if k<.75: return 'NOT'+num()
    if k<.79: return '-'+e(d-1)
    if k<.82: return 'ABS('+e(d-1)+')^'+R.choice(['2','.5','3','-1','1.7'])
    if k<.97: return R.choice(['SIN','COS','ATN','INT','SGN','ABS','TAN'])+'('+e(d-1)+')'
    return R.choice(['LEN(S$)','ASC(S$)','VAL("%s")'%num(),'LEN(STR$(%s))'%num(),'EXP(SIN(%s))'%num(),'LOG(1+ABS(%s))'%num(),'SQR(ABS(%s))'%num()])
def s(d):
    if d<=0: return R.choice(['S$','T$','"XY"','STR$(%s)'%num(),'CHR$(%d)'%R.randint(65,90)])
    k=R.random()
    if k<.4: return s(d-1)+'+'+s(d-1)
    if k<.6: return 'LEFT$(%s,%d)'%(s(d-1),R.randint(0,9))
    if k<.8: return 'RIGHT$(%s,%d)'%(s(d-1),R.randint(0,9))
    return 'MID$(%s,%d,%d)'%(s(d-1),R.randint(1,6),R.randint(0,9))
progs=[]
for p in range(int(sys.argv[2]) if len(sys.argv)>2 else 12):
    L=['1 A=1.5:B=-7:C=100:I%=12:X(1)=3.25:X(2)=-.001:S$="HELLO":T$="WORLD 42"']; n=2
    while n<16:
        x=('?'+e(3)) if R.random()<.8 else '?"["'+s(2)+'"]"'
        if len(x)<74: L.append('%d %s'%(n,x)); n+=1
    progs.append(L)
def go(roms,port):
    m=bb.M(roms,port); o=[]
    for L in progs:
        m.reset()
        for l in L: m.c('paste',text=l+'\r'); m.c('run',frames=25)
        m.c('paste',text='\x93'); m.c('run',frames=10)
        for k in range(2,16): m.line('RUN%d'%k) if 0 else None
        # run line by line, so that one error does not hide the rest
        out=[]
        m.c('paste',text='GOSUB1\r'.replace('GOSUB1','RUN')); m.c('run',frames=60)
        for t in range(16):
            while not m.idle(): pass
            sc=bb.norm(m.screen()); out.append(sc)
            j=' '.join(sc); 
            import re
            er=re.findall(r'IN (\d+)',j)
            if not er: break
            m.c('paste',text='\x93GOTO%d\r'%(int(er[-1])+1)); m.c('run',frames=40)
            if int(er[-1])>=15: break
        o.append(out)
    m.close(); return o
with ThreadPoolExecutor(2) as ex:
    a=ex.submit(go,T,7041); b=ex.submit(go,bb.CBM,7042); A=a.result(); B=b.result()
bad=0;cnt=0
for L,x,y in zip(progs,A,B):
    cnt+=14
    if x!=y:
        bad+=1; print('---- DIFF'); print('\n'.join(L))
        for p,q in zip(x,y):
            for u,v in zip(p,q):
                if u!=v: print('  NEW |%s\n  CBM |%s'%(u,v))
print(len(progs),'programs',cnt,'expressions; programs that differ:',bad)
