/* SPDX-License-Identifier: GPL-3.0-or-later */
/*
 * Hand-maintained replacement for qpdf's CMake-generated qpdf-config.h (ADR-0018).
 * Compare with vendor/qpdf/libqpdf/qpdf/qpdf-config.h.in on every qpdf update.
 * Supported targets: 64-bit Linux, macOS and Windows (MSVC).
 */
#ifndef SPORK_QPDF_CONFIG_H
#define SPORK_QPDF_CONFIG_H

/* Crypto: qpdf's own implementation only (no OpenSSL, no GnuTLS). */
#define DEFAULT_CRYPTO "native"
#define USE_CRYPTO_NATIVE 1

#define HAVE_INTTYPES_H 1
#define HAVE_STDINT_H 1

#if defined(_WIN32)
/* MSVC: QUtil uses _fseeki64/_ftelli64 when HAVE_FSEEKO is undefined (files > 2 GB);
 * random numbers come from the Windows crypto API, time zone from GetTimeZoneInformation. */
#  if !defined(_MSC_VER)
#    error "spork-qpdf supports MSVC only on Windows (MinGW would lose files > 2 GB)"
#  endif
#else
#  define HAVE_FSEEKO 1
#  define HAVE_LOCALTIME_R 1
#  define HAVE_RANDOM 1
#  define HAVE_TM_GMTOFF 1
#endif

#if defined(__linux__)
#  define HAVE_OPEN_MEMSTREAM 1
#endif

#endif
