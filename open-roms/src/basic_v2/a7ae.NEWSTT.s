;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

NEWSTT:
	jsr ISCNTC                 	; LISTEN FOR CONTROL-C.
	lda TXTPTR                 	; LOOK AT CURRENT CHARACTER.
	ldy TXTPTR+1
	cpy #BUFPAG                	; SEE IF IT WAS DIRECT BY CHECK FOR BUF'S PAGE NUMBER
	beq DIRCON
	sta OLDTXT                 	; SAVE IN CASE OF RESTART BY INPUT.
	sty OLDTXT+1
DIRCON:
	ldy #0
	lda (TXTPTR),y
	bne MORSTS                 	; NOT NULL -- CHECK WHAT IT IS
	ldy #2                     	; LOOK AT LINK.
	lda (TXTPTR),y             	; IS LINK 0?
	clc                        	; CLEAR CARRY FOR ENDCON AND MATH THAT FOLLOWS
	+jeq ENDCON                	; YES - RAN OFF THE END.
	iny                        	; PUT LINE NUMBER IN CURLIN.
	lda (TXTPTR),y
	sta CURLIN
	iny
	lda (TXTPTR),y
	sta CURLIN+1
	tya
	adc TXTPTR
	sta TXTPTR
	bcc GONE
	inc TXTPTR+1
	nop                        	; KEEPS THE NEXT ADDRESSES.
GONE:
	jmp (IGONE)
GONEV:
	jsr CHRGET                 	; GET THE STATEMENT TYPE.
	jsr GONE3
	jmp NEWSTT
GONE3:
	beq ISCRTS                 	; IF TERMINATOR, TRY AGAIN.
	; NO NEED TO SET UP CARRY SINCE IT WILL
	; BE ON IF NON-NUMERIC AND NUMERICS
	; WILL CAUSE A SYNTAX ERROR LIKE THEY SHOULD
GONE2:
	sbc #ENDTK                 	; " ON ... GOTO AND GOSUB" COME HERE.
	bcc GLET
	cmp #SCRATK-ENDTK+1
	bcs SNERRX                 	; SOME RES'D WORD BUT NOT
	; A STATEMENT RES'D WORD.
	asl                        	; MULTIPLY BY TWO.
	tay                        	; MAKE AN INDEX.
	lda STMDSP+1,y
	pha
	lda STMDSP,y
	pha                        	; PUT DISP ADDR ONTO STACK.
	jmp CHRGET
GLET:
	jmp LET                    	; MUST BE A LET
MORSTS:
	cmp #$3A
	beq GONE                   	; IF A ":" CONTINUE STATEMENT
SNERR1:
	jmp SNERR                  	; NEITHER 0 OR ":" SO SYNTAX ERROR
SNERRX:
	cmp #GOTK-ENDTK
	bne SNERR1
	jsr CHRGET                 	; READ IN THE CHARACTER AFTER "GO "
	lda #TOTK
	jsr SYNCHR
	jmp GOTO

;;; RESTORE,STOP,END,CONTINUE,NULL,CLEAR.
