;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

DEF:
	jsr GETFNM                 	; GET A PNTR TO THE FUNCTION.
	jsr ERRDIR
	jsr CHKOPN                 	; MUST HAVE "(".
	lda #128
	sta SUBFLG                 	; PROHIBIT SUBSCRIPTED VARIABLES.
	jsr PTRGET                 	; GET PNTR TO ARGUMENT.
	jsr CHKNUM                 	; IS IT A NUMBER?
	jsr CHKCLS                 	; MUST HAVE ")"
	lda #EQULTK                	; MUST HAVE "=".
	jsr SYNCHR
	pha                        	; PUT CRAZY BYTE ON.
	lda VARPNT+1
	pha
	lda VARPNT
	pha
	lda TXTPTR+1
	pha
	lda TXTPTR
	pha
	jsr DATA
	jmp DEFFIN
	; SUBROUTINE TO GET A PNTR TO A FUNCTION NAME.
