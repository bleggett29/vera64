# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later. See README.md here.
import bb,shutil,sys,os,random,json
from concurrent.futures import ThreadPoolExecutor
T=bb.NEW
def blank(p,name=b'TEST DISK',id=b'01'):
    spt=lambda t: 21 if t<18 else 19 if t<25 else 18 if t<31 else 17
    d=bytearray(174848); off=sum(spt(t) for t in range(1,18))*256
    b=bytearray(256); b[0]=18;b[1]=1;b[2]=0x41
    for t in range(1,36):
        n=spt(t); m=(1<<n)-1
        if t==18: m&=~3
        b[4*t]=bin(m).count('1'); b[4*t+1:4*t+4]=m.to_bytes(3,'little')
    b[0x90:0xab]=b'\xa0'*27; b[0x90:0x90+len(name)]=name; b[0xa2:0xa4]=id; b[0xa5:0xa7]=b'2A'
    d[off:off+256]=b; d[off+257]=0xff; open(p,'wb').write(d)
S={}
S['seq']='''10 OPEN1,8,2,"DATA,S,W":FORI=1TO5:PRINT#1,I*1.5","CHR$(64+I)","I%:NEXT
20 PRINT#1,"LAST;LINE":CLOSE1
30 OPEN1,8,2,"DATA,S,R"
40 FORI=1TO5:INPUT#1,A,B$,C:PRINTA;B$;C;ST:NEXT
50 INPUT#1,A$:PRINTA$;ST:CLOSE1
60 OPEN1,8,2,"DATA,S,R":FORI=1TO12:GET#1,A$:PRINTASC(A$+CHR$(0));:NEXT:CLOSE1
70 OPEN15,8,15:INPUT#15,E,E$,T,S:PRINT:PRINTE;E$;T;S:CLOSE15
RUN
OPEN1,8,2,"NOFILE,S,R":INPUT#1,A$
CLOSE1:OPEN15,8,15:GET#15,A$
OPEN1,8,2,"DATA,S,R":FORI=1TO5:INPUT#1,X:NEXT'''
S['save']='''10 PRINT"PROGRAM ONE":X=5
20 LOAD"TWO",8
SAVE"ONE",8
VERIFY"ONE",8
30 REM
VERIFY"ONE",8
NEW
10 PRINT"PROGRAM TWO";X
SAVE"TWO",8
NEW
LOAD"ONE",8
LIST
RUN
LIST
LOAD"NOPE",8
LOAD"$",8
LIST
LOAD"*",8,1
?FRE(0)'''
S['bin']='''POKE43,0:POKE44,192:POKE45,8:POKE46,192:FORI=0TO7:POKE49152+I,I*3:NEXT
SAVE"BIN",8,1
SYS64738'''
S['bin2']='''10 IFA=0THENA=1:LOAD"BINA",8,1
20 PRINT"LOADED";A:FORI=0TO3:PRINTPEEK(49152+I);:NEXT:PRINT
30 POKE49155,99:SYS57812"BINA",8,1:POKE780,0:SYS65493:PRINTPEEK(49155)
RUN'''
S['mix']='''10 OPEN2,8,2,"NUM,S,W":PRINT#2,1;2;3:PRINT#2,"A","B":PRINT#2,"Q""R":CLOSE2
20 OPEN2,8,2,"NUM,S,R"
30 GET#2,A$:IFST=0THENPRINTASC(A$+CHR$(0));:GOTO30
40 PRINT:PRINTST:CLOSE2
50 OPEN2,8,2,"NUM,S,A":PRINT#2,"MORE":CLOSE2:OPEN2,8,2,"NUM":INPUT#2,A$,B$,C$,D$
60 PRINTA$:PRINTB$:PRINTC$:PRINTD$:PRINTST:CLOSE2
RUN'''
S['cmdlist']='''10 PRINT"HELLO WORLD"
20 FORI=1TO3:NEXT
OPEN4,8,4,"LST,S,W":CMD4:LIST
PRINT#4:CLOSE4
NEW
10 OPEN4,8,4,"LST"
20 INPUT#4,A$:PRINTA$:IFST=0THEN20
30 CLOSE4
RUN'''
S['rel']='''10 OPEN15,8,15:OPEN2,8,2,"R,L,"+CHR$(20)
20 PRINT#15,"P"CHR$(98)CHR$(5)CHR$(0)CHR$(1):PRINT#2,"RECORD FIVE"
30 PRINT#15,"P"CHR$(98)CHR$(5)CHR$(0)CHR$(1):INPUT#2,A$:PRINTA$
40 CLOSE2:PRINT#15,"I":INPUT#15,A,B$:PRINTA;B$:CLOSE15
RUN'''
def prg(p,addr,data): open(p,'wb').write(bytes([addr&255,addr>>8])+data)
def go(tag,roms,port):
    m=bb.M(roms,port); out={}
    for n,t in S.items():
        d='/tmp/bbd_%s_%s.d64'%(tag,n); blank(d)
        m.reset(); m.c('drive',attach=d); m.c('run',frames=60); m.c('paste',text='\x93'); m.c('run',frames=10); h=[]
        for l in t.split('\n'):
            l=l.replace('BINA','BIN') if 0 else l
            m.line(l)
            # wait for the drive
            for k in range(200):
                r=m.c('drive')
                if not r.get('motor'): break
                m.c('run',frames=50)
            else: pass
            for k in range(400):
                if m.idle(): break
            h.append(bb.norm(m.screen()))
        m.c('drive',save=d+'.out'); out[n]=h
    m.close(); return out
if __name__=='__main__':
    del S['bin'],S['bin2']
    if len(sys.argv)>1: S={k:S[k] for k in sys.argv[1:]}
    with ThreadPoolExecutor(2) as ex:
        a=ex.submit(go,'new',T,7021); b=ex.submit(go,'cbm',bb.CBM,7022); A=a.result(); B=b.result()
    json.dump([A,B],open('test-out/disk.json','w'))
    for n in S:
        k=0
        for i,(x,y) in enumerate(zip(A[n],B[n])):
            if [q for q in x if 'VERIFYING' not in q and 'LOADING' not in q]!=[q for q in y if 'VERIFYING' not in q and 'LOADING' not in q]:
                k=1; print('=====',n,'line',i,S[n].split('\n')[i])
                for p,q in zip(x,y):
                    if p or q: print('  %s %-40s|%s'%(' ' if p==q else '*',p,q))
                break
        fa=open('/tmp/bbd_new_%s.d64.out'%n,'rb').read(); fb=open('/tmp/bbd_cbm_%s.d64.out'%n,'rb').read()
        print(n,'screens','differ' if k else 'same','disk','same' if fa==fb else 'differs')
