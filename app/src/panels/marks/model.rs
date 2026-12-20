// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panel "Marken" works out from the job (`docs/specs/ui/panels-domain.md` 2): the rows of
//! the list, the effective definition of each mark, and the requests every action sends. Nothing
//! here draws; the tests need no window.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};
use spork_canvas::gesture::effective_def;
use spork_model::layout::Layout;
use spork_model::library::MarkSet;
use spork_model::marks::{MarkDef, MarkDefRef, MarkInstance, MarkKind, Stacking};
use spork_model::{
    AssetId, AssetKind, AssetRef, EntityPath, Issue, IssueLoc, Job, LayoutId, MarkId, PropertyPath,
    Severity,
};
use spork_session::{Command, DocId, Label, Request, SelectionItem};

/// What the session has told of an asset a mark names.
#[derive(Clone, Debug, PartialEq)]
pub enum Found<T> {
    /// Not asked for yet, or the answer is on its way.
    Loading,
    /// The library has no asset of this id.
    Missing,
    /// The asset.
    Ready(T),
}

impl<T> Found<T> {
    /// The asset, when it is there.
    #[must_use]
    pub fn ready(&self) -> Option<&T> {
        match self {
            Found::Ready(value) => Some(value),
            _ => None,
        }
    }
}

/// Where the definitions of library marks and the mark sets come from.
pub trait Assets {
    /// The mark `id`: the copy in the job, else the library.
    fn mark(&self, id: &AssetId) -> Found<MarkDef>;
    /// The mark set `id`: the copy in the job, else the library.
    fn set(&self, id: &AssetId) -> Found<MarkSet>;
    /// Whether the job holds its own copy of the mark `id` (a copy another job does not have).
    fn is_local_mark(&self, _id: &AssetId) -> bool {
        false
    }
}

/// The assets as the panel has them: the copies in the job first, then what `get_asset`
/// answered (the state of the app).
#[allow(missing_debug_implementations, reason = "borrows the app state")]
pub struct StateAssets<'a> {
    /// The job.
    pub job: &'a Job,
    /// The app's state.
    pub state: &'a crate::session::State,
}

impl StateAssets<'_> {
    /// The reference of a mark.
    #[must_use]
    pub fn mark_ref(id: &AssetId) -> AssetRef {
        AssetRef::new(AssetKind::MarkDef, id.clone())
    }

    /// The reference of a mark set.
    #[must_use]
    pub fn set_ref(id: &AssetId) -> AssetRef {
        AssetRef::new(AssetKind::MarkSet, id.clone())
    }
}

impl Assets for StateAssets<'_> {
    fn mark(&self, id: &AssetId) -> Found<MarkDef> {
        if let Some(copy) = self.job.overrides.mark_defs.get(id) {
            return Found::Ready(copy.clone());
        }
        match self.state.asset(&Self::mark_ref(id)) {
            None => Found::Loading,
            Some(Some((spork_model::Asset::MarkDef(def), _))) => Found::Ready((**def).clone()),
            Some(_) => Found::Missing,
        }
    }

    fn is_local_mark(&self, id: &AssetId) -> bool {
        self.job.overrides.mark_defs.contains_key(id)
    }

    fn set(&self, id: &AssetId) -> Found<MarkSet> {
        if let Some(copy) = self.job.overrides.mark_sets.get(id) {
            return Found::Ready(copy.clone());
        }
        match self.state.asset(&Self::set_ref(id)) {
            None => Found::Loading,
            Some(Some((spork_model::Asset::MarkSet(set), _))) => Found::Ready(set.clone()),
            Some(_) => Found::Missing,
        }
    }
}

/// The group of the list a mark stands in: above or below the page content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    /// Above the page content.
    Above,
    /// Below the page content.
    Below,
}

impl Group {
    /// The stacking of the model.
    #[must_use]
    pub fn stacking(self) -> Stacking {
        match self {
            Group::Above => Stacking::Above,
            Group::Below => Stacking::Below,
        }
    }

    /// The group of a stacking.
    #[must_use]
    pub fn of(stacking: Stacking) -> Self {
        match stacking {
            Stacking::Above => Group::Above,
            Stacking::Below => Group::Below,
        }
    }

    /// The word in the definition (`above`, `below`).
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Group::Above => "above",
            Group::Below => "below",
        }
    }
}

/// Something in the list that can be current or selected.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Node {
    /// A mark set of the job.
    Set(AssetId),
    /// A mark of a set, by its place in the set.
    SetMark(AssetId, usize),
    /// The heading of a group.
    Heading(Group),
    /// A mark of the layout.
    Mark(MarkId),
}

/// The Fluent id of the name of a kind of mark (`mark-kind-…`).
#[must_use]
pub fn kind_slug(kind: &MarkKind) -> &'static str {
    match kind {
        MarkKind::Crop { .. } => "crop",
        MarkKind::Bleed { .. } => "bleed",
        MarkKind::Fold { .. } => "fold",
        MarkKind::Collating { .. } => "collating",
        MarkKind::Registration { .. } => "registration",
        MarkKind::CenterMark { .. } => "center",
        MarkKind::SideLay { .. } => "side_lay",
        MarkKind::Gripper { .. } => "gripper",
        MarkKind::ColorBar { .. } => "color_bar",
        MarkKind::Text { .. } => "text",
        MarkKind::Numbering { .. } => "numbering",
        MarkKind::Barcode { .. } => "barcode",
        MarkKind::Shape { .. } => "shape",
        MarkKind::Image { .. } => "image",
        MarkKind::PdfMark { .. } => "pdf",
        MarkKind::CutterRegistration { .. } => "cutter_registration",
    }
}

/// A mark of the layout as a row.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkRow {
    /// The instance.
    pub id: MarkId,
    /// Switched on.
    pub enabled: bool,
    /// The effective name; a name that is a Fluent id (`mark-kind-text`, the defaults of the
    /// inline marks) is for the view to translate. Empty while the definition is loading.
    pub name: String,
    /// The kind, as [`kind_slug`]; `None` while the definition is not there.
    pub kind: Option<&'static str>,
    /// The mark of the library the instance points to.
    pub library: Option<AssetId>,
    /// The instance changes the definition (`overrides` is not empty).
    pub edited: bool,
    /// How many findings name the mark, and the worst of them.
    pub findings: (u32, Option<Severity>),
    /// A placement on the active sheet differs from piece to piece.
    pub variable: bool,
    /// The mark of the library the instance names is not there.
    pub missing: Option<String>,
    /// The definition is still on its way.
    pub loading: bool,
    /// The group the effective definition puts it in.
    pub group: Group,
}

/// A mark set of the job as a row.
#[derive(Clone, Debug, PartialEq)]
pub struct SetRow {
    /// The set.
    pub id: AssetId,
    /// Its name; the id while it is loading or missing.
    pub name: String,
    /// How many marks it has; `None` while it is loading.
    pub marks: Option<usize>,
    /// The library has no set of this id.
    pub missing: bool,
    /// Its marks are shown.
    pub open: bool,
}

/// A mark of a set as a row (read only).
#[derive(Clone, Debug, PartialEq)]
pub struct SetMarkRow {
    /// The set.
    pub set: AssetId,
    /// Its place in the set.
    pub index: usize,
    /// The name of the mark.
    pub name: String,
    /// The kind; `None` while it is loading.
    pub kind: Option<&'static str>,
    /// The mark points to the library.
    pub library: bool,
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// A mark set.
    Set(SetRow),
    /// A mark of a set.
    SetMark(SetMarkRow),
    /// The heading of a group, with the number of marks in it.
    Heading(Group, usize),
    /// A mark of the layout.
    Mark(MarkRow),
}

impl Row {
    /// The node the row stands for.
    #[must_use]
    pub fn node(&self) -> Node {
        match self {
            Row::Set(row) => Node::Set(row.id.clone()),
            Row::SetMark(row) => Node::SetMark(row.set.clone(), row.index),
            Row::Heading(group, _) => Node::Heading(*group),
            Row::Mark(row) => Node::Mark(row.id),
        }
    }

    /// The depth of the row in the tree.
    #[must_use]
    pub fn depth(&self) -> usize {
        match self {
            Row::SetMark(_) | Row::Mark(_) => 1,
            _ => 0,
        }
    }

    /// Whether the row opens and closes (a set), and whether it is open.
    #[must_use]
    pub fn open(&self) -> Option<bool> {
        match self {
            Row::Set(row) => Some(row.open),
            _ => None,
        }
    }
}

/// What the rows are made from.
#[allow(missing_debug_implementations, reason = "borrows the app state")]
pub struct Input<'a> {
    /// The layout.
    pub layout: &'a Layout,
    /// The mark sets of the job.
    pub sets: &'a [AssetId],
    /// The assets.
    pub assets: &'a dyn Assets,
    /// The findings of the job.
    pub issues: &'a [Issue],
    /// The marks with a placement on the active sheet that differs from piece to piece.
    pub variable: &'a BTreeSet<MarkId>,
}

/// The instance `inst` with its definition worked out.
#[must_use]
pub fn resolve(inst: &MarkInstance, assets: &dyn Assets) -> Found<MarkDef> {
    let base = match &inst.def {
        MarkDefRef::Inline { def } => Found::Ready((**def).clone()),
        MarkDefRef::Library { id } => assets.mark(id),
    };
    match base {
        Found::Ready(def) => Found::Ready(effective_def(&def, &inst.overrides)),
        Found::Loading => Found::Loading,
        Found::Missing => Found::Missing,
    }
}

/// The mark of the library an instance points to.
#[must_use]
pub fn library_of(inst: &MarkInstance) -> Option<&AssetId> {
    match &inst.def {
        MarkDefRef::Library { id } => Some(id),
        MarkDefRef::Inline { .. } => None,
    }
}

/// The findings about a mark: how many, and the worst.
fn findings_of(issues: &[Issue], layout: LayoutId, id: MarkId) -> (u32, Option<Severity>) {
    let mut count = 0;
    let mut worst: Option<Severity> = None;
    for issue in issues {
        let about = match &issue.location {
            IssueLoc::Mark {
                layout: l,
                id: mark,
            } => *l == layout && *mark == id,
            IssueLoc::Field {
                path:
                    PropertyPath {
                        target:
                            EntityPath::Mark {
                                layout: l,
                                id: mark,
                            },
                        ..
                    },
            } => *l == layout && *mark == id,
            _ => false,
        };
        if about {
            count += 1;
            worst = worst.max(Some(issue.severity));
        }
    }
    (count, worst)
}

/// The row of one instance.
#[must_use]
pub fn mark_row(input: &Input<'_>, inst: &MarkInstance) -> MarkRow {
    let found = resolve(inst, input.assets);
    let (name, kind, group, missing, loading) = match &found {
        Found::Ready(def) => (
            def.name.clone(),
            Some(kind_slug(&def.kind)),
            Group::of(def.stacking),
            None,
            false,
        ),
        Found::Loading => (String::new(), None, Group::Above, None, true),
        Found::Missing => (
            String::new(),
            None,
            Group::Above,
            library_of(inst).map(|id| id.as_str().to_owned()),
            false,
        ),
    };
    MarkRow {
        id: inst.id,
        enabled: inst.enabled,
        name,
        kind,
        library: library_of(inst).cloned(),
        edited: !inst.overrides.is_empty(),
        findings: findings_of(input.issues, input.layout.id, inst.id),
        variable: input.variable.contains(&inst.id),
        missing,
        loading,
        group,
    }
}

/// The rows of the list: the sets (a set open shows its marks), then the marks above the page
/// content and those below it, each in the order of the layout.
#[must_use]
pub fn rows(input: &Input<'_>, is_open: &dyn Fn(&AssetId) -> bool) -> Vec<Row> {
    let mut out = Vec::new();
    for id in input.sets {
        let found = input.assets.set(id);
        let open = is_open(id);
        let (name, marks, missing) = match &found {
            Found::Ready(set) => (set.name.clone(), Some(set.marks.len()), false),
            Found::Loading => (id.as_str().to_owned(), None, false),
            Found::Missing => (id.as_str().to_owned(), None, true),
        };
        out.push(Row::Set(SetRow {
            id: id.clone(),
            name,
            marks,
            missing,
            open,
        }));
        if let (true, Some(set)) = (open, found.ready()) {
            for (index, reference) in set.marks.iter().enumerate() {
                out.push(Row::SetMark(set_mark_row(input, id, index, reference)));
            }
        }
    }
    let marks: Vec<MarkRow> = input
        .layout
        .marks
        .iter()
        .map(|inst| mark_row(input, inst))
        .collect();
    for group in [Group::Above, Group::Below] {
        let members: Vec<&MarkRow> = marks.iter().filter(|m| m.group == group).collect();
        out.push(Row::Heading(group, members.len()));
        out.extend(members.into_iter().map(|m| Row::Mark(m.clone())));
    }
    out
}

fn set_mark_row(
    input: &Input<'_>,
    set: &AssetId,
    index: usize,
    reference: &MarkDefRef,
) -> SetMarkRow {
    let (name, kind, library) = match reference {
        MarkDefRef::Inline { def } => (def.name.clone(), Some(kind_slug(&def.kind)), false),
        MarkDefRef::Library { id } => match input.assets.mark(id) {
            Found::Ready(def) => (def.name.clone(), Some(kind_slug(&def.kind)), true),
            Found::Loading | Found::Missing => (id.as_str().to_owned(), None, true),
        },
    };
    SetMarkRow {
        set: set.clone(),
        index,
        name,
        kind,
        library,
    }
}

/// The place of `node` among the rows.
#[must_use]
pub fn position(rows: &[Row], node: &Node) -> Option<usize> {
    rows.iter().position(|row| &row.node() == node)
}

/// The marks of the layout among the rows, in the order they are listed.
#[must_use]
pub fn listed_marks(rows: &[Row]) -> Vec<MarkId> {
    rows.iter()
        .filter_map(|row| match row {
            Row::Mark(mark) => Some(mark.id),
            _ => None,
        })
        .collect()
}

/// The marks of `layout` that are selected, in the order of the selection.
#[must_use]
pub fn selected_marks(selection: &[SelectionItem], layout: LayoutId) -> Vec<MarkId> {
    selection
        .iter()
        .filter_map(|item| match item {
            SelectionItem::Mark { layout: l, id } if *l == layout => Some(*id),
            _ => None,
        })
        .collect()
}

/// The marks from the first to the second (both listed), for a click with `Shift`.
#[must_use]
pub fn range(rows: &[Row], from: MarkId, to: MarkId) -> Vec<MarkId> {
    let listed = listed_marks(rows);
    let (Some(a), Some(b)) = (
        listed.iter().position(|m| *m == from),
        listed.iter().position(|m| *m == to),
    ) else {
        return vec![to];
    };
    listed[a.min(b)..=a.max(b)].to_vec()
}

// --- what actions send -----------------------------------------------------------------------

/// A step of the history: the commands as one request, or a transaction with `label` for
/// several (or for one, when the label is given: the standard text of a command would be
/// unreadable, `panels-domain.md` 1.3).
#[must_use]
pub fn step(
    doc: DocId,
    label: Option<Label>,
    commands: Vec<(Command, Option<u64>)>,
    force_transaction: bool,
) -> Vec<Request> {
    if commands.len() == 1 && !force_transaction {
        let (command, if_revision) = commands.into_iter().next().expect("one command");
        return vec![Request::Dispatch {
            doc,
            command,
            if_revision,
        }];
    }
    // The revision guards the start of the step: inside a transaction every command bumps the
    // revision, so a guard on the later ones would fail them as stale and leave half a step.
    let guard = commands.iter().find_map(|(_, revision)| *revision);
    let mut requests = vec![Request::BeginTx {
        doc,
        label,
        if_revision: guard,
    }];
    requests.extend(commands.into_iter().map(|(command, _)| Request::Dispatch {
        doc,
        command,
        if_revision: None,
    }));
    requests.push(Request::CommitTx { doc });
    requests
}

fn mark_path(layout: LayoutId, id: MarkId, pointer: &str) -> PropertyPath {
    PropertyPath {
        target: EntityPath::Mark { layout, id },
        pointer: pointer.to_owned(),
    }
}

fn set_mark(layout: LayoutId, id: MarkId, pointer: &str, value: Value) -> Command {
    Command::SetProperty {
        path: mark_path(layout, id, pointer),
        value,
    }
}

/// `/enabled` of the marks, all to `on`: the check box and `Space`.
#[must_use]
pub fn enable(
    doc: DocId,
    layout: LayoutId,
    marks: &[MarkId],
    on: bool,
    revision: u64,
) -> Vec<Request> {
    let commands = marks
        .iter()
        .map(|id| {
            (
                set_mark(layout, *id, "/enabled", Value::Bool(on)),
                Some(revision),
            )
        })
        .collect();
    step(doc, None, commands, false)
}

fn instances_value(order: &[MarkInstance]) -> Value {
    serde_json::to_value(order).unwrap_or(Value::Null)
}

/// `/marks` of the layout with the instances in `order` (ids of the layout).
fn order_command(layout: &Layout, order: &[MarkId]) -> Option<Command> {
    let instances: Vec<MarkInstance> = order
        .iter()
        .map(|id| layout.marks.iter().find(|m| m.id == *id).cloned())
        .collect::<Option<_>>()?;
    Some(Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Layout { id: layout.id },
            pointer: "/marks".to_owned(),
        },
        value: instances_value(&instances),
    })
}

/// The order of the marks of the layout after the marks in `moving` moved one place up or down
/// inside their group (a mark swaps places with the next one of the same group); `None` when
/// nothing moves.
#[must_use]
pub fn moved(
    layout: &Layout,
    group_of: &dyn Fn(MarkId) -> Group,
    moving: &[MarkId],
    up: bool,
) -> Option<Vec<MarkId>> {
    let mut order: Vec<MarkId> = layout.marks.iter().map(|m| m.id).collect();
    let before = order.clone();
    let mut sequence: Vec<usize> = (0..order.len())
        .filter(|at| moving.contains(&order[*at]))
        .collect();
    if !up {
        sequence.reverse();
    }
    // A block that is already at the end stays; the marks behind it do not jump over it.
    let mut blocked: BTreeSet<usize> = BTreeSet::new();
    for at in sequence {
        let group = group_of(order[at]);
        let same = |i: &usize| group_of(order[*i]) == group;
        let neighbour = if up {
            (0..at).rev().find(same)
        } else {
            (at + 1..order.len()).find(same)
        };
        match neighbour {
            Some(other) if !blocked.contains(&other) => {
                order.swap(at, other);
                blocked.insert(other);
            }
            _ => {
                blocked.insert(at);
            }
        }
    }
    (order != before).then_some(order)
}

/// The commands of "move up" and "move down": one transaction `history-reorder-marks`.
#[must_use]
pub fn reorder(doc: DocId, layout: &Layout, order: &[MarkId], revision: u64) -> Vec<Request> {
    let Some(command) = order_command(layout, order) else {
        return Vec::new();
    };
    step(
        doc,
        Some(Label::new("history-reorder-marks")),
        vec![(command, Some(revision))],
        true,
    )
}

/// How the definition of an instance is changed so that it stands in `group`: a mark of the
/// library through the patch (`/overrides`, the whole patch with `stacking`), a mark inside the
/// job at its own field.
#[must_use]
pub fn stacking_command(layout: LayoutId, inst: &MarkInstance, group: Group) -> Command {
    match &inst.def {
        MarkDefRef::Library { .. } => {
            let mut patch = inst.overrides.clone();
            patch.insert("stacking".to_owned(), json!(group.word()));
            set_mark(layout, inst.id, "/overrides", Value::Object(patch))
        }
        MarkDefRef::Inline { .. } => {
            set_mark(layout, inst.id, "/def/def/stacking", json!(group.word()))
        }
    }
}

/// The marks in `marks` put in `group` (`marks.stacking.above` and `.below`). The text of the
/// history is the one of the command (`history-set-property`).
#[must_use]
pub fn restack(
    doc: DocId,
    layout: &Layout,
    marks: &[MarkId],
    group: Group,
    revision: u64,
) -> Vec<Request> {
    let commands = marks
        .iter()
        .filter_map(|id| layout.marks.iter().find(|m| m.id == *id))
        .map(|inst| (stacking_command(layout.id, inst, group), Some(revision)))
        .collect();
    step(doc, None, commands, false)
}

/// A mark dropped on a row: it goes before or after `target` and takes the group of the row.
/// One transaction `history-reorder-marks`: the group first when it changes, then `/marks`.
#[must_use]
pub fn dropped(
    doc: DocId,
    layout: &Layout,
    group_of: &dyn Fn(MarkId) -> Group,
    mark: MarkId,
    target: MarkId,
    after: bool,
    revision: u64,
) -> Vec<Request> {
    if mark == target {
        return Vec::new();
    }
    let mut order: Vec<MarkId> = layout.marks.iter().map(|m| m.id).collect();
    let Some(from) = order.iter().position(|m| *m == mark) else {
        return Vec::new();
    };
    order.remove(from);
    let Some(to) = order.iter().position(|m| *m == target) else {
        return Vec::new();
    };
    order.insert(if after { to + 1 } else { to }, mark);
    let mut commands = Vec::new();
    // The order is written after the group, and carries the instance as the group command
    // leaves it: `/marks` replaces the instances, so it must not undo the first command.
    let mut next = layout.clone();
    let group = group_of(target);
    if group_of(mark) != group
        && let Some(inst) = layout.marks.iter().find(|m| m.id == mark)
    {
        commands.push((stacking_command(layout.id, inst, group), Some(revision)));
        if let Some(changed) = next.marks.iter_mut().find(|m| m.id == mark) {
            apply_stacking(changed, group);
        }
    }
    let Some(command) = order_command(&next, &order) else {
        return Vec::new();
    };
    commands.push((command, Some(revision)));
    step(
        doc,
        Some(Label::new("history-reorder-marks")),
        commands,
        true,
    )
}

/// A mark dropped on the heading of a group: it goes to the end of the group (behind its last
/// mark, or, for a group without other marks, to the end of the layout) and takes the group. With
/// no other mark in the layout only the group changes.
#[must_use]
pub fn dropped_on_heading(
    doc: DocId,
    layout: &Layout,
    group_of: &dyn Fn(MarkId) -> Group,
    mark: MarkId,
    group: Group,
    revision: u64,
) -> Vec<Request> {
    let others = || layout.marks.iter().map(|m| m.id).filter(|id| *id != mark);
    let Some(target) = others()
        .rfind(|id| group_of(*id) == group)
        .or_else(|| others().next_back())
    else {
        if group_of(mark) == group {
            return Vec::new();
        }
        return restack(doc, layout, &[mark], group, revision);
    };
    let of = |id: MarkId| if id == target { group } else { group_of(id) };
    dropped(doc, layout, &of, mark, target, true, revision)
}

/// The instance as the group command leaves it.
fn apply_stacking(inst: &mut MarkInstance, group: Group) {
    match &mut inst.def {
        MarkDefRef::Library { .. } => {
            inst.overrides
                .insert("stacking".to_owned(), json!(group.word()));
        }
        MarkDefRef::Inline { def } => def.stacking = group.stacking(),
    }
}

/// The effective definition as the mark of its own: "Von Bibliothek lösen". One transaction
/// `history-detach-mark`: `/def` becomes the inline definition, `/overrides` becomes empty.
#[must_use]
pub fn detach(
    doc: DocId,
    layout: LayoutId,
    inst: &MarkInstance,
    effective: &MarkDef,
    revision: u64,
) -> Vec<Request> {
    let def = json!({ "kind": "inline", "def": effective });
    step(
        doc,
        Some(Label::new("history-detach-mark").arg("name", &effective.name)),
        vec![
            (set_mark(layout, inst.id, "/def", def), Some(revision)),
            (
                set_mark(layout, inst.id, "/overrides", Value::Object(Map::new())),
                None,
            ),
        ],
        true,
    )
}

/// The instance points to the library mark `id` again, with no changes (after "Marke in der
/// Bibliothek speichern"): one transaction `history-link-mark`.
#[must_use]
pub fn link(
    doc: DocId,
    layout: LayoutId,
    mark: MarkId,
    id: &AssetId,
    name: &str,
    revision: u64,
) -> Vec<Request> {
    step(
        doc,
        Some(Label::new("history-link-mark").arg("name", name)),
        vec![
            (
                set_mark(layout, mark, "/def", json!({ "kind": "library", "id": id })),
                Some(revision),
            ),
            (
                set_mark(layout, mark, "/overrides", Value::Object(Map::new())),
                None,
            ),
        ],
        true,
    )
}

/// A new instance of `def`: a fresh id, on, no changes, piece 1.
#[must_use]
pub fn instance(def: MarkDefRef) -> MarkInstance {
    MarkInstance {
        id: MarkId(uuid::Uuid::now_v7()),
        def,
        enabled: true,
        overrides: Map::new(),
        piece: 1,
    }
}

/// The requests that add `defs` to the layout and select what was added (`marks.add.<kind>`):
/// one `add_mark`, or, for several, one transaction `history-add-marks`.
#[must_use]
pub fn add(doc: DocId, layout: LayoutId, defs: Vec<MarkDefRef>) -> Vec<Request> {
    let marks: Vec<MarkInstance> = defs.into_iter().map(instance).collect();
    let selection = Request::UpdateView {
        doc,
        change: spork_session::ViewChange::Select {
            items: marks
                .iter()
                .map(|m| SelectionItem::Mark { layout, id: m.id })
                .collect(),
            mode: spork_session::SelectMode::Replace,
        },
    };
    let label = Label::new("history-add-marks").arg("count", marks.len());
    let commands: Vec<(Command, Option<u64>)> = marks
        .into_iter()
        .map(|mark| (Command::AddMark { layout, mark }, None))
        .collect();
    let several = commands.len() > 1;
    let mut requests = step(doc, several.then_some(label), commands, false);
    requests.push(selection);
    requests
}

/// A copy of each mark, behind its original, in one transaction `history-add-marks`.
#[must_use]
pub fn duplicate(
    doc: DocId,
    layout: &Layout,
    marks: &[MarkId],
    revision: u64,
) -> (Vec<Request>, Vec<MarkId>) {
    let mut commands = Vec::new();
    let mut order: Vec<MarkId> = layout.marks.iter().map(|m| m.id).collect();
    let mut next = layout.clone();
    let mut made = Vec::new();
    for id in marks {
        let Some(original) = layout.marks.iter().find(|m| m.id == *id) else {
            continue;
        };
        let mut copy = original.clone();
        copy.id = MarkId(uuid::Uuid::now_v7());
        made.push(copy.id);
        let at = order
            .iter()
            .position(|m| m == id)
            .map_or(order.len(), |p| p + 1);
        // Behind the last copy of the same original, so several keep their order.
        order.insert(at, copy.id);
        next.marks.push(copy.clone());
        commands.push((
            Command::AddMark {
                layout: layout.id,
                mark: copy,
            },
            Some(revision),
        ));
    }
    if commands.is_empty() {
        return (Vec::new(), made);
    }
    if let Some(command) = order_command(&next, &order) {
        commands.push((command, None));
    }
    let label = Label::new("history-add-marks").arg("count", made.len());
    (step(doc, Some(label), commands, true), made)
}

/// The marks removed, one transaction `history-remove-mark` when there are several.
#[must_use]
pub fn delete(doc: DocId, layout: LayoutId, marks: &[MarkId], revision: u64) -> Vec<Request> {
    let commands = marks
        .iter()
        .map(|id| (Command::RemoveMark { layout, id: *id }, Some(revision)))
        .collect();
    step(
        doc,
        (marks.len() > 1).then(|| Label::new("history-remove-mark")),
        commands,
        false,
    )
}

fn set_job(pointer: &str, value: Value) -> Command {
    Command::SetProperty {
        path: PropertyPath {
            target: EntityPath::Job,
            pointer: pointer.to_owned(),
        },
        value,
    }
}

/// The mark set appended to the sets of the job (`marks.apply_set`); nothing when it is there.
#[must_use]
pub fn apply_set(doc: DocId, sets: &[AssetId], id: &AssetId, revision: u64) -> Vec<Request> {
    if sets.contains(id) {
        return Vec::new();
    }
    let mut next: Vec<&AssetId> = sets.iter().collect();
    next.push(id);
    step(
        doc,
        None,
        vec![(set_job("/mark_sets", json!(next)), Some(revision))],
        false,
    )
}

/// The sets of the job without `id`.
fn without(sets: &[AssetId], id: &AssetId) -> Value {
    json!(sets.iter().filter(|s| *s != id).collect::<Vec<_>>())
}

/// The set taken out of the job: `history-remove-mark-set`.
#[must_use]
pub fn remove_set(
    doc: DocId,
    sets: &[AssetId],
    id: &AssetId,
    name: &str,
    revision: u64,
) -> Vec<Request> {
    step(
        doc,
        Some(Label::new("history-remove-mark-set").arg("name", name)),
        vec![(set_job("/mark_sets", without(sets, id)), Some(revision))],
        true,
    )
}

/// The sets that go with `id` when it is unpacked: the engine draws the marks of the sets in the
/// order of the job and all of them before the marks of a layout, so `id` can only leave the job
/// without changing the order of the output when every set after it leaves as well.
#[must_use]
pub fn unpacked_with(sets: &[AssetId], id: &AssetId) -> Vec<AssetId> {
    sets.iter()
        .skip_while(|s| *s != id)
        .skip(1)
        .cloned()
        .collect()
}

/// `set` and the sets that follow it in the job (`later`, in the order of the job; sets the
/// library does not have are not in it) in every layout, in front of the own marks, and taken out
/// of the job: one transaction `history-unpack-mark-set`. Every layout draws what it drew before:
/// the marks of the sets come first, in the order of the job, then the own marks.
#[must_use]
pub fn unpack_set(
    doc: DocId,
    layouts: &[&Layout],
    set: &MarkSet,
    later: &[&MarkSet],
    sets: &[AssetId],
    revision: u64,
) -> Vec<Request> {
    let unpacked: Vec<&MarkSet> = std::iter::once(set).chain(later.iter().copied()).collect();
    let mut commands: Vec<(Command, Option<u64>)> = Vec::new();
    for layout in layouts {
        let made: Vec<MarkInstance> = unpacked
            .iter()
            .flat_map(|s| s.marks.iter().cloned())
            .map(instance)
            .collect();
        for mark in &made {
            commands.push((
                Command::AddMark {
                    layout: layout.id,
                    mark: mark.clone(),
                },
                None,
            ));
        }
        if !made.is_empty() && !layout.marks.is_empty() {
            let mut next = (*layout).clone();
            next.marks.extend(made.iter().cloned());
            let order: Vec<MarkId> = made
                .iter()
                .map(|m| m.id)
                .chain(layout.marks.iter().map(|m| m.id))
                .collect();
            if let Some(command) = order_command(&next, &order) {
                commands.push((command, None));
            }
        }
    }
    let left: Vec<AssetId> = sets
        .iter()
        .filter(|s| !unpacked.iter().any(|u| u.id == **s))
        .cloned()
        .collect();
    commands.push((set_job("/mark_sets", json!(left)), None));
    if let Some(first) = commands.first_mut() {
        first.1 = Some(revision);
    }
    step(
        doc,
        Some(Label::new("history-unpack-mark-set").arg("name", &set.name)),
        commands,
        true,
    )
}

/// The marks a new set is made of: the selected marks, else all of the layout. A mark of the
/// library with a patch, or one the job holds its own copy of, is saved as the definition inside
/// the set (with the patch merged in), so that the set draws the same in another job.
#[must_use]
pub fn set_marks(
    layout: &Layout,
    chosen: &[MarkId],
    assets: &dyn Assets,
) -> Option<Vec<MarkDefRef>> {
    let mut out = Vec::new();
    for inst in &layout.marks {
        if !chosen.is_empty() && !chosen.contains(&inst.id) {
            continue;
        }
        out.push(match (&inst.def, inst.overrides.is_empty()) {
            (MarkDefRef::Library { id }, true) if !assets.is_local_mark(id) => {
                MarkDefRef::Library { id: id.clone() }
            }
            _ => MarkDefRef::Inline {
                def: Box::new(resolve(inst, assets).ready()?.clone()),
            },
        });
    }
    Some(out)
}

/// The suggestion for the id of a saved mark or set: `user.<kind>.<name>` with the name in the
/// characters an id allows.
#[must_use]
pub fn suggested_id(prefix: &str, name: &str) -> String {
    let mut slug = String::new();
    for c in name.replace('ß', "ss").chars().flat_map(char::to_lowercase) {
        let c = match c {
            'ä' => 'a',
            'ö' => 'o',
            'ü' => 'u',
            'ß' => 's',
            c if c.is_ascii_lowercase() || c.is_ascii_digit() => c,
            _ => '-',
        };
        if c == '-' && (slug.is_empty() || slug.ends_with('-')) {
            continue;
        }
        slug.push(c);
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        format!("user.{prefix}")
    } else {
        format!("user.{prefix}.{slug}")
    }
}

/// The marks of the placed marks of a sheet that differ from piece to piece, by instance.
#[must_use]
pub fn variable_marks(sheet: &spork_model::ImposedSheet) -> BTreeSet<MarkId> {
    let mut out = BTreeSet::new();
    for surface in std::iter::once(&sheet.front).chain(sheet.back.iter()) {
        for placed in &surface.marks {
            if placed.variable
                && let spork_model::imposed::MarkOrigin::Instance { id, .. } = &placed.origin
            {
                out.insert(*id);
            }
        }
    }
    out
}

/// The first placement of a mark on the sheet: the side and the box of it.
#[must_use]
pub fn first_placement(
    sheet: &spork_model::ImposedSheet,
    id: MarkId,
) -> Option<(spork_geom::Side, spork_geom::Rect)> {
    let sides = [
        (spork_geom::Side::Front, Some(&sheet.front)),
        (spork_geom::Side::Back, sheet.back.as_ref()),
    ];
    for (side, surface) in sides {
        let Some(surface) = surface else { continue };
        for placed in &surface.marks {
            if matches!(
                &placed.origin,
                spork_model::imposed::MarkOrigin::Instance { id: i, .. } if *i == id
            ) && let Some(bounds) = placed.bounds
            {
                return Some((side, bounds));
            }
        }
    }
    None
}

/// The marks of the sets, by the id of the set, as the panel counts them.
#[must_use]
pub fn set_sizes(sets: &[AssetId], assets: &dyn Assets) -> BTreeMap<AssetId, usize> {
    sets.iter()
        .filter_map(|id| Some((id.clone(), assets.set(id).ready()?.marks.len())))
        .collect()
}

/// The names of the sets after `id` in the list that are unpacked with it.
#[must_use]
pub fn later_set_names(rows: &[Row], id: &AssetId) -> Vec<String> {
    rows.iter()
        .filter_map(|row| match row {
            Row::Set(set) if !set.missing => Some(set),
            _ => None,
        })
        .skip_while(|set| set.id != *id)
        .skip(1)
        .map(|set| set.name.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_suggested_id_keeps_to_the_characters_an_id_allows() {
        assert_eq!(
            suggested_id("markset", "Größe: Ärger – Übung"),
            "user.markset.grosse-arger-ubung"
        );
        assert_eq!(suggested_id("mark", "  "), "user.mark");
        assert_eq!(suggested_id("mark", "Passkreuz 2"), "user.mark.passkreuz-2");
    }
}
