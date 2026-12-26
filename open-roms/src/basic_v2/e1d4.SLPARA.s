;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; Parameters for LOAD, SAVE and VERIFY: "name", device, secondary address

SLPARA:
	jsr NONAME
	ldx #1                             ; default device
	ldy #0
	jsr JSETFLS
	jsr DEFLT
	jsr PARNAM
	jsr DEFLT
	jsr COMBYT
	stx ANDMSK
	ldy #0
	jsr JSETFLS
	jsr DEFLT
	jsr COMBYT
	txa
	tay
	ldx ANDMSK
	jmp JSETFLS

; Parameters for OPEN and CLOSE: file, device, secondary address, "name"

OCPARA:
	jsr NONAME
	jsr MORE
	jsr GETBYT
	stx ANDMSK                         ; logical file number
	txa
	ldx #1
	ldy #0
	jsr JSETFLS
	jsr DEFLT
	jsr COMBYT
	stx EORMSK                         ; device
	ldy #0
	cpx #3
	bcc @1
	dey                                ; serial bus - no secondary address by default
@1:
	lda ANDMSK
	jsr JSETFLS
	jsr DEFLT
	jsr COMBYT
	txa
	tay                                ; secondary address
	ldx EORMSK
	lda ANDMSK
	jsr JSETFLS
	jsr DEFLT
	jsr CHKCOM
	jsr MORE

	; FALLTROUGH

PARNAM:                                ; file name
	jsr FRMEVL
	jsr FRESTR
	ldx INDEX+0
	ldy INDEX+1
	jmp JSETNAM

NONAME:
	lda #0
	jmp JSETNAM

MORE:                                  ; something has to follow
	jsr CHRGOT
	bne PARRTS
	jmp SNERR

DEFLT:                                 ; end of the statement - leave the caller with the defaults
	jsr CHRGOT
	bne PARRTS
	pla
	pla
PARRTS:
	rts
