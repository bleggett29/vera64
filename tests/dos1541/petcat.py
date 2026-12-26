# (C) 2026 VERA Labs by Brian Scott. MIT license. Tokenise BASIC lines into a PRG with VICE's petcat.
import subprocess
def prg(lines,path):
    subprocess.run(['petcat','-w2','-o',path,'--'],input='\n'.join(l.lower() for l in lines).encode()+b'\n',check=True)
