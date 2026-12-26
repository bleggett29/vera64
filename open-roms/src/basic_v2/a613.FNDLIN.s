;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

FNDLIN:
	lda TXTTAB                 	; LOAD [X,A] WITH [TXTTAB]
	ldx TXTTAB+1
FNDLNC:
	ldy #1
	sta LOWTR                  	; STORE [X,A] INTO LOWTR
	stx LOWTR+1
	lda (LOWTR),y              	; SEE IF LINK IS 0
	beq FLINRT
	iny
	iny
	lda LINNUM+1               	; COMP HIGH ORDERS OF LINE NUMBERS.
	cmp (LOWTR),y
	bcc FLNRTS                 	; NO SUCH LINE NUMBER.
	beq FNDLO1
	dey
	bne AFFRTS                 	; ALWAYS BRANCH.
FNDLO1:
	lda LINNUM
	dey
	cmp (LOWTR),y              	; COMPARE LOW ORDERS.
	bcc FLNRTS                 	; NO SUCH NUMBER.
	beq FLNRTS                 	; GO TIT.
AFFRTS:
	dey
	lda (LOWTR),y              	; FETCH LINK.
	tax
	dey
	lda (LOWTR),y
	bcs FNDLNC                 	; ALWAYS BRANCHES.
FLINRT:
	clc                        	; C MAY BE HIGH.
FLNRTS:
	rts                        	; RETURN TO CALLER.
	; THE "NEW" COMMAND CLEARS THE PROGRAM TEXT AS WELL
	; AS VARIABLE SPACE.
