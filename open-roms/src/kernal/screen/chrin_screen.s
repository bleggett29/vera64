;; #LAYOUT# STD *        #TAKE
;; #LAYOUT# X16 *        #IGNORE
;; #LAYOUT# M65 *        #IGNORE
;; #LAYOUT# *   KERNAL_0 #TAKE
;; #LAYOUT# *   *        #IGNORE

;
; CHRIN and GETIN from device 3 (screen)
;
; Reads the logical line from the cursor position on. At the end (trailing spaces do not count)
; it returns carriage return, and moves the cursor to the next line.
;


; Not available for the Ultimate 64 - with DolphinDOS and JiffyDOS there is no space left

!ifndef CONFIG_MB_M65 { !ifndef CONFIG_MB_U64 {

chrin_screen:

	; Preserve .X and .Y registers

	txa
	pha
	tya
	pha

	; Set LSXP to the start of the logical line, .Y to its last column

	lda PNT+0
	sta LSXP+0
	lda PNT+1
	sta LSXP+1

	jsr screen_get_logical_line_end_ptr
	ldx TBLX
	lda LDTB1, x
	bmi chrin_screen_find_end          ; branch if not continuation

	lda LSXP+0
	sec
	sbc #40
	sta LSXP+0
	bcs @1
	dec LSXP+1
@1:
	ldy #79

chrin_screen_find_end:

	lda (LSXP), y
	cmp #$20
	bne @2
	dey
	bpl chrin_screen_find_end
@2:
	iny
	sty INDX

	ldy PNTR
	cpy INDX
	bcs chrin_screen_end_of_line

	; Fetch the character, convert it to PETSCII

	lda (LSXP), y
	jsr screen_check_toggle_quote
	jsr screen_code_to_petscii
	pha

	; Advance the cursor

	inc PNTR
	ldy PNTR
	cpy #40
	bne @3
	cpy INDX
	bcs @3                             ; nothing in the second half
	inc TBLX
@3:
	jsr screen_calculate_pointers
	pla

chrin_screen_done:

	sta INDX                           ; safe place for a moment
	pla
	tay
	pla
	tax
	lda INDX
	clc
	rts

chrin_screen_end_of_line:

	lda #$0D
	jsr chrout_screen_always

	lda #$0D
	bne chrin_screen_done              ; branch always
} }
