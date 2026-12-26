;; #LAYOUT# STD *        #TAKE
;; #LAYOUT# *   KERNAL_0 #TAKE
;; #LAYOUT# *   *        #IGNORE

;
; IEC part of the CKOUT routine
;


!ifdef CONFIG_IEC {


ckout_iec:

	; Send LISTEN first

	lda FAT, y
	jsr LISTEN
	+bcs chkinout_device_not_present

	; Send the channel number (secondary address), if there is any

	lda SAT, y
	bmi @1

	ora #$60
	jsr SECOND
	+bcs chkinout_device_not_present

	jmp ckout_set_device
@1:
	jsr iec_tx_command_finalize

	jmp ckout_set_device


} ; CONFIG_IEC
