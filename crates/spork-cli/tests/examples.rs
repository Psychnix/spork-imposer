// SPDX-License-Identifier: GPL-3.0-or-later

//! Example output for acceptance point 2 (plan 10.7): one imposed PDF for each feature of
//! M5, made from the generated fixtures and written through the PDF worker as the app does.
//!
//! Run with `cargo test -p spork-cli --test examples -- --ignored --nocapture` after `cargo
//! xtask gen-fixtures`. The files and a `LIESMICH.md` that says what to look at in each land
//! in `target/tmp/beispiele-m5/`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use spork_data::DataSet;
use spork_engine::output::{PressOutput, SheetOutline, plan_output, press_output};
use spork_engine::registration::test_sheet;
use spork_engine::suggest::{apply, suggest};
use spork_engine::{ImposePlan, Input, MonoMeasure, Records};
use spork_geom::{Edge, Length, Size};
use spork_ipc::Worker;
use spork_ipc::pdf::PROTOCOL;
use spork_library::Library;
use spork_model::analysis::{SourceAnalysis, SourceMeta};
use spork_model::common::{Axis, Count, Grain, Grid, MarkId, Orientation};
use spork_model::compose::{ComposeFile, ComposeRequest, ComposeSource, FileContent};
use spork_model::job::{
    Binding, LogicalPage, PageAdjust, PageKind, PartKind, ProductKind, ScaleMode, SourceKind,
    SourceStatus, SpineWidth,
};
use spork_model::layout::{
    BlankSlots, BlockContent, Collect, GangItem, GangStrategy, PlanWeights, SheetSizeSpec,
    SignaturePlan, SmallSignatures, StackOrder, StripCellParams, TileSize, WorkStyle,
};
use spork_model::marks::{MarkDef, MarkDefRef, MarkInstance};
use spork_model::output::OutputSettings;
use spork_model::suggest::SuggestRequest;
use spork_model::{
    AssetId, AssetKind, AssetRef, DataFormat, DataSource, GangItemId, Generator, ImposedJob, Job,
    JobId, Layout, LayoutId, LibrarySnapshots, PageId, PartId, Product, ProductId, ProductPart,
    RenderContext, Severity, SourceDoc, SourceId,
};
use spork_session::{compose_in_worker, compose_stream_in_worker};

const MM: f64 = 72.0 / 25.4;

fn id(n: u128) -> uuid::Uuid {
    uuid::Uuid::from_u128(n)
}

fn aid(s: &str) -> AssetId {
    AssetId::new(s).expect("id")
}

fn mm(v: f64) -> Length {
    Length::mm(v)
}

/// The context of the run: the date for the information marks. User and host stay empty.
fn context() -> RenderContext {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock");
    RenderContext {
        now: i64::try_from(now.as_secs()).expect("seconds"),
        ..RenderContext::default()
    }
}

fn pdf_worker() -> Worker {
    let mut command = Command::new(env!("CARGO_BIN_EXE_spork"));
    command.args(["__worker", "pdf"]);
    Worker::spawn(command, PROTOCOL).expect("spawn pdf worker")
}

/// A generated fixture; panics with a hint when the fixtures are missing.
fn fixture(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/generated")
        .join(format!("{name}.pdf"));
    assert!(
        path.exists(),
        "{} is missing: run `cargo xtask gen-fixtures`",
        path.display()
    );
    path
}

// ---------------------------------------------------------------------------------------------
// Jobs

/// A job under construction, with the sources it reads and the library it embeds.
struct Example {
    job: Job,
    library: LibrarySnapshots,
    builtin: Library,
    context: RenderContext,
    sources: Vec<(SourceId, PathBuf, SourceAnalysis)>,
    next: u128,
}

impl Example {
    fn new(name: &str) -> Self {
        let mut job = Job::new(JobId(id(0)));
        job.meta.name = name.into();
        Self {
            job,
            library: LibrarySnapshots::default(),
            builtin: Library::builtin(),
            context: context(),
            sources: Vec::new(),
            next: 1_000,
        }
    }

    fn fresh(&mut self) -> uuid::Uuid {
        self.next += 1;
        id(self.next)
    }

    /// Embeds the built-in asset `name` and returns its id.
    fn asset(&mut self, kind: AssetKind, name: &str) -> AssetId {
        let asset = self
            .builtin
            .get(&AssetRef::new(kind, aid(name)))
            .unwrap_or_else(|| panic!("{name}"))
            .clone();
        self.library.insert(asset);
        aid(name)
    }

    /// Embeds the built-in marks and puts the mark set `set` onto the job.
    fn marks(&mut self, set: &str) {
        for kind in [AssetKind::MarkDef, AssetKind::MarkSet] {
            for a in self.builtin.list(kind) {
                self.library.insert(a.doc.clone());
            }
        }
        self.job.mark_sets.push(aid(set));
    }

    /// Adds the fixture `name` as a source.
    fn source(&mut self, name: &str) -> SourceId {
        let path = fixture(name);
        let analysis =
            spork_pdf::analyze::analyze(&path, None, &mut |_, _| true).expect("analysis");
        let source = SourceId(self.fresh());
        self.job.sources.push_back(SourceDoc {
            id: source,
            kind: SourceKind::Pdf,
            path_abs: path.display().to_string(),
            path_rel: None,
            sha256: analysis.sha256.clone(),
            size: analysis.size,
            mtime: None,
            page_count: u32::try_from(analysis.meta.pages.len()).expect("pages"),
            fallback_dpi: None,
            password: None,
            color_info_cache_key: None,
            status: SourceStatus::Ok,
        });
        self.sources.push((source, path, analysis));
        source
    }

    /// Adds pages `range` (from 0) of `source` as logical pages.
    fn pages(&mut self, source: SourceId, range: Range<u32>, adjust: &PageAdjust) -> Vec<PageId> {
        range
            .map(|page_index| {
                let page = PageId(self.fresh());
                self.job.pages.push_back(LogicalPage {
                    id: page,
                    kind: PageKind::Content { source, page_index },
                    label: None,
                    adjust: adjust.clone(),
                });
                page
            })
            .collect()
    }

    /// Adds a product with one part of `pages`; returns the index of the product and the
    /// part.
    fn product(
        &mut self,
        name: &str,
        kind: ProductKind,
        quantity: u64,
        pages: Vec<PageId>,
    ) -> (usize, PartId) {
        let product = ProductId(self.fresh());
        let mut p = Product::new(product, name, kind);
        p.quantity = Some(quantity);
        let part = self.part(&mut p, "Inhalt", PartKind::Body, pages);
        self.job.products.push_back(p);
        (self.job.products.len() - 1, part)
    }

    fn part(
        &mut self,
        product: &mut Product,
        name: &str,
        kind: PartKind,
        pages: Vec<PageId>,
    ) -> PartId {
        let part = PartId(self.fresh());
        let mut pp = ProductPart::new(part, name, kind);
        for page in pages {
            pp.pages.push_back(page);
        }
        product.parts.push_back(pp);
        part
    }

    /// Adds a layout for `parts` on `sheet`.
    fn layout(
        &mut self,
        name: &str,
        generator: Generator,
        parts: Vec<PartId>,
        sheet: &Sheet,
    ) -> LayoutId {
        let layout_id = LayoutId(self.fresh());
        let mut layout = Layout::new(layout_id, name, generator);
        layout.parts = parts;
        layout.sheet.press = sheet.press.map(|p| self.asset(AssetKind::Press, p));
        layout.sheet.sheet_size = SheetSizeSpec::Fixed {
            size: Size::new(mm(sheet.size.0), mm(sheet.size.1)),
        };
        layout.sheet.orientation = sheet.orientation;
        layout.sheet.grain = match sheet.orientation {
            Orientation::Landscape => Grain::Short,
            Orientation::Portrait => Grain::Long,
        };
        layout.sheet.work_style = sheet.style;
        layout.sheet.gripper = mm(sheet.gripper);
        self.job.layouts.push_back(layout);
        layout_id
    }

    fn last_layout(&mut self) -> &mut Layout {
        let n = self.job.layouts.len();
        &mut self.job.layouts[n - 1]
    }

    fn input<'a>(
        &'a self,
        sources: &'a BTreeMap<SourceId, SourceMeta>,
        records: Option<Arc<dyn Records>>,
    ) -> Input<'a> {
        Input {
            job: &self.job,
            sources,
            library: &self.library,
            context: &self.context,
            measure: Arc::new(MonoMeasure),
            mark_files: &EMPTY,
            records,
        }
    }

    fn metas(&self) -> BTreeMap<SourceId, SourceMeta> {
        self.sources
            .iter()
            .map(|(id, _, a)| (*id, a.meta.clone()))
            .collect()
    }

    /// Plans the job; it must have no errors. Warnings go into `notes`.
    fn plan(&self, records: Option<Arc<dyn Records>>, notes: &mut String) -> ImposePlan {
        let metas = self.metas();
        let plan = spork_engine::plan(&self.input(&metas, records));
        let mut errors = Vec::new();
        for issue in plan.issues() {
            let line = format!("{:?} {:?} {:?}", issue.code, issue.location, issue.args);
            match issue.severity {
                Severity::Error => errors.push(line),
                _ => {
                    let _ = writeln!(notes, "- Meldung ({:?}): `{line}`", issue.severity);
                }
            }
        }
        assert!(errors.is_empty(), "engine errors:\n{}", errors.join("\n"));
        plan
    }

    fn compose_sources(&self) -> Vec<ComposeSource> {
        self.sources
            .iter()
            .map(|(id, path, analysis)| ComposeSource {
                id: *id,
                path: path.display().to_string(),
                kind: SourceKind::Pdf,
                fallback_dpi: None,
                analysis: analysis.clone(),
            })
            .collect()
    }

    /// Writes every sheet of `out` into `path` through the PDF worker, each back turned as
    /// the press of its layout needs.
    fn write(&self, out: &ImposedJob, path: &Path) {
        let settings = OutputSettings::default();
        let outlines: Vec<SheetOutline> = out
            .sheets
            .iter()
            .map(|s| SheetOutline::of(s, false))
            .collect();
        let pages = plan_output(&outlines, &settings, &|s| {
            press_output(&self.job, &self.library, s.id.layout)
        })
        .into_iter()
        .flat_map(|f| f.pages)
        .collect();
        let request = ComposeRequest {
            title: self.job.meta.name.clone(),
            producer: format!("Spork Imposer {}", env!("CARGO_PKG_VERSION")),
            context: self.context.clone(),
            settings,
            sources: self.compose_sources(),
            sheets: out.sheets.clone(),
            files: vec![ComposeFile {
                path: path.display().to_string(),
                pages,
                content: FileContent::All,
                header: None,
            }],
            output_intent: None,
            cut_layer: false,
        };
        let mut worker = pdf_worker();
        compose_in_worker(&mut worker, &request, &BTreeMap::new(), &mut |_, _| true)
            .expect("compose");
        assert!(worker.shutdown().expect("shutdown").success());
        check(path);
    }
}

static EMPTY: BTreeMap<String, SourceMeta> = BTreeMap::new();

fn check(path: &Path) {
    let report = spork_qpdf::check_file(path).expect("check");
    assert!(report.is_clean(), "{}: {}", path.display(), report.output);
}

/// The press, size and work style of the sheets of a layout.
struct Sheet {
    press: Option<&'static str>,
    /// Width and height in mm, as in the library.
    size: (f64, f64),
    orientation: Orientation,
    style: WorkStyle,
    /// Gripper margin in mm.
    gripper: f64,
}

/// Offset 52 × 74, landscape, work and back.
const OFFSET_52X74: Sheet = Sheet {
    press: Some("press.offset-52x74"),
    size: (520.0, 740.0),
    orientation: Orientation::Landscape,
    style: WorkStyle::WorkAndBack,
    gripper: 10.0,
};

/// SRA3 on the digital press, landscape, work and back.
const DIGITAL_SRA3: Sheet = Sheet {
    press: Some("press.digital-32x45"),
    size: (320.0, 450.0),
    orientation: Orientation::Landscape,
    style: WorkStyle::WorkAndBack,
    gripper: 0.0,
};

/// A3 landscape without a press, one side.
const A3_SIMPLEX: Sheet = Sheet {
    press: None,
    size: (297.0, 420.0),
    orientation: Orientation::Landscape,
    style: WorkStyle::Simplex,
    gripper: 0.0,
};

/// A signature layout with 3 mm head and foot trim and 5 mm face trim.
fn signatures(scheme: AssetId, plan: SignaturePlan) -> Generator {
    Generator::Signature {
        scheme,
        n_up: Grid::default(),
        block_content: BlockContent::Successive,
        collect: Collect::Gathering,
        sheets_per_section: Count::Auto,
        signature_plan: plan,
        blanks: Default::default(),
        cell: StripCellParams {
            trim_head: mm(3.0),
            trim_foot: mm(3.0),
            trim_face: mm(5.0),
            ..StripCellParams::default()
        },
    }
}

fn sheets_of(out: &ImposedJob) -> String {
    let sides: usize = out
        .sheets
        .iter()
        .map(|s| 1 + usize::from(s.back.is_some()))
        .sum();
    format!("{} Bogen, {} PDF-Seiten", out.sheets.len(), sides)
}

fn scheme_name(scheme: Option<&AssetId>) -> String {
    scheme.map_or_else(|| "—".into(), |s| s.as_str().to_owned())
}

// ---------------------------------------------------------------------------------------------
// The examples

/// 1: a perfect-bound A5 book of 52 pages; the signature plan picks the schemes.
fn signature_plan_auto(dir: &Path, notes: &mut String) {
    let mut ex = Example::new("Signaturplan Auto");
    ex.marks("markset.offset");
    let source = ex.source("book-1024");
    let pages = ex.pages(source, 0..52, &PageAdjust::default());
    let (product, part) = ex.product("Buch A5", ProductKind::Bound, 1_000, pages);
    ex.job.products[product].binding = Binding::PerfectBound { milling: mm(3.0) };
    let main = ex.asset(AssetKind::FoldScheme, "fold.cross-16");
    let schemes = vec![
        ex.asset(AssetKind::FoldScheme, "fold.cross-8"),
        ex.asset(AssetKind::FoldScheme, "fold.single-4"),
    ];
    ex.layout(
        "Inhalt",
        signatures(
            main,
            SignaturePlan::Auto {
                schemes,
                small: SmallSignatures::Auto,
                weights: PlanWeights::default(),
            },
        ),
        vec![part],
        &OFFSET_52X74,
    );

    let mut text = String::new();
    let out = ex.plan(None, &mut text).impose();
    ex.write(&out, &dir.join("1-signaturplan-auto.pdf"));
    let _ = writeln!(
        notes,
        "## 1-signaturplan-auto.pdf\n\nKlebegebundenes A5-Buch mit 52 Seiten (book-1024, Seiten 1–52) auf \
         Offset 52 × 74, Schön- und Widerdruck, Markensatz „Offset“. Hauptschema `fold.cross-16`, \
         der Plan „Auto“ darf `fold.cross-8` und `fold.single-4` ergänzen.\n\n{}\n\nSignaturplan:\n",
        sheets_of(&out)
    );
    for sig in &out.signature_plan {
        let used: Vec<String> = sig
            .pages
            .iter()
            .map(|p| {
                p.and_then(|p| ex.job.pages.iter().position(|l| l.id == p))
                    .map_or_else(|| "leer".into(), |i| (i + 1).to_string())
            })
            .collect();
        let _ = writeln!(
            notes,
            "- Bogen {}: {} – Seiten {}",
            sig.index + 1,
            scheme_name(sig.fold_scheme.as_ref()),
            summarize(&used)
        );
    }
    let _ = writeln!(
        notes,
        "\nPrüfen: 3 × 16 + 4 Seiten ohne Vakatseiten; der kleine Bogen sitzt an der Stelle, \
         die der Plan wählt; Flattermarken am Rücken laufen von Bogen zu Bogen treppenförmig; \
         Falz- und Schneidmarken stimmen mit den Seitenkanten überein.\n{text}"
    );
}

/// The first and last few entries of a long list.
fn summarize(items: &[String]) -> String {
    if items.len() <= 6 {
        return items.join(", ");
    }
    format!(
        "{} … {} ({} Seiten)",
        items[..3].join(", "),
        items[items.len() - 2..].join(", "),
        items.len()
    )
}

/// 2: a perfect-bound book with a cover of four single pages around the spine.
fn cover_with_spine(dir: &Path, notes: &mut String) {
    let mut ex = Example::new("Umschlag mit Rücken");
    ex.marks("markset.standard");
    let body_source = ex.source("book-1024");
    let cover_source = ex.source("a5-bleed3");
    let body_pages = ex.pages(body_source, 0..96, &PageAdjust::default());
    let cover_pages = ex.pages(cover_source, 0..4, &PageAdjust::default());
    let (product, body) = ex.product("Buch A5", ProductKind::Bound, 500, body_pages);
    let body_paper = ex.asset(AssetKind::Paper, "paper.uncoated-100");
    let cover_paper = ex.asset(AssetKind::Paper, "paper.coated-300");
    let mut p = ex.job.products[product].clone();
    p.binding = Binding::PerfectBound { milling: mm(3.0) };
    p.spine = SpineWidth::Auto { allowance: mm(1.0) };
    p.parts[0].paper = Some(body_paper);
    let cover = ex.part(&mut p, "Umschlag", PartKind::Cover, cover_pages);
    let n = p.parts.len();
    p.parts[n - 1].paper = Some(cover_paper);
    ex.job.products[product] = p;

    let single = ex.asset(AssetKind::FoldScheme, "fold.single-4");
    ex.layout(
        "Umschlag",
        signatures(single, SignaturePlan::default()),
        vec![cover],
        &DIGITAL_SRA3,
    );
    let main = ex.asset(AssetKind::FoldScheme, "fold.cross-16");
    ex.layout(
        "Inhalt",
        signatures(main, SignaturePlan::default()),
        vec![body],
        &OFFSET_52X74,
    );

    let mut text = String::new();
    let out = ex.plan(None, &mut text).impose();
    ex.write(&out, &dir.join("2-umschlag-mit-ruecken.pdf"));
    let spine = out.spines.first().expect("spine");
    let _ = writeln!(
        notes,
        "## 2-umschlag-mit-ruecken.pdf\n\nKlebegebundenes A5-Buch: Inhalt 96 Seiten (book-1024) auf \
         Naturpapier 100 g/m² (Volumen 1,3), sechs Bogen `fold.cross-16` auf Offset 52 × 74; \
         Umschlag aus vier Einzelseiten (a5-bleed3, Seiten 1–4: U1, U2, U3, U4) auf SRA3 digital, \
         Schön- und Widerdruck. Der Umschlag steht im Auftrag vorn, der Rücken kommt aus dem Inhalt.\n\n\
         {}\n\nRücken: {} Blatt, berechnet {:.2} mm, mit 1 mm Zugabe {:.2} mm.\n\n\
         Prüfen: Außenseite U4 links, U1 rechts, dazwischen die Rückenbreite; Rillmarken an beiden \
         Rückenkanten; Innenseite U2/U3 passend dahinter.\n{text}",
        sheets_of(&out),
        spine.leaves,
        spine.computed.unwrap_or(0.0) / MM,
        spine.width.unwrap_or(0.0) / MM,
    );
}

/// 3: a gang form of four flat products with quantities.
fn gang_form(dir: &Path, notes: &mut String) {
    let mut ex = Example::new("Sammelform");
    ex.marks("markset.standard");
    let items = [
        ("Visitenkarte 85 × 55", "business-card", 0..2, 2_500, 2),
        ("Flyer A6", "a6-bleed3-cropbox", 0..2, 1_000, 1),
        ("Flyer A7", "a7-bleed2", 0..2, 1_500, 0),
        ("Flyer A5", "a5-bleed3", 2..4, 400, 0),
    ];
    let names: Vec<&str> = items.iter().map(|i| i.0).collect();
    let mut list = Vec::new();
    let mut parts = Vec::new();
    for (n, (name, file, range, quantity, priority)) in items.into_iter().enumerate() {
        let source = ex.source(file);
        let pages = ex.pages(source, range, &PageAdjust::default());
        let (product, part) = ex.product(name, ProductKind::Flat, quantity, pages);
        parts.push(part);
        list.push(GangItem {
            id: GangItemId(id(4_000 + n as u128)),
            product: ex.job.products[product].id,
            quantity,
            allow_rotation: true,
            priority,
        });
    }
    ex.layout(
        "Sammelform",
        Generator::Gang {
            items: list,
            strategy: GangStrategy::MinSheets,
            guillotine_only: true,
            blocks: true,
            spacing: mm(4.0),
            max_forms: Some(3),
            form_cost: 0.0,
        },
        parts,
        &DIGITAL_SRA3,
    );

    let mut text = String::new();
    let out = ex.plan(None, &mut text).impose();
    ex.write(&out, &dir.join("3-sammelform.pdf"));
    let _ = writeln!(
        notes,
        "## 3-sammelform.pdf\n\nVier zweiseitige Produkte mit Auflagen auf SRA3 digital, Schön- und \
         Widerdruck, Blockbelegung, 4 mm Abstand, höchstens drei Formen, Ziel „wenigste \
         Bogen“.\n\n{}\n",
        sheets_of(&out)
    );
    for plan in &out.gang_plans {
        let _ = writeln!(notes, "Untere Schranke (LP): {} Bogen.\n", plan.lp_sheets);
        for (item, name) in plan.items.iter().zip(&names) {
            let _ = writeln!(
                notes,
                "- {name}: Bedarf {}, gedruckt {}",
                item.quantity, item.produced
            );
        }
    }
    for sheet in &out.sheets {
        let _ = writeln!(
            notes,
            "- Form {}: Auflage {} Bogen, {} Nutzen je Bogen",
            sheet.id.index + 1,
            sheet.run_length,
            sheet.yield_per_sheet
        );
    }
    for (n, cut) in out.cut_plans.iter().enumerate() {
        let measures: Vec<String> = cut
            .cuts
            .iter()
            .map(|c| format!("{:.1}{}", c.measure / MM, if c.turned { "↻" } else { "" }))
            .collect();
        let _ = writeln!(
            notes,
            "- Schneideplan Form {}: {} Schnitte, {} Drehungen: {} (mm)",
            n + 1,
            cut.cuts.len(),
            cut.turns,
            measures.join(" · ")
        );
    }
    let _ = writeln!(
        notes,
        "\nPrüfen: Vorder- und Rückseite jedes Nutzens decken sich; gedrehte Nutzen stehen auf \
         beiden Seiten richtig; jede Form zerfällt in drei Schnittgängen: durchgehende Schnitte \
         teilen den Bogen in Streifen, Schnitte quer dazu jeden Streifen in Reihen, Schnitte \
         quer zu den Reihen in Nutzen; eine Reihe trägt nur ein Produkt in einer Lage; die \
         gedruckten Mengen decken den Bedarf.\n{text}"
    );
}

/// 4: an A3 page at 200 % as a poster, tiled onto A3 sheets.
fn tiles(dir: &Path, notes: &mut String) {
    let mut ex = Example::new("Kacheln");
    ex.marks("markset.standard");
    let source = ex.source("a3-bleed5");
    let adjust = PageAdjust {
        scale: ScaleMode::Percent { x: 200.0, y: 200.0 },
        ..PageAdjust::default()
    };
    let pages = ex.pages(source, 0..1, &adjust);
    let (_, part) = ex.product("Plakat", ProductKind::Flat, 1, pages);
    ex.layout(
        "Kacheln",
        Generator::Tiling {
            overlap: mm(10.0),
            glue_edge: Some(Edge::Right),
            tile_order: Axis::Rows,
            tile_size: TileSize::Equal,
            labels: true,
            align_marks: true,
        },
        vec![part],
        &A3_SIMPLEX,
    );

    let mut text = String::new();
    let out = ex.plan(None, &mut text).impose();
    ex.write(&out, &dir.join("4-kacheln.pdf"));
    let _ = writeln!(
        notes,
        "## 4-kacheln.pdf\n\nSeite 1 von a3-bleed5 auf 200 % (594 × 840 mm, Anschnitt 10 mm) als \
         Plakat auf A3-quer-Bogen, einseitig. 10 mm Überlappung, Klebekante rechts, Kacheln \
         zeilenweise gleich groß, Beschriftung und Passmarken an.\n\n{}\n\n\
         Prüfen: Die Kacheln ergeben zusammengeklebt das ganze Plakat; die Klebestreifen liegen \
         rechts bzw. unten an der Nachbarkachel; Beschriftung (Zeile/Spalte) und Passmarken \
         stehen außerhalb des Motivs.\n{text}",
        sheets_of(&out)
    );
}

/// The CSV file of the mailing: `n` invented addresses.
fn addresses(dir: &Path, n: u64) -> PathBuf {
    let path = dir.join("5-vdp-adressen.csv");
    let mut file = std::io::BufWriter::new(fs::File::create(&path).expect("csv"));
    writeln!(file, "Name;Straße;Ort;Kundennummer").expect("write");
    for i in 1..=n {
        writeln!(
            file,
            "Kundin {i};Musterweg {};{:05} Beispielstadt;K-{:06}",
            i % 97 + 1,
            10_000 + i * 37 % 89_999,
            100_000 + i * 7
        )
        .expect("write");
    }
    file.flush().expect("flush");
    path
}

fn mark(def: serde_json::Value, n: u128) -> MarkInstance {
    let def: MarkDef = serde_json::from_value(def).expect("mark");
    MarkInstance {
        id: MarkId(id(500 + n)),
        def: MarkDefRef::Inline { def: Box::new(def) },
        enabled: true,
        overrides: serde_json::Map::new(),
        piece: 1,
    }
}

/// 5: business cards with an address and a QR code from a CSV file, cut and stacked.
fn variable_data(dir: &Path, notes: &mut String) {
    let records_n = 60;
    let mut ex = Example::new("VDP Visitenkarten");
    ex.marks("markset.standard");
    let source = ex.source("business-card");
    let pages = ex.pages(source, 0..2, &PageAdjust::default());
    let (_, part) = ex.product("Visitenkarte", ProductKind::Flat, 1, pages);
    ex.layout(
        "Visitenkarten",
        Generator::CutStack {
            rows: 5,
            cols: 4,
            slot_size: Size::new(mm(89.0), mm(59.0)),
            stack_order: StackOrder::RowMajor,
            max_stack: None,
            blank_slots: BlankSlots::AtEnd,
            duplex: true,
            copies: 1,
            items_per_slot: 1,
            sequential_lanes: 0,
            lane_axis: Axis::Rows,
        },
        vec![part],
        &DIGITAL_SRA3,
    );
    let layout = ex.last_layout();
    layout.variable_data = true;
    layout.marks.push(mark(
        serde_json::json!({
            "id": "beispiel.adresse", "name": "Adresse",
            "kind": { "kind": "text", "template": "{data.Name}\n{data.Straße}\n{data.Ort}",
                      "font": "Inter", "size": "7pt" },
            "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "top_left" },
                        "offset": { "x": "5mm", "y": "5mm" } },
            "repeat": { "kind": "per_slot" },
            "visibility": { "sides": "back" }
        }),
        0,
    ));
    layout.marks.push(mark(
        serde_json::json!({
            "id": "beispiel.qr", "name": "Kundennummer",
            "kind": { "kind": "barcode", "symbology": { "kind": "qr" },
                      "data": "{data.Kundennummer}", "size": { "w": "12mm", "h": "12mm" } },
            "anchor": { "kind": "slot", "at": { "kind": "point", "anchor": "top_right" },
                        "offset": { "x": "5mm", "y": "5mm" } },
            "repeat": { "kind": "per_slot" },
            "visibility": { "sides": "back" }
        }),
        1,
    ));
    let csv = addresses(dir, records_n);
    ex.job.data = Some(DataSource::new(
        csv.display().to_string(),
        DataFormat::delimited(),
    ));
    let records: Arc<dyn Records> =
        Arc::new(DataSet::open(&csv, &DataFormat::delimited()).expect("data"));

    let mut text = String::new();
    let plan = ex.plan(Some(records), &mut text);
    for (separate, names) in [
        (false, vec!["5-vdp-visitenkarten.pdf"]),
        (true, vec!["5-vdp-hintergrund.pdf", "5-vdp-variabel.pdf"]),
    ] {
        let settings = OutputSettings {
            separate_variable_data: separate,
            ..OutputSettings::default()
        };
        let files = plan_output(&plan.outlines(), &settings, &|s| {
            press_output(&ex.job, &ex.library, s.id.layout)
        });
        assert_eq!(files.len(), names.len());
        let mut request = ComposeRequest {
            title: ex.job.meta.name.clone(),
            producer: format!("Spork Imposer {}", env!("CARGO_PKG_VERSION")),
            context: ex.context.clone(),
            settings,
            sources: ex.compose_sources(),
            sheets: Vec::new(),
            files: files
                .into_iter()
                .zip(&names)
                .map(|(file, name)| ComposeFile {
                    path: dir.join(name).display().to_string(),
                    pages: file.pages,
                    content: file.key.content,
                    header: None,
                })
                .collect(),
            output_intent: None,
            cut_layer: false,
        };
        plan.set_headers(&mut request);
        let mut worker = pdf_worker();
        compose_stream_in_worker(
            &mut worker,
            &request,
            &BTreeMap::new(),
            &mut |index| plan.sheet(index as usize).map(|(sheet, _)| sheet),
            &mut |_, _| true,
        )
        .expect("streamed");
        assert!(worker.shutdown().expect("shutdown").success());
        for name in names {
            check(&dir.join(name));
        }
    }
    let _ = writeln!(
        notes,
        "## 5-vdp-*.pdf\n\nVisitenkarte (business-card, Vorder- und Rückseite) mit {records_n} \
         Datensätzen aus `5-vdp-adressen.csv` (erfundene Adressen), Schneiden & Stapeln 4 × 5 auf \
         SRA3 digital, Schön- und Widerdruck. Auf der Rückseite jeder Karte Name, Straße und Ort \
         aus der Datei und ein QR-Code mit der Kundennummer. Die Bogen werden beim Schreiben \
         einzeln an den PDF-Worker gereicht (Streaming).\n\n\
         - `5-vdp-visitenkarten.pdf`: alles in einer Datei ({} Bogen).\n\
         - `5-vdp-hintergrund.pdf` und `5-vdp-variabel.pdf`: dieselbe Ausgabe getrennt in \
         Hintergrund (Seiteninhalt und Marken) und variable Daten; die variable Datei trägt \
         zusätzlich die Schnittmarken.\n\n\
         Prüfen: Jeder Nutzen ist ein Stapel: Nutzen 1 (vorn oben links) trägt die Datensätze \
         1, 2, 3 auf Bogen 1, 2, 3, Nutzen 2 die Datensätze 4–6 usw. Die Daten stehen auf der \
         Kartenrückseite, also gespiegelt hinter ihrer Vorderseite (Datensatz 1 auf der \
         Bogenrückseite oben rechts, in der Datei um 180° gedreht unten links). Jede Adresse \
         gehört zum QR-Code daneben; Hintergrund und variable Datei übereinander ergeben die \
         Gesamtdatei, die Schnittmarken beider Dateien liegen deckungsgleich.\n{text}",
        plan.len()
    );
}

/// 6: the registration test sheet of the SRA3 digital press.
fn registration_sheet(dir: &Path, notes: &mut String) {
    let mut ex = Example::new("Passer-Testbogen");
    let press_id = ex.asset(AssetKind::Press, "press.digital-32x45");
    let press = ex.library.presses.get(&press_id).expect("press").clone();
    let out = test_sheet(
        &press,
        Size::new(320.0 * MM, 450.0 * MM),
        ["Vorderseite", "Rückseite"],
        &MonoMeasure,
    )
    .expect("test sheet");
    let settings = OutputSettings::default();
    let outlines: Vec<SheetOutline> = out
        .sheets
        .iter()
        .map(|s| SheetOutline::of(s, false))
        .collect();
    let pages = plan_output(&outlines, &settings, &|_| PressOutput::of(&press, None))
        .into_iter()
        .flat_map(|f| f.pages)
        .collect();
    let path = dir.join("6-passer-testbogen.pdf");
    let request = ComposeRequest {
        title: ex.job.meta.name.clone(),
        producer: format!("Spork Imposer {}", env!("CARGO_PKG_VERSION")),
        context: context(),
        settings,
        sources: Vec::new(),
        sheets: out.sheets.clone(),
        files: vec![ComposeFile {
            path: path.display().to_string(),
            pages,
            content: FileContent::All,
            header: None,
        }],
        output_intent: None,
        cut_layer: false,
    };
    let mut worker = pdf_worker();
    compose_in_worker(&mut worker, &request, &BTreeMap::new(), &mut |_, _| true).expect("compose");
    assert!(worker.shutdown().expect("shutdown").success());
    check(&path);
    let _ = writeln!(
        notes,
        "## 6-passer-testbogen.pdf\n\nPasser-Testbogen für die Digitalmaschine SRA3 (32 × 45, \
         Wendung über die lange Kante), Vorder- und Rückseite.\n\n\
         Prüfen: Beidseitig gedruckt und gegen das Licht gehalten decken sich die Skalen an den \
         Kanten; aus den abgelesenen Werten ergibt sich die Korrektur der Rückseite. Die \
         Rückseite liegt in der Datei so, wie die Maschine sie braucht (Wendung lange Kante).\n"
    );
}

/// 7: the best suggestion for a 32-page saddle-stitched A5 booklet, applied.
fn suggestion(dir: &Path, notes: &mut String) {
    let mut ex = Example::new("Vorschlag");
    ex.marks("markset.standard");
    for press in [
        "press.offset-52x74",
        "press.offset-50x70",
        "press.digital-32x45",
    ] {
        ex.asset(AssetKind::Press, press);
    }
    for sheet in ["sheet.32x45", "sheet.50x70", "sheet.52x74"] {
        ex.asset(AssetKind::SheetFormat, sheet);
    }
    for fold in ["fold.single-4", "fold.cross-8", "fold.cross-16"] {
        ex.asset(AssetKind::FoldScheme, fold);
    }
    let paper = ex.asset(AssetKind::Paper, "paper.coated-135");
    let source = ex.source("book-1024");
    let pages = ex.pages(source, 0..32, &PageAdjust::default());
    let (product, part) = ex.product("Broschüre A5", ProductKind::Bound, 5_000, pages);
    ex.job.products[product].binding = Binding::SaddleStitch { lip: mm(0.0) };
    ex.job.products[product].parts[0].paper = Some(paper);

    let metas = ex.metas();
    let mut request = SuggestRequest::new(part, LayoutId(id(900)));
    request.top = 3;
    let found = suggest(&ex.input(&metas, None), &request);
    assert!(!found.list.is_empty(), "no suggestion: {:?}", found.status);
    let _ = writeln!(
        notes,
        "## 7-vorschlag.pdf\n\nGeheftete A5-Broschüre mit 32 Seiten (book-1024), Auflage 5000, \
         Bilderdruck 135 g/m². Die Bibliothek bietet drei Maschinen, drei Bogenformate und drei \
         Falzschemata; der Planer prüfte {} Kandidaten, {} waren gültig. Die drei besten:\n",
        found.candidates, found.valid
    );
    for (rank, s) in found.list.iter().enumerate() {
        let f = &s.figures;
        let sheet = &s.layout.sheet;
        let scheme = match &s.layout.generator {
            Generator::Signature { scheme, .. } => scheme.as_str().to_owned(),
            other => format!("{other:?}").chars().take(30).collect(),
        };
        let _ = writeln!(
            notes,
            "{}. {} auf {}, {}, {:?}, {:?} – Bogen {}, Formen {}, Platten {}, Papier {} Bogen, \
             Nutzung {:.0} %, Wertung {}; Grund {:?}",
            rank + 1,
            scheme,
            scheme_name(sheet.press.as_ref()),
            scheme_name(s.sheet_format.as_ref()),
            sheet.work_style,
            sheet.orientation,
            f.sheets,
            f.forms,
            f.plates,
            f.paper,
            f.utilization * 100.0,
            s.cost
                .map_or_else(|| format!("{:.1} Punkte", s.score), |c| format!("{c:.2}")),
            s.reason.kind,
        );
    }
    let best = found.list[0].clone();
    apply(&mut ex.job, &best);

    let mut text = String::new();
    let out = ex.plan(None, &mut text).impose();
    ex.write(&out, &dir.join("7-vorschlag.pdf"));
    let _ = writeln!(
        notes,
        "\nDie Datei zeigt Vorschlag 1, übernommen in den Auftrag: {}.\n\n\
         Prüfen: Die Seiten folgen der Heftung (1 und 32 außen auf dem ersten Bogen); die \
         Bogenzahl entspricht den Kennzahlen; das Ergebnis wirkt als sinnvoller erster Vorschlag.\n{text}",
        sheets_of(&out)
    );
}

#[test]
#[ignore = "writes the example set for acceptance point 2; needs the generated fixtures"]
fn examples_for_acceptance_point_2() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("beispiele-m5");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("dir");
    let mut notes = String::from(
        "# Beispielsatz M5 (Abnahmepunkt 2)\n\nErzeugt mit `cargo test -p spork-cli --test \
         examples -- --ignored` aus den generierten Testdateien (`cargo xtask gen-fixtures`). \
         Jede Testseite trägt eine große Seitenzahl, einen Kopfpfeil, einen QR-Code und eine \
         magentafarbene Anschnittfläche: So sind Reihenfolge, Lage und Anschnitt direkt zu sehen.\n\n\
         Bogen für die Digitalmaschine SRA3 (Umschlag, Sammelform, VDP) liegen in der Datei so, \
         wie die Maschine sie braucht: Sie wendet über die lange Kante, darum steht die Rückseite \
         um 180° gedreht. Offsetbogen haben je Seite eine eigene Platte und stehen ungedreht.\n\n",
    );
    signature_plan_auto(&dir, &mut notes);
    cover_with_spine(&dir, &mut notes);
    gang_form(&dir, &mut notes);
    tiles(&dir, &mut notes);
    variable_data(&dir, &mut notes);
    registration_sheet(&dir, &mut notes);
    suggestion(&dir, &mut notes);
    fs::write(dir.join("LIESMICH.md"), &notes).expect("notes");
    println!("{}", dir.display());
}
