// SPDX-License-Identifier: GPL-3.0-or-later

//! The symbols of the four looks, drawn here (no image files): a disc in the colour of the look
//! with a mark that tells the looks apart without colour.

use super::model::Look;

/// Width and height of a symbol in pixels.
pub const SIZE: u32 = 32;

/// The symbol of a look as RGBA rows, `SIZE` × `SIZE`.
#[must_use]
pub fn rgba(look: Look) -> Vec<u8> {
    let (r, g, b) = match look {
        Look::Ready => (0x2e, 0x9d, 0x57),
        Look::Working => (0x2f, 0x6f, 0xd6),
        Look::Error => (0xd2, 0x3b, 0x3b),
        Look::Offline => (0x8a, 0x8a, 0x8a),
    };
    let mut out = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    let centre = (SIZE as f32 - 1.0) / 2.0;
    let radius = SIZE as f32 / 2.0 - 1.0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (dx, dy) = (x as f32 - centre, y as f32 - centre);
            let distance = (dx * dx + dy * dy).sqrt();
            // Soft edge of one pixel.
            let cover = (radius - distance + 0.5).clamp(0.0, 1.0);
            let inside = match look {
                // A ring: the service is away.
                Look::Offline => cover > 0.0 && distance > radius - 4.0,
                _ => cover > 0.0,
            };
            let white = cover > 0.0 && mark(look, dx, dy);
            let (pr, pg, pb, a) = if white {
                (0xff, 0xff, 0xff, 0xff)
            } else if inside {
                (r, g, b, (cover * 255.0) as u8)
            } else {
                (0, 0, 0, 0)
            };
            out.extend_from_slice(&[pr, pg, pb, a]);
        }
    }
    out
}

/// The white mark inside the disc.
fn mark(look: Look, dx: f32, dy: f32) -> bool {
    match look {
        // A small dot in the middle.
        Look::Ready => dx * dx + dy * dy < 9.0,
        // Two bars: work goes on.
        Look::Working => dy.abs() < 7.0 && ((dx + 4.0).abs() < 1.6 || (dx - 4.0).abs() < 1.6),
        // An exclamation mark.
        Look::Error => dx.abs() < 1.8 && ((-9.0..3.0).contains(&dy) || (6.0..9.0).contains(&dy)),
        Look::Offline => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_has_a_symbol_of_its_own() {
        let symbols: Vec<Vec<u8>> = Look::ALL.iter().map(|&l| rgba(l)).collect();
        for symbol in &symbols {
            assert_eq!(symbol.len(), (SIZE * SIZE * 4) as usize);
            // Corners are transparent.
            assert_eq!(symbol[3], 0);
        }
        for (i, a) in symbols.iter().enumerate() {
            for b in &symbols[i + 1..] {
                assert_ne!(a, b);
            }
        }
        // The offline ring is hollow, the others are filled.
        let middle = ((SIZE / 2 * SIZE + SIZE / 2 + 6) * 4 + 3) as usize;
        assert_eq!(rgba(Look::Offline)[middle], 0);
        assert_eq!(rgba(Look::Ready)[middle], 0xff);
    }
}
