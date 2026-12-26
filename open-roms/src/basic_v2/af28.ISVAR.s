;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

ISVAR:
	jsr PTRGET                 	; GET A PNTR TO VARIABLE.
ISVRET:
	sta FAC1_mantissa+2
	sty FAC1_mantissa+3
	lda VARNAM                 	; CHECK TIME,TIME$,STATUS.
	ldy VARNAM+1
	ldx VALTYP
	beq GOOO                   	; THE STRING IS SET UP.
	ldx #0
	stx FACOV
	jsr CHKROM
	bne STRRTS                 	; YES.
	cmp #$54                   	; TI$?
	bne STRRTS
	cpy #$49+128
	bne STRRTS
	jsr GETTIM                 	; YES. PUT TIME IN FAC1_mantissa+1-LO.
	sty TENEXP                 	; Y=0.
	dey
	sty FBUFPT
	ldy #6                     	; SIX	DIGITS TO PRINT.
	sty DECCNT
	ldy #FDCEND-FOUTBL
	jsr FOUTIM                 	; CONVERT TO ASCII.
	jmp TIMSTR
STRRTS:
	rts
GOOO:
	ldx INTFLG
	bpl GOOOOO
	ldy #0
	lda (FAC1_mantissa+2),y              	; FETCH HIGH.
	tax
	iny
	lda (FAC1_mantissa+2),y
	tay                        	; PUT LOW IN Y.
	txa                        	; GET HIGH IN A.
	jmp GIVAYF                 	; convert_A_to_FAC1 AND RETURN.
GOOOOO:
	jsr CHKROM
	bne GOMOVF                 	; YES.
	cmp #$54
	bne QSTATV
	cpy #$49
	bne GOMOVF
	jsr GETTIM
	tya                        	; FOR FLOATB.
	ldx #160                   	; SET EXPONNENT.
	jmp FLOATB
