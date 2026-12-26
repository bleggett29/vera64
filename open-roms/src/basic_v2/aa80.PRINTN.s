;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

PRINTN:
	jsr CMD                    	; DOCMD
	jmp IODONE                 	; RELEASE CHANNEL.
CMD:
	jsr GETBYT
	beq SAVEIT
	lda #44                    	; COMMA?
	jsr SYNCHR
SAVEIT:
	php
	stx CHANNL
	jsr SETOUT                 	; CHANNL TO OUTPUT ON.
	plp                        	; GET STATUS BACK.
	jmp PRINT
STRDON:
	jsr STRPRT
NEWCHR:
	jsr CHRGOT                 	; REGET LAST CHARACTER.
PRINT:
	beq CRDO                   	; TERMINATOR SO TYPE CRLF.
PRINTC:
	beq PRTRTS                 	; HERE AFTER SEEING TAB(X) OR , OR ;
	; IN WHICH CASE A TERMINATOR DOES NOT
	; MEAN TYPE A CRLF BUT JUST RTS.
	cmp #TABTK                 	; TAB FUNCTION?
	beq TABER                  	; YES.
	cmp #SPCTK                 	; SPACE FUNCTION?
	clc
	beq TABER
	cmp #44                    	; A COMMA?
	beq COMPRT                 	; YES.
	cmp #59                    	; A SEMICOLON?
	beq NOTABR                 	; YES.
	jsr FRMEVL                 	; EVALUATE THE FORMULA.
	bit VALTYP                 	; A STRING?
	bmi STRDON                 	; YES.
	jsr FOUT
	jsr STRLIT                 	; BUILD DESCRIPTOR.
	; YES, TYPE CRLF FIRST.
LINCHK:
	jsr STRPRT                 	; PRINT THE NUMBER.
	jsr OUTSPC                 	; PRINT A SPACE
	bne NEWCHR                 	; ALWAYS GOES.
FININL:
	lda #0
	sta BUF,x
	ldx #<BUF-1
	ldy #>BUF-1
	; SETUP POINTER.
	lda CHANNL                 	; NO CRDO IF NOT TERMINAL.
	bne PRTRTS
CRDO:
GOCR:
	lda #13                    	; X AND Y MUST BE PRESERVED.
	jsr OUTDO
	bit CHANNL
	bpl CRFIN                  	; ONLY FILES FROM 128 GET A LINE FEED.
	lda #10
	jsr OUTDO
CRFIN:
	eor #255
PRTRTS:
	rts
COMPRT:
	sec
	jsr JPLOT
	tya                        	; CURSOR COLUMN.
	; AND QUIT IF BEYOND LAST FIELD.
MORCOM:
	sec
MORCO1:
	sbc #CLMWID                	; GET [A] MODULUS CLMWID.
	bcs MORCO1
	eor #255                   	; FILL PRINT POS OUT TO EVEN CLMWID SO
	adc #1
	bne ASPAC                  	; PRINT [A] SPACES.
TABER:
	php
	sec
	jsr JPLOT
	sty TRMPOS                        	; REMEMBER IF SPC OR TAB FUNCTION.
	jsr GTBYTC                 	; GET VALUE INTO ACCX.
	cmp #41
	bne SNERR4
	plp
	bcc XSPAC                  	; PRINT [X] SPACES.
	txa
	sbc TRMPOS
	bcc NOTABR                 	; NEGATIVE, DON'T PRINT ANY.
ASPAC:
	tax
XSPAC:
	inx
XSPAC2:
	dex                        	; DECREMENT THE COUNT.
	bne XSPAC1
NOTABR:
	jsr CHRGET                 	; REGET LAST CHARACTER.
	jmp PRINTC                 	; DON'T CALL CRDO.
XSPAC1:
	jsr OUTSPC
	bne XSPAC2
	; PRINT THE STRING POINTED TO BY [Y,A] WHICH ENDS WITH A ZERO.
	; IF THE STRING IS BELOW DSCTMP IT WILL BE COPIED INTO STRING SPACE.
