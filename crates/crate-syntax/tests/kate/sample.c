#include <stdio.h>
/* block comment */
typedef struct { int a; unsigned long b; } Pair;
static int add(int a, int b) {
    switch (a) { case 1: break; default: goto end; }
    return sizeof(Pair) + a * b - 0x10;
end:
    printf("%d\n", NULL);
    while (1) { continue; }
}
