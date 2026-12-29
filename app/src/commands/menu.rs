// SPDX-License-Identifier: GPL-3.0-or-later

//! The menu tree (spec `shell.md` 2.3, plan 7.7). One static tree describes the menus of every
//! system: the egui menu bar of Windows and Linux is built from it, and so is the native menu of
//! macOS (M7e). Every command without the `hidden` flag appears exactly once.

use super::registry::{self, CommandSpec};

/// A node of the menu tree.
#[derive(Clone, Copy, Debug)]
pub enum MenuNode {
    /// A command.
    Entry(&'static str),
    /// A submenu with the Fluent key of its title.
    Submenu(&'static str, &'static [MenuNode]),
    /// The items of a list command (recent files, formats, panels …), listed in place. Wrap it in a
    /// submenu to give the list a title.
    List(&'static str),
    /// A line between two groups of entries.
    Separator,
}

use MenuNode::{Entry, List, Separator, Submenu};

/// Commands that live in the application menu on macOS and are left out of File and Help there
/// (`shell.md` 2.3).
pub const APP_MENU_COMMANDS: [&str; 3] = ["help.about", "file.settings", "file.quit"];

const FILE: &[MenuNode] = &[
    Entry("file.new"),
    Entry("file.new_from_template"),
    Entry("file.open"),
    Submenu("cmd-file-open-recent", &[List("file.open_recent")]),
    Entry("file.close"),
    Entry("file.save"),
    Entry("file.save_as"),
    Entry("file.save_as_template"),
    Entry("file.pack"),
    Separator,
    Entry("file.add_sources"),
    Entry("file.replace_source"),
    Entry("file.check_links"),
    Separator,
    Entry("file.export"),
    Submenu("cmd-file-export-profile", &[List("file.export_profile")]),
    Submenu(
        "menu-export-proof",
        &[
            Entry("file.export_proof.reader"),
            Entry("file.export_proof.scheme"),
            Entry("file.export_proof.dummy"),
        ],
    ),
    Submenu(
        "menu-export-data",
        &[
            Entry("file.export_data.jdf"),
            Entry("file.export_data.xjdf"),
            Entry("file.export_data.xjdf_zip"),
            Entry("file.export_data.ppf"),
            Entry("file.export_data.cut_dxf"),
            Entry("file.export_data.cut_svg"),
            Entry("file.export_data.cut_csv"),
            Entry("file.export_data.cut_plan"),
            Entry("file.export_data.report"),
            Entry("file.export_data.report_html"),
        ],
    ),
    Separator,
    Entry("file.settings"),
    Entry("file.quit"),
];

const EDIT: &[MenuNode] = &[
    Entry("edit.undo"),
    Entry("edit.redo"),
    Entry("edit.last_step_values"),
    Separator,
    Entry("edit.cut"),
    Entry("edit.copy"),
    Entry("edit.paste"),
    Entry("edit.duplicate"),
    Entry("edit.delete"),
    Separator,
    Entry("edit.select_all"),
    Entry("edit.select_none"),
    Entry("edit.invert_selection"),
    Submenu(
        "menu-select-similar",
        &[
            Entry("edit.select_similar.same_page"),
            Entry("edit.select_similar.same_row"),
            Entry("edit.select_similar.same_column"),
            Entry("edit.select_similar.with_issues"),
            Entry("edit.select_similar.overrides"),
        ],
    ),
    Separator,
    Entry("edit.command_palette"),
    Entry("edit.shortcuts"),
];

const JOB: &[MenuNode] = &[
    Entry("job.info"),
    Separator,
    Submenu(
        "menu-add-part",
        &[
            Entry("job.add_part.cover"),
            Entry("job.add_part.body"),
            Entry("job.add_part.insert"),
            Entry("job.add_part.jacket"),
            Entry("job.add_part.flat"),
        ],
    ),
    Submenu(
        "menu-new-layout",
        &[
            Entry("job.new_layout.signature"),
            Entry("job.new_layout.step_repeat"),
            Entry("job.new_layout.cut_stack"),
            Entry("job.new_layout.nup"),
            Entry("job.new_layout.gang"),
            Entry("job.new_layout.tiling"),
            Entry("job.new_layout.manual"),
        ],
    ),
    Entry("job.suggest"),
    Entry("job.apply_template"),
    Entry("job.duplicate_layout"),
    Entry("job.delete_layout"),
    Entry("job.distribute_pages"),
    Separator,
    Submenu(
        "menu-variable-data",
        &[
            Entry("job.data.source"),
            Entry("job.data.fields"),
            Entry("job.data.preview"),
            Entry("job.data.check"),
        ],
    ),
    Separator,
    Entry("job.check"),
    Entry("job.stats"),
];

const PAGES: &[MenuNode] = &[
    Entry("pages.add"),
    Entry("pages.insert_blank"),
    Entry("pages.replace"),
    Entry("pages.move_to"),
    Entry("pages.duplicate"),
    Entry("pages.delete"),
    Separator,
    Entry("pages.reverse"),
    Submenu(
        "cmd-pages-assign-part",
        &[
            List("pages.assign_part"),
            Separator,
            Entry("pages.assign_part.new"),
        ],
    ),
    Entry("pages.split_spreads"),
    Separator,
    Submenu(
        "menu-rotate",
        &[
            Entry("pages.rotate.cw"),
            Entry("pages.rotate.ccw"),
            Entry("pages.rotate.r180"),
            Entry("pages.rotate.auto"),
        ],
    ),
    Submenu(
        "menu-scale",
        &[
            Entry("pages.scale.none"),
            Entry("pages.scale.fit"),
            Entry("pages.scale.fill"),
            Entry("pages.scale.stretch"),
            Entry("pages.scale.percent"),
        ],
    ),
    Entry("pages.edit_boxes"),
    Submenu(
        "menu-bleed",
        &[
            Entry("pages.bleed.mirror"),
            Entry("pages.bleed.stretch"),
            Entry("pages.bleed.scale"),
            Entry("pages.bleed.remove"),
        ],
    ),
    Entry("pages.set_as_back"),
    Entry("pages.reset_adjust"),
    Separator,
    Entry("pages.open_source"),
];

const SHEET: &[MenuNode] = &[
    Entry("sheet.press_paper"),
    Submenu(
        "menu-sheet-format",
        &[
            List("sheet.format"),
            Separator,
            Entry("sheet.format.from_layout"),
        ],
    ),
    Entry("sheet.orientation"),
    Submenu(
        "menu-work-style",
        &[
            Entry("sheet.work_style.simplex"),
            Entry("sheet.work_style.work_and_back"),
            Entry("sheet.work_style.work_and_turn"),
            Entry("sheet.work_style.work_and_tumble"),
            Entry("sheet.work_style.perfecting"),
            Entry("sheet.work_style.work_and_twist"),
        ],
    ),
    Entry("sheet.plate"),
    Submenu(
        "menu-slots",
        &[
            Entry("sheet.slots.insert_row"),
            Entry("sheet.slots.insert_col"),
            Entry("sheet.slots.delete_row"),
            Entry("sheet.slots.delete_col"),
            Separator,
            Entry("sheet.slots.duplicate_right"),
            Entry("sheet.slots.duplicate_below"),
            Separator,
            Entry("sheet.slots.rotate"),
            Entry("sheet.slots.swap"),
            Entry("sheet.slots.fit_to_page"),
        ],
    ),
    Submenu(
        "menu-align",
        &[
            Entry("sheet.align.left"),
            Entry("sheet.align.center_h"),
            Entry("sheet.align.right"),
            Entry("sheet.align.top"),
            Entry("sheet.align.center_v"),
            Entry("sheet.align.bottom"),
            Separator,
            Entry("sheet.align.distribute_h"),
            Entry("sheet.align.distribute_v"),
        ],
    ),
    Entry("sheet.fold_scheme"),
    Entry("sheet.signature_plan"),
    Entry("sheet.creep"),
    Entry("sheet.duplex_registration"),
    Entry("sheet.reset_overrides"),
    Separator,
    Entry("sheet.next"),
    Entry("sheet.previous"),
    Entry("sheet.first"),
    Entry("sheet.last"),
    Entry("sheet.flip"),
];

const MARKS: &[MenuNode] = &[
    Submenu("cmd-marks-apply-set", &[List("marks.apply_set")]),
    Submenu(
        "menu-add-mark",
        &[
            Submenu(
                "menu-marks-cut-fold",
                &[
                    Entry("marks.add.crop"),
                    Entry("marks.add.bleed"),
                    Entry("marks.add.fold"),
                    Entry("marks.add.collating"),
                ],
            ),
            Submenu(
                "menu-marks-register",
                &[
                    Entry("marks.add.registration"),
                    Entry("marks.add.center"),
                    Entry("marks.add.side_lay"),
                    Entry("marks.add.gripper"),
                    Entry("marks.add.color_bar"),
                ],
            ),
            Submenu(
                "menu-marks-label",
                &[
                    Entry("marks.add.sheet_info"),
                    Entry("marks.add.text"),
                    Entry("marks.add.numbering"),
                    Entry("marks.add.barcode"),
                ],
            ),
            Submenu(
                "menu-marks-graphic",
                &[
                    Entry("marks.add.shape"),
                    Entry("marks.add.image"),
                    Entry("marks.add.pdf"),
                ],
            ),
            Submenu(
                "menu-marks-cutters",
                &[Entry("marks.add.cutter_registration")],
            ),
        ],
    ),
    Entry("marks.save_set"),
    Separator,
    Entry("marks.toggle_all"),
    Entry("marks.stacking.above"),
    Entry("marks.stacking.below"),
    Separator,
    Entry("marks.library"),
];

const VIEW: &[MenuNode] = &[
    Submenu(
        "menu-zoom",
        &[
            Entry("view.zoom_in"),
            Entry("view.zoom_out"),
            Entry("view.zoom_fit"),
            Entry("view.zoom_100"),
            Entry("view.zoom_selection"),
        ],
    ),
    Submenu(
        "menu-view-mode",
        &[
            Entry("view.mode.sheet"),
            Entry("view.mode.overview"),
            Entry("view.mode.reader"),
            Entry("view.mode.scheme"),
            Entry("view.mode.output_preview"),
            Entry("view.mode.separations"),
            Entry("view.mode.3d"),
        ],
    ),
    Submenu(
        "menu-side",
        &[
            Entry("view.side.front"),
            Entry("view.side.back"),
            Separator,
            Entry("view.side.side_by_side"),
            Entry("view.side.see_through"),
        ],
    ),
    Submenu(
        "menu-overlays",
        &[
            Entry("view.overlay.thumbnails"),
            Entry("view.overlay.folios"),
            Entry("view.overlay.bleed"),
            Entry("view.overlay.dimensions"),
            Entry("view.overlay.cut_lines"),
            Entry("view.overlay.fold_lines"),
            Entry("view.overlay.marks"),
            Entry("view.overlay.printable"),
            Entry("view.overlay.gripper"),
            Entry("view.overlay.grain"),
            Entry("view.overlay.creep"),
            Entry("view.overlay.head"),
            Entry("view.overlay.rulers"),
            Entry("view.overlay.guides"),
            Entry("view.overlay.grid"),
            Entry("view.overlay.issues"),
            Entry("view.overlay.navigator"),
            Separator,
            Submenu(
                "menu-overlay-presets",
                &[
                    Entry("view.overlay_preset.minimal"),
                    Entry("view.overlay_preset.standard"),
                    Entry("view.overlay_preset.all"),
                ],
            ),
        ],
    ),
    Submenu(
        "menu-snap",
        &[
            Entry("view.snap.guides"),
            Entry("view.snap.slots"),
            Entry("view.snap.paper"),
            Entry("view.snap.centres"),
            Entry("view.snap.printable"),
        ],
    ),
    Submenu(
        "menu-guides",
        &[
            Entry("view.guides.show"),
            Entry("view.guides.lock"),
            Entry("view.guides.clear"),
        ],
    ),
    Submenu(
        "menu-ruler-origin",
        &[
            Entry("view.ruler_origin.sheet_bottom_left"),
            Entry("view.ruler_origin.sheet_top_left"),
            Entry("view.ruler_origin.plate_bottom_left"),
            Entry("view.ruler_origin.plate_top_left"),
            Entry("view.ruler_origin.printable_bottom_left"),
            Entry("view.ruler_origin.printable_top_left"),
        ],
    ),
    Separator,
    Submenu(
        "menu-theme",
        &[
            Entry("view.theme.dark"),
            Entry("view.theme.light"),
            Entry("view.theme.system"),
            Entry("view.theme.high_contrast"),
        ],
    ),
    Submenu("cmd-view-ui-scale", &[List("view.ui_scale")]),
    Separator,
    Entry("view.focus_mode"),
    Entry("view.fullscreen"),
];

const WINDOW: &[MenuNode] = &[
    Submenu(
        "menu-workspace",
        &[
            List("window.workspace"),
            Separator,
            Entry("window.workspace.save_as"),
            Entry("window.workspace.reset"),
            Entry("window.workspace.manage"),
        ],
    ),
    Submenu("menu-panels", &[List("window.panel")]),
    Separator,
    Entry("window.new"),
    Entry("window.reset_layout"),
];

const AUTOMATION: &[MenuNode] = &[
    Entry("automation.hotfolders"),
    Entry("automation.service_start"),
    Entry("automation.service_stop"),
    Entry("automation.run_in_app"),
    Entry("automation.queue"),
    Separator,
    Entry("automation.copy_cli"),
    Entry("automation.export_job_schema"),
];

const HELP: &[MenuNode] = &[
    Entry("help.context"),
    Entry("help.manual"),
    Entry("help.shortcuts"),
    Entry("help.tour"),
    Entry("help.examples"),
    Entry("help.whats_new"),
    Separator,
    Entry("help.report_bug"),
    Entry("help.diagnostics"),
    Entry("help.clear_cache"),
    Entry("help.check_updates"),
    Separator,
    Entry("help.licenses"),
    Entry("help.about"),
];

/// The menu bar: one submenu per menu, in order (File to Help).
pub const MENU: &[MenuNode] = &[
    Submenu("menu-file", FILE),
    Submenu("menu-edit", EDIT),
    Submenu("menu-job", JOB),
    Submenu("menu-pages", PAGES),
    Submenu("menu-sheet", SHEET),
    Submenu("menu-marks", MARKS),
    Submenu("menu-view", VIEW),
    Submenu("menu-window", WINDOW),
    Submenu("menu-automation", AUTOMATION),
    Submenu("menu-help", HELP),
];

/// Every command and list command of the tree, in menu order, with the key of the top-level menu
/// it sits in.
#[must_use]
pub fn walk() -> Vec<(&'static str, &'static CommandSpec)> {
    fn rec(
        nodes: &'static [MenuNode],
        top: &'static str,
        out: &mut Vec<(&'static str, &'static CommandSpec)>,
    ) {
        for node in nodes {
            match node {
                Entry(id) | List(id) => {
                    let spec = registry::get(id)
                        .unwrap_or_else(|| panic!("menu entry {id} is not a registered command"));
                    out.push((top, spec));
                }
                Submenu(_, inner) => rec(inner, top, out),
                Separator => {}
            }
        }
    }
    let mut out = Vec::new();
    for node in MENU {
        if let Submenu(title, inner) = node {
            rec(inner, title, &mut out);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use spork_i18n::Lang;

    use super::*;
    use crate::commands::registry::all;
    use crate::texts::Texts;

    fn submenu_titles(nodes: &'static [MenuNode], out: &mut Vec<&'static str>) {
        for node in nodes {
            if let Submenu(title, inner) = node {
                out.push(title);
                submenu_titles(inner, out);
            }
        }
    }

    /// Spec `commands.md` 15 no. 1.
    #[test]
    fn every_menu_entry_is_registered() {
        let mut seen = BTreeSet::new();
        for (_, spec) in walk() {
            assert!(
                seen.insert(spec.id),
                "{} appears twice in the menus",
                spec.id
            );
        }
        let visible: BTreeSet<_> = all().iter().filter(|c| !c.hidden).map(|c| c.id).collect();
        let missing: Vec<_> = visible.difference(&seen).collect();
        assert!(
            missing.is_empty(),
            "commands without a menu entry: {missing:?}"
        );
        let hidden: Vec<_> = seen.difference(&visible).collect();
        assert!(hidden.is_empty(), "hidden commands in a menu: {hidden:?}");
    }

    #[test]
    fn list_nodes_are_list_commands_and_the_other_way_round() {
        fn rec(nodes: &'static [MenuNode]) {
            for node in nodes {
                match node {
                    List(id) => assert!(registry::get(id).unwrap().list, "{id} is no list"),
                    Entry(id) => assert!(!registry::get(id).unwrap().list, "{id} must be a List"),
                    Submenu(_, inner) => rec(inner),
                    Separator => {}
                }
            }
        }
        rec(MENU);
    }

    #[test]
    fn a_command_sits_in_the_menu_of_its_group() {
        for (top, spec) in walk() {
            assert_eq!(
                top,
                spec.group.title_key(),
                "{} is in the wrong menu",
                spec.id
            );
        }
    }

    #[test]
    fn the_menus_are_in_the_order_of_the_spec() {
        let tops: Vec<_> = MENU
            .iter()
            .map(|n| match n {
                Submenu(t, _) => *t,
                _ => panic!("the menu bar holds only menus"),
            })
            .collect();
        assert_eq!(
            tops,
            [
                "menu-file",
                "menu-edit",
                "menu-job",
                "menu-pages",
                "menu-sheet",
                "menu-marks",
                "menu-view",
                "menu-window",
                "menu-automation",
                "menu-help"
            ]
        );
    }

    #[test]
    fn menus_start_and_end_with_entries_and_have_no_double_separators() {
        fn rec(nodes: &'static [MenuNode]) {
            assert!(
                !matches!(nodes.first(), Some(Separator)),
                "leading separator"
            );
            assert!(
                !matches!(nodes.last(), Some(Separator)),
                "trailing separator"
            );
            for pair in nodes.windows(2) {
                assert!(
                    !(matches!(pair[0], Separator) && matches!(pair[1], Separator)),
                    "two separators in a row"
                );
            }
            for node in nodes {
                if let Submenu(_, inner) = node {
                    rec(inner);
                }
            }
        }
        rec(MENU);
    }

    #[test]
    fn every_submenu_has_a_title_in_both_languages() {
        let mut titles = Vec::new();
        submenu_titles(MENU, &mut titles);
        assert!(titles.len() > 40);
        for lang in Lang::ALL {
            let texts = Texts::new(lang);
            for title in &titles {
                assert!(texts.has(title), "{lang}: {title}");
            }
        }
    }

    #[test]
    fn the_application_menu_commands_are_in_the_tree() {
        let ids: BTreeSet<_> = walk().into_iter().map(|(_, s)| s.id).collect();
        for id in APP_MENU_COMMANDS {
            assert!(ids.contains(id), "{id}");
        }
    }
}
