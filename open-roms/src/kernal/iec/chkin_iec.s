;; #LAYOUT# STD *        #TAKE
;; #LAYOUT# *   KERNAL_0 #TAKE
;; #LAYOUT# *   *        #IGNORE

;
; IEC part of the CHKIN routine
;


!ifdef CONFIG_IEC {


chkin_iec:

	; Send TALK first

	lda FAT, y
	jsr TALK
	+bcs chkinout_device_not_present

	; Send the channel number (secondary address), if there is any

	lda SAT, y
	bmi @1

	ora #$60
	jsr TKSA
	+bcs chkinout_device_not_present

	jmp chkin_set_device
@1:
	jsr iec_turnaround_to_listen
	+bcs chkinout_device_not_present

	jmp chkin_set_device

} ; CONFIG_IEC
