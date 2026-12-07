/* SPDX-License-Identifier: GPL-3.0-or-later */
/*
 * Hand-maintained jconfig.h for IJG libjpeg (ADR-0018), modern ANSI C compilers only.
 * Compare with vendor/libjpeg sources (jconfig.txt upstream) on every libjpeg update.
 */
#ifndef SPORK_JCONFIG_H
#define SPORK_JCONFIG_H

#define HAVE_PROTOTYPES
#define HAVE_UNSIGNED_CHAR
#define HAVE_UNSIGNED_SHORT
#define HAVE_STDDEF_H
#define HAVE_STDLIB_H
#define HAVE_LOCALE_H

#ifdef _WIN32
/* Windows headers define boolean as unsigned char; keep libjpeg consistent with them. */
#  ifndef __RPCNDR_H__
typedef unsigned char boolean;
#  endif
#  ifndef FALSE
#    define FALSE 0
#  endif
#  ifndef TRUE
#    define TRUE 1
#  endif
#  define HAVE_BOOLEAN
#endif

#ifdef JPEG_INTERNALS
#  undef RIGHT_SHIFT_IS_UNSIGNED
#endif

#endif
