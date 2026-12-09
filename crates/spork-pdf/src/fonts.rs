// SPDX-License-Identifier: GPL-3.0-or-later

//! Text of marks (plan 6.4 item 5): font choice with fallback, shaping, subsetting and
//! embedding as Type0 font.
//!
//! Fonts come from `resources/fonts` (built in) or, for other family names and characters
//! the built-in fonts lack, from the fonts installed on the system. Each line is split into
//! bidirectional runs (Unicode bidi algorithm), each run into pieces of one font, and every
//! piece is shaped with `harfrust` (kerning, ligatures, Arabic joining); `skrifa` reads the
//! metrics and the embedding rights. Fonts that forbid embedding are skipped. Each font used in a document is embedded once, as subset with the
//! used glyphs, as `Type0` / `CIDFontType2` (TrueType outlines) or `CIDFontType0` (CFF) with
//! a `ToUnicode` map, so text can be searched and copied.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::Arc;

use harfrust::{Buffer, Direction, ShapeOptions, ShaperFont};
use skrifa::instance::{LocationRef, Size};
use skrifa::raw::TableProvider;
use skrifa::string::StringId;
use skrifa::{FontRef, GlyphId, MetadataProvider, Tag};
use spork_qpdf::ObjRef;
use unicode_bidi::BidiInfo;

use crate::writer::PdfOut;

/// Family used when the requested one is unknown.
pub const DEFAULT_FAMILY: &str = "Inter";

/// Built-in fonts: family name and file.
const BUNDLED: [(&str, &[u8]); 5] = [
    (
        "Inter",
        include_bytes!("../../../resources/fonts/inter/Inter-Regular.ttf"),
    ),
    (
        "Inter SemiBold",
        include_bytes!("../../../resources/fonts/inter/Inter-SemiBold.ttf"),
    ),
    (
        "JetBrains Mono",
        include_bytes!("../../../resources/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf"),
    ),
    (
        "Noto Sans Arabic",
        include_bytes!("../../../resources/fonts/noto-sans-arabic/NotoSansArabic-Regular.ttf"),
    ),
    (
        "Noto Sans Hebrew",
        include_bytes!("../../../resources/fonts/noto-sans-hebrew/NotoSansHebrew-Regular.ttf"),
    ),
];

/// Built-in fallbacks after the requested font, in this order.
const FALLBACKS: [&str; 3] = ["Inter", "Noto Sans Arabic", "Noto Sans Hebrew"];

impl std::fmt::Debug for FontBook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontBook")
            .field(
                "fonts",
                &self.fonts.iter().map(|x| &x.family).collect::<Vec<_>>(),
            )
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for EmbeddedFonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmbeddedFonts")
            .field("used", &self.used.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Index of a font in a [`FontBook`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FontId(usize);

/// A font file.
struct Font {
    /// Family name as requested.
    family: String,
    data: Arc<Vec<u8>>,
    index: u32,
    /// PostScript name, for `/BaseFont`.
    postscript: String,
    /// The font prepared for shaping.
    shaping: harfrust::Font,
}

/// One glyph of a laid out line, in points relative to the line's origin.
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    /// Font.
    pub font: FontId,
    /// Glyph id in the font file.
    pub gid: u16,
    /// Position of the glyph origin.
    pub x: f64,
    /// Position of the glyph origin.
    pub y: f64,
    /// Text the glyph stands for; empty for the further glyphs of a cluster.
    pub text: String,
}

/// A laid out line of text.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Line {
    /// Glyphs in drawing order.
    pub glyphs: Vec<Glyph>,
    /// Advance width in points.
    pub width: f64,
    /// Height above the baseline (ascender of the main font), in points.
    pub ascent: f64,
    /// Depth below the baseline (descender, negative), in points.
    pub descent: f64,
    /// Characters no font has; drawn as the missing-glyph box.
    pub missing: BTreeSet<char>,
    /// The requested family was not found or may not be embedded; `DEFAULT_FAMILY` was used.
    pub substituted: Option<String>,
}

/// The fonts of one composition: built-in ones and system fonts loaded on demand.
#[derive(Default)]
pub struct FontBook {
    fonts: Vec<Font>,
    system: Option<fontdb::Database>,
    /// Fallback chosen for a character from the system fonts.
    system_fallback: BTreeMap<char, Option<FontId>>,
    /// Never look at system fonts, so the output is the same on every system.
    bundled_only: bool,
}

impl FontBook {
    /// A book with the built-in fonts.
    #[must_use]
    pub fn new() -> Self {
        let mut book = Self::default();
        for (family, data) in BUNDLED {
            book.push(family, Arc::new(data.to_vec()), 0);
        }
        book
    }

    /// A book with the built-in fonts only: other family names and characters the built-in
    /// fonts lack never come from the system, so the same input gives the same bytes on every
    /// system (drawings, ADR-0016).
    #[must_use]
    pub fn bundled_only() -> Self {
        Self {
            bundled_only: true,
            ..Self::new()
        }
    }

    fn push(&mut self, family: &str, data: Arc<Vec<u8>>, index: u32) -> Option<FontId> {
        let face = FontRef::from_index(&data, index).ok()?;
        if !embeddable(&face) {
            return None;
        }
        let postscript = face
            .localized_strings(StringId::POSTSCRIPT_NAME)
            .english_or_first()
            .map(|n| n.to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| family.replace(' ', ""));
        let blob: Arc<dyn AsRef<[u8]> + Send + Sync> = data.clone();
        let shaping = harfrust::Font::new(blob, index)?;
        self.fonts.push(Font {
            family: family.to_owned(),
            data,
            index,
            postscript,
            shaping,
        });
        Some(FontId(self.fonts.len() - 1))
    }

    fn find(&self, family: &str) -> Option<FontId> {
        self.fonts
            .iter()
            .position(|f| f.family.eq_ignore_ascii_case(family))
            .map(FontId)
    }

    fn system(&mut self) -> &fontdb::Database {
        self.system.get_or_insert_with(|| {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            db
        })
    }

    /// The font of `family`: built in, already loaded or from the system.
    fn resolve(&mut self, family: &str) -> Option<FontId> {
        if let Some(id) = self.find(family) {
            return Some(id);
        }
        if self.bundled_only {
            return None;
        }
        let query = fontdb::Query {
            families: &[fontdb::Family::Name(family)],
            ..fontdb::Query::default()
        };
        let db = self.system();
        let id = db.query(&query)?;
        let (data, index) = db.with_face_data(id, |data, index| (data.to_vec(), index))?;
        self.push(family, Arc::new(data), index)
    }

    /// A system font that has `c`, chosen in a stable order (family, PostScript name).
    fn system_font_for(&mut self, c: char) -> Option<FontId> {
        if self.bundled_only {
            return None;
        }
        if let Some(found) = self.system_fallback.get(&c) {
            return *found;
        }
        let db = self.system();
        let mut faces: Vec<_> = db.faces().collect();
        faces.sort_by(|a, b| {
            let fa = a.families.first().map(|f| f.0.as_str()).unwrap_or_default();
            let fb = b.families.first().map(|f| f.0.as_str()).unwrap_or_default();
            (fa, &a.post_script_name).cmp(&(fb, &b.post_script_name))
        });
        let hit = faces
            .into_iter()
            .filter(|info| !placeholder(info))
            .find_map(|info| {
                db.with_face_data(info.id, |data, index| {
                    let face = FontRef::from_index(data, index).ok()?;
                    (embeddable(&face) && face.charmap().map(c).is_some())
                        .then(|| (data.to_vec(), index))
                })
                .flatten()
                .map(|(data, index)| {
                    let family = info
                        .families
                        .first()
                        .map(|f| f.0.clone())
                        .unwrap_or_default();
                    (family, data, index)
                })
            });
        let found = hit.and_then(|(family, data, index)| match self.find(&family) {
            Some(id) => Some(id),
            None => self.push(&family, Arc::new(data), index),
        });
        self.system_fallback.insert(c, found);
        found
    }

    fn face(&self, id: FontId) -> Option<FontRef<'_>> {
        let font = self.fonts.get(id.0)?;
        FontRef::from_index(&font.data, font.index).ok()
    }

    fn has(&self, id: FontId, c: char) -> bool {
        self.face(id).is_some_and(|f| f.charmap().map(c).is_some())
    }

    /// Lays out one line of `text` in `family` at `size` points.
    pub fn layout(&mut self, family: &str, size: f64, text: &str) -> Line {
        let mut line = Line::default();
        let main = match self.resolve(family) {
            Some(id) => id,
            None => {
                line.substituted = Some(family.to_owned());
                self.find(DEFAULT_FAMILY).unwrap_or(FontId(0))
            }
        };
        if let Some(face) = self.face(main) {
            let metrics = face.metrics(Size::unscaled(), LocationRef::default());
            let scale = size / f64::from(metrics.units_per_em.max(1));
            line.ascent = f64::from(metrics.ascent) * scale;
            line.descent = f64::from(metrics.descent) * scale;
        }
        let chain: Vec<FontId> = std::iter::once(main)
            .chain(FALLBACKS.iter().filter_map(|f| self.find(f)))
            .collect();

        let text = text.replace(['\n', '\r'], " ");
        let bidi = BidiInfo::new(&text, None);
        let mut pen = 0.0;
        for paragraph in &bidi.paragraphs {
            let (levels, runs) = bidi.visual_runs(paragraph, paragraph.range.clone());
            for run in runs {
                let rtl = levels[run.start].is_rtl();
                let pieces = self.split_by_font(&text[run.clone()], run.start, &chain, &mut line);
                let ordered: Vec<_> = if rtl {
                    pieces.into_iter().rev().collect()
                } else {
                    pieces
                };
                for (font, range) in ordered {
                    pen = self.shape(font, size, &text, range, rtl, pen, &mut line);
                }
            }
        }
        line.width = pen;
        line
    }

    /// Splits `run` (starting at byte `offset` of the line) into pieces of one font each.
    fn split_by_font(
        &mut self,
        run: &str,
        offset: usize,
        chain: &[FontId],
        line: &mut Line,
    ) -> Vec<(FontId, std::ops::Range<usize>)> {
        let mut pieces: Vec<(FontId, std::ops::Range<usize>)> = Vec::new();
        for (i, c) in run.char_indices() {
            let start = offset + i;
            let end = start + c.len_utf8();
            // Stay in the current font while it has the character (keeps clusters together).
            let current = pieces.last().map(|(f, _)| *f);
            let found = if private_use(c) {
                // Private-use code points mean something different in every font, so only
                // the requested font may supply them.
                Some(chain[0]).filter(|&f| self.has(f, c))
            } else {
                match current {
                    Some(f) if self.has(f, c) || c.is_whitespace() && self.has(f, ' ') => Some(f),
                    _ => chain
                        .iter()
                        .copied()
                        .find(|&f| self.has(f, c))
                        .or_else(|| self.system_font_for(c)),
                }
            };
            let font = found.unwrap_or_else(|| {
                if !c.is_control() {
                    line.missing.insert(c);
                }
                current.unwrap_or(chain[0])
            });
            match pieces.last_mut() {
                Some((f, range)) if *f == font => range.end = end,
                _ => pieces.push((font, start..end)),
            }
        }
        pieces
    }

    /// Shapes `text[range]` with `font` and appends the glyphs at `pen`; returns the new pen.
    #[allow(clippy::too_many_arguments, reason = "private step of layout")]
    fn shape(
        &self,
        font: FontId,
        size: f64,
        text: &str,
        range: std::ops::Range<usize>,
        rtl: bool,
        mut pen: f64,
        line: &mut Line,
    ) -> f64 {
        let Some(entry) = self.fonts.get(font.0) else {
            return pen;
        };
        let shaper = ShaperFont::new(&entry.shaping);
        let piece = &text[range.clone()];
        let mut shaped = Buffer::new();
        shaped.push_str(piece);
        shaped.guess_segment_properties();
        shaped.set_direction(if rtl {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        });
        if harfrust::shape(&shaper, &mut shaped, ShapeOptions::new()).is_err() {
            return pen;
        }
        let scale = size / f64::from(entry.shaping.units_per_em().max(1));
        // Text of each cluster: from its start to the next larger cluster start.
        let starts: BTreeSet<usize> = shaped
            .glyph_infos()
            .iter()
            .map(|g| g.cluster as usize)
            .collect();
        let mut seen = BTreeSet::new();
        for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            let cluster = info.cluster as usize;
            let glyph_text = if seen.insert(cluster) {
                let end = starts
                    .range(cluster + 1..)
                    .next()
                    .copied()
                    .unwrap_or(piece.len());
                piece.get(cluster..end).unwrap_or_default().to_owned()
            } else {
                String::new()
            };
            line.glyphs.push(Glyph {
                font,
                gid: u16::try_from(info.glyph_id).unwrap_or(0),
                x: pen + f64::from(pos.x_offset) * scale,
                y: f64::from(pos.y_offset) * scale,
                text: glyph_text,
            });
            pen += f64::from(pos.x_advance) * scale;
        }
        pen
    }

    /// Family name of a font.
    #[must_use]
    pub fn family(&self, id: FontId) -> &str {
        self.fonts.get(id.0).map_or("", |f| f.family.as_str())
    }
}

/// OS/2 `fsType`: embedding rights; 0 (installable) if the font has no OS/2 table.
fn fs_type(face: &FontRef<'_>) -> u16 {
    face.os2().map_or(0, |t| t.fs_type())
}

/// `fsType` allows subsets.
fn subsetting_allowed(face: &FontRef<'_>) -> bool {
    fs_type(face) & 0x0100 == 0
}

/// The font has CFF outlines.
fn has_cff(face: &FontRef<'_>) -> bool {
    face.table_data(Tag::new(b"CFF ")).is_some()
}

/// Whether `c` is a private-use code point (Unicode planes 0, 15 and 16).
fn private_use(c: char) -> bool {
    matches!(u32::from(c), 0xE000..=0xF8FF | 0xF_0000..=0xF_FFFD | 0x10_0000..=0x10_FFFD)
}

/// Whether a system font only draws placeholders, e.g. the last-resort font of macOS that
/// maps every code point to a box showing its block. A character found only there is
/// missing.
fn placeholder(info: &fontdb::FaceInfo) -> bool {
    let squeezed = |s: &str| s.replace([' ', '-', '_'], "").to_ascii_lowercase();
    squeezed(&info.post_script_name) == "lastresort"
        || info
            .families
            .iter()
            .any(|(f, _)| squeezed(f) == "lastresort")
}

/// The font may be embedded in a document (OS/2 `fsType`). Left out are restricted and
/// bitmap-only fonts, CFF2 fonts, and CFF fonts that forbid subsetting (only CID-keyed CFF
/// can be embedded without the OpenType wrapper, which PDF/X-1a does not allow).
fn embeddable(face: &FontRef<'_>) -> bool {
    let fs = fs_type(face);
    let restricted = fs & 0x000F == 0x0002;
    let bitmap_only = fs & 0x0200 != 0;
    let glyf = face.table_data(Tag::new(b"glyf")).is_some();
    !restricted && !bitmap_only && (glyf || has_cff(face) && subsetting_allowed(face))
}

/// The fonts used in one output document, embedded when the document is finished.
#[derive(Default)]
pub struct EmbeddedFonts {
    used: BTreeMap<FontId, UsedFont>,
}

struct UsedFont {
    /// Placeholder of the `Type0` font dictionary, filled in by [`EmbeddedFonts::finish`].
    object: ObjRef,
    /// Resource name, e.g. `F0`.
    name: String,
    remapper: subsetter::GlyphRemapper,
    /// Text of each new glyph id.
    text: BTreeMap<u16, String>,
    /// The whole font is embedded (`fsType` forbids subsets); CID = original glyph id.
    whole: bool,
}

impl EmbeddedFonts {
    /// The resource name and CID of `glyph`, registering the font on first use; its
    /// dictionary is written by [`Self::finish`].
    pub fn cid(
        &mut self,
        book: &FontBook,
        out: &mut PdfOut,
        glyph: &Glyph,
    ) -> (String, u16, ObjRef) {
        if !self.used.contains_key(&glyph.font) {
            let whole = book
                .face(glyph.font)
                .is_some_and(|f| !subsetting_allowed(&f));
            let object = out.reserve();
            let name = format!("F{}", self.used.len());
            self.used.insert(
                glyph.font,
                UsedFont {
                    object,
                    name,
                    remapper: subsetter::GlyphRemapper::new(),
                    text: BTreeMap::new(),
                    whole,
                },
            );
        }
        let used = self
            .used
            .get_mut(&glyph.font)
            .unwrap_or_else(|| unreachable!("inserted above"));
        let new = used.remapper.remap(glyph.gid);
        let cid = if used.whole { glyph.gid } else { new };
        if !glyph.text.is_empty() {
            used.text.entry(cid).or_insert_with(|| glyph.text.clone());
        }
        (used.name.clone(), cid, used.object)
    }

    /// Writes every used font: subset font program, descriptor, CID font, `ToUnicode` and the
    /// `Type0` dictionary.
    ///
    /// # Errors
    /// If a font cannot be subset or the file cannot be written.
    pub fn finish(self, book: &FontBook, out: &mut PdfOut) -> Result<(), FontError> {
        for (id, used) in self.used {
            let font = book.fonts.get(id.0).ok_or(FontError::Unknown)?;
            let face = FontRef::from_index(&font.data, font.index)
                .map_err(|_| FontError::Parse(font.family.clone()))?;
            let cff = has_cff(&face);
            let metrics = face.metrics(Size::unscaled(), LocationRef::default());
            let advances = face.glyph_metrics(Size::unscaled(), LocationRef::default());
            let program = if used.whole {
                font.data.as_ref().clone()
            } else {
                subsetter::subset(&font.data, font.index, &used.remapper)
                    .map_err(|e| FontError::Subset(font.family.clone(), format!("{e:?}")))?
            };
            let k = 1000.0 / f64::from(metrics.units_per_em.max(1));
            // Glyphs by CID: new ids for subsets, the original ids for whole fonts.
            let mut glyphs: Vec<(u16, u16)> = used
                .remapper
                .remapped_gids()
                .enumerate()
                .map(|(new, old)| {
                    let new = u16::try_from(new).unwrap_or(u16::MAX);
                    (if used.whole { old } else { new }, old)
                })
                .collect();
            glyphs.sort_unstable();
            let mut widths = String::new();
            for (cid, old) in &glyphs {
                let advance = advances
                    .advance_width(GlyphId::new(u32::from(*old)))
                    .map_or(0.0, |a| f64::from(a) * k);
                let _ = write!(widths, "{cid} [{}] ", crate::compose::num(advance));
            }
            let tag = subset_tag(&font.postscript, &glyphs);
            let base = format!("/{tag}+{}", pdf_name(&font.postscript));

            let file = if cff {
                let table =
                    cff_table(&program).ok_or_else(|| FontError::Parse(font.family.clone()))?;
                out.add_stream("<< /Subtype /CIDFontType0C >>", &table)?
            } else {
                out.add_stream(&format!("<< /Length1 {} >>", program.len()), &program)?
            };
            let (x0, y0, x1, y1) = metrics.bounds.map_or(
                (
                    0.0,
                    metrics.descent,
                    f32::from(metrics.units_per_em),
                    metrics.ascent,
                ),
                |b| (b.x_min, b.y_min, b.x_max, b.y_max),
            );
            let cap = metrics.cap_height.unwrap_or(metrics.ascent);
            let descriptor = out.add_object(&format!(
                "<< /Type /FontDescriptor /FontName {base} /Flags 4 /FontBBox [{} {} {} {}] \
                 /ItalicAngle {} /Ascent {} /Descent {} /CapHeight {} /StemV 80 /{} {} >>",
                crate::compose::num(f64::from(x0) * k),
                crate::compose::num(f64::from(y0) * k),
                crate::compose::num(f64::from(x1) * k),
                crate::compose::num(f64::from(y1) * k),
                crate::compose::num(f64::from(metrics.italic_angle)),
                crate::compose::num(f64::from(metrics.ascent) * k),
                crate::compose::num(f64::from(metrics.descent) * k),
                crate::compose::num(f64::from(cap) * k),
                if cff { "FontFile3" } else { "FontFile2" },
                reference(file),
            ))?;
            let (subtype, gid_map) = if cff {
                ("CIDFontType0", "")
            } else {
                ("CIDFontType2", " /CIDToGIDMap /Identity")
            };
            let cid_font = out.add_object(&format!(
                "<< /Type /Font /Subtype /{subtype} /BaseFont {base} /CIDSystemInfo << \
                 /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {} \
                 /DW 0 /W [{widths}]{gid_map} >>",
                reference(descriptor)
            ))?;
            let cmap = out.add_stream("<< >>", to_unicode(&used.text).as_bytes())?;
            out.write_object(
                used.object,
                &format!(
                    "<< /Type /Font /Subtype /Type0 /BaseFont {base} /Encoding /Identity-H \
                     /DescendantFonts [{}] /ToUnicode {} >>",
                    reference(cid_font),
                    reference(cmap)
                ),
            )?;
        }
        Ok(())
    }
}

/// Embedding a font failed.
#[derive(Debug, thiserror::Error)]
pub enum FontError {
    /// A font id of another book.
    #[error("unknown font")]
    Unknown,
    /// The font file cannot be read.
    #[error("font {0} cannot be read")]
    Parse(String),
    /// The subsetter failed.
    #[error("font {0} cannot be subset: {1}")]
    Subset(String, String),
    /// The file cannot be written.
    #[error(transparent)]
    Write(#[from] std::io::Error),
}

/// The `CFF ` table of an OpenType font (after subsetting it is CID-keyed).
fn cff_table(font: &[u8]) -> Option<Vec<u8>> {
    let face = FontRef::new(font).ok()?;
    face.table_data(Tag::new(b"CFF "))
        .map(|d| d.as_bytes().to_vec())
}

fn reference(o: ObjRef) -> String {
    format!("{} {} R", o.id, o.generation)
}

/// Six capital letters from the font and its glyphs, the same for the same subset.
fn subset_tag(postscript: &str, glyphs: &[(u16, u16)]) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(postscript.as_bytes());
    for (cid, old) in glyphs {
        hasher.update(&cid.to_be_bytes());
        hasher.update(&old.to_be_bytes());
    }
    hasher.finalize().as_bytes()[..6]
        .iter()
        .map(|b| char::from(b'A' + b % 26))
        .collect()
}

/// A PDF name without the slash; bytes outside `!`–`~` and delimiters as `#xx`.
pub(crate) fn pdf_name(name: &str) -> String {
    let mut out = String::new();
    for b in name.bytes() {
        if b.is_ascii_graphic() && !b"()<>[]{}/%#".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "#{b:02X}");
        }
    }
    out
}

/// A `ToUnicode` CMap for two-byte CIDs.
fn to_unicode(text: &BTreeMap<u16, String>) -> String {
    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries: Vec<_> = text.iter().collect();
    for chunk in entries.chunks(100) {
        let _ = writeln!(out, "{} beginbfchar", chunk.len());
        for (cid, s) in chunk {
            let utf16: String = s.encode_utf16().map(|u| format!("{u:04X}")).collect();
            let _ = writeln!(out, "<{cid:04X}> <{utf16}>");
        }
        out.push_str("endbfchar\n");
    }
    out.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_text_is_shaped_with_kerning() {
        let mut book = FontBook::new();
        let line = book.layout("Inter", 10.0, "AV");
        assert_eq!(line.glyphs.len(), 2);
        assert!(line.substituted.is_none() && line.missing.is_empty());
        let plain = book.layout("Inter", 10.0, "A");
        let v = book.layout("Inter", 10.0, "V");
        // Kerning pulls V towards A.
        assert!(line.width < plain.width + v.width, "{line:?}");
        assert_eq!(line.glyphs[0].text, "A");
        assert!(line.ascent > 0.0 && line.descent < 0.0);
    }

    #[test]
    fn private_use_characters_come_only_from_the_requested_font() {
        let mut book = FontBook::new();
        // Inter has a glyph at U+E000, JetBrains Mono has none there.
        let own = book.layout("Inter", 10.0, "\u{E000}");
        assert!(own.missing.is_empty(), "{own:?}");
        let inter = book.find("Inter").unwrap();
        assert!(own.glyphs.iter().all(|g| g.font == inter));
        let other = book.layout("JetBrains Mono", 10.0, "a\u{E000}");
        assert_eq!(other.missing, BTreeSet::from(['\u{E000}']), "{other:?}");
        assert!(other.glyphs.iter().all(|g| g.font != inter));
    }

    #[test]
    fn hebrew_runs_right_to_left_in_its_fallback_font() {
        let mut book = FontBook::new();
        let line = book.layout("Inter", 10.0, "ab שלום");
        let hebrew = book.find("Noto Sans Hebrew").unwrap();
        let fonts: Vec<_> = line.glyphs.iter().map(|g| g.font).collect();
        assert_eq!(fonts.iter().filter(|&&f| f == hebrew).count(), 4);
        // Drawn right to left: the last letter (final mem) comes first in the run.
        let first_hebrew = line.glyphs.iter().find(|g| g.font == hebrew).unwrap();
        assert_eq!(first_hebrew.text, "ם");
        let xs: Vec<f64> = line.glyphs.iter().map(|g| g.x).collect();
        assert!(xs.windows(2).all(|w| w[0] <= w[1]), "{xs:?}");
    }

    #[test]
    fn arabic_letters_join() {
        let mut book = FontBook::new();
        let line = book.layout("Inter", 10.0, "سلام");
        let arabic = book.find("Noto Sans Arabic").unwrap();
        assert!(line.glyphs.iter().all(|g| g.font == arabic));
        // Joined forms are other glyphs than the isolated letters.
        let face = book.face(arabic).unwrap();
        let isolated = face.charmap().map('س').unwrap().to_u32();
        assert!(
            line.glyphs.iter().all(|g| u32::from(g.gid) != isolated),
            "{line:?}"
        );
    }

    #[test]
    fn unknown_families_fall_back() {
        let mut book = FontBook::new();
        let line = book.layout("No Such Family 123", 10.0, "x");
        assert_eq!(line.substituted.as_deref(), Some("No Such Family 123"));
        assert_eq!(book.family(line.glyphs[0].font), "Inter");
    }

    #[test]
    fn names_and_tags() {
        assert_eq!(pdf_name("Inter Regular"), "Inter#20Regular");
        let tag = subset_tag("Inter-Regular", &[(0, 0), (1, 36)]);
        assert_eq!(tag.len(), 6);
        assert!(tag.chars().all(|c| c.is_ascii_uppercase()));
        assert_eq!(tag, subset_tag("Inter-Regular", &[(0, 0), (1, 36)]));
        let cmap = to_unicode(&BTreeMap::from([(1, "fi".to_owned())]));
        assert!(cmap.contains("<0001> <00660069>"));
    }
}
