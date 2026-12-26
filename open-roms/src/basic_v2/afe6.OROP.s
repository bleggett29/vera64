;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

OROP:
	ldy #255                   	; MUST ALWAYS COMPLEMENT..
	+SKIP2
ANDOP:
	ldy #0
	sty COUNT                  	; OPERATOR.
	jsr AYINT                  	; [FAC1_mantissa+2&LO]=INT VALUE AND CHECK SIZE.
	lda FAC1_mantissa+2                  	; USE DEMORGAN'S LAW ON HIGH
	eor COUNT
	sta INTEGR
	lda FAC1_mantissa+3                  	; AND LOW.
	eor COUNT
	sta INTEGR+1
	jsr mov_FAC2_FAC1
	jsr AYINT                  	; [FAC1_mantissa+2&LO]=INT OF ARG.
	lda FAC1_mantissa+3
	eor COUNT
	and INTEGR+1
	eor COUNT                  	; FINISH OUT DEMORGAN.
	tay                        	; SAVE HIGH.
	lda FAC1_mantissa+2
	eor COUNT
	and INTEGR
	eor COUNT
	jmp GIVAYF                 	; convert_A_to_FAC1 [A.Y] AND RET TO USER.
	; TIME TO PERFORM A RELATIONAL OPERATOR.
	; [DOMASK] CONTAINS THE BITS AS TO WHICH RELATIONAL
	; OPERATOR IT WAS. CARRY BIT ON=STRING COMPARE.
