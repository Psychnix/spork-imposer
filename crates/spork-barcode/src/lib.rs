// SPDX-License-Identifier: GPL-3.0-or-later

//! libzint bindings producing vector primitives.
//!
//! The vendored libzint (BSD-3-Clause, see `vendor/README.md`) is built without file output.
//! [`encode`] returns the dark modules of a symbol as rectangles (plus circles and hexagons
//! for the few symbologies that use them) in module units. Rounding to output precision is
//! the caller's job (ADR-0016).
//!
//! # Coordinates
//! Zint describes its vector output with the origin at the top left and y pointing down, and
//! lists every dark module run as a rectangle. Zint's vector writer (`vector_scale` in
//! `vector.c`) multiplies every length by twice the symbol scale, so with scale 1 a module
//! is 2 units wide (a QR code version 1 comes out as 42 x 42, a Code 128 bar height of 50
//! as 100; the tests pin this down). [`encode`] divides by [`ZINT_VECTOR_SCALE`], so one
//! unit equals one module. Quiet zones, human-readable text, borders and whitespace are
//! switched off.

use std::ffi::CStr;
use std::os::raw::{c_char, c_double, c_int, c_uchar};

mod ffi {
    #![allow(unsafe_code)]

    use super::{CStr, c_char, c_double, c_int, c_uchar};

    #[repr(C)]
    pub struct Handle {
        _private: [u8; 0],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct RawRect {
        pub x: c_double,
        pub y: c_double,
        pub width: c_double,
        pub height: c_double,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct RawCircle {
        pub x: c_double,
        pub y: c_double,
        pub diameter: c_double,
        pub ring_width: c_double,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct RawHexagon {
        pub x: c_double,
        pub y: c_double,
        pub diameter: c_double,
        pub rotation: c_int,
    }

    unsafe extern "C" {
        fn spork_barcode_encode(
            symbology: c_int,
            data: *const c_uchar,
            length: c_int,
            option_1: c_int,
            option_2: c_int,
            option_3: c_int,
            height: c_double,
        ) -> *mut Handle;
        fn spork_barcode_free(bc: *mut Handle);
        fn spork_barcode_status(bc: *const Handle) -> c_int;
        fn spork_barcode_error(bc: *const Handle) -> *const c_char;
        fn spork_barcode_width(bc: *const Handle) -> c_double;
        fn spork_barcode_height(bc: *const Handle) -> c_double;
        fn spork_barcode_rect_count(bc: *const Handle) -> c_int;
        fn spork_barcode_rect(bc: *const Handle, index: c_int) -> RawRect;
        fn spork_barcode_circle_count(bc: *const Handle) -> c_int;
        fn spork_barcode_circle(bc: *const Handle, index: c_int) -> RawCircle;
        fn spork_barcode_hexagon_count(bc: *const Handle) -> c_int;
        fn spork_barcode_hexagon(bc: *const Handle, index: c_int) -> RawHexagon;
    }

    /// Owns an encoded zint symbol.
    #[derive(Debug)]
    pub struct Encoded {
        ptr: *mut Handle,
    }

    /// Parameters of one encoding run, in zint's terms.
    #[derive(Debug, Clone, Copy)]
    pub struct Request<'a> {
        pub symbology: i32,
        pub data: &'a [u8],
        pub option_1: i32,
        pub option_2: i32,
        pub option_3: i32,
        pub height: f64,
    }

    impl Encoded {
        /// Returns `None` if zint ran out of memory or the data is longer than `i32::MAX`.
        pub fn new(request: &Request<'_>) -> Option<Self> {
            let length = c_int::try_from(request.data.len()).ok()?;
            // SAFETY: the data pointer is valid for `length` bytes for the whole call; zint
            // copies what it needs. A null result is handled below.
            let ptr = unsafe {
                spork_barcode_encode(
                    request.symbology,
                    request.data.as_ptr(),
                    length,
                    request.option_1,
                    request.option_2,
                    request.option_3,
                    request.height,
                )
            };
            (!ptr.is_null()).then_some(Self { ptr })
        }

        pub fn status(&self) -> i32 {
            // SAFETY: `ptr` is a live handle owned by `self`.
            unsafe { spork_barcode_status(self.ptr) }
        }

        pub fn error(&self) -> String {
            // SAFETY: the shim returns a NUL-terminated buffer inside the handle, which
            // lives as long as `self`.
            unsafe { CStr::from_ptr(spork_barcode_error(self.ptr)) }
                .to_string_lossy()
                .into_owned()
        }

        pub fn width(&self) -> f64 {
            // SAFETY: live handle.
            unsafe { spork_barcode_width(self.ptr) }
        }

        pub fn height(&self) -> f64 {
            // SAFETY: live handle.
            unsafe { spork_barcode_height(self.ptr) }
        }

        pub fn rects(&self) -> Vec<RawRect> {
            // SAFETY: live handle; indices stay below the count.
            let count = unsafe { spork_barcode_rect_count(self.ptr) };
            (0..count)
                .map(|i| unsafe { spork_barcode_rect(self.ptr, i) })
                .collect()
        }

        pub fn circles(&self) -> Vec<RawCircle> {
            // SAFETY: live handle; indices stay below the count.
            let count = unsafe { spork_barcode_circle_count(self.ptr) };
            (0..count)
                .map(|i| unsafe { spork_barcode_circle(self.ptr, i) })
                .collect()
        }

        pub fn hexagons(&self) -> Vec<RawHexagon> {
            // SAFETY: live handle; indices stay below the count.
            let count = unsafe { spork_barcode_hexagon_count(self.ptr) };
            (0..count)
                .map(|i| unsafe { spork_barcode_hexagon(self.ptr, i) })
                .collect()
        }
    }

    impl Drop for Encoded {
        fn drop(&mut self) {
            // SAFETY: `ptr` came from `spork_barcode_encode` and is freed exactly once.
            unsafe { spork_barcode_free(self.ptr) };
        }
    }
}

/// Zint's first error code; smaller non-zero return values are warnings.
const ZINT_ERROR: i32 = 5;
/// Zint units per module in its vector output at scale 1 (see the module documentation).
const ZINT_VECTOR_SCALE: f64 = 2.0;
const BARCODE_CODE39: i32 = 8;
const BARCODE_EAN8: i32 = 10;
const BARCODE_EAN13: i32 = 15;
const BARCODE_CODE128: i32 = 20;
const BARCODE_UPCA: i32 = 34;
const BARCODE_PDF417: i32 = 55;
const BARCODE_QRCODE: i32 = 58;
const BARCODE_DATAMATRIX: i32 = 71;
const BARCODE_ITF14: i32 = 89;
const BARCODE_AZTEC: i32 = 92;
/// Bar height of linear symbols in modules when [`Options::bar_height`] is not set.
const DEFAULT_BAR_HEIGHT: f64 = 50.0;

/// Supported barcode types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbology {
    /// QR Code (ISO/IEC 18004).
    Qr,
    /// Data Matrix ECC 200 (ISO/IEC 16022).
    DataMatrix,
    /// Code 128 (ISO/IEC 15417).
    Code128,
    /// EAN-13 (ISO/IEC 15420), 12 digits and the check digit, which zint adds if missing.
    Ean13,
    /// EAN-8 (ISO/IEC 15420), 7 digits and the check digit.
    Ean8,
    /// UPC-A (ISO/IEC 15420), 11 digits and the check digit.
    UpcA,
    /// Code 39 (ISO/IEC 16388).
    Code39,
    /// ITF-14 (ISO/IEC 16390), 13 digits and the check digit.
    Itf14,
    /// PDF417 (ISO/IEC 15438).
    Pdf417,
    /// Aztec Code (ISO/IEC 24778).
    Aztec,
    /// Any other zint symbology by its number in `zint.h`.
    Zint(i32),
}

impl Symbology {
    /// Whether the symbol is a row of bars whose height is free.
    #[must_use]
    pub fn is_linear(self) -> bool {
        matches!(
            self,
            Self::Code128 | Self::Ean13 | Self::Ean8 | Self::UpcA | Self::Code39 | Self::Itf14
        )
    }
}

/// Error-correction level of a QR code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QrEcc {
    /// About 7 % recoverable.
    L,
    /// About 15 % recoverable.
    #[default]
    M,
    /// About 25 % recoverable.
    Q,
    /// About 30 % recoverable.
    H,
}

/// Encoding options; the defaults suit a small identification code.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// QR error-correction level.
    pub qr_ecc: QrEcc,
    /// Forces QR mask pattern 0 to 7 instead of letting zint choose (for tests).
    pub qr_mask: Option<u8>,
    /// Bar height of linear symbols in modules.
    pub bar_height: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            qr_ecc: QrEcc::M,
            qr_mask: None,
            bar_height: DEFAULT_BAR_HEIGHT,
        }
    }
}

/// Dark rectangle in module units; origin of the symbol top left, y down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// Dark circle in module units (dots of dotted symbologies, ring marks).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    /// Centre x.
    pub x: f64,
    /// Centre y (down).
    pub y: f64,
    /// Outer diameter, not counting the ring width.
    pub diameter: f64,
    /// Width of the ring; 0 means a filled disc.
    pub ring_width: f64,
}

/// Dark hexagon in module units (MaxiCode).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hexagon {
    /// Centre x.
    pub x: f64,
    /// Centre y (down).
    pub y: f64,
    /// Short diameter (inscribed circle).
    pub diameter: f64,
    /// 0, 90, 180 or 270; 0 has the apex at the top.
    pub rotation: i32,
}

/// An encoded symbol as vector primitives in module units (1.0 = one X-dimension).
#[derive(Debug, Clone, PartialEq)]
pub struct Symbol {
    /// Width of the symbol without quiet zone.
    pub width: f64,
    /// Height of the symbol without quiet zone.
    pub height: f64,
    /// Dark rectangles.
    pub rects: Vec<Rect>,
    /// Dark circles.
    pub circles: Vec<Circle>,
    /// Dark hexagons.
    pub hexagons: Vec<Hexagon>,
}

/// Encoding failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// Zint rejected the data or the options; the text is zint's own message.
    #[error("{0}")]
    Zint(String),
    /// Zint could not allocate memory, or the data is larger than zint can address.
    #[error("barcode encoder out of memory or input too large")]
    OutOfMemory,
}

/// Encodes `data` and returns the dark modules as vector primitives.
///
/// # Errors
/// [`Error::Zint`] if zint reports an error (empty or unsuitable data, too long for the
/// symbology); zint warnings are not errors.
pub fn encode(symbology: Symbology, data: &[u8], options: &Options) -> Result<Symbol, Error> {
    // Zint reads a length of 0 as "NUL-terminated", so never hand it an empty slice.
    if data.is_empty() {
        return Err(Error::Zint("no input data".to_owned()));
    }
    let (code, option_1, option_3) = match symbology {
        Symbology::Qr => {
            let ecc = match options.qr_ecc {
                QrEcc::L => 1,
                QrEcc::M => 2,
                QrEcc::Q => 3,
                QrEcc::H => 4,
            };
            let mask = options
                .qr_mask
                .map_or(0, |m| (i32::from(m.min(7)) + 1) << 8);
            (BARCODE_QRCODE, ecc, mask)
        }
        Symbology::DataMatrix => (BARCODE_DATAMATRIX, -1, 0),
        Symbology::Code128 => (BARCODE_CODE128, -1, 0),
        Symbology::Ean13 => (BARCODE_EAN13, -1, 0),
        Symbology::Ean8 => (BARCODE_EAN8, -1, 0),
        Symbology::UpcA => (BARCODE_UPCA, -1, 0),
        Symbology::Code39 => (BARCODE_CODE39, -1, 0),
        Symbology::Itf14 => (BARCODE_ITF14, -1, 0),
        Symbology::Pdf417 => (BARCODE_PDF417, -1, 0),
        Symbology::Aztec => (BARCODE_AZTEC, -1, 0),
        Symbology::Zint(code) => (code, -1, 0),
    };
    let height = if symbology.is_linear() {
        options.bar_height
    } else {
        0.0
    };
    let encoded = ffi::Encoded::new(&ffi::Request {
        symbology: code,
        data,
        option_1,
        option_2: 0,
        option_3,
        height,
    })
    .ok_or(Error::OutOfMemory)?;
    if encoded.status() >= ZINT_ERROR {
        return Err(Error::Zint(encoded.error()));
    }
    let m = |v: f64| v / ZINT_VECTOR_SCALE;
    Ok(Symbol {
        width: m(encoded.width()),
        height: m(encoded.height()),
        rects: encoded
            .rects()
            .into_iter()
            .map(|r| Rect {
                x: m(r.x),
                y: m(r.y),
                width: m(r.width),
                height: m(r.height),
            })
            .collect(),
        circles: encoded
            .circles()
            .into_iter()
            .map(|c| Circle {
                x: m(c.x),
                y: m(c.y),
                diameter: m(c.diameter),
                ring_width: m(c.ring_width),
            })
            .collect(),
        hexagons: encoded
            .hexagons()
            .into_iter()
            .map(|h| Hexagon {
                x: m(h.x),
                y: m(h.y),
                diameter: m(h.diameter),
                rotation: h.rotation,
            })
            .collect(),
    })
}
