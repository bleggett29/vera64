;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

STXTPT:
	clc
	lda TXTTAB
	adc #255
	sta TXTPTR
	lda TXTTAB+1
	adc #255
	sta TXTPTR+1               	; SETUP TEXT POINTER.
	rts

;;; THE "LIST" COMMAND.
