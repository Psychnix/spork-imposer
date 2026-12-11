// SPDX-License-Identifier: GPL-3.0-or-later

//! Protocol of the render worker `spork-render-worker` (frames from `spork-ipc`).
//!
//! Version 2 carries thumbnails and page objects. Version 3 (M8c) adds [`Request::Tile`]: a
//! square piece of a page image that is too large to render whole, for the zoom levels of the
//! sheet view (spec `ui/canvas` 3.2).

use serde::{Deserialize, Serialize};
use spork_ipc::Protocol;

/// Protocol name and version of the render worker.
pub const PROTOCOL: Protocol = Protocol {
    name: "render",
    version: 3,
};

/// Largest RGBA payload of one [`Image`]: a frame is at most [`spork_ipc::MAX_FRAME_LEN`],
/// minus headroom for the rest of the response. Larger thumbnails are refused with
/// [`Response::Failed`] instead of ending the worker.
pub const MAX_IMAGE_BYTES: usize = spork_ipc::MAX_FRAME_LEN - 64 * 1024;

/// Edge length of a tile in pixels; tiles at the right and bottom border are smaller.
pub const TILE_SIZE: u32 = 512;

/// Largest longest edge of a page image that can be cut into tiles (level 6 of the sheet view:
/// 2048 · 2^4 pixels).
pub const MAX_TILE_EDGE: u32 = 32_768;

/// Size in pixels of the page image whose longest edge is `edge`, for a page of
/// `width` × `height` points, as the worker renders it for [`Request::Tile`]: the scale is
/// `edge / longest side`, each side is rounded to whole pixels, and none is smaller than one.
///
/// The worker and the tile service of the app both compute the grid with this function.
#[must_use]
pub fn page_image_size(width: f32, height: f32, edge: u32) -> (u32, u32) {
    let edge = f32::from(u16::try_from(edge).unwrap_or(u16::MAX));
    let scale = (edge / width).min(edge / height);
    let side = |points: f32| {
        // Rounded and at least 1; the value is small and positive, so the cast is exact.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let px = (points * scale).round().max(1.0) as u32;
        px
    };
    (side(width), side(height))
}

/// Number of tile columns and rows of a page image of `size` pixels.
#[must_use]
pub const fn tile_grid(size: (u32, u32)) -> (u32, u32) {
    (size.0.div_ceil(TILE_SIZE), size.1.div_ceil(TILE_SIZE))
}

/// Handle of a document opened in the worker. Valid until [`Request::Close`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DocId(pub u32);

/// An axis-aligned rectangle in PDF user space (points), normalized so that `x0 <= x1` and
/// `y0 <= y1`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    /// Left edge.
    pub x0: f64,
    /// Bottom edge.
    pub y0: f64,
    /// Right edge.
    pub x1: f64,
    /// Top edge.
    pub y1: f64,
}

/// One image placed on a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageInfo {
    /// Rectangle around the placed image, in user space points.
    pub bounds: Bounds,
    /// Pixel width of the image itself.
    pub width_px: u32,
    /// Pixel height of the image itself.
    pub height_px: u32,
    /// Effective resolution in pixels per inch: the lower of the horizontal and vertical
    /// values, for a user unit of 1.
    pub ppi: f64,
}

/// The page objects of one page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageObjects {
    /// Rectangle around all page objects in user space points (not rotated, not shifted to
    /// the MediaBox origin); `None` for a blank page.
    pub content: Option<Bounds>,
    /// All placed images in drawing order, including those inside form XObjects.
    pub images: Vec<ImageInfo>,
}

/// A request to the render worker. Paths are UTF-8. Page numbers count from 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    /// Liveness check; fails if PDFium could not be loaded.
    Ping,
    /// Opens a PDF for rendering.
    Open {
        /// Source file.
        path: String,
        /// Password for an encrypted file, if any.
        password: Option<spork_ipc::Password>,
    },
    /// Renders a page to fit into a box, keeping its aspect ratio.
    Thumbnail {
        /// Document from [`Response::Opened`].
        doc: DocId,
        /// Page index from 0.
        page: u32,
        /// Largest width in pixels.
        max_width: u32,
        /// Largest height in pixels.
        max_height: u32,
    },
    /// Renders one tile of a page image whose longest edge is `edge` pixels (at most
    /// [`MAX_TILE_EDGE`]): the page is scaled so that its longest side is exactly `edge`
    /// pixels (see [`page_image_size`]) and cut into squares of [`TILE_SIZE`] pixels, counted
    /// from the top left. Tiles at the right and bottom border are smaller. The pixels equal
    /// those of a thumbnail of the same size, up to one step per channel. Only the tile is
    /// rendered, so a very large image costs no more memory than a small one.
    Tile {
        /// Document from [`Response::Opened`].
        doc: DocId,
        /// Page index from 0.
        page: u32,
        /// Longest edge of the whole page image in pixels.
        edge: u32,
        /// Tile column from 0.
        col: u32,
        /// Tile row from 0.
        row: u32,
    },
    /// Analyses the page objects of a page: content area and placed images.
    Objects {
        /// Document from [`Response::Opened`].
        doc: DocId,
        /// Page index from 0.
        page: u32,
    },
    /// Closes a document.
    Close {
        /// Document from [`Response::Opened`].
        doc: DocId,
    },
}

/// The render worker's answer to one [`Request`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Response {
    /// Answer to [`Request::Ping`].
    Pong,
    /// Answer to [`Request::Open`].
    Opened {
        /// Handle for later requests.
        doc: DocId,
        /// Number of pages.
        pages: u32,
    },
    /// Answer to [`Request::Thumbnail`].
    Image(Image),
    /// Answer to [`Request::Tile`].
    Tile {
        /// The tile.
        image: Image,
        /// Width of the whole page image in pixels.
        full_width: u32,
        /// Height of the whole page image in pixels.
        full_height: u32,
    },
    /// Answer to [`Request::Objects`].
    Objects(PageObjects),
    /// Answer to [`Request::Close`].
    Closed,
    /// The request failed; the worker keeps running.
    Failed {
        /// Technical error message.
        message: String,
    },
}

/// A rendered image: 8-bit RGBA, straight alpha, rows from top to bottom, no padding.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    #[serde(with = "serde_bytes")]
    pub rgba: Vec<u8>,
}

impl Image {
    /// The RGBA value at `(x, y)`, or `None` outside the image.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        let p = self.rgba.get(i..i + 4)?;
        Some([p[0], p[1], p[2], p[3]])
    }
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Image")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("rgba", &format_args!("[{} bytes]", self.rgba.len()))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_frame_round_trips_compactly() {
        let image = Image {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
        };
        let mut buf = Vec::new();
        spork_ipc::write_frame(&mut buf, &Response::Image(image.clone())).unwrap();
        // 4 length bytes, variant, width, height, byte-string length, 8 pixel bytes.
        assert_eq!(buf.len(), 4 + 1 + 1 + 1 + 1 + 8);
        let back: Response = spork_ipc::read_frame(&mut buf.as_slice()).unwrap().unwrap();
        assert_eq!(back, Response::Image(image.clone()));
        assert_eq!(image.pixel(1, 0), Some([0, 0, 255, 255]));
        assert_eq!(image.pixel(2, 0), None);
    }

    #[test]
    fn objects_round_trip() {
        let objects = PageObjects {
            content: Some(Bounds {
                x0: 10.0,
                y0: 20.0,
                x1: 82.0,
                y1: 56.0,
            }),
            images: vec![ImageInfo {
                bounds: Bounds {
                    x0: 10.0,
                    y0: 20.0,
                    x1: 82.0,
                    y1: 56.0,
                },
                width_px: 100,
                height_px: 50,
                ppi: 100.0,
            }],
        };
        let mut buf = Vec::new();
        spork_ipc::write_frame(&mut buf, &Response::Objects(objects.clone())).unwrap();
        let back: Response = spork_ipc::read_frame(&mut buf.as_slice()).unwrap().unwrap();
        assert_eq!(back, Response::Objects(objects));
        let empty = Response::Objects(PageObjects {
            content: None,
            images: Vec::new(),
        });
        buf.clear();
        spork_ipc::write_frame(&mut buf, &empty).unwrap();
        let back: Response = spork_ipc::read_frame(&mut buf.as_slice()).unwrap().unwrap();
        assert_eq!(back, empty);
    }

    #[test]
    fn the_page_image_has_the_longest_edge_asked_for() {
        // A4 in points: 595.28 × 841.89.
        assert_eq!(page_image_size(595.28, 841.89, 4096), (2896, 4096));
        assert_eq!(page_image_size(841.89, 595.28, 4096), (4096, 2896));
        // Square pages and tiny ones keep at least one pixel per side.
        assert_eq!(page_image_size(100.0, 100.0, 512), (512, 512));
        assert_eq!(page_image_size(1000.0, 0.1, 512), (512, 1));
        assert_eq!(tile_grid((2896, 4096)), (6, 8));
        assert_eq!(tile_grid((512, 1)), (1, 1));
        assert_eq!(tile_grid((513, 1024)), (2, 2));
    }

    #[test]
    fn a_tile_request_and_its_answer_round_trip() {
        let request = Request::Tile {
            doc: DocId(3),
            page: 7,
            edge: 4096,
            col: 2,
            row: 5,
        };
        let mut buf = Vec::new();
        spork_ipc::write_frame(&mut buf, &request).unwrap();
        let back: Request = spork_ipc::read_frame(&mut buf.as_slice()).unwrap().unwrap();
        assert_eq!(back, request);
        let answer = Response::Tile {
            image: Image {
                width: 1,
                height: 1,
                rgba: vec![1, 2, 3, 4],
            },
            full_width: 2896,
            full_height: 4096,
        };
        buf.clear();
        spork_ipc::write_frame(&mut buf, &answer).unwrap();
        let back: Response = spork_ipc::read_frame(&mut buf.as_slice()).unwrap().unwrap();
        assert_eq!(back, answer);
    }

    #[test]
    fn password_is_not_debug_printed() {
        let request = Request::Open {
            path: "a.pdf".to_owned(),
            password: Some(spork_ipc::Password("secret".to_owned())),
        };
        let text = format!("{request:?}");
        assert!(!text.contains("secret"), "{text}");
        assert!(text.contains("Password(***)"), "{text}");
    }
}
