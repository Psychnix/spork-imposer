// SPDX-License-Identifier: GPL-3.0-or-later

//! What the Prüfungen panel shows, without drawing: the counts, the filters and the groups, the
//! object path of every place a finding can name (`panels-core.md` 8.4), whether the place is
//! still there, and what "Zur Stelle" and "Beheben" do (8.4, 8.5).

use std::collections::BTreeMap;

use spork_geom::Side;
use spork_model::{
    EntityPath, Issue, IssueCode, IssueLoc, LayoutId, MarkId, PageId, PartId, ProductId,
    PropertyPath, Severity, SourceId,
};
use spork_session::{SelectMode, SelectionItem, ViewChange};

use crate::panels::inspector::model::Tab;
use crate::panels::registry::PanelId;
use crate::texts::Texts;

/// The names the object paths are made of, as far as the slices are there. A list that is
/// `None` is not loaded yet: what it names is neither shown by name nor taken for gone.
#[derive(Clone, Debug, Default)]
pub struct Names {
    /// The file names of the sources.
    pub sources: Option<BTreeMap<SourceId, String>>,
    /// The pages of the pool that are loaded; `pool_complete` says whether that is all of them.
    pub pages: BTreeMap<PageId, PageName>,
    /// The whole pool is loaded: a page that is not in it is gone.
    pub pool_complete: bool,
    /// The products with their parts.
    pub products: Option<Vec<ProductName>>,
    /// The layouts of the job, in its order.
    pub layouts: Option<Vec<LayoutId>>,
    /// The layouts whose slice is loaded.
    pub layout: BTreeMap<LayoutId, LayoutName>,
    /// The number of sheets of every layout, from the list of the imposed sheets.
    pub sheets: Option<BTreeMap<LayoutId, u32>>,
}

/// A page of the pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageName {
    /// The position in the pool, from 1.
    pub number: usize,
    /// The file and the page in it, from 1; `None` for a blank page.
    pub source: Option<(String, u32)>,
}

/// A product and its parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductName {
    /// The product.
    pub id: ProductId,
    /// Its name.
    pub name: String,
    /// Its parts with their names.
    pub parts: Vec<(PartId, String)>,
}

/// A layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutName {
    /// Its name.
    pub name: String,
    /// A free montage: its slots are defined one by one.
    pub manual: bool,
    /// The marks with their names, if they have one (inline marks).
    pub marks: Vec<(MarkId, Option<String>)>,
}

impl Names {
    fn product(&self, id: ProductId) -> Option<&ProductName> {
        self.products.as_ref()?.iter().find(|p| p.id == id)
    }

    fn part(&self, id: PartId) -> Option<(&ProductName, &str)> {
        self.products.as_ref()?.iter().find_map(|product| {
            product
                .parts
                .iter()
                .find(|(part, _)| *part == id)
                .map(|(_, name)| (product, name.as_str()))
        })
    }

    /// The products of the job: with one product its fields are in the job tab.
    fn single_product(&self) -> bool {
        self.products.as_ref().is_some_and(|p| p.len() == 1)
    }
}

/// Whether the place a finding names is in the job as the slices know it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// It is there.
    Here,
    /// The slices that would hold it are there and it is not.
    Gone,
    /// The slices are not loaded yet.
    Unknown,
}

fn known(list: Option<bool>) -> Presence {
    match list {
        Some(true) => Presence::Here,
        Some(false) => Presence::Gone,
        None => Presence::Unknown,
    }
}

fn layout_presence(names: &Names, id: LayoutId) -> Presence {
    known(names.layouts.as_ref().map(|l| l.contains(&id)))
}

fn sheet_presence(names: &Names, layout: LayoutId, index: u32) -> Presence {
    match layout_presence(names, layout) {
        Presence::Here => known(
            names
                .sheets
                .as_ref()
                .map(|s| s.get(&layout).is_some_and(|count| index < *count)),
        ),
        other => other,
    }
}

fn entity_presence(names: &Names, target: &EntityPath) -> Presence {
    match target {
        EntityPath::Job => Presence::Here,
        EntityPath::Source { id } => known(names.sources.as_ref().map(|s| s.contains_key(id))),
        EntityPath::Page { id } => {
            if names.pages.contains_key(id) {
                Presence::Here
            } else if names.pool_complete {
                Presence::Gone
            } else {
                Presence::Unknown
            }
        }
        EntityPath::Product { id } => known(
            names
                .products
                .as_ref()
                .map(|_| names.product(*id).is_some()),
        ),
        EntityPath::Part { id } => {
            known(names.products.as_ref().map(|_| names.part(*id).is_some()))
        }
        EntityPath::Layout { id } => layout_presence(names, *id),
        EntityPath::Mark { layout, id } => match layout_presence(names, *layout) {
            Presence::Here => names.layout.get(layout).map_or(Presence::Unknown, |l| {
                known(Some(l.marks.iter().any(|(mark, _)| mark == id)))
            }),
            other => other,
        },
    }
}

/// Whether the place of a finding is still in the job (8.4: resolved before the jump).
#[must_use]
pub fn presence(location: &IssueLoc, names: &Names) -> Presence {
    match location {
        IssueLoc::Job => Presence::Here,
        IssueLoc::Source { id } => entity_presence(names, &EntityPath::Source { id: *id }),
        IssueLoc::Page { id } => entity_presence(names, &EntityPath::Page { id: *id }),
        IssueLoc::Product { id } => entity_presence(names, &EntityPath::Product { id: *id }),
        IssueLoc::Part { id } => entity_presence(names, &EntityPath::Part { id: *id }),
        IssueLoc::Layout { id } => layout_presence(names, *id),
        IssueLoc::Sheet { layout, index } => sheet_presence(names, *layout, *index),
        IssueLoc::Slot { layout, sheet, .. } => sheet_presence(names, *layout, *sheet),
        IssueLoc::Mark { layout, id } => entity_presence(
            names,
            &EntityPath::Mark {
                layout: *layout,
                id: *id,
            },
        ),
        IssueLoc::Field { path } => entity_presence(names, &path.target),
    }
}

// ---------------------------------------------------------------------------------------------
// Object paths
// ---------------------------------------------------------------------------------------------

fn layout_name(names: &Names, texts: &Texts, id: LayoutId) -> String {
    names
        .layout
        .get(&id)
        .map(|l| l.name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| texts.get("panel-issues-path-layout"))
}

fn sheet_segment(texts: &Texts, index: u32) -> String {
    texts.fmt(
        "panel-issues-path-sheet",
        &[("number", &(u64::from(index) + 1).to_string())],
    )
}

fn entity_segments(names: &Names, texts: &Texts, target: &EntityPath) -> Vec<String> {
    match target {
        EntityPath::Job => vec![texts.get("panel-issues-path-job")],
        EntityPath::Source { id } => {
            let file = names
                .sources
                .as_ref()
                .and_then(|s| s.get(id))
                .cloned()
                .unwrap_or_default();
            vec![texts.fmt("panel-issues-path-source", &[("file", &file)])]
        }
        EntityPath::Page { id } => vec![match names.pages.get(id) {
            Some(PageName {
                number,
                source: Some((file, page)),
            }) => texts.fmt(
                "panel-issues-path-page",
                &[
                    ("number", &number.to_string()),
                    ("file", file),
                    ("page", &page.to_string()),
                ],
            ),
            Some(PageName {
                number,
                source: None,
            }) => texts.fmt(
                "panel-issues-path-page-blank",
                &[("number", &number.to_string())],
            ),
            None => texts.get("panel-issues-path-page-unknown"),
        }],
        EntityPath::Product { id } => vec![names.product(*id).map_or_else(
            || texts.get("panel-issues-path-product"),
            |p| p.name.clone(),
        )],
        EntityPath::Part { id } => match names.part(*id) {
            Some((product, part)) => vec![product.name.clone(), part.to_owned()],
            None => vec![texts.get("panel-issues-path-part")],
        },
        EntityPath::Layout { id } => vec![layout_name(names, texts, *id)],
        EntityPath::Mark { layout, id } => {
            let marks = names.layout.get(layout).map(|l| l.marks.as_slice());
            let at = marks.and_then(|m| m.iter().position(|(mark, _)| mark == id));
            let mark = match (at, marks) {
                (Some(at), Some(marks)) => match &marks[at].1 {
                    Some(name) => texts.fmt("panel-issues-path-mark", &[("name", name)]),
                    None => texts.fmt(
                        "panel-issues-path-mark-number",
                        &[("number", &(at + 1).to_string())],
                    ),
                },
                _ => texts.get("panel-issues-path-mark-unknown"),
            };
            vec![layout_name(names, texts, *layout), mark]
        }
    }
}

/// The object path of a place, one entry per step (8.4): shown with " › " between the steps,
/// read out with commas.
#[must_use]
pub fn path(location: &IssueLoc, names: &Names, texts: &Texts) -> Vec<String> {
    match location {
        IssueLoc::Job => entity_segments(names, texts, &EntityPath::Job),
        IssueLoc::Source { id } => entity_segments(names, texts, &EntityPath::Source { id: *id }),
        IssueLoc::Page { id } => entity_segments(names, texts, &EntityPath::Page { id: *id }),
        IssueLoc::Product { id } => entity_segments(names, texts, &EntityPath::Product { id: *id }),
        IssueLoc::Part { id } => entity_segments(names, texts, &EntityPath::Part { id: *id }),
        IssueLoc::Layout { id } => vec![layout_name(names, texts, *id)],
        IssueLoc::Sheet { layout, index } => {
            vec![
                layout_name(names, texts, *layout),
                sheet_segment(texts, *index),
            ]
        }
        IssueLoc::Slot {
            layout,
            sheet,
            slot,
        } => vec![
            layout_name(names, texts, *layout),
            sheet_segment(texts, *sheet),
            texts.get(match slot.side {
                Side::Front => "panel-issues-path-front",
                Side::Back => "panel-issues-path-back",
            }),
            texts.fmt(
                "panel-issues-path-slot",
                &[("number", &(u64::from(slot.index) + 1).to_string())],
            ),
        ],
        IssueLoc::Mark { layout, id } => entity_segments(
            names,
            texts,
            &EntityPath::Mark {
                layout: *layout,
                id: *id,
            },
        ),
        IssueLoc::Field { path } => {
            let mut steps = entity_segments(names, texts, &path.target);
            steps.push(
                crate::panels::inspector::place_of(path)
                    .map_or_else(|| path.pointer.clone(), |(_, _, key)| texts.get(&key)),
            );
            steps
        }
    }
}

/// The path as the entry shows it.
#[must_use]
pub fn path_text(steps: &[String]) -> String {
    steps.join(" › ")
}

/// The name a screen reader reads for an entry (8.7): "Warnung: Anschnitt fehlt, Bogen 3,
/// Rückseite, Nutzen 2".
#[must_use]
pub fn accessible_name(issue: &Issue, steps: &[String], texts: &Texts) -> String {
    let mut name = format!(
        "{}: {}",
        texts.get(severity_key(issue.severity)),
        texts.issue(issue)
    );
    for step in steps {
        name.push_str(", ");
        name.push_str(step);
    }
    name
}

/// The Fluent key of the name of a severity.
#[must_use]
pub fn severity_key(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "panel-issues-severity-error",
        Severity::Warning => "panel-issues-severity-warning",
        Severity::Info => "panel-issues-severity-info",
    }
}

// ---------------------------------------------------------------------------------------------
// Counts, filters, groups
// ---------------------------------------------------------------------------------------------

/// How many findings there are of every severity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Errors.
    pub errors: usize,
    /// Warnings.
    pub warnings: usize,
    /// Notes.
    pub infos: usize,
}

/// Counts the findings by severity.
#[must_use]
pub fn counts(issues: &[Issue]) -> Counts {
    let mut counts = Counts::default();
    for issue in issues {
        match issue.severity {
            Severity::Error => counts.errors += 1,
            Severity::Warning => counts.warnings += 1,
            Severity::Info => counts.infos += 1,
        }
    }
    counts
}

/// The summary of the header line: "3 Fehler · 2 Warnungen · 1 Hinweis".
#[must_use]
pub fn summary(counts: Counts, texts: &Texts) -> String {
    [
        ("panel-issues-count-errors", counts.errors),
        ("panel-issues-count-warnings", counts.warnings),
        ("panel-issues-count-infos", counts.infos),
    ]
    .iter()
    .map(|(key, count)| texts.fmt(key, &[("count", &count.to_string())]))
    .collect::<Vec<_>>()
    .join(" · ")
}

/// How the list is grouped (8.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grouping {
    /// One list.
    #[default]
    None,
    /// By severity.
    Severity,
    /// By code.
    Code,
    /// By the kind of place.
    Place,
}

impl Grouping {
    /// Every grouping in the order of the menu.
    pub const ALL: [Grouping; 4] = [
        Grouping::None,
        Grouping::Severity,
        Grouping::Code,
        Grouping::Place,
    ];

    /// The Fluent key of its name.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Grouping::None => "panel-issues-group-none",
            Grouping::Severity => "panel-issues-group-severity",
            Grouping::Code => "panel-issues-group-code",
            Grouping::Place => "panel-issues-group-place",
        }
    }
}

/// What the list shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    /// Errors, warnings and notes are shown.
    pub severities: [bool; 3],
    /// Text or code, case ignored; empty shows all.
    pub search: String,
    /// Only the findings of this sheet ("Nur aktueller Bogen").
    pub sheet: Option<(LayoutId, u32)>,
    /// Only the findings about sources and pages (the workspace "Seiten", `panels-core.md` 12.2).
    pub sources_and_pages: bool,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            severities: [true; 3],
            search: String::new(),
            sheet: None,
            sources_and_pages: false,
        }
    }
}

fn severity_index(severity: Severity) -> usize {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
    }
}

/// Whether a finding is about a sheet: the sheet itself or a slot on it.
#[must_use]
pub fn on_sheet(location: &IssueLoc, layout: LayoutId, index: u32) -> bool {
    match location {
        IssueLoc::Sheet {
            layout: l,
            index: i,
        } => *l == layout && *i == index,
        IssueLoc::Slot {
            layout: l, sheet, ..
        } => *l == layout && *sheet == index,
        _ => false,
    }
}

/// Whether the filter lets a finding through; `text` and `steps` are its words and its path.
#[must_use]
pub fn passes(filter: &Filter, issue: &Issue, text: &str, steps: &[String]) -> bool {
    if !filter.severities[severity_index(issue.severity)] {
        return false;
    }
    if let Some((layout, index)) = filter.sheet
        && !on_sheet(&issue.location, layout, index)
    {
        return false;
    }
    if filter.sources_and_pages
        && !matches!(
            issue.location,
            IssueLoc::Source { .. } | IssueLoc::Page { .. }
        )
    {
        return false;
    }
    let query = filter.search.trim().to_lowercase();
    query.is_empty()
        || text.to_lowercase().contains(&query)
        || issue.code.as_str().to_lowercase().contains(&query)
        || steps.iter().any(|s| s.to_lowercase().contains(&query))
}

/// The kind of a place, for the grouping by place and its title.
#[must_use]
pub fn place_kind(location: &IssueLoc) -> &'static str {
    match location {
        IssueLoc::Job => "job",
        IssueLoc::Source { .. } => "source",
        IssueLoc::Page { .. } => "page",
        IssueLoc::Product { .. } => "product",
        IssueLoc::Part { .. } => "part",
        IssueLoc::Layout { .. } => "layout",
        IssueLoc::Sheet { .. } => "sheet",
        IssueLoc::Slot { .. } => "slot",
        IssueLoc::Mark { .. } => "mark",
        IssueLoc::Field { .. } => "field",
    }
}

const PLACE_ORDER: [&str; 10] = [
    "job", "source", "page", "product", "part", "layout", "sheet", "slot", "mark", "field",
];

/// A line of the list: the title of a group or a finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// The title of a group with the number of its findings: a severity, a code or a kind of
    /// place.
    Group {
        /// What the group holds.
        key: GroupKey,
        /// How many findings it holds.
        count: usize,
    },
    /// A finding, by its position in the list of the session.
    Issue(usize),
}

/// What a group holds.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GroupKey {
    /// A severity, by its rank (errors first).
    Severity(usize),
    /// A code.
    Code(IssueCode),
    /// A kind of place, by its rank in [`PLACE_ORDER`].
    Place(usize),
}

/// The lines of the list: the findings that pass, in the order of the session (most severe
/// first), under the titles of their groups.
#[must_use]
pub fn lines(issues: &[Issue], shown: &[usize], grouping: Grouping) -> Vec<Line> {
    let key = |i: usize| -> Option<GroupKey> {
        let issue = &issues[i];
        match grouping {
            Grouping::None => None,
            Grouping::Severity => Some(GroupKey::Severity(severity_index(issue.severity))),
            Grouping::Code => Some(GroupKey::Code(issue.code)),
            Grouping::Place => Some(GroupKey::Place(
                PLACE_ORDER
                    .iter()
                    .position(|k| *k == place_kind(&issue.location))
                    .unwrap_or(PLACE_ORDER.len()),
            )),
        }
    };
    if grouping == Grouping::None {
        return shown.iter().map(|i| Line::Issue(*i)).collect();
    }
    let mut groups: BTreeMap<GroupKey, Vec<usize>> = BTreeMap::new();
    for &i in shown {
        if let Some(k) = key(i) {
            groups.entry(k).or_default().push(i);
        }
    }
    let mut out = Vec::new();
    for (key, members) in groups {
        out.push(Line::Group {
            key,
            count: members.len(),
        });
        out.extend(members.into_iter().map(Line::Issue));
    }
    out
}

/// The title of a group.
#[must_use]
pub fn group_title(key: &GroupKey, texts: &Texts) -> String {
    match key {
        GroupKey::Severity(rank) => texts.get(severity_key(match rank {
            0 => Severity::Error,
            1 => Severity::Warning,
            _ => Severity::Info,
        })),
        GroupKey::Code(code) => code.as_str().to_owned(),
        GroupKey::Place(rank) => texts.get(&format!(
            "panel-issues-place-{}",
            PLACE_ORDER.get(*rank).copied().unwrap_or("field")
        )),
    }
}

// ---------------------------------------------------------------------------------------------
// "Zur Stelle" and "Beheben"
// ---------------------------------------------------------------------------------------------

/// One step of "Zur Stelle" or "Beheben"; the panel turns it into what the shell does.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Change the view of the document (`update_view`).
    View(ViewChange),
    /// Show the sheet a page is placed on (`locate_pages`).
    Locate(PageId),
    /// Open a panel or give it the focus.
    Panel(PanelId),
    /// The inspector on a tab, a section open.
    Inspector(Tab, Option<&'static str>),
    /// The inspector on the job tab with the section Layouts open.
    Layouts,
    /// The Quellen panel asks for a new file for a source.
    Relink(SourceId),
    /// The Seiten panel shows the pages no layout uses.
    UnusedPages,
    /// Run a command of the registry.
    Run(&'static str),
    /// The popover that splits the double page.
    SplitSpreads(PageId),
}

fn select(item: SelectionItem) -> Step {
    Step::View(ViewChange::Select {
        items: vec![item],
        mode: SelectMode::Replace,
    })
}

fn show(layout: LayoutId, sheet: u32, side: Side) -> Step {
    Step::View(ViewChange::Show {
        layout,
        sheet,
        side,
    })
}

/// The layout a finding is about, with the sheet and the side to show for it.
fn shown_sheet(location: &IssueLoc) -> Option<(LayoutId, u32, Side)> {
    match location {
        IssueLoc::Layout { id } => Some((*id, 0, Side::Front)),
        IssueLoc::Sheet { layout, index } => Some((*layout, *index, Side::Front)),
        IssueLoc::Slot {
            layout,
            sheet,
            slot,
        } => Some((*layout, *sheet, slot.side)),
        IssueLoc::Mark { layout, .. } => Some((*layout, 0, Side::Front)),
        IssueLoc::Field { path } => match path.target {
            EntityPath::Layout { id } | EntityPath::Mark { layout: id, .. } => {
                Some((id, 0, Side::Front))
            }
            _ => None,
        },
        _ => None,
    }
}

fn product_tab(names: &Names) -> Tab {
    if names.single_product() {
        Tab::Job
    } else {
        Tab::Product
    }
}

/// The steps for an object of the job: selected and its inspector tab in front.
fn entity_steps(target: &EntityPath, names: &Names, section: Option<&'static str>) -> Vec<Step> {
    let inspector = |tab| {
        vec![
            Step::Inspector(tab, section),
            Step::Panel(PanelId::Inspector),
        ]
    };
    match target {
        EntityPath::Job => inspector(Tab::Job),
        EntityPath::Source { id } => vec![
            select(SelectionItem::Source { id: *id }),
            Step::Panel(PanelId::Sources),
        ],
        EntityPath::Page { id } => {
            let mut steps = vec![select(SelectionItem::Page { id: *id }), Step::Locate(*id)];
            steps.extend(inspector(Tab::Page));
            steps
        }
        EntityPath::Product { id } => {
            let mut steps = vec![select(SelectionItem::Product { id: *id })];
            steps.extend(inspector(product_tab(names)));
            steps
        }
        EntityPath::Part { id } => {
            let mut steps = vec![select(SelectionItem::Part { id: *id })];
            steps.extend(inspector(Tab::Part));
            steps
        }
        EntityPath::Layout { id } => {
            let mut steps = vec![show(*id, 0, Side::Front)];
            steps.extend(inspector(Tab::Layout));
            steps
        }
        EntityPath::Mark { layout, id } => vec![
            show(*layout, 0, Side::Front),
            select(SelectionItem::Mark {
                layout: *layout,
                id: *id,
            }),
            Step::Panel(PanelId::Inspector),
        ],
    }
}

/// What "Zur Stelle" does for a place (8.4).
#[must_use]
pub fn jump(location: &IssueLoc, names: &Names) -> Vec<Step> {
    match location {
        IssueLoc::Job => entity_steps(&EntityPath::Job, names, None),
        IssueLoc::Source { id } => entity_steps(&EntityPath::Source { id: *id }, names, None),
        IssueLoc::Page { id } => entity_steps(&EntityPath::Page { id: *id }, names, None),
        IssueLoc::Product { id } => entity_steps(&EntityPath::Product { id: *id }, names, None),
        IssueLoc::Part { id } => entity_steps(&EntityPath::Part { id: *id }, names, None),
        IssueLoc::Layout { id } => entity_steps(&EntityPath::Layout { id: *id }, names, None),
        IssueLoc::Sheet { layout, index } => vec![
            show(*layout, *index, Side::Front),
            Step::Panel(PanelId::SheetStrip),
        ],
        IssueLoc::Slot {
            layout,
            sheet,
            slot,
        } => vec![
            show(*layout, *sheet, slot.side),
            select(SelectionItem::Slot {
                layout: *layout,
                sheet: *sheet,
                slot: *slot,
            }),
            Step::Inspector(Tab::Slot, None),
            Step::Panel(PanelId::Inspector),
        ],
        IssueLoc::Mark { layout, id } => entity_steps(
            &EntityPath::Mark {
                layout: *layout,
                id: *id,
            },
            names,
            None,
        ),
        IssueLoc::Field { path } => field_steps(path, names),
    }
}

/// A field: its object, the tab and the section of the field.
fn field_steps(path: &PropertyPath, names: &Names) -> Vec<Step> {
    match crate::panels::inspector::place_of(path) {
        Some((tab, section, _)) => {
            let mut steps: Vec<Step> = entity_steps(&path.target, names, Some(section))
                .into_iter()
                .filter(|step| !matches!(step, Step::Inspector(..)))
                .collect();
            // The field is on the tab that has it (a field of the sheet settings is on the
            // sheet tab, not on the layout tab).
            let tab = if tab == Tab::Product {
                product_tab(names)
            } else {
                tab
            };
            let at = steps
                .iter()
                .position(|s| matches!(s, Step::Panel(PanelId::Inspector)))
                .unwrap_or(steps.len());
            steps.insert(at, Step::Inspector(tab, Some(section)));
            if !steps.contains(&Step::Panel(PanelId::Inspector)) {
                steps.push(Step::Panel(PanelId::Inspector));
            }
            steps
        }
        None => entity_steps(&path.target, names, None),
    }
}

/// The layout steps of a fix: the sheet shown, the inspector on `tab` with `section` open.
fn layout_fix(location: &IssueLoc, tab: Tab, section: &'static str) -> Option<Vec<Step>> {
    let (layout, sheet, side) = shown_sheet(location)?;
    Some(vec![
        show(layout, sheet, side),
        Step::Inspector(tab, Some(section)),
        Step::Panel(PanelId::Inspector),
    ])
}

/// The page steps of a fix: the page selected, the inspector on its tab with `section` open.
fn page_fix(location: &IssueLoc, section: &'static str) -> Option<Vec<Step>> {
    let id = crate::panels::frame::page_of_issue(location)?;
    Some(vec![
        select(SelectionItem::Page { id }),
        Step::Inspector(Tab::Page, Some(section)),
        Step::Panel(PanelId::Inspector),
    ])
}

/// What "Beheben" does for a finding (8.5); `None` where the finding has no fix (the contents
/// of a source are never changed).
#[must_use]
pub fn fix(issue: &Issue, names: &Names) -> Option<Vec<Step>> {
    use IssueCode as C;
    let location = &issue.location;
    match issue.code {
        C::SourceMissing => {
            let id = crate::panels::frame::source_of_issue(location)?;
            Some(vec![
                select(SelectionItem::Source { id }),
                Step::Relink(id),
                Step::Panel(PanelId::Sources),
            ])
        }
        C::SourceEncrypted => {
            let id = crate::panels::frame::source_of_issue(location)?;
            Some(vec![
                select(SelectionItem::Source { id }),
                Step::Panel(PanelId::Sources),
            ])
        }
        C::PageIndexOutOfRange => {
            let id = crate::panels::frame::page_of_issue(location)?;
            Some(vec![
                select(SelectionItem::Page { id }),
                Step::Panel(PanelId::Pages),
            ])
        }
        C::SheetTooSmall | C::SlotOutsideSheet => layout_fix(location, Tab::Sheet, "sheet"),
        C::SlotOutsidePrintable => layout_fix(location, Tab::Layout, "alignment"),
        C::SlotOverlap => {
            let (layout, ..) = shown_sheet(location)?;
            let manual = names.layout.get(&layout).is_some_and(|l| l.manual);
            match (manual, location) {
                (true, IssueLoc::Slot { .. }) => {
                    let mut steps = jump(location, names);
                    for step in &mut steps {
                        if let Step::Inspector(tab, section) = step {
                            *tab = Tab::Slot;
                            *section = Some("manual");
                        }
                    }
                    Some(steps)
                }
                _ => layout_fix(location, Tab::Layout, "grid"),
            }
        }
        C::BleedMissing => page_fix(location, "bleed"),
        C::BleedClippedByNeighbor => layout_fix(location, Tab::Layout, "gutters"),
        C::PageSizeMismatch | C::Scaled => page_fix(location, "position"),
        C::GrainDirection => layout_fix(location, Tab::Sheet, "paper"),
        C::MarkOverlapsContent | C::MarkClipped => match location {
            IssueLoc::Mark { .. } => Some(jump(location, names)),
            _ => None,
        },
        C::NotGuillotineCuttable => Some(vec![Step::Panel(PanelId::CutPlan)]),
        C::SpineWidthChanged | C::SpineWidthMismatch => match location {
            IssueLoc::Product { id } => {
                let mut steps = entity_steps(&EntityPath::Product { id: *id }, names, None);
                for step in &mut steps {
                    if let Step::Inspector(_, section) = step {
                        *section = Some("binding");
                    }
                }
                Some(steps)
            }
            _ => None,
        },
        C::GangItemLeftOut => Some(vec![Step::Panel(PanelId::Gang)]),
        C::ExportIncomplete
        | C::PdfxNotLabeled
        | C::MixedOutputIntents
        | C::TransparencyForPdfx1a => Some(vec![Step::Panel(PanelId::Output)]),
        C::PresetNotEmbedded => Some(vec![Step::Run("file.save")]),
        C::PresetMissing => Some(vec![Step::Panel(PanelId::Library)]),
        C::PageInSeveralParts => {
            let id = crate::panels::frame::page_of_issue(location)?;
            Some(vec![
                select(SelectionItem::Page { id }),
                Step::Panel(PanelId::Pages),
            ])
        }
        C::PageUnused => Some(vec![Step::UnusedPages, Step::Panel(PanelId::Pages)]),
        C::SpreadsDetected => {
            let id = crate::panels::frame::page_of_issue(location)?;
            Some(vec![
                select(SelectionItem::Page { id }),
                Step::Panel(PanelId::Pages),
                Step::SplitSpreads(id),
            ])
        }
        C::MixedPageSizes => Some(vec![Step::Layouts, Step::Panel(PanelId::Inspector)]),
        C::InvalidValue | C::InvalidExpression => Some(jump(location, names)),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
