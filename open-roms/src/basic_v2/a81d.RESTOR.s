;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

RESTOR:
	sec
	lda TXTTAB
	sbc #1
	ldy TXTTAB+1
	bcs RESFIN
	dey
RESFIN:
	sta DATPTR                 	; READ FINISHES COME TO "RESFIN".
	sty DATPTR+1
ISCRTS:
	rts
	; WAS IT A CONTROL-C??
