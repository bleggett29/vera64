#!/usr/bin/env python3
# ============================================================================
#  test_multichan.py  ::  estado por canal (canales de lectura multiples)
# ----------------------------------------------------------------------------
#  Verifica la logica pura de la etapa B:
#    - rd_switch guarda/carga el contexto de lectura al cambiar de canal
#    - el bloque en curso se relee al volver (rd_state=0) salvo fin de fichero
#    - ch_eof conserva el fin de fichero al cambiar de un canal a otro
#    - chan_any_write detecta si hay algun canal abierto para escritura
# ============================================================================
import sys
from test_gcr import load_labels, make_machine, call_sub

CH_NONE, CH_READ, CH_WRITE = 0, 1, 2


def main():
    mpu, mem = make_machine()
    labels = load_labels('dos.lbl')
    ok = True

    def L(name):
        return labels[name]

    # estado inicial: los dos canales (sa 2 -> indice 1, sa 3 -> indice 2)
    for i in (1, 2):
        mem[L('ch_state') + i] = CH_READ
        mem[L('ch_eof') + i] = 0
    mem[L('ch_state') + 0] = CH_NONE

    # canal 2 (indice 1): bloque 17/1, pos 5
    mem[L('ch_track') + 1] = 17
    mem[L('ch_sector') + 1] = 1
    mem[L('ch_pos') + 1] = 5
    # canal 3 (indice 2): bloque 17/3, pos 10
    mem[L('ch_track') + 2] = 17
    mem[L('ch_sector') + 2] = 3
    mem[L('ch_pos') + 2] = 10
    mem[L('rd_cur_sa')] = 0

    # 1) primer TALK del canal 2: carga su contexto, bloque por leer
    mem[L('iec_sa')] = 2
    call_sub(mpu, mem, L('rd_switch'))
    good = (mem[L('rd_track')] == 17 and mem[L('rd_sector')] == 1 and
            mem[L('rd_pos')] == 5 and mem[L('rd_state')] == 0 and
            mem[L('rd_cur_sa')] == 2)
    ok &= good
    print(f"[carga canal 2] rd=17/1 pos=5 estado=0 -> {'OK' if good else 'FALLO'}")

    # 2) lee unos bytes del canal 2 (pos avanza) y cambia al canal 3
    mem[L('rd_pos')] = 42
    mem[L('rd_state')] = 1
    mem[L('iec_sa')] = 3
    call_sub(mpu, mem, L('rd_switch'))
    good = (mem[L('ch_pos') + 1] == 42 and            # guardo el avance del canal 2
            mem[L('rd_track')] == 17 and mem[L('rd_sector')] == 3 and
            mem[L('rd_pos')] == 10 and mem[L('rd_state')] == 0 and
            mem[L('rd_cur_sa')] == 3)
    ok &= good
    print(f"[cambio 2->3] ch_pos[2]=42 rd=17/3 pos=10 estado=0 -> "
          f"{'OK' if good else 'FALLO'}")

    # 3) el canal 3 llega al final (rd_state=2) y se vuelve al canal 2
    mem[L('rd_state')] = 2
    mem[L('rd_pos')] = 200
    mem[L('iec_sa')] = 2
    call_sub(mpu, mem, L('rd_switch'))
    good = (mem[L('ch_eof') + 2] == 0xFF and          # el 3 queda marcado EOF
            mem[L('ch_eof') + 1] == 0x00 and
            mem[L('rd_pos')] == 42 and mem[L('rd_state')] == 0 and
            mem[L('rd_cur_sa')] == 2)
    ok &= good
    print(f"[vuelta 3->2] eof[3]=FF eof[2]=00 pos=42 estado=0 -> "
          f"{'OK' if good else 'FALLO'}")

    # 4) volver al canal 3 (agotado) mantiene rd_state=2
    mem[L('iec_sa')] = 3
    call_sub(mpu, mem, L('rd_switch'))
    good = (mem[L('rd_state')] == 2 and mem[L('rd_cur_sa')] == 3 and
            mem[L('rd_pos')] == 200)
    ok &= good
    print(f"[canal 3 agotado] rd_state=2 pos=200 -> {'OK' if good else 'FALLO'}")

    # 5) canal activo: rd_switch no toca nada
    mem[L('rd_pos')] = 7
    call_sub(mpu, mem, L('rd_switch'))
    good = (mem[L('rd_pos')] == 7 and mem[L('rd_cur_sa')] == 3)
    ok &= good
    print(f"[mismo canal] no cambia pos -> {'OK' if good else 'FALLO'}")

    # 6) chan_any_write: sin canales -> C=0; con uno de escritura -> C=1
    for i in range(14):
        mem[L('ch_state') + i] = CH_NONE
    call_sub(mpu, mem, L('chan_any_write'))
    c0 = (mpu.p & 1) == 0
    mem[L('ch_state') + 4] = CH_READ
    mem[L('ch_state') + 9] = CH_WRITE
    call_sub(mpu, mem, L('chan_any_write'))
    c1 = (mpu.p & 1) == 1
    mem[L('ch_state') + 9] = CH_READ
    call_sub(mpu, mem, L('chan_any_write'))
    c2 = (mpu.p & 1) == 0
    good = c0 and c1 and c2
    ok &= good
    print(f"[chan_any_write] vacio=0 solo-lectura=0 con-escritura=1 -> "
          f"{'OK' if good else 'FALLO'}")

    print()
    if ok:
        print("RESULTADO: OK  contexto de lectura por canal y un solo escritor")
        sys.exit(0)
    print("RESULTADO: FALLO")
    sys.exit(1)


if __name__ == '__main__':
    main()
