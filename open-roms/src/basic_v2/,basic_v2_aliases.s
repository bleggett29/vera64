;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

;
; Names used by the BASIC V2 interpreter (C64 build only)
;

; Interpreter configuration

!set ADDPRC   = 1                      ; 5-byte floating point numbers
!set NUMLEV   = 23                     ; stack entries always left free
!set STRSIZ   = 3                      ; string descriptor size
!set NUMTMP   = 3                      ; number of temporary string descriptors
!set CLMWID   = 10                     ; distance between PRINT comma columns
!set BUFPAG   = >BUF                   ; page of the input buffer
!set BUFMAX   = 88                     ; longest line accepted by INLIN
!set STKEND   = $01FB                  ; the stack starts below this address
!set FORSIZ   = 2 * ADDPRC + 16        ; size of a FOR record on the stack
!set PI       = $FF                    ; PETSCII code of the 'pi' character

; Zero page, second names of the same locations

!addr INTEGR  = CHARAC
!addr DORES   = GARBFL
!addr DOMASK  = TANSGN
!addr INDEX1  = INDEX
!addr RESMO   = RESHO + 2
!addr ADDEND  = RESMO
!addr POKER   = LINNUM
!addr LSTPNT  = FORPNT
!addr ANDMSK  = FORPNT
!addr EORMSK  = FORPNT + 1
!addr VARTXT  = OPPTR
!addr GRBPNT  = DEFPNT
!addr SIZE    = JMPER + 1
!addr HIGHDS  = TEMPF1 + 1
!addr HIGHTR  = TEMPF1 + 3
!addr ARYPNT  = HIGHDS
!addr LOWDS   = TEMPF2 + 1
!addr LOWTR   = TEMPF2 + 3
!addr GRBTOP  = LOWTR
!addr DSCTMP  = FAC1_exponent
!addr INDICE  = FAC1_mantissa + 2
!addr STRNG1  = ARISGN
!addr STRNG2  = FBUFPT
!addr BUFPTR  = FBUFPT
!addr CURTOL  = FBUFPT

; Zero: floating point, and an empty string descriptor

!addr ZERO    = const_HALF + 2

; Second names of some routines

basic_warm_start = WARMST
RESTORE = RESTOR
FONE    = const_ONE
SNGFLT  = convert_Y_to_FAC1
ZSTORDO = STORDO
!addr LOFBUF = $FF
!addr BUFOFS = BUF
!addr QNUM   = CHRGOT + 7              ; CHRGET, where it checks for a digit

; Tokens

!set ENDTK    = $80
!set FORTK    = $81
!set DATATK   = $83
!set GOTOTK   = $89
!set GOSUTK   = $8D
!set REMTK    = $8F
!set PRINTK   = $99
!set SCRATK   = $A2
!set TABTK    = $A3
!set TOTK     = $A4
!set FNTK     = $A5
!set SPCTK    = $A6
!set THENTK   = $A7
!set NOTTK    = $A8
!set STEPTK   = $A9
!set PLUSTK   = $AA
!set MINUTK   = $AB
!set GREATK   = $B1
!set EQULTK   = $B2
!set LESSTK   = $B3
!set ONEFUN   = $B4
!set LASNUM   = $C7
!set GOTK     = $CB

; Pseudocommands

!macro SKIP1 { !byte $24 }             ; BIT zeropage - hides the next byte
!macro SKIP2 { !byte $2C }             ; BIT absolute - hides the next two bytes

!macro jeq @dst { bne @s
	jmp @dst
@s }
!macro jne @dst { beq @s
	jmp @dst
@s }

; Keyword, with the highest bit set in the last character

!macro KW @t, @last { !text @t
	!byte @last | $80 }
