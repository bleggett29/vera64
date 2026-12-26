;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

FMAPTR:
	lda COUNT
	asl
	adc #5                     	; POINT TO ENTRIES. C CLR'D BY ASL.
	adc LOWTR
	ldy LOWTR+1
	bcc JSRGM
	iny
JSRGM:
	sta ARYPNT
	sty ARYPNT+1
	rts
