;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; KERNAL calls with error checking. All of them must keep their addresses.

IOERR:
	cmp #K_ERR_TOP_MEM_RS232
	bne @1
	stx MEMSIZ+0                       ; RS-232 buffers were taken from (or given back to) BASIC
	sty MEMSIZ+1
	jmp CLEARC
@1:
	tax
	bne @2
	ldx #B_ERR_BREAK
@2:
	jmp ERROR
