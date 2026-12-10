// SPDX-License-Identifier: GPL-3.0-or-later

//! `spork-prototype`: the clickable design prototype.

use std::process::ExitCode;

use eframe::NativeOptions;
use egui::ViewportBuilder;
use spork_prototype::app::App;
use spork_prototype::texts;

struct PrototypeApp {
    app: App,
}

impl eframe::App for PrototypeApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.app.logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.ui(ui);
    }
}

fn main() -> ExitCode {
    let options = NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(texts::WINDOW_TITLE.s())
            .with_app_id("spork-imposer-prototype")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1024.0, 640.0]),
        ..NativeOptions::default()
    };
    let result = eframe::run_native(
        texts::WINDOW_TITLE.s(),
        options,
        Box::new(|cc| {
            spork_prototype::fonts::install(&cc.egui_ctx);
            Ok(Box::new(PrototypeApp { app: App::new() }))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Oberfläche konnte nicht starten: {e}");
            ExitCode::FAILURE
        }
    }
}
