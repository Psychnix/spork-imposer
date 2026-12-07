/* SPDX-License-Identifier: GPL-3.0-or-later */

/*
 * Stubs for the output modules of libzint that Spork does not compile (raster images,
 * PostScript, SVG, EMF; see vendor/README.md). `library.c` and `vector.c` reference these
 * entry points for file output; we only use the in-memory vector buffer, so each stub just
 * reports an error. The prototypes match the vendored sources.
 */

#include <string.h>

#include "common.h"

#define SPORK_NO_FILE_OUTPUT "Spork: file and raster output is not available"

static int no_file_output(struct zint_symbol *symbol) {
    static const char msg[] = SPORK_NO_FILE_OUTPUT;
    memcpy(symbol->errtxt, msg, sizeof(msg)); /* fits into errtxt[160] */
    return ZINT_ERROR_INVALID_OPTION;
}

/* Declared in library.c */
INTERNAL int zint_plot_raster(struct zint_symbol *symbol, int rotate_angle, int file_type) {
    (void) rotate_angle;
    (void) file_type;
    return no_file_output(symbol);
}

/* Declared in vector.c */
INTERNAL int zint_ps_plot(struct zint_symbol *symbol) {
    return no_file_output(symbol);
}

INTERNAL int zint_svg_plot(struct zint_symbol *symbol) {
    return no_file_output(symbol);
}

INTERNAL int zint_emf_plot(struct zint_symbol *symbol, int rotate_angle) {
    (void) rotate_angle;
    return no_file_output(symbol);
}
