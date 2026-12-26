;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

DOREL:
	jsr CHKVAL                 	; CHECK FOR MATCH.
	bcs STRCMP                 	; IT IS A STRING.
	lda FAC2_sign                 	; PACK ARG FOR FCOMP.
	ora #127
	and FAC2_mantissa+0
	sta FAC2_mantissa+0
	lda #<FAC2_exponent
	ldy #>FAC2_exponent
	jsr FCOMP
	tax
	jmp QCOMP
STRCMP:
	lda #0                     	; RESULT WILL BE NUMERIC.
	sta VALTYP
	dec OPMASK                 	; TURN OFF VALTYP WHICH WAS STRING.
	jsr FREFAC                 	; FREE THE FAC1_mantissa+3 STRING.
	sta DSCTMP                 	; SAVE FOR LATER.
	stx DSCTMP+1
	sty DSCTMP+2
	lda FAC2_mantissa+2                  	; GET POINTER TO OTHER STRING.
	ldy FAC2_mantissa+3
	jsr FRETMP                 	; FREES FIRST DESC POINTER.
	stx FAC2_mantissa+2
	sty FAC2_mantissa+3
	tax                        	; COPY COUNT INTO X.
	sec
	sbc DSCTMP                 	; WHICH IS GREATER. IF 0, ALL SET UP.
	beq STASGN                 	; JUST PUT sgn_FAC1_A OF DIFFERENCE AWAY.
	lda #1
	bcc STASGN                 	; sgn_FAC1_A IS POSITIVE.
	ldx DSCTMP                 	; LENGTH OF FAC IS SHORTER.
	lda #$FF                   	; GET A MINUS 1 FOR NEGATIVES.
STASGN:
	sta FAC1_sign                 	; KEEP FOR LATER.
	ldy #255                   	; SET POINTER TO FIRST STRING. (ARG.)
	inx                        	; TO LOOP PROPERLY.
NXTCMP:
	iny
	dex                        	; ANY CHARACTERS LEFT TO COMPARE?
	bne GETCMP                 	; NOT DONE YET.
	ldx FAC1_sign                 	; USE sgn_FAC1_A OF LENGTH DIFFERENCE
	; SINCE ALL CHARACTERS ARE THE SAME.
QCOMP:
	bmi DOCMP                  	; C IS ALWAYS SET THEN.
	clc
	bcc DOCMP                  	; ALWAYS BRANCH.
GETCMP:
	lda (FAC2_mantissa+2),y              	; GET NEXT CHAR TO COMPARE.
	cmp (DSCTMP+1),y           	; SAME?
	beq NXTCMP                 	; YEP. TRY FURTHER.
	ldx #$FF                   	; SET A POSITIVE DIFFERENCE.
	bcs DOCMP                  	; PUT STACK BACK TOGETHER.
	ldx #1                     	; SET A NEGATIVE DIFFERENCE.
DOCMP:
	inx                        	; -1 TO 1, 0 TO 2, 1 TO 4.
	txa
	rol
	and DOMASK
	beq GOFLOT
	lda #$FF                   	; MAP 0 TO 0. ALL OTHERS TO -1.
GOFLOT:
	jmp convert_A_to_FAC1                  	; convert_A_to_FAC1 THE ONE-BYTE RESULT INTO FAC.

;;; DIMENSION AND VARIABLE SEARCHING.

	; THE "DIM" CODE SETS [DIMFLG] AND THEN FALLS INTO THE VARIABLE SEARCH
	; ROUTINE, WHICH LOOKS AT DIMFLG AT THREE DIFFERENT POINTS.
	; 1) IF AN ENTRY IS FOUND, "DIMFLG" BEING ON INDICATES
	; A "DOUBLY" DIMENSIONED VARIABLE.
	; 2) WHEN A NEW ENTRY IS BEING BUILT "DIMFLG" BEING ON
	; INDICTAES THE INDICES SHOULD BE USED FOR THE
	; SIZE OF EACH INDEX. OTHERWISE THE DEFAULT OF TEN
	; IS USED.
	; 3) WHEN THE BUILD ENTRY CODE FINISHES, ONLY IF "DIMFLG" IS OFF
	; WILL INDEXING BE DONE.
