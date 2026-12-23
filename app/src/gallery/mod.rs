// SPDX-License-Identifier: GPL-3.0-or-later

//! The component gallery `spork-gallery` (`docs/specs/ui/shell.md` 12.3): every field component
//! in all its cases, with switches for language, theme, accent, density and scale. It runs on a
//! recording of `fixtures/mock-session` and needs no engine and no worker. The same cases are
//! what the image snapshots of the components show (`app/tests/gallery_snapshots.rs`).

pub mod cases;
mod sample;

use std::collections::BTreeMap;
use std::process::ExitCode;

use egui::{ComboBox, RichText, ScrollArea, Ui};
use spork_geom::{Anchor9, Length};
use spork_i18n::Lang;
use spork_model::marks::MarkColor;
use spork_session::{Accent, Density};

pub use sample::{RECORDINGS, Sample};

use crate::design::{
    self, ACCENTS, Appearance, Look, accent_name_key, density_name_key, size, space,
};
use crate::inspector::fields::{Ctx, Value};
use crate::texts::Texts;

/// A component of the gallery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Component {
    /// The origin symbols and the three kinds of message.
    Origins,
    /// `NumberField`.
    Number,
    /// `Text`.
    Text,
    /// `TextArea`.
    TextArea,
    /// `Date`.
    Date,
    /// `Range`.
    Range,
    /// `TemplateField`.
    Template,
    /// `ExpressionField`.
    Expression,
    /// `Switch`.
    Switch,
    /// `Select`.
    Select,
    /// `Asset`.
    Asset,
    /// `Segmented`.
    Segmented,
    /// `Anchor9`.
    Anchor9,
    /// `ColorField`.
    Color,
    /// `Size`.
    Size,
    /// `Point`.
    Point,
    /// `LinkedInsets`.
    Insets,
    /// `Tags`.
    Tags,
    /// `List`.
    List,
    /// `PageRefField`.
    PageRef,
    /// `PresetHeader`.
    Preset,
}

impl Component {
    /// Every component, in the order of the list.
    pub const ALL: [Self; 21] = [
        Self::Origins,
        Self::Number,
        Self::Text,
        Self::TextArea,
        Self::Date,
        Self::Range,
        Self::Template,
        Self::Expression,
        Self::Switch,
        Self::Select,
        Self::Asset,
        Self::Segmented,
        Self::Anchor9,
        Self::Color,
        Self::Size,
        Self::Point,
        Self::Insets,
        Self::Tags,
        Self::List,
        Self::PageRef,
        Self::Preset,
    ];

    /// Part of the names of the snapshot files and of the message ids.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Origins => "origins",
            Self::Number => "number",
            Self::Text => "text",
            Self::TextArea => "text-area",
            Self::Date => "date",
            Self::Range => "range",
            Self::Template => "template",
            Self::Expression => "expression",
            Self::Switch => "switch",
            Self::Select => "select",
            Self::Asset => "asset",
            Self::Segmented => "segmented",
            Self::Anchor9 => "anchor9",
            Self::Color => "color",
            Self::Size => "size",
            Self::Point => "point",
            Self::Insets => "insets",
            Self::Tags => "tags",
            Self::List => "list",
            Self::PageRef => "page-ref",
            Self::Preset => "preset",
        }
    }

    /// The Fluent message of the name (`gallery.ftl`).
    #[must_use]
    pub fn name_key(self) -> String {
        format!("gallery-component-{}", self.slug())
    }
}

/// What the live cases of the components hold.
#[derive(Clone, Debug)]
pub struct Values {
    pub(crate) width: Value,
    pub(crate) percent: Value,
    pub(crate) count: Value,
    pub(crate) texts: BTreeMap<&'static str, String>,
    pub(crate) on: bool,
    pub(crate) choice: usize,
    pub(crate) asset: String,
    pub(crate) segment: usize,
    pub(crate) anchor: Anchor9,
    pub(crate) colour: MarkColor,
    pub(crate) size: [Option<Length>; 2],
    pub(crate) point: [Option<Length>; 2],
    pub(crate) insets: [Option<Length>; 4],
    pub(crate) tags: Vec<String>,
    pub(crate) lines: Vec<String>,
    pub(crate) page_source: usize,
    pub(crate) page: u32,
    pub(crate) preset_changed: bool,
}

impl Default for Values {
    fn default() -> Self {
        let mm = |v: f64| Some(Length::mm(v));
        Self {
            width: Value::Length(Length::mm(210.0)),
            percent: Value::Number(100.0),
            count: Value::Number(4.0),
            texts: BTreeMap::new(),
            on: true,
            choice: 0,
            asset: "p-saddle".to_owned(),
            segment: 1,
            anchor: Anchor9::Center,
            colour: MarkColor::Process {
                c: 0.0,
                m: 0.0,
                y: 0.0,
                k: 1.0,
            },
            size: [mm(210.0), mm(297.0)],
            point: [mm(10.0), mm(20.0)],
            insets: [mm(5.0); 4],
            tags: vec!["Flyer".to_owned(), "Sommerfest".to_owned()],
            lines: vec!["Vorderseite".to_owned(), "Rückseite".to_owned()],
            page_source: 0,
            page: 3,
            preset_changed: true,
        }
    }
}

impl Values {
    pub(crate) fn width(&self) -> Value {
        self.width
    }
}

/// The gallery: the switches, the sample data and the values of the live cases.
#[derive(Debug)]
pub struct Gallery {
    /// How the window looks.
    pub appearance: Appearance,
    /// The component on show.
    pub component: Component,
    lang: Lang,
    texts: Texts,
    recording: usize,
    sample: Sample,
    values: Values,
}

impl Gallery {
    /// A gallery in `lang`, on the recording `recording` of [`RECORDINGS`], in `look`.
    #[must_use]
    pub fn new(lang: Lang, recording: usize, look: Look) -> Self {
        let appearance = Appearance {
            look,
            accent: Accent::LightBlue,
            density: Density::Standard,
            scale: 1.0,
            reduce_motion: false,
        };
        Self {
            appearance: Appearance {
                accent: look.accent_of(spork_session::Accents::default()),
                ..appearance
            },
            component: Component::Number,
            lang,
            texts: Texts::new(lang),
            recording,
            sample: Sample::load(recording),
            values: Values::default(),
        }
    }

    /// The sample data of the recording.
    #[must_use]
    pub fn sample(&self) -> &Sample {
        &self.sample
    }

    /// Switches the language.
    pub fn set_lang(&mut self, lang: Lang) {
        if lang != self.lang {
            self.lang = lang;
            self.texts = Texts::new(lang);
        }
    }

    /// Switches the recording.
    pub fn set_recording(&mut self, recording: usize) {
        if recording != self.recording {
            self.recording = recording;
            self.sample = Sample::load(recording);
        }
    }

    /// The cases of the component on show.
    pub fn cases_ui(&mut self, ui: &mut Ui) {
        design::apply(ui.ctx(), self.appearance);
        let ctx = Ctx::new(&self.texts);
        cases::show(ui, &ctx, self.component, &mut self.values, &self.sample);
    }

    /// The whole window: switches on top, the list of components, the cases.
    pub fn ui(&mut self, ui: &mut Ui) {
        design::apply(ui.ctx(), self.appearance);
        egui::Panel::top("gallery-switches").show(ui, |ui| {
            self.switches(ui);
        });
        egui::Panel::left("gallery-components")
            .resizable(false)
            .show(ui, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    for component in Component::ALL {
                        let name = self.texts.get(&component.name_key());
                        if ui
                            .selectable_label(self.component == component, name)
                            .clicked()
                        {
                            self.component = component;
                        }
                    }
                });
            });
        egui::CentralPanel::default().show(ui, |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                ui.set_max_width(460.0);
                ui.label(
                    RichText::new(self.texts.get(&self.component.name_key()))
                        .font(design::semibold_font(size::XL)),
                );
                ui.add_space(space::S2);
                self.cases_ui(ui);
            });
        });
    }

    fn switches(&mut self, ui: &mut Ui) {
        let texts = &self.texts;
        let mut lang = self.lang;
        let mut recording = self.recording;
        let mut appearance = self.appearance;
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_label(texts.get("gallery-language"))
                .selected_text(match lang {
                    Lang::De => texts.get("gallery-lang-de"),
                    Lang::En => texts.get("gallery-lang-en"),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut lang, Lang::De, texts.get("gallery-lang-de"));
                    ui.selectable_value(&mut lang, Lang::En, texts.get("gallery-lang-en"));
                });
            ComboBox::from_label(texts.get("gallery-recording"))
                .selected_text(RECORDINGS[recording].0)
                .show_ui(ui, |ui| {
                    for (index, (name, _)) in RECORDINGS.iter().enumerate() {
                        ui.selectable_value(&mut recording, index, *name);
                    }
                });
            ComboBox::from_label(texts.get("gallery-look"))
                .selected_text(texts.get(appearance.look.name_key()))
                .show_ui(ui, |ui| {
                    for look in Look::ALL {
                        ui.selectable_value(&mut appearance.look, look, texts.get(look.name_key()));
                    }
                });
            ComboBox::from_label(texts.get("gallery-accent"))
                .selected_text(texts.get(accent_name_key(appearance.accent)))
                .show_ui(ui, |ui| {
                    for accent in ACCENTS {
                        ui.selectable_value(
                            &mut appearance.accent,
                            accent,
                            texts.get(accent_name_key(accent)),
                        );
                    }
                });
            ComboBox::from_label(texts.get("gallery-density"))
                .selected_text(texts.get(density_name_key(appearance.density)))
                .show_ui(ui, |ui| {
                    for density in [Density::Standard, Density::Compact] {
                        ui.selectable_value(
                            &mut appearance.density,
                            density,
                            texts.get(density_name_key(density)),
                        );
                    }
                });
            ComboBox::from_label(texts.get("gallery-scale"))
                .selected_text(format!("{} %", (appearance.scale * 100.0).round()))
                .show_ui(ui, |ui| {
                    for percent in [80.0_f32, 100.0, 200.0] {
                        ui.selectable_value(
                            &mut appearance.scale,
                            percent / 100.0,
                            format!("{percent} %"),
                        );
                    }
                });
        });
        self.set_lang(lang);
        self.set_recording(recording);
        self.appearance = appearance;
    }
}

/// Starts the gallery in a window.
pub fn run() -> ExitCode {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("spork-gallery")
            .with_app_id("spork-gallery")
            .with_inner_size([960.0, 720.0]),
        renderer: eframe::Renderer::Wgpu,
        ..eframe::NativeOptions::default()
    };
    let result = eframe::run_native(
        "spork-gallery",
        options,
        Box::new(|cc| {
            design::fonts::install(&cc.egui_ctx);
            Ok(Box::new(App {
                gallery: Gallery::new(Lang::De, 1, Look::Dark),
            }))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("spork-gallery: {error}");
            ExitCode::FAILURE
        }
    }
}

struct App {
    gallery: Gallery,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.gallery.ui(ui);
    }
}
