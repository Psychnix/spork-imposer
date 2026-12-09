// SPDX-License-Identifier: GPL-3.0-or-later

//! `Drawing` to PDF (spec `docs/specs/exporte.md` section 9): cut plans, imposition
//! schemes, folding dummies and the job report.
//!
//! PDF 1.7, one page per [`spork_model::drawing::DrawPage`]. Paths are filled (non-zero
//! winding) and then stroked, groups become `q … cm … Q`, and text is shaped with the
//! built-in Inter fonts only (never with system fonts), embedded as subsets with a
//! `ToUnicode` map. The output is deterministic (ADR-0016): dates come from the context,
//! the file id from the content.

use std::fmt::Write as _;
use std::io;
use std::path::Path;

use spork_geom::{Point, Transform};
use spork_model::RenderContext;
use spork_model::drawing::{Color, DrawItem, DrawPage, Drawing, Pen, TextAnchor};

use crate::compose::{num, path_ops, text};
use crate::fonts::{EmbeddedFonts, FontBook, FontError};
use crate::marks::PageResources;
use crate::writer::{PdfOut, reference};

/// Name written as `/Producer` and `/Creator`.
const PRODUCER: &str = "Spork Imposer";
/// Family of regular text.
const REGULAR: &str = "Inter";
/// Family of bold text.
const BOLD: &str = "Inter SemiBold";

/// Writing a drawing failed.
#[derive(Debug, thiserror::Error)]
pub enum DrawingError {
    /// The drawing has no page; a PDF file needs at least one.
    #[error("the drawing has no pages")]
    Empty,
    /// A font cannot be embedded.
    #[error(transparent)]
    Font(#[from] FontError),
    /// The file cannot be written.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Writes `drawing` as PDF 1.7 to `path`.
///
/// # Errors
/// If the drawing has no page, a font cannot be embedded or the file cannot be written.
pub fn write(drawing: &Drawing, context: &RenderContext, path: &Path) -> Result<(), DrawingError> {
    if drawing.pages.is_empty() {
        return Err(DrawingError::Empty);
    }
    let (mut out, roots) = PdfOut::create_plain(path, "1.7")?;
    let mut book = FontBook::bundled_only();
    let mut fonts = EmbeddedFonts::default();

    let mut kids = Vec::with_capacity(drawing.pages.len());
    for page in &drawing.pages {
        let mut resources = PageResources::default();
        let mut content = String::new();
        {
            let mut painter = Painter {
                out: &mut out,
                book: &mut book,
                fonts: &mut fonts,
                resources: &mut resources,
            };
            for item in &page.items {
                painter.item(item, &mut content);
            }
        }
        let stream = out.add_stream("<< >>", content.as_bytes())?;
        let object = out.add_object(&format!(
            "<< /Type /Page /Parent {} /MediaBox {} /Contents {} /Resources << {}>> >>",
            reference(roots.pages),
            media_box(page),
            reference(stream),
            resources.entries()
        ))?;
        kids.push(object);
    }
    fonts.finish(&book, &mut out)?;

    let kid_list: Vec<String> = kids.iter().map(|k| reference(*k)).collect();
    out.write_object(
        roots.pages,
        &format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kid_list.join(" "),
            kids.len()
        ),
    )?;
    out.write_object(roots.info, &info(drawing, context))?;
    out.write_object(
        roots.root,
        &format!("<< /Type /Catalog /Pages {} >>", reference(roots.pages)),
    )?;
    out.finish(roots)?;
    Ok(())
}

fn media_box(page: &DrawPage) -> String {
    format!("[0 0 {} {}]", num(page.size.w), num(page.size.h))
}

/// The information dictionary; dates from the context.
fn info(drawing: &Drawing, context: &RenderContext) -> String {
    let t = spork_expr::DateTime::from_unix(context.now, context.utc_offset_minutes);
    let offset = context.utc_offset_minutes;
    let sign = if offset < 0 { '-' } else { '+' };
    let (oh, om) = (offset.unsigned_abs() / 60, offset.unsigned_abs() % 60);
    let date = format!(
        "D:{:04}{:02}{:02}{:02}{:02}{:02}{sign}{oh:02}'{om:02}'",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    );
    format!(
        "<< /Title {} /Producer {} /Creator {} /CreationDate {} /ModDate {} >>",
        text(&drawing.title),
        text(PRODUCER),
        text(PRODUCER),
        text(&date),
        text(&date)
    )
}

struct Painter<'a> {
    out: &'a mut PdfOut,
    book: &'a mut FontBook,
    fonts: &'a mut EmbeddedFonts,
    resources: &'a mut PageResources,
}

/// One line of text to paint.
struct TextSpec<'a> {
    text: &'a str,
    at: Point,
    size: f64,
    angle: f64,
    anchor: TextAnchor,
    bold: bool,
    color: Color,
}

impl Painter<'_> {
    fn item(&mut self, item: &DrawItem, content: &mut String) {
        match item {
            DrawItem::Path { path, stroke, fill } => {
                content.push_str("q\n");
                if let Some(color) = fill {
                    let _ = writeln!(content, "{}", color_ops(*color, false));
                }
                if let Some(pen) = stroke {
                    pen_ops(pen, content);
                }
                let paint = match (stroke.is_some(), fill.is_some()) {
                    (true, true) => "B",
                    (true, false) => "S",
                    (false, true) => "f",
                    (false, false) => "n",
                };
                let _ = writeln!(content, "{}{paint}", path_ops(path));
                content.push_str("Q\n");
            }
            DrawItem::Text {
                text,
                at,
                size,
                angle,
                anchor,
                bold,
                color,
            } => self.text(
                &TextSpec {
                    text,
                    at: *at,
                    size: *size,
                    angle: *angle,
                    anchor: *anchor,
                    bold: *bold,
                    color: *color,
                },
                content,
            ),
            DrawItem::Group { transform, items } => {
                let _ = writeln!(content, "q {} cm", matrix(*transform));
                for item in items {
                    self.item(item, content);
                }
                content.push_str("Q\n");
            }
        }
    }

    fn text(&mut self, spec: &TextSpec<'_>, content: &mut String) {
        let family = if spec.bold { BOLD } else { REGULAR };
        let line = self.book.layout(family, spec.size, spec.text);
        if line.glyphs.is_empty() {
            return;
        }
        let radians = spec.angle * std::f64::consts::PI / 180.0;
        let (sin, cos) = (libm::sin(radians), libm::cos(radians));
        let shift = match spec.anchor {
            TextAnchor::Start => 0.0,
            TextAnchor::Middle => -line.width / 2.0,
            TextAnchor::End => -line.width,
        };
        let _ = writeln!(
            content,
            "q {} {} {} {} {} {} cm {}",
            num(cos),
            num(sin),
            num(-sin),
            num(cos),
            num(spec.at.x),
            num(spec.at.y),
            color_ops(spec.color, false)
        );
        content.push_str("BT\n");
        let mut current = None;
        for glyph in &line.glyphs {
            let (name, cid, object) = self.fonts.cid(self.book, self.out, glyph);
            self.resources.fonts.insert(name.clone(), object);
            if current.as_ref() != Some(&name) {
                let _ = writeln!(content, "/{name} {} Tf", num(spec.size));
                current = Some(name);
            }
            let _ = writeln!(
                content,
                "1 0 0 1 {} {} Tm <{cid:04X}> Tj",
                num(shift + glyph.x),
                num(glyph.y)
            );
        }
        content.push_str("ET\nQ\n");
    }
}

fn pen_ops(pen: &Pen, content: &mut String) {
    let _ = write!(
        content,
        "{} {} w ",
        color_ops(pen.color, true),
        num(pen.width.max(0.0))
    );
    if !pen.dash.is_empty() {
        let dash: Vec<String> = pen.dash.iter().map(|d| num(*d)).collect();
        let _ = write!(content, "[{}] 0 d ", dash.join(" "));
    }
    content.push('\n');
}

/// The operator that sets a colour, for stroking or filling.
fn color_ops(color: Color, stroke: bool) -> String {
    let unit = |v: f64| {
        num(if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        })
    };
    match color {
        Color::Gray { level } => format!("{} {}", unit(level), if stroke { "G" } else { "g" }),
        Color::Rgb { r, g, b } => format!(
            "{} {} {} {}",
            unit(r),
            unit(g),
            unit(b),
            if stroke { "RG" } else { "rg" }
        ),
        Color::Cmyk { c, m, y, k } => format!(
            "{} {} {} {} {}",
            unit(c),
            unit(m),
            unit(y),
            unit(k),
            if stroke { "K" } else { "k" }
        ),
    }
}

fn matrix(t: Transform) -> String {
    t.to_array().map(num).join(" ")
}
