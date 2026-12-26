;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

FINPTR:
	lda LOWTR
	clc
	adc #2
	ldy LOWTR+1
	bcc FINNOW
	iny
FINNOW:
	sta VARPNT                 	; THIS IS IT.
	sty VARPNT+1
	rts

;;; MULTIPLE DIMENSION CODE.
