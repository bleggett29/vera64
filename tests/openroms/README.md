# The built-in ROMs against Commodore's, as black boxes

Each script runs the same thing on two machines, one on the built-in Open ROMs and one on
Commodore's, and compares what they do. They read no ROM contents. Run from the repository's root, with
a folder of your own Commodore ROMs (BASIC, KERNAL, CHARGEN and the 1541's DOS):

    export CBM_ROMS=/path/to/roms
    python3 tests/openroms/cmp.py            # BASIC sessions, line by line (cases.py)
    python3 tests/openroms/disk.py           # files, LOAD, SAVE, VERIFY, relative files; compares the disks too
    python3 tests/openroms/misc.py           # STOP, RESTORE, BRK, chained and absolute LOADs, vectors
    python3 tests/openroms/fuzz.py 1 20      # random expressions: seed, number of programs
    python3 tests/openroms/bus.py $CBM_ROMS  # thousands of short TALKs, looking for a false "device not present"
    python3 tests/openroms/keys.py           # every key with SHIFT, C= and CTRL

`$NEW_ROMS` is what is compared (default `open:$CBM_ROMS`), `$VERA64` the program (default
`./target/release/vera64`).

Differences that are expected: `cmp.py` reports `vars`, `ti` and `sys` (the clock and the reset caught a
moment apart), `poke` (a byte of the KERNAL), `cmd` (the cursor's column after OPEN to the screen with a
secondary address) and `tape` (there is no SAVE to tape); `misc.py` the LOADING message with
addresses, and STOP and RESTORE pressed in the same instant; `keys.py` now and then a key whose SHIFT arrived in the
middle of the scan (other keys with `keys.py 11`).
