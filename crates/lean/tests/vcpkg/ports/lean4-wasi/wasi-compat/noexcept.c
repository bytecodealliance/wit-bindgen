#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>

static _Noreturn void unsupported_exception(void) {
    fputs("Lean WASI Preview 1: C++ exceptions are not supported\n", stderr);
    abort();
}

void *__cxa_allocate_exception(size_t size) {
    (void)size;
    unsupported_exception();
}

void __cxa_throw(void *exception, void *type, void (*destroy)(void *)) {
    (void)exception;
    (void)type;
    (void)destroy;
    unsupported_exception();
}
