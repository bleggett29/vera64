;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

GARBA2:
	; START FROM TOP DOWN.
	ldx MEMSIZ
	lda MEMSIZ+1
FNDVAR:
	stx FRETOP                 	; LIKE SO.
	sta FRETOP+1
	ldy #0
	sty GRBPNT+1
	sty GRBPNT                 	; BOTH BYTES SET TO ZERO (FIX BUG)
	lda STREND
	ldx STREND+1
	sta GRBTOP
	stx GRBTOP+1
	lda #<TEMPST
	ldx #>TEMPST
	sta INDEX1
	stx INDEX1+1
TVAR:
	cmp TEMPPT                 	; DONE WITH TEMPS?
	beq SVARS                  	; YEP.
	jsr DVAR
	beq TVAR                   	; LOOP.
SVARS:
	lda #6+ADDPRC
	sta FOUR6
	lda VARTAB                 	; GET START OF SIMPLE VARIABLES.
	ldx VARTAB+1
	sta INDEX1
	stx INDEX1+1
SVAR:
	cpx ARYTAB+1               	; DONE WITH SIMPLE VARIABLES?
	bne SVARGO                 	; NO.
	cmp ARYTAB
	beq ARYVAR                 	; YEP.
SVARGO:
	jsr DVARS                  	; DO IT , AGAIN.
	beq SVAR                   	; LOOP.
ARYVAR:
	sta ARYPNT                 	; SAVE FOR ADDITION.
	stx ARYPNT+1
	lda #STRSIZ
	sta FOUR6
ARYVA2:
	lda ARYPNT                 	; GET THE POINTER TO VARIABLE.
	ldx ARYPNT+1
ARYVA3:
	cpx STREND+1               	; DONE WITH ARRAYS?
	bne ARYVGO                 	; NO.
	cmp STREND
	+jeq GRBPAS                	; YES, GO FINISH UP.
ARYVGO:
	sta INDEX1
	stx INDEX1+1
	ldy #1-ADDPRC
	lda (INDEX1),y
	tax
	iny
	lda (INDEX1),y
	php
	iny
	lda (INDEX1),y
	adc ARYPNT
	sta ARYPNT                 	; FORM POINTER TO NEXT ARRAY VAR.
	iny
	lda (INDEX1),y
	adc ARYPNT+1
	sta ARYPNT+1
	plp
	bpl ARYVA2
	txa
	bmi ARYVA2
	iny
	lda (INDEX1),y
	ldy #0                     	; RESET INDEX Y.
	asl
	adc #5                     	; CARRY IS OFF AND OFF AFTER ADD.
	adc INDEX1
	sta INDEX1
	bcc ARYGET
	inc INDEX1+1
ARYGET:
	ldx INDEX1+1
ARYSTR:
	cpx ARYPNT+1               	; END OF THE ARRAY?
	bne GOGO
	cmp ARYPNT
	beq ARYVA3                 	; YES.
GOGO:
	jsr DVAR
	beq ARYSTR                 	; CYCLE.
DVARS:
	lda (INDEX1),y
	bmi DVARTS
	iny
	lda (INDEX1),y
	bpl DVARTS
	iny
DVAR:
	lda (INDEX1),y             	; IS LENGTH=0?
	beq DVARTS                 	; YES, RETURN.
	iny
	lda (INDEX1),y             	; GET LOW(ADR).
	tax
	iny
	lda (INDEX1),y
	cmp FRETOP+1               	; COMPARE HIGHS.
	bcc DVAR2                  	; IF THIS STRING'S PNTR .GE. [FRETOP]
	bne DVARTS                 	; NO NEED TO MESS WITH IT FURTHER.
	cpx FRETOP                 	; COMPARE LOWS.
	bcs DVARTS
DVAR2:
	cmp GRBTOP+1
	bcc DVARTS                 	; IF THIS STRING IS BELOW PREVIOUS,
	; FORGET IT.
	bne DVAR3
	cpx GRBTOP                 	; COMPARE LOW ORDERS.
	bcc DVARTS                 	; [X,A] .LE. [GRBTOP].
DVAR3:
	stx GRBTOP
	sta GRBTOP+1
	lda INDEX1
	ldx INDEX1+1
	sta GRBPNT
	stx GRBPNT+1
	lda FOUR6
	sta SIZE
DVARTS:
	lda FOUR6
	clc
	adc INDEX1
	sta INDEX1
	bcc GRBRTS
	inc INDEX1+1
GRBRTS:
	ldx INDEX1+1
	ldy #0
	rts                        	; DONE.
	; HERE WHEN MADE ONE COMPLETE PASS THROUGH STRING VARIABLES.
GRBPAS:
	lda GRBPNT+1               	; VARIABLE POINTER.
	ora GRBPNT
	beq GRBRTS                 	; ALL DONE.
	lda SIZE
	and #4                     	; LEAVES C OFF.
	lsr
	tay
	sta SIZE
	lda (GRBPNT),y
	; NOTE: GRBTOP=LOWTR SO NO NEED TO SET LOWTR.
	adc LOWTR
	sta HIGHTR
	lda LOWTR+1
	adc #0
	sta HIGHTR+1
	lda FRETOP
	ldx FRETOP+1
	sta HIGHDS                 	; WHERE IT ALL GOES.
	stx HIGHDS+1
	jsr BLTUC
	ldy SIZE
	iny
	lda HIGHDS                 	; GET POSITION OF START OF RESULT.
	sta (GRBPNT),y
	tax
	inc HIGHDS+1
	lda HIGHDS+1
	iny
	sta (GRBPNT),y             	; CHANGE ADDR OF STRING IN VAR.
	jmp FNDVAR                 	; GO TO FNDVAR WITH SOMETHING FOR
	; [FRETOP].
	; THE FOLLOWING ROUTINE CONCATENATES TWO STRINGS.
	; THE FAC CONTAINS THE FIRST ONE AT THIS POINT.
	; [TXTPTR] POINTS TO THE + sgn_FAC1_A.
