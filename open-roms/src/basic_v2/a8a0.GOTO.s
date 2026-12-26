;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

GOTO:
	jsr LINGET                 	; PICK UP THE LINE NUMBER IN "LINNUM".
	jsr REMN                   	; SKIP TO END OF LINE.
	lda CURLIN+1
	cmp LINNUM+1
	bcs LUK4IT
	tya
	sec
	adc TXTPTR
	ldx TXTPTR+1
	bcc LUKALL
	inx
	bcs LUKALL                 	; ALWAYS GOES.
LUK4IT:
	lda TXTTAB
	ldx TXTTAB+1
LUKALL:
	jsr FNDLNC                 	; [X,A] ARE ALL SET UP.
QFOUND:
	bcc USERR                  	; GOTO LINE IS NONEXISTANT.
	lda LOWTR
	sbc #1
	sta TXTPTR
	lda LOWTR+1
	sbc #0
	sta TXTPTR+1
GORTS:
	rts                        	; PROCESS THE STATEMENT.
	; "RETURN" RESTORES THE LINE NUMBER AND TEXT PNTR FROM THE STACK
	; AND ELIMINATES ALL THE "FOR" ENTRIES IN FRONT OF THE "GOSUB" ENTRY.
