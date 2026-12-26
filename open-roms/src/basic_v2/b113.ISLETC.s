;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

ISLETC:
	cmp #$41
	bcc ISLRTS                 	; IF LESS THAN "A", RET.
	sbc #$5A+1
	sec
	sbc #256-$5A-1             	; RESET CARRY IF [A] .GT. "Z".
ISLRTS:
	rts                        	; RETURN TO CALLER.
