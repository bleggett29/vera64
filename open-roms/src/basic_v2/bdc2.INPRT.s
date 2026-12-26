;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

INPRT:
	lda #<INTXT
	ldy #>INTXT
	jsr STROUT                 	; PRINT " IN "
	lda CURLIN+1
	ldx CURLIN
LINPRT:
	sta FAC1_mantissa+0
	stx FAC1_mantissa+1
	ldx #$90                   	; EXPONENT OF 16.
	sec                        	; NUMBER IS POSITIVE.
	jsr FLOATC
	jsr FOUTC
	jmp STROUT
