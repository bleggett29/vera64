;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

RND:
	jsr sgn_FAC1_A
	bmi RND1                           ; negative - start a new sequence
	bne QSETNR

	lda CIA1_TIMALO                    ; zero - take the running timers
	sta FAC1_mantissa+0
	lda CIA1_TIMBLO
	sta FAC1_mantissa+1
	lda CIA1_TIMAHI
	sta FAC1_mantissa+2
	lda CIA1_TIMBHI
	sta FAC1_mantissa+3
	jmp STRNEX
