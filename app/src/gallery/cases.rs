// SPDX-License-Identifier: GPL-3.0-or-later

//! The cases of every component: normal (live, a change is taken over), with each origin symbol,
//! with a message, mixed, read only and greyed out. Hover and focus come from the mouse and the
//! keyboard; the tests of the fields and the snapshot with the focus ring cover them.

use egui::{RichText, Ui};
use spork_geom::{Anchor9, Length, Unit};
use spork_model::marks::MarkColor;

use super::{Component, Sample, Values};
use crate::design::icons::Icon;
use crate::design::{self, size, space};
use crate::inspector::fields::{
    Anchor9Field, AssetField, Choice, ColorField, Ctx, GroupEvent, LinkedInsets, ListEvent,
    ListField, Message, NumberEvent, NumberField, NumberKind, Origin, PageRefEvent, PageRefField,
    PointField, PresetEvent, PresetHeader, Row, Segment, Segmented, Select, SizeField, Switch,
    TagsField, TextEvent, TextField, TextKind, Value,
};

/// The origin symbols with the name of the case they show.
const ORIGINS: [(Origin, &str); 4] = [
    (Origin::Manual, "gallery-case-origin-manual"),
    (Origin::Computed, "gallery-case-origin-computed"),
    (Origin::Preset, "gallery-case-origin-preset"),
    (Origin::Inherited, "gallery-case-origin-inherited"),
];

/// One case: a caption and the component.
fn case(ui: &mut Ui, ctx: &Ctx<'_>, key: &str, add: impl FnOnce(&mut Ui)) {
    let t = design::current(ui.ctx());
    ui.label(
        RichText::new(ctx.texts.get(key))
            .size(size::XS)
            .color(t.text_secondary),
    );
    add(ui);
    ui.add_space(space::S2);
}

/// The component of `component` in all its cases.
pub fn show(ui: &mut Ui, ctx: &Ctx<'_>, component: Component, v: &mut Values, sample: &Sample) {
    match component {
        Component::Origins => origins(ui, ctx, v),
        Component::Number => number(ui, ctx, v),
        Component::Text => text(ui, ctx, v, TextKind::Plain),
        Component::TextArea => text(ui, ctx, v, TextKind::Multiline),
        Component::Date => text(ui, ctx, v, TextKind::Date),
        Component::Range => text(ui, ctx, v, TextKind::Range),
        Component::Template => text(ui, ctx, v, TextKind::Template),
        Component::Expression => text(ui, ctx, v, TextKind::Expression),
        Component::Switch => switch(ui, ctx, v),
        Component::Select => select(ui, ctx, v),
        Component::Asset => asset(ui, ctx, v, sample),
        Component::Segmented => segmented(ui, ctx, v),
        Component::Anchor9 => anchor(ui, ctx, v),
        Component::Color => colour(ui, ctx, v, sample),
        Component::Size => size_field(ui, ctx, v),
        Component::Point => point(ui, ctx, v),
        Component::Insets => insets(ui, ctx, v),
        Component::Tags => tags(ui, ctx, v),
        Component::List => list(ui, ctx, v),
        Component::PageRef => page_ref(ui, ctx, v, sample),
        Component::Preset => preset(ui, ctx, v, sample),
    }
}

fn origins(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values) {
    let label = ctx.texts.get("gallery-label-width");
    for (origin, key) in ORIGINS {
        case(ui, ctx, key, |ui| {
            let spec = Row {
                label: &label,
                origin,
                origin_hint: Some("210 mm"),
                ..Row::default()
            };
            NumberField::new(
                ("origin", key),
                NumberKind::Length(Unit::Mm),
                Some(v.width()),
            )
            .read_only(true)
            .show(ui, ctx, &spec);
        });
    }
    for (level, key) in [
        (
            Message::error(ctx.texts.get("gallery-message-error")),
            "gallery-case-error",
        ),
        (
            Message {
                level: crate::inspector::fields::Level::Warning,
                text: ctx.texts.get("gallery-message-warning"),
            },
            "gallery-case-warning",
        ),
        (
            Message {
                level: crate::inspector::fields::Level::Info,
                text: ctx.texts.get("gallery-message-info"),
            },
            "gallery-case-info",
        ),
    ] {
        case(ui, ctx, key, |ui| {
            let spec = Row {
                label: &label,
                message: Some(&level),
                ..Row::default()
            };
            NumberField::new(
                ("message", key),
                NumberKind::Length(Unit::Mm),
                Some(v.width()),
            )
            .show(ui, ctx, &spec);
        });
    }
}

fn take(event: Option<NumberEvent>, into: &mut Value) {
    if let Some(
        NumberEvent::Commit(value)
        | NumberEvent::Step { value, .. }
        | NumberEvent::Drag { value, .. },
    ) = event
    {
        *into = value;
    }
}

fn number(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values) {
    let label = ctx.texts.get("gallery-label-width");
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    case(ui, ctx, "gallery-case-normal", |ui| {
        let mut value = v.width();
        take(
            NumberField::new("n-length", NumberKind::Length(Unit::Mm), Some(value))
                .show(ui, ctx, &spec),
            &mut value,
        );
        v.width = value;
    });
    case(ui, ctx, "gallery-case-percent", |ui| {
        let mut value = v.percent;
        take(
            NumberField::new(
                "n-percent",
                NumberKind::Percent {
                    range: Some((10.0, 400.0)),
                },
                Some(value),
            )
            .show(ui, ctx, &spec),
            &mut value,
        );
        v.percent = value;
    });
    case(ui, ctx, "gallery-case-count", |ui| {
        let mut value = v.count;
        take(
            NumberField::new("n-count", NumberKind::integer(1.0, 999.0), Some(value))
                .show(ui, ctx, &spec),
            &mut value,
        );
        v.count = value;
    });
    case(ui, ctx, "gallery-case-mixed", |ui| {
        NumberField::new("n-mixed", NumberKind::Length(Unit::Mm), None).show(ui, ctx, &spec);
    });
    case(ui, ctx, "gallery-case-read-only", |ui| {
        NumberField::new("n-ro", NumberKind::Length(Unit::Mm), Some(v.width()))
            .read_only(true)
            .show(ui, ctx, &spec);
    });
    case(ui, ctx, "gallery-case-disabled", |ui| {
        ui.add_enabled_ui(false, |ui| {
            NumberField::new("n-off", NumberKind::Length(Unit::Mm), Some(v.width()))
                .show(ui, ctx, &spec);
        });
    });
}

fn text(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values, kind: TextKind) {
    let label = ctx.texts.get("gallery-label-field");
    let sample = match kind {
        TextKind::Plain => "Flyer Sommerfest",
        TextKind::Multiline => "Erste Zeile\nZweite Zeile",
        TextKind::Date => "2026-09-05",
        TextKind::Range => "1-8, 13",
        TextKind::Template => "Bogen {sheet.index} von {sheet.total}",
        TextKind::Expression => "=a4.w/2 - 3mm",
    };
    let variables: &[&str] = &["sheet.index", "sheet.total", "job.name"];
    let normal = v
        .texts
        .entry(kind_key(kind))
        .or_insert_with(|| sample.to_owned());
    let mut shown = normal.clone();
    let commit = |ui: &mut Ui, key: &str, text: Option<&str>, spec: &Row<'_>, read_only: bool| {
        let mut field = TextField::new(key.to_owned(), kind, text).read_only(read_only);
        if matches!(kind, TextKind::Template | TextKind::Expression) {
            field = field.variables(variables);
        }
        field.show(ui, ctx, spec)
    };
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    case(ui, ctx, "gallery-case-normal", |ui| {
        if let Some(TextEvent::Commit(text)) =
            commit(ui, "t-normal", Some(&shown.clone()), &spec, false)
        {
            shown = text;
        }
    });
    let message = Message::error(ctx.texts.get("gallery-message-error"));
    case(ui, ctx, "gallery-case-error", |ui| {
        let spec = Row {
            label: &label,
            message: Some(&message),
            ..Row::default()
        };
        commit(ui, "t-error", Some(sample), &spec, false);
    });
    case(ui, ctx, "gallery-case-mixed", |ui| {
        commit(ui, "t-mixed", None, &spec, false);
    });
    case(ui, ctx, "gallery-case-read-only", |ui| {
        commit(ui, "t-ro", Some(sample), &spec, true);
    });
    case(ui, ctx, "gallery-case-disabled", |ui| {
        ui.add_enabled_ui(false, |ui| {
            commit(ui, "t-off", Some(sample), &spec, false);
        });
    });
    v.texts.insert(kind_key(kind), shown);
}

fn kind_key(kind: TextKind) -> &'static str {
    match kind {
        TextKind::Plain => "plain",
        TextKind::Multiline => "multiline",
        TextKind::Date => "date",
        TextKind::Range => "range",
        TextKind::Template => "template",
        TextKind::Expression => "expression",
    }
}

fn switch(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values) {
    let label = ctx.texts.get("gallery-label-bleed");
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    case(ui, ctx, "gallery-case-normal", |ui| {
        if let Some(on) = Switch::new("s-normal", Some(v.on)).show(ui, ctx, &spec) {
            v.on = on;
        }
    });
    case(ui, ctx, "gallery-case-off", |ui| {
        Switch::new("s-off", Some(false)).show(ui, ctx, &spec);
    });
    case(ui, ctx, "gallery-case-mixed", |ui| {
        Switch::new("s-mixed", None).show(ui, ctx, &spec);
    });
    case(ui, ctx, "gallery-case-read-only", |ui| {
        Switch::new("s-ro", Some(true))
            .read_only(true)
            .show(ui, ctx, &spec);
    });
    case(ui, ctx, "gallery-case-disabled", |ui| {
        ui.add_enabled_ui(false, |ui| {
            Switch::new("s-dis", Some(true)).show(ui, ctx, &spec);
        });
    });
}

fn select(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values) {
    let label = ctx.texts.get("gallery-label-binding");
    let names = [
        ctx.texts.get("gallery-binding-saddle"),
        ctx.texts.get("gallery-binding-perfect"),
        ctx.texts.get("gallery-binding-wire"),
    ];
    let options: Vec<Choice<'_>> = names.iter().map(|n| Choice::new(n)).collect();
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    case(ui, ctx, "gallery-case-normal", |ui| {
        if let Some(i) = Select::new("sel-normal", &options, Some(v.choice)).show(ui, ctx, &spec) {
            v.choice = i;
        }
    });
    case(ui, ctx, "gallery-case-mixed", |ui| {
        Select::new("sel-mixed", &options, None).show(ui, ctx, &spec);
    });
    case(ui, ctx, "gallery-case-read-only", |ui| {
        Select::new("sel-ro", &options, Some(1))
            .read_only(true)
            .show(ui, ctx, &spec);
    });
    case(ui, ctx, "gallery-case-disabled", |ui| {
        ui.add_enabled_ui(false, |ui| {
            Select::new("sel-off", &options, Some(1)).show(ui, ctx, &spec);
        });
    });
}

fn asset(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values, sample: &Sample) {
    let label = ctx.texts.get("gallery-label-preset");
    let spec = Row {
        label: &label,
        origin: Origin::Preset,
        ..Row::default()
    };
    case(ui, ctx, "gallery-case-normal", |ui| {
        if let Some(id) =
            AssetField::new("a-normal", &sample.presets, Some(&v.asset)).show(ui, ctx, &spec)
        {
            v.asset = id;
        }
    });
    case(ui, ctx, "gallery-case-nothing", |ui| {
        AssetField::new("a-none", &sample.presets, None).show(ui, ctx, &spec);
    });
    case(ui, ctx, "gallery-case-mixed", |ui| {
        AssetField::new("a-mixed", &sample.presets, None)
            .mixed(true)
            .show(ui, ctx, &spec);
    });
    case(ui, ctx, "gallery-case-read-only", |ui| {
        AssetField::new("a-ro", &sample.presets, Some(&v.asset))
            .read_only(true)
            .show(ui, ctx, &spec);
    });
}

fn segmented(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values) {
    let label = ctx.texts.get("gallery-label-sides");
    let names = [
        ctx.texts.get("gallery-sides-one"),
        ctx.texts.get("gallery-sides-two"),
        ctx.texts.get("gallery-sides-turn"),
    ];
    let segments = [
        Segment {
            label: &names[0],
            icon: Some(Icon::Select),
        },
        Segment {
            label: &names[1],
            icon: Some(Icon::Hand),
        },
        Segment {
            label: &names[2],
            icon: Some(Icon::Zoom),
        },
    ];
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    case(ui, ctx, "gallery-case-normal", |ui| {
        if let Some(i) =
            Segmented::new("seg-normal", &segments, Some(v.segment)).show(ui, ctx, &spec)
        {
            v.segment = i;
        }
    });
    case(ui, ctx, "gallery-case-mixed", |ui| {
        Segmented::new("seg-mixed", &segments, None).show(ui, ctx, &spec);
    });
    case(ui, ctx, "gallery-case-read-only", |ui| {
        Segmented::new("seg-ro", &segments, Some(1))
            .read_only(true)
            .show(ui, ctx, &spec);
    });
    case(ui, ctx, "gallery-case-narrow", |ui| {
        ui.allocate_ui(egui::vec2(150.0, 40.0), |ui| {
            Segmented::new("seg-narrow", &segments, Some(2)).show(ui, ctx, &spec);
        });
    });
}

fn anchor(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values) {
    let label = ctx.texts.get("gallery-label-anchor");
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    case(ui, ctx, "gallery-case-normal", |ui| {
        if let Some(a) = Anchor9Field::new("an-normal", Some(v.anchor)).show(ui, ctx, &spec) {
            v.anchor = a;
        }
    });
    case(ui, ctx, "gallery-case-mixed", |ui| {
        Anchor9Field::new("an-mixed", None).show(ui, ctx, &spec);
    });
    case(ui, ctx, "gallery-case-read-only", |ui| {
        Anchor9Field::new("an-ro", Some(Anchor9::BottomRight))
            .read_only(true)
            .show(ui, ctx, &spec);
    });
}

fn colour(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values, sample: &Sample) {
    let label = ctx.texts.get("gallery-label-colour");
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    case(ui, ctx, "gallery-case-normal", |ui| {
        if let Some(event) =
            ColorField::new("c-normal", Some(&v.colour), &sample.spot_names).show(ui, ctx, &spec)
        {
            v.colour = event.color;
        }
    });
    for (key, colour) in [
        (
            "gallery-case-spot",
            MarkColor::Spot {
                name: "PANTONE 485 C".to_owned(),
                alt_cmyk: [0.0, 0.95, 1.0, 0.0],
                tint: 0.8,
            },
        ),
        ("gallery-case-white", MarkColor::White),
    ] {
        case(ui, ctx, key, |ui| {
            ColorField::new(("c", key), Some(&colour), &sample.spot_names)
                .read_only(true)
                .show(ui, ctx, &spec);
        });
    }
    case(ui, ctx, "gallery-case-mixed", |ui| {
        ColorField::new("c-mixed", None, &sample.spot_names).show(ui, ctx, &spec);
    });
}

fn apply_group<const N: usize>(event: Option<GroupEvent<N>>, values: &mut [Option<Length>; N]) {
    if let Some(GroupEvent::Changed { values: next, .. }) = event {
        *values = next;
    }
}

fn size_field(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values) {
    let (title, w, h) = (
        ctx.texts.get("gallery-label-format"),
        ctx.texts.get("gallery-label-width"),
        ctx.texts.get("gallery-label-height"),
    );
    case(ui, ctx, "gallery-case-normal", |ui| {
        let event = SizeField::new("sz-normal", &title, [&w, &h], v.size, Unit::Mm).show(ui, ctx);
        apply_group(event, &mut v.size);
    });
    case(ui, ctx, "gallery-case-mixed", |ui| {
        SizeField::new(
            "sz-mixed",
            &title,
            [&w, &h],
            [None, Some(Length::mm(297.0))],
            Unit::Mm,
        )
        .show(ui, ctx);
    });
    case(ui, ctx, "gallery-case-read-only", |ui| {
        SizeField::new("sz-ro", &title, [&w, &h], v.size, Unit::Mm)
            .read_only(true)
            .show(ui, ctx);
    });
}

fn point(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values) {
    let event = PointField::new("pt-normal", ["x", "y"], v.point, Unit::Mm).show(ui, ctx);
    apply_group(event, &mut v.point);
    ui.add_space(space::S2);
    PointField::new("pt-ro", ["x", "y"], v.point, Unit::Mm)
        .read_only(true)
        .show(ui, ctx);
}

fn insets(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values) {
    let title = ctx.texts.get("gallery-label-margins");
    let labels = [
        ctx.texts.get("gallery-margin-head"),
        ctx.texts.get("gallery-margin-foot"),
        ctx.texts.get("gallery-margin-front"),
        ctx.texts.get("gallery-margin-spine"),
    ];
    let names = [&labels[0], &labels[1], &labels[2], &labels[3]].map(String::as_str);
    case(ui, ctx, "gallery-case-normal", |ui| {
        let event = LinkedInsets::new("in-normal", &title, names, v.insets, Unit::Mm).show(ui, ctx);
        if let Some(GroupEvent::Chain(_)) = event {
            // The chain keeps itself in the view state of the field.
        }
        apply_group(event, &mut v.insets);
    });
    case(ui, ctx, "gallery-case-read-only", |ui| {
        LinkedInsets::new("in-ro", &title, names, v.insets, Unit::Mm)
            .read_only(true)
            .show(ui, ctx);
    });
}

fn tags(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values) {
    let label = ctx.texts.get("gallery-label-tags");
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    case(ui, ctx, "gallery-case-normal", |ui| {
        if let Some(ListEvent::Commit(tags)) =
            TagsField::new("tg-normal", &v.tags).show(ui, ctx, &spec)
        {
            v.tags = tags;
        }
    });
    case(ui, ctx, "gallery-case-read-only", |ui| {
        TagsField::new("tg-ro", &v.tags)
            .read_only(true)
            .show(ui, ctx, &spec);
    });
}

fn list(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values) {
    let label = ctx.texts.get("gallery-label-lines");
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    case(ui, ctx, "gallery-case-normal", |ui| {
        if let Some(ListEvent::Commit(items)) =
            ListField::new("li-normal", &v.lines).show(ui, ctx, &spec)
        {
            v.lines = items;
        }
    });
    case(ui, ctx, "gallery-case-read-only", |ui| {
        ListField::new("li-ro", &v.lines)
            .read_only(true)
            .show(ui, ctx, &spec);
    });
}

fn page_ref(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values, sample: &Sample) {
    let label = ctx.texts.get("gallery-label-front");
    let spec = Row {
        label: &label,
        ..Row::default()
    };
    let sources = sample.source_names();
    case(ui, ctx, "gallery-case-source", |ui| {
        let event = PageRefField::new(
            "pr-source",
            &sources,
            Some(v.page_source.min(sources.len() - 1)),
            Some(v.page),
            Some(sample.page_count),
        )
        .show(ui, ctx, &spec);
        match event {
            Some(PageRefEvent::Source(i)) => v.page_source = i,
            Some(PageRefEvent::Page { page, .. }) => v.page = page,
            Some(PageRefEvent::Dropped(d)) => {
                v.page_source = d.source;
                v.page = d.page;
            }
            None => {}
        }
    });
    case(ui, ctx, "gallery-case-job-page", |ui| {
        let name = ctx.texts.get("gallery-page-name");
        PageRefField::new("pr-job", &[], None, Some(v.page), Some(sample.page_count))
            .name(&name)
            .show(ui, ctx, &spec);
    });
}

fn preset(ui: &mut Ui, ctx: &Ctx<'_>, v: &mut Values, sample: &Sample) {
    case(ui, ctx, "gallery-case-normal", |ui| {
        let name = sample
            .presets
            .iter()
            .find(|p| p.id == v.asset)
            .map(|p| p.name.as_str());
        match PresetHeader::new("ph-normal", name, v.preset_changed, &sample.presets)
            .writable(true)
            .show(ui, ctx)
        {
            Some(PresetEvent::Choose(id)) => {
                v.asset = id;
                v.preset_changed = false;
            }
            Some(PresetEvent::Reset | PresetEvent::SaveAs) => v.preset_changed = false,
            Some(PresetEvent::Update) => v.preset_changed = false,
            None => {}
        }
    });
    case(ui, ctx, "gallery-case-changed", |ui| {
        PresetHeader::new(
            "ph-changed",
            Some("Sattelheftung A5"),
            true,
            &sample.presets,
        )
        .show(ui, ctx);
    });
    case(ui, ctx, "gallery-case-nothing", |ui| {
        PresetHeader::new("ph-none", None, false, &sample.presets).show(ui, ctx);
    });
}
