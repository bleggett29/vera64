;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

RIGHT:
	jsr PREAM
	clc                        	; [LENGTH DES'D]-[LENGTH]-1.
	sbc (DSCPNT),y
	eor #255                   	; NEGATE.
	jmp RLEFT
	; MID ($,#) RETURNS STRING WITH CHARS FROM # POSITION
	; ONWARD. IF # .GT. LEN ($) THEN RETURN NULL STRING.
	; MID ($,#,#) RETURNS STRING WITH CHARACTERS FROM
	; # POSITION FOR #2 CHARACTERS. IF #2 GOES PAST END OF STRING
	; RETURN AS MUCH AS POSSIBLE.
