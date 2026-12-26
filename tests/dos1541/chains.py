import sys
def chains(p):
    d=open(p,'rb').read(); spt=lambda t: 21 if t<18 else 19 if t<25 else 18 if t<31 else 17
    B=lambda t,s:d[(sum(spt(x) for x in range(1,t))+s)*256:][:256]
    t,s=18,1; dirs=[]
    out=[]
    while t:
        dirs.append((t,s)); x=B(t,s)
        for i in range(0,256,32):
            e=x[i:i+32]
            if e[2]:
                c=[];a,b=e[3],e[4]
                while a and len(c)<800: c.append((a,b)); q=B(a,b); a,b=q[0],q[1]
                out.append((e[5:21].rstrip(b'\xa0').decode('latin1'),c,(e[21],e[22]) if e[2]&7==4 else None))
        t,s=x[0],x[1]
    return dirs,out
if __name__=='__main__':
    for p in sys.argv[1:]:
        D,o=chains(p); print(p,'dir',D)
        for n,c,ss in o:
            r='';lt=None
            for t,s in c:
                r+=(' | %d:'%t if t!=lt else '')+' %d'%s; lt=t
            print(' ',n,r[:1500],'SS',ss)
