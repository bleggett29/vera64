/* C variables by name: VERA64's test program for locals, parameters,
   statics, globals, arrays, pointers, typedefs, recursion and variadic calls.
   (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
   Build: cl65 -t c64 -g -Oi -Wl --dbgfile,cvars.dbg -o cvars.prg cvars.c */
#include <stdarg.h>

typedef unsigned char byte;
typedef int score_t;

int counter = 1000;
signed char offset = -5;
char name[8] = "VERA";
unsigned long big = 70000UL;

static int scale(int value, byte factor)
{
    int result;
    signed char sign = -1;
    result = value * factor;
    if (value < 0) {
        result = result * sign;
    }
    return result;
}

static unsigned fact(unsigned char k)
{
    unsigned r = 1;
    if (k > 1) {
        r = k * fact(k - 1);   /* line 30: recursion */
    }
    return r;
}

static int sum(int count, ...)
{
    va_list ap;
    int total = 0;
    int i;
    va_start(ap, count);
    for (i = 0; i < count; ++i) {
        total += va_arg(ap, int);
    }
    va_end(ap);
    return total;               /* line 45 */
}

static void fill(byte *buf, byte len)
{
    static byte calls;
    byte j;
    ++calls;
    for (j = 0; j < len; ++j) {
        buf[j] = j * 3;
    }
}                               /* line 56 */

int main(void)
{
    score_t points;
    byte table[6];
    unsigned f;
    int s;
    points = scale(-300, 7);
    f = fact(5);
    fill(table, 6);
    s = sum(3, 10, 20, 30);
    counter = points + (int)f + s;   /* line 68 */
    return 0;
}
