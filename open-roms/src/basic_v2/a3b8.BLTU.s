;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

BLTU:
	jsr REASON                 	; ASCERTAIN THAT STRING SPACE WON'T
	; BE OVERRUN.
	sta STREND
	sty STREND+1
BLTUC:
	sec                        	; PREPARE TO SUBTRACT.
	lda HIGHTR
	sbc LOWTR                  	; COMPUTE NUMBER OF THINGS TO MOVE.
	sta INDEX                  	; SAVE FOR LATER.
	tay
	lda HIGHTR+1
	sbc LOWTR+1
	tax                        	; PUT IT IN A COUNTER REGISTER.
	inx                        	; SO THAT COUNTER ALGORITHM WORKS.
	tya                        	; SEE IF LOW PART OF COUNT IS ZERO.
	beq DECBLT                 	; YES, GO START MOVING BLOCKS.
	lda HIGHTR                 	; NO, MUST MODIFY BASE ADDR.
	sec
	sbc INDEX                  	; BORROW IS OFF SINCE [HIGHTR].GT.[LOWTR].
	sta HIGHTR                 	; SAVE MODIFIED BASE ADDR.
	bcs BLT1                   	; IF NO BORROW, GO SHOVE IT.
	dec HIGHTR+1               	; BORROW IMPLIES SUB 1 FROM HIGH ORDER.
	sec
BLT1:
	lda HIGHDS                 	; MOD BASE OF DEST ADDR.
	sbc INDEX
	sta HIGHDS
	bcs MOREN1                 	; NO BORROW.
	dec HIGHDS+1               	; DECREMENT HIGH ORDER BYTE.
	bcc MOREN1                 	; ALWAYS SKIP.
BLTLP:
	lda (HIGHTR),y             	; FETCH BYTE TO MOVE
	sta (HIGHDS),y             	; MOVE IT IN, MOVE IT OUT.
MOREN1:
	dey
	bne BLTLP
	lda (HIGHTR),y             	; MOVE LAST OF THE BLOCK.
	sta (HIGHDS),y
DECBLT:
	dec HIGHTR+1
	dec HIGHDS+1               	; START ON NEW BLOCKS.
	dex
	bne MOREN1
	rts                        	; RETURN TO CALLER.
	; THIS ROUTINE IS USED TO ASCERTAIN THAT A GIVEN
	; NUMBER OF LOCS REMAIN AVAILABLE FOR THE STACK.
	; THE CALL IS:
	; LDAI	NUMBER OF 2-BYTE ENTRIES NEEDED.
	; JSR	GETSTK
	; THIS ROUTINE MUST BE CALLED BY ANY ROUTINE WHICH PUTS
	; AN ARBITRARY AMOUNT OF STUFF ON THE STACK,
	; I.E., ANY RECURSIVE ROUTINE LIKE "FRMEVL".
	; IT IS ALSO CALLED BY ROUTINES SUCH AS "GOSUB" AND "FOR"
	; WHICH MAKE PERMANENT ENTRIES ON THE STACK.
	; ROUTINES WHICH MERELY USE AND FREE UP THE GUARANTEED
	; NUMLEV LOCATIONS NEED NOT CALL THIS.
	; ON EXIT:
	; [A] AND [X] HAVE BEEN MODIFIED.
