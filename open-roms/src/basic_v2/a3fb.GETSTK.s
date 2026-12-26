;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

GETSTK:
	asl                        	; MULT [A] BY 2. NB, CLEARS C BIT.
	adc #2*NUMLEV+(3*ADDPRC)+13	; MAKE SURE 2*NUMLEV+13 LOCS
	; (13 BECAUSE OF FBUFFR)
	bcs OMERR                  	; WILL REMAIN IN STACK.
	sta INDEX
	tsx                        	; GET STACKED.
	cpx INDEX                  	; COMPARE.
	bcc OMERR                  	; IF STACK.LE.INDEX1, OM.
	rts
	; [Y,A] IS A CERTAIN ADDRESS. "REASON" MAKES SURE
	; IT IS LESS THAN [FRETOP].
