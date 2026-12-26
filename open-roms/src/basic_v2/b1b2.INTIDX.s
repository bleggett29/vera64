;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

INTIDX:
	jsr CHRGET
	jsr FRMEVL                 	; GET A NUMBER
POSINT:
	jsr CHKNUM
	lda FAC1_sign
	bmi NONONO                 	; IF NEGATIVE, BLOW HIM OUT.
AYINT:
	lda FAC1_exponent
	cmp #144                   	; FAC .GT. 32767?
	bcc QINTGO
	lda #<CONST_NEG_32768               	; GET ADDR OF -32768.
	ldy #>CONST_NEG_32768
	jsr FCOMP                  	; SEE IF FAC=[[Y,A]].
NONONO:
	bne FCERR                  	; NO, FAC IS TOO BIG.
QINTGO:
	jmp QINT                   	; GO TO QINT AND SHOVE IT.
	; FORMAT OF ARRAYS IN CORE.
	; DESCRIPTOR:
	; LOWBYTE = FIRST CHARACTER.
	; HIGHBYTE = SECOND CHARACTER (200 BIT IS STRING FLAG).
	; LENGTH OF ARRAY IN CORE IN BYTES (INCLUDES EVERYTHING).
	; NUMBER OF DIMENSIONS.
	; FOR EACH DIMENSION STARTING WITH THE FIRST A LIST
	; (2 BYTES EACH) OF THE MAX INDICE+1
	; THE VALUES
