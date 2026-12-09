// SPDX-License-Identifier: GPL-3.0-or-later

//! JDF 1.7 ProcessGroup with Stripping, Imposition, Cutting and Folding (spec section 3).
//!
//! The root node holds all resources; child nodes only link them. Partitioned resources
//! (`Layout`, `RunList`, `StrippingParams`, `CuttingParams`, `FoldingParams`) are written as
//! nested leaves, one level per partition key. Where the schema disagrees with the spec table
//! the schema wins: grain is written as `XDirection`/`YDirection` and `WorkStyle` is left out for
//! a twisted work style, which the schema does not know.

use spork_model::common::LayoutId;
use spork_model::layout::WorkStyle;

use crate::names::{self, IdCounter};
use crate::num;
use crate::xml::XmlWriter;
use crate::{Export, ExportInput, Gaps};

pub(crate) mod shared;
use shared::{Facts, Fold, Plan};

/// Namespace of the JDF schema.
const NAMESPACE: &str = "http://www.CIP4.org/JDFSchema_1_1";

/// Writes the JDF 1.7 file of an imposed job.
#[must_use]
pub fn write(input: &ExportInput) -> Export {
    let facts = Facts::new(input);
    let mut gaps = Gaps::new("JDF 1.7");
    let mut ids = IdCounter::new();
    let mut w = XmlWriter::new();
    let plan = Plan::build(&facts, &mut gaps);

    let (agent, version) = names::agent(input.producer);
    w.open("JDF");
    w.attr("xmlns", NAMESPACE);
    w.attr("ID", &ids.next_id());
    w.attr("JobID", &facts.job_id(false));
    w.attr("JobPartID", "P0");
    w.attr("Type", "ProcessGroup");
    w.attr("Version", "1.7");
    w.attr("MaxVersion", "1.7");
    w.attr("Status", "Waiting");
    w.attr("DescriptiveName", &input.job.meta.name);

    w.open("AuditPool");
    w.open("Created");
    w.attr("AgentName", agent);
    w.attr_opt("AgentVersion", version);
    w.attr("TimeStamp", &num::iso8601(input.context));
    w.close();
    w.close();

    let refs = write_resources(&mut w, &mut ids, &facts, &plan);
    write_nodes(&mut w, &mut ids, &plan, &refs);
    w.close();

    Export {
        bytes: w.finish(),
        issues: gaps.into_issues(),
    }
}

// -------------------------------------------------------------------------------------------
// What is written

/// Ids of the resources the nodes link.
#[derive(Default)]
struct Refs {
    media: Vec<(LayoutId, String)>,
    devices: Vec<String>,
    run_list_document: String,
    run_list_surface: Option<String>,
    layout: Option<String>,
    stripping: Option<String>,
    cutting: Option<String>,
    folding: Option<String>,
    component_sheet: Option<String>,
    component_block: Option<String>,
    component_final: Option<String>,
}

fn media_ref(refs: &Refs, layout: LayoutId) -> Option<&str> {
    refs.media
        .iter()
        .find(|(l, _)| *l == layout)
        .map(|(_, id)| id.as_str())
}

fn resource_header(w: &mut XmlWriter, name: &str, class: &str, id: &str, keys: Option<&str>) {
    w.open(name);
    w.attr("Class", class);
    w.attr("ID", id);
    w.attr("Status", "Available");
    if let Some(keys) = keys {
        w.attr("PartIDKeys", keys);
    }
}

fn work_style(style: WorkStyle) -> Option<&'static str> {
    shared::work_style_name(style)
}

#[allow(clippy::too_many_lines)]
fn write_resources(w: &mut XmlWriter, ids: &mut IdCounter, facts: &Facts, plan: &Plan) -> Refs {
    let input = facts.input;
    let mut refs = Refs::default();
    w.open("ResourcePool");

    // Media, one per layout.
    for l in &plan.layouts {
        let Some(m) = &l.media else { continue };
        let id = ids.next_id();
        w.open("Media");
        w.attr("Class", "Consumable");
        w.attr("ID", &id);
        w.attr("Status", "Available");
        w.attr("DescriptiveName", &m.paper.name);
        w.attr("MediaType", "Paper");
        if let Some((pw, ph)) = m.size {
            w.attr("Dimension", &num::pts(&[pw, ph]));
        }
        w.attr("Weight", &num::pt(m.paper.weight_gsm));
        w.attr("Thickness", &num::pt(m.thickness_um));
        w.attr_opt("GrainDirection", m.grain);
        w.close();
        refs.media.push((l.layout.id, id));
    }

    // Devices.
    for d in &plan.devices {
        let id = ids.next_id();
        w.open("Device");
        w.attr("Class", "Implementation");
        w.attr("ID", &id);
        w.attr("Status", "Available");
        w.attr("DescriptiveName", &d.press.name);
        w.attr("DeviceID", d.press.id.as_str());
        if !d.press.manufacturer.is_empty() {
            w.attr("Manufacturer", &d.press.manufacturer);
        }
        w.close();
        refs.devices.push(id);
    }

    // RunList Document: one run per source.
    {
        let id = ids.next_id();
        resource_header(w, "RunList", "Parameter", &id, Some("Run"));
        for (n, doc) in input.job.sources.iter().enumerate() {
            w.open("RunList");
            w.attr("Run", &format!("R{}", n + 1));
            w.attr("NPage", &doc.page_count.to_string());
            w.open("LayoutElement");
            w.open("FileSpec");
            w.attr("URL", &shared::source_url(doc));
            w.close();
            w.close();
            w.close();
        }
        w.close();
        refs.run_list_document = id;
    }

    // Layout.
    if plan.layouts.iter().any(|l| !l.sheets.is_empty()) {
        let id = ids.next_id();
        resource_header(
            w,
            "Layout",
            "Parameter",
            &id,
            Some("SignatureName SheetName Side"),
        );
        for l in plan.layouts.iter().filter(|l| !l.sheets.is_empty()) {
            w.open("Layout");
            w.attr("SignatureName", &l.signature);
            for s in &l.sheets {
                w.open("Layout");
                w.attr("SheetName", &s.name);
                w.attr("SurfaceContentsBox", &shared::rect(s.sheet.paper_rect));
                if let Some(m) = media_ref(&refs, l.layout.id) {
                    w.open("MediaRef");
                    w.attr("rRef", m);
                    w.close();
                }
                for side in &s.sides {
                    w.open("Layout");
                    w.attr("Side", names::side_name(side.side));
                    for o in &side.objects {
                        w.open("ContentObject");
                        w.attr("Ord", &o.ord.to_string());
                        w.attr("CTM", &shared::matrix(o.ctm));
                        if let Some((trim_ctm, tw, th)) = o.trim {
                            w.attr("TrimCTM", &shared::matrix(trim_ctm));
                            w.attr("TrimSize", &num::pts(&[tw, th]));
                        }
                        if let Some(clip) = o.clip_box {
                            w.attr("ClipBox", &shared::rect(clip));
                        }
                        w.close();
                    }
                    if !side.cut_marks.is_empty() {
                        w.open("MarkObject");
                        w.attr("CTM", "1 0 0 1 0 0");
                        w.attr("ClipBox", &shared::rect(s.sheet.paper_rect));
                        for (kind, p) in &side.cut_marks {
                            w.open("CutMark");
                            w.attr("MarkType", kind);
                            w.attr("Position", &num::pts(&[p.x, p.y]));
                            w.close();
                        }
                        w.close();
                    }
                    w.close();
                }
                w.close();
            }
            w.close();
        }
        w.close();
        refs.layout = Some(id);
    }

    // StrippingParams.
    if plan.has_stripping {
        let id = ids.next_id();
        resource_header(
            w,
            "StrippingParams",
            "Parameter",
            &id,
            Some("SignatureName SheetName"),
        );
        for l in plan
            .layouts
            .iter()
            .filter(|l| l.is_signature && !l.sheets.is_empty())
        {
            w.open("StrippingParams");
            w.attr("SignatureName", &l.signature);
            for s in &l.sheets {
                w.open("StrippingParams");
                w.attr("SheetName", &s.name);
                w.attr_opt("WorkStyle", work_style(s.sheet.work_style));
                if let Some(f) = &s.fold {
                    w.open("BinderySignature");
                    w.attr("BinderySignatureType", "Fold");
                    w.attr("NumberUp", &format!("{} {}", f.cols, f.rows));
                    if let Some(c) = &f.catalog {
                        w.attr("FoldCatalog", c);
                    }
                    w.close();
                }
                if let Some(cell) = &s.cell {
                    w.open("StripCellParams");
                    w.attr("TrimHead", &num::pt(cell.trim_head));
                    w.attr("TrimFoot", &num::pt(cell.trim_foot));
                    w.attr("TrimFace", &num::pt(cell.trim_face));
                    w.attr("Spine", &num::pt(cell.spine));
                    w.attr("MillingDepth", &num::pt(cell.milling));
                    if let Some((tw, th)) = cell.trim_size {
                        w.attr("TrimSize", &num::pts(&[tw, th]));
                    }
                    w.close();
                }
                for (n, b) in s.blocks.iter().enumerate() {
                    w.open("Position");
                    w.attr("BlockName", &format!("B{}", n + 1));
                    w.attr(
                        "RelativeBox",
                        &shared::relative_box(b.bbox, s.sheet.paper_rect),
                    );
                    w.attr_opt("Orientation", b.orientation);
                    w.close();
                }
                w.close();
            }
            w.close();
        }
        w.close();
        refs.stripping = Some(id);
    }

    // RunList Surface.
    {
        let mut any = false;
        for l in &plan.layouts {
            for s in &l.sheets {
                for side in &s.sides {
                    any |= side.output.is_some();
                }
            }
        }
        if any {
            let id = ids.next_id();
            resource_header(
                w,
                "RunList",
                "Parameter",
                &id,
                Some("SignatureName SheetName Side"),
            );
            for l in &plan.layouts {
                if !l
                    .sheets
                    .iter()
                    .any(|s| s.sides.iter().any(|x| x.output.is_some()))
                {
                    continue;
                }
                w.open("RunList");
                w.attr("SignatureName", &l.signature);
                for s in &l.sheets {
                    if !s.sides.iter().any(|x| x.output.is_some()) {
                        continue;
                    }
                    w.open("RunList");
                    w.attr("SheetName", &s.name);
                    for side in &s.sides {
                        let Some((url, page)) = &side.output else {
                            continue;
                        };
                        w.open("RunList");
                        w.attr("Side", names::side_name(side.side));
                        w.attr("Pages", &page.to_string());
                        w.attr("NPage", "1");
                        w.open("LayoutElement");
                        w.open("FileSpec");
                        w.attr("URL", url);
                        w.close();
                        w.close();
                        w.close();
                    }
                    w.close();
                }
                w.close();
            }
            w.close();
            refs.run_list_surface = Some(id);
        }
    }

    // CuttingParams.
    if plan.has_cuts {
        let id = ids.next_id();
        resource_header(
            w,
            "CuttingParams",
            "Parameter",
            &id,
            Some("SignatureName SheetName"),
        );
        for l in &plan.layouts {
            if !l.sheets.iter().any(|s| s.cut.is_some()) {
                continue;
            }
            w.open("CuttingParams");
            w.attr("SignatureName", &l.signature);
            for s in &l.sheets {
                let Some(cut) = &s.cut else { continue };
                w.open("CuttingParams");
                w.attr("SheetName", &s.name);
                for (n, b) in cut.blocks.iter().enumerate() {
                    w.open("CutBlock");
                    w.attr("BlockName", &format!("B{}", n + 1));
                    w.attr("BlockSize", &num::pts(&[b.bbox.width(), b.bbox.height()]));
                    w.attr(
                        "BlockTrf",
                        &num::pts(&[1.0, 0.0, 0.0, 1.0, b.bbox.x0, b.bbox.y0]),
                    );
                    w.attr("BlockType", "CutBlock");
                    w.close();
                }
                for c in cut.cuts {
                    w.open("Cut");
                    w.attr("StartPosition", &num::pts(&[c.line.from.x, c.line.from.y]));
                    w.attr(
                        "WorkingPath",
                        &num::pts(&[c.line.to.x - c.line.from.x, c.line.to.y - c.line.from.y]),
                    );
                    w.close();
                }
                w.close();
            }
            w.close();
        }
        w.close();
        refs.cutting = Some(id);
    }

    // FoldingParams.
    if plan.has_folds {
        let id = ids.next_id();
        resource_header(
            w,
            "FoldingParams",
            "Parameter",
            &id,
            Some("SignatureName SheetName"),
        );
        for l in &plan.layouts {
            if !l.sheets.iter().any(|s| s.fold.is_some()) {
                continue;
            }
            w.open("FoldingParams");
            w.attr("SignatureName", &l.signature);
            for s in &l.sheets {
                let Some(f) = &s.fold else { continue };
                write_folding(w, f, &s.name);
            }
            w.close();
        }
        w.close();
        refs.folding = Some(id);
    }

    // Components.
    let component = |w: &mut XmlWriter, ids: &mut IdCounter, kind: &str| {
        let id = ids.next_id();
        w.open("Component");
        w.attr("Class", "Quantity");
        w.attr("ID", &id);
        w.attr("Status", "Available");
        w.attr("ComponentType", kind);
        w.close();
        id
    };
    if plan.has_cuts || plan.has_folds {
        refs.component_sheet = Some(component(w, ids, "Sheet"));
    }
    if plan.has_cuts {
        refs.component_block = Some(component(w, ids, "Block"));
    }
    if plan.has_folds {
        refs.component_final = Some(component(w, ids, "FinalProduct"));
    }

    w.close();
    refs
}

fn write_folding(w: &mut XmlWriter, f: &Fold, sheet_name: &str) {
    w.open("FoldingParams");
    w.attr("SheetName", sheet_name);
    w.attr("DescriptiveName", &f.name);
    if let Some(c) = &f.catalog {
        w.attr("FoldCatalog", c);
    }
    w.close();
}

fn link(
    w: &mut XmlWriter,
    name: &str,
    rref: &str,
    usage: &str,
    index: Option<&str>,
    usage_name: Option<&str>,
) {
    w.open(name);
    w.attr("rRef", rref);
    w.attr("Usage", usage);
    w.attr_opt("CombinedProcessIndex", index);
    w.attr_opt("ProcessUsage", usage_name);
    w.close();
}

fn write_nodes(w: &mut XmlWriter, ids: &mut IdCounter, plan: &Plan, refs: &Refs) {
    // Imposition node.
    w.open("JDF");
    w.attr("ID", &ids.next_id());
    w.attr("Type", "Combined");
    w.attr("Types", "Stripping Imposition");
    w.attr("Status", "Waiting");
    w.open("ResourceLinkPool");
    if let Some(r) = &refs.stripping {
        link(w, "StrippingParamsLink", r, "Input", Some("0"), None);
    }
    if let Some(r) = &refs.layout {
        link(w, "LayoutLink", r, "Input", Some("1"), None);
    }
    link(
        w,
        "RunListLink",
        &refs.run_list_document,
        "Input",
        Some("1"),
        Some("Document"),
    );
    if let Some(r) = &refs.run_list_surface {
        link(w, "RunListLink", r, "Output", Some("1"), None);
    }
    for d in &refs.devices {
        link(w, "DeviceLink", d, "Input", None, None);
    }
    w.close();
    w.close();

    // Cutting node.
    if plan.has_cuts {
        w.open("JDF");
        w.attr("ID", &ids.next_id());
        w.attr("Type", "Cutting");
        w.attr("Status", "Waiting");
        w.open("ResourceLinkPool");
        if let Some(r) = &refs.cutting {
            link(w, "CuttingParamsLink", r, "Input", None, None);
        }
        if let Some(r) = &refs.component_sheet {
            link(w, "ComponentLink", r, "Input", None, None);
        }
        if let Some(r) = &refs.component_block {
            link(w, "ComponentLink", r, "Output", None, None);
        }
        w.close();
        w.close();
    }

    // Folding node.
    if plan.has_folds {
        w.open("JDF");
        w.attr("ID", &ids.next_id());
        w.attr("Type", "Folding");
        w.attr("Status", "Waiting");
        w.open("ResourceLinkPool");
        if let Some(r) = &refs.folding {
            link(w, "FoldingParamsLink", r, "Input", None, None);
        }
        let input = refs
            .component_block
            .as_ref()
            .or(refs.component_sheet.as_ref());
        if let Some(r) = input {
            link(w, "ComponentLink", r, "Input", None, None);
        }
        if let Some(r) = &refs.component_final {
            link(w, "ComponentLink", r, "Output", None, None);
        }
        w.close();
        w.close();
    }
}
