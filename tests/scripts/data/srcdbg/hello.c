/* A small C program for VERA64's source-level debugging test.
   (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
   Build: cl65 -t c64 -g -Oi -Wl --dbgfile,hello.dbg -o hello.prg hello.c border.s */
#include <stdio.h>

unsigned char total;
extern void __fastcall__ flash_border(unsigned char colour);

static unsigned char square(unsigned char n)
{
    unsigned char r;
    r = n * n;
    return r;
}

static void add_squares(unsigned char upto)
{
    unsigned char i;
    for (i = 1; i <= upto; ++i) {
        total += square(i);
    }
}

int main(void)
{
    total = 0;
    add_squares(5);
    flash_border(total & 15);
    printf("TOTAL %u\n", total);
    return 0;
}
