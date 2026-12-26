;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

FNDOER:
	jsr GETFNM                 	; GET THE FUNCTION'S NAME.
	lda DEFPNT+1
	pha
	lda DEFPNT
	pha
	jsr PARCHK                 	; EVALUATE PARAMETER.
	jsr CHKNUM
	pla
	sta DEFPNT
	pla
	sta DEFPNT+1
	ldy #2
	lda (DEFPNT),y             	; GET POINTER TO VARIABLE.
	sta VARPNT                 	; SAVE VARIABLE POINTER.
	tax
	iny
	lda (DEFPNT),y
	beq ERRGUF
	sta VARPNT+1
	iny                        	; SINCE DEF USES ONLY 4.
DEFSTF:
	lda (VARPNT),y
	pha                        	; PUSH IT ALL ON STACK.
	dey                        	; SINCE WE ARE RECURSING MAYBE.
	bpl DEFSTF
	ldy VARPNT+1
	jsr mov_r_FAC1_MEM                  	; PUT CURRENT FAC INTO OUR ARG VARIABLE.
	lda TXTPTR+1               	; SAVE TEXT POINTER.
	pha
	lda TXTPTR
	pha
	lda (DEFPNT),y             	; PNTR TO FUNCTION.
	sta TXTPTR
	iny
	lda (DEFPNT),y
	sta TXTPTR+1
	lda VARPNT+1               	; SAVE VARIABLE POINTER.
	pha
	lda VARPNT
	pha
	jsr FRMNUM                 	; EVALUATE FORMULA AND CHECK NUMERIC.
	pla
	sta DEFPNT
	pla
	sta DEFPNT+1
	jsr CHRGOT
	+jne SNERR                 	; IT DIDN'T TERMINATE. HUH?
	pla                        	; RESTORE TEXT PNTR.
	sta TXTPTR
	pla
	sta TXTPTR+1
DEFFIN:
	ldy #0
	pla                        	; GET OLD ARG VALUE OFF STACK
	sta (DEFPNT),y             	; AND PUT IT BACK IN VARIABLE.
	pla
	iny
	sta (DEFPNT),y
	pla
	iny
	sta (DEFPNT),y
	pla
	iny
	sta (DEFPNT),y
	pla
	iny
	sta (DEFPNT),y
DEFRTS:
	rts

;;; STRING FUNCTIONS.

	; THE STR$ FUNCTION TAKES A NUMBER AND GIVES A STRING
	; WITH THE CHARACTERS THE OUTPUT OF THE NUMBER
	; WOULD HAVE GIVEN.
