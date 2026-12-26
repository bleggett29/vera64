;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Operators: priority, address of the routine (- 1)

OPTAB:
	!byte 121
	!word add_FAC2_FAC1-1
	!byte 121
	!word sub_FAC2_FAC1-1
	!byte 123
	!word mul_FAC2_FAC1-1
	!byte 123
	!word div_FAC2_FAC1-1
	!byte 127
	!word pwr_FAC2_FAC1-1
	!byte 80
	!word ANDOP-1
	!byte 70
	!word OROP-1
NEGTAB:
	!byte 125
	!word toggle_sign_FAC1-1
NOTTAB:
	!byte 90
	!word NOTOP-1
PTDORL:
	!byte 100                          ; precedence
	!word DOREL-1
