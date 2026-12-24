// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panel Ausgabe computes without drawing (`docs/specs/ui/panels-domain.md` 11): the
//! "(geändert)" marker against the profile, the profile transaction, the writes of the fields
//! and the default file names of the data exports.

use serde_json::{Value, json};
use spork_model::library::OutputProfile;
use spork_model::output::{ExportSettings, OutputSettings};
use spork_model::{EntityPath, Job, PropertyPath};
use spork_session::{Command, DocId, Label, Request};

/// The history text of the profile choice and of "Auf Preset zurücksetzen" (11.4).
pub const LABEL_APPLY: &str = "history-apply-output-profile";

/// The `set_property` of the job pointer `pointer` with the standard history text.
#[must_use]
pub fn set(doc: DocId, pointer: &str, value: Value) -> Request {
    dispatch(doc, pointer, value)
}

fn dispatch(doc: DocId, pointer: &str, value: Value) -> Request {
    Request::Dispatch {
        doc,
        command: Command::SetProperty {
            path: PropertyPath {
                target: EntityPath::Job,
                pointer: pointer.to_owned(),
            },
            value,
        },
        if_revision: None,
    }
}

/// The settings as JSON without the profile reference, to compare them with a profile.
fn without_profile(output: &OutputSettings) -> Value {
    let mut output = output.clone();
    output.profile = None;
    serde_json::to_value(output).unwrap_or(Value::Null)
}

/// Whether `/output` (without `profile`) or `/exports` differ from the profile (11.3, 1).
#[must_use]
pub fn changed(job: &Job, profile: &OutputProfile) -> bool {
    without_profile(&job.output) != without_profile(&profile.output)
        || serde_json::to_value(&job.exports).ok() != serde_json::to_value(&profile.exports).ok()
}

/// The transaction of `apply_profile` (11.4): `/output` takes the profile's settings with its id,
/// then `/exports` its exports, as one step `history-apply-output-profile`.
#[must_use]
pub fn apply_profile(doc: DocId, profile: &OutputProfile, revision: u64) -> Vec<Request> {
    let mut output = profile.output.clone();
    output.profile = Some(profile.id.clone());
    vec![
        Request::BeginTx {
            doc,
            label: Some(Label::new(LABEL_APPLY).arg("name", &profile.name)),
            if_revision: Some(revision),
        },
        dispatch(
            doc,
            "/output",
            serde_json::to_value(output).unwrap_or(Value::Null),
        ),
        dispatch(
            doc,
            "/exports",
            serde_json::to_value(&profile.exports).unwrap_or(json!({})),
        ),
        Request::CommitTx { doc },
    ]
}

/// The profile `id` with the settings of `job`, for "Als Preset speichern…" and "Preset
/// aktualisieren" (11.4).
#[must_use]
pub fn profile_of(job: &Job, id: spork_model::AssetId, name: &str) -> OutputProfile {
    let mut output = job.output.clone();
    output.profile = None;
    OutputProfile {
        id,
        name: name.to_owned(),
        output,
        exports: job.exports.clone(),
    }
}

/// The kinds of data export of section 4 (CIP3 PPF and the other formats go through "Datei ›
/// Daten exportieren" until PD12) and their pointers under `/exports`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportKind {
    /// JDF or XJDF.
    Jdf,
    /// Cut data (a layer of the output PDF, DXF, SVG).
    CutData,
    /// The job report.
    Report,
}

impl ExportKind {
    /// All kinds in the order of the section.
    pub const ALL: [Self; 3] = [Self::Jdf, Self::CutData, Self::Report];

    /// The field of `ExportSettings`.
    #[must_use]
    pub const fn field(self) -> &'static str {
        match self {
            Self::Jdf => "jdf",
            Self::CutData => "cut_data",
            Self::Report => "report",
        }
    }

    /// The pointer of the kind.
    #[must_use]
    pub fn pointer(self) -> String {
        format!("/exports/{}", self.field())
    }

    /// Whether the kind is switched on.
    #[must_use]
    pub const fn is_on(self, exports: &ExportSettings) -> bool {
        match self {
            Self::Jdf => exports.jdf.is_some(),
            Self::CutData => exports.cut_data.is_some(),
            Self::Report => exports.report.is_some(),
        }
    }

    /// The value written when the kind is switched on: the default version or format with a
    /// file name after the job name.
    #[must_use]
    pub fn default_value(self) -> Value {
        match self {
            Self::Jdf => json!({ "version": "xjdf22", "file_name": "{job.name}.xjdf" }),
            Self::CutData => json!({ "format": "pdf_layer", "file_name": "{job.name}-cut.dxf" }),
            Self::Report => json!({ "file_name": "{job.name}-report.pdf" }),
        }
    }
}

/// The file extension that fits a JDF version or a cut data format, for a file name that still
/// carries the default extension of another one.
#[must_use]
pub fn retarget_extension(name: &str, from: &[&str], to: &str) -> Option<String> {
    let dot = name.rfind('.')?;
    let ext = &name[dot + 1..];
    (from.contains(&ext) && ext != to).then(|| format!("{}.{to}", &name[..dot]))
}

/// Whether the job has a layout with variable data: then `records` and the separate output show
/// (11.3, 3).
#[must_use]
pub fn has_vdp(job: &Job) -> bool {
    job.layouts.iter().any(|l| l.variable_data)
}

/// What the export line of the panel says (`panels-domain.md` 11.4 Nr. 5 to 7).
#[derive(Clone, Debug, PartialEq)]
pub enum ExportLine {
    /// An export runs on `revision`.
    Running {
        /// The task.
        task: spork_session::TaskId,
        /// The revision it exports.
        revision: u64,
    },
    /// The last export wrote `files` files from `revision` at `time` (local, "14:05").
    Done {
        /// The revision it exported.
        revision: u64,
        /// When it ended.
        time: String,
        /// How many files it wrote.
        files: usize,
    },
    /// The last export failed.
    Failed {
        /// Why.
        error: spork_session::RpcError,
    },
}

impl ExportLine {
    /// The text of the line; `current` is the newest revision of the job. It changes only when
    /// an export begins or ends, so the line can be a live region (11.7).
    #[must_use]
    pub fn text(&self, texts: &crate::texts::Texts) -> String {
        match self {
            Self::Running { revision, .. } => texts.fmt(
                "panel-output-export-running",
                &[("revision", &revision.to_string())],
            ),
            Self::Done {
                revision,
                time,
                files,
            } => texts.fmt(
                "panel-output-export-last",
                &[
                    ("revision", &revision.to_string()),
                    ("time", time),
                    ("count", &files.to_string()),
                ],
            ),
            Self::Failed { .. } => texts.get("panel-output-export-failed"),
        }
    }
}

/// The file of `files` that holds `sheet` (with `side`) of `layout`, in the order the output
/// writes the sheets: a file starts at its first sheet and runs up (or, last sheet first,
/// down) to the next file. Files that start on the same sheet (split per side) are told apart
/// by their side.
#[must_use]
pub fn file_of_sheet(
    files: &[spork_session::OutputFile],
    layout: spork_model::LayoutId,
    sheet: u32,
    side: spork_geom::Side,
    descending: bool,
) -> Option<usize> {
    let mut best: Option<(usize, u32, bool)> = None;
    for (i, file) in files.iter().enumerate() {
        let Some(first) = file.first_sheet.as_ref().filter(|k| k.layout == layout) else {
            continue;
        };
        let holds = if descending {
            first.index >= sheet
        } else {
            first.index <= sheet
        };
        if !holds {
            continue;
        }
        let same_side = file.first_side == Some(side);
        let better = match best {
            None => true,
            Some((_, index, best_side)) => {
                let nearer = if descending {
                    first.index < index
                } else {
                    first.index > index
                };
                nearer || (first.index == index && same_side && !best_side)
            }
        };
        if better {
            best = Some((i, first.index, same_side));
        }
    }
    best.map(|(i, _, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_model::output::PdfStandard;

    fn job() -> Job {
        Job::new(spork_model::JobId(uuid::Uuid::nil()))
    }

    fn profile() -> OutputProfile {
        OutputProfile {
            id: spork_model::AssetId::new("output.pdf-x4").expect("id"),
            name: "PDF/X-4".into(),
            output: OutputSettings::default(),
            exports: ExportSettings::default(),
        }
    }

    #[test]
    fn the_profile_reference_alone_is_no_change() {
        let mut j = job();
        assert!(!changed(&j, &profile()));
        j.output.profile = Some(profile().id);
        assert!(!changed(&j, &profile()));
        j.output.standard = PdfStandard::Pdf17;
        assert!(changed(&j, &profile()));
        let mut j = job();
        j.exports.cip3 = Some(spork_model::output::FileExport {
            file_name: spork_expr::Template::parse("a.ppf").expect("template"),
        });
        assert!(changed(&j, &profile()));
    }

    #[test]
    fn applying_a_profile_is_one_step_with_output_and_exports() {
        let r = apply_profile(DocId(1), &profile(), 7);
        assert_eq!(r.len(), 4);
        assert!(
            matches!(&r[0], Request::BeginTx { label: Some(l), if_revision: Some(7), .. }
            if l.key == LABEL_APPLY)
        );
        let pointers: Vec<&str> = r
            .iter()
            .filter_map(|q| match q {
                Request::Dispatch {
                    command: Command::SetProperty { path, value },
                    ..
                } => {
                    if path.pointer == "/output" {
                        assert_eq!(value["profile"], "output.pdf-x4");
                    }
                    Some(path.pointer.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(pointers, ["/output", "/exports"]);
        assert!(matches!(r[3], Request::CommitTx { .. }));
    }

    #[test]
    fn a_saved_profile_keeps_no_reference_to_itself() {
        let mut j = job();
        j.output.profile = Some(profile().id);
        let p = profile_of(
            &j,
            spork_model::AssetId::new("user.mine").expect("id"),
            "Mine",
        );
        assert_eq!(p.output.profile, None);
        assert_eq!(p.name, "Mine");
        assert!(!changed(&j, &p));
    }

    #[test]
    fn every_export_kind_switches_on_with_a_value_the_model_reads() {
        for kind in ExportKind::ALL {
            let mut value = json!({});
            value[kind.field()] = kind.default_value();
            let exports: ExportSettings = serde_json::from_value(value).expect("exports");
            assert!(kind.is_on(&exports), "{kind:?}");
        }
    }

    #[test]
    fn an_extension_follows_the_format_only_when_it_is_a_known_one() {
        assert_eq!(
            retarget_extension("{job.name}.xjdf", &["jdf", "xjdf"], "jdf").as_deref(),
            Some("{job.name}.jdf")
        );
        assert_eq!(retarget_extension("a.txt", &["jdf", "xjdf"], "jdf"), None);
        assert_eq!(retarget_extension("a.jdf", &["jdf", "xjdf"], "jdf"), None);
        assert_eq!(retarget_extension("noext", &["jdf"], "xjdf"), None);
    }

    fn file(name: &str, index: u32, side: Option<spork_geom::Side>) -> spork_session::OutputFile {
        let mut f: spork_session::OutputFile = serde_json::from_value(json!({
            "name": name, "content": "all", "sheets": 1, "pages": 2, "exists": false,
        }))
        .expect("a file");
        f.first_sheet = Some(spork_model::SheetKey {
            layout: spork_model::LayoutId(uuid::Uuid::from_u128(7)),
            index,
        });
        f.first_side = side;
        f
    }

    #[test]
    fn the_file_of_a_sheet_follows_the_side_and_the_order_of_the_sheets() {
        use spork_geom::Side::{Back, Front};
        let layout = spork_model::LayoutId(uuid::Uuid::from_u128(7));
        // Per side: front and back start on the same sheet.
        let sides = [
            file("a-front", 0, Some(Front)),
            file("a-back", 0, Some(Back)),
        ];
        assert_eq!(file_of_sheet(&sides, layout, 0, Front, false), Some(0));
        assert_eq!(file_of_sheet(&sides, layout, 0, Back, false), Some(1));
        // Two sheets a file, first sheet first.
        let up = [file("1", 0, Some(Front)), file("2", 2, Some(Front))];
        assert_eq!(file_of_sheet(&up, layout, 1, Front, false), Some(0));
        assert_eq!(file_of_sheet(&up, layout, 3, Back, false), Some(1));
        // Last sheet first: a file starts at its highest sheet and runs down.
        let down = [file("1", 3, Some(Front)), file("2", 1, Some(Front))];
        assert_eq!(file_of_sheet(&down, layout, 2, Front, true), Some(0));
        assert_eq!(file_of_sheet(&down, layout, 0, Front, true), Some(1));
    }
}
