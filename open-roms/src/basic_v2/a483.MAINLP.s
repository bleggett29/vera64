;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

; Get a line; execute it, or store it if it starts with a line number

MAINLP:
	jsr INLIN
	stx TXTPTR+0
	sty TXTPTR+1
	jsr CHRGET
	tax
	beq MAIN                           ; empty line
	ldx #255
	stx CURLIN+1                       ; mark direct mode
	bcc MAIN1
	jsr CRUNCH
	jmp GONEV
MAIN1:
	jsr LINGET                 	; READ LINE NUMBER INTO "LINNUM".
	jsr CRUNCH
	sty COUNT                  	; RETAIN CHARACTER COUNT.
	jsr FNDLIN
	bcc NODEL                  	; NO MATCH, SO DON'T DELETE.
	ldy #1
	lda (LOWTR),y
	sta INDEX1+1
	lda VARTAB
	sta INDEX1
	lda LOWTR+1                	; SET TRANSFER TO.
	sta INDEX2+1
	lda LOWTR
	dey
	sbc (LOWTR),y              	; COMPUTE NEGATIVE LENGTH.
	clc
	adc VARTAB                 	; COMPUTE NEW VARTAB.
	sta VARTAB
	sta INDEX2                 	; SET LOW OF TRANS TO.
	lda VARTAB+1
	adc #255
	sta VARTAB+1               	; COMPUTE HIGH OF VARTAB.
	sbc LOWTR+1                	; COMPUTE NUMBER OF BLOCKS TO MOVE.
	tax
	sec
	lda LOWTR
	sbc VARTAB                 	; COMPUTE OFFSET.
	tay
	bcs QDECT1                 	; IF VARTAB.LE.LOWTR,
	inx                        	; DECR DUE TO CARRY, AND
	dec INDEX2+1               	; DECREMENT STORE SO CARRY WORKS.
QDECT1:
	clc
	adc INDEX1
	bcc MLOOP
	dec INDEX1+1
	clc                        	; FOR LATER ADCQ
MLOOP:
	lda (INDEX1),y
	sta (INDEX2),y
	iny
	bne MLOOP                  	; BLOCK DONE?
	inc INDEX1+1
	inc INDEX2+1
	dex
	bne MLOOP                  	; DO ANOTHER BLOCK. ALWAYS.
NODEL:
	jsr RUNC                   	; RESET ALL VARIABLE INFO SO GARBAGE
	; COLLECTION CAUSED BY REASON WILL WORK
	jsr LNKPRG                 	; FIX UP THE LINKS
	lda BUF                    	; SEE IF ANYTHNG THERE
	beq MAIN
	clc
	lda VARTAB
	sta HIGHTR                 	; SETUP HIGHTR.
	adc COUNT                  	; ADD LENGTH OF LINE TO INSERT.
	sta HIGHDS                 	; THIS GIVES DEST ADDR.
	ldy VARTAB+1
	sty HIGHTR+1               	; SAME FOR HIGH ORDERS.
	bcc NODELC
	iny
NODELC:
	sty HIGHDS+1
	jsr BLTU
	lda LINNUM                 	; POSITION THE BINARY LINE NUMBER
	ldy LINNUM+1
	sta BUF-2                  	; IN FRONT OF BUF
	sty BUF-2+1
	lda STREND
	ldy STREND+1
	sta VARTAB
	sty VARTAB+1
	ldy COUNT
	dey
STOLOP:
	lda BUF-4,y
	sta (LOWTR),y
	dey
	bpl STOLOP
FINI:
	jsr RUNC                   	; DO CLEAR & SET UP STACK.
	; AND SET [TXTPTR] TO [TXTTAB]-1.
	jsr LNKPRG                 	; FIX UP PROGRAM LINKS
	jmp MAIN
