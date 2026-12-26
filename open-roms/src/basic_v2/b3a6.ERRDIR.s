;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

ERRDIR:
	ldx CURLIN+1               	; DIR MODE HAS [CURLIN]=0,255
	inx                        	; SO NOW, IS RESULT ZERO?
	bne DIMRTS                 	; YES.
	ldx #B_ERR_ILLEGAL_DIRECT                 	; INPUT DIRECT ERROR CODE.
	+SKIP2
ERRGUF:
	ldx #B_ERR_UNDEFD_FUNCTION                 	; USER DEFINED FUNCTION NEVER DEFINED
ERRGO1:
	jmp ERROR
