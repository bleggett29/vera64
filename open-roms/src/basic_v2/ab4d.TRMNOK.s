;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

TRMNOK:
	lda INPFLG
	beq TRMNO1                 	; IF INPUT TRY AGAIN.
	bmi GETDTL
	ldy #255                   	; MAKE IT LOOK DIRECT.
	bne STCURL                 	; ALWAYS GOES.
GETDTL:
	lda DATLIN                 	; GET DATA LINE NUMBER.
	ldy DATLIN+1
STCURL:
	sta CURLIN                 	; MAKE IT CURRENT LINE.
	sty CURLIN+1
SNERR4:
	jmp SNERR
TRMNO1:
	lda CHANNL                 	; IF NOT TERMINAL, GIVE BAD DATA.
	beq DOAGIN
	ldx #B_ERR_FILE_DATA
	jmp ERROR
DOAGIN:
	lda #<TRYAGN
	ldy #>TRYAGN
	jsr STROUT                 	; PRINT "?REDO FROM START".
	lda OLDTXT                 	; POINT AT START
	ldy OLDTXT+1
	sta TXTPTR                 	; OF THIS CURRENT LINE.
	sty TXTPTR+1
	rts                        	; GO TO "NEWSTT".
