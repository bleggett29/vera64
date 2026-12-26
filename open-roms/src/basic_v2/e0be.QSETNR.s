;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Second part of RND: a positive argument takes the next number of the sequence

QSETNR:
	lda #<RNDX                 	; GET LAST ONE INTO FAC.
	ldy #>RNDX
	jsr mov_MEM_FAC1
	lda #<RMULZC               	; MULTIPLY BY RANDOM CONSTANT.
	ldy #>RMULZC
	jsr mul_MEM_FAC1
	lda #<RADDZC
	ldy #>RADDZC
	jsr add_MEM_FAC1           	; ADD RANDOM CONSTANT.
RND1:
	ldx FAC1_mantissa+3
	lda FAC1_mantissa+0
	sta FAC1_mantissa+3
	stx FAC1_mantissa+0        	; REVERSE HO AND LO.
	ldx FAC1_mantissa+1
	lda FAC1_mantissa+2
	sta FAC1_mantissa+1
	stx FAC1_mantissa+2
STRNEX:
	lda #0                     	; MAKE NUMBER POSITIVE.
	sta FAC1_sign
	lda FAC1_exponent          	; PUT EXP WHERE IT WILL
	sta FACOV                  	; BE SHIFTED IN BY NORMAL.
	lda #$80
	sta FAC1_exponent          	; MAKE RESULT BETWEEN 0 AND 1.
	jsr normal_FAC1            	; NORMALIZE.
	ldx #<RNDX
	ldy #>RNDX
	jmp mov_r_FAC1_MEM         	; PUT NEW ONE INTO MEMORY.
