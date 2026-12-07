// SPDX-License-Identifier: GPL-3.0-or-later

//! The render diff itself (plan 9.1): it lets anti-aliasing noise pass and catches a moved
//! or recoloured object. Needs no PDFium.

mod diff;

use spork_render::Image;

/// A white 200 × 150 image with a black 40 × 30 box at (`x`, `y`) in `color`.
fn boxed(x: u32, y: u32, color: [u8; 4]) -> Image {
    let (width, height) = (200, 150);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for py in 0..height {
        for px in 0..width {
            let inside = (x..x + 40).contains(&px) && (y..y + 30).contains(&py);
            rgba.extend_from_slice(&if inside { color } else { [255; 4] });
        }
    }
    Image {
        width,
        height,
        rgba,
    }
}

const BLACK: [u8; 4] = [0, 0, 0, 255];

#[test]
fn equal_images_pass() {
    let a = boxed(50, 50, BLACK);
    let d = diff::difference(&a, &a);
    assert!((d.ssim - 1.0).abs() < 1e-12 && d.strong == 0.0, "{d:?}");
}

#[test]
fn edge_noise_passes() {
    let a = boxed(50, 50, BLACK);
    let mut b = a.clone();
    // Softened edges as another rasterizer might draw them: the box border in grey.
    for py in 50..80 {
        for px in [49, 90] {
            let i = ((py * 200 + px) * 4) as usize;
            b.rgba[i..i + 3].copy_from_slice(&[220, 220, 220]);
        }
    }
    let d = diff::difference(&a, &b);
    assert!(d.passes(), "{d:?}");
}

#[test]
fn a_moved_box_fails() {
    let d = diff::difference(&boxed(50, 50, BLACK), &boxed(53, 50, BLACK));
    assert!(!d.passes(), "{d:?}");
}

#[test]
fn a_recoloured_box_fails() {
    let d = diff::difference(&boxed(50, 50, BLACK), &boxed(50, 50, [236, 0, 140, 255]));
    assert!(!d.passes(), "{d:?}");
}
