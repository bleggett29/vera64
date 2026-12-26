;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

RETURN:
	bne GORTS                  	; NO TERMINATOR=BLOW HIM UP.
	lda #255
	sta FORPNT+1               	; MAKE SURE THE VARIABLE'S PNTR
	; NEVER GETS MATCHED.
	jsr FNDFOR                 	; GO PAST ALL THE "FOR" ENTRIES.
	txs
	cmp #GOSUTK                	; RETURN WITHOUT GOSUB?
	beq RETU1
	ldx #B_ERR_RETURN_WITHOUT_GOSUB
	+SKIP2
USERR:
	ldx #B_ERR_UNDEFD_STATEMENT                 	; NO MATCH SO "US" ERROR.
	jmp ERROR                  	; YES.
SNERR2:
	jmp SNERR
RETU1:
	pla                        	; REMOVE GOSUTK.
	pla                        	; GET LINE NUMBER "GOSUB" WAS FROM.
	sta CURLIN
	pla
	sta CURLIN+1
	pla                        	; GET TEXT PNTR FROM "GOSUB".
	sta TXTPTR
	pla
	sta TXTPTR+1
