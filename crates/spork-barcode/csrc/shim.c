/* SPDX-License-Identifier: GPL-3.0-or-later */

#include <stdlib.h>
#include <string.h>

#include "shim.h"
#include "zint.h"

struct SporkBarcode {
    int status;
    char error[160];
    double width, height;
    int rect_count, circle_count, hexagon_count;
    SporkRect *rects;
    SporkCircle *circles;
    SporkHexagon *hexagons;
};

static const SporkRect zero_rect = {0, 0, 0, 0};
static const SporkCircle zero_circle = {0, 0, 0, 0};
static const SporkHexagon zero_hexagon = {0, 0, 0, 0};

static int fail(SporkBarcode *bc, const char *message) {
    bc->status = ZINT_ERROR_MEMORY;
    strncpy(bc->error, message, sizeof(bc->error) - 1);
    return bc->status;
}

/* Copies the foreground primitives out of the zint vector. Background rectangles (colour
 * other than -1) and background circles are dropped: we only draw the dark modules. */
static int copy_vector(SporkBarcode *bc, const struct zint_vector *vec) {
    const struct zint_vector_rect *r;
    const struct zint_vector_circle *c;
    const struct zint_vector_hexagon *h;
    int n;

    bc->width = vec->width;
    bc->height = vec->height;

    for (n = 0, r = vec->rectangles; r; r = r->next) {
        n += r->colour == -1;
    }
    if (n) {
        bc->rects = (SporkRect *) malloc(sizeof(SporkRect) * (size_t) n);
        if (!bc->rects) {
            return fail(bc, "out of memory");
        }
    }
    for (r = vec->rectangles; r; r = r->next) {
        if (r->colour == -1) {
            SporkRect *out = &bc->rects[bc->rect_count++];
            out->x = r->x;
            out->y = r->y;
            out->width = r->width;
            out->height = r->height;
        }
    }

    for (n = 0, c = vec->circles; c; c = c->next) {
        n += c->colour == 0;
    }
    if (n) {
        bc->circles = (SporkCircle *) malloc(sizeof(SporkCircle) * (size_t) n);
        if (!bc->circles) {
            return fail(bc, "out of memory");
        }
    }
    for (c = vec->circles; c; c = c->next) {
        if (c->colour == 0) {
            SporkCircle *out = &bc->circles[bc->circle_count++];
            out->x = c->x;
            out->y = c->y;
            out->diameter = c->diameter;
            out->ring_width = c->width;
        }
    }

    for (n = 0, h = vec->hexagons; h; h = h->next) {
        n++;
    }
    if (n) {
        bc->hexagons = (SporkHexagon *) malloc(sizeof(SporkHexagon) * (size_t) n);
        if (!bc->hexagons) {
            return fail(bc, "out of memory");
        }
    }
    for (h = vec->hexagons; h; h = h->next) {
        SporkHexagon *out = &bc->hexagons[bc->hexagon_count++];
        out->x = h->x;
        out->y = h->y;
        out->diameter = h->diameter;
        out->rotation = h->rotation;
    }
    return 0;
}

SporkBarcode *spork_barcode_encode(int symbology, const unsigned char *data, int length,
                                   int option_1, int option_2, int option_3, double height) {
    SporkBarcode *bc = (SporkBarcode *) calloc(1, sizeof(SporkBarcode));
    struct zint_symbol *symbol;

    if (!bc) {
        return NULL;
    }
    symbol = ZBarcode_Create();
    if (!symbol) {
        free(bc);
        return NULL;
    }
    symbol->symbology = symbology;
    symbol->show_hrt = 0;
    symbol->whitespace_width = 0;
    symbol->whitespace_height = 0;
    symbol->border_width = 0;
    symbol->output_options = BARCODE_NO_QUIET_ZONES;
    symbol->option_1 = option_1;
    symbol->option_2 = option_2;
    symbol->option_3 = option_3;
    if (height > 0) {
        symbol->height = (float) height;
    }

    bc->status = ZBarcode_Encode_and_Buffer_Vector(symbol, data, length, 0);
    strncpy(bc->error, symbol->errtxt, sizeof(bc->error) - 1);
    if (bc->status < ZINT_ERROR && symbol->vector) {
        copy_vector(bc, symbol->vector);
    }
    ZBarcode_Delete(symbol);
    return bc;
}

void spork_barcode_free(SporkBarcode *bc) {
    if (bc) {
        free(bc->rects);
        free(bc->circles);
        free(bc->hexagons);
        free(bc);
    }
}

int spork_barcode_status(const SporkBarcode *bc) { return bc->status; }
const char *spork_barcode_error(const SporkBarcode *bc) { return bc->error; }
double spork_barcode_width(const SporkBarcode *bc) { return bc->width; }
double spork_barcode_height(const SporkBarcode *bc) { return bc->height; }
int spork_barcode_rect_count(const SporkBarcode *bc) { return bc->rect_count; }
int spork_barcode_circle_count(const SporkBarcode *bc) { return bc->circle_count; }
int spork_barcode_hexagon_count(const SporkBarcode *bc) { return bc->hexagon_count; }

SporkRect spork_barcode_rect(const SporkBarcode *bc, int index) {
    return index >= 0 && index < bc->rect_count ? bc->rects[index] : zero_rect;
}

SporkCircle spork_barcode_circle(const SporkBarcode *bc, int index) {
    return index >= 0 && index < bc->circle_count ? bc->circles[index] : zero_circle;
}

SporkHexagon spork_barcode_hexagon(const SporkBarcode *bc, int index) {
    return index >= 0 && index < bc->hexagon_count ? bc->hexagons[index] : zero_hexagon;
}
