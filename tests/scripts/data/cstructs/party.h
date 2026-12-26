/* Types for VERA64's struct test: in a header, as real programs keep them.
   (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later. */
#define NAME_LEN 8
#define PARTY (1 + 2)

typedef unsigned char byte;

enum job { FIGHTER, SCOUT = 3, MEDIC };

struct stats {
    byte str, agi;
    int hp;
};

struct flags {
    unsigned alive : 1;
    unsigned poisoned : 1;
    unsigned level : 5;
    unsigned xp : 9;
};

typedef struct hero {
    char name[NAME_LEN];
    enum job job;
    struct stats st;
    struct flags f;
    struct hero *next;
} hero_t;

typedef union {
    unsigned word;
    byte b[2];
} split_t;

struct menu {
    const char *title;
    void (*action)(byte);
    split_t pos;
};
