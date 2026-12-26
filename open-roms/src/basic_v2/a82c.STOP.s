;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

; Check the STOP key; the KERNAL returns Z and C set if it is down

ISCNTC:
	jsr JSTOP

	; FALLTROUGH to STOP
STOP:
	bcs STOPC                  	; MAKE [C] NONZERO AS A FLAG.
END:
	clc
STOPC:
	bne CONTRT                 	; RETURN IF NOT CONT-C OR
	; IF NO TERMINATOR FOR STOP OR END.
	; [C]=0 SO WILL NOT PRINT "BREAK".
	lda TXTPTR
	ldy TXTPTR+1
	ldx CURLIN+1
	inx
	beq DIRIS
	sta OLDTXT
	sty OLDTXT+1
STPEND:
	lda CURLIN
	ldy CURLIN+1
	sta OLDLIN
	sty OLDLIN+1
DIRIS:
	pla                        	; POP OFF NEWSTT ADDR.
	pla
ENDCON:
	lda #<BRKTXT
	ldy #>BRKTXT
	bcc GORDY                  	; CARRY CLEAR SO DON'T PRINT "BREAK".
	jmp ERRFIN
GORDY:
	jmp TOREADY                  	; TYPE "READY".
CONT:
	bne CONTRT                 	; MAKE SURE THERE IS A TERMINATOR.
	ldx #B_ERR_CANT_CONTINUE                 	; CONTINUE ERROR.
	ldy OLDTXT+1               	; A STORED TXTPTR OF ZERO IS SETUP
	; BY STKINI AND INDICATES THERE IS
	; NOTHING TO CONTINUE.
	+jeq ERROR                 	; "STOP", "END", TYPING CRLF TO
	; "INPUT" AND  ^C SETUP OLDTXT.
	lda OLDTXT
	sta TXTPTR
	sty TXTPTR+1
	lda OLDLIN
	ldy OLDLIN+1
	sta CURLIN
	sty CURLIN+1
CONTRT:
	rts                        	; RETURN TO CALLER.

;;; LOAD AND SAVE SUBROUTINES.

	; RELINK THE PROGRAM

;;; RUN,GOTO,GOSUB,RETURN.
