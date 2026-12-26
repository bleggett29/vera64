; ============================================================================
;  dos1541 clean room  ::  hito 1c  ::  rol de TALKER (turnaround + EOI)
; ----------------------------------------------------------------------------
;  Reemplazo limpio del DOS de la Commodore 1541 (Nivel 1).
;  Escrito desde cero a partir de especificaciones publicas. Sin desensamblado
;  de la ROM original (ver PROCEDENCIA.md).
;
;  Anade al listener (1a/1b) el rol de TALKER:
;    - turnaround talk-attention: tras recibir TALK + canal y liberarse ATN, la
;      1541 toma el rol de talker (asierta CLK, libera DATA) y el host pasa a
;      listener.
;    - iec_send_byte: envia un byte como talker (LSB primero) con EOI opcional.
;    - iec_talk: transmite un buffer de prueba (TX_BUF) con EOI en el ultimo
;      byte. El origen real sera el buffer de canal cuando exista el sistema de
;      ficheros; por eso, al terminar, se limpia ST_TALK (canal agotado).
;
;  ADVERTENCIA DE POLARIDAD Y TIMING (validar en VICE / hardware): la polaridad
;  de los bits de VIA1 es hipotesis de especificacion publica; el harness usa
;  la misma convencion. Los retardos (BIT_DELAY) y el timeout de EOI son
;  elecciones propias; el harness solo verifica el orden relativo de los
;  eventos, no los valores en us.
;  Convencion: escribir 1 = asserted (linea a tierra); leer 1 = asserted;
;  dato en DATA: asserted = bit logico 0, liberada = bit logico 1.
; ============================================================================

.macpack longbranch         ; beq, bne, bcs...: salto largo si no alcanza el corto

VIA1_PB   = $1800
VIA1_PA   = $1801
VIA1_DDRB = $1802
VIA1_DDRA = $1803
VIA2_PB   = $1C00
VIA2_PA   = $1C01
VIA2_DDRB = $1C02
VIA2_DDRA = $1C03
VIA2_ACR  = $1C0B         ; Auxiliary Control Register de VIA2
VIA2_PCR  = $1C0C         ; Peripheral Control Register de VIA2

; PCR: CB2 (bits 7-5) = modo de cabeza (110 escritura, 111 lectura);
; CA2 (bits 3-1) = SOE del byte-ready (111 activado). Bits 4 y 0 a 0.
PCR_READ  = %11101110     ; $EE: cabeza en lectura, SOE activo
PCR_WRITE = %11001110     ; $CE: cabeza en escritura, SOE activo
.ifndef WGAP_BYTES
WGAP_BYTES = 5            ; bytes del header gap a saltar antes de escribir
.endif                    ; (ventana valida medida en VICE: 4 a 6; 5 es el centro)
.ifndef NSYNC
NSYNC = 5                 ; bytes $FF de SYNC del bloque de datos
.endif
; Sync inicial de una pista formateada: 5 bytes normales mas 4 de margen para
; absorber un byte parcial que la cabeza pueda dejar al entrar en escritura
; (los bytes de mas se descuentan del relleno final en ff_rem_tab).
FF_SYNC0 = NSYNC + 4

DATA_IN   = %00000001
DATA_OUT  = %00000010
CLK_IN    = %00000100
CLK_OUT   = %00001000
ATNA      = %00010000
ATN_IN    = %10000000
VIA1_DDRB_INIT = DATA_OUT | CLK_OUT | ATNA

DATA_OUT_CLR = <(~DATA_OUT)
CLK_OUT_CLR  = <(~CLK_OUT)
ATNA_CLR     = <(~ATNA)

LED_BIT      = %00001000
VIA2_PB_OUTS = %01101111

ST_LISTEN = %00000001
ST_TALK   = %00000010
ST_LISTEN_CLR = <(~ST_LISTEN)
ST_TALK_CLR   = <(~ST_TALK)

; timeout de EOI en recepcion (contador de 8 bits), pulso de reconocimiento y
; retardo por bit en transmision. Valores propios, a afinar en VICE.
EOI_TO    = $40
EOI_PULSE = $20
BIT_DELAY = $0B           ; dato valido ~75 us: un VIC-II con sprites roba ~43
BIT_SETUP = $08           ; preparacion de cada bit

DATA_BUF  = $0300         ; buffer provisional de recepcion
TX_LEN    = 3             ; longitud del buffer de transmision de prueba

; --- controlador de disco ---
MOTOR_BIT  = %00000100    ; VIA2_PB bit 2: motor del disco (1 = encendido)
STEP_MASK  = %00000011    ; VIA2_PB bits 0-1: fase del stepper (medias pistas)
ZONE_MASK  = %01100000    ; VIA2_PB bits 5-6: zona de velocidad (bitrate)
SYNC_FLAG  = %10000000    ; VIA2_PB bit 7: /SYNC, activo en bajo (0 = en SYNC)
RAW_BUF    = $02C0        ; cabecera GCR cruda (10 bytes); usado tambien en pruebas
RAW_BUF2   = $0300        ; segundo buffer crudo (solo pruebas, 10 bytes)
GCR_BLK    = $0400        ; bloque de datos GCR crudo (325 bytes, $0400-$0544).
                          ; Solapa entero con DATA_DEC_BUF: el codec GCR lee cada
                          ; grupo completo antes de escribir el siguiente (decode
                          ; hacia adelante, encode hacia atras), asi que el solape
                          ; total es seguro y libera 187 bytes de RAM.
RAW_LEN    = 64           ; bytes crudos a leer en la prueba fisica
SYNC_MIN   = 5            ; bytes $FF minimos para reconocer un SYNC
EXEC_BUF   = $0200        ; la orden M-E en curso ($0200..$0229)
NAME_BUF   = $0280        ; nombre de fichero buscado (16 bytes)
CMD_BUF    = $0240        ; comando recibido por el canal 15 (texto)
NAME_BUF2  = $0268        ; segundo nombre (RENAME: nombre nuevo, 16 bytes)
STATUS_BUF = $0290        ; cadena del canal de estado (hasta $02BF)
HEADER_BUF = $02F0        ; 8 bytes decodificados de la cabecera
HDR_TPL    = $02E0        ; 10 bytes GCR: plantilla de la cabecera buscada (escritura)
DATA_DEC_BUF = $0400      ; 260 bytes decodificados del bloque de datos (RAM real)
DIR_BUF    = $0600        ; sector de directorio (256 bytes), separado del SAVE
CHAIN_BUF  = $0700        ; bloque de file_block_process/file_build_block (pruebas)
SAVE_BUF   = $0700        ; sector en construccion del canal de escritura
FTYPE_PRG_CLOSED = $82    ; tipo de entrada de directorio: PRG ($02) + cerrado ($80)
FTYPE_SEQ_CLOSED = $81    ; SEQ ($01) + cerrado
FTYPE_USR_CLOSED = $83    ; USR ($03) + cerrado
CH_NONE  = 0              ; estado de un canal de fichero (ch_state)
CH_READ  = 1
CH_WRITE = 2
CH_DA    = 3              ; canal "#": acceso directo (buffer de 256 bytes)
CH_REL   = 4              ; fichero relativo
CH_DIR   = 5              ; listado de directorio (canal 0)
FTYPE_REL_CLOSED = $84    ; REL ($04) + cerrado
REL_TAB  = $0100          ; lote de punteros de side sector (fondo de la pila, que
REL_TABN = 32             ; no baja de $0180): 32 pares pista/sector
; --- fichero relativo: variables en $0140..$0177 (la pagina cero esta llena; la pila
;     se queda con $0178..$01FF) ---
rel_sa     = $0140        ; canal del fichero relativo abierto (0 = ninguno)
rel_len    = $0141        ; longitud de registro
rel_rec    = $0142        ; registro en curso, desde 0 (16 bits)
rel_pos    = $0144        ; posicion dentro del registro, desde 0
rel_last   = $0145        ; ultimo byte no nulo del registro en DATA_BUF
rel_val    = $0146        ; $FF si DATA_BUF contiene el registro en curso
rel_run    = $0147        ; $FF: lectura pasado el ultimo byte, sin EOI
rel_cval   = $0148        ; $FF si DIR_BUF contiene el bloque de datos rel_ci
rel_cdirty = $0149        ; $FF si ese bloque esta por grabar
rel_ct     = $014A        ; pista y sector de ese bloque
rel_cs     = $014B
rel_ci     = $014C        ; su numero (16 bits)
rel_nb     = $014E        ; bloques de datos del fichero (16 bits)
rel_end    = $0150        ; bytes ocupados por registros completos (24 bits)
rel_nss    = $0153        ; numero de side sectors
rel_ss     = $0154        ; pista/sector de los 6 side sectors
rel_dsec   = $0160        ; sector y slot de la entrada de directorio
rel_dslot  = $0161
rel_first  = $0162        ; pista/sector del primer bloque
rel_grown  = $0164        ; $FF si hay que actualizar el tamano de la entrada
rel_n      = $0165        ; bytes recibidos para el registro
rel_ovf    = $0166        ; $FF si llegaron mas de los que caben
rel_num    = $0167        ; producto / cociente (24 bits)
rel_tmp    = $016A
rel_tmp2   = $016B
rel_y      = $016C        ; offset en el bloque de la cache
rel_i      = $016D
rel_ts     = $016E        ; 2 bytes
rel_goal   = $0170        ; bloques que tendra el fichero (16 bits)
rel_ph     = $0172        ; posicion en el registro al rellenar
rel_bk     = $0173        ; bloque del primer puntero del lote (16 bits)
rel_bn     = $0175        ; punteros en el lote
rel_new    = $0176        ; $FF si el side sector es nuevo
open_len   = $0177        ; longitud pedida en el OPEN (0 = ninguna)
; --- listado, ultimo programa y reposo: $02CA..$02DB ---
LS_PAT     = $0390        ; patrones del listado (parte alta de DATA_BUF)
ls_state   = $02CA        ; 1 titulo, 2 entradas, 3 linea final, 0 acabado
ls_pos     = $02CB        ; siguiente byte de LIST_BUF
ls_len     = $02CC
ls_sec     = $02CD        ; sector de directorio y slot (0,32,...)
ls_slot    = $02CE
ls_ok      = $02CF        ; $FF si ese sector esta en DIR_BUF
ls_guard   = $02D0
ls_type    = $02D1
ls_tmp     = $02D2
last_track = $02D3        ; primer bloque del ultimo programa (0 = ninguno)
last_sector = $02D4
last_id    = $02D5        ; ID del disco donde estaba (2 bytes)
idle_lo    = $02D7
idle_hi    = $02D8
idle_led   = $02D9
idle_wp    = $02DA
star_only  = $02DB        ; 1 si el nombre del OPEN es "*" a secas
HDR_MARK   = $08          ; marca de bloque de cabecera
DATA_MARK  = $07          ; marca de bloque de datos
MAX_SCAN   = $0800        ; bytes maximos a escanear por SYNC
MAX_TRIES  = 140          ; bloques maximos a examinar buscando un sector
BAM_BUF    = $0545        ; sector BAM (pista 18 sector 0) en RAM, recortado:
BAM_LEN    = 176          ; solo los bytes utiles $00..$AF ($0545-$05F4)
LIST_BUF   = $0300        ; programa BASIC del directorio generado (LOAD "$")

.zeropage
iec_dev:   .res 1
iec_state: .res 1
iec_sa:    .res 1
iec_cmd:   .res 1
iec_byte:  .res 1
iec_eoi:   .res 1         ; EOI del ultimo byte recibido (transitorio)
iec_data_eoi: .res 1      ; una transferencia de datos termino con EOI
iec_abort: .res 1         ; recepcion abortada por cambio de ATN
iec_atn_exp: .res 1       ; nivel de ATN esperado ($80 comando, 0 datos)
data_idx:  .res 1
iec_chan_mode: .res 1     ; 0 = normal (nombre/LOAD), 1 = recibiendo datos de SAVE
iec_out:   .res 1         ; byte en transmision
iec_send_eoi: .res 1      ; $FF si el byte a enviar lleva EOI
tx_ptr:    .res 2         ; puntero del buffer a transmitir (talker)
tx_len:    .res 2         ; bytes restantes a transmitir (16 bits)
tx_last:   .res 1         ; $FF si este buffer es el ultimo (EOI en su ultimo byte)

; --- codec GCR ---
gcr_src:   .res 2         ; puntero de origen
gcr_dst:   .res 2         ; puntero de destino
gcr_c:                    ; codificar: los 8 codigos
gcr_o:     .res 5         ; decodificar: los 5 bytes GCR
gcr_code:  .res 1         ; codigo de 5 bits en proceso
gcr_tmp:   .res 1
gcr_c7:    .res 1
gcr_x:     .res 1         ; temporal

; --- controlador de disco (lectura) ---
hdr_track:  .res 1        ; track extraido de la cabecera
hdr_sector: .res 1        ; sector extraido de la cabecera
hdr_error:  .res 1        ; $00 cabecera valida, $FF invalida
sync_error: .res 1        ; $00 SYNC localizado, $FF no encontrado
data_error: .res 1        ; $00 bloque de datos valido, $FF invalido
dsk_count:  .res 1        ; contador de grupos GCR
dsk_csum:   .res 1        ; checksum en calculo
dsk_ptr:    .res 2        ; puntero temporal
want_track: .res 1        ; track buscado / a escribir
want_sector: .res 1       ; sector buscado / a escribir
cur_track:  .res 1        ; pista actual del cabezal (mantenida por software)
want_id1:   .res 1        ; primer caracter del ID del disco
want_id2:   .res 1        ; segundo caracter del ID del disco
fsec_error: .res 1        ; $00 sector localizado y leido, $FF no
dsk_tries:  .res 1        ; intentos restantes en la busqueda
scan_cnt:   .res 2        ; limite de escaneo de SYNC (16 bits)

; --- BAM (mapa de bloques disponibles) ---
bam_track:  .res 1        ; pista para la operacion BAM
bam_sector: .res 1        ; sector para la operacion BAM
bam_result: .res 1        ; $FF libre, $00 ocupado
bam_e:      .res 1        ; offset base de la entrada BAM de la pista
bam_bidx:   .res 1        ; offset del byte de bitmap
bam_total_lo: .res 1      ; total de bloques libres (16 bits)
bam_total_hi: .res 1

; --- directorio ---
dir_found:   .res 1       ; $FF fichero encontrado, $00 no
dir_slotnum: .res 1       ; indice de slot (0..7) en el sector
dir_slot:    .res 1       ; offset del slot dentro de DIR_BUF
dir_ftype:   .res 1       ; byte de tipo de fichero de la entrada
dir_track:   .res 1       ; track del primer bloque del fichero
dir_sector:  .res 1       ; sector del primer bloque del fichero
dir_blocks_lo: .res 1     ; tamano en bloques (16 bits)
dir_blocks_hi: .res 1
dir_link_track:  .res 1   ; track del siguiente sector de directorio
dir_link_sector: .res 1   ; sector del siguiente sector de directorio
dir_chain_track:  .res 1  ; sector de directorio en curso durante el recorrido
dir_chain_sector: .res 1
alloc_track: .res 1       ; track del bloque asignado
alloc_sector: .res 1      ; sector del bloque asignado
alloc_ok:    .res 1       ; $FF si se asigno un bloque, $00 disco lleno
alloc_nsec:  .res 1       ; sectores de la pista en curso

; --- lectura de fichero (cadena de bloques) ---
file_next_track:  .res 1  ; track del siguiente bloque (0 = ultimo)
file_next_sector: .res 1  ; sector del siguiente bloque / offset final
file_nbytes:      .res 1  ; bytes utiles copiados de este bloque
out_ptr:          .res 2  ; puntero de salida del contenido del fichero
in_ptr:           .res 2  ; puntero de entrada (datos a escribir)

; --- escritura de fichero por bus (SAVE) ---
save_active: .res 1        ; $FF si hay un SAVE en curso
save_idx:    .res 1        ; offset de escritura en SAVE_BUF (2..255)
save_cur_track:  .res 1    ; bloque que se esta llenando
save_cur_sector: .res 1
save_first_track:  .res 1  ; primer bloque del fichero (para el directorio)
save_first_sector: .res 1
save_blocks_lo:  .res 1    ; bloques escritos (16 bits)
save_blocks_hi:  .res 1
save_err:    .res 1        ; $FF si el SAVE fallo (disco lleno, etc.)
savetmp:     .res 2        ; contador del hook de prueba de SAVE

; --- canal de estado / error (canal 15) ---
err_code:    .res 1       ; codigo de error actual
err_track:   .res 1       ; track asociado al error
err_sector:  .res 1       ; sector asociado al error
stat_idx:    .res 1       ; indice de escritura en STATUS_BUF
err_tmp:     .res 1       ; temporal
msg_ptr:     .res 2       ; puntero al mensaje de error
cmd_error:   .res 1       ; $FF si el comando tiene error de sintaxis
fmt_track:   .res 1       ; pista actual al formatear el BAM
fmt_rem:     .res 1       ; sectores restantes por marcar en la pista
fmt_cnt:     .res 1       ; bytes de bitmap restantes (3 por pista)
list_ptr:    .res 2       ; puntero de escritura del listado de directorio
list_byte:   .res 1       ; byte en curso (preserva A en list_put)
list_y:      .res 1       ; Y preservado en list_put
cur_lo:      .res 1       ; numero de bloques de la entrada (lo)
cur_hi:      .res 1       ; numero de bloques de la entrada (hi)
list_dig:    .res 1       ; temporal (digitos / longitud / tipo)

; --- canal de comandos por el bus ---
cmd_pending: .res 1       ; $FF: comando recibido por el canal 15, pendiente
stat_rd:     .res 1       ; indice de lectura del canal de estado (TALK 15)
cmd_pos:     .res 1       ; posicion de lectura en CMD_BUF
scr_count:   .res 1       ; ficheros borrados por SCRATCH
dir_dirty:   .res 1       ; $FF si el sector de directorio en DIR_BUF cambio
dir_guard:   .res 1       ; limite de sectores al recorrer el directorio
walk_mode:   .res 1       ; 0 = SCRATCH, 1 = VALIDATE (dir_walk)
chain_mode:  .res 1       ; 0 = liberar bloques, 1 = marcarlos ocupados
chain_lim:   .res 2       ; limite de bloques al recorrer una cadena

; --- canal de fichero (OPEN 2..14 / SAVE) ---
open_pending: .res 1      ; $FF: llego el nombre de un OPEN de fichero
open_sa:     .res 1       ; canal del OPEN pendiente
open_type:   .res 1       ; tipo pedido: 0 cualquiera, o 'S','P','U','R'
open_mode:   .res 1       ; modo pedido: 0 por defecto, o 'R','W','A','M'
open_repl:   .res 1       ; $FF si el nombre empezaba por '@' (reemplazo)
ch_sa:       .res 1       ; canal del fichero abierto para escritura (0 = ninguno)
rd_cur_sa:   .res 1       ; canal cuyo contexto de lectura esta cargado en rd_*
save_ftype:  .res 1       ; tipo de la entrada al cerrar la escritura
rd_track:    .res 1       ; bloque en curso de la lectura
rd_sector:   .res 1
rd_pos:      .res 1       ; indice del siguiente byte en el bloque (2..255)
rd_end:      .res 1       ; indice del ultimo byte util del bloque
rd_last:     .res 1       ; $FF si el bloque en curso es el ultimo
rd_state:    .res 1       ; 0 bloque por cargar, 1 cargado, 2 fin de fichero
rd_gen:      .res 1       ; dsk_gen cuando se cargo el bloque
dsk_gen:     .res 1       ; cambia cada vez que se pisa DATA_DEC_BUF
save_append: .res 1       ; $FF si la escritura anade a un fichero existente

; --- formateo fisico y posicion del cabezal ---
ff_sec:   .res 1          ; sector que se esta formateando (0..ff_nsec-1)
ff_nsec:  .res 1          ; sectores por pista de la zona
ff_gap:   .res 1          ; bytes de gap de cola por sector
ff_rem:   .res 1          ; bytes de relleno tras el ultimo sector
ff_zone:  .res 1          ; zona de velocidad de want_track (0..3)
ff_hidx:  .res 1          ; indice en la tabla de cabeceras (0,10,20...)
ff_full:  .res 1          ; $FF si el N: trae ID -> formateo fisico completo
ff_known: .res 1          ; $FF si cur_track es fiable (cabecera leida u home)

; --- canales de fichero multiples: estado por canal (indice sa-1; el canal 0 es el 15) ---
ch_state:  .res 15        ; CH_NONE, CH_READ o CH_WRITE
ch_track:  .res 15        ; bloque en curso de cada canal de lectura
ch_sector: .res 15
ch_pos:    .res 15        ; siguiente byte por enviar en ese bloque
ch_eof:    .res 15        ; $FF: el canal ya entrego el fichero entero
save_name: .res 16        ; nombre del fichero que se esta escribiendo

; --- acceso directo (canales "#"), ordenes B-*/M-* y COPY ---
da_sa:     .res 1         ; canal abierto como acceso directo (0 = ninguno)
da_ptr:    .res 1         ; ultima posicion accedida del buffer (0..255)
da_state:  .res 1         ; reservado (antes: TALK agotado)
da_len:    .res 1         ; posicion de fin (EOF) del buffer directo
mr_mode:   .res 1         ; $01: M-R pendiente (el canal 15 sirve memoria)
mr_ptr:    .res 2         ; direccion de lectura/escritura de M-R / M-W
mr_left:   .res 1         ; bytes que quedan por servir de M-R
cp_n:      .res 1         ; COPY: bytes utiles del bloque origen en curso
cp_idx:    .res 1         ; COPY: indice del byte en curso
cp_pos:    .res 1         ; COPY: posicion en CMD_BUF del siguiente origen
cp_flag:   .res 1         ; COPY: $FF tras el primer fichero origen
cmd_let:   .res 1         ; letra de la orden B-*/M-*/U (R, W, E, P, A, F...)
cmd_x:     .res 1         ; offset de los argumentos en DATA_BUF
cmd_tmp:   .res 1         ; temporal de los comandos
cmd_tmp2:  .res 1         ; temporal (blk_arg)
cmd_tmp3:  .res 1         ; temporal (blk_arg)
cmd_arg0:  .res 1         ; argumentos binarios: canal/drive, drive, pista, sector
cmd_arg1:  .res 1
cmd_arg2:  .res 1
cmd_arg3:  .res 1

.code
; ----------------------------------------------------------------------------
reset:
    sei
    cld
    ldx #$FF
    txs

    lda #VIA2_PB_OUTS
    sta VIA2_DDRB
    lda #$00
    sta VIA2_PA
    sta VIA2_DDRA
    sta VIA2_PB
    ; Modo de la VIA2 explicito desde el arranque, sin fiarse del estado de
    ; reset (datasheet del 6522 + esquema publico de la 1541):
    ;  - PCR: CB2 (MODE) en lectura y CA2 (SOE) activo. Tras el reset PCR=0 y
    ;    CA2/CB2 son entradas; en el hardware real las resistencias las dejan
    ;    altas, pero un emulador que las lea bajas (VirtualC64 antes de su
    ;    correccion) deja la cabeza en escritura sin byte-ready y la unidad no
    ;    lee nada.
    ;  - ACR bit 0: latch del puerto A en el flanco de CA1 (BYTE READY esta
    ;    cableado a CA1 y a SO). VIA2_PA conserva el byte completo aunque el
    ;    registro de desplazamiento siga avanzando antes del LDA.
    lda #PCR_READ
    sta VIA2_PCR
    lda #$01
    sta VIA2_ACR

    lda #VIA1_DDRB_INIT
    sta VIA1_DDRB
    lda #$00
    sta VIA1_DDRA
    sta VIA1_PB

    lda #8
    sta iec_dev
    lda #$00
    sta iec_state
    sta iec_sa
    sta iec_eoi
    sta iec_data_eoi
    sta iec_abort
    sta iec_atn_exp
    sta data_idx
    sta iec_chan_mode
    sta save_active
    sta iec_send_eoi
    sta cmd_pending
    sta save_err
    sta open_pending
    sta ch_sa
    sta rd_cur_sa
    sta open_repl
    sta da_sa
    sta rel_sa
    sta rel_grown
    sta ls_state
    sta last_track
    sta idle_hi
    sta idle_wp
    sta da_ptr
    sta da_state
    sta da_len
    sta mr_mode
    sta mr_left
    sta ff_known
    ldx #14                     ; ningun canal de fichero abierto
@chinit:
    sta ch_state,x
    sta ch_eof,x
    dex
    bpl @chinit
    lda #FTYPE_PRG_CLOSED
    sta save_ftype
    lda #$00
    lda #73                     ; estado de arranque: identificacion del DOS
    sta err_code
    lda #$00
    sta err_track
    sta err_sector
    jsr status_set

.ifdef PHYS_TEST
    jsr disk_phys_test          ; prueba de la capa fisica (ensamblar con -D PHYS_TEST)
.endif
.ifdef SEEK_TEST
    jsr disk_seek_test          ; prueba del stepper (ensamblar con -D SEEK_TEST)
.endif
.ifdef SECTOR_TEST
    jsr disk_sector_test        ; prueba de lectura de sector (ensamblar con -D SECTOR_TEST)
.endif
.ifdef WRITE_TEST
    jsr disk_write_test         ; prueba de escritura de sector (ensamblar con -D WRITE_TEST)
.endif
.ifdef SAVE_TEST
    jsr disk_savetest           ; prueba de escritura de fichero (ensamblar con -D SAVE_TEST)
.endif
.ifdef ADJ_TEST
    jsr disk_adjtest            ; escribe 18/0 y relee 18/1 (comprobar sector adyacente)
.endif
.ifdef MULTI_TEST
    jsr disk_multitest          ; graba 10 ficheros (fuerza 2 sectores de directorio)
.endif

    cli

; ----------------------------------------------------------------------------
;  bucle principal
; ----------------------------------------------------------------------------
mainloop:
    lda cmd_pending             ; comando del canal 15 recibido: ejecutarlo antes
    beq @nocmd                  ; de atender el bus (el hardware sostiene DATA bajo
    jsr cmd_execute             ; ATN mientras tanto y el host espera)
@nocmd:
    lda open_pending            ; idem con el OPEN de un fichero
    beq @noopen
    jsr chan_open
@noopen:
    lda VIA1_PB
    and #ATN_IN
    bne @atn
    lda iec_state
    and #ST_TALK
    bne @talk
    lda iec_state
    and #ST_LISTEN
    bne @listen
    inc idle_lo                 ; en reposo
    bne mainloop
    jsr idle_tick
    jmp mainloop
@listen:
    jsr iec_recv_data
    jmp mainloop
@talk:
    jsr iec_talk
    jmp mainloop
@atn:
    jsr iec_atn
    jmp mainloop

; ----------------------------------------------------------------------------
;  iec_recv_data: recibe datos como listener hasta EOI o retorno de ATN
; ----------------------------------------------------------------------------
iec_recv_data:
    lda #$00
    sta iec_atn_exp
    lda iec_chan_mode
    cmp #1
    beq @save_loop              ; recibiendo datos de un SAVE
    cmp #4
    beq @da_loop                ; recibiendo datos de un canal "#"
    cmp #5
    bne @plain
    jmp rel_recv                ; recibiendo un registro relativo
@plain:
    lda #$00
    sta rel_val                 ; DATA_BUF deja de contener el registro
@loop:
    lda VIA1_PB
    and #ATN_IN
    bne @ret
    jsr iec_recv_byte
    ldx iec_abort
    bne @ret
    ldx data_idx
    sta DATA_BUF,x
    inc data_idx
    lda iec_eoi
    beq @loop
    lda #$FF
    sta iec_data_eoi
@ret:
    rts
@save_loop:
    lda VIA1_PB
    and #ATN_IN
    bne @ret
    jsr iec_recv_byte
    ldx iec_abort
    bne @ret
    lda iec_byte
    jsr file_save_byte          ; cada byte va al fichero en disco
    lda iec_eoi
    beq @save_loop
    lda #$FF
    sta iec_data_eoi
    rts
@da_loop:
    lda VIA1_PB
    and #ATN_IN
    bne @ret
    jsr iec_recv_byte
    ldx iec_abort
    bne @ret
    ldy da_ptr                  ; posicion actual; el siguiente byte va en +1
    iny
    sty da_ptr
    lda iec_byte
    sta SAVE_BUF,y              ; el buffer directo es SAVE_BUF (datos en 1..255)
    sty da_len                  ; el puntero/ longitud es la ultima posicion
    lda #$00
    sta da_state
    lda iec_eoi
    beq @da_loop
    lda #$FF
    sta iec_data_eoi
    rts

; ----------------------------------------------------------------------------
;  iec_talk: turnaround y transmision del buffer de prueba como talker
; ----------------------------------------------------------------------------
iec_talk:
    lda iec_sa
    cmp #15
    bne @not15
    jsr iec_talk_status         ; TALK sobre el canal 15: cadena de estado
    jmp @done
@not15:
    cmp #0
    bne @chan
    lda #15                     ; el canal 0 usa el indice 15
    sta iec_sa
    bne @ix                     ; siempre
@chan:
    cmp #15
    bcs @nofile                 ; 16..31: no son canales validos
@ix:
    tax
    dex
    lda ch_state,x
    cmp #CH_READ
    beq @rd
    cmp #CH_REL
    bne @notrel
    jsr rel_talk                ; registro de un fichero relativo
    jmp @done
@notrel:
    cmp #CH_DIR
    bne @notdir
    jsr ls_talk
    jmp @done
@notdir:
    cmp #CH_DA
    bne @nofile
    jsr da_talk                 ; canal "#": buffer de acceso directo
    jmp @done
@rd:
    jsr rd_switch               ; cargar el contexto de lectura de este canal
    jsr iec_talk_read           ; fichero abierto para lectura en este canal
    jmp @done
@nofile:
    jsr iec_turnaround          ; nada que enviar: el host termina por tiempo
    jsr iec_release
    jmp @done
@done:
    ; canal agotado: limpiar ST_TALK para no retransmitir
    lda iec_state
    and #ST_TALK_CLR
    sta iec_state
    rts

;  iec_turnaround: la 1541 toma el rol de talker (asierta CLK, libera DATA) y
;  espera a que el host se vuelva listener (asierte DATA). Si el host retoma ATN
;  antes, iec_abort = $FF.
iec_turnaround:
    lda #$00
    sta iec_abort
    ; el host suelta CLK al pasar a listener. Hasta verlo suelto no se toma CLK:
    ; si el host tarda (una interrupcion tras soltar ATN), soltar despues nuestro
    ; CLK para el primer byte no se veria y el host no veria nunca el turnaround.
@w_host:
    lda VIA1_PB
    and #ATN_IN
    bne @abort
    lda VIA1_PB
    and #CLK_IN
    bne @w_host
    lda VIA1_PB
    ora #CLK_OUT
    sta VIA1_PB
    lda VIA1_PB
    and #DATA_OUT_CLR
    sta VIA1_PB
@w_listener:
    lda VIA1_PB
    and #ATN_IN
    bne @abort
    lda VIA1_PB
    and #DATA_IN
    beq @w_listener
    ; mantener CLK asertado unos ms antes del primer byte: el host comprueba el
    ; turnaround viendo CLK bajo, y si le llega una interrupcion justo al soltar
    ; su CLK, un pulso corto se le escaparia (lo tomaria por unidad ausente)
    ldx #2
    ldy #0
@hold:
    lda VIA1_PB
    bmi @abort                  ; ATN_IN es el bit 7
    dey
    bne @hold
    dex
    bne @hold
    rts
@abort:
    lda #$FF
    sta iec_abort
    rts

;  iec_talk_status: envia la cadena de estado (STATUS_BUF) desde stat_rd. El
;  ultimo byte (el CR) lleva EOI. Si el host corta con ATN a mitad (GET# lee un
;  byte por TALK), la posicion se conserva para el siguiente TALK. Leido entero,
;  el estado vuelve a "00, OK,00,00".
iec_release:
    lda VIA1_PB
    and #<~(CLK_OUT | DATA_OUT)
    sta VIA1_PB
    rts

iec_talk_status:
    jsr iec_turnaround
    lda iec_abort
    bne @ret
    lda mr_mode                 ; M-R pendiente: se sirve memoria, no el estado
    beq @loop
    cmp #2
    beq mr_cr_talk              ; fin de M-R: CR antes del estado (como el DOS real)
    jmp mr_talk
@loop:
    ldx stat_rd
    lda STATUS_BUF,x
    sta iec_out
    inx
    lda #$00
    cpx stat_idx
    bne @noeoi
    lda #$FF
@noeoi:
    sta iec_send_eoi
    jsr iec_send_byte
    lda iec_abort
    bne @ret                    ; ATN: el byte no se consumio
    inc stat_rd
    lda stat_rd
    cmp stat_idx
    bcc @loop
    jsr status_ok               ; mensaje completo
@ret:
    rts

;  mr_talk: sirve los bytes de un M-R pendiente (mr_ptr/mr_left) por el canal
;  15, con EOI en el ultimo. Cada TALK (GET# pide uno) consume un byte y la
;  posicion se conserva. Al acabarse, el estado vuelve a 00, OK.
mr_talk:
    ldy #$00
    lda (mr_ptr),y
    sta iec_out
    lda #$00
    sta iec_send_eoi
    jsr iec_send_byte
    lda iec_abort
    bne @ret
    inc mr_ptr
    bne @nc
    inc mr_ptr+1
@nc:
    dec mr_left
    beq @fin
    jmp mr_talk
@fin:
    jsr status_ok
    lda #2
    sta mr_mode                 ; 2 = falta el CR, que va detras de los datos en el mismo
    jmp mr_cr_talk              ; mensaje o, si el host lo corta ahi, en el siguiente TALK
@ret:
    rts

;  mr_cr_talk: CR que cierra la respuesta de un M-R (el DOS real lo envia antes de
;  volver a servir el estado). Con EOI: cierra el mensaje, y un host que lee hasta
;  el EOI no se queda esperando un byte que no va a llegar.
mr_cr_talk:
    lda #$0D
    sta iec_out
    lda #$FF
    sta iec_send_eoi
    jsr iec_send_byte
    lda iec_abort
    bne @ret
    jsr status_ok               ; pone tambien mr_mode a 0
@ret:
    rts

;  iec_talk_send: turnaround y transmision del buffer ya preparado en tx_ptr/tx_len.
;  Punto de entrada para verificar el mecanismo de envio de forma aislada.
iec_talk_send:
    jsr iec_turnaround
    jsr iec_send_buffer
    rts

;  iec_send_buffer: transmite tx_len bytes (16 bits) desde (tx_ptr) como talker.
;  Si tx_last != 0, el ultimo byte del buffer lleva EOI; si tx_last == 0, ningun
;  byte lleva EOI (para bloques intermedios de un fichero). Asume turnaround hecho.
iec_send_buffer:
    lda tx_len
    ora tx_len+1
    beq @done                   ; nada que transmitir
@sloop:
    lda tx_last                 ; EOI solo si es el ultimo buffer y queda 1 byte
    beq @no_eoi
    lda tx_len+1
    bne @no_eoi
    lda tx_len
    cmp #1
    bne @no_eoi
    lda #$FF
    bne @set_eoi                ; siempre toma (A != 0)
@no_eoi:
    lda #$00
@set_eoi:
    sta iec_send_eoi
    ldy #$00
    lda (tx_ptr),y
    sta iec_out
    jsr iec_send_byte
    lda iec_abort
    bne @done                   ; el host retomo ATN: cortar la transmision
    inc tx_ptr                  ; avanzar puntero
    bne @nohi
    inc tx_ptr+1
@nohi:
    lda tx_len                  ; decrementar contador de 16 bits
    sec
    sbc #1
    sta tx_len
    lda tx_len+1
    sbc #0
    sta tx_len+1
    lda tx_len
    ora tx_len+1
    bne @sloop
@done:
    rts

; ----------------------------------------------------------------------------
;  iec_send_byte: envia iec_out como talker (LSB primero). Si iec_send_eoi!=0,
;  realiza el handshake de EOI antes de los bits.
; ----------------------------------------------------------------------------
iec_send_byte:
    lda #$00
    sta iec_abort
    ; talker listo: liberar CLK
    lda VIA1_PB
    and #CLK_OUT_CLR
    sta VIA1_PB
    ; esperar listener listo: DATA liberada. Si el host retoma ATN en vez de
    ; liberar DATA (cierra el canal entre bytes), abortar sin enviar.
@w_drel:
    lda VIA1_PB
    bpl @w_drel_d               ; ATN_IN es el bit 7
    jmp @abort
@w_drel_d:
    and #DATA_IN
    bne @w_drel
    ; EOI?
    lda iec_send_eoi
    beq @bits
    ; esperar el pulso de reconocimiento del listener (DATA asserted y liberada)
@w_eoi_a:
    lda VIA1_PB
    bpl @w_eoi_a2
    jmp @abort
@w_eoi_a2:
    and #DATA_IN
    beq @w_eoi_a
@w_eoi_r:
    lda VIA1_PB
    bpl @w_eoi_r2
    jmp @abort
@w_eoi_r2:
    and #DATA_IN
    bne @w_eoi_r
@bits:
    ; non-EOI: asertar CLK un periodo para indicar el inicio (el listener lo espera
    ; como senal de arranque antes de leer los bits).
    lda VIA1_PB
    ora #CLK_OUT
    sta VIA1_PB
    ldy #BIT_DELAY
@d0:
    dey
    bne @d0
    ldx #8
@bit:
    bit VIA1_PB             ; ATN a mitad del byte: el host ya no escucha (cerro
    bmi @abort_b            ; el canal); el byte no cuenta como entregado
    lsr iec_out             ; bit logico (LSB) al carry
    bcs @one
    ; logico 0 -> asertir DATA
    lda VIA1_PB
    ora #DATA_OUT
    sta VIA1_PB
    jmp @strobe
@one:
    ; logico 1 -> liberar DATA
    lda VIA1_PB
    and #DATA_OUT_CLR
    sta VIA1_PB
@strobe:
    ; liberar CLK: senala que el dato es valido (el listener lee en este flanco)
    lda VIA1_PB
    and #CLK_OUT_CLR
    sta VIA1_PB
    ldy #BIT_DELAY
@d1:
    dey
    bne @d1
    ; asertir CLK: dato no valido, prepara el siguiente bit
    lda VIA1_PB
    ora #CLK_OUT
    sta VIA1_PB
    ldy #BIT_SETUP
@d2:
    dey
    bne @d2
    dex
    bne @bit
    ; ceder la linea de datos al listener
    lda VIA1_PB
    and #DATA_OUT_CLR
    sta VIA1_PB
    ; esperar acknowledge de frame: el listener asierta DATA
@w_ack:
    lda VIA1_PB                 ; el acuse del listener cuenta aunque el host ya
    and #DATA_IN                ; este retomando ATN: el byte llego entero
    beq @w_ack
    ; reposo: asertir CLK
    lda VIA1_PB
    ora #CLK_OUT
    sta VIA1_PB
    rts
@abort_b:
    lda VIA1_PB                 ; soltar CLK y DATA y abortar
    and #<~(CLK_OUT | DATA_OUT)
    sta VIA1_PB
@abort:
    lda #$FF
    sta iec_abort
    rts

; ----------------------------------------------------------------------------
;  iec_atn: atiende comandos mientras ATN este asserted
; ----------------------------------------------------------------------------
iec_atn:
    lda #ATN_IN
    sta iec_atn_exp
    ; volver a rol listener: liberar CLK (por si veniamos de talker) y asertir DATA
    lda VIA1_PB
    and #CLK_OUT_CLR
    sta VIA1_PB
    ; tomar control de DATA por software: asertar DATA_OUT y poner ATNA=1 para
    ; cancelar la asercion automatica de DATA que el hardware hace bajo ATN. Sin
    ; esto, liberar DATA_OUT mas adelante no libera la linea (el hardware la sigue
    ; forzando) y el handshake con el controlador se bloquea.
    lda VIA1_PB
    ora #(DATA_OUT | ATNA)
    sta VIA1_PB
    ; el controlador asierta CLK tras ATN antes de mandar el primer byte. Si un
    ; host baja ATN y tarda en bajar CLK (una interrupcion entre medias), CLK
    ; todavia liberado no significa "listo para enviar": se espera a verlo
    ; asertado. Con limite (~12 ms) por si el host ya lo habia soltado mientras
    ; la unidad estaba ocupada y llega tarde aqui.
    ldx #3
    ldy #0
@w_ctl:
    lda VIA1_PB
    bmi @w_ctl_a
    jmp @done                   ; ATN liberado
@w_ctl_a:
    and #CLK_IN
    bne @cmdloop                ; CLK asertado: empieza la secuencia
    dey
    bne @w_ctl
    dex
    bne @w_ctl
@cmdloop:
    lda VIA1_PB
    and #ATN_IN
    bne @cl_recv
    jmp @done
@cl_recv:
    jsr iec_recv_byte
    lda iec_abort
    beq @cl_proc
    jmp @done
@cl_proc:
    lda iec_byte
    sta iec_cmd

    cmp #$3F
    bne @not_unlisten
    lda iec_state
    and #ST_LISTEN_CLR
    sta iec_state
    lda iec_chan_mode           ; fin de un envio al canal 15: si trajo texto,
    cmp #2                      ; queda un comando pendiente de ejecutar
    bne @ul_done
    lda data_idx
    beq @ul_empty
    lda #$FF
    sta cmd_pending
@ul_empty:
    lda #$00
    sta iec_chan_mode
    jmp @cmdloop
@ul_done:
    cmp #5                      ; registro relativo sin EOI: cerrarlo ahora
    bne @ul_name
    jsr rel_put
    jmp @cmdloop
@ul_name:
    cmp #3                      ; fin del nombre de un OPEN de fichero
    bne @ul_out
    lda #$FF
    sta open_pending
    lda #$00
    sta iec_chan_mode
@ul_out:
    jmp @cmdloop
@not_unlisten:
    cmp #$5F
    bne @not_untalk
    lda iec_state
    and #ST_TALK_CLR
    sta iec_state
    jmp @cmdloop
@not_untalk:
    cmp #$60
    bcs @secondary

    lda iec_cmd
    and #$E0
    cmp #$20
    bne @check_talk
    lda iec_cmd
    and #$1F
    cmp iec_dev
    bne @cmdloop
    lda iec_state
    ora #ST_LISTEN
    sta iec_state
    jmp @cmdloop
@check_talk:
    cmp #$40
    bne @cmdloop
    lda iec_cmd
    and #$1F
    cmp iec_dev
    jne @cmdloop
    lda iec_state
    ora #ST_TALK
    sta iec_state
    jmp @cmdloop

@secondary:
    lda iec_state
    and #(ST_LISTEN | ST_TALK)
    bne @sec_mine
    jmp @cmdloop                ; secundaria para otro dispositivo
@sec_mine:
    lda iec_cmd
    and #$0F
    sta iec_sa
    lda iec_cmd
    and #$F0
    cmp #$F0
    beq @sec_open
    cmp #$60
    beq @sec_data
    cmp #$E0
    beq @sec_close
    jmp @cmdloop
@sec_open:
    lda iec_sa
    cmp #15
    bne @so_not15
    lda #$00                    ; OPEN 15: el nombre es un comando
    sta data_idx
    lda #2
    sta iec_chan_mode
    jmp @cmdloop
@so_not15:
    lda #$00                    ; canal 0 (LOAD) o de fichero: llega un nombre
    sta data_idx
    sta iec_chan_mode
    lda iec_sa
    bne @so_sa
    lda #15                     ; canal 0 (LOAD): indice 15
@so_sa:
    sta open_sa                 ; abrir el fichero al UNLISTEN
    lda #3
    sta iec_chan_mode
    jmp @cmdloop
@sec_data:
    lda iec_sa
    cmp #15
    bne @sd_not15
    lda iec_state               ; DATA 15 como listener: llega un comando (PRINT#15).
    and #ST_LISTEN              ; Como talker no hay nada que preparar: iec_talk
    beq @sd15_done              ; sirve el estado.
    lda #$00
    sta data_idx
    lda #2
    sta iec_chan_mode
@sd15_done:
    jmp @cmdloop
@sd_not15:
    lda iec_state
    and #ST_LISTEN
    beq @sd_done                ; como talker: iec_talk sirve el canal
    lda #$00
    sta iec_chan_mode           ; por defecto los datos van a DATA_BUF
    lda iec_sa
    beq @sd_done                ; canal 0
    cmp #15
    bcs @sd_done                ; fuera de rango
    tax
    dex
    lda ch_state,x
    cmp #CH_DA
    beq @sd_da                  ; canal "#": los datos van al buffer directo
    cmp #CH_REL
    beq @sd_rel
    cmp #CH_WRITE
    bne @sd_done                ; abierto para lectura: los datos se ignoran
    lda #1
    sta iec_chan_mode           ; los datos que siguen -> file_save_byte
    jmp @sd_done
@sd_rel:
    lda #$00
    sta rel_n
    sta rel_ovf
    lda #5
    sta iec_chan_mode           ; los datos que siguen -> registro relativo
    jmp @cmdloop
@sd_da:
    lda #4
    sta iec_chan_mode           ; los datos que siguen -> buffer directo
@sd_done:
    jmp @cmdloop
@sec_close:
    lda iec_sa
    cmp #15
    bne @sc_not15
    lda #$00                    ; CLOSE 15: nada que grabar
    sta iec_chan_mode
    jmp @cmdloop
@sc_not15:
    lda #$00
    sta iec_chan_mode
    lda iec_sa
    bne @sc_sa
    lda #15                     ; canal 0
    sta iec_sa
@sc_sa:
    tax
    dex
    lda ch_state,x
    beq @sc_done                ; nada abierto en ese canal
    cmp #CH_WRITE
    bne @sc_chkda
    jsr file_save_close         ; ultimo sector + entrada de directorio
    lda #$00
    sta ch_sa
    ldx iec_sa
    dex
    jmp @sc_free
@sc_chkda:
    cmp #CH_REL
    bne @sc_norel
    jsr rel_close
    ldx iec_sa
    dex
    jmp @sc_free
@sc_norel:
    cmp #CH_DA
    bne @sc_free
    jsr da_close                ; el buffer directo queda libre
    ldx iec_sa
    dex
@sc_free:
    lda #CH_NONE
    sta ch_state,x
    lda #$00
    sta ch_eof,x
    lda rd_cur_sa               ; si era el canal de lectura activo, soltarlo
    cmp iec_sa
    bne @sc_done
    lda #$00
    sta rd_cur_sa
    sta rd_state
@sc_done:
    jmp @cmdloop
@done:
    ; ATN liberado: devolver el control de DATA al hardware (ATNA=0) para que la
    ; asercion automatica vuelva a operar en el proximo ATN.
    lda VIA1_PB
    and #ATNA_CLR
    sta VIA1_PB
    ; si los comandos no eran para esta unidad (ni oyente ni emisora), soltar
    ; DATA: un dispositivo no direccionado no puede sujetar la linea, o el host
    ; creeria que hay un oyente (y no detectaria "dispositivo no presente").
    lda iec_state
    and #(ST_LISTEN | ST_TALK)
    bne @dir
    lda VIA1_PB
    and #DATA_OUT_CLR
    sta VIA1_PB
@dir:
    rts

; ----------------------------------------------------------------------------
;  iec_recv_byte: recibe un byte como listener (LSB primero) con deteccion de
;  EOI. Devuelve A=byte; fija iec_eoi y/o iec_abort segun corresponda.
; ----------------------------------------------------------------------------
iec_recv_byte:
    lda #$00
    sta iec_abort
@w_clkrel:
    lda VIA1_PB                 ; ATN y CLK de una sola lectura: el host suelta ATN y
    tax                         ; enseguida CLK al final de una orden, y con dos
    and #ATN_IN                 ; lecturas eso parecia el comienzo de otro byte
    cmp iec_atn_exp
    beq @check_clk
    jmp @abort
@check_clk:
    txa
    and #CLK_IN
    bne @w_clkrel
    ; listener listo: liberar DATA
    lda VIA1_PB
    and #DATA_OUT_CLR
    sta VIA1_PB

    lda #$00
    sta iec_byte
    sta iec_eoi

    ; primer bit con timeout (deteccion de EOI)
    ldx #EOI_TO
@eoi_wait:
    lda VIA1_PB
    and #CLK_IN
    bne @first_clk
    dex
    bne @eoi_wait
    ; timeout -> EOI
    lda #$FF
    sta iec_eoi
    lda VIA1_PB
    ora #DATA_OUT
    sta VIA1_PB
    ldx #EOI_PULSE
@eoi_pulse:
    dex
    bne @eoi_pulse
    lda VIA1_PB
    and #DATA_OUT_CLR
    sta VIA1_PB
@w_first:
    lda VIA1_PB
    and #ATN_IN
    cmp iec_atn_exp
    bne @abort
    lda VIA1_PB
    and #CLK_IN
    beq @w_first

@first_clk:
    ; el talker libera CLK cuando el dato es valido y lo asierta para preparar el
    ; siguiente bit. Por tanto se lee DATA en el flanco de CLK liberado, no asertado.
    ldx #8                  ; 8 bits, LSB primero
@bit:
@w_clk_rel:
    ldy #0
@w_cr:                      ; el C64 mantiene el dato valido solo ~20 us: este
    lda VIA1_PB             ; bucle no puede pasar de unos 13 ciclos
    and #CLK_IN
    beq @valid              ; CLK liberado (CLK_IN=0): dato valido
    dey
    bne @w_cr
    lda VIA1_PB             ; ~3 ms sin bit: mirar si el host cambio ATN
    and #ATN_IN
    cmp iec_atn_exp
    beq @w_clk_rel
    jmp @abort
@valid:
    lda VIA1_PB
    and #DATA_IN
    eor #DATA_IN
    lsr a
    ror iec_byte
@w_clk_ass:
    lda VIA1_PB
    and #CLK_IN
    bne @ass_ok             ; CLK asertado: siguiente bit (camino rapido, intacto)
    lda VIA1_PB             ; aun liberado: vigilar ATN durante la espera (el HW real
    and #ATN_IN             ; lo hace por IRQ). Un comando entrante aborta la recepcion
    cmp iec_atn_exp
    bne @abort
    beq @w_clk_ass
@ass_ok:
    dex
    bne @bit

    lda VIA1_PB
    ora #DATA_OUT
    sta VIA1_PB
    lda iec_byte
    rts

@abort:
    lda #$FF
    sta iec_abort
    rts

; ----------------------------------------------------------------------------
;  Codec GCR (Group Coded Recording), formato publico de la 1541.
;  Codificacion 4-a-5 bits: 4 bytes de datos <-> 5 bytes GCR. El flujo de 40
;  bits se construye MSB primero. Tablas al final (RODATA).
; ----------------------------------------------------------------------------
;  gcr_encode: lee 4 bytes en (gcr_src), escribe 5 bytes GCR en (gcr_dst).
gcr_encode:
    ldy #3                      ; los 8 codigos de 5 bits, en gcr_c0..gcr_c7
@codes:
    lda (gcr_src),y
    pha
    and #$0F
    tax
    lda gcr_enc_tab,x
    pha
    tya
    asl a
    tax
    pla
    sta gcr_c+1,x
    pla
    stx gcr_x
    lsr a
    lsr a
    lsr a
    lsr a
    tax
    lda gcr_enc_tab,x
    ldx gcr_x
    sta gcr_c,x
    dey
    bpl @codes
    ldy #0                      ; 00000111
    lda gcr_c+1
    lsr a
    lsr a
    sta gcr_x
    lda gcr_c
    asl a
    asl a
    asl a
    ora gcr_x
    sta (gcr_dst),y
    iny                         ; 11222223
    lda gcr_c+1
    asl a
    asl a
    asl a
    asl a
    asl a
    ora gcr_c+2
    asl a
    sta gcr_x
    lda gcr_c+3
    lsr a
    lsr a
    lsr a
    lsr a
    ora gcr_x
    sta (gcr_dst),y
    iny                         ; 33334444
    lda gcr_c+4
    lsr a                       ; C = bit bajo del codigo 4
    sta gcr_x
    lda #$00
    ror a
    sta gcr_c                   ; C -> bit 7, para el byte siguiente
    lda gcr_c+3
    asl a
    asl a
    asl a
    asl a
    ora gcr_x
    sta (gcr_dst),y
    iny                         ; 45555566
    lda gcr_c+6
    lsr a
    lsr a
    lsr a
    ora gcr_c
    sta gcr_x
    lda gcr_c+5
    asl a
    asl a
    ora gcr_x
    sta (gcr_dst),y
    iny                         ; 66677777
    lda gcr_c+6
    asl a
    asl a
    asl a
    asl a
    asl a
    ora gcr_c+7
    sta (gcr_dst),y
    rts

;  gcr_decode: lee 5 bytes GCR en (gcr_src), escribe 4 bytes en (gcr_dst).
gcr_decode:
    ldy #4
@load:
    lda (gcr_src),y
    sta gcr_o,y
    dey
    bpl @load
    iny
    lda gcr_o+0                 ; 00000111 11222223 33334444 45555566 66677777
    lsr a
    lsr a
    lsr a
    tax
    lda gcr_hi_tab,x
    sta gcr_x
    lda gcr_o+0
    and #$07
    sta gcr_code
    lda gcr_o+1
    asl a
    rol gcr_code
    asl a
    rol gcr_code
    ldx gcr_code
    lda gcr_dec_tab,x
    ora gcr_x
    sta (gcr_dst),y
    iny
    lda gcr_o+1
    lsr a
    and #$1F
    tax
    lda gcr_hi_tab,x
    sta gcr_x
    lda gcr_o+1
    lsr a                       ; C = bit alto del codigo 3
    lda gcr_o+2
    ror a
    lsr a
    lsr a
    lsr a
    tax
    lda gcr_dec_tab,x
    ora gcr_x
    sta (gcr_dst),y
    iny
    lda gcr_o+3
    asl a                       ; C = bit bajo del codigo 4
    lda gcr_o+2
    rol a
    and #$1F
    tax
    lda gcr_hi_tab,x
    sta gcr_x
    lda gcr_o+3
    lsr a
    lsr a
    and #$1F
    tax
    lda gcr_dec_tab,x
    ora gcr_x
    sta (gcr_dst),y
    iny
    lda gcr_o+3
    and #$03
    sta gcr_code
    lda gcr_o+4
    asl a
    rol gcr_code
    asl a
    rol gcr_code
    asl a
    rol gcr_code
    ldx gcr_code
    lda gcr_hi_tab,x
    sta gcr_x
    lda gcr_o+4
    and #$1F
    tax
    lda gcr_dec_tab,x
    ora gcr_x
    sta (gcr_dst),y
    rts

; ----------------------------------------------------------------------------
;  Controlador de disco (capa fisica, hardware VIA2).
;  Interfaz obligatoria del hardware: el byte-ready del cabezal esta cableado a la
;  entrada SO del 6502 (flag V), y el flujo GCR llega ya alineado por VIA2_PA. El
;  SYNC es VIA2_PB bit 7, activo en bajo. Verificable solo en VICE (py65 no emula
;  la VIA2 ni el flujo del disco).
; ----------------------------------------------------------------------------
;  disk_motor_on: enciende motor (bit 2) y LED (bit 3) y espera el arranque.
disk_motor_on:
    lda #$00
    sta idle_hi
    lda VIA2_PB
    tax
    ora #(MOTOR_BIT | LED_BIT)
    sta VIA2_PB
    txa
    and #MOTOR_BIT
    bne @spin                   ; ya giraba
    ldx #$00                    ; arranque: ~0,33 s hasta coger velocidad
@s1:
    ldy #$00
@s2:
    dey
    bne @s2
    dex
    bne @s1
@spin:
    rts

;  disk_wait_sync: espera el SYNC (VIA2_PB bit 7 = 0) con timeout de 16 bits.
;  Devuelve carry=0 si lo localizo, carry=1 si agoto el tiempo.
disk_wait_sync:
    ldx #$00
    ldy #$00
@w:
    bit VIA2_PB
    bpl @ok                 ; bit 7 = 0 -> SYNC
    iny
    bne @w
    inx
    bne @w
    sec                     ; timeout
    rts
@ok:
    clc
    rts

;  disk_read10: lee 10 bytes GCR del cabezal a RAW_BUF con el handshake SO.
disk_read10:
    ldy #$00
    clv
@rd:
    bvc @rd                 ; esperar byte listo (V = 1)
    clv
    lda VIA2_PA
    sta RAW_BUF,y
    iny
    cpy #10
    bne @rd
    rts

;  disk_read10b: igual que disk_read10 pero al segundo buffer RAW_BUF2.
disk_read10b:
    ldy #$00
    clv
@rd:
    bvc @rd
    clv
    lda VIA2_PA
    sta RAW_BUF2,y
    iny
    cpy #10
    bne @rd
    rts

;  disk_read_raw: prueba; motor, SYNC y lee RAW_LEN bytes crudos a RAW_BUF.
disk_read_raw:
    jsr disk_motor_on
    jsr disk_wait_sync
    bcc @go
    lda #$FF
    sta sync_error
    rts
@go:
    lda #$00
    sta sync_error
    ldy #$00
    clv
@rd:
    bvc @rd
    clv
    lda VIA2_PA
    sta RAW_BUF,y
    iny
    cpy #RAW_LEN
    bne @rd
    rts

;  disk_phys_test: prueba de extremo a extremo de la lectura fisica. Enciende el
;  motor, lee la cabecera y el bloque de datos del primer sector bajo el cabezal
;  (seguidos, sin decodificar en medio, como la 1541 real), y luego decodifica
;  ambos. Deja hdr_track/hdr_sector/hdr_error de la cabecera y la marca del bloque
;  en DATA_DEC_BUF+0 ($07 esperado). Solo para verificacion en VICE.
disk_phys_test:
    jsr disk_motor_on
    jsr disk_wait_sync          ; SYNC de la cabecera
    jsr disk_read10             ; cabecera -> RAW_BUF (sin decodificar aun)
    jsr disk_wait_sync          ; SYNC del bloque de datos (inmediato)
    jsr disk_read10b            ; bloque de datos -> RAW_BUF2
    lda #<RAW_BUF
    sta gcr_src
    lda #>RAW_BUF
    sta gcr_src+1
    jsr disk_read_header        ; -> hdr_track, hdr_sector, hdr_error
    lda #<RAW_BUF2
    sta gcr_src
    lda #>RAW_BUF2
    sta gcr_src+1
    lda #<DATA_DEC_BUF
    sta gcr_dst
    lda #>DATA_DEC_BUF
    sta gcr_dst+1
    jsr gcr_decode              ; DATA_DEC_BUF[0] = marca de datos
    rts

;  Stepper: los bits 0-1 de VIA2_PB forman un contador binario de 4 fases (manual
;  de servicio 1540/1541, STP0/STP1). Incrementar o decrementar ese contador mueve
;  el cabezal medio paso. Una pista son dos medios pasos (double-stepping: cabezal
;  de 48 tpi sobre mecanismo de 84 pistas). La direccion fisica de cada sentido se
;  determina por observacion en VICE. Se preservan los demas bits de PB.
disk_step_in:
    lda VIA2_PB
    tax
    and #STEP_MASK
    clc
    adc #1
    and #STEP_MASK              ; (fase + 1) mod 4
    sta gcr_tmp
    txa
    and #<(~STEP_MASK)          ; PB sin los bits de fase
    ora gcr_tmp
    sta VIA2_PB
    rts

disk_step_out:
    lda VIA2_PB
    tax
    and #STEP_MASK
    sec
    sbc #1
    and #STEP_MASK              ; (fase - 1) mod 4
    sta gcr_tmp
    txa
    and #<(~STEP_MASK)
    ora gcr_tmp
    sta VIA2_PB
    rts

;  disk_step_delay: retardo de asentamiento del cabezal tras un medio paso.
disk_step_delay:
    ldx #$10
@d1:
    ldy #$00
@d2:
    dey
    bne @d2
    dex
    bne @d1
    rts

;  disk_find_current_track: lee una cabecera bajo el cabezal y fija cur_track.
;  ff_known = $FF si la lectura dio una cabecera valida. Sin cabecera (disco
;  en blanco) la posicion no se conoce y ff_known queda a 0: disk_seek no
;  mueve el cabezal a ciegas hasta que una lectura valida lo situe.
disk_find_current_track:
    jsr disk_motor_on
    jsr disk_read_hdr_retry
    lda hdr_error
    beq @ok
    lda #$00
    sta ff_known
    rts
@ok:
    lda hdr_track
    sta cur_track
    lda #$FF
    sta ff_known
    rts

;  disk_read_hdr_retry: lee una cabecera valida reintentando hasta 24 veces. Tras
;  mover el cabezal la primera cabecera suele estar corrupta, asi que se reintenta
;  hasta que disk_read_header de hdr_error=$00 (o se agoten los intentos).
disk_read_hdr_retry:
    ldx #24
@try:
    txa
    pha
    jsr disk_wait_sync
    bcs @nosync         ; timeout: no hay SYNC, no leer (disk_read10 no tiene
                         ; limite de tiempo y se quedaria esperando para siempre)
    jsr disk_read10
    lda #<RAW_BUF
    sta gcr_src
    lda #>RAW_BUF
    sta gcr_src+1
    jsr disk_read_header
    jmp @chk
@nosync:
    lda #$FF
    sta hdr_error
@chk:
    pla
    tax
    lda hdr_error
    beq @ok
    dex
    bne @try
@ok:
    rts

;  disk_read_block_gcr: lee los 325 bytes GCR del bloque de datos a GCR_BLK con el
;  handshake SO. Se leen en dos tramos (256 + 69) para usar direccionamiento
;  absoluto indexado; la transicion entre tramos cuesta pocos ciclos, muy por
;  debajo del tiempo de un byte, asi que no se pierde ninguno.
disk_read_block_gcr:
    ldy #$00
    clv
@r1:
    bvc @r1
    clv
    lda VIA2_PA
    sta GCR_BLK,y
    iny
    bne @r1                     ; 256 bytes ($00..$FF)
    ldy #$00
@r2:
    bvc @r2
    clv
    lda VIA2_PA
    sta GCR_BLK+256,y
    iny
    cpy #(325-256)              ; 69 bytes restantes
    bne @r2
    rts

;  disk_find_sector_hw: con el cabezal ya en la pista (seek hecho), busca el sector
;  want_sector. Compara los bytes GCR crudos de cada cabecera con los de la buscada,
;  sin decodificar nada por el camino: con el hueco entre sectores no da tiempo, y
;  llegar tarde a la cabecera siguiente dejaba siempre fuera la mitad de los sectores
;  (el hueco largo del final de pista vuelve a sincronizar con el sector 0). El ID
;  sale de la ultima cabecera leida. Un bloque ilegible se reintenta en la vuelta
;  siguiente. fsec_error = $00 exito (256 datos en DATA_DEC_BUF+1), $FF fallo.
disk_find_sector_hw:
    inc dsk_gen                 ; DATA_DEC_BUF va a cambiar (canal de lectura)
    jsr disk_want_tpl
    lda #MAX_TRIES
    sta dsk_tries
@try:
    jsr disk_wait_sync          ; SYNC (de cabecera o de bloque de datos)
    bcs @fail
    jsr disk_read10             ; 10 bytes -> RAW_BUF
    ldx #5                      ; marca, csum, sector y pista (5 bytes GCR)
@cmp:
    lda RAW_BUF-1,x
    cmp HDR_TPL-1,x
    bne @next
    dex
    bne @cmp
    jsr disk_wait_sync          ; SYNC del bloque de datos
    bcs @fail
    jsr disk_read_block_gcr     ; bloque -> GCR_BLK
    lda #<GCR_BLK
    sta gcr_src
    lda #>GCR_BLK
    sta gcr_src+1
    jsr disk_read_data          ; -> DATA_DEC_BUF, data_error
    lda data_error
    bne @next
    lda #$00
    sta fsec_error
    rts
@next:
    dec dsk_tries
    bne @try
@fail:
    lda #$FF
    sta fsec_error
    rts

;  disk_want_tpl: HDR_TPL = cabecera GCR de want_track/want_sector, con el ID de la
;  ultima cabecera leida (HEADER_BUF)
disk_want_tpl:
    lda HEADER_BUF+5            ; id1
    sta want_id1
    lda HEADER_BUF+4            ; id2
    sta want_id2
    lda #<HDR_TPL
    sta gcr_dst
    lda #>HDR_TPL
    sta gcr_dst+1
    jmp disk_build_header

;  disk_read_sector_hw: lee el sector want_track/want_sector del disco fisico.
;  Posiciona el cabezal (seek) y busca el sector. Resultado: 256 bytes en
;  DATA_DEC_BUF+1, fsec_error = $00 exito / $FF fallo.
disk_read_sector_hw:
    jsr disk_find_current_track ; motor on + cur_track segun la cabecera bajo el cabezal
    jsr disk_seek               ; mover a want_track
    jsr disk_set_speed_zone     ; densidad de la pista destino (bitrate del controlador)
    jsr disk_find_sector_hw     ; localizar want_sector y leer su bloque
    rts

; ----------------------------------------------------------------------------
;  disk_write_block_gcr: escribe el bloque de datos en el disco. Asume que GCR_BLK
;  tiene los 325 bytes GCR ya codificados (disk_build_data con gcr_dst=GCR_BLK) y
;  que el cabezal esta posicionado en el header gap (justo tras la cabecera). Pone
;  la cabeza en modo escritura (PCR CB2=0) con el puerto A de la VIA2 como salida,
;  graba un SYNC de NSYNC bytes $FF y a continuacion los 325 bytes GCR, y vuelve a
;  modo lectura. La escritura es "in place" sobre el bloque de datos (no reescribe
;  la cabecera).
;
;  Sincronizacion (derivada del hardware, Nivel A, simetrica a la capa de lectura):
;  el byte-ready del controlador esta cableado a la entrada SO del 6502, asi que el
;  flag V es la unica forma de saber cuando el latch de salida admite el siguiente
;  byte, igual que en lectura es la unica forma de saber que hay byte disponible.
;  La ventana entre el flanco de byte-ready y el inicio de la serializacion del
;  byte siguiente es de pocos ciclos: no cabe un LDA dentro de ella. Por eso el
;  byte se deja precargado en A ANTES de esperar el flanco, y tras el flanco solo
;  resta CLV + STA. Es el reflejo del patron de lectura (alli CLV/BVC/LDA, aqui
;  LDA/BVC/CLV/STA). Por el mismo presupuesto de ciclos, el recorrido del buffer
;  usa direccionamiento indexado simple en tramos que no cruzan pagina; GCR_BLK
;  ocupa 325 bytes (mas de una pagina), de modo que se recorre como dos tramos
;  contiguos: el primero hasta el fin de pagina, el segundo el resto.
; ----------------------------------------------------------------------------
.proc disk_write_block_gcr
    lda #$FF
    sta VIA2_DDRA               ; puerto A = salida hacia el cabezal
    lda #PCR_WRITE
    sta VIA2_PCR                ; cabeza en escritura (PCR antes de cargar el latch)
    lda #$FF
    sta VIA2_PA                 ; latch = $FF, que sirve de marca SYNC
    clv
    ldx #NSYNC                  ; el latch queda en $FF: solo contamos los byte-ready
sync_loop:
    bvc sync_loop
    clv
    dex
    bne sync_loop
    ; recorrido del buffer GCR en dos tramos contiguos, con el byte precargado.
    ldy #$00                    ; tramo 1: GCR_BLK[0..255]
tramo1:
    lda GCR_BLK,y               ; byte siguiente listo en A
    bvc *                       ; bloquear hasta que el controlador pida byte
    clv                         ; consumir el flanco
    sta VIA2_PA                 ; entregar el byte dentro de la ventana
    iny
    bne tramo1
    ldy #$00                    ; tramo 2: GCR_BLK[256..324] (325-256 = 69 bytes)
tramo2:
    lda GCR_BLK+256,y
    bvc *
    clv
    sta VIA2_PA
    iny
    cpy #(325-256)
    bne tramo2
    bvc *                       ; primer byte-ready: empieza a salir el ultimo byte
    clv
    bvc *                       ; segundo byte-ready: el ultimo byte ya salio entero
    clv
    lda #PCR_READ
    sta VIA2_PCR                ; restaurar modo lectura sin demora intermedia
    lda #$00
    sta VIA2_DDRA               ; puerto A = entrada
    rts
.endproc

; ----------------------------------------------------------------------------
;  disk_write_sector_hw: escribe el bloque want_track/want_sector. Asume GCR_BLK
;  ya codificado (disk_build_data con gcr_dst=GCR_BLK). Posiciona el cabezal, lee
;  una cabecera para capturar los ID del disco, genera la plantilla GCR de la
;  cabecera buscada y localiza el sector comparando los 5 primeros bytes GCR en
;  crudo (sin decodificar: decodificar perderia la posicion antes del gap). Al
;  encontrarlo salta el header gap y graba el bloque. fsec_error = $00 / $FF.
; ----------------------------------------------------------------------------
disk_write_sector_hw:
    jsr disk_find_current_track
    jsr disk_seek
    jsr disk_set_speed_zone     ; bitrate segun la zona de want_track (clave al escribir)
    ; 1) plantilla GCR de la cabecera buscada (el ID, de la ultima cabecera leida)
    jsr disk_want_tpl
    ; 2) localizar la cabecera de want_sector comparando GCR crudo
    lda #MAX_TRIES
    sta dsk_tries
@try:
    jsr disk_wait_sync
    bcs @fail
    jsr disk_read10             ; 10 bytes GCR -> RAW_BUF
    ldx #5                      ; comparar marca, csum, sector, track (5 bytes GCR)
@cmp:
    lda RAW_BUF-1,x
    cmp HDR_TPL-1,x
    bne @next
    dex
    bne @cmp
    ; coincide: saltar el header gap y escribir (seguimos en modo lectura)
    ldx #WGAP_BYTES
@gap:
    bvc @gap
    clv
    dex
    bne @gap
    jsr disk_write_block_gcr
    lda #$00
    sta fsec_error
    rts
@next:
    dec dsk_tries
    bne @try
@fail:
    lda #$FF
    sta fsec_error
    rts

; ----------------------------------------------------------------------------
;  Formateo fisico de pista (Nivel A: formato publicado del 1541).
;
;  Cada sector, en el orden en que lo escribe la unidad (descripcion publica
;  del formato 1541: sync de cabecera, cabecera GCR, gap, sync de datos,
;  bloque de datos GCR, gap de cola):
;    sync   5 x $FF         40 bits de 1
;    header 10 bytes GCR    08, chk, sector, pista, id2, id1, 0F, 0F
;    gap    9 x $55         gap de cabecera
;    sync   5 x $FF
;    data   325 bytes GCR   07, 256 datos (a cero), chk, 00, 00
;    gap    G x $55         gap de cola (G depende de la zona)
;  Tras el ultimo sector se completa la pista con $55 hasta el tamano de la
;  zona en bytes (pistas 1-17: 7692, 18-24: 7142, 25-30: 6666, 31-35: 6250;
;  sectores por pista 21/19/18/17), el mismo reparto que usa un .g64 de 1541.
;
;  La pista se graba de un tiron con el handshake SO, como
;  disk_write_block_gcr. El latch del puerto A repite el ultimo byte si el
;  CPU se retrasa; por eso los tramos empiezan o acaban en $FF o $55, donde
;  una repeticion alarga un sync o un gap y nunca rompe un bloque. Cabeceras
;  y bloque de datos se calculan antes de empezar para no cortar el flujo.
;  Cada byte consume exactamente un flanco de byte-ready (se deja el byte en
;  el latch y se espera el flanco que lo carga).
; ----------------------------------------------------------------------------

;  disk_wp_check: C=1 si el disco esta protegido contra escritura. VIA2 PB4
;  es el sensor (documentacion de hardware de la 1541): 0 con la pestaña de
;  proteccion puesta, 1 si se puede escribir.
disk_wp_check:
    lda VIA2_PB
    and #%00010000
    beq @wp
    clc
    rts
@wp:
    sec
    rts

;  disk_format_zone: ff_zone = zona de velocidad de want_track (0..3).
disk_format_zone:
    lda want_track
    ldx #0
    cmp #31
    bcs @z
    ldx #1
    cmp #25
    bcs @z
    ldx #2
    cmp #18
    bcs @z
    ldx #3
@z:
    stx ff_zone
    rts

;  disk_format_setup: cabeceras de los sectores de la pista en DIR_BUF (10
;  bytes por sector) y bloque de datos a cero codificado en GCR_BLK.
disk_format_setup:
    inc dsk_gen                 ; DATA_DEC_BUF (compartido con GCR_BLK) cambia
    jsr disk_format_zone
    ldx ff_zone
    lda ff_nsec_tab,x
    sta ff_nsec
    lda ff_gap_tab,x
    sta ff_gap
    lda ff_rem_tab,x
    sta ff_rem
    ldx #$00
    lda #$00
@z:
    sta DATA_DEC_BUF+1,x
    inx
    bne @z
    lda #<GCR_BLK
    sta gcr_dst
    lda #>GCR_BLK
    sta gcr_dst+1
    jsr disk_build_data
    lda #<DIR_BUF
    sta gcr_dst
    lda #>DIR_BUF
    sta gcr_dst+1
    lda #$00
    sta ff_sec
@hdr:
    lda ff_sec
    sta want_sector
    jsr disk_build_header
    lda gcr_dst
    clc
    adc #5                      ; disk_build_header deja gcr_dst en +5 (mitad
    sta gcr_dst                 ; derecha); +5 mas = siguiente entrada de 10
    bcc @nc
    inc gcr_dst+1
@nc:
    inc ff_sec
    lda ff_sec
    cmp ff_nsec
    bne @hdr
    lda #$00
    sta ff_sec                  ; el bucle de cabeceras deja ff_sec==ff_nsec:
    sta ff_hidx                 ; el de escritura empieza a contar de cero
    rts

;  disk_format_track: graba la pista want_track completa (cabeceras con
;  want_id1/2 y datos a cero). Incluye motor, seek y zona. fsec_error=0 ok.
disk_format_track:
    jsr disk_motor_on
    jsr disk_seek
    jsr disk_set_speed_zone
    jsr disk_format_setup
    lda #$FF
    sta VIA2_DDRA
    lda #PCR_WRITE
    sta VIA2_PCR
    lda #$FF
    sta VIA2_PA
    clv
    ldx #FF_SYNC0-1             ; el primer byte de la cabecera espera un flanco
                                ; mas y completa los FF_SYNC0 bytes de SYNC
@sync0:
    bvc @sync0
    clv
    dex
    bne @sync0
@sec:
    ldy ff_hidx
    ldx #10
@hloop:
    lda DIR_BUF,y
@hwait:
    bvc @hwait
    clv
    sta VIA2_PA
    nop                         ; 2 NOPs: 23+3k cycles, el mismo residuo que
    nop                         ; el bucle de datos (17+3k) para engancharse
    iny                         ; al relevo de 26 ciclos del registro de salida
    dex
    bne @hloop
    sty ff_hidx
    ldx #9
@g1:
    lda #$55
@g1w:
    bvc @g1w
    clv
    sta VIA2_PA
    dex
    bne @g1
    ldx #NSYNC
@s2:
    lda #$FF
@s2w:
    bvc @s2w
    clv
    sta VIA2_PA
    dex
    bne @s2
    ldy #$00
@d1:
    lda GCR_BLK,y
@w1:
    bvc @w1
    clv
    sta VIA2_PA
    iny
    bne @d1
    ldy #$00
@d2:
    lda GCR_BLK+256,y
@w2:
    bvc @w2
    clv
    sta VIA2_PA
    iny
    cpy #(325-256)
    bne @d2
    inc ff_sec
    ldx ff_gap
@g3:
    lda #$55
@g3w:
    bvc @g3w
    clv
    sta VIA2_PA
    dex
    bne @g3
    lda ff_sec
    cmp ff_nsec
    beq @tail
    ldx #NSYNC
@s3:
    lda #$FF
@s3w:
    bvc @s3w
    clv
    sta VIA2_PA
    dex
    bne @s3
    jmp @sec
@tail:
    ldx ff_rem
@r:
    lda #$55
@rw:
    bvc @rw
    clv
    sta VIA2_PA
    dex
    bne @r
    bvc *
    clv
    lda #PCR_READ
    sta VIA2_PCR
    lda #$00
    sta VIA2_DDRA
    lda #$00
    sta fsec_error
    rts

;  disk_home: lleva el cabezal a la pista 1 empujando hacia fuera contra el
;  tope mecanico. La 1541 no tiene sensor de pista: el tope y el numero de
;  medios pasos (100, con la fase de parada que deja la VIA2) dejan el
;  cabezal en la pista 1 con la fase alineada. cur_track=1, ff_known=1.
disk_home:
    jsr disk_motor_on
    lda #50                     ; 50 pares de medios pasos (el contador va en
    sta ff_sec                  ; RAM: disk_step_out y disk_step_delay usan X/Y)
@h:
    jsr disk_step_out
    jsr disk_step_delay
    jsr disk_step_out
    jsr disk_step_delay
    dec ff_sec
    bne @h
    ; El empuje contra el tope deja la fase electrica del stepper (PB0-1)
    ; desfasada respecto al rotor, que descansa en el detent de la pista 1
    ; (fase 0). Sin alinear, los primeros medios pasos hacia dentro se
    ; pierden y el cabezal queda una pista por detras de cur_track.
    lda VIA2_PB
    and #<(~STEP_MASK)
    sta VIA2_PB
    lda #1
    sta cur_track
    sta want_track
    lda #$FF
    sta ff_known
    rts

;  disk_format_all: formatea las 35 pistas (1..35) en orden. cur_track=35.
disk_format_all:
    lda #$00
    sta fsec_error              ; un error anterior (p.ej. de un SAVE) no cuenta
    jsr disk_home
    lda #1
    sta want_track
@trk:
    jsr disk_format_track
    lda fsec_error
    bne @fail
    lda want_track
    cmp #35
    beq @done
    inc want_track
    jmp @trk
@done:
    lda #$00
    sta fsec_error
    rts
@fail:
    lda #$FF
    sta fsec_error
    rts

; ----------------------------------------------------------------------------
;  Orquestador de SAVE: graba un fichero PRG a partir del flujo de bytes del bus.
;  Por la estrechez de RAM (GCR_BLK solapa BAM_BUF) la BAM se relee de 18/0 y se
;  reescribe en cada asignacion, en vez de mantenerse en RAM. El sector en
;  construccion vive en SAVE_BUF; al llenarse o al cerrar se codifica
;  (disk_build_data) y se graba (disk_write_sector_hw).
; ----------------------------------------------------------------------------
;  save_write_dec_to: codifica DATA_DEC_BUF y lo graba en want_track/want_sector.
save_write_dec_to:
    inc dsk_gen                 ; DATA_DEC_BUF lo ha rellenado quien escribe
    lda #<GCR_BLK
    sta gcr_dst
    lda #>GCR_BLK
    sta gcr_dst+1
    jsr disk_build_data
    jsr disk_write_sector_hw
    rts

;  save_alloc_block: lee la BAM (18/0), asigna el primer bloque libre desde la
;  pista 1 y reescribe la BAM. Devuelve alloc_track/sector y alloc_ok.
;  save_bam_load: lee la BAM (18/0) a BAM_BUF una sola vez al iniciar el SAVE.
save_bam_load:
    lda save_active             ; con una escritura en curso manda la BAM de la RAM
    beq @rd                     ; (la del disco no tiene aun sus bloques)
    lda #$00
    sta fsec_error
    rts
@rd:
    lda #18
    sta want_track
    lda #0
    sta want_sector
    jsr disk_read_sector_hw     ; BAM -> DATA_DEC_BUF+1..+256
    ldx #$00
@cp:
    lda DATA_DEC_BUF+1,x
    sta BAM_BUF,x
    inx
    cpx #BAM_LEN
    bne @cp
    rts

;  save_bam_flush: graba la BAM (BAM_BUF) en 18/0 una sola vez al cerrar el SAVE.
;  GCR_BLK ya no solapa BAM_BUF, asi que la BAM puede vivir en RAM todo el SAVE.
save_bam_flush:
    ldx #$00
@cp:
    lda BAM_BUF,x
    sta DATA_DEC_BUF+1,x
    inx
    cpx #BAM_LEN
    bne @cp
    lda #$00                    ; el resto del sector BAM es cero
@zt:
    sta DATA_DEC_BUF+1,x
    inx
    bne @zt
    lda #18
    sta want_track
    lda #0
    sta want_sector
    jsr save_write_dec_to
    rts

;  save_alloc_block: asigna el bloque que sigue al que se esta escribiendo, sobre la
;  BAM que ya esta en RAM (no toca el disco). Devuelve alloc_track/sector y alloc_ok.
save_alloc_block:
    lda save_cur_track
    sta alloc_track
    lda save_cur_sector
    sta alloc_sector
    jmp bam_alloc_near

;  save_write_cur: graba SAVE_BUF (256 bytes) en save_cur_track/sector.
save_write_cur:
    ldx #$00
@cp:
    lda SAVE_BUF,x
    sta DATA_DEC_BUF+1,x
    inx
    bne @cp
    lda save_cur_track
    sta want_track
    lda save_cur_sector
    sta want_sector
    jsr save_write_dec_to
    rts

;  file_save_open: inicia un SAVE. NAME_BUF debe tener el nombre. save_err = $FF
;  si no se pudo asignar el primer bloque (disco lleno).
file_save_open:
    lda #$00
    sta save_blocks_lo
    sta save_blocks_hi
    sta save_err
    sta save_active
    sta save_append
    jsr disk_wp_check           ; disco protegido -> 26 WRITE PROTECT ON
    bcc @wpok
    lda #26
    jsr set_error
    jsr status_set
    lda #$FF
    sta save_err
    rts
@wpok:
    jsr name_has_wild           ; un nombre con comodines no se puede grabar
    beq @namok
    lda #33
    bne @refuse                 ; siempre
@namok:
    jsr dir_find_chain          ; ya existe? (DIR_BUF = SAVE_BUF, aun sin datos)
    lda dir_found
    beq @new
    lda open_repl               ; "@nombre": se reemplaza al cerrar
    bne @rdok
    lda #63                     ; FILE EXISTS: no se graba
    bne @refuse                 ; siempre
@new:
    lda fsec_error              ; directorio ilegible
    beq @rdok
    lda #21
    jsr set_rw_error
    jmp @refuse2
@rdok:
    jsr save_bam_load           ; BAM a RAM una sola vez
    lda fsec_error
    beq @bamok
    lda #21
    jsr set_rw_error
    jmp @refuse2
@bamok:
    jsr bam_alloc_first
    lda alloc_ok
    beq @full
    lda alloc_track
    sta save_cur_track
    sta save_first_track
    lda alloc_sector
    sta save_cur_sector
    sta save_first_sector
    inc save_blocks_lo
    lda #2
    sta save_idx
    lda #$FF
    sta save_active
    rts
@full:
    lda #72                     ; DISK FULL
@refuse:
    jsr set_error
@refuse2:
    jsr status_set
    lda #$FF
    sta save_err
    lda #$00
    sta save_active
    rts

;  file_save_byte: anade el byte en A al sector en construccion. Al llenarlo (256)
;  asigna el siguiente bloque, fija el enlace y graba el sector actual. Sin un
;  SAVE activo (rechazado o disco lleno a mitad) los bytes se descartan.
file_save_byte:
    ldx save_active
    beq @ret
    ldx save_idx
    sta SAVE_BUF,x
    inc save_idx
    bne @ret
    jsr save_alloc_block
    lda alloc_ok
    bne @ok
    lda #72                     ; disco lleno a mitad: se abandona el SAVE. La BAM
    jsr set_error               ; del disco no se toca, asi que los bloques ya
    jsr status_set              ; escritos siguen libres en ella (sin perdidas).
    lda #$FF
    sta save_err
    lda #$00
    sta save_active
    rts
@ok:
    lda alloc_track
    sta SAVE_BUF+0
    lda alloc_sector
    sta SAVE_BUF+1
    jsr save_write_cur
    lda alloc_track
    sta save_cur_track
    lda alloc_sector
    sta save_cur_sector
    inc save_blocks_lo
    bne @noc
    inc save_blocks_hi
@noc:
    lda #2
    sta save_idx
@ret:
    rts

;  dir_alloc_sector: asigna un sector libre en la PISTA 18 para el directorio, tres
;  mas alla del sector en curso (dir_chain_sector), sobre la BAM que ya esta en RAM.
;  Devuelve alloc_sector y alloc_ok.
dir_alloc_sector:
    lda #18
    sta bam_track
    lda #40
    sta alloc_ok
    jsr bam_free_on_track
    beq @full
    lda dir_chain_sector
    sta alloc_sector
    lda #3
    jmp bam_step
@full:
    lda #$00
    sta alloc_ok
    rts

;  dir_find_chain: recorre la cadena de sectores de directorio (18/1, enlace, ...)
;  buscando el nombre en NAME_BUF. dir_found = $FF con dir_ftype/track/sector/blocks.
dir_find_chain:
    lda #18
    sta dir_chain_track
    lda #1
    sta dir_chain_sector
@loop:
    lda dir_chain_track
    sta want_track
    lda dir_chain_sector
    sta want_sector
    jsr disk_read_sector_hw
    lda fsec_error
    bne @notfound
    ldy #$00
@cp:
    lda DATA_DEC_BUF+1,y
    sta DIR_BUF,y
    iny
    bne @cp
    jsr dir_get_link            ; enlace antes de buscar (dir_find_in_buf no lo toca)
    jsr dir_find_in_buf
    lda dir_found
    bne @done
    lda dir_link_track
    beq @notfound               ; fin de la cadena
    sta dir_chain_track
    lda dir_link_sector
    sta dir_chain_sector
    jmp @loop
@notfound:
    lda #$00
    sta dir_found
@done:
    rts

;  dir_add_chain: recorre la cadena buscando un slot libre y escribe la entrada
;  (dir_ftype/track/sector/blocks + NAME_BUF). Si la cadena esta llena, asigna y
;  enlaza un nuevo sector de directorio en la pista 18.
dir_add_chain:
    lda #18
    sta dir_chain_track
    lda #1
    sta dir_chain_sector
@loop:
    lda dir_chain_track
    sta want_track
    lda dir_chain_sector
    sta want_sector
    jsr disk_read_sector_hw
    ldy #$00
@cp:
    lda DATA_DEC_BUF+1,y
    sta DIR_BUF,y
    iny
    bne @cp
    jsr dir_get_link
    jsr dir_make_entry
    lda dir_found
    bne @write                  ; slot libre encontrado en este sector
    lda dir_link_track
    beq @extend                 ; fin de cadena: hay que extender
    sta dir_chain_track
    lda dir_link_sector
    sta dir_chain_sector
    jmp @loop
@write:
    ldx #$00
@wcp:
    lda DIR_BUF,x
    sta DATA_DEC_BUF+1,x
    inx
    bne @wcp
    lda dir_chain_track
    sta want_track
    lda dir_chain_sector
    sta want_sector
    jsr save_write_dec_to
    rts
@extend:
    jsr dir_alloc_sector        ; nuevo sector en la pista 18
    lda alloc_ok
    bne @ext_ok
    rts                         ; directorio lleno (dir_found = 0)
@ext_ok:
    lda #18                     ; enlazar el sector actual al nuevo y reescribirlo
    sta DIR_BUF+0
    lda alloc_sector
    sta DIR_BUF+1
    ldx #$00
@ecp:
    lda DIR_BUF,x
    sta DATA_DEC_BUF+1,x
    inx
    bne @ecp
    lda dir_chain_track
    sta want_track
    lda dir_chain_sector
    sta want_sector
    jsr save_write_dec_to
    lda #$00                    ; nuevo sector de directorio: limpiar
    tax
@zcp:
    sta DIR_BUF,x
    inx
    bne @zcp
    lda #$00                    ; enlace: ultimo sector (track 0)
    sta DIR_BUF+0
    lda #$FF
    sta DIR_BUF+1
    jsr dir_make_entry          ; crea la entrada en el slot 0 del nuevo sector
    ldx #$00
@ncp:
    lda DIR_BUF,x
    sta DATA_DEC_BUF+1,x
    inx
    bne @ncp
    lda #18
    sta want_track
    lda alloc_sector
    sta want_sector
    jsr save_write_dec_to
    rts

;  file_save_close: graba el ultimo sector (parcial) y crea la entrada de
;  directorio recorriendo/extendiendo la cadena de sectores de directorio.
file_save_close:
    jsr rel_sync
    lda save_active
    bne @go
    rts
@go:
    ldx #15                     ; NAME_BUF pudo cambiar al abrir otros canales:
@rname:
    lda save_name,x             ; el nombre de este SAVE viaja en save_name
    sta NAME_BUF,x
    dex
    bpl @rname
    lda #$00                    ; ultimo bloque: enlace track = 0
    sta SAVE_BUF+0
    lda save_idx                ; byte 1 = offset del ultimo byte util (save_idx-1)
    sec
    sbc #1
    sta SAVE_BUF+1
    jsr save_write_cur
    lda save_append
    beq @new_entry
    jsr dir_find_chain          ; anadir: actualizar el tamano de la entrada
    lda dir_found
    beq @flush
    lda dir_slot
    clc
    adc #30
    tax
    lda save_blocks_lo
    sta DIR_BUF,x
    lda save_blocks_hi
    sta DIR_BUF+1,x
    jsr dir_write_cur
    jmp @flush
@new_entry:
    lda open_repl               ; reemplazo: borrar antes la version anterior (su
    beq @norepl                 ; cadena vuelve a la BAM en RAM y su entrada queda
    lda #$00                    ; libre para la nueva)
    sta walk_mode
    sta scr_count
    jsr dir_walk
@norepl:
    lda save_ftype
    sta dir_ftype
    lda save_first_track
    sta dir_track
    lda save_first_sector
    sta dir_sector
    lda save_blocks_lo
    sta dir_blocks_lo
    lda save_blocks_hi
    sta dir_blocks_hi
    jsr dir_add_chain           ; entrada en la cadena (extiende si esta llena)
    lda save_ftype
    cmp #FTYPE_PRG_CLOSED
    bne @flush
    jsr last_set
@flush:
    jsr save_bam_flush          ; graba la BAM a disco una sola vez
    lda #$00
    sta save_active
    sta save_append
    lda fsec_error
    beq @ok
    lda #25                     ; fallo al grabar la BAM
    jsr set_rw_error
    jmp status_set
@ok:
    jmp status_ok

;  disk_set_speed_zone: fija el bitrate (bits 5-6 de VIA2_PB) segun la zona de
;  velocidad de want_track. Pistas 1-17 zona 3 ($60), 18-24 zona 2 ($40), 25-30
;  zona 1 ($20), 31+ zona 0 ($00). Imprescindible para escribir: en escritura los
;  bits se generan a esta velocidad y deben casar con la densidad de la pista.
disk_set_speed_zone:
    lda want_track
    cmp #31
    bcs @z0
    cmp #25
    bcs @z1
    cmp #18
    bcs @z2
    ldx #$60                    ; zona 3 (pistas 1-17)
    bne @set
@z2:
    ldx #$40                    ; zona 2 (18-24)
    bne @set
@z1:
    ldx #$20                    ; zona 1 (25-30)
    bne @set
@z0:
    ldx #$00                    ; zona 0 (31+)
@set:
    lda VIA2_PB
    and #<(~ZONE_MASK)          ; limpiar bits 5-6
    sta VIA2_PB
    txa
    ora VIA2_PB                 ; aplicar los bits de la zona
    sta VIA2_PB
    rts

;  disk_seek: mueve el cabezal de cur_track a want_track por conteo de pasos (dos
;  medios pasos por pista). disk_step_in incrementa la pista, disk_step_out la
;  decrementa (verificado en VICE). Requiere cur_track ya inicializado.
disk_seek:
    lda ff_known
    beq @done                   ; posicion desconocida: no moverse a ciegas
@loop:
    lda want_track
    cmp cur_track
    beq @done
    bcc @out                    ; want_track < cur_track -> hacia afuera
    jsr disk_step_in            ; want_track > cur_track -> hacia adentro
    jsr disk_step_delay
    jsr disk_step_in
    jsr disk_step_delay
    inc cur_track
    jmp @loop
@out:
    jsr disk_step_out
    jsr disk_step_delay
    jsr disk_step_out
    jsr disk_step_delay
    dec cur_track
    jmp @loop
@done:
    rts

;  disk_seek_test: lee la pista actual, hace seek hacia adentro (pista 24) y luego
;  hacia afuera (pista 17), confirmando cada destino leyendo la cabecera. Deja la
;  pista intermedia en want_sector y la final en hdr_track. Solo VICE.
disk_seek_test:
    jsr disk_find_current_track ; cur_track = pista bajo el cabezal
    lda #24
    sta want_track              ; objetivo lejano hacia adentro
    jsr disk_seek
    jsr disk_read_hdr_retry     ; hdr_track tras el primer seek
    lda hdr_track
    sta want_sector             ; observable: pista intermedia (deberia ser 24)
    sta cur_track               ; resincronizar con la realidad
    lda #17
    sta want_track              ; objetivo hacia afuera
    jsr disk_seek
    jsr disk_read_hdr_retry     ; hdr_track tras el segundo seek (deberia ser 17)
    rts

;  disk_sector_test: lee el sector de directorio 18/1 del disco fisico (seek +
;  busqueda + bloque de datos). Deja fsec_error y los 256 datos en DATA_DEC_BUF+1.
;  Solo verificacion en VICE (ensamblar con -D SECTOR_TEST).
disk_sector_test:
    lda #18
    sta want_track
    lda #1
    sta want_sector
    jsr disk_read_sector_hw
    rts

;  disk_write_test: escribe un patron conocido (byte i = i) en el sector 20/0 del
;  disco fisico y lo relee en la misma sesion. Tras ejecutarse, DATA_DEC_BUF+1
;  debe contener 00 01 02 ... FF si la escritura y la relectura fueron correctas.
;  Solo verificacion en VICE (ensamblar con -D WRITE_TEST).
disk_write_test:
    ldx #$00
@fill:
    txa
    sta DATA_DEC_BUF+1,x
    inx
    bne @fill
    lda #<GCR_BLK               ; destino de la codificacion GCR
    sta gcr_dst
    lda #>GCR_BLK
    sta gcr_dst+1
    jsr disk_build_data         ; DATA_DEC_BUF -> 325 bytes GCR en GCR_BLK
    lda #20
    sta want_track
    lda #0
    sta want_sector
    jsr disk_write_sector_hw
    lda #20                     ; releer el mismo sector para verificar
    sta want_track
    lda #0
    sta want_sector
    jsr disk_read_sector_hw
    rts

;  disk_savetest: graba un fichero PRG "TEST" de 302 bytes (2 de carga $1000 + 300
;  de patron byte i = i & $FF) usando el orquestador de SAVE. Fuerza dos sectores
;  (254 + 48). Solo verificacion en VICE (ensamblar con -D SAVE_TEST).
disk_savetest:
    ldx #$00
@nm:
    lda savetest_name,x
    sta NAME_BUF,x
    inx
    cpx #16
    bne @nm
    jsr file_save_open
    lda save_err
    bne @done
    lda #$00                    ; direccion de carga $1000 (low, high)
    jsr file_save_byte
    lda #$10
    jsr file_save_byte
    lda #$00
    sta savetmp
    sta savetmp+1
@loop:
    lda savetmp
    jsr file_save_byte
    lda save_err
    bne @done
    inc savetmp
    bne @nc
    inc savetmp+1
@nc:
    lda savetmp+1
    cmp #>300
    bne @loop
    lda savetmp
    cmp #<300
    bne @loop
    jsr file_save_close
@done:
    rts

savetest_name:
    .byte 'T','E','S','T',$A0,$A0,$A0,$A0,$A0,$A0,$A0,$A0,$A0,$A0,$A0,$A0

;  disk_adjtest: escribe un patron (byte i = i) en 1/5 (zona 3) y lo relee, para
;  comprobar la escritura en una zona distinta de la pista 20 (zona 2).
disk_adjtest:
    ldx #$00
@f:
    txa
    sta DATA_DEC_BUF+1,x
    inx
    bne @f
    lda #<GCR_BLK
    sta gcr_dst
    lda #>GCR_BLK
    sta gcr_dst+1
    jsr disk_build_data
    lda #1
    sta want_track
    lda #5
    sta want_sector
    jsr disk_write_sector_hw
    lda #1
    sta want_track
    lda #5
    sta want_sector
    jsr disk_read_sector_hw
    rts

;  disk_multitest: graba 10 ficheros "F0".."F9" de 4 bytes (carga $1000 + dos bytes
;  con el indice). Al pasar de 8 fuerza el encadenamiento de un segundo sector de
;  directorio. Solo verificacion en VICE (ensamblar con -D MULTI_TEST).
disk_multitest:
    lda #$00
    sta savetmp                 ; indice de fichero 0..9
@floop:
    lda #'F'
    sta NAME_BUF+0
    lda savetmp
    clc
    adc #'0'
    sta NAME_BUF+1
    ldx #2
@pad:
    lda #$A0
    sta NAME_BUF,x
    inx
    cpx #16
    bne @pad
    jsr file_save_open
    lda save_err
    bne @done
    lda #$00                    ; carga $1000
    jsr file_save_byte
    lda #$10
    jsr file_save_byte
    lda savetmp                 ; dos bytes de datos = indice
    jsr file_save_byte
    lda savetmp
    jsr file_save_byte
    jsr file_save_close
    inc savetmp
    lda savetmp
    cmp #10
    bne @floop
@done:
    rts

; ----------------------------------------------------------------------------
;  Controlador de disco (capa logica, sin timing).
;  La pista se modela como bytes; el SYNC son bytes $FF. El alineamiento de bits
;  del SYNC real lo resuelve el hardware (VIA2) y pertenece a la capa de IRQ.
; ----------------------------------------------------------------------------
;  disk_find_sync: avanza gcr_src hasta el primer byte tras un SYNC de al menos
;  SYNC_MIN bytes $FF. Escanea hasta MAX_SCAN bytes (puntero de 16 bits, cruza
;  bloques de datos largos). sync_error = $00 ok, $FF fallo.
disk_find_sync:
    lda #$00
    sta sync_error
    ldx #$00                ; contador de $FF consecutivos
    lda #<MAX_SCAN
    sta scan_cnt
    lda #>MAX_SCAN
    sta scan_cnt+1
@loop:
    ldy #$00
    lda (gcr_src),y
    cmp #$FF
    beq @isff
    cpx #SYNC_MIN
    bcs @found              ; ya habia SYNC: gcr_src apunta al bloque
    ldx #$00
    jmp @next
@isff:
    inx
@next:
    inc gcr_src
    bne @declim
    inc gcr_src+1
@declim:
    lda scan_cnt
    bne @lo
    dec scan_cnt+1
@lo:
    dec scan_cnt
    lda scan_cnt
    ora scan_cnt+1
    bne @loop
    lda #$FF                ; limite agotado
    sta sync_error
@found:
    rts

;  disk_read_header: decodifica la cabecera (10 bytes GCR en gcr_src) a 8 bytes
;  en HEADER_BUF, valida marca y checksum, extrae track/sector.
;  hdr_error = $00 valida, $FF invalida.
disk_read_header:
    lda #<HEADER_BUF
    sta gcr_dst
    lda #>HEADER_BUF
    sta gcr_dst+1
    jsr gcr_decode          ; bytes 0..3: marca, csum, sector, track
    jsr disk_adv_src5
    jsr disk_adv_dst4
    jsr gcr_decode          ; bytes 4..7: id2, id1, relleno, relleno

    lda HEADER_BUF+0
    cmp #HDR_MARK
    bne @bad
    ; checksum = sector EOR track EOR id2 EOR id1
    lda HEADER_BUF+2
    eor HEADER_BUF+3
    eor HEADER_BUF+4
    eor HEADER_BUF+5
    cmp HEADER_BUF+1
    bne @bad
    lda HEADER_BUF+3
    sta hdr_track
    lda HEADER_BUF+2
    sta hdr_sector
    lda #$00
    sta hdr_error
    rts
@bad:
    lda #$FF
    sta hdr_error
    rts

;  disk_read_data: decodifica el bloque de datos (325 bytes GCR en gcr_src) a
;  260 bytes en DATA_DEC_BUF, valida marca $07 y checksum. Los 256 bytes utiles
;  quedan en DATA_DEC_BUF+1. data_error = $00 valido, $FF invalido.
disk_read_data:
    lda #<DATA_DEC_BUF
    sta gcr_dst
    lda #>DATA_DEC_BUF
    sta gcr_dst+1
    lda #65                 ; 260 bytes = 65 grupos de 4
    sta dsk_count
@loop:
    jsr gcr_decode
    jsr disk_adv_src5
    jsr disk_adv_dst4
    dec dsk_count
    bne @loop

    lda DATA_DEC_BUF+0
    cmp #DATA_MARK
    bne @bad
    ; checksum = XOR de los 256 bytes (DATA_DEC_BUF+1 .. +256)
    lda #<(DATA_DEC_BUF+1)
    sta dsk_ptr
    lda #>(DATA_DEC_BUF+1)
    sta dsk_ptr+1
    lda #$00
    sta dsk_csum
    ldy #$00
@csum:
    lda (dsk_ptr),y
    eor dsk_csum
    sta dsk_csum
    iny
    bne @csum               ; 256 iteraciones
    lda dsk_csum
    cmp DATA_DEC_BUF+257
    bne @bad
    lda #$00
    sta data_error
    rts
@bad:
    lda #$FF
    sta data_error
    rts

;  disk_adv_src5 / disk_adv_dst4: avanzan los punteros del codec.
disk_adv_src5:
    lda gcr_src
    clc
    adc #5
    sta gcr_src
    bcc @1
    inc gcr_src+1
@1: rts
disk_adv_dst4:
    lda gcr_dst
    clc
    adc #4
    sta gcr_dst
    bcc @1
    inc gcr_dst+1
@1: rts

;  disk_find_sector: busca en la pista el sector want_track/want_sector, lo
;  localiza por su cabecera y lee su bloque de datos. Recorre hasta MAX_TRIES
;  bloques. fsec_error = $00 exito (datos en DATA_DEC_BUF+1), $FF fallo.
disk_find_sector:
    lda #MAX_TRIES
    sta dsk_tries
@try:
    jsr disk_find_sync
    lda sync_error
    bne @fail
    jsr disk_read_header
    lda hdr_error
    bne @nextblock          ; no era una cabecera (p.ej. un bloque de datos)
    lda hdr_track
    cmp want_track
    bne @nextblock
    lda hdr_sector
    cmp want_sector
    bne @nextblock
    ; cabecera encontrada: el siguiente SYNC es su bloque de datos
    jsr disk_find_sync
    lda sync_error
    bne @fail
    jsr disk_read_data
    lda data_error
    bne @fail
    lda #$00
    sta fsec_error
    rts
@nextblock:
    dec dsk_tries
    bne @try
@fail:
    lda #$FF
    sta fsec_error
    rts

;  disk_sectors_per_track: A = track (1..35) -> A = numero de sectores segun la
;  geometria por zonas de velocidad de la 1541.
disk_sectors_per_track:
    cmp #18
    bcc @z0                 ; 1..17
    cmp #25
    bcc @z1                 ; 18..24
    cmp #31
    bcc @z2                 ; 25..30
    lda #17                 ; 31..35
    rts
@z0:
    lda #21
    rts
@z1:
    lda #19
    rts
@z2:
    lda #18
    rts

;  disk_build_data: construye el bloque de datos a grabar a partir de los 256
;  bytes en DATA_DEC_BUF+1: anade marca $07, checksum y relleno, y codifica los
;  260 bytes a 325 bytes GCR en (gcr_dst). Espejo de disk_read_data.
disk_build_data:
    lda #DATA_MARK
    sta DATA_DEC_BUF+0
    ; checksum = XOR de los 256 bytes
    lda #<(DATA_DEC_BUF+1)
    sta dsk_ptr
    lda #>(DATA_DEC_BUF+1)
    sta dsk_ptr+1
    lda #$00
    sta dsk_csum
    ldy #$00
@cs:
    lda (dsk_ptr),y
    eor dsk_csum
    sta dsk_csum
    iny
    bne @cs
    lda dsk_csum
    sta DATA_DEC_BUF+257
    lda #$00
    sta DATA_DEC_BUF+258
    sta DATA_DEC_BUF+259
    ; codificar 260 bytes (65 grupos de 4) a (gcr_dst), que apunta al inicio del
    ; buffer GCR (lo fija el llamador). DATA_DEC_BUF y un GCR_BLK contiguo se
    ; solapan en 4 bytes y el destino avanza 5 por grupo frente a 4 del origen, asi
    ; que hacia adelante el primer grupo pisaria el origen del ultimo. Se codifica
    ; HACIA ATRAS (grupo 64 -> 0): el grupo solapado se lee antes de sobrescribirlo.
    lda gcr_dst                 ; gcr_dst += 320 (inicio del ultimo grupo)
    clc
    adc #<320
    sta gcr_dst
    lda gcr_dst+1
    adc #>320
    sta gcr_dst+1
    lda #<(DATA_DEC_BUF+256)
    sta gcr_src
    lda #>(DATA_DEC_BUF+256)
    sta gcr_src+1
    lda #65
    sta dsk_count
@enc:
    jsr gcr_encode
    jsr disk_dec_src4
    jsr disk_dec_dst5
    dec dsk_count
    bne @enc
    rts

;  disk_dec_src4 / disk_dec_dst5: retroceso de punteros para codificar al reves.
disk_dec_src4:
    lda gcr_src
    sec
    sbc #4
    sta gcr_src
    bcs @1
    dec gcr_src+1
@1: rts
disk_dec_dst5:
    lda gcr_dst
    sec
    sbc #5
    sta gcr_dst
    bcs @1
    dec gcr_dst+1
@1: rts

;  disk_build_header: construye la cabecera a grabar a partir de want_track,
;  want_sector, want_id1, want_id2 (marca $08 y checksum) y la codifica a 10
;  bytes GCR en (gcr_dst). Espejo de disk_read_header.
disk_build_header:
    lda #HDR_MARK
    sta HEADER_BUF+0
    lda want_sector
    eor want_track
    eor want_id2
    eor want_id1
    sta HEADER_BUF+1
    lda want_sector
    sta HEADER_BUF+2
    lda want_track
    sta HEADER_BUF+3
    lda want_id2
    sta HEADER_BUF+4
    lda want_id1
    sta HEADER_BUF+5
    lda #$0F
    sta HEADER_BUF+6
    sta HEADER_BUF+7
    lda #<HEADER_BUF
    sta gcr_src
    lda #>HEADER_BUF
    sta gcr_src+1
    jsr gcr_encode
    jsr disk_adv_src4
    jsr disk_adv_dst5
    jsr gcr_encode
    rts

;  disk_adv_src4 / disk_adv_dst5: avance de punteros para la codificacion.
disk_adv_src4:
    lda gcr_src
    clc
    adc #4
    sta gcr_src
    bcc @1
    inc gcr_src+1
@1: rts
disk_adv_dst5:
    lda gcr_dst
    clc
    adc #5
    sta gcr_dst
    bcc @1
    inc gcr_dst+1
@1: rts

; ----------------------------------------------------------------------------
;  BAM (Block Availability Map). Opera sobre el sector BAM en BAM_BUF (256
;  bytes ya decodificados). Entrada por pista: offset 4+(track-1)*4, con el
;  contador de libres en +0 y el bitmap de 24 bits en +1..+3 (bit a 1 = libre,
;  bit 0 del primer byte = sector 0).
; ----------------------------------------------------------------------------
;  bam_calc_e: bam_e = 4 + (bam_track-1)*4
bam_calc_e:
    lda bam_track
    sec
    sbc #1
    asl a
    asl a
    clc
    adc #4
    sta bam_e
    rts

;  bam_free_on_track: A = numero de bloques libres en bam_track
bam_free_on_track:
    jsr bam_calc_e
    ldy bam_e
    lda BAM_BUF,y
    rts

;  bam_is_free: bam_result = $FF si (bam_track,bam_sector) esta libre, $00 si no
bam_is_free:
    jsr bam_calc_e
    lda bam_sector
    lsr a
    lsr a
    lsr a
    clc
    adc bam_e
    adc #1
    tay
    lda bam_sector
    and #7
    tax
    lda BAM_BUF,y
    and bit_mask,x
    beq @occ
    lda #$FF
    sta bam_result
    rts
@occ:
    lda #$00
    sta bam_result
    rts

;  bam_alloc: marca (bam_track,bam_sector) como ocupado y decrementa el contador
bam_alloc:
    jsr bam_calc_e
    lda bam_sector
    lsr a
    lsr a
    lsr a
    clc
    adc bam_e
    adc #1
    sta bam_bidx
    lda bam_sector
    and #7
    tax
    ldy bam_bidx
    lda BAM_BUF,y
    and bit_mask,x
    beq @done               ; ya ocupado
    lda bit_mask,x
    eor #$FF
    and BAM_BUF,y
    sta BAM_BUF,y
    ldx bam_e
    dec BAM_BUF,x
@done:
    rts

;  bam_free_block: marca (bam_track,bam_sector) como libre e incrementa contador
bam_free_block:
    jsr bam_calc_e
    lda bam_sector
    lsr a
    lsr a
    lsr a
    clc
    adc bam_e
    adc #1
    sta bam_bidx
    lda bam_sector
    and #7
    tax
    ldy bam_bidx
    lda BAM_BUF,y
    and bit_mask,x
    bne @done               ; ya libre
    lda bit_mask,x
    ora BAM_BUF,y
    sta BAM_BUF,y
    ldx bam_e
    inc BAM_BUF,x
@done:
    rts

;  bam_total_free: suma los contadores de las pistas 1..35 (excepto la 18, que
;  es el directorio). Resultado en bam_total_lo / bam_total_hi.
bam_total_free:
    lda #$00
    sta bam_total_lo
    sta bam_total_hi
    lda #1
    sta bam_track
@loop:
    lda bam_track
    cmp #18
    beq @skip
    jsr bam_calc_e
    ldy bam_e
    lda BAM_BUF,y
    clc
    adc bam_total_lo
    sta bam_total_lo
    bcc @skip
    inc bam_total_hi
@skip:
    inc bam_track
    lda bam_track
    cmp #36
    bne @loop
    rts

; ----------------------------------------------------------------------------
;  Directorio. Opera sobre un sector de directorio en DIR_BUF (256 bytes). Cada
;  sector tiene 8 entradas de 32 bytes en los offsets 0,32,...,224. Bytes 0-1
;  del sector: enlace al siguiente sector de directorio. Campos de cada slot:
;  +2 tipo, +3/+4 track/sector del primer bloque, +5..+20 nombre (16, $A0),
;  +28/+29 tamano en bloques. Formato publico del .d64.
; ----------------------------------------------------------------------------
;  dir_get_link: extrae el enlace al siguiente sector de directorio.
dir_get_link:
    lda DIR_BUF+0
    sta dir_link_track
    lda DIR_BUF+1
    sta dir_link_sector
    rts

;  dir_extract: con dir_slot apuntando a un slot, copia tipo, track/sector y
;  tamano a las variables dir_*.
dir_extract:
    lda dir_slot
    clc
    adc #2
    tay
    lda DIR_BUF,y           ; +2 tipo
    sta dir_ftype
    iny
    lda DIR_BUF,y           ; +3 track
    sta dir_track
    iny
    lda DIR_BUF,y           ; +4 sector
    sta dir_sector
    lda dir_slot
    clc
    adc #30
    tay
    lda DIR_BUF,y           ; +30 bloques lo
    sta dir_blocks_lo
    iny
    lda DIR_BUF,y           ; +31 bloques hi
    sta dir_blocks_hi
    rts

;  dir_find_in_buf: busca en DIR_BUF el nombre en NAME_BUF (16 bytes, $A0 de
;  relleno). dir_found = $FF si lo encuentra, con dir_ftype/track/sector/blocks.
dir_find_in_buf:
    lda #$00
    sta dir_found
    sta dir_slotnum
@slot:
    lda dir_slotnum
    asl a
    asl a
    asl a
    asl a
    asl a                   ; slotnum * 32
    sta dir_slot
    clc
    adc #2
    tay
    lda DIR_BUF,y
    and #$0F                ; tipo (bits 0-3)
    beq @next               ; 0 -> entrada vacia o borrada
    jsr name_match          ; nombre (con comodines '*' y '?')
    beq @next
    ; coincide
    jsr dir_extract
    lda #$FF
    sta dir_found
    rts
@next:
    inc dir_slotnum
    lda dir_slotnum
    cmp #8
    bne @slot
    rts

;  dir_make_entry: escribe una entrada nueva en el primer slot libre de DIR_BUF
;  (tipo 0). Toma dir_ftype, dir_track, dir_sector, dir_blocks_lo/hi y el nombre
;  en NAME_BUF. dir_found = $FF si se creo, $00 si no habia slot libre.
dir_make_entry:
    lda #$00
    sta dir_found
    sta dir_slotnum
@mslot:
    lda dir_slotnum
    asl a
    asl a
    asl a
    asl a
    asl a
    sta dir_slot
    clc
    adc #2
    tay
    lda DIR_BUF,y
    and #$0F
    beq @free
    inc dir_slotnum
    lda dir_slotnum
    cmp #8
    bne @mslot
    rts                     ; sin slot libre, dir_found = 0
@free:
    lda dir_slot
    clc
    adc #2
    tay
    lda dir_ftype
    sta DIR_BUF,y
    iny
    lda dir_track
    sta DIR_BUF,y
    iny
    lda dir_sector
    sta DIR_BUF,y
    lda dir_slot
    clc
    adc #5
    tay
    ldx #$00
@mnm:
    lda NAME_BUF,x
    sta DIR_BUF,y
    iny
    inx
    cpx #16
    bne @mnm
    lda dir_slot
    clc
    adc #30
    tay
    lda dir_blocks_lo
    sta DIR_BUF,y
    iny
    lda dir_blocks_hi
    sta DIR_BUF,y
    ldx dir_slot
    lda dir_ftype
    cmp #FTYPE_REL_CLOSED
    bne @norel
    lda rel_ss                  ; relativo: primer side sector y longitud
    sta DIR_BUF+21,x
    lda rel_ss+1
    sta DIR_BUF+22,x
    lda rel_len
    sta DIR_BUF+23,x
@norel:
    lda #$FF
    sta dir_found
    rts

; ----------------------------------------------------------------------------
;  Lectura de fichero por cadena de bloques. Cada bloque de datos en CHAIN_BUF:
;  bytes 0-1 = enlace (track/sector) al siguiente bloque, o track 0 y byte 1 =
;  offset del ultimo byte util en el bloque final. Los datos van de +2 en
;  adelante (254 bytes en bloques completos). El contenido se vuelca por out_ptr.
; ----------------------------------------------------------------------------
;  file_block_process: procesa el bloque en CHAIN_BUF. Copia sus bytes utiles a
;  (out_ptr) y avanza out_ptr; deja el enlace en file_next_track/sector y el
;  numero de bytes en file_nbytes. Llamar con out_ptr ya inicializado.
file_block_process:
    lda CHAIN_BUF+0
    sta file_next_track
    lda CHAIN_BUF+1
    sta file_next_sector
    lda file_next_track
    bne @full               ; track != 0 -> bloque completo
    ; ultimo bloque: bytes utiles = offset final - 1
    lda file_next_sector
    sec
    sbc #1
    sta file_nbytes
    jmp @copy
@full:
    lda #254
    sta file_nbytes
@copy:
    ldy #$00
@cp:
    cpy file_nbytes
    beq @advance
    lda CHAIN_BUF+2,y
    sta (out_ptr),y
    iny
    bne @cp
@advance:
    lda out_ptr
    clc
    adc file_nbytes
    sta out_ptr
    bcc @ret
    inc out_ptr+1
@ret:
    rts

;  file_build_block: construye en CHAIN_BUF el bloque a grabar a partir de los
;  datos en (in_ptr). Entrada: file_nbytes = bytes utiles; file_next_track/sector
;  = enlace al siguiente bloque (file_next_track = 0 indica ultimo bloque, en cuyo
;  caso el byte 1 se fija al offset del ultimo byte util). Rellena con $00 hasta
;  254. Espejo de file_block_process.
file_build_block:
    lda file_next_track
    sta CHAIN_BUF+0
    bne @link
    lda file_nbytes         ; ultimo bloque: offset del ultimo byte = nbytes+1
    clc
    adc #1
    sta CHAIN_BUF+1
    jmp @data
@link:
    lda file_next_sector
    sta CHAIN_BUF+1
@data:
    ldy #$00
@cp:
    cpy file_nbytes
    beq @pad
    lda (in_ptr),y
    sta CHAIN_BUF+2,y
    iny
    bne @cp
@pad:
    cpy #254
    beq @done
    lda #$00
    sta CHAIN_BUF+2,y
    iny
    bne @pad
@done:
    rts

; ----------------------------------------------------------------------------
;  Reparto de bloques. Regla deducida de los discos que deja la unidad de referencia
;  (test/bbox/chains.py): un fichero empieza en la pista con sitio mas cercana a la
;  18, en su primer sector libre; cada bloque siguiente va 10 sectores mas alla, y al
;  dar la vuelta uno menos. Agotada la pista se sigue alejandose de la 18, y al
;  llegar al borde se pasa al otro lado empezando en el sector 0.
;
;  bam_alloc_first: primer bloque de un fichero. bam_alloc_near: el siguiente al
;  bloque alloc_track/alloc_sector. Salida: alloc_track, alloc_sector y alloc_ok
;  ($FF asignado, $00 disco lleno).
bam_alloc_first:
    lda #1
    sta alloc_nsec              ; distancia a la pista 18
@l:
    lda #18
    sec
    sbc alloc_nsec
    jsr @try
    bne @got
    lda #18
    clc
    adc alloc_nsec
    jsr @try
    bne @got
    inc alloc_nsec
    lda alloc_nsec
    cmp #18
    bne @l
    lda #$00
    sta alloc_ok
    rts
@try:
    sta bam_track
    jmp bam_free_on_track
@got:
    lda #40
    sta alloc_ok
    lda #$00
    beq bam_take                ; siempre

bam_alloc_near:
    lda alloc_track
    sta bam_track
    lda #40
    sta alloc_ok                ; tope de cambios de pista (mas que pistas hay)
@t:
    jsr bam_free_on_track
    bne @here
    dec alloc_ok
    beq @full
    ldx bam_track
    cpx #18
    bcs @up
    dex
    bne @set
    ldx #19
    bne @side                   ; siempre
@up:
    inx
    cpx #36
    bne @set
    ldx #17
@side:
    lda #$00
    sta alloc_sector
@set:
    stx bam_track
    jmp @t
@full:
    rts
@here:
    lda #40
    sta alloc_ok
    lda #10
bam_step:                       ; A = salto desde alloc_sector en bam_track
    clc
    adc alloc_sector
    pha
    lda bam_track
    jsr disk_sectors_per_track
    sta alloc_nsec
    pla
    cmp alloc_nsec
    bcc bam_take
    sbc alloc_nsec
    beq bam_take
    sec
    sbc #1
;  bam_take: ocupa el primer sector libre de bam_track desde A, dando la vuelta.
;  La pista debe tener alguno.
bam_take:
    sta bam_sector
    lda bam_track
    jsr disk_sectors_per_track
    sta alloc_nsec
@s:
    lda bam_sector
    cmp alloc_nsec
    bcc @in
    lda #$00
    sta bam_sector
@in:
    jsr bam_is_free
    lda bam_result
    bne @found
    inc bam_sector
    dec alloc_ok                ; una BAM incoherente no debe colgar la unidad
    bne @s
    rts
@found:
    jsr bam_alloc
    lda bam_track
    sta alloc_track
    lda bam_sector
    sta alloc_sector
    lda #$FF
    sta alloc_ok
    rts

; ----------------------------------------------------------------------------
;  Canal de estado (canal 15). Construye en STATUS_BUF la cadena de respuesta
;  "NN,MENSAJE,TT,SS" + CR a partir de err_code, err_track y err_sector. El
;  mensaje se busca en err_tab (formato publico de los codigos de error del DOS).
; ----------------------------------------------------------------------------
;  status_put: escribe A en STATUS_BUF[stat_idx] y avanza. Preserva A e Y.
status_put:
    ldx stat_idx
    sta STATUS_BUF,x
    inc stat_idx
    rts

;  to_2digits: A (0..99) -> X = decenas, A = unidades
to_2digits:
    ldx #0
@d:
    cmp #10
    bcc @done
    sec
    sbc #10
    inx
    jmp @d
@done:
    rts

;  status_put_2dig: escribe A (0..99) como dos digitos ASCII
status_put_2dig:
    jsr to_2digits
    sta err_tmp
    txa
    clc
    adc #'0'
    jsr status_put
    lda err_tmp
    clc
    adc #'0'
    jsr status_put
    rts

;  err_find_msg: deja msg_ptr apuntando al mensaje de err_code (o al generico)
err_find_msg:
    ldx #0
@l:
    lda err_tab,x
    cmp #$FF
    beq @found
    cmp err_code
    beq @found
    inx
    inx
    inx
    jmp @l
@found:
    lda err_tab+1,x
    sta msg_ptr
    lda err_tab+2,x
    sta msg_ptr+1
    rts

;  err_build_status: construye la cadena de estado en STATUS_BUF
err_build_status:
    lda #0
    sta stat_idx
    lda err_code
    jsr status_put_2dig
    lda #','
    jsr status_put
    jsr err_find_msg
    ldy #0
@msg:
    lda (msg_ptr),y
    beq @msgend
    jsr status_put
    iny
    jmp @msg
@msgend:
    lda #','
    jsr status_put
    lda err_track
    jsr status_put_2dig
    lda #','
    jsr status_put
    lda err_sector
    jsr status_put_2dig
    lda #$0D
    jsr status_put
    rts

; ----------------------------------------------------------------------------
;  Comandos del canal 15.
; ----------------------------------------------------------------------------
;  cmd_parse_format: de CMD_BUF "N:nombre,id" copia el nombre del disco a NAME_BUF
;  (16 bytes, relleno $A0, parando en ',') y los dos caracteres de ID a NAME_BUF2.
;  Falta de ':' o de ',' da cmd_error = $FF.
cmd_parse_format:
    lda #$00
    sta cmd_error
    ldx #$00
@fc:
    lda CMD_BUF,x
    beq @err
    cmp #':'
    beq @c1
    inx
    cpx #40
    bne @fc
    beq @err
@c1:
    inx                     ; saltar ':'
    ldy #$00
@cn:
    lda CMD_BUF,x
    beq @err                ; sin ',' -> error (NEW requiere id)
    cmp #','
    beq @nameend
    sta NAME_BUF,y
    inx
    iny
    cpy #16
    bne @cn
    lda CMD_BUF,x           ; nombre de 16: debe seguir ','
    cmp #','
    bne @err
@nameend:
    lda #$A0
@pn:
    cpy #16
    beq @id
    sta NAME_BUF,y
    iny
    jmp @pn
@id:
    inx                     ; saltar ','
    ldy #$00
@ci:
    lda CMD_BUF,x
    beq @idpad
    sta NAME_BUF2,y
    inx
    iny
    cpy #2
    bne @ci
    rts
@idpad:
    lda #$A0
@pi:
    cpy #2
    beq @done
    sta NAME_BUF2,y
    iny
    jmp @pi
@done:
    rts
@err:
    lda #$FF
    sta cmd_error
    rts

;  disk_write_header: escribe en BAM_BUF la identidad del disco (formato del DOS):
;  nombre (NAME_BUF) en $90..$9F, $A0 $A0, ID (NAME_BUF2) en $A2..$A3, $A0, "2A"
;  en $A5..$A6, cuatro $A0 mas, y el resto del sector a $00. Llamar tras
;  disk_format_bam (que escribe el bitmap en $00..$8F).
disk_write_header:
    ldx #$00
@nm:
    lda NAME_BUF,x
    sta BAM_BUF+144,x
    inx
    cpx #16
    bne @nm
    lda #$A0
    sta BAM_BUF+160
    sta BAM_BUF+161
    lda NAME_BUF2+0
    sta BAM_BUF+162
    lda NAME_BUF2+1
    sta BAM_BUF+163
    lda #$A0
    sta BAM_BUF+164
    lda #$32                ; '2'
    sta BAM_BUF+165
    lda #$41                ; 'A'
    sta BAM_BUF+166
    lda #$A0
    sta BAM_BUF+167
    sta BAM_BUF+168
    sta BAM_BUF+169
    sta BAM_BUF+170
    ldx #171                ; resto del sector a $00
    lda #$00
@z:
    sta BAM_BUF,x
    inx
    cpx #BAM_LEN
    bne @z
    rts

;  cmd_parse_name: extrae de CMD_BUF el nombre tras ':' y lo copia a NAME_BUF
;  (16 bytes, relleno $A0), parando en fin de cadena o en ','. Un nombre sin
;  ':' da cmd_error = $FF.
cmd_parse_name:
    lda #$00
    sta cmd_error
    ldx #$00
@find:
    lda CMD_BUF,x
    beq @no_colon
    cmp #':'
    beq @found
    inx
    cpx #40
    bne @find
@no_colon:
    lda #$FF
    sta cmd_error
    rts
@found:
    inx                     ; saltar ':'
    ldy #$00
@copy:
    lda CMD_BUF,x
    beq @pad
    cmp #','
    beq @pad
    sta NAME_BUF,y
    inx
    iny
    cpy #16
    bne @copy
    rts
@pad:
    lda #$A0
@padloop:
    cpy #16
    beq @done
    sta NAME_BUF,y
    iny
    jmp @padloop
@done:
    rts

;  dir_scratch_entry: marca como borrada (tipo 0) la entrada en dir_slot.
dir_scratch_entry:
    lda dir_slot
    clc
    adc #2
    tay
    lda #$00
    sta DIR_BUF,y
    rts

;  cmd_parse_rename: de CMD_BUF "R:nuevo=viejo" copia el nombre NUEVO a NAME_BUF2
;  (parando en '=') y el VIEJO a NAME_BUF (parando en ',' o fin), ambos con
;  relleno $A0 a 16 bytes. Falta de ':' o de '=' da cmd_error = $FF. El nombre
;  buscado en el directorio queda en NAME_BUF; el que se escribira, en NAME_BUF2.
cmd_parse_rename:
    lda #$00
    sta cmd_error
    ldx #$00
@find_colon:
    lda CMD_BUF,x
    beq @err
    cmp #':'
    beq @c1
    inx
    cpx #40
    bne @find_colon
    beq @err
@c1:
    inx                     ; saltar ':'
    ldy #$00
@cp_new:
    lda CMD_BUF,x
    beq @err                ; sin '=' -> error
    cmp #'='
    beq @pad_new
    sta NAME_BUF2,y
    inx
    iny
    cpy #16
    bne @cp_new
    lda CMD_BUF,x           ; nombre nuevo de 16: debe seguir '='
    cmp #'='
    bne @err
@pad_new:
    lda #$A0
@pn:
    cpy #16
    beq @after_eq
    sta NAME_BUF2,y
    iny
    jmp @pn
@after_eq:
    inx                     ; saltar '='
    ldy #$00
@cp_old:
    lda CMD_BUF,x
    beq @pad_old
    cmp #','
    beq @pad_old
    sta NAME_BUF,y
    inx
    iny
    cpy #16
    bne @cp_old
    rts
@pad_old:
    lda #$A0
@po:
    cpy #16
    beq @done
    sta NAME_BUF,y
    iny
    jmp @po
@done:
    rts
@err:
    lda #$FF
    sta cmd_error
    rts

;  dir_rename_entry: escribe NAME_BUF2 (nombre nuevo) en el campo de nombre de
;  la entrada en dir_slot (offset +5..+20).
dir_rename_entry:
    lda dir_slot
    clc
    adc #5
    tay
    ldx #$00
@l:
    lda NAME_BUF2,x
    sta DIR_BUF,y
    iny
    inx
    cpx #16
    bne @l
    rts

;  disk_format_bam: construye en BAM_BUF un BAM de disco recien formateado: todas
;  las pistas con todos sus sectores libres, salvo 18/0 (el propio BAM) y 18/1
;  (primer sector de directorio), que quedan ocupados. Escribe la cabecera (enlace
;  a 18/1 y la marca de formato 'A'). El nombre y el ID del disco se escriben
;  aparte. Comprobado en test/test_cmd.py (NEW deja 664 bloques libres).
disk_format_bam:
    lda #18
    sta BAM_BUF+0           ; enlace: pista del primer sector de directorio
    lda #1
    sta BAM_BUF+1           ; sector
    lda #$41                ; 'A' = formato DOS 2.0
    sta BAM_BUF+2
    lda #$00
    sta BAM_BUF+3
    lda #1
    sta fmt_track
@tloop:
    lda fmt_track
    sec
    sbc #1
    asl a
    asl a                   ; (pista-1)*4
    clc
    adc #4                  ; + cabecera
    tax                     ; X = offset de la entrada de esta pista
    lda fmt_track
    jsr disk_sectors_per_track
    sta BAM_BUF,x           ; contador de libres = numero de sectores
    sta fmt_rem
    inx                     ; -> primer byte de bitmap
    lda #3
    sta fmt_cnt
@bloop:
    lda fmt_rem
    cmp #8
    bcc @partial
    lda #$FF                ; >=8 sectores: byte completo libre
    sta BAM_BUF,x
    lda fmt_rem
    sec
    sbc #8
    sta fmt_rem
    jmp @bnext
@partial:
    ldy fmt_rem
    lda low_mask9,y         ; los fmt_rem bits bajos a 1
    sta BAM_BUF,x
    lda #0
    sta fmt_rem
@bnext:
    inx
    dec fmt_cnt
    bne @bloop
    inc fmt_track
    lda fmt_track
    cmp #36
    bne @tloop
    ; marcar ocupados los dos sectores del sistema (18/0 y 18/1)
    lda #18
    sta bam_track
    lda #0
    sta bam_sector
    jsr bam_alloc
    lda #18
    sta bam_track
    lda #1
    sta bam_sector
    jsr bam_alloc
    rts

; ----------------------------------------------------------------------------
;  Estado del canal 15 y ejecucion de comandos recibidos por el bus.
;  Formato observable: "NN,MENSAJE,TT,SS" + CR. Tras leerse entero vuelve a 00.
; ----------------------------------------------------------------------------
;  set_error: err_code = A, pista y sector a 0.
set_error:
    sta err_code
    lda #$00
    sta err_track
    sta err_sector
    rts

;  set_rw_error: err_code = A, con la pista y el sector de la ultima operacion.
set_rw_error:
    sta err_code
    lda want_track
    sta err_track
    lda want_sector
    sta err_sector
    rts

;  status_ok: estado "00, OK,00,00".
status_ok:
    lda #$00
    jsr set_error
    ; continua en status_set

;  status_set: construye la cadena de err_code/err_track/err_sector y la deja
;  lista para leerse desde el principio.
;  Un estado nuevo (un OPEN, un SAVE, un error...) sustituye a la respuesta de un
;  M-R que el host no termino de leer, con su CR final.
status_set:
    jsr err_build_status
    lda #$00
    sta stat_rd
    sta mr_mode
    rts

;  cmd_execute: ejecuta el comando recibido por el canal 15 (DATA_BUF, data_idx
;  bytes). Se copia a CMD_BUF sin el CR final y terminado en 0. Un envio vacio no
;  cambia el estado.
cmd_execute:
    lda #$00
    sta cmd_pending
    sta mr_mode                 ; un M-R pendiente caduca con la orden siguiente
    lda DATA_BUF
    cmp #'P'                    ; posicion en un fichero relativo
    bne @notp
    lda #$00
    jsr set_error
    jsr cmd_position
    lda #$00
    sta data_idx
    jmp @fin
@notp:
    jsr rel_sync
    lda DATA_BUF                ; B-*/M-*/U*: argumentos binarios (pueden ser 0
    cmp #'B'                    ; o CR), se leen de DATA_BUF sin copiarlos
    beq @binj
    cmp #'M'
    beq @binj
    cmp #'U'
    beq @binj
    jmp @text
@binj:
    jmp @bin
@text:
    ldx #$00
@cp:
    cpx data_idx
    beq @end
    cpx #39                     ; CMD_BUF: 39 caracteres + terminador
    beq @end
    lda DATA_BUF,x
    cmp #$0D
    beq @end
    sta CMD_BUF,x
    inx
    bne @cp
@end:
    lda #$00
    sta CMD_BUF,x
    sta data_idx
    jsr cmd_strip
    lda #$00
    jsr set_error               ; por defecto 00 (cada comando lo ajusta)
    lda CMD_BUF
    cmp #'S'
    bne @n_s
    jsr cmd_scratch
    jmp @fin
@n_s:
    cmp #'R'
    bne @n_r
    jsr cmd_rename
    jmp @fin
@n_r:
    cmp #'N'
    bne @n_n
    jsr cmd_new
    jmp @fin
@n_n:
    cmp #'V'
    bne @n_v
    jsr cmd_validate
    jmp @fin
@n_v:
    cmp #'I'
    bne @n_i
    jsr cmd_init
    jmp @fin
@n_i:
    cmp #'U'
    bne @n_u
    jsr cmd_user
    jmp @fin
@n_u:
    cmp #'C'
    bne @n_c
    jsr cmd_copy
    jmp @fin
@n_c:
    lda #31                     ; orden desconocida o no implementada
    jsr set_error
@fin:
    lda mr_mode                 ; un M-R recien pedido no lo borra su propio 00, OK
    pha
    jsr status_set
    pla
    sta mr_mode
@ret:
    rts
@bin:
    lda #$00
    jsr set_error
    lda DATA_BUF
    cmp #'B'
    bne @bin_m
    jsr cmd_block
    jmp @fin
@bin_m:
    cmp #'M'
    bne @bin_u
    jsr cmd_mem
    jmp @fin
@bin_u:
    jsr cmd_user
    jmp @fin

;  cmd_find_colon: cmd_pos = posicion tras el ':' de CMD_BUF. C = 1 si no hay ':'.
cmd_find_colon:
    ldx #$00
@f:
    lda CMD_BUF,x
    beq @no
    inx
    cmp #':'
    bne @f
    stx cmd_pos
    clc
    rts
@no:
    sec
    rts

;  cmd_next_name: copia a NAME_BUF (16 bytes, relleno $A0) el siguiente nombre de
;  CMD_BUF desde cmd_pos, hasta ',' o fin, y deja cmd_pos tras la ','. Un nombre
;  de mas de 16 caracteres se trunca. A = $FF si habia nombre, $00 si no quedan.
cmd_next_name:
    ldx cmd_pos
    lda CMD_BUF,x
    bne @go
    lda #$00
    rts
@go:
    ldy #$00
@c:
    lda CMD_BUF,x
    beq @pad
    inx
    cmp #','
    beq @pad
    cpy #16
    bcs @c                      ; truncar
    sta NAME_BUF,y
    iny
    bne @c                      ; siempre
@pad:
    stx cmd_pos
    lda #$A0
@p:
    cpy #16
    beq @ok
    sta NAME_BUF,y
    iny
    bne @p                      ; siempre
@ok:
    lda #$FF
    rts

;  name_has_wild: A = $FF (Z = 0) si NAME_BUF contiene '*' o '?', $00 si no.
name_has_wild:
    ldx #$00
@l:
    lda NAME_BUF,x
    cmp #'*'
    beq @yes
    cmp #'?'
    beq @yes
    inx
    cpx #16
    bne @l
    lda #$00
    rts
@yes:
    lda #$FF
    rts

;  name_match: compara el patron de NAME_BUF con el nombre de la entrada en
;  dir_slot de DIR_BUF. '*' acepta el resto del nombre; '?' un caracter
;  cualquiera (no el relleno). A = $FF (Z = 0) si coincide, $00 si no.
name_match:
    lda dir_slot
    clc
    adc #5
    tay
    ldx #$00
@l:
    lda NAME_BUF,x
    cmp #'*'
    beq @yes
    cmp #'?'
    bne @lit
    lda DIR_BUF,y
    cmp #$A0
    beq @no
    bne @next                   ; siempre
@lit:
    cmp DIR_BUF,y
    bne @no
@next:
    iny
    inx
    cpx #16
    bne @l
@yes:
    lda #$FF
    rts
@no:
    lda #$00
    rts

;  bam_load_chk: lee la BAM (18/0) a BAM_BUF. C = 1 y estado 21 si no se pudo.
bam_load_chk:
    jsr save_bam_load
    lda fsec_error
    bne @err
    clc
    rts
@err:
    lda #21
    jsr set_rw_error
    sec
    rts

;  bam_flush_chk: graba BAM_BUF en 18/0. C = 1 y estado 25 si fallo.
bam_flush_chk:
    jsr save_bam_flush
    lda fsec_error
    bne @err
    clc
    rts
@err:
    lda #25
    jsr set_rw_error
    sec
    rts

;  dir_write_cur: graba DIR_BUF en el sector de directorio en curso
;  (dir_chain_track/sector). fsec_error indica el resultado.
dir_write_cur:
    ldx #$00
@cp:
    lda DIR_BUF,x
    sta DATA_DEC_BUF+1,x
    inx
    bne @cp
    lda dir_chain_track
    sta want_track
    lda dir_chain_sector
    sta want_sector
    jmp save_write_dec_to

;  chain_walk: recorre la cadena de bloques de un fichero desde dir_track/
;  dir_sector. chain_mode 0 libera cada bloque en BAM_BUF, 1 lo marca ocupado.
;  Se detiene en el ultimo bloque, en un enlace fuera de rango, en un error de
;  lectura o al superar 683 bloques (cadena en bucle). DIR_BUF no se toca.
chain_walk:
    lda dir_track
    sta file_next_track
    lda dir_sector
    sta file_next_sector
    lda #<683
    sta chain_lim
    lda #>683
    sta chain_lim+1
@l:
    jsr disk_link_valid
    beq @done
    lda file_next_track
    sta bam_track
    sta want_track
    lda file_next_sector
    sta bam_sector
    sta want_sector
    lda chain_mode
    bne @mark
    jsr bam_free_block
    jmp @rd
@mark:
    jsr bam_alloc
@rd:
    jsr disk_read_sector_hw
    lda fsec_error
    bne @done
    lda DATA_DEC_BUF+1
    sta file_next_track
    lda DATA_DEC_BUF+2
    sta file_next_sector
    lda chain_lim
    bne @dl
    dec chain_lim+1
@dl:
    dec chain_lim
    lda chain_lim
    ora chain_lim+1
    bne @l
@done:
    rts

;  dir_walk: recorre la cadena de sectores de directorio. walk_mode 0 (SCRATCH):
;  las entradas que casan con el patron de NAME_BUF liberan su cadena y se
;  borran (scr_count las cuenta). walk_mode 1 (VALIDATE): marca ocupados los
;  sectores de directorio y las cadenas de las entradas cerradas, y borra las
;  entradas no cerradas. Los sectores modificados se reescriben. C = 1 si hubo
;  error de lectura o escritura (estado ya fijado).
dir_walk:
    lda #18
    sta dir_chain_track
    lda #1
    sta dir_chain_sector
    lda #19                     ; la pista 18 tiene 19 sectores
    sta dir_guard
@sec:
    lda dir_chain_track
    sta want_track
    lda dir_chain_sector
    sta want_sector
    jsr disk_read_sector_hw
    lda fsec_error
    beq @rdok
    lda #21
    jsr set_rw_error
    sec
    rts
@rdok:
    ldx #$00
@cp:
    lda DATA_DEC_BUF+1,x
    sta DIR_BUF,x
    inx
    bne @cp
    jsr dir_get_link
    lda #$00
    sta dir_dirty
    sta dir_slotnum
    lda walk_mode
    beq @slot
    lda #18                     ; VALIDATE: el propio sector de directorio
    sta bam_track
    lda dir_chain_sector
    sta bam_sector
    jsr bam_alloc
@slot:
    lda dir_slotnum
    asl a
    asl a
    asl a
    asl a
    asl a
    sta dir_slot
    tax
    lda DIR_BUF+2,x
    and #$0F
    beq @nx                     ; entrada vacia o borrada
    lda walk_mode
    bne @val
    ldx dir_slot
    lda DIR_BUF+2,x
    and #$40
    bne @nx                     ; protegido ("<"): no se borra
    jsr name_match
    beq @nx
    jsr dir_extract
    lda #0
    sta chain_mode
    jsr chain_walk              ; liberar sus bloques
    jsr dir_walk_side
    inc scr_count
    jmp @kill
@val:
    ldx dir_slot
    lda DIR_BUF+2,x
    bmi @keep                   ; bit 7 = fichero cerrado
@kill:
    ldx dir_slot
    lda #$00
    sta DIR_BUF+2,x
    lda #$FF
    sta dir_dirty
    jmp @nx
@keep:
    jsr dir_extract
    lda #1
    sta chain_mode
    jsr chain_walk              ; marcar sus bloques
    jsr dir_walk_side
@nx:
    inc dir_slotnum
    lda dir_slotnum
    cmp #8
    bne @slot
    lda dir_dirty
    beq @nowr
    jsr dir_write_cur
    lda fsec_error
    beq @nowr
    lda #25
    jsr set_rw_error
    sec
    rts
@nowr:
    lda dir_link_track
    beq @end
    dec dir_guard
    beq @end
    lda dir_link_track
    sta dir_chain_track
    lda dir_link_sector
    sta dir_chain_sector
    jmp @sec
@end:
    clc
    rts

; dir_walk_side: si la entrada es relativa, recorre tambien sus side sectors
dir_walk_side:
    lda dir_ftype
    and #$07
    cmp #4
    bne @r
    ldx dir_slot
    lda DIR_BUF+21,x
    sta dir_track
    lda DIR_BUF+22,x
    sta dir_sector
    jmp chain_walk
@r:
    rts

;  cmd_scratch: "S:patron[,patron...]". Borra los ficheros que casan y libera
;  sus bloques. Estado 01, FILES SCRATCHED,nn,00 con nn = ficheros borrados.
cmd_scratch:
    jsr disk_wp_check
    bcc @wpok
    lda #26
    jmp set_error
@wpok:
    jsr cmd_find_colon
    bcs @noname
    lda #$00
    sta scr_count
    sta walk_mode
    sta last_track
    jsr cmd_next_name
    beq @report                 ; "S:" sin nombre: nada borrado (01,...,00)
    lda NAME_BUF
    cmp #$A0
    beq @report
    jsr bam_load_chk
    bcs @ret
@pat:
    jsr dir_walk
    bcs @flush                  ; error: conservar lo ya borrado (estado fijado)
    jsr cmd_next_name
    bne @pat
    lda scr_count
    beq @report
    jsr bam_flush_chk
    bcs @ret
@report:
    lda #1
    jsr set_error
    lda scr_count
    cmp #100
    bcc @n
    lda #99
@n:
    sta err_track
@ret:
    rts
@flush:
    lda scr_count
    beq @ret
    lda err_code                ; la BAM debe reflejar los borrados ya escritos
    pha
    lda err_track
    pha
    lda err_sector
    pha
    jsr save_bam_flush
    pla
    sta err_sector
    pla
    sta err_track
    pla
    sta err_code
    rts
@noname:
    lda #34
    jmp set_error

;  cmd_rename: "R:nuevo=viejo". 63 si el nuevo ya existe, 62 si el viejo no.
cmd_rename:
    jsr disk_wp_check
    bcc @wpok
    lda #26
    jmp set_error
@wpok:
    jsr cmd_parse_rename
    lda cmd_error
    bne @syn
    lda NAME_BUF
    cmp #$A0
    beq @noname
    lda NAME_BUF2
    cmp #$A0
    beq @noname
    jsr dir_find_chain          ; primero el viejo: 62 si no esta, exista o no el
    lda dir_found               ; nuevo (como la unidad de referencia)
    jeq @notfound
    ldx #15                     ; el nombre nuevo pasa a NAME_BUF para buscarlo
@cp:
    lda NAME_BUF2,x
    sta NAME_BUF,x
    dex
    bpl @cp
    jsr name_has_wild
    bne @syn33                  ; el nombre nuevo no admite comodines
    jsr dir_find_chain
    lda dir_found
    bne @exists
    lda fsec_error
    bne @rderr
    jsr cmd_parse_rename        ; restaurar NAME_BUF = viejo, NAME_BUF2 = nuevo
    jsr dir_find_chain
    lda dir_found
    beq @notfound
    jsr dir_rename_entry
    jsr dir_write_cur
    lda fsec_error
    bne @wrerr
    rts                         ; estado 00
@notfound:
    lda fsec_error
    bne @rderr
    lda #62
    jmp set_error
@exists:
    lda #63
    jmp set_error
@rderr:
    lda #21
    jmp set_rw_error
@wrerr:
    lda #25
    jmp set_rw_error
@syn:
    lda #30
    jmp set_error
@syn33:
    lda #33
    jmp set_error
@noname:
    lda #34
    jmp set_error

;  cmd_new: "N:nombre,id" formatea el disco: reescribe las 35 pistas (cabeceras
;  con el ID y datos a cero), la BAM y el directorio. "N:nombre" sin ID solo
;  rehace la BAM y el directorio sobre un disco ya formateado conservando su ID.
cmd_new:
    lda #$00
    sta last_track
    jsr cmd_find_colon
    bcc @colon
    jmp @noname
@colon:
    jsr cmd_next_name           ; nombre del disco -> NAME_BUF
    bne @named
    jmp @noname
@named:
    lda NAME_BUF
    cmp #$A0
    bne @go
    jmp @noname
@go:
    lda #$00
    sta ff_full
    ldx cmd_pos
    lda CMD_BUF,x
    beq @keepid                 ; sin ',id'
    sta NAME_BUF2
    lda CMD_BUF+1,x
    bne @id2
    lda #$A0
@id2:
    sta NAME_BUF2+1
    lda #$FF
    sta ff_full                 ; N:nombre,id -> formateo fisico completo
    jmp @fmt
@keepid:
    jsr bam_load_chk            ; ID actual del disco, de la BAM
    bcs @ret
    lda BAM_BUF+162
    sta NAME_BUF2
    lda BAM_BUF+163
    sta NAME_BUF2+1
@fmt:
    jsr disk_wp_check           ; disco protegido -> 26 WRITE PROTECT ON
    bcc @writable
    lda #26
    jmp set_error
@writable:
    lda NAME_BUF2               ; IDs para las cabeceras del formateo
    sta want_id1
    lda NAME_BUF2+1
    sta want_id2
    lda ff_full
    bne @doformat
    jmp @justbam
@doformat:
    jsr disk_format_all         ; reescribe pistas 1..35 (cabeceras + datos a 0)
    lda fsec_error
    beq @justbam
    jmp @fmterr
@fmterr:
    lda #25                     ; fallo de escritura durante el formateo
    jmp set_rw_error
@justbam:
    jsr disk_format_bam
    jsr disk_write_header
    jsr bam_flush_chk
    bcs @ret
    ldx #$00                    ; primer sector de directorio vacio (18/1)
    txa
@z:
    sta DATA_DEC_BUF+1,x
    inx
    bne @z
    lda #$FF
    sta DATA_DEC_BUF+2          ; enlace 00 FF: ultimo sector de la cadena
    lda #18
    sta want_track
    lda #1
    sta want_sector
    jsr save_write_dec_to
    lda fsec_error
    beq @ret
    lda #25
    jmp set_rw_error
@ret:
    rts
@noname:
    lda #34
    jmp set_error

;  cmd_validate: "V". Reconstruye la BAM a partir del directorio: marca los
;  sectores de directorio y las cadenas de los ficheros cerrados, y elimina las
;  entradas de ficheros no cerrados. Conserva el nombre y el ID del disco.
cmd_validate:
    jsr disk_wp_check
    bcc @wpok
    lda #26
    jmp set_error
@wpok:
    jsr bam_load_chk
    bcs @ret
    jsr disk_format_bam         ; bitmap a "todo libre" salvo 18/0 y 18/1
    lda #1
    sta walk_mode
    jsr dir_walk
    bcs @ret
    jsr bam_flush_chk
@ret:
    rts

;  cmd_init: "I". Lee la BAM del disco (21 si no se puede).
cmd_init:
    jsr bam_load_chk
    rts

; ----------------------------------------------------------------------------
;  Acceso directo: ordenes B-* (y U1/U2/UA/UB) y M-*. Los argumentos viajan
;  como bytes binarios en DATA_BUF (no en CMD_BUF): canal, drive, pista, sector.
; ----------------------------------------------------------------------------
;  blk_decode: DATA_BUF = "B-R..." o "BLOCK-READ..." -> A = letra de la orden
;  (R, W, E, P, A, F), X = offset del primer argumento. A = 0 si no vale.
blk_decode:
    lda DATA_BUF+1
    cmp #'-'
    bne @long
    ldx #3
    lda DATA_BUF+2
    jmp @chk
@long:
    lda DATA_BUF+1
    cmp #'L'                    ; "BLOCK-..."
    bne @bad
    ldx #7
    lda DATA_BUF+6
@chk:
    cmp #'R'
    beq @c1
    cmp #'W'
    beq @c1
    cmp #'E'
    beq @c1
    cmp #'P'
    beq @c1
    cmp #'A'
    beq @c1
    cmp #'F'
    bne @bad
@c1:
    tay
@skip:
    cpx data_idx
    bcs @done
    lda DATA_BUF,x
    cmp #'A'                    ; el resto del nombre largo (LETRAS) se salta
    bcc @sep
    cmp #'['
    bcs @sep
    inx
    bne @skip
@sep:
    lda DATA_BUF,x
    cmp #':'
    bne @done
    inx
@done:
    tya
    rts
@bad:
    lda #0
    rts

;  blk_arg: lee un numero decimal (0..255, saturado) de DATA_BUF desde cmd_x.
;  Salta espacios y comas. Sin digitos devuelve 0 y salta el texto hasta el
;  siguiente separador (el DOS real tambien da 0). Preserva Y.
blk_arg:
    ldx cmd_x
@skip:
    cpx data_idx
    bcs @zero
    lda DATA_BUF,x
    cmp #' '
    beq @adv
    cmp #','
    beq @adv
    cmp #$0D
    beq @zero
    bcc @junk
    cmp #'0'
    bcc @junk
    cmp #'9'+1
    bcs @junk
    lda #0
    sta cmd_tmp
@dig:
    cpx data_idx
    bcs @done
    lda DATA_BUF,x
    cmp #'0'
    bcc @done
    cmp #'9'+1
    bcs @done
    sec
    sbc #'0'
    sta cmd_tmp2
    lda cmd_tmp
    cmp #26
    bcs @sat
    asl a                       ; *2
    sta cmd_tmp3
    asl a
    asl a                       ; *8
    clc
    adc cmd_tmp3                ; *10
    clc
    adc cmd_tmp2
    sta cmd_tmp
    inx
    jmp @dig
@sat:
    lda #255
    sta cmd_tmp
    inx
    jmp @dig
@adv:
    inx
    jmp @skip
@junk:
    inx
    cpx data_idx
    bcs @zero
    lda DATA_BUF,x
    cmp #' '
    beq @skip
    cmp #','
    beq @skip
    cmp #$0D
    bne @junk
@zero:
    lda #0
    stx cmd_x
    rts
@done:
    stx cmd_x
    lda cmd_tmp
    rts

;  blk_end: C=0 si tras los argumentos solo quedan espacios, comas o CR.
;  C=1 y estado 30 SYNTAX ERROR si sobra texto (igual que el DOS real).
blk_end:
    ldx cmd_x
@sk:
    cpx data_idx
    bcs @ok
    lda DATA_BUF,x
    cmp #' '
    beq @nx
    cmp #','
    beq @nx
    cmp #$0D
    beq @ok
    lda #30
    jsr set_error
    sec
    rts
@nx:
    inx
    bne @sk
@ok:
    clc
    rts

;  blk_p4 / blk_p3 / blk_p2: 4, 3 o 2 numeros decimales -> cmd_arg0...
blk_p4:
    ldy #0
@l:
    jsr blk_arg
    sta cmd_arg0,y
    iny
    cpy #4
    bne @l
    jmp blk_end
blk_p3:
    ldy #0
@l:
    jsr blk_arg
    sta cmd_arg0,y
    iny
    cpy #3
    bne @l
    jmp blk_end
blk_p2:
    ldy #0
@l:
    jsr blk_arg
    sta cmd_arg0,y
    iny
    cpy #2
    bne @l
    jmp blk_end

;  cmd_block: despacha B-R, B-W, B-E, B-P, B-A y B-F (DATA_BUF, data_idx).
cmd_block:
    lda data_idx
    cmp #3
    bcs @blk_l1
    jmp @bad
@blk_l1:
    jsr blk_decode
    bne @blk_l2
    jmp @bad
@blk_l2:
    sta cmd_let
    stx cmd_x
    cmp #'P'
    beq @p
    cmp #'A'
    beq @af
    cmp #'F'
    beq @af
    ; B-R, B-W, B-E: canal, drive, pista, sector (numeros decimales)
    jsr blk_p4
    bcs @bad
    lda cmd_let
    cmp #'R'
    bne @w
    jmp blk_read
@w:
    cmp #'W'
    bne @e
    jmp blk_write
@e:
    jmp blk_exec
@p:
    jsr blk_p2
    bcs @bad
    jmp blk_pointer
@af:
    jsr blk_p3
    bcs @bad
    lda cmd_let
    cmp #'A'
    bne @f
    jmp blk_alloc
@f:
    jmp blk_free
@bad:
    lda #30
    jmp set_error

;  blk_da_chk: C=0 si cmd_arg0 es un canal "#" abierto; C=1 y estado 70 si no.
blk_da_chk:
    lda cmd_arg0
    beq @no
    cmp #15
    bcs @no
    tax
    dex
    lda ch_state,x
    cmp #CH_DA
    beq @yes
@no:
    lda #70
    jsr set_error
    sec
    rts
@yes:
    clc
    rts

;  blk_ts_ok: C=0 si want_track/want_sector es un bloque fisico valido; C=1 y
;  estado 66 ILLEGAL TRACK OR SECTOR si no.
blk_ts_ok:
    lda want_track
    beq @bad
    cmp #36
    bcs @bad
    jsr disk_sectors_per_track
    cmp want_sector
    bcc @bad
    beq @bad
    clc
    rts
@bad:
    lda #66
    jsr set_rw_error
    sec
    rts

;  blk_read (B-R / U1 / UA): lee el bloque want_track/want_sector al buffer del
;  canal "#" (SAVE_BUF) y deja el puntero directo a 0.
blk_read:
    jsr blk_da_chk
    bcs @ret
    lda cmd_arg1
    bne @drv
    lda cmd_arg2
    sta want_track
    lda cmd_arg3
    sta want_sector
    jsr blk_ts_ok
    bcs @ret
    jsr disk_read_sector_hw
    lda fsec_error
    bne @rderr
    ldx #$00
@cp:
    lda DATA_DEC_BUF+1,x
    sta SAVE_BUF,x
    inx
    bne @cp
    lda #$00
    sta da_ptr
    sta da_state
    lda SAVE_BUF                ; el byte 0 del bloque es el puntero/longitud
    sta da_len
    jmp status_ok
@drv:
    lda #74
    jmp set_error
@rderr:
    lda #21
    jmp set_rw_error
@ret:
    rts

;  blk_read_u1 (U1/UA): lee el bloque y fuerza el puntero a 255: la lectura
;  empieza en el byte 0 del bloque y recorre los 256 sin EOF hasta el final.
blk_read_u1:
    jsr blk_read
    lda err_code
    bne @ret
    lda #$FF
    sta da_ptr
    sta da_len
@ret:
    rts

;  blk_write (B-W / U2 / UB): graba el buffer directo (SAVE_BUF) en el bloque
;  want_track/want_sector. No toca la BAM (igual que el DOS de referencia: los
;  bloques escritos en acceso directo se asignan con B-A).
blk_write:
    jsr blk_da_chk
    bcs @ret
    lda cmd_arg1
    bne @drv
    lda cmd_arg2
    sta want_track
    lda cmd_arg3
    sta want_sector
    jsr blk_ts_ok
    bcs @ret
    jsr disk_wp_check
    bcc @wpok
    lda #26
    jmp set_error
@wpok:
    ldx #$00
@cp:
    lda SAVE_BUF,x
    sta DATA_DEC_BUF+1,x
    inx
    bne @cp
    lda da_ptr                  ; el puntero actual va en el byte 0 del bloque
    sta DATA_DEC_BUF+1
    jsr save_write_dec_to       ; codifica DATA_DEC_BUF y graba want_track/sector
    lda fsec_error
    beq @ok
    lda #25
    jmp set_rw_error
@ok:
    jmp status_ok
@drv:
    lda #74
    jmp set_error
@ret:
    rts

;  blk_write_u2 (U2/UB): graba los 256 bytes del buffer tal cual, incluido el byte 0.
blk_write_u2:
    jsr blk_da_chk
    bcs @ret
    lda cmd_arg1
    bne @drv
    lda cmd_arg2
    sta want_track
    lda cmd_arg3
    sta want_sector
    jsr blk_ts_ok
    bcs @ret
    jsr disk_wp_check
    bcc @wpok
    lda #26
    jmp set_error
@wpok:
    ldx #0
@cp:
    lda SAVE_BUF,x
    sta DATA_DEC_BUF+1,x
    inx
    bne @cp
    jsr save_write_dec_to
    lda fsec_error
    beq @ok
    lda #25
    jmp set_rw_error
@ok:
    jmp status_ok
@drv:
    lda #74
    jmp set_error
@ret:
    rts

;  blk_exec (B-E): lee el bloque al buffer directo y ejecuta el codigo que hay
;  en el (debe acabar en RTS). El buffer esta en SAVE_BUF ($0700).
blk_exec:
    jsr blk_read
    lda err_code
    bne @ret
    jsr SAVE_BUF
    jmp status_ok
@ret:
    rts

;  blk_pointer (B-P): fija el puntero del buffer directo (cmd_arg1).
blk_pointer:
    jsr blk_da_chk
    bcs @ret
    lda cmd_arg1                ; B-P: posicion 1..; el siguiente byte sera ese
    sec
    sbc #1
    sta da_ptr
    lda #$00
    sta da_state
    jmp status_ok
@ret:
    rts

;  blk_alloc (B-A): marca el bloque como ocupado en la BAM (relee y reescribe
;  18/0). Si ya estaba ocupado: 65 NO BLOCK con el siguiente bloque libre en
;  los campos de pista/sector (0,0 si no queda ninguno).
blk_alloc:
    lda cmd_arg0                ; drive (0 = la unidad direccionada)
    bne @drv
    lda cmd_arg1
    sta want_track
    lda cmd_arg2
    sta want_sector
    jsr blk_ts_ok
    bcs @ret
    jsr disk_wp_check
    bcc @wpok
    lda #26
    jmp set_error
@wpok:
    jsr save_bam_load
    lda fsec_error
    beq @bam
    lda #21
    jmp set_rw_error
@bam:
    lda cmd_arg1                ; save_bam_load deja want_track/want_sector en 18/0
    sta bam_track
    sta want_track
    lda cmd_arg2
    sta bam_sector
    sta want_sector
    jsr bam_is_free
    lda bam_result
    beq @busy
    jsr bam_alloc
    jsr save_bam_flush
    lda fsec_error
    beq @ok
    lda #25
    jmp set_rw_error
@ok:
    jmp status_ok
@busy:
    jsr bam_next_free           ; siguiente libre -> err_track/err_sector
    lda #65
    sta err_code
    rts
@drv:
    lda #74
    jmp set_error
@ret:
    rts

;  blk_free (B-F): marca el bloque como libre en la BAM.
blk_free:
    lda cmd_arg0
    bne @drv
    lda cmd_arg1
    sta want_track
    lda cmd_arg2
    sta want_sector
    jsr blk_ts_ok
    bcs @ret
    jsr disk_wp_check
    bcc @wpok
    lda #26
    jmp set_error
@wpok:
    jsr save_bam_load
    lda fsec_error
    beq @bam
    lda #21
    jmp set_rw_error
@bam:
    lda cmd_arg1
    sta bam_track
    lda cmd_arg2
    sta bam_sector
    jsr bam_free_block
    jsr save_bam_flush
    lda fsec_error
    beq @ok
    lda #25
    jmp set_rw_error
@ok:
    jmp status_ok
@drv:
    lda #74
    jmp set_error
@ret:
    rts

;  bam_next_free: busca el siguiente bloque libre de la BAM (BAM_BUF) despues
;  de want_track/want_sector, en orden de pista y sector y sin dar la vuelta.
;  Deja err_track/err_sector (0,0 si no hay).
bam_next_free:
    lda want_track
    sta bam_track
    lda want_sector
    clc
    adc #1
    sta bam_sector
@scan:
    lda bam_track
    cmp #36
    bcs @none
    jsr disk_sectors_per_track  ; A = sectores de bam_track
    cmp bam_sector
    bcc @nexttrack
    beq @nexttrack
    jsr bam_is_free
    lda bam_result
    bne @found
    inc bam_sector
    jmp @scan
@nexttrack:
    inc bam_track
    lda #0
    sta bam_sector
    jmp @scan
@found:
    lda bam_track
    sta err_track
    lda bam_sector
    sta err_sector
    rts
@none:
    lda #0
    sta err_track
    sta err_sector
    rts

; ----------------------------------------------------------------------------
;  Ordenes M-* (memoria de la unidad):
;    M-R LO HI [n]        lee n bytes (1 si no se da) por el canal 15
;    M-W LO HI n datos... escribe n bytes en la memoria
;    M-E LO HI            ejecuta la rutina (debe acabar en RTS)
;  Los datos de M-W viajan como bytes binarios en DATA_BUF.
; ----------------------------------------------------------------------------
cmd_mem:
    lda data_idx
    cmp #3
    bcc @bad
    lda DATA_BUF+1
    cmp #'-'
    bne @bad
    lda DATA_BUF+2
    cmp #'R'
    bne @notr
    jmp @mr
@notr:
    cmp #'W'
    bne @notw
    jmp @mw
@notw:
    cmp #'E'
    bne @bad
    jmp @me
@bad:
    lda #30
    jmp set_error
@mr:
    jsr cm_off
    lda cmd_x
    clc
    adc #2
    sta cmd_tmp                 ; minimo: lo, hi
    lda data_idx
    cmp cmd_tmp
    bcs @mr_ok
    jmp @bad
@mr_ok:
    ldx cmd_x
    lda DATA_BUF,x
    sta mr_ptr
    lda DATA_BUF+1,x
    sta mr_ptr+1
    lda #1
    sta mr_left
    lda cmd_x
    clc
    adc #3
    sta cmd_tmp
    lda data_idx
    cmp cmd_tmp
    bcc @mrc                    ; sin contador: 1 byte
    ldx cmd_x
    lda DATA_BUF+2,x
    cmp #$0D                    ; el CR final del PRINT# no es contador
    beq @mrc
    sta mr_left
@mrc:
    lda #$FF
    sta mr_mode                 ; contador 0 = 256 bytes (mr_left da la vuelta)
@mrok:
    rts
@mw:
    jsr cm_off
    lda cmd_x
    clc
    adc #3
    sta cmd_tmp                 ; minimo: lo, hi, n
    lda data_idx
    cmp cmd_tmp
    bcc @bad
    ldx cmd_x
    lda DATA_BUF,x
    sta mr_ptr
    lda DATA_BUF+1,x
    sta mr_ptr+1
    lda DATA_BUF+2,x
    beq @mwret                  ; 0 bytes: nada que escribir
    sta cmd_arg0                ; n
    txa
    clc
    adc #3
    sta cmd_arg1                ; offset de los datos
    clc
    adc cmd_arg0
    sta cmd_arg2                ; fin de los datos
    lda data_idx
    cmp cmd_arg2
    bcc @bad                    ; faltan datos
    ldx cmd_arg1
    lda mr_ptr+1                ; $77/$78: numero de unidad (manual de usuario)
    bne @plain
    lda mr_ptr
    cmp #$77
    bne @plain
    lda DATA_BUF,x
    and #$1F
    sta iec_dev
    rts
@plain:
    ldy #$00
@cp:
    lda DATA_BUF,x
    sta (mr_ptr),y
    inx
    iny
    cpy cmd_arg0
    bne @cp
@mwret:
    rts
@me:
    jsr cm_off
    lda cmd_x
    clc
    adc #2
    sta cmd_tmp
    lda data_idx
    cmp cmd_tmp
    bcs @me_ok
    jmp @bad
@me_ok:
    ldx cmd_x
    lda DATA_BUF,x
    sta mr_ptr
    lda DATA_BUF+1,x
    sta mr_ptr+1
    ldy #0                     ; la orden queda en $0200, el buffer de ordenes: hay
@mecp:                         ; programas que viajan en el propio M-E
    lda DATA_BUF,y
    sta EXEC_BUF,y
    iny
    cpy #42
    bne @mecp
    jmp (mr_ptr)               ; su RTS vuelve a quien llamo

;  cm_off: cmd_x = 3, o 4 si tras "M-x" viene ':' (formato alternativo del manual)
cm_off:
    ldx #3
    cpx data_idx
    bcs @ret
    lda DATA_BUF+3
    cmp #':'
    bne @ret
    ldx #4
@ret:
    stx cmd_x
    rts

; ----------------------------------------------------------------------------
;  Ordenes U (argumentos binarios en DATA_BUF):
;    U1/UA = B-R (leer bloque), U2/UB = B-W (escribir bloque)
;    U3..U8 / UC..UH = salto a la tabla de $0500, $0503, ... $050F
;    UJ/U: = reset frio; UI/U9 = rearranque
; ----------------------------------------------------------------------------
cmd_user:
    lda data_idx
    cmp #2
    bcs @us_l1
    jmp @bad
@us_l1:
    lda DATA_BUF+1
    cmp #'1'
    beq @u1
    cmp #'A'
    beq @u1
    cmp #'2'
    beq @u2
    cmp #'B'
    beq @u2
    cmp #'J'
    beq @reset
    cmp #':'
    beq @reset
    cmp #'I'
    bne @us_9
    lda DATA_BUF+2              ; "UI+" y "UI-" (velocidad del bus): sin efecto
    cmp #'+'
    beq @speed
    cmp #'-'
    bne @reset
@speed:
    rts
@us_9:
    cmp #'9'
    beq @reset
    cmp #'3'
    bcc @bad
    cmp #'C'
    bcc @num
    cmp #'I'
    bcs @bad
    sec
    sbc #'C'
    jmp @tbl
@num:
    cmp #'9'
    bcs @bad
    sec
    sbc #'3'
@tbl:
    sta cmd_tmp                 ; 0..5 -> $0500 + 3*n
    asl a
    clc
    adc cmd_tmp
    sta mr_ptr
    lda #$05
    sta mr_ptr+1
    jmp (mr_ptr)
@u1:
    lda #'R'
    bne @ugo                    ; siempre
@u2:
    lda #'W'
@ugo:
    sta cmd_let
    ldx #2
    lda data_idx
    cmp #3
    bcc @unocol
    lda DATA_BUF+2
    cmp #':'
    bne @unocol
    inx
@unocol:
    stx cmd_x
    jsr blk_p4                  ; canal, drive, pista, sector (decimales)
    bcs @bad
    lda cmd_let
    cmp #'R'
    bne @uw
    jmp blk_read_u1
@uw:
    jmp blk_write_u2
@bad:
    lda #30
    jmp set_error
@reset:
    jmp reset

; ----------------------------------------------------------------------------
;  COPY: "C[drive]:destino=origen[,origen...]". Copia un fichero o concatena
;  varios SEQ en un fichero nuevo de la misma unidad. El destino no puede
;  existir (63). Copia bloque a bloque; el bloque origen se lleva a DIR_BUF
;  (libre durante la copia) para que la escritura pueda usar DATA_DEC_BUF.
; ----------------------------------------------------------------------------
cmd_copy:
    jsr chan_any_write          ; la copia usa SAVE_BUF y el estado del SAVE
    bcc @nochw
    lda #70
    jmp set_error
@nochw:
    lda da_sa
    beq @nodabuf
    lda #70
    jmp set_error
@nodabuf:
    jsr disk_wp_check
    bcc @wpok
    lda #26
    jmp set_error
@wpok:
    lda #$00
    sta open_repl
    ldx #1                      ; destino: tras "C...:" hasta '='
@find:
    lda CMD_BUF,x
    bne @find_c
    jmp @syn
@find_c:
    cmp #':'
    bne @find_eq
    jmp @colon
@find_eq:
    cmp #'='
    bne @find_n
    jmp @syn
@find_n:
    inx
    bne @find
    jmp @syn
@colon:
    inx
    ldy #0
@dn:
    lda CMD_BUF,x
    bne @dn_c
    jmp @syn
@dn_c:
    cmp #'='
    bne @dn_neq
    jmp @deq
@dn_neq:
    cpy #16
    bcs @dn2
    sta NAME_BUF,y
    iny
@dn2:
    inx
    bne @dn
    jmp @syn
@deq:
    cpy #16
    beq @dpad
    lda #$A0
@dpl:
    sta NAME_BUF,y
    iny
    cpy #16
    bne @dpl
@dpad:
    stx cp_pos                  ; posicion del '=': los origenes siguen
    lda NAME_BUF
    cmp #$A0
    bne @nm_ok
    jmp @noname
@nm_ok:
    jsr name_has_wild
    beq @nw_ok
    jmp @syn33
@nw_ok:
    ldx #15                     ; el nombre del destino pasa a save_name
@cpnm:
    lda NAME_BUF,x
    sta save_name,x
    dex
    bpl @cpnm
    jsr file_save_open          ; NAME_BUF = destino (63/72/26/21 lo fijan)
    lda save_active
    beq @open_fail
    lda #$00
    sta cp_flag
    jmp @next
@open_fail:
    jmp @ret
@next:
    jsr cpy_next                ; siguiente origen -> NAME_BUF
    bcc @cy_ok
    jmp @syn_abort
@cy_ok:
    jsr dir_find_chain
    lda dir_found
    beq @notfound
    jmp @found
@notfound:
    lda fsec_error
    beq @nferr
    jmp @rderr
@nferr:
    lda #62
    jmp @abort_err
@found:
    lda dir_ftype
    and #$07
    cmp #4                      ; REL no se copia con COPY
    bne @notrel
    jmp @mismatch
@notrel:
    lda cp_flag
    beq @first
    jmp @concat
@first:
    lda dir_ftype
    and #$07
    ora #$80
    sta save_ftype
    jmp @copy
@concat:
    lda save_ftype              ; solo se concatenan ficheros SEQ
    cmp #FTYPE_SEQ_CLOSED
    beq @cat_src
    jmp @mismatch
@cat_src:
    lda dir_ftype
    and #$07
    cmp #1
    beq @copy
    jmp @mismatch
@copy:
    lda #$FF
    sta cp_flag
    lda dir_track
    sta want_track
    lda dir_sector
    sta want_sector
    lda #<683
    sta chain_lim
    lda #>683
    sta chain_lim+1
@blk:
    jsr disk_read_sector_hw
    lda fsec_error
    beq @blk_ok
    jmp @rderr
@blk_ok:
    ldx #$00
@cpb:
    lda DATA_DEC_BUF+1,x
    sta DIR_BUF,x
    inx
    bne @cpb
    lda DIR_BUF+0
    sta file_next_track
    lda DIR_BUF+1
    sta file_next_sector
    lda file_next_track
    bne @full
    lda DIR_BUF+1
    sec
    sbc #1
    sta cp_n
    jmp @emit
@full:
    lda #254
    sta cp_n
@emit:
    lda #$00
    sta cp_idx
@byte:
    ldy cp_idx
    lda DIR_BUF+2,y
    jsr file_save_byte
    inc cp_idx
    lda cp_idx
    cmp cp_n
    bne @byte
    lda save_active
    bne @still
    jmp @ret                    ; disco lleno a mitad (72 ya fijado)
@still:
    lda file_next_track
    beq @srcdone
    sta want_track
    lda file_next_sector
    sta want_sector
    lda chain_lim
    bne @cl
    lda chain_lim+1
    bne @cl
    jmp @rderr_abort            ; cadena rota o en bucle
@cl:
    dec chain_lim
    jmp @blk
@srcdone:
    ldy cp_pos
    lda CMD_BUF,y
    cmp #','
    beq @more
    jmp @finish
@more:
    sty cp_pos
    jmp @next
@finish:
    jsr file_save_close
    rts
@syn_abort:
    lda #30
@abort_err:
    jsr set_error
    jmp @abort
@mismatch:
    lda #64
    jmp @abort_err
@rderr:
    lda #21
    jsr set_rw_error
    jmp @abort
@rderr_abort:
    lda #21
    jsr set_rw_error
@abort:
    lda #$00                    ; se abandona sin cerrar: la BAM del disco no
    sta save_active             ; se toca y no queda entrada en el directorio
    sta save_append
@ret:
    rts
@syn:
    lda #30
    jmp set_error
@syn33:
    lda #33
    jmp set_error
@noname:
    lda #34
    jmp set_error

;  cpy_next: lee el siguiente nombre de origen de CMD_BUF en cp_pos (salta el
;  prefijo opcional "d:"), lo copia a NAME_BUF (16, relleno $A0) y deja cp_pos
;  en la ',' siguiente o en el final. C=1 si no hay nombre.
cpy_next:
    ldx cp_pos
    inx                         ; saltar el '=' o la ',' anterior
@skip:
    lda CMD_BUF,x
    beq @noname
    cmp #','
    beq @noname
    cmp #':'
    bne @dig
    inx
    jmp @name
@dig:
    cmp #'0'
    bcc @name
    cmp #'9'+1
    bcs @name
    lda CMD_BUF+1,x
    cmp #':'
    bne @name
    inx
    inx
    jmp @name
@name:
    ldy #0
@cp:
    lda CMD_BUF,x
    beq @end
    cmp #','
    beq @end
    cpy #16
    bcs @cp2
    sta NAME_BUF,y
    iny
@cp2:
    inx
    bne @cp
@end:
    stx cp_pos
    cpy #16
    beq @ok
    lda #$A0
@pl:
    sta NAME_BUF,y
    iny
    cpy #16
    bne @pl
@ok:
    lda NAME_BUF
    cmp #$A0
    beq @noname
    clc
    rts
@noname:
    sec
    rts

; ----------------------------------------------------------------------------
;  Canal de fichero (OPEN 1..14). El nombre llega como "[@][0:]nombre[,tipo[,modo]]"
;  (formato del manual de usuario de la unidad): tipo S, P, U o R; modo R, W, A
;  o M. Hay un solo canal de fichero a la vez (70 NO CHANNEL si ya hay otro).
; ----------------------------------------------------------------------------
;  chan_parse: separa DATA_BUF (data_idx bytes) en NAME_BUF (16, relleno $A0),
;  open_type, open_mode y open_repl. A = $00 si el nombre esta vacio.
chan_parse:
    lda #$00
    sta open_type
    sta open_mode
    sta open_repl
    sta open_len
    ldx #$00
    cpx data_idx
    jeq @empty
    lda DATA_BUF
    cmp #'@'
    bne @colon
    lda #$FF
    sta open_repl
    inx                         ; saltar '@'
@colon:
    stx cmd_pos                 ; si hay ':' antes de la primera ',' el nombre
@fc:                            ; empieza detras (prefijo de unidad "0:")
    cpx data_idx
    beq @nocolon
    lda DATA_BUF,x
    cmp #','
    beq @nocolon
    inx
    cmp #':'
    bne @fc
    stx cmd_pos
@nocolon:
    ldx cmd_pos
    ldy #$00
@nm:
    cpx data_idx
    beq @pad
    lda DATA_BUF,x
    inx
    cmp #','
    beq @pad
    cpy #16
    bcs @nm                     ; truncar a 16
    sta NAME_BUF,y
    iny
    bne @nm                     ; siempre
@pad:
    sty list_dig                ; longitud del nombre
    lda #$A0
@pl:
    cpy #16
    beq @opts
    sta NAME_BUF,y
    iny
    bne @pl                     ; siempre
@opts:                          ; cada campo se clasifica por su letra:
    jsr @next_opt               ; S, P, U, L son tipos; R, W, A, M son modos
    jsr @classify               ; ("NOMBRE,W" es un modo, no un tipo)
    jsr @next_opt
    ldy open_type
    cpy #'L'
    bne @opt2
    sta open_len                ; ",L," y la longitud de registro en binario
    jmp @optd
@opt2:
    jsr @classify
@optd:
    lda list_dig
    rts
@classify:
    beq @cdone
    cmp #'S'
    beq @ctype
    cmp #'P'
    beq @ctype
    cmp #'U'
    beq @ctype
    cmp #'L'
    beq @ctype
    cmp #'R'
    beq @cmode
    cmp #'W'
    beq @cmode
    cmp #'A'
    beq @cmode
    cmp #'M'
    bne @cdone                  ; letra desconocida: se ignora
@cmode:
    sta open_mode
    rts
@ctype:
    sta open_type
@cdone:
    rts
@empty:
    lda #$00
    rts
;  @next_opt: primer caracter del siguiente campo tras ',' (0 si no hay).
;  X apunta a la posicion tras la ',' (o al final).
@next_opt:
    cpx data_idx
    bcs @none
    dex                         ; el caracter anterior debe ser ','
    lda DATA_BUF,x
    inx
    cmp #','
    bne @none
    lda DATA_BUF,x              ; letra del campo
    pha
@skip:                          ; avanzar hasta la siguiente ',' (o el final)
    cpx data_idx
    beq @got
    lda DATA_BUF,x
    inx
    cmp #','
    bne @skip
@got:
    pla
    rts
@none:
    lda #$00
    rts

;  chan_open: abre el fichero del OPEN pendiente (open_sa) con el nombre recibido.
;  Lectura: lo localiza y deja la lectura en su primer bloque (canales 1..14,
;  todos los que se quieran). Escritura: inicia la grabacion (comprobaciones de
;  SAVE: comodines 33, existente 63, lleno 72); solo un canal de escritura a la
;  vez (70 NO CHANNEL si ya hay otro). Reabrir un canal lo cierra antes.
chan_open:
    lda #$00
    sta open_pending
    jsr rel_sync
    lda #$FF                    ; "$..." en el canal 0: listado; en otro, la BAM y
    sta ls_tmp                  ; el directorio en crudo, como un fichero en 18/0
    sta star_only
    ldx data_idx
    beq @nodir
    lda DATA_BUF
    cmp #'*'                    ; "*" a secas con un LOAD: el ultimo programa
    bne @nostar
    stx star_only
@nostar:
    cmp #'$'
    bne @nodir
    lda #$00
    sta ls_tmp
    lda open_sa
    cmp #15
    bne @nodir
    jsr ls_open
    bcs @baddrv
@nodir:
    jsr chan_parse
    pha
    lda #$00
    sta data_idx
    pla
    bne @named
    lda #34                     ; sin nombre
    jmp @err
@named:
    ldx open_sa                 ; reabrir un canal lo cierra primero (si era
    dex                         ; de escritura, se completa como un CLOSE)
    lda ch_state,x
    beq @free
    cmp #CH_WRITE
    bne @clr0
    jsr file_save_close
    lda #$00
    sta ch_sa
    ldx open_sa
    dex
    jmp @clr
@clr0:
    cmp #CH_REL
    bne @clr
    jsr rel_close
    ldx open_sa
    dex
@clr:
    lda #CH_NONE
    sta ch_state,x
    lda #$00
    sta ch_eof,x
    lda da_sa                   ; si era el canal directo, soltar el buffer
    cmp open_sa
    bne @clr2
    jsr da_close
@clr2:
    lda rd_cur_sa
    cmp open_sa
    bne @free
    lda #$00
    sta rd_cur_sa
    sta rd_state
@free:
    lda ls_tmp
    bne @nodir2
    lda open_sa
    cmp #15
    beq @listing
    lda #18
    sta dir_track
    lda #0
    sta dir_sector
    jmp @closed
@listing:
    lda #CH_DIR
    jmp @opened
@baddrv:
    lda #$00
    sta data_idx
    lda #74
    jmp @err
@nodir2:
    lda NAME_BUF                ; "#": canal de acceso directo (buffer de 256 B)
    cmp #'#'
    beq @openda
    lda open_mode               ; modo por defecto: escritura en el canal 1
    bne @mode                   ; (SAVE), lectura en los demas
    lda #'R'
    ldx open_sa
    cpx #1
    bne @setm
    lda #'W'
@setm:
    sta open_mode
@mode:
    lda open_type
    bne @typed
    lda open_sa
    cmp #15
    bne @typed
    lda #'P'                    ; LOAD: un programa, salvo que diga otra cosa
    sta open_type
@typed:
    lda open_type
    cmp #'L'
    bne @notrel
    jmp @rel
@notrel:
    lda open_mode
    cmp #'R'
    bne @notr
    jmp @read
@notr:
    cmp #'W'
    bne @notw
    jmp @write
@notw:
    cmp #'A'
    bne @read_m
    jmp @append
@read_m:
    jmp @read                   ; M: como R, pero admite un fichero sin cerrar
;  @openda: OPEN de un canal "#". Solo hay un buffer directo (SAVE_BUF): no se
;  puede abrir si ya hay un canal directo, ni mientras hay un fichero abierto
;  para escritura (ese tambien usa SAVE_BUF).
@openda:
    jsr chan_any_write
    bcc @da_w
    lda #70
    jmp @err
@da_w:
    lda da_sa
    beq @da_ok
    lda #70
    jmp @err
@da_ok:
    lda open_sa
    sta da_sa
    lda #$00
    ldx #$00
@dacl:
    sta SAVE_BUF,x              ; buffer directo vacio: byte 0 = puntero = 0
    inx
    bne @dacl
    sta da_ptr
    sta da_state
    sta da_len
    lda #CH_DA
    jmp @opened
@write:
    jsr chan_any_write          ; solo un canal de escritura a la vez
    bcc @wcok
    lda #70
    jmp @err
@wcok:
    lda da_sa                   ; el buffer directo usa SAVE_BUF
    beq @wdaok
    lda #70
    jmp @err
@wdaok:
    lda open_type               ; tipo de la entrada nueva
    cmp #'S'
    beq @wseq
    cmp #'U'
    beq @wusr
    cmp #'P'
    beq @wprg
    lda open_sa                 ; sin tipo: PRG en el canal 1 (SAVE), SEQ en el
    cmp #1                      ; resto
    beq @wprg
@wseq:
    lda #FTYPE_SEQ_CLOSED
    bne @wset                   ; siempre
@wusr:
    lda #FTYPE_USR_CLOSED
    bne @wset                   ; siempre
@wprg:
    lda #FTYPE_PRG_CLOSED
@wset:
    sta save_ftype
    jsr file_save_open          ; fija el estado si no puede (33, 63, 21, 72)
    lda save_active
    bne @wgo
    jmp @ret
@wgo:
    lda #CH_WRITE
    jmp @opened                 ; siempre
@read:
    jsr dir_find_chain          ; en lectura se admiten comodines
    lda dir_found
    bne @found
    lda fsec_error
    beq @nf
    lda #21
    jsr set_rw_error
    jmp status_set
@nf:
    lda #62
    jmp @err
@found:
    jsr chan_type_ok            ; tipo pedido distinto del fichero: 64
    bcc @tok
@mism:
    lda #64
    jmp @err
@tok:
    lda dir_ftype
    bmi @typeok
    lda open_mode               ; fichero sin cerrar: solo con el modo M
    cmp #'M'
    beq @typeok
    lda #60
    jmp @err
@typeok:
    lda dir_ftype
    and #$07
    cmp #4
    jeq @relopen                ; un relativo se abre tambien sin ",L"
    lda open_sa
    cmp #15
    bne @closed
    lda star_only               ; LOAD "*": si el disco es el mismo, el ultimo
    cmp #1                      ; programa cargado o grabado
    bne @setlast
    lda last_track
    beq @setlast
    lda HEADER_BUF+4
    cmp last_id
    bne @setlast
    lda HEADER_BUF+5
    cmp last_id+1
    bne @setlast
    lda last_track
    sta dir_track
    lda last_sector
    sta dir_sector
@setlast:
    jsr last_set
@closed:
    ldx open_sa
    dex
    lda dir_track
    sta ch_track,x
    lda dir_sector
    sta ch_sector,x
    lda #2
    sta ch_pos,x
    lda #$00
    sta ch_eof,x                ; primer bloque por cargar
    lda #CH_READ
@opened:
    ldx open_sa
    dex
    sta ch_state,x
    lda #$00
    sta ch_eof,x
    lda ch_state,x
    cmp #CH_WRITE
    bne @okdone
    lda open_sa
    sta ch_sa
    ldx #15                     ; el nombre lo necesitara el CLOSE: guardarlo
@cpnm:
    lda NAME_BUF,x
    sta save_name,x
    dex
    bpl @cpnm
@okdone:
    jmp status_ok
@append:
    jsr chan_any_write
    bcc @acok
    lda #70
    jmp @err
@acok:
    lda da_sa                   ; el buffer directo usa SAVE_BUF
    beq @adaok
    lda #70
    jmp @err
@adaok:
    jsr dir_find_chain          ; el fichero debe existir
    lda dir_found
    bne @afound
    lda fsec_error
    bne @rderr
    lda #62
    jmp @err
@afound:
    jsr chan_type_ok
    bcs @amis
    lda dir_ftype
    and #$07
    cmp #4
    bne @aok
@amis:
    lda #64
    jmp @err
@aok:
    jsr file_append_open        ; fija el estado si no puede (21, 72)
    lda save_active
    beq @ret
    lda #CH_WRITE
    jmp @opened
@rderr:
    lda #21
    jsr set_rw_error
    jmp status_set
@rel:                           ; ",L[,longitud]": abrir o crear un relativo
    lda rel_sa                  ; solo uno a la vez, como la unidad de referencia
    beq @relone
    lda #70
    bne @err                    ; siempre
@relone:
    jsr dir_find_chain
    lda dir_found
    bne @relf
    lda fsec_error
    beq @relnew
    jmp @rderr
@relnew:
    jsr rel_create
    bcs @ret
    jsr dir_find_chain
    lda dir_found
    beq @ret
@relf:
    lda dir_ftype
    and #$07
    cmp #4
    beq @relopen
    lda #64
    bne @err                    ; siempre
@relopen:
    lda rel_sa
    beq @relgo
    lda #70
    bne @err                    ; siempre
@relgo:
    jsr rel_open
    bcs @ret
    lda #CH_REL
    jmp @opened
@err:
    jsr set_error
    jmp status_set
@ret:
    rts

; last_set: dir_track/dir_sector pasan a ser el ultimo programa
last_set:
    lda dir_track
    sta last_track
    lda dir_sector
    sta last_sector
    lda HEADER_BUF+4
    sta last_id
    lda HEADER_BUF+5
    sta last_id+1
    rts

;  chan_any_write: C = 1 si algun canal esta abierto para escritura.
chan_any_write:
    ldx #13
@l:
    lda ch_state,x
    cmp #CH_WRITE
    beq @yes
    dex
    bpl @l
    clc
    rts
@yes:
    sec
    rts

;  chan_type_ok: C = 0 si open_type (0 = cualquiera) casa con el tipo de la
;  entrada encontrada (dir_ftype), C = 1 si no. La letra del tipo es la primera
;  de su nombre en ftype_tab (DEL SEQ PRG USR REL).
chan_type_ok:
    lda open_type
    beq @ok
    lda dir_ftype
    and #$07
    sta list_dig
    asl a
    clc
    adc list_dig
    tax
    lda ftype_tab,x
    cmp open_type
    bne @no
@ok:
    clc
    rts
@no:
    sec
    rts

;  file_append_open: prepara la escritura al final del fichero encontrado
;  (dir_track/sector, dir_blocks, dir_ftype). Recorre su cadena hasta el ultimo
;  bloque y lo deja en SAVE_BUF para seguir llenandolo; si estaba lleno, enlaza
;  ya uno nuevo. Al cerrar se actualiza el tamano de la entrada existente.
file_append_open:
    lda #$00
    sta save_err
    sta save_active
    jsr disk_wp_check
    bcc @wpok
    lda #26
    jsr set_error
    jsr status_set
    lda #$FF
    sta save_err
    rts
@wpok:
    lda dir_track
    sta save_first_track
    sta file_next_track
    lda dir_sector
    sta save_first_sector
    sta file_next_sector
    lda dir_blocks_lo
    sta save_blocks_lo
    lda dir_blocks_hi
    sta save_blocks_hi
    lda dir_ftype
    sta save_ftype
    jsr bam_load_chk
    bcs @fail
    lda #<683
    sta chain_lim
    lda #>683
    sta chain_lim+1
@walk:
    jsr disk_link_valid
    beq @bad
    lda file_next_track
    sta want_track
    sta save_cur_track
    lda file_next_sector
    sta want_sector
    sta save_cur_sector
    jsr disk_read_sector_hw
    lda fsec_error
    bne @rd
    lda DATA_DEC_BUF+1          ; pista 0: ultimo bloque
    beq @last
    sta file_next_track
    lda DATA_DEC_BUF+2
    sta file_next_sector
    lda chain_lim
    bne @dl
    dec chain_lim+1
@dl:
    dec chain_lim
    lda chain_lim
    ora chain_lim+1
    bne @walk
@bad:
    lda #66                     ; cadena rota o en bucle
    jsr set_error
    jmp @fail
@rd:
    lda #21
    jsr set_rw_error
@fail:
    jsr status_set
    lda #$FF
    sta save_err
    rts
@last:
    ldx #$00                    ; ultimo bloque -> SAVE_BUF
@cp:
    lda DATA_DEC_BUF+1,x
    sta SAVE_BUF,x
    inx
    bne @cp
    lda DATA_DEC_BUF+2          ; offset del ultimo byte util: se sigue detras
    clc
    adc #1
    sta save_idx
    lda #$FF
    sta save_active
    sta save_append
    lda save_idx
    bne @ready
    jsr save_alloc_block        ; bloque lleno: enlazar ya el siguiente
    lda alloc_ok
    bne @link
    lda #72
    jsr set_error
    lda #$00
    sta save_active
    sta save_append
    jmp @fail
@link:
    lda alloc_track
    sta SAVE_BUF+0
    lda alloc_sector
    sta SAVE_BUF+1
    jsr save_write_cur
    lda alloc_track
    sta save_cur_track
    lda alloc_sector
    sta save_cur_sector
    inc save_blocks_lo
    bne @nc
    inc save_blocks_hi
@nc:
    lda #2
    sta save_idx
@ready:
    rts

;  rd_switch: carga en rd_* el contexto de lectura del canal iec_sa (1..14).
;  Si habia otro canal activo, guarda antes el suyo en sus arrays. El bloque
;  en curso no se conserva (rd_state = 0 salvo fin de fichero): rd_ensure lo
;  vuelve a leer de disco si hace falta.
rd_switch:
    lda rd_cur_sa
    cmp iec_sa
    beq @ret                    ; ya es el canal activo
    tax
    beq @load                   ; rd_cur_sa = 0: nada que guardar
    dex
    lda rd_track
    sta ch_track,x
    lda rd_sector
    sta ch_sector,x
    lda rd_pos
    sta ch_pos,x
    lda rd_state
    cmp #2
    lda #$00
    bcc @sf
    lda #$FF
@sf:
    sta ch_eof,x
@load:
    ldx iec_sa
    dex
    lda ch_track,x
    sta rd_track
    lda ch_sector,x
    sta rd_sector
    lda ch_pos,x
    sta rd_pos
    lda #$00
    sta rd_state
    lda ch_eof,x
    beq @set
    lda #2
    sta rd_state
@set:
    lda iec_sa
    sta rd_cur_sa
@ret:
    rts

;  rd_ensure: deja en DATA_DEC_BUF el bloque en curso de la lectura. Si otra
;  operacion de disco lo piso (dsk_gen cambio), lo relee. Fija rd_end y rd_last.
;  C = 1 si hubo error de lectura (estado 21 fijado).
rd_ensure:
    lda rd_state
    beq @load
    lda rd_gen
    cmp dsk_gen
    beq @ok
@load:
    lda rd_track
    sta want_track
    lda rd_sector
    sta want_sector
    jsr disk_read_sector_hw
    lda fsec_error
    bne @err
    lda dsk_gen
    sta rd_gen
    lda #1
    sta rd_state
    lda DATA_DEC_BUF+1          ; enlace: pista 0 = ultimo bloque
    beq @last
    lda #255
    sta rd_end
    lda #$00
    sta rd_last
    clc
    rts
@last:
    lda DATA_DEC_BUF+2          ; offset del ultimo byte util
    sta rd_end
    lda #$FF
    sta rd_last
@ok:
    clc
    rts
@err:
    lda #21
    jsr set_rw_error
    jsr status_set
    sec
    rts

;  iec_talk_read: envia el fichero abierto para lectura desde la posicion en
;  curso. El ultimo byte del fichero lleva EOI. Si el host corta con ATN (GET#
;  pide un byte por TALK) la posicion se conserva. Acabado el fichero, no se
;  envia nada mas (el host termina por tiempo).
iec_talk_read:
    jsr iec_turnaround
    lda iec_abort
    bne @ret
@loop:
    lda rd_state
    cmp #2
    beq @eof                    ; fichero ya entregado entero
    jsr rd_ensure
    bcs @eof
    lda rd_pos                  ; bloque sin bytes pendientes (ultimo vacio)
    cmp rd_end
    beq @have
    bcs @eof
@have:
    ldx rd_pos
    lda DATA_DEC_BUF+1,x
    sta iec_out
    lda #$00                    ; EOI solo en el ultimo byte del fichero
    ldx rd_last
    beq @seteoi
    ldx rd_pos
    cpx rd_end
    bne @seteoi
    lda #$FF
@seteoi:
    sta iec_send_eoi
    jsr iec_send_byte
    lda iec_abort
    bne @ret                    ; ATN: el byte no se consumio
    lda iec_send_eoi
    bne @done                   ; era el ultimo
    lda rd_pos
    cmp rd_end
    beq @nextblk
    inc rd_pos
    jmp @loop
@nextblk:
    lda DATA_DEC_BUF+1          ; siguiente bloque de la cadena (el buffer es el
    sta rd_track                ; bloque en curso: acaba de usarse)
    lda DATA_DEC_BUF+2
    sta rd_sector
    lda #2
    sta rd_pos
    lda #$00
    sta rd_state
    jmp @loop
@done:
    lda #2
    sta rd_state
    rts
@eof:
    lda #2
    sta rd_state
    jsr iec_release
@ret:
    rts

; ----------------------------------------------------------------------------
;  Canal "#" (acceso directo). El buffer de 256 bytes es SAVE_BUF (solo puede
;  haber un canal directo, y no a la vez que un canal de escritura: los dos
;  usan el mismo espacio). da_ptr es el puntero dentro del buffer; da_state se
;  pone a 1 cuando el buffer ya se entrego entero por TALK.
; ----------------------------------------------------------------------------
;  da_close: suelta el canal directo (CLOSE o reapertura del mismo canal).
da_close:
    lda #$00
    sta da_sa
    sta da_state
    rts

;  da_talk: transmite el buffer directo como talker (TALK sobre el canal "#").
;  La posicion es da_ptr (ultima accedida); se lee en da_ptr+1, con vuelta de
;  255 a 0. El byte en la posicion da_len (puntero guardado en el bloque o
;  longitud escrita) lleva EOI y la posicion vuelve al principio. Como en las
;  lecturas de fichero, si el host corta con ATN entre bytes (GET# pide un TALK
;  por byte) la posicion se conserva hasta el siguiente TALK.
da_talk:
    jsr iec_turnaround
    lda iec_abort
    bne @ret
@loop:
    ldx da_ptr
    inx                         ; siguiente posicion del buffer (da_ptr+1)
    lda SAVE_BUF,x
    sta iec_out
    lda #$00
    sta iec_send_eoi
    cpx da_len
    bne @go
    lda #$FF
    sta iec_send_eoi
@go:
    txa
    pha
    jsr iec_send_byte
    pla
    tax
    lda iec_abort
    bne @ret                    ; ATN: el byte no se consumio
    lda iec_send_eoi
    bne @eof
    stx da_ptr
    jmp @loop
@eof:
    lda #$00                    ; tras el EOF se vuelve al principio
    sta da_ptr
@ret:
    rts

.segment "CODE2"
; ----------------------------------------------------------------------------
;  Directorio por el canal 0 (LOAD "$" u OPEN x,8,0,"$..."). Se genera linea a
;  linea en LIST_BUF segun el host la va pidiendo, asi que no hay limite de
;  ficheros. Cada linea ocupa 32 bytes, como en la unidad de referencia. Los
;  patrones ("$0:A*,B*=S") se guardan en LS_PAT, la parte alta de DATA_BUF.
; ----------------------------------------------------------------------------
;  ls_open: DATA_BUF = "$[0][:][patron[=tipo][,...]]", data_idx bytes en X.
;  C = 1 si la unidad pedida no es la 0.
ls_open:
    lda #$00                    ; terminar el texto
    cpx #100
    bcc @len
    ldx #100
@len:
    sta DATA_BUF,x
    ldx #1
    lda DATA_BUF,x
    cmp #'0'
    bcc @nodrv
    cmp #':'                    ; '0'..'9'
    bcs @nodrv
    ldy DATA_BUF+2              ; una cifra sola o seguida de ':' es la unidad
    beq @drv
    cpy #':'
    bne @nodrv
@drv:
    inx
    cmp #'0'
    beq @nodrv
    sec
    rts
@nodrv:
    lda DATA_BUF,x
    cmp #':'
    bne @cp
    inx
@cp:
    ldy #$00
@l:
    lda DATA_BUF,x
    sta LS_PAT,y
    beq @end
    inx
    iny
    bne @l                      ; siempre
@end:
    sta ls_pos
    sta ls_len
    lda #1
    sta ls_state
    clc
    rts

;  ls_talk: envia el listado desde donde quedo. EOI en el ultimo byte.
ls_talk:
    jsr iec_turnaround
    lda #$00
    sta ls_ok                   ; DIR_BUF pudo cambiar desde el ultimo TALK
    lda iec_abort
    bne @ret
@loop:
    lda ls_pos
    cmp ls_len
    bcc @send
    lda ls_state
    beq @dead
    jsr ls_next
    lda ls_len
    beq @dead
@send:
    ldx ls_pos
    lda LIST_BUF,x
    sta iec_out
    inx
    lda #$00
    ldy ls_state
    bne @eoi
    cpx ls_len
    bne @eoi
    lda #$FF
@eoi:
    sta iec_send_eoi
    jsr iec_send_byte
    lda iec_abort
    bne @ret                    ; ATN: el byte no se consumio
    inc ls_pos
    lda iec_send_eoi
    beq @loop
@ret:
    rts
@dead:
    jmp iec_release

;  ls_next: genera la linea siguiente. ls_state: 1 titulo, 2 entradas, 0 acabado.
ls_next:
    jsr rel_sync
    lda #$00
    sta ls_pos
    sta ls_len
    lda #<LIST_BUF
    sta list_ptr
    lda #>LIST_BUF
    sta list_ptr+1
    lda ls_state
    cmp #1
    bne @entry
    jsr bam_load_chk
    bcs @err
    lda #$01                    ; direccion de carga $0401
    jsr list_put
    lda #$04
    jsr list_put
    jsr dir_make_title_line
    lda #1
    sta ls_sec
    lda #$00
    sta ls_slot
    lda #19
    sta ls_guard
    lda #2
    sta ls_state
    bne @done                   ; siempre
@err:
    jsr status_set
    lda #$00
    sta ls_state
    rts
@entry:
    lda ls_state
    cmp #3
    beq @last
    lda ls_ok
    bne @scan
    lda #18
    sta want_track
    lda ls_sec
    sta want_sector
    jsr rel_rd
    bcs @last                   ; sector ilegible: terminar el listado
    ldx #$00
@cp:
    lda DATA_DEC_BUF+1,x
    sta DIR_BUF,x
    inx
    bne @cp
    lda #$FF
    sta ls_ok
@scan:
    lda ls_slot
    sta dir_slot
    tax
    lda DIR_BUF+2,x
    beq @skip
    jsr ls_match
    beq @skip
    jsr dir_make_listing_line
    jsr @adv
    jmp @done
@skip:
    jsr @adv
    lda ls_state
    cmp #2
    bne @last
    lda ls_ok
    beq @entry
    bne @scan                   ; siempre
@last:
    jsr dir_make_free_line
    jsr dir_make_end
    lda #$00
    sta ls_state
    beq @len                    ; siempre
@done:
@len:
    lda list_ptr
    sec
    sbc #<LIST_BUF
    sta ls_len
    rts
@adv:                           ; slot siguiente; ls_state = 3 al acabar la cadena
    lda ls_slot
    clc
    adc #32
    sta ls_slot
    bne @ar
    sta ls_ok
    lda DIR_BUF+1
    sta ls_sec
    lda DIR_BUF
    beq @af
    dec ls_guard
    bne @ar
@af:
    lda #3
    sta ls_state
@ar:
    rts

;  ls_match: Z = 0 si la entrada dir_slot casa con alguno de los patrones de LS_PAT
;  (o no hay ninguno).
ls_match:
    ldx #$00
    lda LS_PAT
    jeq @yes
@pat:
    ldy #$00
    lda LS_PAT,x
    jeq @no
    lda LS_PAT+1,x              ; prefijo de unidad en cada patron
    cmp #':'
    bne @nm
    inx
    inx
@nm:
    lda LS_PAT,x
    beq @pad
    cmp #','
    beq @pad
    cmp #'='
    beq @pad
    inx
    cpy #16
    bcs @nm
    sta NAME_BUF,y
    iny
    bne @nm                     ; siempre
@pad:
    lda #$A0
@pd:
    cpy #16
    bcs @cmp
    sta NAME_BUF,y
    iny
    bne @pd                     ; siempre
@cmp:
    lda #$00
    sta ls_type
    lda LS_PAT,x
    cmp #'='
    bne @notype
    inx
    lda LS_PAT,x
    sta ls_type
@notype:
    txa
    pha
    lda ls_type
    beq @name
    ldx dir_slot
    lda DIR_BUF+2,x
    and #$07
    sta ls_tmp
    asl a
    adc ls_tmp
    tax
    lda ftype_tab,x
    cmp ls_type
    beq @name
    cpx #12                     ; "=L" vale por "=R"
    bne @next
    lda ls_type
    cmp #'L'
    bne @next
@name:
    lda NAME_BUF                ; "$=S": solo el tipo
    cmp #$A0
    beq @hit
    jsr name_match
    bne @hit
@next:
    pla
    tax
@skip:                          ; al patron siguiente
    lda LS_PAT,x
    beq @no
    inx
    cmp #','
    bne @skip
    jeq @pat                    ; siempre
@hit:
    pla
@yes:
    lda #$FF
    rts
@no:
    lda #$00
    rts

;  cmd_strip: quita de CMD_BUF los prefijos de unidad ("0:" o ":") que van detras
;  del primer ':', de '=' o de ','. "R0:B=0:A" queda como "R0:B=A".
cmd_strip:
    ldx #$00
@f:
    lda CMD_BUF,x
    beq @ret
    inx
    cmp #':'
    bne @f
@seg:
    lda CMD_BUF,x
    beq @ret
    cmp #':'
    beq @del1
    cmp #'0'
    beq @dig
    cmp #'1'
    bne @adv
@dig:
    lda CMD_BUF+1,x
    cmp #':'
    bne @adv
    jsr @shift
@del1:
    jsr @shift
@adv:
    lda CMD_BUF,x
    beq @ret
    inx
    cmp #'='
    beq @seg
    cmp #','
    beq @seg
    bne @adv                    ; siempre
@ret:
    rts
@shift:
    txa
    tay
@sl:
    lda CMD_BUF+1,y
    sta CMD_BUF,y
    iny
    cmp #$00
    bne @sl
    rts

;  idle_tick: cada ~11 ms sin trabajo. Para el motor a los ~2 s de la ultima
;  operacion. El LED queda encendido con ficheros abiertos y parpadea mientras
;  haya un error por leer. Vigila tambien el sensor de proteccion: si cambia, es
;  otro disco y LOAD "*" deja de referirse al ultimo programa.
idle_tick:
    lda VIA2_PB
    and #%00010000
    cmp idle_wp
    beq @same
    sta idle_wp
    lda #$00
    sta last_track
@same:
    inc idle_led
    lda idle_hi
    cmp #180
    bcs @off
    inc idle_hi
    bne @led                    ; siempre
@off:
    lda VIA2_PB
    and #<(~MOTOR_BIT)
    sta VIA2_PB
@led:
    lda err_code
    cmp #20
    bcc @files
    cmp #73
    beq @files
    lda idle_led
    and #%00100000
    jmp @set
@files:
    ldx #14
@f:
    lda ch_state,x
    bne @set
    dex
    bpl @f
    lda #$00
@set:
    tax
    lda VIA2_PB
    and #<(~LED_BIT)
    cpx #$00
    beq @w
    ora #LED_BIT
@w:
    sta VIA2_PB
    rts

; ----------------------------------------------------------------------------
;  Ficheros relativos (tipo L).
;
;  Formato publico del .d64: los datos forman una cadena normal de bloques de
;  254 bytes; los side sectors (hasta 6) guardan pista/sector de cada bloque:
;    +0/+1 enlace (0 y offset del ultimo byte usado en el ultimo), +2 numero,
;    +3 longitud de registro, +4..+15 pista/sector de los 6 side sectors,
;    +16.. pista/sector de 120 bloques de datos.
;  La entrada de directorio lleva el primer side sector en +21/+22 y la longitud
;  en +23. Un registro nuevo es $FF seguido de ceros.
;
;  RAM: no reserva ningun buffer. DIR_BUF hace de cache de un bloque de datos
;  (rel_sync la vuelca antes de que otra operacion use DIR_BUF) y DATA_BUF
;  contiene el registro que se recibe o se envia (rel_val = 0 cuando otra
;  recepcion lo pisa). Por eso un fichero relativo convive con canales de lectura
;  y con el canal de escritura.
; ----------------------------------------------------------------------------
;  rel_mul: rel_num (24 bits) = rel_rec * rel_len + A
rel_mul:
    pha
    lda #$00
    sta rel_num
    sta rel_num+1
    sta rel_num+2
    lda rel_len
    sta rel_tmp
    ldx #8
@l:
    asl rel_num
    rol rel_num+1
    rol rel_num+2
    asl rel_tmp
    bcc @n
    lda rel_num
    clc
    adc rel_rec
    sta rel_num
    lda rel_num+1
    adc rel_rec+1
    sta rel_num+1
    bcc @n
    inc rel_num+2
@n:
    dex
    bne @l
    pla
;  rel_adda: rel_num += A
rel_adda:
    clc
    adc rel_num
    sta rel_num
    bcc @r
    inc rel_num+1
    bne @r
    inc rel_num+2
@r:
    rts

;  rel_div: rel_num / 254 -> cociente en rel_num, resto en A
rel_div:
    lda #$00
    ldx #24
@l:
    asl rel_num
    rol rel_num+1
    rol rel_num+2
    rol a
    bcs @s
    cmp #254
    bcc @n
@s:
    sbc #254
    inc rel_num
@n:
    dex
    bne @l
    rts

;  rel_exists: C = 0 si el registro rel_rec existe. Deja rel_num = fin del registro
rel_exists:
    lda rel_len
    jsr rel_mul
    lda rel_end
    cmp rel_num
    lda rel_end+1
    sbc rel_num+1
    lda rel_end+2
    sbc rel_num+2               ; C = 1 si rel_end >= fin del registro
    bcs @yes
    sec
    rts
@yes:
    clc
    rts

;  rel_locate: bloque y offset del byte A del registro rel_rec; deja el bloque en
;  DIR_BUF y su offset en rel_y. C = 1 si error (estado fijado).
rel_locate:
    jsr rel_mul
    jsr rel_div
    clc
    adc #2
    sta rel_y
;  rel_goto: deja en DIR_BUF el bloque de datos numero rel_num (16 bits).
rel_goto:
    lda rel_cval
    beq @side
    lda rel_ci
    cmp rel_num
    bne @other
    lda rel_ci+1
    cmp rel_num+1
    bne @other
    clc
    rts
@other:
    ldx rel_ci                  ; el bloque siguiente se alcanza por el enlace
    ldy rel_ci+1
    inx
    bne @nc
    iny
@nc:
    cpx rel_num
    bne @side
    cpy rel_num+1
    bne @side
    lda DIR_BUF
    sta rel_ts
    lda DIR_BUF+1
    sta rel_ts+1
    jsr rel_flush
    jcs @ret
    bcc @load                   ; siempre
@side:
    jsr rel_flush
    jcs @ret
    lda rel_num                 ; side sector = bloque / 120
    sta rel_tmp
    lda rel_num+1
    sta rel_tmp2
    ldy #$00
@dv:
    lda rel_tmp2
    bne @sb
    lda rel_tmp
    cmp #120
    bcc @dvd
@sb:
    lda rel_tmp
    sec
    sbc #120
    sta rel_tmp
    bcs @nb
    dec rel_tmp2
@nb:
    iny
    iny
    bne @dv                     ; siempre
@dvd:
    lda rel_ss,y
    sta want_track
    lda rel_ss+1,y
    sta want_sector
    jsr disk_read_sector_hw
    lda fsec_error
    bne @rderr
    lda rel_tmp
    asl a
    tax
    lda DATA_DEC_BUF+17,x
    sta rel_ts
    lda DATA_DEC_BUF+18,x
    sta rel_ts+1
@load:
    lda rel_ts
    sta want_track
    lda rel_ts+1
    sta want_sector
    lda #$00
    sta rel_cval
    jsr disk_read_sector_hw
    lda fsec_error
    bne @rderr
    ldx #$00
@cp:
    lda DATA_DEC_BUF+1,x
    sta DIR_BUF,x
    inx
    bne @cp
    lda rel_ts
    sta rel_ct
    lda rel_ts+1
    sta rel_cs
    lda rel_num
    sta rel_ci
    lda rel_num+1
    sta rel_ci+1
    lda #$FF
    sta rel_cval
    clc
@ret:
    rts
@rderr:
    lda #21
    jsr set_rw_error
    jsr status_set
    sec
    rts

;  rel_flush: graba el bloque de la cache si cambio. C = 1 si fallo (estado 25).
rel_flush:
    lda rel_cval
    and rel_cdirty
    beq rel_ok
    ldx #$00
@cp:
    lda DIR_BUF,x
    sta DATA_DEC_BUF+1,x
    inx
    bne @cp
    stx rel_cdirty
    lda rel_ct
    sta want_track
    lda rel_cs
    sta want_sector
;  rel_wr: graba DATA_DEC_BUF en want_track/want_sector. C = 1 si fallo.
rel_wr:
    jsr save_write_dec_to
    lda fsec_error
    bne rel_wrerr
rel_ok:
    clc
    rts
rel_wrerr:
    lda #25
    jsr set_rw_error
    jsr status_set
    sec
    rts

;  rel_sync: vuelca la cache y suelta DIR_BUF y DATA_BUF para otra operacion.
rel_sync:
    lda rel_sa
    beq @r
    jsr rel_flush
    lda #$00
    sta rel_cval
    sta rel_val
@r:
    rts

;  rel_nexty: avanza rel_y; al final del bloque pasa al siguiente. C = 1 si error.
rel_nexty:
    inc rel_y
    bne @ok
    lda rel_ci
    clc
    adc #1
    sta rel_num
    lda rel_ci+1
    adc #0
    sta rel_num+1
    lda #2
    sta rel_y
    jmp rel_goto
@ok:
    clc
    rts

;  rel_nextrec: siguiente registro, desde su principio
rel_nextrec:
    inc rel_rec
    bne @n
    inc rel_rec+1
@n:
    lda #$00
    sta rel_pos
    sta rel_val
    rts

;  rel_getrec: copia el registro a DATA_BUF y calcula rel_last, el indice de su
;  ultimo byte no nulo. C = 1 si error de lectura.
rel_getrec:
    lda #$00
    jsr rel_locate
    bcs @ret
    lda #$00
    sta rel_i
@l:
    ldy rel_y
    lda DIR_BUF,y
    ldx rel_i
    sta DATA_BUF,x
    inx
    stx rel_i
    cpx rel_len
    beq @end
    jsr rel_nexty
    bcc @l
@ret:
    rts
@end:
    dex
    beq @set
    lda DATA_BUF,x
    beq @end
@set:
    stx rel_last
    lda #$FF
    sta rel_val
    clc
    rts

;  rel_talk: envia el registro en curso como talker, con EOI en su ultimo byte no
;  nulo, y pasa al siguiente. Con la posicion mas alla de ese byte no hay EOI y se
;  sigue por los registros siguientes, como la unidad de referencia. Un registro
;  que no existe da un CR con EOI y 50.
rel_talk:
    jsr iec_turnaround
    lda iec_abort
    bne @ret
@loop:
    lda rel_val
    bne @have
    jsr rel_exists
    bcs @none
    jsr rel_getrec
    bcs @err
    lda rel_last
    cmp rel_pos
    bcs @have
    lda #$FF
    sta rel_run                 ; posicion tras el ultimo byte: sin EOI
@have:
    ldx rel_pos
    lda DATA_BUF,x
    sta iec_out
    lda #$00
    ldy rel_run
    bne @eoi
    cpx rel_last
    bne @eoi
    lda #$FF
@eoi:
    sta iec_send_eoi
    jsr iec_send_byte
    lda iec_abort
    bne @ret                    ; ATN: el byte no se consumio
    lda iec_send_eoi
    jne rel_nextrec             ; registro entregado
    inc rel_pos
    lda rel_pos
    cmp rel_len
    bne @loop
    jsr rel_nextrec
    jmp @loop
@none:
    lda #50
    jsr set_error
    jsr status_set
    lda #$0D
    sta iec_out
    lda #$FF
    sta iec_send_eoi
    lda #$00
    sta rel_run
    jsr iec_send_byte
@ret:
    rts
@err:
    jmp iec_release
rel_rts:
    rts

;  rel_recv: recibe como listener los datos de un registro en DATA_BUF. El EOI
;  (fin de un PRINT#) lo cierra. Lo que no cabe se descarta y da 51.
rel_recv:
    lda VIA1_PB
    and #ATN_IN
    bne rel_rts
    jsr iec_recv_byte
    ldx iec_abort
    bne rel_rts
    lda rel_n
    clc
    adc rel_pos
    bcs @over
    cmp rel_len
    bcs @over
    ldx rel_n
    lda iec_byte
    sta DATA_BUF,x
    inc rel_n
    bne @eoi                    ; siempre
@over:
    lda #$FF
    sta rel_ovf
@eoi:
    lda #$00
    sta rel_val
    lda iec_eoi
    beq rel_recv
    sta iec_data_eoi
;  rel_put: graba los rel_n bytes recibidos en el registro, desde rel_pos, y pone a
;  cero el resto. Si el registro no existe, amplia antes el fichero.
rel_put:
    lda rel_n
    ora rel_ovf
    beq @ret                    ; nada recibido
    jsr disk_wp_check
    bcc @wpok
    lda #26
    jsr set_error
    jsr status_set
    jmp @clr
@wpok:
    jsr rel_exists
    bcc @there
    jsr rel_expand
    bcs @clr
@there:
    lda rel_pos
    jsr rel_locate
    bcs @clr
    lda #$00
    sta rel_i
@l:
    ldx rel_i
    lda #$00
    cpx rel_n
    bcs @z
    lda DATA_BUF,x
@z:
    ldy rel_y
    sta DIR_BUF,y
    lda #$FF
    sta rel_cdirty
    inc rel_i
    inc rel_pos
    lda rel_pos
    cmp rel_len
    beq @done
    jsr rel_nexty
    bcc @l
    bcs @clr                    ; siempre
@done:
    jsr rel_nextrec             ; el estado anterior se conserva, como la referencia
    lda rel_ovf
    beq @clr
    lda #51
    jsr set_error
    jsr status_set
@clr:
    lda #$00
    sta rel_n
    sta rel_ovf
    sta rel_run
@ret:
    rts

;  rel_fill: rellena DIR_BUF desde rel_y con registros vacios ($FF y ceros);
;  rel_ph es la posicion dentro del registro. No hace nada si rel_y = 0.
rel_fill:
    ldy rel_y
    beq @ret
@l:
    ldx rel_ph
    lda #$00
    cpx #$00
    bne @z
    lda #$FF
@z:
    sta DIR_BUF,y
    inx
    cpx rel_len
    bne @s
    ldx #$00
@s:
    stx rel_ph
    iny
    bne @l
@ret:
    rts

;  rel_expand: amplia el fichero hasta que exista el registro rel_rec. rel_num trae
;  el fin de ese registro (rel_exists). Los bloques nuevos se llenan de registros
;  vacios. 52 si no cabe en el disco. C = 1 si error. No toca DATA_BUF.
rel_expand:
    jsr rel_div                 ; rel_goal = bloques de datos necesarios
    tax
    beq @ex
    inc rel_num
    bne @ex
    inc rel_num+1
@ex:
    lda rel_num
    sta rel_goal
    lda rel_num+1
    sta rel_goal+1
    cmp #>721                   ; maximo: 6 side sectors de 120
    bcc @fits
    bne @toobig
    lda rel_goal
    cmp #<721
    bcs @toobig
@fits:
    jsr bam_load_chk
    bcs @reterr
    jsr bam_total_free
    lda rel_goal                ; bloques nuevos, con margen para side sectors
    sec
    sbc rel_nb
    sta rel_tmp
    lda rel_goal+1
    sbc rel_nb+1
    sta rel_tmp2
    lda rel_nss                 ; capacidad de los side sectors actuales
    sta rel_i
    lda #$00
    sta rel_num
    sta rel_num+1
    ldx rel_nss
@cap:
    lda #120
    jsr rel_adda
    dex
    bne @cap
@more:
    lda rel_num
    cmp rel_goal
    lda rel_num+1
    sbc rel_goal+1
    bcs @cnt
    inc rel_tmp
    bne @m1
    inc rel_tmp2
@m1:
    lda #120
    jsr rel_adda
    jmp @more
@cnt:
    lda bam_total_lo
    cmp rel_tmp
    lda bam_total_hi
    sbc rel_tmp2
    bcs @room
@toobig:
    lda #52
    jsr set_error
    jsr status_set
@reterr:
    sec
    rts
@room:
    lda rel_end                 ; donde acaban los registros en el ultimo bloque
    sta rel_num
    lda rel_end+1
    sta rel_num+1
    lda rel_end+2
    sta rel_num+2
    jsr rel_div
    tax
    beq @full
    clc
    adc #2
@full:
    sta rel_y
    lda rel_nb
    sta rel_bk
    sec
    sbc #1
    sta rel_num
    lda rel_nb+1
    sta rel_bk+1
    sbc #0
    sta rel_num+1
    jsr rel_goto
    bcs @reterr
    lda #$00
    sta rel_ph
    sta rel_bn
@blk:
    jsr rel_fill
    lda #$FF
    sta rel_cdirty
    ldx rel_ci                  ; ultimo bloque?
    ldy rel_ci+1
    inx
    bne @nc
    iny
@nc:
    cpx rel_goal
    bne @new
    cpy rel_goal+1
    beq @last
@new:
    stx rel_ts                  ; numero del bloque nuevo
    sty rel_ts+1
    jsr rel_side_need           ; el side sector nuevo se asigna antes
    jsr rel_alloc
    lda alloc_track
    sta DIR_BUF
    lda alloc_sector
    sta DIR_BUF+1
    jsr rel_flush
    bcs @reterr
    lda rel_ts
    sta rel_ci
    lda rel_ts+1
    sta rel_ci+1
    lda rel_bn
    asl a
    tax
    lda DIR_BUF
    sta rel_ct
    sta REL_TAB,x
    lda DIR_BUF+1
    sta rel_cs
    sta REL_TAB+1,x
    lda #2
    sta rel_y
    inc rel_bn
    jsr rel_side                ; puntero al side sector (por lotes)
    jcs @reterr
    jmp @blk
@last:
    lda #$00
    sta DIR_BUF
    sec
    lda #$FF
    sbc rel_ph
    sta DIR_BUF+1
    jsr rel_flush
    jcs @reterr
    jsr rel_side_all
    bcs @bad
    jsr bam_flush_chk
    bcs @bad
    lda rel_goal
    sta rel_nb
    lda rel_goal+1
    sta rel_nb+1
    lda #$FF
    sta rel_grown
    jsr rel_calcend
    clc
    rts
@bad:
    jsr status_set
    sec
    rts

;  rel_calcend: rel_end = rel_nb * 254 - rel_ph
rel_calcend:
    lda #$00
    sec
    sbc rel_ph
    sta rel_end
    lda rel_nb
    sbc #0
    sta rel_end+1
    lda rel_nb+1
    sbc #0
    sta rel_end+2
    ldx #2
@l:
    lda rel_end
    sec
    sbc rel_nb
    sta rel_end
    lda rel_end+1
    sbc rel_nb+1
    sta rel_end+1
    bcs @n
    dec rel_end+2
@n:
    dex
    bne @l
    rts

; rel_alloc: asigna el bloque que sigue al de la cache
rel_alloc:
    lda rel_ct
    sta alloc_track
    lda rel_cs
    sta alloc_sector
    jmp bam_alloc_near

;  rel_side_need: si el bloque nuevo estrena side sector, le asigna sitio
rel_side_need:
    lda rel_bn
    bne @r
    jsr rel_side_pos
    cmp #0
    bne @r
    tya
    lsr a
    cmp rel_nss
    bne @r
    tya
    pha
    jsr rel_alloc
    pla
    tay
    lda alloc_track
    sta rel_ss,y
    lda alloc_sector
    sta rel_ss+1,y
@r:
    rts

;  rel_side: vuelca el lote de punteros de REL_TAB si esta lleno o completa un side
;  sector. rel_side_all lo vuelca siempre. rel_bk = numero de bloque del primero.
rel_side:
    jsr rel_side_pos
    clc
    adc rel_bn
    cmp #120
    beq rel_side_all
    lda rel_bn
    cmp #REL_TABN
    beq rel_side_all
    clc
    rts
rel_side_pos:                   ; A = rel_bk mod 120, Y = 2 * (rel_bk / 120)
    ldy #$00
    lda rel_bk+1
    sta rel_tmp2
    lda rel_bk
@d:
    ldx rel_tmp2
    bne @s
    cmp #120
    bcc @r
@s:
    sec
    sbc #120
    bcs @n
    dec rel_tmp2
@n:
    iny
    iny
    bne @d                      ; siempre
@r:
    rts
rel_side_all:
    lda rel_bn
    bne @go
    clc
    rts
@go:
    jsr rel_side_pos
    sta rel_tmp                 ; posicion dentro del side sector
    tya
    lsr a
    sta rel_i                   ; numero de side sector
    cmp rel_nss
    bne @old
    inc rel_nss                 ; uno nuevo (rel_side_need ya le dio sitio)
    lda #$FF
    sta rel_new
    jsr rel_side_blank
    jmp @add
@old:
    lda #$00
    sta rel_new
    jsr rel_side_read
    bcs @err
@add:
    lda rel_tmp
    clc
    adc rel_bn
    asl a
    adc #15
    sta DATA_DEC_BUF+2          ; offset del ultimo byte usado
    lda rel_tmp
    asl a
    tax                         ; X = offset en el side sector
    ldy #$00
@p:
    lda REL_TAB,y
    sta DATA_DEC_BUF+17,x
    inx
    iny
    tya
    lsr a
    cmp rel_bn
    bne @p
    jsr rel_side_write
    bcs @err
    lda rel_bk
    clc
    adc rel_bn
    sta rel_bk
    bcc @n
    inc rel_bk+1
@n:
    lda #$00
    sta rel_bn
    lda rel_new
    beq @ok
@prev:                          ; todos llevan la lista de side sectors, y el
    dec rel_i                   ; anterior enlaza con el nuevo
    bmi @ok
    jsr rel_side_read
    bcs @err
    lda rel_new
    beq @lst
    lda rel_i
    asl a
    tay
    lda rel_ss+2,y
    sta DATA_DEC_BUF+1
    lda rel_ss+3,y
    sta DATA_DEC_BUF+2
    lda #$00
    sta rel_new
@lst:
    jsr rel_side_list
    jsr rel_side_write
    bcc @prev
@err:
    rts
@ok:
    clc
    rts

;  rel_side_blank: side sector vacio numero rel_i en DATA_DEC_BUF
rel_side_blank:
    lda #$00
    tax
@z:
    sta DATA_DEC_BUF+1,x
    inx
    bne @z
    lda rel_i
    sta DATA_DEC_BUF+3
    lda rel_len
    sta DATA_DEC_BUF+4
;  rel_side_list: copia la lista de side sectors al que esta en DATA_DEC_BUF
rel_side_list:
    ldx #11
@l:
    lda rel_ss,x
    sta DATA_DEC_BUF+5,x
    dex
    bpl @l
    rts

rel_side_ts:
    lda rel_i
    asl a
    tay
    lda rel_ss,y
    sta want_track
    lda rel_ss+1,y
    sta want_sector
    rts
rel_side_write:
    jsr rel_side_ts
    jmp rel_wr
rel_side_read:
    jsr rel_side_ts
rel_rd:                         ; lee want_*; C = 1 y estado 21 si no se pudo
    jsr disk_read_sector_hw
    lda fsec_error
    bne @e
    clc
    rts
@e:
    lda #21
    jsr set_rw_error
    jsr status_set
    sec
    rts

;  rel_create: crea el fichero de NAME_BUF con registros de open_len bytes: un
;  bloque de datos, un side sector y la entrada. C = 1 si no se pudo.
rel_create:
    jsr disk_wp_check
    lda #26
    bcs @err
    jsr name_has_wild
    beq @nw
    lda #33
    bne @err                    ; siempre
@nw:
    lda open_len
    bne @len
    lda #62                     ; sin longitud no se puede crear
@err:
    jsr set_error
@bad:
    jsr status_set
    sec
    rts
@len:
    sta rel_len
    jsr bam_load_chk
    bcs @bad
    jsr bam_total_free
    lda bam_total_hi
    bne @room
    lda bam_total_lo
    cmp #2
    bcs @room
@full:
    lda #72
    bne @err                    ; siempre
@room:
    ldx #11
    lda #$00
@z:
    sta rel_ss,x
    dex
    bpl @z
    jsr bam_alloc_first
    lda alloc_track
    sta dir_track
    lda alloc_sector
    sta dir_sector
    jsr bam_alloc_near
    lda alloc_track
    sta rel_ss
    lda alloc_sector
    sta rel_ss+1
    lda #$00
    sta rel_ph                  ; bloque de datos lleno de registros vacios
    lda #2
    sta rel_y
    jsr rel_fill
    lda #$00
    sta DIR_BUF
    sec
    lda #$FF
    sbc rel_ph
    bne @li
    lda #1                      ; registro de 255: no cabe entero ninguno
@li:
    sta DIR_BUF+1
    ldx #$00
@cp:
    lda DIR_BUF,x
    sta DATA_DEC_BUF+1,x
    inx
    bne @cp
    lda dir_track
    sta want_track
    lda dir_sector
    sta want_sector
    jsr rel_wr
    bcs @ret
    lda #$00
    sta rel_i
    jsr rel_side_blank
    lda #17
    sta DATA_DEC_BUF+2
    lda dir_track
    sta DATA_DEC_BUF+17
    lda dir_sector
    sta DATA_DEC_BUF+18
    jsr rel_side_write
    bcs @ret
    lda #FTYPE_REL_CLOSED
    sta dir_ftype
    lda #2
    sta dir_blocks_lo
    lda #$00
    sta dir_blocks_hi
    jsr dir_add_chain
    lda fsec_error
    bne @wrerr
    lda dir_found
    jeq @full                   ; directorio lleno
    jsr bam_flush_chk
    bcc @ret
    jmp @bad
@wrerr:
    jmp rel_wrerr
@ret:
    rts

;  rel_open: abre en el canal open_sa el fichero relativo encontrado (DIR_BUF y
;  dir_slot). 50 si open_len no es 0 ni la longitud del fichero. C = 1 si error.
rel_open:
    ldx dir_slot
    lda DIR_BUF+23,x
    sta rel_len
    beq @bad
    lda open_len
    beq @lok
    cmp rel_len
    beq @lok
    lda #50
@err:
    jsr set_error
    jsr status_set
    sec
    rts
@bad:
    lda #66                     ; entrada o side sector sin sentido
    bne @err                    ; siempre
@lok:
    stx rel_dslot
    lda dir_chain_sector
    sta rel_dsec
    lda dir_track
    sta rel_first
    lda dir_sector
    sta rel_first+1
    lda DIR_BUF+21,x
    beq @bad
    cmp #36
    bcs @bad
    sta want_track
    lda DIR_BUF+22,x
    sta want_sector
    jsr rel_rd                  ; side sector 0: lista de todos
    jcs @ret
    ldx #11
@ls:
    lda DATA_DEC_BUF+5,x
    sta rel_ss,x
    dex
    bpl @ls
    ldx #$00                    ; cuantos hay
    ldy #$00
@cn:
    lda rel_ss,x
    beq @cd
    iny
    inx
    inx
    cpx #12
    bne @cn
@cd:
    sty rel_nss
    dey
    bmi @bad
    sty rel_i
    beq @have
    jsr rel_side_read           ; el ultimo da el numero de bloques
    bcs @ret
@have:
    lda DATA_DEC_BUF+2
    sec
    sbc #15
    bcc @bad
    lsr a
    beq @bad
    sta rel_nb
    asl a
    tax
    lda DATA_DEC_BUF+15,x       ; ultimo bloque de datos
    sta want_track
    lda DATA_DEC_BUF+16,x
    sta want_sector
    lda #$00
    sta rel_nb+1
    ldx rel_i
    beq @nbd
@nba:
    lda rel_nb
    clc
    adc #120
    sta rel_nb
    bcc @nbn
    inc rel_nb+1
@nbn:
    dex
    bne @nba
@nbd:
    jsr rel_rd
    bcs @ret
    lda #$FF                    ; bytes sin registro al final del bloque
    sec
    sbc DATA_DEC_BUF+2
    sta rel_ph
    jsr rel_calcend
    lda #$00
    sta rel_rec
    sta rel_rec+1
    sta rel_pos
    sta rel_val
    sta rel_run
    sta rel_cval
    sta rel_cdirty
    sta rel_grown
    sta rel_n
    sta rel_ovf
    lda open_sa
    sta rel_sa
    clc
@ret:
    rts

;  rel_close: graba lo pendiente y, si el fichero crecio, el tamano de su entrada.
rel_close:
    jsr rel_sync
    lda rel_grown
    beq @end
    lda #18
    sta want_track
    lda rel_dsec
    sta want_sector
    jsr rel_rd
    bcs @end
    ldx rel_dslot               ; sigue siendo la misma entrada?
    lda DATA_DEC_BUF+3,x
    and #$0F
    cmp #4
    bne @end
    lda DATA_DEC_BUF+4,x
    cmp rel_first
    bne @end
    lda DATA_DEC_BUF+5,x
    cmp rel_first+1
    bne @end
    lda rel_nb
    clc
    adc rel_nss
    sta DATA_DEC_BUF+31,x
    lda rel_nb+1
    adc #0
    sta DATA_DEC_BUF+32,x
    jsr rel_wr
@end:
    lda #$00
    sta rel_sa
    sta rel_grown
    rts

;  cmd_position: "P" canal registro-bajo registro-alto posicion (binarios). El
;  canal admite el +96 del manual. Lo que falta vale registro 1 y posicion 1; el
;  0 cuenta como 1. 70 sin canal, 64 si el canal no es relativo, 50 si el registro
;  no existe (escribir en el lo crea), 51 si la posicion pasa del registro.
cmd_position:
    ldx data_idx
    lda #$00
@pad:
    cpx #5
    bcs @pd
    sta DATA_BUF,x
    inx
    bne @pad                    ; siempre
@pd:
    lda DATA_BUF+1
    and #$0F
    beq @nochan
    cmp #15
    beq @nochan
    cmp rel_sa
    beq @mine
    tax
    dex
    lda ch_state,x
    cmp #CH_READ
    beq @mism
@nochan:
    lda #70
    jmp set_error
@mism:
    lda #64
    jmp set_error
@mine:
    ldx DATA_BUF+2              ; registro - 1 (0 cuenta como 1)
    ldy DATA_BUF+3
    txa
    bne @d1
    tya
    beq @set
    dey
@d1:
    dex
@set:
    stx rel_rec
    sty rel_rec+1
    lda #$00
    sta rel_val
    sta rel_run
    ldy DATA_BUF+4
    beq @pos
    dey
@pos:
    cpy rel_len
    bcc @pok
    sta rel_pos
    lda #51
    jmp set_error
@pok:
    sty rel_pos
    jsr rel_exists
    bcc @ok
    lda #50
    jmp set_error
@ok:
    rts

.code
; ----------------------------------------------------------------------------
;  Listado de directorio (LOAD "$",8). La unidad genera un pseudo-programa BASIC
;  que el C64 LISTa como directorio. Cada linea es: enlace (2 bytes, no nulo, que
;  el cargador re-vincula), numero de linea (2 bytes LE = numero de bloques),
;  cuerpo de texto y un $00 de fin. dir_make_listing_line produce la linea de una
;  entrada de fichero; el titulo y "BLOCKS FREE." se generan aparte y la cadena de
;  sectores de directorio se recorre por encima. Formato observable del DOS.
; ----------------------------------------------------------------------------
;  list_put: escribe A en (list_ptr) y avanza list_ptr (16 bits). Preserva A,X,Y.
list_put:
    sta list_byte
    sty list_y
    ldy #$00
    lda list_byte
    sta (list_ptr),y
    inc list_ptr
    bne @nc
    inc list_ptr+1
@nc:
    ldy list_y
    lda list_byte
    rts

;  ll_count_digits: numero de digitos decimales (1..3) de cur_hi:cur_lo (0..664).
ll_count_digits:
    lda cur_hi
    bne @three
    lda cur_lo
    cmp #100
    bcs @three
    cmp #10
    bcs @two
    lda #1
    rts
@two:
    lda #2
    rts
@three:
    lda #3
    rts

;  dir_make_listing_line: genera por list_ptr la linea BASIC de la entrada en
;  dir_slot. Entrada valida (tipo != 0). list_ptr debe apuntar al destino.
dir_make_listing_line:
    lda #$01                ; enlace placeholder no nulo (el cargador re-vincula)
    jsr list_put
    lda #$01
    jsr list_put
    lda dir_slot            ; numero de linea = numero de bloques (slot+30/+31)
    clc
    adc #30
    tax
    lda DIR_BUF,x
    sta cur_lo
    jsr list_put
    inx
    lda DIR_BUF,x
    sta cur_hi
    jsr list_put
    jsr ll_count_digits     ; relleno = 4 - digitos espacios (alinea las comillas)
    sta list_dig
    lda #4
    sec
    sbc list_dig
    tax
    bne @sp
    inx                         ; al menos un espacio
@sp:
    lda #' '
    jsr list_put
    dex
    bne @sp
    lda #'"'
    jsr list_put
    lda dir_slot            ; nombre: slot+5..+20, parar en $A0
    clc
    adc #5
    tax
    ldy #$00
@nm:
    lda DIR_BUF,x
    cmp #$A0
    beq @nmend
    jsr list_put
    inx
    iny
    cpy #16
    bne @nm
@nmend:
    lda #'"'
    jsr list_put
    sty list_dig            ; relleno tras nombre = 17 - longitud (alinea el tipo)
    lda #17
    sec
    sbc list_dig
    tax
@sp2:
    ldy dir_slot                ; '*' junto al tipo: fichero sin cerrar
    lda DIR_BUF+2,y
    bmi @spc
    cpx #1
    bne @spc
    lda #'*'
    bne @spp                    ; siempre
@spc:
    lda #' '
@spp:
    jsr list_put
    dex
    bne @sp2
    lda dir_slot            ; tipo: ftype_tab[(slot+2 & 7)*3], 3 letras
    clc
    adc #2
    tax
    lda DIR_BUF,x
    and #$07
    sta list_dig
    asl a
    clc
    adc list_dig            ; (tipo & 7) * 3
    tax
    ldy #$00
@ty:
    lda ftype_tab,x
    jsr list_put
    inx
    iny
    cpy #3
    bne @ty
    ldx dir_slot            ; '<': protegido contra el borrado
    lda DIR_BUF+2,x
    and #$40
    beq @fill
    lda #'<'
    jsr list_put
@fill:
    lda list_ptr            ; completar los 32 bytes de la linea
    cmp #<(LIST_BUF+31)
    bcs @eol
    lda #' '
    jsr list_put
    jmp @fill
@eol:
    lda #$00                ; fin de linea
    jsr list_put
    rts

;  dir_make_title_line: genera por list_ptr la linea de titulo del listado
;  (numero de linea 0, video inverso, nombre e ID del disco leidos del BAM).
dir_make_title_line:
    lda #$01
    jsr list_put
    lda #$01
    jsr list_put
    lda #$00                ; numero de linea = 0
    jsr list_put
    lda #$00
    jsr list_put
    lda #$12                ; RVS ON (video inverso del titulo)
    jsr list_put
    lda #'"'
    jsr list_put
    ldx #$00
@nm:
    lda BAM_BUF+144,x       ; nombre del disco
    cmp #$A0                ; el relleno sale como espacios
    bne @nms
    lda #' '
@nms:
    jsr list_put
    inx
    cpx #16
    bne @nm
    lda #'"'
    jsr list_put
    lda #' '
    jsr list_put
    lda BAM_BUF+162         ; ID del disco
    jsr list_put
    lda BAM_BUF+163
    jsr list_put
    lda #' '
    jsr list_put
    lda #'2'
    jsr list_put
    lda #'A'
    jsr list_put
    lda #$00
    jsr list_put
    rts

;  dir_make_free_line: genera la linea "BLOCKS FREE." con el numero de bloques
;  libres como numero de linea (recalculado del BAM con bam_total_free).
dir_make_free_line:
    jsr bam_total_free
    lda #$01
    jsr list_put
    lda #$01
    jsr list_put
    lda bam_total_lo        ; numero de linea = bloques libres
    jsr list_put
    lda bam_total_hi
    jsr list_put
    ldx #$00
@t:
    lda free_text,x
    beq @end
    jsr list_put
    inx
    jmp @t
@end:
    lda #$00
    jsr list_put
    rts

;  dir_make_end: cierra el pseudo-programa con un enlace nulo (00 00).
dir_make_end:
    lda #$00
    jsr list_put
    lda #$00
    jsr list_put
    rts
;  fisico valido: pista 1..35 y sector dentro del numero de sectores de esa pista.
;  Devuelve A = $FF si valido, $00 si no. Lo usa VALIDATE para no seguir cadenas
;  corruptas (enlace fuera de rango) de forma indefinida.
disk_link_valid:
    lda file_next_track
    beq @bad                ; pista 0 no es un bloque (es fin de cadena)
    cmp #36
    bcs @bad                ; pista >= 36 fuera de rango
    lda file_next_track
    jsr disk_sectors_per_track
    cmp file_next_sector
    beq @bad                ; sector == nsec -> fuera (validos 0..nsec-1)
    bcc @bad                ; nsec < sector -> fuera
    lda #$FF
    rts
@bad:
    lda #$00
    rts

; ----------------------------------------------------------------------------
irq_brk:
    rti
nmi:
    rti

.segment "RODATA"
TX_BUF: .byte $11, $22, $33

; tabla GCR directa: nibble (0..15) -> codigo de 5 bits
gcr_enc_tab:
    .byte $0A,$0B,$12,$13,$0E,$0F,$16,$17
    .byte $09,$19,$1A,$1B,$0D,$1D,$1E,$15
; tabla GCR inversa: codigo de 5 bits (0..31) -> nibble ($FF si invalido)
gcr_dec_tab:
    .byte $FF,$FF,$FF,$FF,$FF,$FF,$FF,$FF
    .byte $FF,$08,$00,$01,$FF,$0C,$04,$05
    .byte $FF,$FF,$02,$03,$FF,$0F,$06,$07
    .byte $FF,$09,$0A,$0B,$FF,$0D,$0E,$FF
; la misma con el nibble en la mitad alta
gcr_hi_tab:
    .byte $FF,$FF,$FF,$FF,$FF,$FF,$FF,$FF
    .byte $FF,$80,$00,$10,$FF,$C0,$40,$50
    .byte $FF,$FF,$20,$30,$FF,$F0,$60,$70
    .byte $FF,$90,$A0,$B0,$FF,$D0,$E0,$FF
; mascaras de bit individual: bit_mask[n] = 1<<n
bit_mask:
    .byte $01,$02,$04,$08,$10,$20,$40,$80
; mascaras acumuladas: low_mask9[n] = (1<<n)-1, con los n bits bajos a 1
low_mask9:
    .byte $00,$01,$03,$07,$0F,$1F,$3F,$7F,$FF
; tipos de fichero del listado: indice = (tipo & 7), tres letras cada uno
ftype_tab:
    .byte "DEL"
    .byte "SEQ"
    .byte "PRG"
    .byte "USR"
    .byte "REL"
; texto de la linea de cierre del listado de directorio
free_text:
    .byte "BLOCKS FREE.             ", 0

; --- formateo fisico: parametros por zona de velocidad (indice 0..3) ---
; Sectores por pista, gap de cola por sector y relleno final (bytes $55) que
; completa la pista hasta su tamano estandar:
;   zona 3 (pistas 1-17): 21 sectores, gap 8,  total 7692
;   zona 2 (pistas 18-24): 19 sectores, gap 17, total 7142
;   zona 1 (pistas 25-30): 18 sectores, gap 12, total 6666
;   zona 0 (pistas 31+):   17 sectores, gap 9,  total 6250
ff_nsec_tab:
    .byte 17, 18, 19, 21
ff_gap_tab:                     ; hueco tras los datos, por zona (medido en el
    .byte 8, 12, 18, 7          ; formateo del ROM original: 8/12/18/7)
ff_rem_tab:                     ; relleno final para cerrar la pista exacta
    .byte 92, 74, 70, 107

; --- canal de estado: tabla de codigos y mensajes (subconjunto del DOS) ---
;     Codigos en decimal. El espacio inicial de algunos mensajes reproduce la
;     cadena que entrega una 1541 de referencia por el bus (contraste de caja
;     negra, test/oracle_estado_vice.py).
err_tab:
    .byte 0
    .word msg_ok
    .byte 1
    .word msg_scratched
    .byte 21
    .word msg_read
    .byte 25
    .word msg_write
    .byte 26
    .word msg_wp
    .byte 30
    .word msg_syntax
    .byte 31
    .word msg_syntax
    .byte 33
    .word msg_syntax
    .byte 34
    .word msg_syntax
    .byte 50
    .word msg_norec
    .byte 51
    .word msg_overflow
    .byte 52
    .word msg_toolarge
    .byte 60
    .word msg_wropen
    .byte 62
    .word msg_notfound
    .byte 63
    .word msg_exists
    .byte 64
    .word msg_mismatch
    .byte 65
    .word msg_noblock
    .byte 70
    .word msg_nochannel
    .byte 66
    .word msg_illegal
    .byte 72
    .word msg_full
    .byte 73
    .word msg_dosid
    .byte 74
    .word msg_drivenr
    .byte $FF                ; por defecto
    .word msg_generic
msg_ok:        .byte " OK", 0
msg_scratched: .byte " FILES SCRATCHED", 0
msg_read:      .byte "READ ERROR", 0
msg_write:     .byte "WRITE ERROR", 0
msg_wp:        .byte "WRITE PROTECT ON", 0
msg_syntax:    .byte "SYNTAX ERROR", 0
msg_notfound:  .byte " FILE NOT FOUND", 0
msg_exists:    .byte " FILE EXISTS", 0
msg_full:      .byte "DISK FULL", 0
msg_mismatch:  .byte " FILE TYPE MISMATCH", 0
msg_noblock:   .byte " NO BLOCK", 0
msg_nochannel: .byte "NO CHANNEL", 0
msg_illegal:   .byte "ILLEGAL TRACK OR SECTOR", 0
msg_dosid:     .byte "PASCUAL DOS 1541", 0
msg_drivenr:   .byte "DRIVE NOT READY", 0
msg_norec:     .byte " RECORD NOT PRESENT", 0
msg_overflow:  .byte "OVERFLOW IN RECORD", 0
msg_toolarge:  .byte " FILE TOO LARGE", 0
msg_wropen:    .byte "WRITE FILE OPEN", 0
msg_generic:   .byte "ERROR", 0

; Bloque de identificacion de la ROM, en una posicion fija (formato estable,
; README "Identifying the ROM"): en $FFE0 (desplazamiento $3FE0 de dos.bin)
; "PDOS" y la version terminada en NUL, como mucho 21 caracteres. Los
; emuladores reconocen asi cualquier version. Nadie lee ni llama a estos bytes.
.define DOS_VERSION "2026.12.25-vera"
.assert .strlen(DOS_VERSION) <= 21, error, "DOS_VERSION: mas de 21 caracteres"
.segment "ROMID"
    .byte "PDOS", DOS_VERSION, 0

; Entrada de reset alternativa en $EAA0: es la direccion de arranque del DOS
; original, y hay emuladores que fijan alli el PC al reiniciar la unidad en
; lugar de leer el vector de $FFFC (VirtualC64 antes de su correccion). Con
; este salto arrancan igual.
.segment "RESETALT"
    jmp reset

.segment "VECTORS"
    .word nmi
    .word reset
    .word irq_brk
