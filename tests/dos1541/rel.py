# (C) 2026 VERA Labs by Brian Scott. MIT license.
# Black-box comparison of relative files: the same BASIC program on two DOS ROMs, screens and files compared.
import sys,os,shutil,json

import os; sys.path[:0]=[os.path.dirname(os.path.abspath(__file__)),os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','openroms')]
import bb
from disk import blank
from concurrent.futures import ThreadPoolExecutor
# ref: a folder with your Commodore ROMs; new: a folder with a dos1541 to test
ROMS={'ref':os.environ.get('CBM_ROMS','roms'),'new':os.environ.get('DOS_ROMS','open')}
TMO=400
MAXL=6
HEAD=['1 GOTO10',
 '2 INPUT#15,E,E$,T,S:PRINT"<"E;E$;T;S">":RETURN',                       # status
 '3 PRINT#15,"P"CHR$(98)CHR$(R-INT(R/256)*256)CHR$(R/256)CHR$(P):RETURN', # position channel 2
 '4 N=0',                                                                  # bytes until ST
 '5 GET#2,A$:S=ST:PRINTASC(A$+CHR$(0));:N=N+1:IFS=0ANDN<ZTHEN5',
 '6 PRINT"ST"S:RETURN',
 '7 B$="":FORI=1TOL:B$=B$+CHR$(65+I-INT(I/26)*26):NEXT:RETURN',
 '8 PRINT#15,"P"CHR$(98)CHR$(R-INT(R/256)*256)CHR$(R/256):RETURN',
 '9 DATA0']
def O(l): return '10 Z=40:OPEN15,8,15:OPEN2,8,2,"R,L,"+CHR$(%d):GOSUB2'%l
C={}
C['create']=[O(20),'20 CLOSE2:GOSUB2:CLOSE15:LOAD"$",8']
C['create2']=[O(20),'20 R=1:P=1:GOSUB3:GOSUB2:GOSUB4:GOSUB2:R=2:GOSUB3:GOSUB2:GOSUB4:GOSUB2:CLOSE2:GOSUB2']
C['rec5']=[O(20),'20 R=5:P=1:GOSUB3:GOSUB2:PRINT#2,"FIVE":GOSUB2:R=5:GOSUB3:GOSUB2:GOSUB4:GOSUB2:GOSUB4:GOSUB2:CLOSE2:GOSUB2']
C['rec100']=[O(20),'20 R=100:P=1:GOSUB3:GOSUB2:PRINT#2,"HUNDRED":GOSUB2:R=100:GOSUB3:GOSUB2:GOSUB4:GOSUB2:GOSUB4:GOSUB2:CLOSE2:GOSUB2']
C['seq']=[O(10),'20 FORJ=1TO30:PRINT#2,J:NEXT:GOSUB2','30 R=1:P=1:GOSUB3:GOSUB2:FORJ=1TO30:INPUT#2,A:PRINTA;ST;:NEXT:GOSUB2:GOSUB4:GOSUB2:CLOSE2']
C['pos']=[O(12),'20 R=1:P=1:GOSUB3:PRINT#2,"ABCDEFGHIJ":GOSUB2:R=1:P=4:GOSUB3:GOSUB2:PRINT#2,"XY";:GOSUB2:P=1:GOSUB3:GOSUB4:GOSUB2',
 '30 P=5:GOSUB3:GOSUB4:GOSUB2:P=12:GOSUB3:GOSUB2:GOSUB4:P=13:GOSUB3:GOSUB2:GOSUB4:GOSUB2:P=0:GOSUB3:GOSUB2:GOSUB4:GOSUB2:CLOSE2']
C['over']=[O(8),'20 PRINT#2,"ABCDEFG":GOSUB2:PRINT#2,"ABCDEFGH":GOSUB2:PRINT#2,"ABCDEFGHIJKLMNOP":GOSUB2:PRINT#2,"Z":GOSUB2',
 '30 P=1:FORR=1TO5:GOSUB3:GOSUB2:GOSUB4:GOSUB2:NEXT:CLOSE2']
C['exact']=[O(8),'20 PRINT#2,"ABCDEFGH";:GOSUB2:PRINT#2,"1234567890";:GOSUB2:P=6:R=3:GOSUB3:GOSUB2:PRINT#2,"XYZW";:GOSUB2','30 P=1:FORR=1TO4:GOSUB3:GOSUB4:GOSUB2:NEXT:CLOSE2']
C['reopen']=[O(20),'20 FORJ=1TO15:PRINT#2,"REC"J:NEXT:GOSUB2:CLOSE2:GOSUB2',
 '30 OPEN2,8,2,"R":GOSUB2:R=7:P=1:GOSUB3:GOSUB2:INPUT#2,A$:PRINTA$;ST:GOSUB2:PRINT#2,"NEW EIGHT":GOSUB2:INPUT#2,A$:PRINTA$;ST:CLOSE2',
 '40 OPEN2,8,2,"R,L":GOSUB2:R=8:GOSUB3:INPUT#2,A$:PRINTA$;ST:CLOSE2','50 OPEN2,8,2,"R,L,"+CHR$(21):GOSUB2:CLOSE2:OPEN2,8,2,"R,L,"+CHR$(20):GOSUB2:INPUT#2,A$:PRINTA$:CLOSE2',
 '60 OPEN2,8,2,"R,S,R":GOSUB2:CLOSE2:OPEN2,8,2,"R,L,"+CHR$(0):GOSUB2:CLOSE2']
C['badopen']=['10 Z=40:OPEN15,8,15:OPEN2,8,2,"R,L":GOSUB2:CLOSE2:OPEN2,8,2,"R,L,":GOSUB2:CLOSE2:OPEN2,8,2,"R,L,"+CHR$(0):GOSUB2:CLOSE2',
 '20 OPEN2,8,2,"R,L,"+CHR$(255):GOSUB2:CLOSE2:OPEN2,8,2,"Q,L,"+CHR$(254):GOSUB2:CLOSE2:OPEN2,8,2,"*,L,"+CHR$(9):GOSUB2:CLOSE2:OPEN2,8,2,"V*,L,"+CHR$(9):GOSUB2:CLOSE2']
C['badp']=[O(20),'20 PRINT#2,"ONE":PRINT#15,"P"CHR$(99)CHR$(1)CHR$(0)CHR$(1):GOSUB2:PRINT#15,"P"CHR$(2)CHR$(1)CHR$(0)CHR$(1):GOSUB2:PRINT#15,"P":GOSUB2',
 '30 PRINT#15,"P"CHR$(98):GOSUB2:PRINT#15,"P"CHR$(98)CHR$(1):GOSUB2:PRINT#15,"P"CHR$(98)CHR$(1)CHR$(0):GOSUB2:GOSUB4:R=0:P=1:GOSUB3:GOSUB2:GOSUB4:GOSUB2:R=65535:GOSUB3:GOSUB2:GOSUB4:GOSUB2:CLOSE2:GOSUB2']
C['short']=[O(15),'20 PRINT#2,"A LONG ONE":R=1:P=1:GOSUB3:PRINT#2,"HI":GOSUB3:GOSUB4:GOSUB3:PRINT#2,"":GOSUB3:GOSUB4:GOSUB3:PRINT#2,"";:GOSUB2:GOSUB3:GOSUB4',
 '30 GOSUB3:PRINT#2,"A"CHR$(0)CHR$(0)"B"CHR$(0);:GOSUB3:GOSUB4:GOSUB2:GOSUB3:PRINT#2,CHR$(0);:GOSUB3:GOSUB4:GOSUB2:GOSUB3:PRINT#2,CHR$(0)"Q";:GOSUB3:GOSUB4:CLOSE2']
C['getpart']=[O(15),'20 PRINT#2,"ABCDEFG":PRINT#2,"SECOND":R=1:P=1:GOSUB3:GET#2,A$,B$,C$:PRINTA$B$C$;ST:PRINT#2,"ZZ":GOSUB2:GOSUB4:GOSUB3:GOSUB4:GOSUB4:GOSUB4:CLOSE2']
C['span']=[O(100),'20 L=99:GOSUB7:FORJ=1TO7:PRINT#2,B$:NEXT:GOSUB2:Z=101:P=95:FORR=1TO8:GOSUB3:GOSUB2:GOSUB4:NEXT:CLOSE2']
C['len254']=[O(254),'20 L=79:GOSUB7:PRINT#2,B$;B$;B$;:PRINT#2,"TWO":GOSUB2:P=235:R=1:GOSUB3:GOSUB4:R=2:P=1:GOSUB3:GOSUB4:R=3:GOSUB3:GOSUB2:PRINT#2,"T":R=1:GOSUB3:PRINT#2,"X":GOSUB3:GOSUB4:CLOSE2']
C['big']=[O(254),'20 R=130:P=1:GOSUB3:GOSUB2:PRINT#2,"BIG":GOSUB2:R=125:GOSUB3:GOSUB2:GOSUB4:PRINT#2,"HALLO":R=130:GOSUB3:GOSUB4:R=126:GOSUB3:GOSUB4:CLOSE2:GOSUB2']
C['grow']=[O(30),'20 R=20:P=1:GOSUB3:PRINT#2,"A":R=60:GOSUB3:PRINT#2,"B":CLOSE2:GOSUB2:OPEN2,8,2,"R":R=90:GOSUB3:GOSUB2:PRINT#2,"C":GOSUB2:CLOSE2:OPEN2,8,2,"R"',
 '30 FORR=19TO21:GOSUB3:GOSUB2:GOSUB4:NEXT:R=60:GOSUB3:GOSUB4:R=61:GOSUB3:GOSUB4:R=90:GOSUB3:GOSUB4:GOSUB4:GOSUB2:CLOSE2']
C['scratch']=[O(254),'20 R=125:P=1:GOSUB3:PRINT#2,"X":CLOSE2:PRINT#15,"R:K=R":GOSUB2:PRINT#15,"C:C=K":GOSUB2:PRINT#15,"V":GOSUB2:OPEN2,8,2,"K":R=125:GOSUB3:GOSUB4:CLOSE2:PRINT#15,"S:K":GOSUB2:PRINT#15,"I":GOSUB2:CLOSE15:LOAD"$",8']
C['two']=['10 Z=40:OPEN15,8,15:OPEN3,8,3,"S,S,W":GOSUB2:OPEN2,8,2,"R,L,"+CHR$(20):GOSUB2:PRINT#3,"SEQ1":PRINT#2,"REL1":PRINT#3,"SEQ2":PRINT#2,"REL2":GOSUB2:CLOSE3:GOSUB2',
 '20 OPEN3,8,3,"S,S,R":GOSUB2:R=1:P=1:GOSUB3:INPUT#3,A$:PRINTA$:INPUT#2,A$:PRINTA$:INPUT#3,A$:PRINTA$:INPUT#2,A$:PRINTA$;ST:CLOSE3:GOSUB2:CLOSE2:GOSUB2']
C['tworel']=['10 Z=40:OPEN15,8,15:OPEN2,8,2,"R,L,"+CHR$(20):GOSUB2:OPEN3,8,3,"T,L,"+CHR$(20):GOSUB2:PRINT#2,"REL1":PRINT#3,"REL2":GOSUB2:CLOSE3:GOSUB2:CLOSE2:GOSUB2']
C['mread']=['10 Z=40:OPEN15,8,15:OPEN2,8,2,"M,S,W":PRINT#2,"HELLO M":CLOSE2:OPEN2,8,2,"M,S,M":GOSUB2:GOSUB4:GOSUB2:CLOSE2:OPEN2,8,2,"NOPE,S,M":GOSUB2:CLOSE2:OPEN2,8,2,"M,P,M":GOSUB2:CLOSE2']
C['full']=['10 Z=9:OPEN15,8,15:OPEN2,8,2,"R,L,"+CHR$(254):GOSUB2:R=700:P=1:GOSUB3:GOSUB2:PRINT#2,"X":GOSUB2:R=600:GOSUB3:GOSUB2:PRINT#2,"Y":GOSUB2:R=600:GOSUB3:GOSUB4:CLOSE2:GOSUB2:CLOSE15:LOAD"$",8']
OP='10 Z=40:OPEN15,8,15:GOSUB90:'
RAW='90 GET#15,A$:PRINTA$;:IFA$<>CHR$(13)THEN90'
C['raw']=['10 Z=9:OPEN15,8,15:OPEN2,8,2,"R,L,"+CHR$(20):GOSUB90:R=50:P=1:GOSUB3:GOSUB90:R=1:P=30:GOSUB3:GOSUB90:R=9999:P=1:GOSUB3:PRINT#2,"X":GOSUB90:CLOSE2:GOSUB90:END',RAW,'91 RETURN']
C['len0']=['10 Z=9:OPEN15,8,15:OPEN2,8,2,"R,L,"+CHR$(0):GOSUB2:PRINT#2,"HI":GOSUB2:CLOSE2:GOSUB2']
C['len255']=['10 Z=9:OPEN15,8,15:OPEN2,8,2,"R,L,"+CHR$(255):GOSUB2:PRINT#2,"HI":GOSUB2:CLOSE2:GOSUB2']
C['len1']=['10 Z=9:OPEN15,8,15:OPEN2,8,2,"R,L,"+CHR$(1):GOSUB2:PRINT#2,"HI";:GOSUB2:PRINT#2,"J";:R=1:P=1:GOSUB3:GOSUB2:GOSUB4:GOSUB4:GOSUB4:CLOSE2:GOSUB2']
C['wild']=['10 Z=9:OPEN15,8,15:OPEN2,8,2,"X*,L,"+CHR$(9):GOSUB2:CLOSE2:GOSUB2:OPEN2,8,2,"ABC,L,"+CHR$(9):GOSUB2:CLOSE2:OPEN2,8,2,"A*,L,"+CHR$(9):GOSUB2:CLOSE2:OPEN2,8,2,"A*":GOSUB2:CLOSE2']
C['relseq']=['10 Z=40:OPEN15,8,15:OPEN3,8,3,"S,S,W":PRINT#3,"SEQ1":PRINT#3,"SEQ2":CLOSE3:OPEN2,8,2,"R,L,"+CHR$(20):GOSUB2:PRINT#2,"REL1":PRINT#2,"REL2":OPEN3,8,3,"S,S,R":GOSUB2',
 '20 R=1:P=1:GOSUB3:INPUT#3,A$:PRINTA$:INPUT#2,A$:PRINTA$:INPUT#3,A$:PRINTA$:INPUT#2,A$:PRINTA$;ST:CLOSE3:GOSUB2:OPEN3,8,3,"U,S,W":GOSUB2:PRINT#3,"NEW":CLOSE3:CLOSE2:GOSUB2']
C['relseq2']=['10 Z=40:OPEN15,8,15:OPEN2,8,2,"R,L,"+CHR$(20):PRINT#2,"REL1":CLOSE2:OPEN3,8,3,"S,S,W":PRINT#3,"SEQ1":OPEN2,8,2,"R":GOSUB2:INPUT#2,A$:PRINTA$:PRINT#3,A$:PRINT#2,"REL2":GOSUB2:CLOSE3:GOSUB2:CLOSE2:GOSUB2']
C['copy']=[O(20),'20 PRINT#2,"ONE":R=30:P=1:GOSUB3:PRINT#2,"THIRTY":CLOSE2:PRINT#15,"C:C=R":GOSUB2:OPEN2,8,2,"C":GOSUB2:R=30:GOSUB3:GOSUB2:GOSUB4:CLOSE2:PRINT#15,"R:K=R":GOSUB2:OPEN2,8,2,"K":GOSUB2:GOSUB4:CLOSE2']
C['valid']=[O(20),'20 PRINT#2,"ONE":R=30:P=1:GOSUB3:PRINT#2,"THIRTY":CLOSE2:PRINT#15,"V":GOSUB2:OPEN2,8,2,"R":GOSUB2:R=30:GOSUB3:GOSUB2:GOSUB4:CLOSE2']
C['scr']=[O(20),'20 PRINT#2,"ONE":R=30:P=1:GOSUB3:PRINT#2,"THIRTY":CLOSE2:PRINT#15,"S:R":GOSUB2:CLOSE15:LOAD"$",8']
C['scrbig']=[O(254),'20 R=125:P=1:GOSUB3:PRINT#2,"ONE":CLOSE2:PRINT#15,"V":GOSUB2:PRINT#15,"S:R":GOSUB2:CLOSE15:LOAD"$",8']
C['repl']=[O(20),'20 PRINT#2,"ONE":CLOSE2:OPEN2,8,2,"@0:R,L,"+CHR$(30):GOSUB2:CLOSE2:GOSUB2:OPEN2,8,2,"0:R":GOSUB2:GOSUB4:CLOSE2:GOSUB2']
C['eof']=[O(100),'20 P=1:R=1:GOSUB3:GOSUB4:GOSUB4:GOSUB4:GOSUB2:Z=120:R=2:P=90:GOSUB3:GOSUB2:GOSUB4:GOSUB2:CLOSE2:GOSUB2']
C['load']=[O(20),'20 PRINT#2,"ONE":CLOSE2:GOSUB2:PRINT#15,"I":CLOSE15:LOAD"R",8']
C['pseq']=['10 Z=9:OPEN15,8,15:OPEN2,8,2,"S,S,W":PRINT#2,"HI":R=1:P=1:GOSUB3:GOSUB2:CLOSE2:OPEN2,8,2,"S":GOSUB3:GOSUB2:GOSUB4:CLOSE2:GOSUB3:GOSUB2']
C['nop']=[O(254),'20 FORJ=1TO5:PRINT#2,J:NEXT:GOSUB2:R=1:P=1:GOSUB3:PRINT#2,"Z":CLOSE2:GOSUB2:OPEN2,8,2,"R":R=6:GOSUB3:GOSUB2:PRINT#2,"SIX":R=5:GOSUB3:GOSUB4:CLOSE2:GOSUB2']
C['idle']=[O(50),'20 FORJ=1TO20:R=INT(J*7.3-INT(J*7.3/40)*40)+1:P=1:GOSUB3:PRINT#2,"N"J;R:NEXT:FORR=1TO40STEP3:GOSUB3:INPUT#2,A$:PRINTR;A$:NEXT:CLOSE2:GOSUB2']
C['two2']=['10 Z=9:OPEN15,8,15:OPEN2,8,2,"R,L,"+CHR$(20):GOSUB2:OPEN2,8,3,"R":GOSUB2:PRINT#2,"A":GOSUB2:CLOSE2:GOSUB2'.replace('OPEN2,8,3','OPEN3,8,3')]
C['full2']=['10 Z=9:OPEN15,8,15:OPEN2,8,2,"R,L,"+CHR$(254):GOSUB2:R=655:P=1:GOSUB3:GOSUB2:PRINT#2,"X":GOSUB2:GOSUB3:GOSUB4:CLOSE2:GOSUB2:CLOSE15:LOAD"$",8']
C['full3']=['10 Z=9:OPEN15,8,15:OPEN2,8,2,"R,L,"+CHR$(254):GOSUB2:R=700:P=1:GOSUB3:GOSUB2:PRINT#2,"X":GOSUB2:R=2:GOSUB3:GOSUB2:PRINT#2,"TWO":GOSUB2:GOSUB3:GOSUB4:CLOSE2:GOSUB2:CLOSE15:LOAD"$",8']
C['alone']=['10 Z=20:OPEN15,8,15:OPEN2,8,2,"R,L,"+CHR$(20):CLOSE2:OPEN2,8,2,"R":GOSUB4:CLOSE2:OPEN2,8,2,"R":GOSUB2:PRINT#2,"A":GOSUB4:CLOSE2:GOSUB2']
def list_(d):
    spt=lambda t: 21 if t<18 else 19 if t<25 else 18 if t<31 else 17
    B=lambda t,s: d[(sum(spt(x) for x in range(1,t))+s)*256:][:256]
    out={}; t,s=18,1; n=0
    b=B(18,0); used={(tt,ss) for tt in range(1,36) for ss in range(spt(tt)) if not b[4*tt+1+ss//8]>>(ss%8)&1}
    seen={(18,0)}
    while t and n<20:
        x=B(t,s); seen.add((t,s)); n+=1
        for i in range(0,256,32):
            e=x[i:i+32]
            if not e[2]: continue
            nm=e[5:21].rstrip(b'\xa0').decode('latin1'); f=[e[2],e[23],e[30]+256*e[31]]
            def ch(t,s):
                r=[];k=0
                while t and k<800 and t<36: q=B(t,s); seen.add((t,s)); r.append((t,s)); t,s=q[0],q[1]; k+=1
                return r
            da=ch(e[3],e[4]); 
            body=b''.join(B(*q)[2:] for q in da); last=B(*da[-1])[1] if da else 0
            f+=[len(da),last,body[:len(body)-255+last].hex() if da else '', body[len(body)-255+last:].hex().rstrip('0') if da else '']
            if e[2]&7==4:
                ss=ch(e[21],e[22]); f.append(len(ss))
                for k,q in enumerate(ss):
                    x2=B(*q); ptr=[(x2[j],x2[j+1]) for j in range(16,256,2) if x2[j]]
                    f.append(('ss',x2[2],x2[3],x2[1] if not x2[0] else 'link',[(x2[j],x2[j+1]) for j in range(4,16,2) if x2[j]]==ss,ptr==da[k*120:k*120+120],len(ptr)))
            if e[2]&7==4 and f[2]==0: f[2]=f[3]+f[7]
            out[nm]=f
        t,s=x[0],x[1]
    out['bam ok']=(sorted(used-seen)[:4],sorted(seen-used)[:4]); return out
def ready(m):
    for k in range(TMO):
        m.c('run',frames=100)
        x=[l for l in m.screen() if l.strip()]
        if x and x[-1].strip()=='READY.' and m.idle(): return
    print('TIMEOUT')
def go(which,name,port):
    img='/tmp/rl_%s_%s.d64'%(which,name); blank(img)
    roms=ROMS[which]
    m=bb.M(roms,port); m.reset(); m.c('drive',attach=img); m.c('run',frames=100)
    for l in HEAD+C[name]:
        assert len(l)<=250,(name,len(l)); 
    # type the program through a PRG so that lines may be long
    from petcat import prg
    prg(HEAD+C[name],'/tmp/rl_%s_%s.prg'%(which,name))
    m.c('load_prg',path='/tmp/rl_%s_%s.prg'%(which,name)); m.c('paste',text='\x93RUN\r'); ready(m)
    if 'LOAD"$"' in C[name][-1]: m.c('paste',text='LIST\r'); ready(m)
    s=bb.norm(m.screen()); m.c('drive',save=img+'.out'); m.close()
    return s,list_(open(img+'.out','rb').read())
if __name__=='__main__':
    names=[a for a in sys.argv[2:]] or list(C)
    mode=sys.argv[1]
    def one(a):
        i,n=a; r={}
        for k,w in enumerate(('ref','new') if mode=='cmp' else (mode,)): r[w]=go(w,n,8100+i*2+k)
        return n,r
    bad=0
    with ThreadPoolExecutor(2) as ex:
        for n,r in ex.map(one,enumerate(names)):
            if mode!='cmp':
                sys.stdout.flush()
                s,f=r[mode]; print('=====',n); print('\n'.join(x for x in s if x.strip()))
                for k,v in f.items(): print('   ',k,str(v)[:700])
            else:
                a,b=r['ref'],r['new']; same=a==b; bad+=not same; print(n,'same' if same else 'DIFFERENT')
                if not same:
                    shown=0
                    for x,y in zip(a[0],b[0]):
                        if x!=y and shown<MAXL: shown+=1; print('  ref |'+x+'\n  new |'+y)
                    for k in sorted(set(a[1])|set(b[1])):
                        x,y=a[1].get(k),b[1].get(k)
                        if x!=y: print('  file',k,'\n   ref',str(x)[:230],'\n   new',str(y)[:230])
    if mode=='cmp': print(len(names)-bad,'of',len(names),'same')
