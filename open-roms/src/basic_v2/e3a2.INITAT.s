;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; CHRGET, copied to the zero page, with the first random number behind it

INITAT:
	inc TXTPTR+0
	bne CHZGOT
	inc TXTPTR+1
CHZGOT:
	lda $EA60                  	; THE ADDRESS IS TXTPTR.
	cmp #':'
	bcs CHZRTS
	cmp #' '
	beq INITAT
	sec
	sbc #'0'
	sec
	sbc #256-'0'
CHZRTS:
	rts
	!byte 128, 79, 199, 82, 88
