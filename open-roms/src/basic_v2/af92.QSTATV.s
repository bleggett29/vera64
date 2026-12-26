;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

QSTATV:
	cmp #$53
	bne GOMOVF
	cpy #$54
	bne GOMOVF
	jsr JREADST
	jmp convert_A_to_FAC1
GOMOVF:
	lda FAC1_mantissa+2
	ldy FAC1_mantissa+3
	jmp mov_MEM_FAC1                  	; MOVE ACTUAL VALUE IN.
	; AND RETURN.
