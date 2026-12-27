// SPDX-License-Identifier: GPL-3.0-or-later

//! The help anchors (`docs/specs/ui/files.md` 8): every `help_id` and the page and anchor of the
//! manual it opens. Also the placeholder pages of M11.
//!
//! This file uses the standard library only: `cargo xtask gen-help` compiles it too.

/// Every panel by its id, with hyphens (`panel.page-preview` is written `panel.page_preview`).
pub const PANELS: [&str; 40] = [
    "sources",
    "pages",
    "page_preview",
    "sheet_strip",
    "inspector",
    "structure",
    "library",
    "issues",
    "history",
    "suggestions",
    "quickstart",
    "recent",
    "drop_area",
    "examples",
    "news",
    "canvas",
    "marks",
    "variable_data",
    "fold_editor",
    "fold_3d",
    "signature_plan",
    "creep",
    "gang",
    "tiling",
    "cut_plan",
    "output",
    "output_preview",
    "stats",
    "registration",
    "separations",
    "tasks",
    "settings",
    "shortcuts",
    "diagnostics",
    "report_bug",
    "hotfolders",
    "rule_editor",
    "queue",
    "log",
    "cli_generator",
];

/// Sections and fields that have an anchor of their own: the `help_id`, and the panel whose page
/// holds it. An id that is not listed leads to the page of its panel.
pub const ANCHORS: [(&str, &str); 8] = [
    ("section.job.meta", "inspector"),
    ("section.product.product", "inspector"),
    ("section.part.part", "inspector"),
    ("field.job./meta/name", "inspector"),
    ("field.job./meta/customer", "inspector"),
    ("field.job./meta/due_date", "inspector"),
    ("field.product./name", "inspector"),
    ("field.part./paper", "inspector"),
];

/// The `help_id` of a panel.
#[must_use]
pub fn panel_id(panel: &str) -> String {
    format!("panel.{panel}")
}

/// The file of the page of a panel.
#[must_use]
pub fn panel_page(panel: &str) -> String {
    format!("panel-{}.html", panel.replace('_', "-"))
}

/// The anchor of a `help_id`: every character that is not a letter or digit is a hyphen, and
/// repeated or trailing hyphens are dropped (`field.job./meta/name` → `field-job-meta-name`).
#[must_use]
pub fn anchor_of(help_id: &str) -> String {
    let mut out = String::new();
    for c in help_id.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}

/// The page and anchor of a `help_id` that has one of its own.
#[must_use]
pub fn anchored(help_id: &str) -> Option<(String, String)> {
    ANCHORS
        .iter()
        .find(|(id, _)| *id == help_id)
        .map(|(id, panel)| (panel_page(panel), anchor_of(id)))
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn page(lang: &str, title: &str, sentence: &str, anchors: &[String], links: &str) -> String {
    let mut out = format!(
        "<!-- SPDX-License-Identifier: GPL-3.0-or-later -->\n<!DOCTYPE html>\n<html lang=\"{lang}\">\n<head>\n\
         <meta charset=\"utf-8\">\n<title>{title}</title>\n</head>\n<body>\n<h1>{title}</h1>\n<p>{sentence}</p>\n",
        title = escaped(title),
        sentence = escaped(sentence),
    );
    out.push_str(links);
    for anchor in anchors {
        out.push_str(&format!("<div id=\"{anchor}\"></div>\n"));
    }
    out.push_str("</body>\n</html>\n");
    out
}

/// The placeholder pages of one language as file names and contents: the start page and a page per
/// panel. `title` gives the name of a panel, `sentence` says that the content follows.
#[must_use]
pub fn pages(lang: &str, sentence: &str, title: &dyn Fn(&str) -> String) -> Vec<(String, String)> {
    let mut links = String::from("<ul>\n");
    for panel in PANELS {
        links.push_str(&format!(
            "<li><a href=\"{}\">{}</a></li>\n",
            panel_page(panel),
            escaped(&title(panel))
        ));
    }
    links.push_str("</ul>\n");
    let mut out = vec![(
        "index.html".to_owned(),
        page(lang, "Spork Imposer", sentence, &[], &links),
    )];
    for panel in PANELS {
        let anchors: Vec<String> = ANCHORS
            .iter()
            .filter(|(_, at)| *at == panel)
            .map(|(id, _)| anchor_of(id))
            .collect();
        out.push((
            panel_page(panel),
            page(lang, &title(panel), sentence, &anchors, ""),
        ));
    }
    out
}
