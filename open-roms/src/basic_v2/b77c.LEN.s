;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

LEN:
	jsr LEN1
	jmp SNGFLT
LEN1:
	jsr FRESTR                 	; FREE UP STRING.
	ldx #0
	stx VALTYP                 	; FORCE NUMERIC.
	tay                        	; SET CODES ON LENGTH.
	rts                        	; DONE.
	; THE FOLLOWING IS THE ASC($) FUNCTION. IT RETURNS
	; AN INTEGER WHICH IS THE DECIMAL ASCII EQUIVALENT.
