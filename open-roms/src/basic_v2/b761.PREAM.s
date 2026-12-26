;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

PREAM:
	jsr CHKCLS                 	; PARAM LIST SHOULD END.
	pla                        	; GET THE RETURN ADDRESS INTO
	tay                        	; [JMPER+1,Y]
	pla
	sta JMPER+1
	pla                        	; GET RID OF FINGO'S JSR RET ADDR.
	pla
	pla                        	; GET LENGTH.
	tax
	pla
	sta DSCPNT
	pla
	sta DSCPNT+1
	lda JMPER+1                	; PUT RETURN ADDRESS BACK ON
	pha
	tya
	pha
	ldy #0
	txa
	rts
	; THE FUNCTION LEN($) RETURNS THE LENGTH OF THE STRING
	; PASSED AS AN ARGUMENT.
