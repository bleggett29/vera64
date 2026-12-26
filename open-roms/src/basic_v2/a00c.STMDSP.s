;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

STMDSP:
	!word END-1
	!word FOR-1
	!word NEXT-1
	!word DATA-1
	!word INPUTN-1
	!word INPUT-1
	!word DIM-1
	!word READ-1
	!word LET-1
	!word GOTO-1
	!word RUN-1
	!word IF-1
	!word RESTORE-1
	!word GOSUB-1
	!word RETURN-1
	!word REM-1
	!word STOP-1
	!word ONGOTO-1
	!word FNWAIT-1
	!word CQLOAD-1
	!word CQSAVE-1
	!word CQVERF-1
	; ADDRESS OF SAVE
	!word DEF-1
	!word POKE-1
	!word PRINTN-1
	!word PRINT-1
	!word CONT-1
	!word LIST-1
	!word CLEAR-1
	!word CMD-1
	!word CQSYS-1
	!word CQOPEN-1
	!word CQCLOS-1
	!word GET-1                	; FILL W/ GET ADDR.
	!word SCRATH-1
FUNDSP:
	!word sgn_FAC1
	!word int_FAC1
	!word abs_FAC1
	; INITIALLY NO USER ROUTINE.
USRLOC:
	!word USRPOK
	!word FRE
	!word POS
	!word sqr_FAC1
	!word RND
	!word log_FAC1
	!word exp_FAC1
COSFIX:
	!word COS
SINFIX:
	!word sin_FAC1
TANFIX:
	!word tan_FAC1
ATNFIX:
	!word atn_FAC1
	!word PEEK
	!word LEN
	!word STR
	!word VAL
	!word ASC
	!word CHR
	!word LEFT
	!word RIGHT
	!word MID
