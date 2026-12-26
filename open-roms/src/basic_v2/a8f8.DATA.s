;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

DATA:
	jsr DATAN                  	; SKIP TO END OF STATEMENT,
	; SINCE WHEN "GOSUB" STUCK THE TEXT  PNTR
	; ONTO THE STACK, THE LINE NUMBER ARG
	; HADN'T BEEN READ YET.
ADDON:
	tya
	clc
	adc TXTPTR
	sta TXTPTR
	bcc REMRTS
	inc TXTPTR+1
REMRTS:
	rts                        	; "NEWSTT" RTS ADDR IS STILL THERE.
DATAN:
	ldx #$3A                   	; "DATA" TERMINATES ON ":" AND NULL.
	+SKIP2
REMN:
	ldx #0                     	; THE ONLY TERMINATOR IS NULL.
	stx CHARAC                 	; PRESERVE IT.
	ldy #0                     	; THIS MAKES CHARAC=0 AFTER SWAP.
	sty ENDCHR
EXCHQT:
	lda ENDCHR
	ldx CHARAC
	sta CHARAC
	stx ENDCHR
REMER:
	lda (TXTPTR),y
	beq REMRTS                 	; NULL ALWAYS TERMINATES.
	cmp ENDCHR                 	; IS IT THE OTHER TERMINATOR?
	beq REMRTS                 	; YES, IT'S FINISHED.
	iny                        	; PROGRESS TO NEXT CHARACTER.
	cmp #34                    	; IS IT A QUOTE?
	bne REMER                  	; NO, JUST CONTINUE.
	beq EXCHQT                 	; YES, TIME TO TRADE.

;;; "IF ... THEN" CODE.
