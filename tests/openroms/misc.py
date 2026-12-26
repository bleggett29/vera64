# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later. See README.md here.
import bb,disk,re
from concurrent.futures import ThreadPoolExecutor
def key(m,*k,n=4): m.c('keys',keys=list(k),frames=n); m.c('run',frames=n+40)
def tests(tag,roms,port):
    m=bb.M(roms,port); o={}
    def start(d=None):
        m.reset()
        if d: m.c('drive',attach=d); m.c('run',frames=60)
        m.c('paste',text='\x93'); m.c('run',frames=10)
    def snap(n): o[n]=bb.norm(m.screen())
    def dr():
        for k in range(300):
            m.c('run',frames=50)
            if not m.c('drive').get('motor') and m.idle(): break
    start(); m.line('10 A=A+1:GOTO10'); m.line('RUN',200); key(m,'STOP'); m.line('?A>10'); m.line('CONT',100); key(m,'STOP'); m.line('20 STOP'); m.line('CONT'); snap('stop')
    start(); m.line('10 INPUTA$'); m.line('RUN'); key(m,'STOP'); m.line('X'); snap('stop in input')
    start(); m.line('10 POKE53280,5:GOTO10'); m.line('RUN',60); m.c('keys',keys=['STOP','RESTORE'],frames=6); m.c('run',frames=120); m.line('?PEEK(53280)AND15'); m.line('LIST'); snap('stop-restore')
    start(); m.line('POKE49152,0'); m.line('SYS49152'); m.line('?"OK AFTER BRK"'); snap('brk')
    d='/tmp/m_%s.d64'%tag; disk.blank(d); start(d)
    for l in ['FORI=0TO7:POKE49152+I,I*3:NEXT','10 REM TO BE REPLACED']: m.line(l)
    # save C000-C007 through the KERNAL parameters set by SYS57812, documented trick
    m.line('POKE253,0:POKE254,192:POKE781,8:POKE782,192'); m.line('SYS57812"BIN",8,1:POKE780,253:POKE781,8:POKE782,192:SYS65496'); dr()
    m.line('FORI=0TO7:POKE49152+I,0:NEXT'); m.line('LOAD"BIN",8,1'); dr(); m.line('NEW'); m.line('FORI=0TO7:?PEEK(49152+I);:NEXT'); snap('sys57812')
    for l in ['NEW','10 IFA=0THENA=1:?"A";:LOAD"BIN",8,1','20 ?"B";A;PEEK(49153)','30 A$="KEPT "+"STRING":LOAD"NEXT",8','SAVE"MAIN",8']: m.line(l); dr()
    for l in ['NEW','10 ?"NEXT:";A;A$','SAVE"NEXT",8','LOAD"MAIN",8','RUN']: m.line(l); dr()
    snap('chain')
    m.line('\x93LOAD"MAIN",8',60) ; key(m,'STOP',n=30); dr(); snap('stop load')
    # vectors: a wedge on IGONE, IMAIN etc. is reachable; ICRNCH/IQPLOP/IEVAL pointers go through $0300
    start()
    for a in range(0x300,0x30c,2): pass
    for l in ['POKE828,238:POKE829,32:POKE830,208:POKE831,76:POKE832,PEEK(776):POKE833,PEEK(777)','B=PEEK(53280):POKE776,60:POKE777,3','?"HOOKED"','POKE776,PEEK(832):POKE777,PEEK(833)','?PEEK(53280)<>B']: m.line(l)
    snap('igone hook')
    start()
    for l in ['POKE828,169:POKE829,33:POKE830,32:POKE831,210:POKE832,255','POKE833,76:POKE834,PEEK(768):POKE835,PEEK(769)','POKE768,60:POKE769,3','?"X"','FOO']: m.line(l)
    snap('ierror hook')
    start()
    for l in ['POKE828,76:POKE829,60:POKE830,3']: m.line(l)
    m.c('paste',text='SYS828\r'); m.c('run',frames=60); m.c('keys',keys=['STOP'],frames=30); m.c('run',frames=8); m.c('keys',keys=['RESTORE'],frames=4); m.c('run',frames=200); m.line('?"ALIVE"'); snap('restore out of a loop')
    m.close(); return o
with ThreadPoolExecutor(2) as ex:
    a=ex.submit(tests,'new',disk.T,7051); b=ex.submit(tests,'cbm',bb.CBM,7052); A=a.result(); B=b.result()
for n in A:
    same=A[n]==B[n]; print('##',n,'same' if same else 'DIFFERENT')
    if not same:
        for p,q in zip(A[n],B[n]):
            if p or q: print('  %s %-40s|%s'%(' ' if p==q else '*',p,q))
print('\n'.join(x for x in A['chain'] if x)[-400:])
