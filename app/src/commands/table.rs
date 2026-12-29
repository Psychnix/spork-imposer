// SPDX-License-Identifier: GPL-3.0-or-later

//! The command table: every command of the program in menu order (spec `commands.md`).
//! Titles and search words are Fluent messages `cmd-<id>` and `cmd-<id>-keywords` with `.` and
//! `_` of the id written as `-` (`resources/i18n/<lang>/commands.ftl`).

use super::condition::{CUT_COPY, Condition, GenKind, Kind, OPEN_SOURCE};
use super::registry::{CommandSpec, Group::*, P_DEGREES, P_PERCENT, cmd};

/// All commands.
pub(super) const COMMANDS: &[CommandSpec] = &[
    cmd("file.new", File, &["Mod+N"], &[Condition::Always]),
    cmd(
        "file.new_from_template",
        File,
        &["Mod+Shift+N"],
        &[Condition::Always],
    ),
    cmd("file.open", File, &["Mod+O"], &[Condition::Always]),
    cmd("file.open_recent", File, &[], &[Condition::Always]).list(),
    cmd(
        "file.close",
        File,
        &["Mod+W"],
        &[Condition::Doc, Condition::NoTx],
    ),
    cmd(
        "file.save",
        File,
        &["Mod+S"],
        &[Condition::Writable, Condition::NoTx],
    ),
    cmd(
        "file.save_as",
        File,
        &["Mod+Shift+S"],
        &[Condition::Doc, Condition::NoTx],
    ),
    cmd("file.save_as_template", File, &[], &[Condition::Doc]),
    cmd("file.pack", File, &[], &[Condition::Doc]),
    cmd("file.add_sources", File, &["Mod+I"], &[Condition::Writable]).edits(),
    cmd(
        "file.replace_source",
        File,
        &[],
        &[Condition::Writable, Condition::Sel1(Kind::Source)],
    )
    .edits(),
    cmd("file.check_links", File, &[], &[Condition::Doc]),
    cmd(
        "file.export",
        File,
        &["Mod+E"],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd(
        "file.export_profile",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    )
    .list(),
    cmd(
        "file.export_proof.reader",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd(
        "file.export_proof.scheme",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd(
        "file.export_proof.dummy",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd(
        "file.export_data.jdf",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd(
        "file.export_data.xjdf",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd(
        "file.export_data.xjdf_zip",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd(
        "file.export_data.ppf",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd(
        "file.export_data.cut_dxf",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd(
        "file.export_data.cut_svg",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd(
        "file.export_data.cut_csv",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd(
        "file.export_data.cut_plan",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd(
        "file.export_data.report",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd(
        "file.export_data.report_html",
        File,
        &[],
        &[Condition::Doc, Condition::NoExport],
    ),
    cmd("file.settings", File, &["Mod+,"], &[Condition::Always]),
    cmd("file.quit", File, &["Mod+Q"], &[Condition::Always]),
    cmd("edit.undo", Edit, &["Mod+Z"], &[Condition::CanUndo]),
    cmd(
        "edit.redo",
        Edit,
        &["Mod+Shift+Z", "Mod+Y"],
        &[Condition::CanRedo],
    ),
    cmd("edit.last_step_values", Edit, &[], &[Condition::CanUndo]),
    cmd("edit.cut", Edit, &["Mod+X"], &[CUT_COPY]).edits(),
    cmd("edit.copy", Edit, &["Mod+C"], &[CUT_COPY]),
    cmd(
        "edit.paste",
        Edit,
        &["Mod+V"],
        &[Condition::Clipboard, Condition::Layout],
    )
    .edits(),
    cmd("edit.duplicate", Edit, &["Mod+D"], &[CUT_COPY]).edits(),
    cmd("edit.delete", Edit, &["Delete"], &[Condition::Selection]).edits(),
    cmd("edit.select_all", Edit, &["Mod+A"], &[Condition::Doc]),
    cmd(
        "edit.select_none",
        Edit,
        &["Mod+Shift+A"],
        &[Condition::Doc],
    ),
    cmd("edit.invert_selection", Edit, &[], &[Condition::Doc]),
    cmd(
        "edit.select_similar.same_page",
        Edit,
        &[],
        &[Condition::Sel(Kind::Slot)],
    ),
    cmd(
        "edit.select_similar.same_row",
        Edit,
        &[],
        &[Condition::Sel(Kind::Slot)],
    ),
    cmd(
        "edit.select_similar.same_column",
        Edit,
        &[],
        &[Condition::Sel(Kind::Slot)],
    ),
    cmd(
        "edit.select_similar.with_issues",
        Edit,
        &[],
        &[Condition::Layout],
    ),
    cmd(
        "edit.select_similar.overrides",
        Edit,
        &[],
        &[Condition::Layout],
    ),
    cmd(
        "edit.command_palette",
        Edit,
        &["Mod+K"],
        &[Condition::Always],
    ),
    cmd("edit.shortcuts", Edit, &[], &[Condition::Always]),
    cmd("job.info", Job, &[], &[Condition::Doc]),
    cmd("job.add_part.cover", Job, &[], &[Condition::Writable]).edits(),
    cmd("job.add_part.body", Job, &[], &[Condition::Writable]).edits(),
    cmd("job.add_part.insert", Job, &[], &[Condition::Writable]).edits(),
    cmd("job.add_part.jacket", Job, &[], &[Condition::Writable]).edits(),
    cmd("job.add_part.flat", Job, &[], &[Condition::Writable]).edits(),
    cmd("job.new_layout.signature", Job, &[], &[Condition::Writable]).edits(),
    cmd(
        "job.new_layout.step_repeat",
        Job,
        &[],
        &[Condition::Writable],
    )
    .edits(),
    cmd("job.new_layout.cut_stack", Job, &[], &[Condition::Writable]).edits(),
    cmd("job.new_layout.nup", Job, &[], &[Condition::Writable]).edits(),
    cmd("job.new_layout.gang", Job, &[], &[Condition::Writable]).edits(),
    cmd("job.new_layout.tiling", Job, &[], &[Condition::Writable]).edits(),
    cmd("job.new_layout.manual", Job, &[], &[Condition::Writable]).edits(),
    cmd("job.suggest", Job, &["Mod+L"], &[Condition::Writable]),
    cmd("job.apply_template", Job, &[], &[Condition::Writable]).edits(),
    cmd("job.duplicate_layout", Job, &[], &[Condition::Layout]).edits(),
    cmd("job.delete_layout", Job, &[], &[Condition::Layout]).edits(),
    cmd("job.distribute_pages", Job, &[], &[Condition::Doc]),
    cmd("job.data.source", Job, &[], &[Condition::Writable]).edits(),
    cmd("job.data.fields", Job, &[], &[Condition::Data]),
    cmd("job.data.preview", Job, &[], &[Condition::Data]),
    cmd("job.data.check", Job, &[], &[Condition::Data]),
    // The actions of the panel "Falzschema-Editor" (`panels-domain.md` 4.6): in the palette, in
    // no menu.
    cmd(
        "panel.fold_editor.apply",
        Sheet,
        &[],
        &[Condition::Doc, Condition::Writable],
    )
    .edits()
    .hidden(),
    cmd(
        "panel.fold_editor.new",
        Sheet,
        &[],
        &[Condition::Doc, Condition::Writable],
    )
    .edits()
    .hidden(),
    cmd(
        "panel.fold_editor.save_to_library",
        Sheet,
        &[],
        &[Condition::Doc],
    )
    .hidden(),
    cmd("panel.fold_editor.show_3d", Sheet, &[], &[Condition::Doc]).hidden(),
    // The actions of the panel "Variable Daten" (`panels-domain.md` 3.4): in the palette, in no
    // menu.
    cmd("panel.variable_data.reload", Job, &[], &[Condition::Data]).hidden(),
    cmd(
        "panel.variable_data.remove",
        Job,
        &[],
        &[Condition::Data, Condition::Writable],
    )
    .edits()
    .hidden(),
    cmd(
        "panel.variable_data.add_text_mark",
        Marks,
        &[],
        &[Condition::Data, Condition::Layout, Condition::Writable],
    )
    .edits()
    .hidden(),
    // The buttons of the panels "Sammelform", "Schnittplan" and "Ausgabe" (`panels-domain.md`
    // 8, 10, 11): in the palette, in no menu.
    cmd(
        "panel.gang.add_item",
        Job,
        &[],
        &[Condition::Gen(GenKind::Gang)],
    )
    .edits()
    .hidden(),
    cmd(
        "panel.gang.add_product",
        Job,
        &[],
        &[Condition::Gen(GenKind::Gang)],
    )
    .edits()
    .hidden(),
    cmd(
        "panel.cut_plan.show_in_canvas",
        Sheet,
        &[],
        &[Condition::Layout],
    )
    .hidden(),
    cmd("panel.output.apply_profile", File, &[], &[Condition::Doc])
        .edits()
        .hidden(),
    cmd(
        "panel.output.save_profile",
        File,
        &[],
        &[Condition::Writable],
    )
    .hidden(),
    cmd(
        "panel.output.update_profile",
        File,
        &[],
        &[Condition::Writable],
    )
    .hidden(),
    cmd("panel.output.choose_dir", File, &[], &[Condition::Doc]).hidden(),
    cmd("panel.output.reveal", File, &[], &[Condition::Doc]).hidden(),
    cmd("job.check", Job, &["Mod+Shift+P"], &[Condition::Doc]),
    cmd("job.stats", Job, &[], &[Condition::Doc]),
    cmd("pages.add", Pages, &[], &[Condition::Writable]).edits(),
    cmd(
        "pages.insert_blank",
        Pages,
        &["Mod+Shift+B"],
        &[Condition::Writable],
    )
    .edits(),
    cmd("pages.replace", Pages, &[], &[Condition::Sel1(Kind::Page)]).edits(),
    cmd("pages.move_to", Pages, &[], &[Condition::Sel(Kind::Page)]).edits(),
    cmd("pages.duplicate", Pages, &[], &[Condition::Sel(Kind::Page)]).edits(),
    cmd("pages.delete", Pages, &[], &[Condition::Sel(Kind::Page)]).edits(),
    cmd("pages.reverse", Pages, &[], &[Condition::Doc]).edits(),
    cmd(
        "pages.assign_part",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits()
    .list(),
    cmd(
        "pages.assign_part.new",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd(
        "pages.split_spreads",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd(
        "pages.rotate.cw",
        Pages,
        &["Mod+R"],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd(
        "pages.rotate.ccw",
        Pages,
        &["Mod+Shift+R"],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd(
        "pages.rotate.r180",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd(
        "pages.rotate.auto",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd(
        "pages.scale.none",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd("pages.scale.fit", Pages, &[], &[Condition::Sel(Kind::Page)]).edits(),
    cmd(
        "pages.scale.fill",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd(
        "pages.scale.stretch",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd(
        "pages.scale.percent",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits()
    .param(&[P_PERCENT]),
    cmd(
        "pages.edit_boxes",
        Pages,
        &[],
        &[Condition::Sel1(Kind::Page)],
    ),
    cmd(
        "pages.bleed.mirror",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd(
        "pages.bleed.stretch",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd(
        "pages.bleed.scale",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd(
        "pages.bleed.remove",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd(
        "pages.set_as_back",
        Pages,
        &[],
        &[
            Condition::Sel1(Kind::Page),
            Condition::Gen(GenKind::StepRepeat),
        ],
    )
    .edits(),
    cmd(
        "pages.reset_adjust",
        Pages,
        &[],
        &[Condition::Sel(Kind::Page)],
    )
    .edits(),
    cmd("pages.open_source", Pages, &[], &[OPEN_SOURCE]),
    cmd("sheet.press_paper", Sheet, &[], &[Condition::Layout]),
    cmd("sheet.format", Sheet, &[], &[Condition::Layout])
        .edits()
        .list(),
    cmd("sheet.format.from_layout", Sheet, &[], &[Condition::Layout]).edits(),
    cmd("sheet.orientation", Sheet, &[], &[Condition::Layout]).edits(),
    cmd("sheet.work_style.simplex", Sheet, &[], &[Condition::Layout])
        .edits()
        .radio("work_style"),
    cmd(
        "sheet.work_style.work_and_back",
        Sheet,
        &[],
        &[Condition::Layout],
    )
    .edits()
    .radio("work_style"),
    cmd(
        "sheet.work_style.work_and_turn",
        Sheet,
        &[],
        &[Condition::Layout],
    )
    .edits()
    .radio("work_style"),
    cmd(
        "sheet.work_style.work_and_tumble",
        Sheet,
        &[],
        &[Condition::Layout],
    )
    .edits()
    .radio("work_style"),
    cmd(
        "sheet.work_style.perfecting",
        Sheet,
        &[],
        &[Condition::Layout],
    )
    .edits()
    .radio("work_style"),
    cmd(
        "sheet.work_style.work_and_twist",
        Sheet,
        &[],
        &[Condition::Layout],
    )
    .edits()
    .radio("work_style"),
    cmd("sheet.plate", Sheet, &[], &[Condition::Layout]),
    cmd("sheet.slots.insert_row", Sheet, &[], &[Condition::Grid]).edits(),
    cmd("sheet.slots.insert_col", Sheet, &[], &[Condition::Grid]).edits(),
    cmd("sheet.slots.delete_row", Sheet, &[], &[Condition::Grid]).edits(),
    cmd("sheet.slots.delete_col", Sheet, &[], &[Condition::Grid]).edits(),
    cmd(
        "sheet.slots.duplicate_right",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Manual), Condition::Sel(Kind::Slot)],
    )
    .edits(),
    cmd(
        "sheet.slots.duplicate_below",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Manual), Condition::Sel(Kind::Slot)],
    )
    .edits(),
    cmd(
        "sheet.slots.rotate",
        Sheet,
        &[],
        &[Condition::Sel(Kind::Slot)],
    )
    .edits()
    .param(&[P_DEGREES]),
    cmd(
        "sheet.slots.swap",
        Sheet,
        &[],
        &[Condition::SlotsExactly(2)],
    )
    .edits(),
    cmd(
        "sheet.slots.fit_to_page",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Manual), Condition::Sel(Kind::Slot)],
    )
    .edits(),
    cmd(
        "sheet.align.left",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Manual), Condition::Slots(2)],
    )
    .edits(),
    cmd(
        "sheet.align.center_h",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Manual), Condition::Slots(2)],
    )
    .edits(),
    cmd(
        "sheet.align.right",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Manual), Condition::Slots(2)],
    )
    .edits(),
    cmd(
        "sheet.align.top",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Manual), Condition::Slots(2)],
    )
    .edits(),
    cmd(
        "sheet.align.center_v",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Manual), Condition::Slots(2)],
    )
    .edits(),
    cmd(
        "sheet.align.bottom",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Manual), Condition::Slots(2)],
    )
    .edits(),
    cmd(
        "sheet.align.distribute_h",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Manual), Condition::Slots(3)],
    )
    .edits(),
    cmd(
        "sheet.align.distribute_v",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Manual), Condition::Slots(3)],
    )
    .edits(),
    cmd(
        "sheet.fold_scheme",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Signature)],
    ),
    cmd(
        "sheet.signature_plan",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Signature)],
    ),
    cmd(
        "sheet.creep",
        Sheet,
        &[],
        &[Condition::Gen(GenKind::Signature)],
    ),
    cmd(
        "sheet.duplex_registration",
        Sheet,
        &[],
        &[Condition::Layout],
    ),
    cmd("sheet.reset_overrides", Sheet, &[], &[Condition::Layout]).edits(),
    cmd("sheet.next", Sheet, &["PageDown"], &[Condition::Layout]),
    cmd("sheet.previous", Sheet, &["PageUp"], &[Condition::Layout]),
    cmd(
        "sheet.first",
        Sheet,
        &["Home"],
        &[Condition::Layout, Condition::NoTextFocus],
    ),
    cmd(
        "sheet.last",
        Sheet,
        &["End"],
        &[Condition::Layout, Condition::NoTextFocus],
    ),
    cmd(
        "sheet.flip",
        Sheet,
        &["F"],
        &[Condition::Layout, Condition::NoTextFocus],
    ),
    cmd("marks.apply_set", Marks, &[], &[Condition::Writable])
        .edits()
        .list(),
    cmd("marks.add.crop", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.bleed", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.fold", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.collating", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.registration", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.center", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.side_lay", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.gripper", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.color_bar", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.sheet_info", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.text", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.numbering", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.barcode", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.shape", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.image", Marks, &[], &[Condition::Layout]).edits(),
    cmd("marks.add.pdf", Marks, &[], &[Condition::Layout]).edits(),
    cmd(
        "marks.add.cutter_registration",
        Marks,
        &[],
        &[Condition::Layout],
    )
    .edits(),
    cmd("marks.save_set", Marks, &[], &[Condition::Layout]),
    cmd(
        "marks.toggle_all",
        Marks,
        &["Mod+Shift+M"],
        &[Condition::Doc],
    )
    .toggle()
    .alias("view.overlay.marks"),
    cmd(
        "marks.stacking.above",
        Marks,
        &[],
        &[Condition::Sel(Kind::Mark)],
    )
    .edits(),
    cmd(
        "marks.stacking.below",
        Marks,
        &[],
        &[Condition::Sel(Kind::Mark)],
    )
    .edits(),
    cmd("marks.library", Marks, &[], &[Condition::Always]),
    // The actions of the panel "Marken" (`panels-domain.md` 2.4.3): in the palette, in no menu.
    cmd(
        "panel.marks.move_up",
        Marks,
        &[],
        &[Condition::Sel(Kind::Mark)],
    )
    .edits()
    .hidden(),
    cmd(
        "panel.marks.move_down",
        Marks,
        &[],
        &[Condition::Sel(Kind::Mark)],
    )
    .edits()
    .hidden(),
    cmd(
        "panel.marks.detach",
        Marks,
        &[],
        &[Condition::Sel(Kind::Mark)],
    )
    .edits()
    .hidden(),
    cmd(
        "panel.marks.save_to_library",
        Marks,
        &[],
        &[Condition::Sel(Kind::Mark)],
    )
    .hidden(),
    cmd(
        "panel.marks.show_in_canvas",
        Marks,
        &[],
        &[Condition::Sel(Kind::Mark)],
    )
    .hidden(),
    cmd(
        "panel.marks.duplicate",
        Marks,
        &[],
        &[Condition::Sel(Kind::Mark)],
    )
    .edits()
    .hidden(),
    cmd(
        "panel.marks.delete",
        Marks,
        &[],
        &[Condition::Sel(Kind::Mark)],
    )
    .edits()
    .hidden(),
    cmd("panel.stats.compare", Job, &[], &[Condition::Doc]).hidden(),
    cmd("panel.stats.copy", Job, &[], &[Condition::Doc]).hidden(),
    cmd(
        "panel.registration.export_test",
        Sheet,
        &[],
        &[Condition::Layout],
    )
    .hidden(),
    cmd(
        "panel.registration.calibrate",
        Sheet,
        &[],
        &[Condition::Layout],
    )
    .hidden(),
    cmd(
        "panel.registration.apply_layout",
        Sheet,
        &[],
        &[Condition::Layout],
    )
    .edits()
    .hidden(),
    cmd(
        "panel.registration.save_press",
        Sheet,
        &[],
        &[Condition::Layout],
    )
    .hidden(),
    cmd("panel.marks.unpack_set", Marks, &[], &[Condition::Layout])
        .edits()
        .hidden(),
    cmd("panel.marks.remove_set", Marks, &[], &[Condition::Layout])
        .edits()
        .hidden(),
    cmd("view.zoom_in", View, &["Mod+Plus"], &[Condition::Doc]),
    cmd("view.zoom_out", View, &["Mod+Minus"], &[Condition::Doc]),
    cmd("view.zoom_fit", View, &["Mod+0"], &[Condition::Doc]),
    cmd("view.zoom_100", View, &["Mod+1"], &[Condition::Doc]),
    cmd("view.zoom_selection", View, &["Mod+2"], &[Condition::Doc]),
    cmd(
        "view.mode.sheet",
        View,
        &["1"],
        &[Condition::Doc, Condition::NoTextFocus],
    )
    .radio("mode"),
    cmd(
        "view.mode.overview",
        View,
        &["2"],
        &[Condition::Doc, Condition::NoTextFocus],
    )
    .radio("mode"),
    cmd(
        "view.mode.reader",
        View,
        &["3"],
        &[Condition::Doc, Condition::NoTextFocus],
    )
    .radio("mode"),
    cmd(
        "view.mode.scheme",
        View,
        &["4"],
        &[Condition::Doc, Condition::NoTextFocus],
    )
    .radio("mode"),
    cmd(
        "view.mode.output_preview",
        View,
        &["5"],
        &[Condition::Doc, Condition::NoTextFocus],
    )
    .radio("mode"),
    cmd(
        "view.mode.separations",
        View,
        &["6"],
        &[Condition::Doc, Condition::NoTextFocus, Condition::SepWorker],
    )
    .radio("mode"),
    cmd(
        "view.mode.3d",
        View,
        &["7"],
        &[Condition::Doc, Condition::NoTextFocus],
    )
    .radio("mode"),
    cmd("view.side.front", View, &[], &[Condition::Layout]).radio("side"),
    cmd("view.side.back", View, &[], &[Condition::Layout]).radio("side"),
    cmd("view.side.side_by_side", View, &[], &[Condition::Layout]).toggle(),
    cmd("view.side.see_through", View, &[], &[Condition::Layout]).toggle(),
    cmd("view.overlay.thumbnails", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.folios", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.bleed", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.dimensions", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.cut_lines", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.fold_lines", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.marks", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.printable", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.gripper", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.grain", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.creep", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.head", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.rulers", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.guides", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.grid", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.issues", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay.navigator", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.overlay_preset.minimal", View, &[], &[Condition::Doc]),
    cmd("view.overlay_preset.standard", View, &[], &[Condition::Doc]),
    cmd("view.overlay_preset.all", View, &[], &[Condition::Doc]),
    cmd("view.snap.guides", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.snap.slots", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.snap.paper", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.snap.centres", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.snap.printable", View, &[], &[Condition::Doc]).toggle(),
    cmd("view.guides.show", View, &[], &[Condition::Layout])
        .toggle()
        .alias("view.overlay.guides"),
    cmd("view.guides.lock", View, &[], &[Condition::Layout])
        .edits()
        .toggle(),
    cmd("view.guides.clear", View, &[], &[Condition::Layout]).edits(),
    cmd(
        "view.ruler_origin.sheet_bottom_left",
        View,
        &[],
        &[Condition::Always],
    )
    .radio("ruler_origin"),
    cmd(
        "view.ruler_origin.sheet_top_left",
        View,
        &[],
        &[Condition::Always],
    )
    .radio("ruler_origin"),
    cmd(
        "view.ruler_origin.plate_bottom_left",
        View,
        &[],
        &[Condition::Always],
    )
    .radio("ruler_origin"),
    cmd(
        "view.ruler_origin.plate_top_left",
        View,
        &[],
        &[Condition::Always],
    )
    .radio("ruler_origin"),
    cmd(
        "view.ruler_origin.printable_bottom_left",
        View,
        &[],
        &[Condition::Always],
    )
    .radio("ruler_origin"),
    cmd(
        "view.ruler_origin.printable_top_left",
        View,
        &[],
        &[Condition::Always],
    )
    .radio("ruler_origin"),
    cmd("view.theme.dark", View, &[], &[Condition::Always]).radio("theme"),
    cmd("view.theme.light", View, &[], &[Condition::Always]).radio("theme"),
    cmd("view.theme.system", View, &[], &[Condition::Always]).radio("theme"),
    cmd("view.theme.high_contrast", View, &[], &[Condition::Always]).radio("theme"),
    cmd("view.ui_scale", View, &[], &[Condition::Always]).list(),
    cmd(
        "view.ui_scale.up",
        View,
        &["Mod+Alt+Plus"],
        &[Condition::Always],
    )
    .hidden(),
    cmd(
        "view.ui_scale.down",
        View,
        &["Mod+Alt+Minus"],
        &[Condition::Always],
    )
    .hidden(),
    cmd(
        "view.focus_mode",
        View,
        &["Shift+Space"],
        &[Condition::NoTextFocus],
    )
    .toggle(),
    cmd("view.fullscreen", View, &["F11"], &[Condition::Always])
        .toggle()
        .mac(&["Mod+Ctrl+F"]),
    cmd("view.units.mm", View, &[], &[Condition::Always])
        .hidden()
        .radio("units"),
    cmd("view.units.cm", View, &[], &[Condition::Always])
        .hidden()
        .radio("units"),
    cmd("view.units.in", View, &[], &[Condition::Always])
        .hidden()
        .radio("units"),
    cmd("view.units.pt", View, &[], &[Condition::Always])
        .hidden()
        .radio("units"),
    cmd("window.workspace", Window, &[], &[Condition::Always]).list(),
    cmd(
        "window.workspace.save_as",
        Window,
        &[],
        &[Condition::Always],
    ),
    cmd("window.workspace.reset", Window, &[], &[Condition::Always]),
    cmd("window.workspace.manage", Window, &[], &[Condition::Always]),
    cmd("window.panel", Window, &[], &[Condition::Always])
        .toggle()
        .list(),
    cmd("window.new", Window, &["Mod+Shift+W"], &[Condition::Doc]),
    cmd("window.reset_layout", Window, &[], &[Condition::Always]),
    cmd("panel.focus_next", Window, &["F6"], &[Condition::Always]).hidden(),
    cmd(
        "panel.focus_previous",
        Window,
        &["Shift+F6"],
        &[Condition::Always],
    )
    .hidden(),
    cmd("doc.next_tab", Window, &["Ctrl+Tab"], &[Condition::Doc]).hidden(),
    cmd(
        "doc.previous_tab",
        Window,
        &["Ctrl+Shift+Tab"],
        &[Condition::Doc],
    )
    .hidden(),
    cmd(
        "automation.hotfolders",
        Automation,
        &[],
        &[Condition::Always],
    ),
    cmd(
        "automation.service_start",
        Automation,
        &[],
        &[Condition::Always],
    ),
    cmd(
        "automation.service_stop",
        Automation,
        &[],
        &[Condition::Service],
    ),
    cmd("automation.queue", Automation, &[], &[Condition::Service]),
    cmd(
        "automation.run_in_app",
        Automation,
        &[],
        &[Condition::Always],
    ),
    cmd("automation.copy_cli", Automation, &[], &[Condition::Saved]),
    cmd(
        "automation.export_job_schema",
        Automation,
        &[],
        &[Condition::Always],
    ),
    cmd("help.context", Help, &["F1"], &[Condition::Always]),
    cmd("help.manual", Help, &[], &[Condition::Always]),
    cmd("help.shortcuts", Help, &["Mod+/"], &[Condition::Always]),
    cmd("help.tour", Help, &[], &[Condition::Always]),
    cmd("help.examples", Help, &[], &[Condition::Always]),
    cmd("help.whats_new", Help, &[], &[Condition::Always]),
    cmd("help.report_bug", Help, &[], &[Condition::Always]),
    cmd("help.diagnostics", Help, &[], &[Condition::Always]),
    cmd("help.clear_cache", Help, &[], &[Condition::Always]),
    cmd("help.check_updates", Help, &[], &[Condition::Always]),
    cmd("help.licenses", Help, &[], &[Condition::Always]),
    cmd("help.about", Help, &[], &[Condition::Always]),
    cmd(
        "tool.select",
        Tool,
        &["V"],
        &[Condition::Doc, Condition::NoTextFocus],
    )
    .hidden()
    .radio("tool"),
    cmd(
        "tool.hand",
        Tool,
        &["H"],
        &[Condition::Doc, Condition::NoTextFocus],
    )
    .hidden()
    .radio("tool"),
    cmd(
        "tool.zoom",
        Tool,
        &["Z"],
        &[Condition::Doc, Condition::NoTextFocus],
    )
    .hidden()
    .radio("tool"),
    cmd(
        "tool.assign",
        Tool,
        &["A"],
        &[Condition::Layout, Condition::NoTextFocus],
    )
    .hidden()
    .radio("tool"),
    cmd(
        "tool.transform",
        Tool,
        &["T"],
        &[Condition::Gen(GenKind::Manual), Condition::NoTextFocus],
    )
    .hidden()
    .radio("tool"),
    cmd(
        "tool.mark",
        Tool,
        &["M"],
        &[Condition::Layout, Condition::NoTextFocus],
    )
    .hidden()
    .radio("tool"),
    cmd(
        "tool.guide",
        Tool,
        &["G"],
        &[Condition::Layout, Condition::NoTextFocus],
    )
    .hidden()
    .radio("tool"),
    cmd(
        "tool.measure",
        Tool,
        &["I"],
        &[Condition::Doc, Condition::NoTextFocus],
    )
    .hidden()
    .radio("tool"),
    cmd(
        "tool.text",
        Tool,
        &["X"],
        &[Condition::Layout, Condition::NoTextFocus],
    )
    .hidden()
    .radio("tool"),
    cmd("canvas.guide.lock", Canvas, &[], &[Condition::Layout])
        .edits()
        .hidden(),
    cmd("canvas.guide.delete", Canvas, &[], &[Condition::Layout])
        .edits()
        .hidden(),
    cmd(
        "canvas.block.align.center",
        Canvas,
        &[],
        &[Condition::Layout],
    )
    .edits()
    .hidden(),
    cmd(
        "canvas.block.align.gripper",
        Canvas,
        &[],
        &[Condition::Layout],
    )
    .edits()
    .hidden(),
    cmd(
        "canvas.block.align.side_lay",
        Canvas,
        &[],
        &[Condition::Layout],
    )
    .edits()
    .hidden(),
    cmd("canvas.edit_value", Canvas, &[], &[Condition::Doc]).hidden(),
];
