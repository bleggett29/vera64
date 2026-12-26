/* C structs in VERA64's debugger: struct and union members, nested
   structs, arrays of structs, bit-fields, enums, pointers to structs
   (a linked list), function pointers, typedefs from a header, #define
   sizes, local statics and file statics.
   (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
   Build: cl65 -t c64 -g -Oi -Wl --dbgfile,cstructs.dbg -o cstructs.prg cstructs.c */
#include <string.h>
#include <stddef.h>
#include "party.h"

hero_t party[PARTY];
struct menu menu;
static split_t where;
byte sizes[8];
byte last_action;

static void pick(byte n)
{
    last_action = n;
}

static int heal(hero_t *h, int amount)
{
    static byte heals;
    static int total = 100;
    ++heals;
    total += amount;
    h->st.hp += amount;
    if (h->f.poisoned) {
        h->f.poisoned = 0;
    }
    return h->st.hp;            /* line 32 */
}

int main(void)
{
    struct stats local;
    hero_t *p;
    byte i;
    strcpy(party[0].name, "ANNA");
    strcpy(party[1].name, "ZED");
    strcpy(party[2].name, "KIT");
    for (i = 0; i < PARTY; ++i) {
        party[i].job = (enum job)(i == 1 ? SCOUT : i == 2 ? MEDIC : FIGHTER);
        party[i].st.str = 10 + i;
        party[i].st.agi = 20 + i;
        party[i].st.hp = 100 * (i + 1);
        party[i].f.alive = 1;
        party[i].f.level = 3 + i;
        party[i].f.xp = 300 + i;
        party[i].next = i < PARTY - 1 ? &party[i + 1] : 0;
    }
    party[1].f.poisoned = 1;
    local.str = 7;
    local.agi = 8;
    local.hp = -5;
    menu.title = "CAMP";
    menu.action = pick;
    menu.pos.word = 0x1234;
    where.b[0] = 0x55;
    where.b[1] = 0xAA;
    sizes[0] = sizeof(hero_t);
    sizes[1] = sizeof(struct stats);
    sizes[2] = sizeof(struct flags);
    sizes[3] = sizeof(struct menu);
    sizes[4] = sizeof(split_t);
    sizes[5] = offsetof(hero_t, next);
    sizes[6] = offsetof(hero_t, f);
    sizes[7] = sizeof(enum job);
    p = &party[1];
    heal(p, 25);
    menu.action(9);
    return 0;                   /* line 73 */
}
