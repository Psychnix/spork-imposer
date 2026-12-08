// SPDX-License-Identifier: GPL-3.0-or-later

//! M4 acceptance (plan 10, M4): the QR oracle on jobs the engine imposes. The pages of the
//! generated book fixture (A5, 3 mm bleed, 1024 pages) go through the engine, the sheets are
//! composed and rendered, and every placement is decoded: saddle stitching with 8, 16, 32 and
//! 64 pages, perfect binding with mixed signatures, work and turn, work and tumble, cut and
//! stack of 1000 pages, head binding with the back flipped or turned, and (9.2 #11) sections of
//! two sheets, two-up signatures and cut and stack in lanes.
//!
//! The QR oracle shows that the output shows what the placements say. Whether the placements
//! are right is checked here on their own, from the finished product backwards:
//!
//! - Signatures are folded on paper: the leaves of a sheet (front face, back face behind it)
//!   go through the folds of the scheme, half by half, and the folded stack is read from the
//!   top. Page by page this must give the pages in order, all heads one way, none mirrored, the
//!   spine on the binding side of page 1.
//! - Cut stacks are read pile by pile; each leaf's back is the next page, upright when the leaf
//!   is turned.
//! - Head-bound leaves are flipped over the head or turned like the reader does.
//!
//! Needs PDFium (`cargo xtask fetch-pdfium`) and the generated fixtures (`cargo xtask
//! gen-fixtures`); skipped without them unless `SPORK_REQUIRE_PDFIUM` or
//! `SPORK_REQUIRE_FIXTURES` is set.

mod oracle;

use std::collections::BTreeMap;
use std::sync::Arc;

use oracle::{DPI, Fixture, MM, Source, analyzed, assert_clean, fixture, source_id};
use spork_engine::{Input, MonoMeasure};
use spork_geom::{Length, Point, Rect, Size, Transform};
use spork_model::analysis::SourceAnalysis;
use spork_model::common::{Axis, Count, Grain, Grid, Orientation};
use spork_model::job::{
    Binding, HeadBindBack, LogicalPage, PageAdjust, PageKind, PartKind, ProductKind, SourceKind,
    SourceStatus,
};
use spork_model::layout::{
    BlankSlots, BlockContent, Collect, DuplexMode, FillLastSheet, NUpOrder, SheetSizeSpec,
    SignaturePlan, StackOrder, StripCellParams, WorkStyle,
};
use spork_model::marks::{Fold, FoldAxis, FoldDirection, FoldPart, FoldPosition, FoldScheme};
use spork_model::{
    AssetId, Generator, ImposedJob, ImposedSheet, Job, JobId, Layout, LayoutId, LibrarySnapshots,
    PageId, PartId, Placement, Product, ProductId, ProductPart, RenderContext, Severity, SourceDoc,
};

/// The trim size of the book fixture in mm.
const A5: (f64, f64) = (148.0, 210.0);

fn id(n: u128) -> uuid::Uuid {
    uuid::Uuid::from_u128(n)
}

// ---------------------------------------------------------------------------------------------
// Fold schemes

fn half(axis: FoldAxis, which: FoldPart) -> Fold {
    Fold {
        axis,
        at: FoldPosition::Fraction { value: 0.5 },
        direction: FoldDirection::Under,
        which,
    }
}

fn scheme(id: &str, cols: u32, rows: u32, folds: Vec<Fold>) -> FoldScheme {
    FoldScheme {
        id: AssetId::new(id).expect("id"),
        name: id.into(),
        pages: 2 * cols * rows,
        grid: Grid { cols, rows },
        folds,
        panels: vec![],
        spine_fold_index: None,
        jdf_name: None,
    }
}

/// Folio: one fold.
fn f4() -> FoldScheme {
    scheme("fold.f4", 2, 1, vec![half(FoldAxis::V, FoldPart::First)])
}

/// Quarto: a fold across the heads, then the spine.
fn f8() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    scheme("fold.f8", 2, 2, vec![half(H, Second), half(V, First)])
}

/// Octavo: three folds at right angles.
fn f16() -> FoldScheme {
    use FoldAxis::{H, V};
    use FoldPart::{First, Second};
    scheme(
        "fold.f16",
        4,
        2,
        vec![half(V, First), half(H, Second), half(V, First)],
    )
}

/// The scheme of a sheet with `n` pages on its front.
fn scheme_for(n: usize) -> FoldScheme {
    match n {
        2 => f4(),
        4 => f8(),
        8 => f16(),
        _ => panic!("no scheme with {n} pages a side"),
    }
}

// ---------------------------------------------------------------------------------------------
// Jobs

/// A job over the first `pages` pages of the book fixture with one layout.
struct Book<'a> {
    fixture: &'a Fixture,
    analysis: SourceAnalysis,
    job: Job,
    library: LibrarySnapshots,
}

impl<'a> Book<'a> {
    fn new(fixture: &'a Fixture, analysis: SourceAnalysis, pages: usize) -> Self {
        let source = source_id(1);
        let mut job = Job::new(JobId(id(0)));
        job.sources.push_back(SourceDoc {
            id: source,
            kind: SourceKind::Pdf,
            path_abs: fixture.path.display().to_string(),
            path_rel: None,
            sha256: analysis.sha256.clone(),
            size: analysis.size,
            mtime: None,
            page_count: u32::try_from(fixture.pages.len()).expect("pages"),
            fallback_dpi: None,
            password: None,
            color_info_cache_key: None,
            status: SourceStatus::Ok,
        });
        let part_id = PartId(id(3));
        let mut part = ProductPart::new(part_id, "Inhalt", PartKind::Body);
        for i in 0..pages {
            let page = PageId(id(1_000 + i as u128));
            job.pages.push_back(LogicalPage {
                id: page,
                kind: PageKind::Content {
                    source,
                    page_index: u32::try_from(i).expect("page"),
                },
                label: None,
                adjust: PageAdjust::default(),
            });
            part.pages.push_back(page);
        }
        let mut product = Product::new(ProductId(id(2)), "Buch", ProductKind::Bound);
        product.parts.push_back(part);
        job.products.push_back(product);
        let mut library = LibrarySnapshots::default();
        for s in [f4(), f8(), f16()] {
            library.fold_schemes.insert(s.id.clone(), s);
        }
        Self {
            fixture,
            analysis,
            job,
            library,
        }
    }

    fn binding(mut self, binding: Binding) -> Self {
        self.job.products[0].binding = binding;
        self
    }

    /// Adds a layout on a fixed sheet of `sheet` mm, its grain along the spine.
    fn layout(mut self, generator: Generator, sheet: (f64, f64), style: WorkStyle) -> Self {
        let mut layout = Layout::new(LayoutId(id(100)), "Layout", generator);
        layout.parts.push(PartId(id(3)));
        layout.sheet.sheet_size = SheetSizeSpec::Fixed {
            size: Size::new(Length::mm(sheet.0), Length::mm(sheet.1)),
        };
        let landscape = sheet.0 > sheet.1;
        layout.sheet.orientation = if landscape {
            Orientation::Landscape
        } else {
            Orientation::Portrait
        };
        layout.sheet.grain = if landscape { Grain::Short } else { Grain::Long };
        layout.sheet.work_style = style;
        self.job.layouts.push_back(layout);
        self
    }

    /// Imposes the job; it must have no errors.
    fn impose(&self) -> ImposedJob {
        let mut sources = BTreeMap::new();
        sources.insert(source_id(1), self.analysis.meta.clone());
        let out = spork_engine::plan(&Input {
            job: &self.job,
            sources: &sources,
            library: &self.library,
            context: &RenderContext::default(),
            measure: Arc::new(MonoMeasure),
            mark_files: &BTreeMap::new(),
            records: None,
        })
        .impose();
        let errors: Vec<String> = out
            .issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .map(|i| format!("{:?} {:?} {:?}", i.code, i.location, i.args))
            .collect();
        assert!(errors.is_empty(), "engine errors:\n{}", errors.join("\n"));
        out
    }

    /// Runs the QR oracle on the imposed sheets, rendered at up to `max_dpi`.
    fn oracle(self, name: &str, out: &ImposedJob, max_dpi: f64) {
        let sources = [Source {
            fixture: self.fixture,
            analysis: self.analysis,
        }];
        assert_clean(oracle::run(
            name,
            &sources,
            out.sheets.clone(),
            max_dpi,
            None,
        ));
    }
}

/// The book fixture and its analysis, or `None` (skipped) without the fixtures.
fn book() -> Option<(Fixture, SourceAnalysis)> {
    let book = fixture("book-1024")?;
    let analysis = analyzed(&book);
    Some((book, analysis))
}

/// A signature layout: head, foot and face are trimmed off, so only the spine is closed.
fn signatures(scheme: &FoldScheme, collect: Collect, plan: SignaturePlan) -> Generator {
    Generator::Signature {
        scheme: scheme.id.clone(),
        n_up: Grid::default(),
        block_content: BlockContent::Successive,
        collect,
        sheets_per_section: Count::Auto,
        signature_plan: plan,
        blanks: Default::default(),
        cell: StripCellParams {
            trim_head: Length::mm(3.0),
            trim_foot: Length::mm(4.0),
            trim_face: Length::mm(5.0),
            ..StripCellParams::default()
        },
    }
}

/// An A5 slot; the slots touch, so the bleed is cut off between them.
fn a5_slot() -> Size<Length> {
    Size::new(Length::mm(A5.0), Length::mm(A5.1))
}

// ---------------------------------------------------------------------------------------------
// The finished product, independently

/// One face of a leaf: the page on it (from 1) and where its head and its right-hand side
/// point, seen from the front of the sheet.
#[derive(Clone, Copy, Debug)]
struct Face {
    page: Option<u32>,
    head: Point,
    right: Point,
}

impl Face {
    /// The face a placement prints, `to_front` taking its side to the front's coordinates.
    fn of(p: &Placement, to_front: Transform) -> Self {
        let ctm = p.ctm.then(to_front);
        Self {
            page: p.source.map(|s| s.page_index + 1),
            head: direction(ctm, Point::new(0.0, 1.0)),
            right: direction(ctm, Point::new(1.0, 0.0)),
        }
    }

    /// The face as it shows after the leaf is turned over about an axis along `axis`.
    fn turned(self, axis: FoldAxis) -> Self {
        let flip = |v: Point| match axis {
            FoldAxis::V => Point::new(-v.x, v.y),
            FoldAxis::H => Point::new(v.x, -v.y),
        };
        Self {
            page: self.page,
            head: flip(self.head),
            right: flip(self.right),
        }
    }

    /// Head and right-hand side point the same ways as in `other`.
    fn upright_as(self, other: Self) -> bool {
        same(self.head, other.head) && same(self.right, other.right)
    }
}

fn direction(t: Transform, v: Point) -> Point {
    let (a, b) = (t.apply(Point::new(0.0, 0.0)), t.apply(v));
    let (x, y) = (b.x - a.x, b.y - a.y);
    let length = x.hypot(y);
    Point::new(x / length, y / length)
}

fn same(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6
}

fn neg(v: Point) -> Point {
    Point::new(-v.x, -v.y)
}

fn doubled(style: WorkStyle) -> bool {
    matches!(style, WorkStyle::WorkAndTurn | WorkStyle::WorkAndTumble)
}

/// How the sheet is turned between front and back: back coordinates to front coordinates.
fn to_front(style: WorkStyle, paper: Rect) -> Transform {
    match style {
        WorkStyle::Perfecting | WorkStyle::WorkAndTumble => {
            Transform::mirror_y(paper.y0 + paper.y1)
        }
        _ => Transform::mirror_x(paper.x0 + paper.x1),
    }
}

/// A leaf: its trim on the front and the faces on both sides of it.
#[derive(Clone, Copy, Debug)]
struct Leaf {
    rect: Rect,
    up: Face,
    down: Face,
}

/// The leaves of a sheet, front placements in slot order. The back of a leaf is what the
/// back side (or, on doubled forms, the same plate after the turn) prints behind it.
fn leaves(sheet: &ImposedSheet) -> Vec<Leaf> {
    let t = to_front(sheet.work_style, sheet.paper_rect);
    let behind: &[Placement] = match &sheet.back {
        Some(back) => &back.placements,
        None if doubled(sheet.work_style) => &sheet.front.placements,
        None => panic!("sheet {} is printed on one side", sheet.id.index),
    };
    sheet
        .front
        .placements
        .iter()
        .map(|p| {
            let back = behind
                .iter()
                .find(|b| t.apply_rect(b.trim_rect).approx_eq(p.trim_rect))
                .unwrap_or_else(|| panic!("nothing behind {:?}", p.trim_rect));
            Leaf {
                rect: p.trim_rect,
                up: Face::of(p, Transform::default()),
                down: Face::of(back, t),
            }
        })
        .collect()
}

/// The leaves of the signature on a sheet: on doubled forms the first of the two copies.
fn signature(sheet: &ImposedSheet) -> Vec<Leaf> {
    let mut all = leaves(sheet);
    if doubled(sheet.work_style) {
        all.truncate(all.len() / 2);
    }
    all
}

/// Where the spine of a folded signature is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Spine {
    /// At the left edge of the first page (left-to-right books).
    Left,
    /// At the head (head binding).
    Head,
}

/// Folds a stack of sheets (their leaves, the top sheet first, all front up) with `folds`,
/// half by half, and reads the folded stack from the top: for every layer its upper face,
/// then its lower face. Checks that the layers lie on each other, that every face reads
/// upright when it comes to lie on top, and that the last fold is the spine of the first page,
/// `gap` points (milled off) beyond its trim.
fn fold_and_read(stack: &[Vec<Leaf>], folds: &[Fold], spine: Spine, gap: f64) -> Vec<Option<u32>> {
    struct Piece {
        rect: Rect,
        up: Face,
        down: Face,
        z: i64,
    }
    let mut layers = i64::try_from(stack.len()).expect("sheets");
    let mut pieces: Vec<Piece> = stack
        .iter()
        .zip((0..layers).rev())
        .flat_map(|(leaves, z)| {
            leaves.iter().map(move |l| Piece {
                rect: l.rect,
                up: l.up,
                down: l.down,
                z,
            })
        })
        .collect();
    let mut last = (FoldAxis::V, 0.0);
    for fold in folds {
        let bounds = pieces
            .iter()
            .map(|p| p.rect)
            .reduce(Rect::union)
            .expect("pieces");
        let (lo, hi) = match fold.axis {
            FoldAxis::V => (bounds.x0, bounds.x1),
            FoldAxis::H => (bounds.y0, bounds.y1),
        };
        let FoldPosition::Fraction { value } = fold.at else {
            panic!("only folds at a fraction");
        };
        let at = lo + value * (hi - lo);
        let flip = match fold.axis {
            FoldAxis::V => Transform::mirror_x(2.0 * at),
            FoldAxis::H => Transform::mirror_y(2.0 * at),
        };
        for p in &mut pieces {
            let c = p.rect.center();
            let along = match fold.axis {
                FoldAxis::V => c.x,
                FoldAxis::H => c.y,
            };
            let moves = match fold.which {
                FoldPart::First => along < at,
                FoldPart::Second => along > at,
            };
            if !moves {
                continue;
            }
            p.rect = flip.apply_rect(p.rect);
            let (up, down) = (p.down.turned(fold.axis), p.up.turned(fold.axis));
            p.up = up;
            p.down = down;
            p.z = match fold.direction {
                FoldDirection::Under => -1 - p.z,
                FoldDirection::Over => 2 * layers - 1 - p.z,
            };
        }
        if fold.direction == FoldDirection::Under {
            for p in &mut pieces {
                p.z += layers;
            }
        }
        layers *= 2;
        last = (fold.axis, at);
    }
    pieces.sort_by_key(|p| std::cmp::Reverse(p.z));
    let top = &pieces[0];
    for p in &pieces {
        assert!(
            p.rect.approx_eq(top.rect),
            "folded, {:?} does not lie on {:?}",
            p.rect,
            top.rect
        );
    }
    // The upper faces as they lie, the lower ones once their leaf is turned over at the spine.
    let (head, right) = (top.up.head, top.up.right);
    assert!(
        same(right, Point::new(head.y, -head.x)),
        "page {:?} is mirrored",
        top.up.page
    );
    let turn_axis = match (spine, head.x.abs() > 0.5) {
        (Spine::Left, false) | (Spine::Head, true) => FoldAxis::V,
        _ => FoldAxis::H,
    };
    for p in &pieces {
        assert!(
            p.up.upright_as(top.up),
            "page {:?} is not upright with page {:?}",
            p.up.page,
            top.up.page
        );
        assert!(
            p.down.turned(turn_axis).upright_as(top.up),
            "page {:?} is not upright with page {:?} when turned",
            p.down.page,
            top.up.page
        );
    }
    // The spine: the last fold, at the left edge (or the head) of the top page.
    let r = top.rect;
    let c = r.center();
    let towards = match spine {
        Spine::Left => neg(right),
        Spine::Head => head,
    };
    let edge = Point::new(
        c.x + towards.x * r.width() / 2.0,
        c.y + towards.y * r.height() / 2.0,
    );
    let beyond = match last.0 {
        FoldAxis::V => (last.1 - edge.x) * towards.x.signum(),
        FoldAxis::H => (last.1 - edge.y) * towards.y.signum(),
    };
    assert!(
        (beyond - gap).abs() < 0.01,
        "the spine of page {:?} is {beyond} pt from the last fold, not {gap}",
        top.up.page
    );
    pieces
        .iter()
        .flat_map(|p| [p.up.page, p.down.page])
        .collect()
}

/// Reads the signatures of the sheets one after the other (gathered), their spines `gap`
/// points beyond the trim.
fn gathered(out: &ImposedJob, spine: Spine, gap: f64) -> Vec<Option<u32>> {
    out.sheets
        .iter()
        .flat_map(|sheet| {
            let leaves = signature(sheet);
            let folds = scheme_for(leaves.len()).folds;
            fold_and_read(&[leaves], &folds, spine, gap)
        })
        .collect()
}

/// Reads the signatures of the sheets nested in each other, the first outermost (inserted).
fn nested(out: &ImposedJob) -> Vec<Option<u32>> {
    let mut front = Vec::new();
    let mut back = Vec::new();
    for sheet in &out.sheets {
        let leaves = signature(sheet);
        let folds = scheme_for(leaves.len()).folds;
        let read = fold_and_read(&[leaves], &folds, Spine::Left, 0.0);
        let (a, b) = read.split_at(read.len() / 2);
        front.extend_from_slice(a);
        back.push(b.to_vec());
    }
    front.extend(back.into_iter().rev().flatten());
    front
}

fn pages(n: u32) -> Vec<Option<u32>> {
    (1..=n).map(Some).collect()
}

// ---------------------------------------------------------------------------------------------
// Cases

fn saddle_stitch(name: &str, n: usize, scheme: &FoldScheme, sheet: (f64, f64)) {
    let Some((fixture, analysis)) = book() else {
        return;
    };
    let book = Book::new(&fixture, analysis, n)
        .binding(Binding::SaddleStitch {
            lip: Length::mm(0.0),
        })
        .layout(
            signatures(scheme, Collect::Inserting, SignaturePlan::default()),
            sheet,
            WorkStyle::WorkAndBack,
        );
    let out = book.impose();
    assert_eq!(nested(&out), pages(u32::try_from(n).expect("pages")));
    book.oracle(name, &out, DPI);
}

/// Saddle stitching, 8 pages: one quarto sheet.
#[test]
fn saddle_stitch_8() {
    saddle_stitch("saddle-8", 8, &f8(), (330.0, 460.0));
}

/// Saddle stitching, 16 pages: two quarto sheets, one inside the other.
#[test]
fn saddle_stitch_16() {
    saddle_stitch("saddle-16", 16, &f8(), (330.0, 460.0));
}

/// Saddle stitching, 32 pages: two octavo sheets, one inside the other.
#[test]
fn saddle_stitch_32() {
    saddle_stitch("saddle-32", 32, &f16(), (640.0, 460.0));
}

/// Saddle stitching, 64 pages: four octavo sheets, one inside the other.
#[test]
fn saddle_stitch_64() {
    saddle_stitch("saddle-64", 64, &f16(), (640.0, 460.0));
}

/// Perfect binding of 28 pages in an octavo, a quarto and a folio signature, gathered.
#[test]
fn perfect_binding_with_mixed_signatures() {
    let Some((fixture, analysis)) = book() else {
        return;
    };
    let plan = SignaturePlan::Manual {
        schemes: vec![f16().id, f8().id],
    };
    let book = Book::new(&fixture, analysis, 28)
        .binding(Binding::PerfectBound {
            milling: Length::mm(3.0),
        })
        .layout(
            signatures(&f4(), Collect::Gathering, plan),
            (660.0, 480.0),
            WorkStyle::WorkAndBack,
        );
    let out = book.impose();
    let per_sheet: Vec<usize> = out
        .sheets
        .iter()
        .map(|s| s.front.placements.len())
        .collect();
    assert_eq!(per_sheet, [8, 4, 2]);
    assert_eq!(gathered(&out, Spine::Left, 3.0 * MM), pages(28));
    book.oracle("perfect-mixed", &out, DPI);
}

fn doubled_signatures(name: &str, style: WorkStyle, sheet: (f64, f64)) {
    let Some((fixture, analysis)) = book() else {
        return;
    };
    let book = Book::new(&fixture, analysis, 16)
        .binding(Binding::PerfectBound {
            milling: Length::mm(0.0),
        })
        .layout(
            signatures(&f8(), Collect::Gathering, SignaturePlan::default()),
            sheet,
            style,
        );
    let out = book.impose();
    for s in &out.sheets {
        assert!(
            s.back.is_none(),
            "{style:?} prints both sides with one plate"
        );
        assert_eq!(s.yield_per_sheet, 2, "{style:?} gives two copies");
    }
    assert_eq!(gathered(&out, Spine::Left, 0.0), pages(16));
    // The second copy is the same signature, turned over.
    for s in &out.sheets {
        let all = leaves(s);
        let (first, second) = all.split_at(all.len() / 2);
        let mut a: Vec<_> = first
            .iter()
            .flat_map(|l| [l.up.page, l.down.page])
            .collect();
        let mut b: Vec<_> = second
            .iter()
            .flat_map(|l| [l.up.page, l.down.page])
            .collect();
        a.sort_unstable();
        b.sort_unstable();
        assert_eq!(a, b, "both copies carry the same pages");
    }
    book.oracle(name, &out, DPI);
}

/// Work and turn: quarto signatures, front and back side by side on one plate.
#[test]
fn work_and_turn() {
    doubled_signatures("work-and-turn", WorkStyle::WorkAndTurn, (640.0, 460.0));
}

/// Work and tumble: quarto signatures, front and back one above the other on one plate.
#[test]
fn work_and_tumble() {
    doubled_signatures("work-and-tumble", WorkStyle::WorkAndTumble, (330.0, 900.0));
}

/// Cut and stack, 1000 pages printed on both sides, four piles: every pile runs on from the
/// last, and the back of every leaf is the next page.
#[test]
fn cut_and_stack_1000() {
    let Some((fixture, analysis)) = book() else {
        return;
    };
    let generator = Generator::CutStack {
        rows: 2,
        cols: 2,
        slot_size: a5_slot(),
        stack_order: StackOrder::RowMajor,
        max_stack: None,
        blank_slots: BlankSlots::AtEnd,
        duplex: true,
        copies: 1,
        items_per_slot: 1,
        sequential_lanes: 0,
        lane_axis: Axis::Rows,
    };
    let book = Book::new(&fixture, analysis, 1000).layout(
        generator,
        (330.0, 460.0),
        WorkStyle::WorkAndBack,
    );
    let out = book.impose();
    assert_eq!(out.sheets.len(), 125);
    let all: Vec<Vec<Leaf>> = out.sheets.iter().map(leaves).collect();
    let mut piles = Vec::new();
    for slot in 0..4 {
        for sheet in &all {
            let leaf = sheet[slot];
            assert_eq!(
                leaf.down.page,
                leaf.up.page.map(|p| p + 1),
                "the back of page {:?}",
                leaf.up.page
            );
            assert!(
                leaf.down.turned(FoldAxis::V).upright_as(leaf.up),
                "page {:?} is not upright when its leaf is turned",
                leaf.down.page
            );
            piles.push(leaf.up.page);
        }
    }
    let odd: Vec<Option<u32>> = (1..=1000).step_by(2).map(Some).collect();
    assert_eq!(piles, odd);
    // 250 sides: a lower resolution keeps the run short; the codes still have 3.5 pixels per
    // module.
    book.oracle("cut-stack-1000", &out, 150.0);
}

fn head_bound(name: &str, back: HeadBindBack) {
    let Some((fixture, analysis)) = book() else {
        return;
    };
    let n: u32 = 16;
    let generator = Generator::NUpSequential {
        rows: 2,
        cols: 2,
        slot_size: a5_slot(),
        order: NUpOrder::ZRow,
        copies_per_page: 1,
        fill_last_sheet: FillLastSheet::Blank,
        duplex_mode: DuplexMode::DuplexPairs,
    };
    let book = Book::new(&fixture, analysis, n as usize)
        .binding(Binding::HeadBind {
            back,
            hole_margin: None,
        })
        .layout(generator, (330.0, 460.0), WorkStyle::WorkAndBack);
    let out = book.impose();
    let mut fronts = Vec::new();
    for leaf in out.sheets.iter().flat_map(leaves) {
        let front = leaf.up.page.expect("front");
        // Flipped over the head, the back follows; turned like a book, the stack runs back.
        let (expected, turn) = match back {
            HeadBindBack::Rotated180 => (front + 1, FoldAxis::H),
            HeadBindBack::Reversed => (n + 1 - front, FoldAxis::V),
        };
        assert_eq!(leaf.down.page, Some(expected), "the back of page {front}");
        assert!(
            leaf.down.turned(turn).upright_as(leaf.up),
            "page {expected} is not upright behind page {front}"
        );
        fronts.push(front);
    }
    fronts.sort_unstable();
    let expected: Vec<u32> = match back {
        HeadBindBack::Rotated180 => (1..=n).step_by(2).collect(),
        HeadBindBack::Reversed => (1..=n / 2).collect(),
    };
    assert_eq!(fronts, expected);
    book.oracle(name, &out, DPI);
}

/// Head binding, the back flipped over the head: every back is the next page, rotated.
#[test]
fn head_bind_flipped() {
    head_bound("head-bind-flipped", HeadBindBack::Rotated180);
}

/// Head binding, the stack turned over: the backs run from the last page back.
#[test]
fn head_bind_turned() {
    head_bound("head-bind-turned", HeadBindBack::Reversed);
}

/// Head binding of folded signatures: folios with the spine at the head of every page.
#[test]
fn head_bound_signatures() {
    let Some((fixture, analysis)) = book() else {
        return;
    };
    let book = Book::new(&fixture, analysis, 8)
        .binding(Binding::HeadBind {
            back: HeadBindBack::Rotated180,
            hole_margin: None,
        })
        .layout(
            signatures(&f4(), Collect::Gathering, SignaturePlan::default()),
            (500.0, 350.0),
            WorkStyle::WorkAndBack,
        );
    let out = book.impose();
    assert_eq!(gathered(&out, Spine::Head, 0.0), pages(8));
    book.oracle("head-bound-signatures", &out, DPI);
}

/// Sections of two sheets (9.2 #11): the two quarto sheets lie on each other, the first on
/// top, and are folded together; the sections are gathered.
#[test]
fn sections_of_two_sheets() {
    let Some((fixture, analysis)) = book() else {
        return;
    };
    let mut generator = signatures(&f8(), Collect::Gathering, SignaturePlan::default());
    if let Generator::Signature {
        sheets_per_section, ..
    } = &mut generator
    {
        *sheets_per_section = Count::Fixed(2);
    }
    let book = Book::new(&fixture, analysis, 32)
        .binding(Binding::SectionSewn)
        .layout(generator, (330.0, 460.0), WorkStyle::WorkAndBack);
    let out = book.impose();
    assert_eq!(out.sheets.len(), 4);
    let read: Vec<Option<u32>> = out
        .sheets
        .chunks(2)
        .flat_map(|section| {
            let stack: Vec<Vec<Leaf>> = section.iter().map(leaves).collect();
            fold_and_read(&stack, &f8().folds, Spine::Left, 0.0)
        })
        .collect();
    assert_eq!(read, pages(32));
    book.oracle("sections", &out, DPI);
}

/// Two-up (9.2 #11): every sheet carries the same quarto signature twice, side by side.
#[test]
fn two_up_signatures() {
    let Some((fixture, analysis)) = book() else {
        return;
    };
    let mut generator = signatures(&f8(), Collect::Gathering, SignaturePlan::default());
    if let Generator::Signature {
        n_up,
        block_content,
        ..
    } = &mut generator
    {
        *n_up = Grid { cols: 2, rows: 1 };
        *block_content = BlockContent::Repeat;
    }
    let book = Book::new(&fixture, analysis, 16)
        .binding(Binding::PerfectBound {
            milling: Length::mm(0.0),
        })
        .layout(generator, (660.0, 480.0), WorkStyle::WorkAndBack);
    let out = book.impose();
    let mut copies: [Vec<Option<u32>>; 2] = [Vec::new(), Vec::new()];
    for sheet in &out.sheets {
        let all = leaves(sheet);
        let middle = all
            .iter()
            .map(|l| l.rect)
            .reduce(Rect::union)
            .expect("leaves")
            .center()
            .x;
        let (left, right): (Vec<Leaf>, Vec<Leaf>) =
            all.iter().partition(|l| l.rect.center().x < middle);
        for (copy, block) in copies.iter_mut().zip([left, right]) {
            copy.extend(fold_and_read(&[block], &f8().folds, Spine::Left, 0.0));
        }
    }
    assert_eq!(copies[0], pages(16));
    assert_eq!(copies[1], pages(16));
    book.oracle("two-up", &out, DPI);
}

/// Cut and stack in lanes (9.2 #11): each row is a lane whose pages run on from left to right,
/// sheet after sheet; the lanes are stacked from the top.
#[test]
fn cut_and_stack_in_lanes() {
    let Some((fixture, analysis)) = book() else {
        return;
    };
    let generator = Generator::CutStack {
        rows: 2,
        cols: 2,
        slot_size: a5_slot(),
        stack_order: StackOrder::RowMajor,
        max_stack: None,
        blank_slots: BlankSlots::AtEnd,
        duplex: false,
        copies: 1,
        items_per_slot: 1,
        sequential_lanes: 2,
        lane_axis: Axis::Rows,
    };
    let book =
        Book::new(&fixture, analysis, 24).layout(generator, (330.0, 460.0), WorkStyle::Simplex);
    let out = book.impose();
    assert_eq!(out.sheets.len(), 6);
    // Rows from the top, each from the left.
    let rows = |sheet: &ImposedSheet| -> Vec<Vec<Option<u32>>> {
        let mut placed: Vec<&Placement> = sheet.front.placements.iter().collect();
        placed.sort_by(|a, b| {
            let (a, b) = (a.trim_rect, b.trim_rect);
            b.y0.total_cmp(&a.y0).then(a.x0.total_cmp(&b.x0))
        });
        placed
            .chunks(2)
            .map(|row| {
                row.iter()
                    .map(|p| p.source.map(|s| s.page_index + 1))
                    .collect()
            })
            .collect()
    };
    let read: Vec<Option<u32>> = (0..2)
        .flat_map(|lane| out.sheets.iter().flat_map(move |s| rows(s)[lane].clone()))
        .collect();
    assert_eq!(read, pages(24));
    book.oracle("lanes", &out, DPI);
}
