;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

FNDFOR:
	tsx                        	; LOAD XREG WITH STK PNTR.
	inx
	inx
	inx
	inx
	; IGNORE ADR(NEWSTT) AND RTS ADDR.
FFLOOP:
	lda 257,x                  	; GET STACK ENTRY.
	cmp #FORTK                 	; IS IT A "FOR" TOKEN?
	bne FFRTS                  	; NO, NO "FOR" LOOPS WITH THIS PNTR.
	lda FORPNT+1               	; GET HIGH.
	bne CMPFOR
	lda 258,x                  	; PNTR IS ZERO, SO ASSUME THIS ONE.
	sta FORPNT
	lda 259,x
	sta FORPNT+1
CMPFOR:
	cmp 259,x
	bne ADDFRS                 	; NOT THIS ONE.
	lda FORPNT                 	; GET DOWN.
	cmp 258,x
	beq FFRTS                  	; WE GOT IT! WE GOT IT!
ADDFRS:
	txa
	clc                        	; ADD 16 TO X.
	adc #FORSIZ
	tax                        	; RESULT BACK INTO X.
	bne FFLOOP
FFRTS:
	rts                        	; RETURN TO CALLER.
	; THIS IS THE BLOCK TRANSFER ROUTINE.
	; IT MAKES SPACE BY SHOVING EVERYTHING FORWARD.
	; ON ENTRY:
	; [Y,A]=[HIGHDS]    (FOR REASON).
	; [HIGHDS]= DESTINATION OF [HIGH ADDRESS].
	; [LOWTR]= LOWEST ADDR TO BE TRANSFERRED.
	; [HIGHTR]= HIGHEST ADDR TO BE TRANSFERRED.
	; A CHECK IS MADE TO ASCERTAIN THAT A REASONABLE
	; AMOUNT OF SPACE REMAINS BETWEEN THE BOTTOM
	; OF THE STRINGS AND THE HIGHEST LOCATION TRANSFERRED INTO.
	; ON EXIT:
	; [LOWTR] ARE UNCHANGED.
	; [HIGHTR]=[LOWTR]-200 OCTAL.
	; [HIGHDS]=LOWEST ADDR TRANSFERRED INTO MINUS 200 OCTAL.
