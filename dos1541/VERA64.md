# Changes made for VERA64 (25 December 2026)

This is Pascual Candel Palazón's clean-room 1541 DOS (MIT license) as extended by Vera up to stage C, finished here by
VERA Labs (Brian Scott), under the same license and the same rules (`PROCEDENCIA.md`): documentation of the hardware
and the disk format, and a reference 1541 as a black box. No disassembly of Commodore's DOS was read.
The comparison scripts are VERA64's `tests/dos1541/`.

**Stage D**
* Relative files (type L): create, open, `P`, read, write, grow, side sectors, up to 720 blocks. Errors 50, 51 and 52.
  No buffer is reserved for them: DIR_BUF is a cache of one block and DATA_BUF holds the record, so one relative
  file works next to read channels and a file being written.
* SCRATCH and VALIDATE include the side sectors. Mode M; error 60 for a file that wasn't closed.

**Everyday use**
* Channel 0 is a channel like the others: `LOAD"0:NAME"`, `":*"`, `"NAME,S"`, `OPEN 1,8,0,"NAME"` with GET#. `LOAD"*"`
  is the last program loaded or saved, or the first on another disk.
* The directory is sent line by line: any number of files (it broke after 8), patterns and types (`"$0:A*,B*=S"`), 32
  bytes a line. `OPEN 2,8,2,"$"` reads the BAM and directory raw.
* Drive prefixes in commands (`R0:B=0:A`), protected files (`<`) are not scratched, `M-W` to $77/$78 changes the device
  number, `UI+`/`UI-`, `U2` writes the whole buffer, an M-E command is at $0200 while it runs.
* The motor stops after 2 seconds; the LED blinks while an error is unread.

**On the disk**
* Blocks are placed as the reference does (nearest track to 18, 10 sectors apart; 3 in the directory), so most
  disks come out byte for byte the same.
* A sector is found by its raw header. Decoding headers on the way always missed every other sector once the codec
  became fast. An unreadable block is tried again.
* The GCR codec works with tables: a block decodes in 28 ms, not 130.

**On the bus**
* ATN and CLK are read at the same time. With two reads, the end of a command could look like the start of a byte, and
  the drive hung.
* The answer to M-R ends with a CR that carries the EOI, in the same message as the data, and a new status (OPEN, SAVE, an
  error) replaces what was left unread of it. Before, a host that read the status after probing the drive hung.

**In the source**: code after `RESETALT` ($EAA0) is in the segment `CODE2`; before, the ROM could not grow past that address.

**Not possible under the rules**: loaders and copy protection that use the inside of Commodore's DOS. Krill's loader, for one,
looks for Commodore's drive ID in the ROM, and otherwise falls back to the KERNAL.

**Not done**: more than one `#` channel, or a `#` channel next to a file being written (70); two files being written
at once (70); COPY of relative files (64). Not tried on a real 1541.
