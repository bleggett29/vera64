# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
# Thousands of short TALKs on the built-in KERNAL with Commodore's 1541 DOS: ST must never say
# "device not present". Usage: bus.py ROMDIR [runs]   (ROMDIR holds a dos1541* file)
import sys,shutil,os,tempfile
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import bb
bad=0; blank=os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','scripts','data','blank.d64')
for d in range(int(sys.argv[2]) if len(sys.argv)>2 else 4):
    img=os.path.join(tempfile.gettempdir(),'bus%d.d64'%d); shutil.copy(blank,img)
    m=bb.M('open:'+sys.argv[1],8600+d); m.c('drive',attach=img); m.c('run',frames=150)
    for l in ['10 OPEN15,8,15','30 FORI=1TO2000:GET#15,X$:IFST<0THENN=N+1','40 NEXT:PRINT"BAD"N:END']:
        m.c('paste',text=l+'\r'); m.c('run',frames=100+d)       # d shifts the raster and timer phase
    m.c('paste',text='\x93RUN\r')
    for i in range(20):
        m.c('run',frames=1000); s=' '.join(m.screen())
        if 'BAD' in s: break
    ok='BAD 0' in s; bad+=not ok; print('run',d,'ok' if ok else s.strip()[:80]); m.close()
print('bus:','ok' if not bad else '%d of the runs failed'%bad); sys.exit(bad>0)
