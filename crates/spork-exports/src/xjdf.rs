// SPDX-License-Identifier: GPL-3.0-or-later

//! XJDF 2.1 and 2.2, alone or as ZIP package (spec section 4).
//!
//! The root has no process nodes; every resource is a `ResourceSet` with one `Resource` per
//! partition. XJDF knows no `SignatureName`; the layout of the job is written as the partition
//! key `BinderySignatureID` (`L1`, `L2`, ...), together with `SheetName` and `Side`.
//! The schemas of 2.1 and 2.2 agree on everything written here.

use std::io::{self, Write};
use std::path::PathBuf;

use spork_model::output::JdfVersion;
use spork_model::{Issue, IssueLoc};

use crate::jdf::shared::{self, Facts, Fold, LayoutData, Plan, SheetPlan};
use crate::names::{self, IdCounter};
use crate::num;
use crate::xml::XmlWriter;
use crate::zip::{self, ZipEntry, ZipSource};
use crate::{Export, ExportInput, Gaps};

/// Namespace of the XJDF schema (2.0 to 2.2).
const NAMESPACE: &str = "http://www.CIP4.org/JDFSchema_2_0";

/// Writes the XJDF file of an imposed job. `JdfVersion::Jdf17` gives the JDF 1.7 file.
#[must_use]
pub fn write(input: &ExportInput, version: JdfVersion) -> Export {
    match version {
        JdfVersion::Jdf17 => crate::jdf::write(input),
        JdfVersion::Xjdf21 => write_xjdf(input, "2.1", "XJDF 2.1"),
        JdfVersion::Xjdf22 => write_xjdf(input, "2.2", "XJDF 2.2"),
    }
}

/// Writes the XJDF as the first entry of a ZIP archive called `xjdf_name`, followed by the PDFs
/// (`pdfs`: name in the archive, file on disk) in the given order. The names are those of
/// `OutputRef::url`, so the relative URLs of the XJDF resolve inside the package. Returns the
/// gaps of the XJDF.
///
/// # Errors
/// Fails on I/O errors and on the limits of the ZIP writer ([`crate::zip::write`]).
pub fn package<W: Write>(
    out: W,
    input: &ExportInput,
    version: JdfVersion,
    xjdf_name: &str,
    pdfs: &[(String, PathBuf)],
) -> io::Result<Vec<Issue>> {
    let export = write(input, version);
    let mut entries = Vec::with_capacity(pdfs.len() + 1);
    entries.push(ZipEntry {
        name: xjdf_name.to_owned(),
        source: ZipSource::Bytes(export.bytes),
    });
    for (name, path) in pdfs {
        entries.push(ZipEntry {
            name: name.clone(),
            source: ZipSource::File(path.clone()),
        });
    }
    zip::write(out, &entries, input.context)?;
    Ok(export.issues)
}

/// `Part` of a resource.
fn part(
    w: &mut XmlWriter,
    run: Option<&str>,
    signature: Option<&str>,
    sheet: Option<&str>,
    side: Option<&str>,
) {
    w.open("Part");
    w.attr_opt("Run", run);
    w.attr_opt("BinderySignatureID", signature);
    w.attr_opt("SheetName", sheet);
    w.attr_opt("Side", side);
    w.close();
}

fn resource_set(
    w: &mut XmlWriter,
    name: &str,
    usage: Option<&str>,
    process_usage: Option<&str>,
    details: Option<&str>,
) {
    w.open("ResourceSet");
    w.attr("Name", name);
    w.attr_opt("Usage", usage);
    w.attr_opt("ProcessUsage", process_usage);
    w.attr_opt("DescriptiveName", details);
}

fn sheet_part(w: &mut XmlWriter, ids: &mut IdCounter, l: &LayoutData, s: &SheetPlan) {
    w.open("Resource");
    w.attr("ID", &ids.next_id());
    part(w, None, Some(&l.signature), Some(&s.name), None);
}

#[allow(clippy::too_many_lines)]
fn write_xjdf(input: &ExportInput, version: &str, format: &'static str) -> Export {
    let facts = Facts::new(input);
    let mut gaps = Gaps::new(format);
    let mut ids = IdCounter::new();
    let plan = Plan::build(&facts, &mut gaps);
    let mut w = XmlWriter::new();
    let (agent, agent_version) = names::agent(input.producer);

    let mut types = vec!["Imposition"];
    if plan.has_cuts {
        types.push("Cutting");
    }
    if plan.has_folds {
        types.push("Folding");
    }

    w.open("XJDF");
    w.attr("xmlns", NAMESPACE);
    w.attr("JobID", &facts.job_id(true));
    w.attr("JobPartID", "P0");
    w.attr("Types", &types.join(" "));
    w.attr("Version", version);
    w.attr("DescriptiveName", &input.job.meta.name);

    w.open("AuditPool");
    w.open("AuditCreated");
    w.open("Header");
    w.attr("AgentName", agent);
    w.attr_opt("AgentVersion", agent_version);
    w.attr("DeviceID", &shared::to_token(agent));
    w.attr("Time", &num::iso8601(input.context));
    w.close();
    w.close();
    w.close();

    // Media.
    let mut media_ids: Vec<(spork_model::common::LayoutId, String)> = Vec::new();
    if plan.layouts.iter().any(|l| l.media.is_some()) {
        resource_set(&mut w, "Media", Some("Input"), None, None);
        for l in &plan.layouts {
            let Some(m) = &l.media else { continue };
            let id = ids.next_id();
            w.open("Resource");
            w.attr("ID", &id);
            w.attr("DescriptiveName", &m.paper.name);
            w.open("Media");
            w.attr("MediaType", "Paper");
            if let Some((pw, ph)) = m.size {
                w.attr("Dimension", &num::pts(&[pw, ph]));
            }
            w.attr("Weight", &num::pt(m.paper.weight_gsm));
            w.attr("Thickness", &num::pt(m.thickness_um));
            w.attr_opt("GrainDirection", m.grain);
            w.close();
            w.close();
            media_ids.push((l.layout.id, id));
        }
        w.close();
    }

    // Devices.
    if !plan.devices.is_empty() {
        resource_set(&mut w, "Device", Some("Input"), None, None);
        for d in &plan.devices {
            w.open("Resource");
            w.attr("ID", &ids.next_id());
            w.open("Device");
            w.attr("DeviceID", &shared::to_token(d.press.id.as_str()));
            w.attr("DescriptiveName", &d.press.name);
            if !d.press.manufacturer.is_empty() {
                w.attr("Manufacturer", &d.press.manufacturer);
            }
            w.close();
            w.close();
        }
        w.close();
    }

    // BinderySignature (what JDF keeps in StrippingParams).
    if plan.has_stripping {
        resource_set(&mut w, "BinderySignature", Some("Input"), None, None);
        for l in plan.layouts.iter().filter(|l| l.is_signature) {
            for s in &l.sheets {
                sheet_part(&mut w, &mut ids, l, s);
                w.open("BinderySignature");
                w.attr("BinderySignatureType", "Fold");
                if let Some(f) = &s.fold {
                    w.attr("NumberUp", &format!("{} {}", f.cols, f.rows));
                    if let Some(c) = catalog(f, l, &mut gaps) {
                        w.attr("FoldCatalog", c);
                    }
                }
                if let Some(cell) = &s.cell {
                    w.open("SignatureCell");
                    w.attr("TrimHead", &num::pt(cell.trim_head));
                    w.attr("TrimFoot", &num::pt(cell.trim_foot));
                    w.attr("TrimFace", &num::pt(cell.trim_face));
                    if let Some((tw, th)) = cell.trim_size {
                        w.attr("TrimSize", &num::pts(&[tw, th]));
                    }
                    w.close();
                }
                w.close();
                w.close();
            }
        }
        w.close();
    }

    // RunList Document.
    resource_set(&mut w, "RunList", Some("Input"), Some("Document"), None);
    for (n, doc) in input.job.sources.iter().enumerate() {
        w.open("Resource");
        w.attr("ID", &ids.next_id());
        part(&mut w, Some(&format!("R{}", n + 1)), None, None, None);
        w.open("RunList");
        w.attr("NPage", &doc.page_count.to_string());
        w.open("FileSpec");
        w.attr("URL", &shared::source_url(doc));
        w.close();
        w.close();
        w.close();
    }
    w.close();

    // Layout.
    if plan.layouts.iter().any(|l| !l.sheets.is_empty()) {
        resource_set(&mut w, "Layout", Some("Input"), None, None);
        for l in &plan.layouts {
            let media = media_ids
                .iter()
                .find(|(id, _)| *id == l.layout.id)
                .map(|(_, r)| r.as_str());
            for s in &l.sheets {
                for side in &s.sides {
                    w.open("Resource");
                    w.attr("ID", &ids.next_id());
                    part(
                        &mut w,
                        None,
                        Some(&l.signature),
                        Some(&s.name),
                        Some(names::side_name(side.side)),
                    );
                    w.open("Layout");
                    w.attr_opt("PaperRef", media);
                    w.attr("SurfaceContentsBox", &shared::rect(s.sheet.paper_rect));
                    w.attr_opt("WorkStyle", shared::work_style_name(s.sheet.work_style));
                    for o in &side.objects {
                        w.open("PlacedObject");
                        w.attr("CTM", &shared::matrix(o.ctm));
                        if let Some(clip) = o.clip_box {
                            w.attr("ClipBox", &shared::rect(clip));
                        }
                        w.attr("Ord", &o.ord.to_string());
                        if let Some((trim_ctm, tw, th)) = o.trim {
                            w.attr("TrimCTM", &shared::matrix(trim_ctm));
                            w.attr("TrimSize", &num::pts(&[tw, th]));
                        }
                        w.open("ContentObject");
                        w.close();
                        w.close();
                    }
                    if !side.cut_marks.is_empty() {
                        w.open("PlacedObject");
                        w.attr("CTM", "1 0 0 1 0 0");
                        w.attr("ClipBox", &shared::rect(s.sheet.paper_rect));
                        w.open("MarkObject");
                        for (kind, p) in &side.cut_marks {
                            w.open("CutMark");
                            w.attr("MarkType", kind);
                            w.attr("Position", &num::pts(&[p.x, p.y]));
                            w.close();
                        }
                        w.close();
                        w.close();
                    }
                    for (n, b) in side.blocks.iter().enumerate() {
                        w.open("Position");
                        w.attr("BinderySignatureID", &l.signature);
                        w.attr("BlockName", &format!("B{}", n + 1));
                        w.attr(
                            "RelativeBox",
                            &shared::relative_box(b.bbox, s.sheet.paper_rect),
                        );
                        w.attr_opt("Orientation", b.orientation);
                        w.close();
                    }
                    w.close();
                    w.close();
                }
            }
        }
        w.close();
    }

    // RunList Surface.
    if plan.layouts.iter().any(|l| {
        l.sheets
            .iter()
            .any(|s| s.sides.iter().any(|x| x.output.is_some()))
    }) {
        resource_set(&mut w, "RunList", Some("Output"), None, None);
        for l in &plan.layouts {
            for s in &l.sheets {
                for side in &s.sides {
                    let Some((url, page)) = &side.output else {
                        continue;
                    };
                    w.open("Resource");
                    w.attr("ID", &ids.next_id());
                    part(
                        &mut w,
                        None,
                        Some(&l.signature),
                        Some(&s.name),
                        Some(names::side_name(side.side)),
                    );
                    w.open("RunList");
                    w.attr("Pages", &format!("{page} {page}"));
                    w.attr("NPage", "1");
                    w.open("FileSpec");
                    w.attr("URL", url);
                    w.close();
                    w.close();
                    w.close();
                }
            }
        }
        w.close();
    }

    // CuttingParams: the schema lets one CuttingParams hold either Cut or CutBlock elements,
    // so the cuts and the blocks are two resource sets.
    if plan.has_cuts {
        resource_set(&mut w, "CuttingParams", Some("Input"), None, Some("Cuts"));
        for l in &plan.layouts {
            for s in &l.sheets {
                let Some(cut) = &s.cut else { continue };
                sheet_part(&mut w, &mut ids, l, s);
                w.open("CuttingParams");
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
                w.close();
            }
        }
        w.close();
        resource_set(&mut w, "CuttingParams", Some("Input"), None, Some("Blocks"));
        for l in &plan.layouts {
            for s in &l.sheets {
                let Some(cut) = &s.cut else { continue };
                sheet_part(&mut w, &mut ids, l, s);
                w.open("CuttingParams");
                for (n, b) in cut.blocks.iter().enumerate() {
                    w.open("CutBlock");
                    w.attr("BlockName", &format!("B{}", n + 1));
                    w.attr("Box", &shared::rect(b.bbox));
                    w.close();
                }
                w.close();
                w.close();
            }
        }
        w.close();
    }

    // FoldingParams.
    if plan.has_folds {
        resource_set(&mut w, "FoldingParams", Some("Input"), None, None);
        for l in &plan.layouts {
            for s in &l.sheets {
                let Some(f) = &s.fold else { continue };
                w.open("Resource");
                w.attr("ID", &ids.next_id());
                w.attr("DescriptiveName", &f.name);
                part(&mut w, None, Some(&l.signature), Some(&s.name), None);
                w.open("FoldingParams");
                if let Some(c) = catalog(f, l, &mut gaps) {
                    w.attr("FoldCatalog", c);
                }
                w.close();
                w.close();
            }
        }
        w.close();
    }

    w.close();
    Export {
        bytes: w.finish(),
        issues: gaps.into_issues(),
    }
}

/// The catalog name if the XJDF schema accepts it; a name of another form is a gap.
fn catalog<'a>(fold: &'a Fold, layout: &LayoutData, gaps: &mut Gaps) -> Option<&'a str> {
    let name = fold.catalog.as_deref()?;
    if shared::is_xjdf_catalog(name) {
        Some(name)
    } else {
        gaps.missing(
            "fold_catalog",
            IssueLoc::Layout {
                id: layout.layout.id,
            },
        );
        None
    }
}
