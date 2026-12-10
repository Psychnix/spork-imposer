// SPDX-License-Identifier: GPL-3.0-or-later

//! QR oracle (plan 9.1): every page of the generated fixtures carries a QR code that names
//! its document and page (`fixtures/README.md`). The output is rendered with PDFium and the
//! code of every placement decoded with rxing: the right page must sit in the right place,
//! turned the right way, with its bleed visible (invariant 10, plan 9.2).

#![allow(dead_code)]

use std::path::{Path, PathBuf};

use rxing::{BarcodeFormat, RXingResultMetadataType, RXingResultMetadataValue};
use serde_json::Value;
use spork_geom::{PageBoxes, Point, Quadrant, Rect, Size, Transform};
use spork_model::SourceId;
use spork_model::imposed::{Path as ClipPath, Placement, SourcePage};
use spork_model::layout::SlotKey;
use spork_render::Image;

mod driver;
pub use driver::*;

/// Points per millimetre.
pub const MM: f64 = 72.0 / 25.4;

/// One page of a generated fixture, as `fixtures/generated/manifest.json` describes it.
#[derive(Clone, Debug)]
pub struct FixturePage {
    /// Boxes, `/Rotate` and `/UserUnit` as in the file.
    pub boxes: PageBoxes,
    /// Content of its QR code.
    pub payload: String,
    /// The QR code with its quiet zone, in the page's PDF user space; row 0 is at the top.
    pub qr: Rect,
    /// Edge of the code in modules, without the quiet zone of 4 modules each side.
    pub qr_modules: u32,
}

/// A generated fixture.
#[derive(Clone, Debug)]
pub struct Fixture {
    /// Name in the manifest.
    pub name: String,
    /// The PDF.
    pub path: PathBuf,
    /// Its pages.
    pub pages: Vec<FixturePage>,
}

fn missing(what: &Path) -> Option<Fixture> {
    assert!(
        std::env::var_os("SPORK_REQUIRE_FIXTURES").is_none(),
        "{} missing; run `cargo xtask gen-fixtures`",
        what.display()
    );
    eprintln!(
        "SKIPPED: {} missing; run `cargo xtask gen-fixtures`",
        what.display()
    );
    None
}

/// The generated fixture `name`, or `None` (the test is skipped) if `cargo xtask
/// gen-fixtures` has not run. With `SPORK_REQUIRE_FIXTURES` set, a missing fixture fails.
pub fn fixture(name: &str) -> Option<Fixture> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/generated");
    let manifest = dir.join("manifest.json");
    let Ok(text) = std::fs::read_to_string(&manifest) else {
        return missing(&manifest);
    };
    let all: Value = serde_json::from_str(&text).expect("manifest");
    let entry = all
        .as_array()
        .expect("manifest array")
        .iter()
        .find(|f| f["name"] == name)
        .unwrap_or_else(|| panic!("fixture {name} is not in the manifest"));
    let path = dir.join(entry["file"].as_str().expect("file"));
    if !path.is_file() {
        return missing(&path);
    }
    let pages = entry["pages"]
        .as_array()
        .expect("pages")
        .iter()
        .map(|p| FixturePage {
            boxes: PageBoxes {
                media: rect(&p["media"]).expect("media"),
                crop: rect(&p["crop"]),
                bleed: rect(&p["bleed"]),
                trim: rect(&p["trim"]),
                art: None,
                rotate: Quadrant::from_degrees(p["rotate"].as_i64().expect("rotate"))
                    .expect("rotate is a quarter turn"),
                user_unit: p["user_unit"].as_f64().expect("user unit"),
            },
            payload: p["qr"].as_str().expect("qr").to_owned(),
            qr: rect(&p["qr_rect"]).expect("qr_rect; regenerate the fixtures"),
            qr_modules: p["qr_modules"]
                .as_u64()
                .and_then(|m| u32::try_from(m).ok())
                .expect("qr_modules; regenerate the fixtures"),
        })
        .collect();
    Some(Fixture {
        name: name.to_owned(),
        path,
        pages,
    })
}

fn rect(value: &Value) -> Option<Rect> {
    let n: Vec<f64> = value.as_array()?.iter().filter_map(Value::as_f64).collect();
    (n.len() == 4).then(|| Rect::new(n[0], n[1], n[2], n[3]))
}

/// The trim size of `page` as it appears on the sheet when turned by `turn`.
pub fn turned_trim(page: &FixturePage, turn: Quadrant) -> Size {
    turn.rotate_size(page.boxes.effective().trim.size())
}

/// Places page `index` of `source` (described by `page`) so that its trim, turned clockwise by
/// `turn`, has its lower-left corner at `at` on the sheet. `/Rotate` and `/UserUnit` of the
/// page are taken into account; the clip is its turned bleed box.
pub fn place(
    source: SourceId,
    index: u32,
    page: &FixturePage,
    slot: SlotKey,
    at: Point,
    turn: Quadrant,
) -> Placement {
    let eff = page.boxes.effective();
    let quarter = Transform::quadrant_in_place(turn, eff.media.size());
    let trim = quarter.apply_rect(eff.trim);
    let bleed = quarter.apply_rect(eff.bleed);
    let shift = Transform::translate(at.x - trim.x0, at.y - trim.y0);
    Placement {
        slot,
        logical_page: None,
        source: Some(SourcePage {
            source,
            page_index: index,
        }),
        folio: None,
        trim_rect: shift.apply_rect(trim),
        clip: ClipPath::rect(shift.apply_rect(bleed)),
        ctm: eff.to_page.then(quarter).then(shift),
        generated_bleed: None,
        creep_shift: Point::default(),
        is_override: false,
        head: Quadrant::R0,
        spine: None,
    }
}

/// A rendered output page.
pub struct Rendered {
    /// The pixels.
    pub image: Image,
    /// The page (media box) in points; its lower-left corner is the sheet origin.
    pub size: Size,
}

impl Rendered {
    /// Pixel coordinates of a sheet point (y upwards on the sheet, downwards in the image).
    pub fn to_pixel(&self, p: Point) -> (f64, f64) {
        let sx = f64::from(self.image.width) / self.size.w;
        let sy = f64::from(self.image.height) / self.size.h;
        (p.x * sx, (self.size.h - p.y) * sy)
    }

    /// The pixel at a sheet point, if it is on the page.
    pub fn at(&self, p: Point) -> Option<[u8; 4]> {
        let (x, y) = self.to_pixel(p);
        if x < 0.0 || y < 0.0 {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        self.image.pixel(x as u32, y as u32)
    }

    /// Luminance of the pixels in `[x0, x1) × [y0, y1)` (clamped to the image), composited
    /// on white, with the clamped origin.
    fn luma(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> (Vec<u8>, u32, u32, u32, u32) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let clamp = |v: f64, max: u32| (v.max(0.0) as u32).min(max);
        let (w, h) = (self.image.width, self.image.height);
        let (x0, y0, x1, y1) = (clamp(x0, w), clamp(y0, h), clamp(x1, w), clamp(y1, h));
        let mut out = Vec::with_capacity(((x1 - x0) * (y1 - y0)) as usize);
        for y in y0..y1 {
            for x in x0..x1 {
                let [r, g, b, a] = self.image.pixel(x, y).unwrap_or([255; 4]);
                let l = (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000;
                let a = u32::from(a);
                #[allow(clippy::cast_possible_truncation)]
                out.push(((l * a + 255 * (255 - a)) / 255) as u8);
            }
        }
        (out, x1 - x0, y1 - y0, x0, y0)
    }
}

/// Magenta of the fixtures' bleed frame (`0 1 0 0 k`) as PDFium renders it.
pub fn is_magenta(p: [u8; 4]) -> bool {
    p[0] > 180 && p[1] < 80 && p[2] > 100
}

/// Paper white.
pub fn is_white(p: [u8; 4]) -> bool {
    p.iter().all(|&c| c > 240)
}

/// Relative luminance 0..255 of a pixel composited on white.
fn luminance(p: [u8; 4]) -> u32 {
    let [r, g, b, a] = p.map(u32::from);
    let l = (r * 299 + g * 587 + b * 114) / 1000;
    (l * a + 255 * (255 - a)) / 255
}

/// Checks one placement on a rendered page; every problem is one line.
///
/// - The QR code is decoded where the placement puts it (its own surroundings only), and
///   names the expected document and page.
/// - Its three finder patterns are where the placement puts the code's upper-left,
///   upper-right and lower-left corners: a turned code has one of them at the fourth corner.
/// - rxing does not report the code as mirrored.
/// - Every point rxing reports lies on the expected code.
/// - With 1.5 mm bleed or more: 1 mm inside the trim is the white page at the middle of each
///   edge. 1 mm outside is the magenta bleed frame where the placement's clip leaves 1.5 mm or
///   more, and not magenta where the clip leaves (almost) nothing: there the bleed is cut off.
pub fn check_placement(
    rendered: &Rendered,
    placement: &Placement,
    page: &FixturePage,
) -> Vec<String> {
    let mut problems = Vec::new();
    let tag = &page.payload;
    let q = page.qr;
    let pixel = |x: f64, y: f64| rendered.to_pixel(placement.ctm.apply(Point::new(x, y)));
    let corners =
        [(q.x0, q.y0), (q.x0, q.y1), (q.x1, q.y1), (q.x1, q.y0)].map(|(x, y)| pixel(x, y));
    let min_x = corners.iter().map(|c| c.0).fold(f64::MAX, f64::min);
    let max_x = corners.iter().map(|c| c.0).fold(f64::MIN, f64::max);
    let min_y = corners.iter().map(|c| c.1).fold(f64::MAX, f64::min);
    let max_y = corners.iter().map(|c| c.1).fold(f64::MIN, f64::max);
    // Only the code's own surroundings: a code elsewhere (another page) must not count.
    let margin = 0.15 * (max_x - min_x);
    let (luma, w, h, ox, oy) = rendered.luma(
        min_x - margin,
        min_y - margin,
        max_x + margin,
        max_y + margin,
    );
    match rxing::helpers::detect_in_luma(luma, w, h, Some(BarcodeFormat::QR_CODE)) {
        Err(e) => problems.push(format!("{tag}: no QR code where expected ({e})")),
        Ok(found) => {
            if found.getText() != page.payload {
                problems.push(format!("{tag}: wrong page, found {}", found.getText()));
            }
            let mirrored = found
                .getRXingResultMetadata()
                .get(&RXingResultMetadataType::IS_MIRRORED);
            if matches!(mirrored, Some(RXingResultMetadataValue::IsMirrored(true))) {
                problems.push(format!("{tag}: mirrored"));
            }
            for point in found.getPoints() {
                let (x, y) = (
                    f64::from(point.x) + f64::from(ox),
                    f64::from(point.y) + f64::from(oy),
                );
                if x < min_x || x > max_x || y < min_y || y > max_y {
                    problems.push(format!(
                        "{tag}: code found off its place at ({x:.0}, {y:.0})"
                    ));
                }
            }
        }
    }

    // Finder patterns: a dark 3×3 centre, a light ring 2 modules out, a dark ring 3 modules
    // out. Centres sit 7.5 modules (quiet zone 4 + 3.5) in from the corners of `qr`.
    let module = q.width() / f64::from(page.qr_modules + 8);
    let inset = 7.5 * module;
    for (corner, cx, cy) in [
        ("upper-left", q.x0 + inset, q.y1 - inset),
        ("upper-right", q.x1 - inset, q.y1 - inset),
        ("lower-left", q.x0 + inset, q.y0 + inset),
    ] {
        let mut samples = vec![(0.0, 0.0, true)];
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            samples.push((2.0 * dx, 2.0 * dy, false));
            samples.push((3.0 * dx, 3.0 * dy, true));
        }
        let fits = samples.iter().all(|&(dx, dy, dark)| {
            let at = placement
                .ctm
                .apply(Point::new(cx + dx * module, cy + dy * module));
            rendered
                .at(at)
                .map(luminance)
                .is_some_and(|l| if dark { l < 100 } else { l > 160 })
        });
        if !fits {
            problems.push(format!(
                "{tag}: no finder pattern at the {corner} corner (turned?)"
            ));
        }
    }

    // The bleed stays visible where the clip leaves room for it and is cut off where it does
    // not: 1 mm outside the trim, at the middle of each edge. 1 mm inside is the white page.
    let eff = page.boxes.effective();
    let bleed = [
        eff.trim.x0 - eff.bleed.x0,
        eff.trim.y0 - eff.bleed.y0,
        eff.bleed.x1 - eff.trim.x1,
        eff.bleed.y1 - eff.trim.y1,
    ]
    .into_iter()
    .fold(f64::MAX, f64::min);
    if bleed >= 1.5 * MM {
        let t = placement.trim_rect;
        let clip = placement.clip.bounds().unwrap_or(t);
        let c = t.center();
        for (edge, at, out, room) in [
            (
                "left",
                Point::new(t.x0, c.y),
                Point::new(-MM, 0.0),
                t.x0 - clip.x0,
            ),
            (
                "right",
                Point::new(t.x1, c.y),
                Point::new(MM, 0.0),
                clip.x1 - t.x1,
            ),
            (
                "bottom",
                Point::new(c.x, t.y0),
                Point::new(0.0, -MM),
                t.y0 - clip.y0,
            ),
            (
                "top",
                Point::new(c.x, t.y1),
                Point::new(0.0, MM),
                clip.y1 - t.y1,
            ),
        ] {
            let outside = rendered.at(Point::new(at.x + out.x, at.y + out.y));
            let inside = rendered.at(Point::new(at.x - out.x, at.y - out.y));
            if room >= 1.5 * MM && !outside.is_some_and(is_magenta) {
                problems.push(format!("{tag}: no bleed at the {edge} edge ({outside:?})"));
            }
            if room < 0.25 * MM && outside.is_some_and(is_magenta) {
                problems.push(format!("{tag}: bleed not cut off at the {edge} edge"));
            }
            if !inside.is_some_and(is_white) {
                problems.push(format!(
                    "{tag}: trim misplaced at the {edge} edge ({inside:?})"
                ));
            }
        }
    }
    problems
}
