# Build de la ROM DOS 1541 clean room.
ASM   = ca65
LINK  = ld65
CFG   = src/dos1541.cfg
PY   ?= $(HOME)/.venvs/py65/bin/python

dos.bin: src/dos.o $(CFG)
	$(LINK) -C $(CFG) -Ln dos.lbl -o $@ src/dos.o

src/dos.o: src/dos.s
	$(ASM) -g -o $@ $<

test: dos.bin
	$(PY) test/test_iec.py
	$(PY) test/test_gcr.py
	$(PY) test/test_disk.py
	$(PY) test/test_bam.py
	$(PY) test/test_dir.py
	$(PY) test/test_dir_nodisk.py
	$(PY) test/test_file.py
	$(PY) test/test_save.py
	$(PY) test/test_cmd.py
	$(PY) test/test_chan.py
	$(PY) test/test_hdr_retry_nosync.py
	$(PY) test/test_cur_track_preserved.py
	$(PY) test/test_multichan.py
	$(PY) test/test_stagec.py
	$(PY) test/test_vice_ref.py

clean:
	rm -f src/dos.o dos.bin dos.lbl

.PHONY: test clean
