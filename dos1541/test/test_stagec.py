#!/usr/bin/env python3
# ============================================================================
#  test_stagec.py  ::  logica pura de la etapa C
# ----------------------------------------------------------------------------
#  Verifica, sin E/S:
#    - blk_decode: B-R/B-W/B-E/B-P/B-A/B-F y formas BLOCK-...
#    - bam_next_free: siguiente bloque libre (pista actual, luego siguientes)
#    - cmd_mem: M-W escribe, M-R prepara mr_ptr/mr_left/mr_mode
#    - cpy_next: parser de origenes de COPY ("dest=src[,src...]")
# ============================================================================
import sys
from test_gcr import load_labels, make_machine, call_sub

DATA_BUF = 0x0300
CMD_BUF = 0x0240
NAME_BUF = 0x0280
BAM_BUF = 0x0545


def sectors_per_track(t):
    if t <= 17:
        return 21
    if t <= 24:
        return 19
    if t <= 30:
        return 18
    return 17


def build_bam(occupied):
    bam = [0] * 256
    bam[0], bam[1] = 18, 1
    bam[2], bam[3] = 0x41, 0x00
    for t in range(1, 36):
        n = sectors_per_track(t)
        e = 4 + (t - 1) * 4
        occ = set(occupied.get(t, []))
        bits = [0, 0, 0]
        free = 0
        for s in range(n):
            if s not in occ:
                bits[s // 8] |= (1 << (s % 8))
                free += 1
        bam[e] = free
        bam[e + 1], bam[e + 2], bam[e + 3] = bits
    return bam


def main():
    mpu, mem = make_machine()
    labels = load_labels('dos.lbl')
    ok = True

    def L(n):
        return labels[n]

    # ---- blk_decode ----
    cases = [
        ('B-R:', 'R', 4), ('B-R', 'R', 3), ('B-W:1', 'W', 4),
        ('BLOCK-READ:', 'R', 11), ('BLOCK-READ', 'R', 10),
        ('B-E:2', 'E', 4), ('B-P:3', 'P', 4), ('B-A:4', 'A', 4),
        ('B-F:5', 'F', 4), ('B-Z:', None, None), ('BLOCK-POINT:', 'P', 12),
    ]
    for text, let, x in cases:
        b = text.encode('ascii')
        for i, c in enumerate(b):
            mem[DATA_BUF + i] = c
        mem[L('data_idx')] = len(b)
        call_sub(mpu, mem, L('blk_decode'))
        a = mpu.a
        got = chr(a) if a else None
        good = (got == let and (x is None or mpu.x == x))
        ok &= good
        print('[blk_decode %-14s] letra=%r x=%d -> %s'
              % (text, got, mpu.x, 'OK' if good else 'FALLO'))

    # ---- blk_arg / blk_p4: argumentos decimales ASCII ----
    def set_buf(text):
        b = text.encode('ascii') if isinstance(text, str) else text
        for i, c in enumerate(b):
            mem[DATA_BUF + i] = c
        mem[L('data_idx')] = len(b)

    def parse_p4(text):
        set_buf(text)
        mem[L('err_code')] = 0
        call_sub(mpu, mem, L('blk_decode'))
        let = mpu.a
        mem[L('cmd_x')] = mpu.x
        call_sub(mpu, mem, L('blk_p4'))
        args = [mem[L('cmd_arg0') + i] for i in range(4)]
        return let, args, mpu.p & 1, mem[L('err_code')]

    let, args, c, e = parse_p4('B-R: 12,0 21 7')
    good = (chr(let) == 'R' and args == [12, 0, 21, 7] and c == 0 and e == 0)
    ok &= good
    print('[blk_p4 "B-R: 12,0 21 7"] %r carr=%d err=%d -> %s'
          % (args, c, e, 'OK' if good else 'FALLO'))

    let, args, c, e = parse_p4('B-W: 300 1 2 3')   # satura en 255
    good = (chr(let) == 'W' and args == [255, 1, 2, 3] and c == 0 and e == 0)
    ok &= good
    print('[blk_p4 "B-W: 300 1 2 3"] %r -> %s' % (args, 'OK' if good else 'FALLO'))

    let, args, c, e = parse_p4('B-R: 2 0 18 X')    # texto raro -> 0
    good = (args == [2, 0, 18, 0] and c == 0 and e == 0)
    ok &= good
    print('[blk_p4 "B-R: 2 0 18 X"] %r -> %s' % (args, 'OK' if good else 'FALLO'))

    let, args, c, e = parse_p4('B-R 2 0 21 7 Q')   # texto tras los 4 -> 30
    good = (args == [2, 0, 21, 7] and c == 1 and e == 30)
    ok &= good
    print('[blk_p4 "B-R 2 0 21 7 Q"] carr=%d err=%d -> %s'
          % (c, e, 'OK' if good else 'FALLO'))

    # ---- canal "#" y puntero 1-based (B-P, B-R, B-W) ----
    for i in range(14):
        mem[L('ch_state') + i] = 0

    def cmd(text):
        set_buf(text)
        mem[L('err_code')] = 0
        call_sub(mpu, mem, L('cmd_block'))
        return mem[L('err_code')]

    # sin canal "#" abierto: 70 NO CHANNEL
    e = cmd('B-P: 2 5')
    good = (e == 70)
    ok &= good
    print('[B-P sin canal "#"] err=%d (esperado 70) -> %s' % (e, 'OK' if good else 'FALLO'))

    mem[L('ch_state') + 1] = 3     # canal 2 = CH_DA
    e = cmd('B-P: 2 5')
    good = (e == 0 and mem[L('da_ptr')] == 4)
    ok &= good
    print('[B-P: 2 5] err=%d da_ptr=%d (esperado 4) -> %s'
          % (e, mem[L('da_ptr')], 'OK' if good else 'FALLO'))

    # B-P 1 -> primer byte (da_ptr=0); B-P 0 -> 255 (igual que el DOS real)
    e = cmd('B-P: 2 1')
    good = (e == 0 and mem[L('da_ptr')] == 0)
    ok &= good
    print('[B-P: 2 1] err=%d da_ptr=%d -> %s' % (e, mem[L('da_ptr')], 'OK' if good else 'FALLO'))

    # drive != 0: 74 DRIVE NOT READY (antes de tocar el disco)
    e = cmd('B-R: 2 1 18 0')
    good = (e == 74)
    ok &= good
    print('[B-R drive=1] err=%d (esperado 74) -> %s' % (e, 'OK' if good else 'FALLO'))

    # pista/sector fuera de rango: 66 ILLEGAL TRACK OR SECTOR
    e = cmd('B-W: 2 0 36 0')
    good = (e == 66)
    ok &= good
    print('[B-W track=36] err=%d (esperado 66) -> %s' % (e, 'OK' if good else 'FALLO'))

    e = cmd('B-W: 2 0 18 19')
    good = (e == 66)
    ok &= good
    print('[B-W 18/19] err=%d (esperado 66) -> %s' % (e, 'OK' if good else 'FALLO'))

    # blk_ts_ok: la pista 18 tiene 19 sectores (0..18 valido, 19 no)
    def ts_ok(t, s):
        mem[L('want_track')] = t
        mem[L('want_sector')] = s
        mem[L('err_code')] = 0
        call_sub(mpu, mem, L('blk_ts_ok'))
        return mpu.p & 1, mem[L('err_code')]

    c, e = ts_ok(18, 18)
    good = (c == 0 and e == 0)
    ok &= good
    print('[blk_ts_ok 18/18] carr=%d err=%d -> %s' % (c, e, 'OK' if good else 'FALLO'))
    c, e = ts_ok(18, 19)
    good = (c == 1 and e == 66)
    ok &= good
    print('[blk_ts_ok 18/19] carr=%d err=%d -> %s' % (c, e, 'OK' if good else 'FALLO'))
    c, e = ts_ok(0, 0)
    good = (c == 1 and e == 66)
    ok &= good
    print('[blk_ts_ok 0/0] carr=%d err=%d -> %s' % (c, e, 'OK' if good else 'FALLO'))

    # ---- bam_next_free ----
    # ocupados: toda la pista 18 salvo 18/3; pista 19 entera salvo 19/0
    occupied = {1: [], 35: list(range(17))}
    for t in range(1, 36):
        occupied.setdefault(t, [])
    # libres: 1/0 en adelante, y 18/3, 19/0
    occupied[18] = [s for s in range(19) if s != 3]
    for t in (1, 2, 3):
        occupied[t] = list(range(sectors_per_track(t)))  # llenas
    for t in range(4, 18):
        occupied[t] = list(range(sectors_per_track(t)))
    occupied[19] = [s for s in range(19) if s != 0]
    occupied[20] = list(range(19))
    bam = build_bam(occupied)
    for i, b in enumerate(bam):
        mem[BAM_BUF + i] = b

    def nxt(t, s):
        mem[L('want_track')] = t
        mem[L('want_sector')] = s
        call_sub(mpu, mem, L('bam_next_free'))
        return mem[L('err_track')], mem[L('err_sector')]

    nt, ns = nxt(17, 20)      # tras el ultimo de 17 -> 18/3
    good = (nt, ns) == (18, 3)
    ok &= good
    print('[next_free(17,20)] = %d/%d (esperado 18/3) -> %s' % (nt, ns, 'OK' if good else 'FALLO'))
    nt, ns = nxt(18, 3)       # tras 18/3 -> 19/0
    good = (nt, ns) == (19, 0)
    ok &= good
    print('[next_free(18,3)]  = %d/%d (esperado 19/0) -> %s' % (nt, ns, 'OK' if good else 'FALLO'))
    nt, ns = nxt(35, 16)      # ultimo bloque: no hay siguiente -> 0/0
    good = (nt, ns) == (0, 0)
    ok &= good
    print('[next_free(35,16)] = %d/%d (esperado 0/0) -> %s' % (nt, ns, 'OK' if good else 'FALLO'))

    # ---- cmd_mem: M-W / M-R ----
    # M-W $0410, 3 bytes
    text = bytes([ord('M'), ord('-'), ord('W'), 0x10, 0x04, 0x03, 0x11, 0x22, 0x33])
    for i, c in enumerate(text):
        mem[DATA_BUF + i] = c
    mem[L('data_idx')] = len(text)
    call_sub(mpu, mem, L('cmd_mem'))
    good = bytes(mem[0x0410 + i] for i in range(3)) == b'\x11\x22\x33'
    ok &= good
    print('[M-W 0410 3 bytes] -> %s' % ('OK' if good else 'FALLO'))
    # M-R $0410, 2
    text = bytes([ord('M'), ord('-'), ord('R'), 0x10, 0x04, 0x02])
    for i, c in enumerate(text):
        mem[DATA_BUF + i] = c
    mem[L('data_idx')] = len(text)
    mem[L('mr_mode')] = 0
    call_sub(mpu, mem, L('cmd_mem'))
    good = (mem[L('mr_mode')] == 0xFF and mem[L('mr_left')] == 2 and
            mem[L('mr_ptr')] == 0x10 and mem[L('mr_ptr') + 1] == 0x04)
    ok &= good
    print('[M-R 0410 2] mode=%02X left=%d ptr=%04X -> %s'
          % (mem[L('mr_mode')], mem[L('mr_left')],
             mem[L('mr_ptr')] | (mem[L('mr_ptr') + 1] << 8),
             'OK' if good else 'FALLO'))

    # M-R con contador 0: 256 bytes (mr_left=0 da la vuelta, como el DOS real)
    text = bytes([ord('M'), ord('-'), ord('R'), 0x10, 0x04, 0x00])
    for i, c in enumerate(text):
        mem[DATA_BUF + i] = c
    mem[L('data_idx')] = len(text)
    mem[L('mr_mode')] = 0
    call_sub(mpu, mem, L('cmd_mem'))
    good = (mem[L('mr_mode')] == 0xFF and mem[L('mr_left')] == 0)
    ok &= good
    print('[M-R 0410 0] mode=%02X left=%d -> %s'
          % (mem[L('mr_mode')], mem[L('mr_left')], 'OK' if good else 'FALLO'))

    # ---- cpy_next ----
    cmd = b'C0:NEWNAME=OLD,0:SRC2'
    for i, c in enumerate(cmd):
        mem[CMD_BUF + i] = c
    mem[CMD_BUF + len(cmd)] = 0
    eq = cmd.index(b'=')
    mem[L('cp_pos')] = eq
    got = []
    for _ in range(2):
        call_sub(mpu, mem, L('cpy_next'))
        got.append(bytes(mem[NAME_BUF + i] for i in range(16)).rstrip(b'\xa0').decode())
        mem[L('cp_pos')] = mem[L('cp_pos')]      # deja la coma / final
    good = got == ['OLD', 'SRC2']
    ok &= good
    print('[cpy_next C0:NEWNAME=OLD,0:SRC2] origenes=%r -> %s' % (got, 'OK' if good else 'FALLO'))

    # sin nombre (separadores seguidos)
    for i, c in enumerate(b'C:X='):
        mem[CMD_BUF + i] = c
    mem[CMD_BUF + 4] = 0
    mem[L('cp_pos')] = 3
    call_sub(mpu, mem, L('cpy_next'))
    good = bool(mpu.p & 0x01)  # C=1
    ok &= good
    print('[cpy_next nombre vacio] carry=%d -> %s' % (mpu.p & 1, 'OK' if good else 'FALLO'))

    print()
    if ok:
        print('RESULTADO: OK  logica pura de la etapa C (B-*, M-*, COPY)')
        sys.exit(0)
    print('RESULTADO: FALLO')
    sys.exit(1)


if __name__ == '__main__':
    main()
