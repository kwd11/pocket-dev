/* The parts of Samba's libreplace that talloc.c needs, for bionic. */
#pragma once
#include <errno.h>
#include <limits.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/types.h>
#include <unistd.h>
#define TALLOC_BUILD_VERSION_MAJOR 2
#define TALLOC_BUILD_VERSION_MINOR 4
#define TALLOC_BUILD_VERSION_RELEASE 4
#define HAVE_VA_COPY 1
#define HAVE_CONSTRUCTOR_ATTRIBUTE 1
#define HAVE_INTPTR_T 1
#define _PUBLIC_ __attribute__((visibility("default")))
#ifndef MIN
#define MIN(a, b) ((a) < (b) ? (a) : (b))
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#endif
/* The barrier stops the compiler from dropping a memset of memory that is about to be freed. */
static inline int memset_s(void *p, size_t max, int c, size_t n) {
	memset(p, c, n < max ? n : max);
	__asm__ volatile("" : : "r"(p) : "memory");
	return 0;
}
