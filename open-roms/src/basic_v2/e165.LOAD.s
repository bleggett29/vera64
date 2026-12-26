;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

CQVERF:
	lda #1
	+SKIP2
CQLOAD:
	lda #0
	sta VERCKB
	jsr SLPARA
	ldy TXTTAB+1
	ldx TXTTAB+0
	lda VERCKB
	jsr JLOAD
	bcs LDERR

	lda VERCKB
	beq LOADED

	; VERIFY

	jsr JREADST
	and #K_STS_READ_ERROR
	beq @1
	ldx #B_ERR_VERIFY
	bne LDERR2                         ; branch always
@1:
	lda TXTPTR+1
	cmp #BUFPAG
	bne LDRTS                          ; no message in a program
	lda #<OKTXT
	ldy #>OKTXT
	jmp STROUT

LDERR:
	jmp IOERR

LOADED:
	jsr JREADST                        ; .X/.Y - still the end address
	and #$FF - K_STS_EOI
	beq LOADOK
	ldx #B_ERR_LOAD
LDERR2:
	jmp ERROR

LOADOK:
	lda TXTPTR+1
	cmp #BUFPAG
	beq @2
	jmp LDPROG
@2:
	stx VARTAB+0                       ; direct mode - the program ends where the file ended
	sty VARTAB+1
	lda #<REDDY
	ldy #>REDDY
	jsr STROUT
	jmp FINI
LDRTS:
	rts
