/* SPDX-License-Identifier: GPL-3.0-or-later */

/* Stable C ABI between Rust and libzint: Rust never mirrors `struct zint_symbol`. */

#ifndef SPORK_ZINT_SHIM_H
#define SPORK_ZINT_SHIM_H

#ifdef __cplusplus
extern "C" {
#endif

typedef struct SporkBarcode SporkBarcode;

typedef struct SporkRect {
    double x, y, width, height; /* top left, y down, zint units */
} SporkRect;

typedef struct SporkCircle {
    double x, y, diameter, ring_width; /* centre; ring_width 0 = filled disc */
} SporkCircle;

typedef struct SporkHexagon {
    double x, y, diameter; /* centre, inscribed-circle diameter */
    int rotation;
} SporkHexagon;

/* Encodes `data` as vector primitives. `symbology` is a zint BARCODE_xxx value, `option_1`
 * and `option_3` are passed as is (-1 / 0 for defaults), `height` is the bar height for
 * linear symbols (0 = zint default). Returns NULL only if memory is exhausted; otherwise
 * check spork_barcode_error(). */
SporkBarcode *spork_barcode_encode(int symbology, const unsigned char *data, int length,
                                   int option_1, int option_2, int option_3, double height);
void spork_barcode_free(SporkBarcode *bc);

/* Zint return code: 0 ok, 1..4 warnings, >= 5 error. */
int spork_barcode_status(const SporkBarcode *bc);
const char *spork_barcode_error(const SporkBarcode *bc);
double spork_barcode_width(const SporkBarcode *bc);
double spork_barcode_height(const SporkBarcode *bc);
int spork_barcode_rect_count(const SporkBarcode *bc);
SporkRect spork_barcode_rect(const SporkBarcode *bc, int index);
int spork_barcode_circle_count(const SporkBarcode *bc);
SporkCircle spork_barcode_circle(const SporkBarcode *bc, int index);
int spork_barcode_hexagon_count(const SporkBarcode *bc);
SporkHexagon spork_barcode_hexagon(const SporkBarcode *bc, int index);

#ifdef __cplusplus
}
#endif

#endif
