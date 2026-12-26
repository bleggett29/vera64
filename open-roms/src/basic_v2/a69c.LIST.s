;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

LIST:
	bcc GOLST                  	; IT IS A DIGIT.
	beq GOLST                  	; IT IS A TERMINATOR.
	cmp #MINUTK                	; DASH PRECEDING?
	bne STKRTS                 	; NO, SO SYNTAX ERROR.
GOLST:
	jsr LINGET                 	; GET LINE NUMBER INTO NUMLIN.
	jsr FNDLIN                 	; FIND LINE .GE. [NUMLIN].
	jsr CHRGOT                 	; GET LAST CHARACTER.
	beq LSTEND                 	; IF END OF LINE, # IS THE END.
	cmp #MINUTK                	; DASH?
	bne FLNRTS                 	; IF NOT, SYNTAX ERROR.
	jsr CHRGET                 	; GET NEXT CHAR.
	jsr LINGET                 	; GET END #.
	bne FLNRTS                 	; IF NOT TERMINATOR, ERROR.
LSTEND:
	pla
	pla                        	; GET RID OF "NEWSTT" RTS ADDR.
	lda LINNUM                 	; SEE IF IT WAS EXISTENT.
	ora LINNUM+1
	bne LIST4                  	; IT WAS TYPED.
	lda #255
	sta LINNUM
	sta LINNUM+1               	; MAKE IT HUGE.
LIST4:
	ldy #1
	sty DORES
	lda (LOWTR),y              	; IS LINK ZERO?
	beq GRODY                  	; YES, GO TO READY.
	jsr ISCNTC                 	; LISTEN FOR CONT-C.
	jsr CRDO                   	; PRINT CRLF TO START WITH.
	iny
	lda (LOWTR),y
	tax
	iny
	lda (LOWTR),y              	; GET LINE NUMBER.
	cmp LINNUM+1               	; SEE IF BEYOND LAST.
	bne TSTDUN                 	; GO DETERMINE RELATION.
	cpx LINNUM                 	; WAS EQUAL SO TEST LOW ORDER.
	beq TYPLIN                 	; EQUAL, SO LIST IT.
TSTDUN:
	bcs GRODY                  	; IF LINE IS GR THAN LAST, THEN DUNE.
TYPLIN:
	sty LSTPNT
	jsr LINPRT                 	; PRINT AS INT WITHOUT LEADING SPACE.
	lda #$20                   	; ALWAYS PRINT SPACE AFTER NUMBER.
PRIT4:
	ldy LSTPNT                 	; GET POINTER TO LINE BACK.
	and #127
PLOOP:
	jsr OUTDO                  	; PRINT CHAR.
	cmp #34
	bne PLOOP1
	lda DORES                  	; IF QUOTE, COMPLEMENT FLAG.
	eor #$FF
	sta DORES
PLOOP1:
	iny
	beq GRODY                  	; IF WE HAVE PRINTED 256 CHARACTERS
	; THE PROGRAM MUST BE MISFORMATED IN
	; MEMORY DUE TO A BAD LOAD OR BAD
	; HARDWARE. LET THE GUY RECOVER
	lda (LOWTR),y              	; GET NEXT CHAR. IS IT ZERO?
	bne QPLOPV                  	; YES. END OF LINE.
	tay
	lda (LOWTR),y
	tax
	iny
	lda (LOWTR),y
	stx LOWTR
	sta LOWTR+1
	bne LIST4                  	; BRANCH IF SOMETHING TO LIST.
GRODY:
	jmp TOREADY
	; IS IT A TOKEN?
QPLOPV:
	jmp (IQPLOP)
QPLOP:
	bpl PLOOP                  	; NO, HEAD FOR PRINTER.
	cmp #PI
	beq PLOOP
	bit DORES                  	; INSIDE QUOTE MARKS?
	bmi PLOOP                  	; YES, JUST TYPE THE CHARACTER.
	sec
	sbc #127                   	; GET RID OF sgn_FAC1_A BIT AND ADD 1.
	tax                        	; MAKE IT A COUNTER.
	sty LSTPNT                 	; SAVE POINTER TO LINE.
	ldy #255                   	; LOOK AT RES'D WORD LIST.
RESRCH:
	dex                        	; IS THIS THE RES'D WORD?
	beq PRIT3                  	; YES, GO TOSS IT UP..
RESCR1:
	iny
	lda RESLST,y               	; END OF ENTRY?
	bpl RESCR1                 	; NO, CONTINUE PASSING.
	bmi RESRCH
PRIT3:
	iny
	lda RESLST,y
	bmi PRIT4                  	; END OF RESERVED WORD.
	jsr OUTDO                  	; PRINT IT.
	bne PRIT3                  	; END OF ENTRY? NO, TYPE REST.

;;; THE "FOR" STATEMENT.

	; A "FOR" ENTRY ON THE STACK HAS THE FOLLOWING FORMAT:
	; LOW ADDRESS
	; TOKEN (FORTK) 1 BYTE
	; A POINTER TO THE LOOP VARIABLE 2 BYTES
	; THE STEP 4+ADDPRC BYTES
	; A BYTE REFLECTING THE sgn_FAC1_A OF THE INCREMENT 1 BYTE
	; THE UPPER VALUE 4+ADDPRC BYTES
	; THE LINE NUMBER OF THE "FOR" STATEMENT 2 BYTES
	; A TEXT POINTER INTO THE "FOR" STATEMENT 2 BYTES
	; HIGH ADDRESS
	; TOTAL 16+2*ADDPRC BYTES.
