;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; Keywords, in token order from $80. The last character has the highest bit set.

RESLST:
	+KW "EN", 'D'                ; $80
	+KW "FO", 'R'                ; $81
	+KW "NEX", 'T'               ; $82
	+KW "DAT", 'A'               ; $83
	+KW "INPUT", '#'             ; $84
	+KW "INPU", 'T'              ; $85
	+KW "DI", 'M'                ; $86
	+KW "REA", 'D'               ; $87
	+KW "LE", 'T'                ; $88
	+KW "GOT", 'O'               ; $89
	+KW "RU", 'N'                ; $8A
	+KW "I", 'F'                 ; $8B
	+KW "RESTOR", 'E'            ; $8C
	+KW "GOSU", 'B'              ; $8D
	+KW "RETUR", 'N'             ; $8E
	+KW "RE", 'M'                ; $8F
	+KW "STO", 'P'               ; $90
	+KW "O", 'N'                 ; $91
	+KW "WAI", 'T'               ; $92
	+KW "LOA", 'D'               ; $93
	+KW "SAV", 'E'               ; $94
	+KW "VERIF", 'Y'             ; $95
	+KW "DE", 'F'                ; $96
	+KW "POK", 'E'               ; $97
	+KW "PRINT", '#'             ; $98
	+KW "PRIN", 'T'              ; $99
	+KW "CON", 'T'               ; $9A
	+KW "LIS", 'T'               ; $9B
	+KW "CL", 'R'                ; $9C
	+KW "CM", 'D'                ; $9D
	+KW "SY", 'S'                ; $9E
	+KW "OPE", 'N'               ; $9F
	+KW "CLOS", 'E'              ; $A0
	+KW "GE", 'T'                ; $A1
	+KW "NE", 'W'                ; $A2
	+KW "TAB", '('               ; $A3
	+KW "T", 'O'                 ; $A4
	+KW "F", 'N'                 ; $A5
	+KW "SPC", '('               ; $A6
	+KW "THE", 'N'               ; $A7
	+KW "NO", 'T'                ; $A8
	+KW "STE", 'P'               ; $A9
	!byte '+' | $80              ; $AA
	!byte '-' | $80              ; $AB
	!byte '*' | $80              ; $AC
	!byte '/' | $80              ; $AD
	!byte '^' | $80              ; $AE
	+KW "AN", 'D'                ; $AF
	+KW "O", 'R'                 ; $B0
	!byte '>' | $80              ; $B1
	!byte '=' | $80              ; $B2
	!byte '<' | $80              ; $B3
	+KW "SG", 'N'                ; $B4
	+KW "IN", 'T'                ; $B5
	+KW "AB", 'S'                ; $B6
	+KW "US", 'R'                ; $B7
	+KW "FR", 'E'                ; $B8
	+KW "PO", 'S'                ; $B9
	+KW "SQ", 'R'                ; $BA
	+KW "RN", 'D'                ; $BB
	+KW "LO", 'G'                ; $BC
	+KW "EX", 'P'                ; $BD
	+KW "CO", 'S'                ; $BE
	+KW "SI", 'N'                ; $BF
	+KW "TA", 'N'                ; $C0
	+KW "AT", 'N'                ; $C1
	+KW "PEE", 'K'               ; $C2
	+KW "LE", 'N'                ; $C3
	+KW "STR", '$'               ; $C4
	+KW "VA", 'L'                ; $C5
	+KW "AS", 'C'                ; $C6
	+KW "CHR", '$'               ; $C7
	+KW "LEFT", '$'              ; $C8
	+KW "RIGHT", '$'             ; $C9
	+KW "MID", '$'               ; $CA
	+KW "G", 'O'                 ; $CB
	!byte 0                      ; end of the list
