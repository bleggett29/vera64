;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

FNWAIT:
	jsr GETNUM
	stx ANDMSK
	ldx #0
	jsr CHRGOT
	beq ZSTORDO
	jsr COMBYT                 	; GET MASK2.
STORDO:
	stx EORMSK
	ldy #0
WAITER:
	lda (POKER),y
	eor EORMSK
	and ANDMSK
	beq WAITER
ZERRTS:
	rts                        	; GOT A NONZERO.
