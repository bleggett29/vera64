# (C) 2026 VERA Labs by Brian Scott. MIT license.
# Black-box comparison of everyday use: direct-mode lines on two DOS ROMs. A line may be a (string, frames) pair.
import sys

import os; sys.path[:0]=[os.path.dirname(os.path.abspath(__file__)),os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','openroms')]
import rel,bb
from rel import blank,list_,ready
from concurrent.futures import ThreadPoolExecutor
ST='OPEN15,8,15:FORI=1TO1'   # not used
G={}
def prgline(*l): return list(l)
MK=['10 OPEN15,8,15','20 FORI=1TON:OPEN2,8,2,"FILE"+MID$(STR$(I),2)+",S,W":PRINT#2,"DATA";I:CLOSE2:NEXT','30 GOSUB2:END','2 INPUT#15,E,E$,T,S:PRINT"<"E;E$;T;S">":RETURN']
def P(*l): return ('prog',list(l))
SUB=['2 INPUT#15,E,E$,T,S:PRINT"<"E;E$;T;S">":RETURN','4 N=0','5 GET#2,A$:S=ST:PRINTASC(A$+CHR$(0));:N=N+1:IFS=0ANDN<ZTHEN5','6 PRINT"ST"S:RETURN']
def Q(*l): return ('prog',['1 GOTO10']+SUB+['10 Z=60:OPEN15,8,15']+['%d %s'%(20+10*i,x) for i,x in enumerate(l)])
G['names']=[P('10 PRINT"ONE"'),'SAVE"0:ONE",8','SAVE":TWO",8','SAVE"THREE",8,1','NEW','LOAD"0:ONE",8','LIST','NEW','LOAD":*",8,1','LIST','NEW','LOAD"0:TH*",8','LIST','LOAD"T?O",8','LOAD"TWO,P",8','LOAD"TWO,P,R",8','LOAD"ZZ",8','LOAD"$",8','LIST']
G['dirpat']=[P('10 PRINT"ONE"'),'SAVE"ALPHA",8','SAVE"BETA",8',P('10 OPEN1,8,2,"ASEQ,S,W":PRINT#1,"X":CLOSE1'),'RUN','\x93LOAD"$0",8','LIST','LOAD"$0:A*",8','LIST','LOAD"$:B*",8','LIST','LOAD"$A*",8','LIST','LOAD"$*=S",8','LIST','LOAD"$:*=P",8','LIST']
G['many']=[('prog',['5 N=20']+MK),'RUN','\x93LOAD"$",8','LIST']
G['many2']=[('prog',['5 N=60']+MK),'RUN','\x93LOAD"$",8','LIST','LOAD"$:FILE1*",8','\x93LIST']
G['star']=[P('10 PRINT"ONE"'),'SAVE"ONE",8',P('10 PRINT"TWO"'),'SAVE"TWO",8','LOAD"TWO",8','NEW','LOAD"*",8','LIST','OPEN15,8,15,"UJ":CLOSE15',('',200),'LOAD"*",8','LIST']
G['types']=[Q('OPEN2,8,2,"S1,S,W":PRINT#2,"X":CLOSE2:OPEN2,8,2,"U1,U,W":PRINT#2,"Y":CLOSE2:OPEN2,8,2,"P1,P,W":PRINT#2,"Z":CLOSE2:GOSUB2'),'RUN','LOAD"S1",8',Q('GOSUB2'),'RUN','LOAD"S1,S",8',Q('GOSUB2'),'RUN','LOAD"U1",8',Q('OPEN2,8,2,"P1":GOSUB2:GOSUB4:CLOSE2:OPEN2,8,2,"P1,S":GOSUB2:CLOSE2:OPEN2,8,2,"S1,P,R":GOSUB2:CLOSE2:OPEN2,8,2,"S1,R":GOSUB2:GOSUB4:CLOSE2'),'RUN']
G['cmds']=[Q('OPEN2,8,2,"A,S,W":PRINT#2,"X":CLOSE2:PRINT#15,"R0:B=A":GOSUB2:PRINT#15,"R:C=0:B":GOSUB2:PRINT#15,"RENAME0:D=C":GOSUB2:PRINT#15,"C0:E=0:D":GOSUB2:PRINT#15,"S0:D,E":GOSUB2:PRINT#15,"SCRATCH0:Q":GOSUB2',
  'PRINT#15,"I0":GOSUB2:PRINT#15,"INITIALIZE":GOSUB2:PRINT#15,"V0":GOSUB2:PRINT#15,"VALIDATE":GOSUB2:PRINT#15,"X":GOSUB2:PRINT#15,"":GOSUB2:PRINT#15,"S":GOSUB2:PRINT#15,"R:A":GOSUB2:PRINT#15,"N":GOSUB2:PRINT#15,"UI":GOSUB2'),'RUN']
G['newq']=[Q('OPEN2,8,2,"A,S,W":PRINT#2,"X":CLOSE2:PRINT#15,"N0:QUICK":GOSUB2:CLOSE15'),'RUN','LOAD"$",8','LIST']
G['new']=[Q('PRINT#15,"N0:FULL DISK,XY":GOSUB2:OPEN2,8,2,"A,S,W":PRINT#2,"X":CLOSE2:GOSUB2:CLOSE15'),'RUN','LOAD"$",8','LIST']
G['dirchan']=[P('10 PRINT"ONE"'),'SAVE"ONE",8',Q('OPEN2,8,2,"$":GOSUB2:Z=300:GOSUB4:CLOSE2:GOSUB2'),'\x93RUN',Q('OPEN2,8,0,"$":GOSUB2:Z=300:GOSUB4:CLOSE2:GOSUB2'),'\x93RUN',]
G['uipl']=[Q('PRINT#15,"UI":FORI=1TO3000:NEXT:GOSUB2:PRINT#15,"UI-":GOSUB2:PRINT#15,"UI+":GOSUB2:PRINT#15,"U9":FORI=1TO3000:NEXT:GOSUB2:PRINT#15,"I0:":GOSUB2')]+['RUN']
G['splat']=[('image','splat'),'LOAD"$",8','LIST','LOAD"OPENF",8',Q('GOSUB2:OPEN2,8,2,"OPENF":GOSUB2:CLOSE2:OPEN2,8,2,"OPENF,P,M":GOSUB2:Z=5:GOSUB4:CLOSE2:PRINT#15,"V":GOSUB2'),'RUN','LOAD"$",8','LIST']
G['repl']=[P('10 PRINT"ONE"'),'SAVE"X",8',P('10 PRINT"TWO"'),'SAVE"X",8','SAVE"@0:X",8','SAVE"@:X",8','NEW','LOAD"X",8','LIST',Q('GOSUB2'),'RUN']
G['long']=[Q('OPEN2,8,2,"BIG,S,W":FORI=1TO400:PRINT#2,"LINE"I:NEXT:CLOSE2:GOSUB2:OPEN2,8,2,"BIG":FORI=1TO400:INPUT#2,A$:NEXT:PRINTA$;ST:CLOSE2:GOSUB2'),'RUN','LOAD"$",8','LIST']
G['wscr']=[Q('OPEN2,8,2,"OLD,S,W":PRINT#2,"X":CLOSE2:OPEN2,8,2,"W,S,W":FORI=1TO60:PRINT#2,"LINE"I:NEXT:PRINT#15,"S:OLD":GOSUB2:FORI=1TO60:PRINT#2,"LINE"I:NEXT:CLOSE2:GOSUB2'),'RUN']
G['dev']=[Q('PRINT#15,"M-W"CHR$(119)CHR$(0)CHR$(2)CHR$(41)CHR$(73):CLOSE15:OPEN15,9,15:PRINTST:GOSUB2:CLOSE15'),'RUN']
G['mr']=[Q('PRINT#15,"M-W"CHR$(0)CHR$(5)CHR$(3)"ABC":PRINT#15,"M-R"CHR$(0)CHR$(5)CHR$(3):GET#15,A$,B$,C$:PRINTA$B$C$:PRINT#15,"I":GOSUB2'),'RUN']
G['block']=[Q('OPEN2,8,2,"#":GOSUB2:PRINT#15,"U1 2 0 18 0":GOSUB2:Z=8:GOSUB4:PRINT#15,"B-P 2 144":GOSUB2:Z=16:GOSUB4:PRINT#15,"B-P 2 0":PRINT#2,"HELLO";:PRINT#15,"U2 2 0 1 0":GOSUB2:PRINT#15,"U1:2,0,1,0":GOSUB2:Z=8:GOSUB4:CLOSE2:GOSUB2',
  'OPEN2,8,2,"#1":GOSUB2:CLOSE2:PRINT#15,"B-A:0,1,5":GOSUB2:PRINT#15,"B-A:0,1,5":GOSUB2:PRINT#15,"B-F:0,1,5":GOSUB2:PRINT#15,"U1 5 0 1 0":GOSUB2'),'RUN']
G['two#']=[Q('OPEN2,8,2,"#":OPEN3,8,3,"#":GOSUB2:PRINT#15,"U1 2 0 18 0":PRINT#15,"U1 3 0 18 1":GOSUB2:Z=4:GOSUB4:CLOSE3:CLOSE2:GOSUB2'),'RUN']
G['da+w']=[Q('OPEN2,8,2,"#":OPEN3,8,3,"F,S,W":GOSUB2:PRINT#15,"U1 2 0 18 0":Z=4:GOSUB4:PRINT#3,"XYZ":CLOSE3:GOSUB2:CLOSE2:OPEN2,8,2,"F":GOSUB4:CLOSE2'),'RUN']
G['r3']=[Q('FORI=2TO4:OPENI,8,I,"F"+CHR$(48+I)+",S,W":PRINT#I,"FILE"I:CLOSEI:NEXT:FORI=2TO4:OPENI,8,I,"F"+CHR$(48+I):GOSUB2:NEXT:FORI=2TO4:INPUT#I,A$:PRINTA$;ST:CLOSEI:NEXT'),'RUN']
G['dfull']=[('image','nearfull'),P('10 REM'+'X'*60,*['%d REM%s'%(20+i,'Y'*60) for i in range(40)]),'SAVE"BIG",8',Q('GOSUB2:OPEN2,8,2,"SM,S,W":PRINT#2,"X":CLOSE2:GOSUB2'),'RUN','LOAD"$",8','LIST']
G['tworw']=[Q('OPEN2,8,2,"A,S,W":PRINT#2,"AAA":OPEN3,8,3,"B,S,W":GOSUB2:PRINT#3,"BBB":CLOSE3:CLOSE2:GOSUB2'),'RUN','LOAD"$",8','LIST']
MR='PRINT#15,"M-W"CHR$(0)CHR$(5)CHR$(3)"ABC":PRINT#15,"M-R"CHR$(0)CHR$(5)CHR$(3)'
# an answer to M-R that is read in part, or up to the CR behind it, and then other work on the disk before the status is read
G['mrst1']=[Q(MR+':GET#15,A$,B$,C$:PRINTA$B$C$:INPUT#15,A$:PRINTA$;ST:GOSUB2'),'RUN']
G['mrst2']=[P('10 PRINT"ONE"'),'SAVE"ONE",8',Q(MR+':GET#15,A$,B$,C$:PRINTA$B$C$:OPEN2,8,2,"ONE":CLOSE2:GOSUB2'),'RUN']
G['mrst3']=[Q(MR+':GET#15,A$:PRINTA$:OPEN2,8,2,"W,S,W":PRINT#2,"X":CLOSE2:GOSUB2:GOSUB2'),'RUN']
G['mrst4']=[Q(MR+':GET#15,A$,B$,C$:PRINTA$B$C$:SAVE"@0:SELF",8',':GOSUB2:SAVE"@0:SELF",8:GOSUB2'),'RUN','LOAD"SELF",8']
G['mrst5']=[Q(MR+':OPEN2,8,2,"NONE":GOSUB2:CLOSE2:GOSUB2'),'RUN']
G['mrst6']=[Q(MR+':GET#15,A$,B$,C$:LOAD"$",8',),'RUN',P('10 OPEN15,8,15:INPUT#15,E,E$,T,S:PRINT"<"E;E$;T;S">"'),'RUN']
G['mrst7']=[Q(MR+':GET#15,A$,B$,C$:Z=20:FORI=1TO20:GET#15,A$:PRINTASC(A$+CHR$(0));ST;:NEXT'),'RUN']
G['mrst8']=[Q(MR+':GET#15,A$,B$,C$:PRINT#15,"I0":GOSUB2'),'RUN']
G['mrst9']=[Q(MR+':FORI=1TO20:GET#15,A$:PRINTASC(A$+CHR$(0));ST;:NEXT'),'RUN']
def image(kind,p):
    d=bytearray(open(p,'rb').read()); spt=lambda t: 21 if t<18 else 19 if t<25 else 18 if t<31 else 17
    o=lambda t,s:(sum(spt(x) for x in range(1,t))+s)*256
    if kind=='splat':
        e=o(18,1); d[e+2:e+5]=bytes([2,17,0]); d[e+5:e+21]=b'OPENF'+b'\xa0'*11
        d[o(17,0):o(17,0)+16]=bytes([17,10])+b'SPLATDATA12345'; b=o(18,0)+4*17; d[b]-=1; d[b+1]&=0xfe
    if kind=='nearfull':
        for t in range(1,36):
            if t not in(18,20): d[o(18,0)+4*t:o(18,0)+4*t+4]=bytes(4)
        b=o(18,0)+80; d[b:b+4]=bytes([5,0x1f,0,0])
    open(p,'wb').write(d)
def go(which,name,port):
    n2=name.replace('#','x').replace('+','p'); img='/tmp/ge_%s_%s.d64'%(which,n2); blank(img); out=[]
    for l in G[name]:
        if l[0]=='image': image(l[1],img)
    m=bb.M(ROMS[which],port); m.reset(); m.c('drive',attach=img); m.c('run',frames=100)
    from petcat import prg
    try:
        for i,l in enumerate(G[name]):
            if isinstance(l,tuple):
                if l[0]=='prog':
                    f='/tmp/ge_%s_%s.prg'%(which,n2); prg(l[1],f); m.c('load_prg',path=f); continue
                if l[0]=='image': continue
                m.c('run',frames=l[1]); continue
            m.c('paste',text=l+'\r'); ready(m); out.append((l,bb.norm(m.screen())))
    finally:
        m.c('drive',save=img+'.out'); m.close()
    d=open(img+'.out','rb').read()
    return out,list_(d),d
def cmp(names):
    bad=0
    def one(a): 
        i,n=a; return n,go('ref',n,8200+2*i),go('new',n,8201+2*i)
    with ThreadPoolExecutor(2) as ex:
        for n,a,b in ex.map(one,enumerate(names)):
            shown=0; same=True
            for (l,x),(_,y) in zip(a[0],b[0]):
                x,y=[[r for r in z if not any(w in r for w in ('SYSTEM 64','BYTES ARE BELONG','COMMODORE 64 BASIC','BASIC BYTES FREE'))] for z in (x,y)]   # the start screens differ
                if x!=y:
                    same=False
                    if shown<1:
                        shown+=1; print('  '+n,'after',repr(l))
                        for p,q in zip(x,y):
                            if p or q: print('   %s%-40s|%s'%(' ' if p==q else '*',p,q))
            f=lambda z:{k:v[:4]+v[4:6] if isinstance(v,list) else v for k,v in z.items()}
            if f(a[1])!=f(b[1]):
                same=False
                for k in sorted(set(a[1])|set(b[1])):
                    if a[1].get(k)!=b[1].get(k): print('  '+n,'file',k,'\n     ref',str(a[1].get(k))[:200],'\n     new',str(b[1].get(k))[:200])
            print(n,'same' if same else 'DIFFERENT','(disk identical)' if a[2]==b[2] else ''); bad+=not same; sys.stdout.flush()
    print(len(names)-bad,'of',len(names),'same')
from rel import ROMS
if __name__=='__main__': rel.TMO=60; cmp(sys.argv[1:] or list(G))
