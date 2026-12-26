;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

PTRGET:
	ldx #0                     	; MAKE [ACCX]=0.
	jsr CHRGOT                 	; RETRIEVE LAST CHARACTER.
PTRGT1:
	stx DIMFLG                 	; STORE FLAG AWAY.
PTRGT2:
	sta VARNAM
	jsr CHRGOT                 	; GET CURRENT CHARACTER
	; MAYBE WITH FUNCTION BIT OFF.
	jsr ISLETC                 	; CHECK FOR LETTER.
	bcs PTRGT3                 	; MUST HAVE A LETTER.
INTERR:
	jmp SNERR
PTRGT3:
	ldx #0                     	; ASSUME NO SECOND CHARACTER.
	stx VALTYP                 	; DEFAULT IS NUMERIC.
	stx INTFLG                 	; ASSUME FLOATING.
	jsr CHRGET                 	; GET FOLLOWING CHARACTER.
	bcc ISSEC                  	; CARRY RESET BY CHRGET IF NUMERIC.
	jsr ISLETC                 	; SET CARRY IF NOT ALPHABETIC.
	bcc NOSEC                  	; ALLOW ALPHABETICS.
ISSEC:
	tax                        	; IT IS A NUMBER -- SAVE IN ACCX.
EATEM:
	jsr CHRGET                 	; LOOK AT NEXT CHARACTER.
	bcc EATEM                  	; SKIP NUMERICS.
	jsr ISLETC
	bcs EATEM                  	; SKIP ALPHABETICS.
NOSEC:
	cmp #$24                   	; IS IT A STRING?
	bne NOTSTR                 	; IF NOT, [VALTYP]=0.
	lda #$FF                   	; SET [VALTYP]=255 (STRING !).
	sta VALTYP
	bne TURNON                 	; ALWAYS GOES.
NOTSTR:
	cmp #$25                   	; INTEGER VARIABLE?
	bne STRNAM                 	; NO.
	lda SUBFLG
	bne INTERR
	lda #128
	sta INTFLG                 	; SET FLAG.
	ora VARNAM                 	; TURN ON BOTH HIGH BITS.
	sta VARNAM
TURNON:
	txa
	ora #128                   	; TURN ON MSB OF SECOND CHARACTER.
	tax
	jsr CHRGET                 	; GET CHARACTER AFTER $.
STRNAM:
	stx VARNAM+1               	; STORE AWAY SECOND CHARACTER.
	sec
	ora SUBFLG                 	; ADD FLAG WHETHER TO ALLOW ARRAYS.
	sbc #40                    	; (CHECK FOR "(") WON'T MATCH IF SUBFLG SET.
	+jeq ISARY                 	; IT IS!
	ldy #0
	sty SUBFLG                 	; ALLOW SUBSCRIPTS AGAIN.
	lda VARTAB                 	; PLACE TO START SEARCH.
	ldx VARTAB+1
STXFND:
	stx LOWTR+1
LOPFND:
	sta LOWTR
	cpx ARYTAB+1               	; AT END OF TABLE YET?
	bne LOPFN
	cmp ARYTAB
	beq NOTFNS                 	; YES. WE COULDN'T FIND IT.
LOPFN:
	lda VARNAM
	cmp (LOWTR),y              	; COMPARE HIGH ORDERS.
	bne NOTIT                  	; NO COMPARISON.
	lda VARNAM+1
	iny
	cmp (LOWTR),y              	; AND THE LOW PART?
	beq FINPTR                 	; THAT'S IT ! THAT'S IT !
	dey
NOTIT:
	clc
	lda LOWTR
	adc #6+ADDPRC              	; MAKES NO DIF AMONG TYPES.
	bcc LOPFND
	inx
	bne STXFND                 	; ALWAYS BRANCHES.
	; TEST FOR A LETTER.	/ CARRY OFF= NOT A LETTER.
	; CARRY ON= A LETTER.
