;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

; Error handler. The error number (1-30) is in .X, a value of $80 or more is a normal return
; to the READY prompt. Everything goes through the vector at $0300.

OMERR:
	ldx #B_ERR_OUT_OF_MEMORY
ERROR:
error:
	jmp (IERROR)

ERRPRT:                                ; print the message
	txa
	asl
	pha
	lda #0
	sta CHANNL
	jsr JCLRCHN                        ; back to keyboard and screen
	jsr CRDO
	jsr OUTQST
	pla
	tay
	lda ERRPTR - 1, y
	sta INDEX+1
	lda ERRPTR - 2, y
	sta INDEX+0
	jsr ERRTXT
	jsr STKINI
	lda #<ERR
	ldy #>ERR
	jmp ERRFIN
