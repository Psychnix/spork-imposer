// SPDX-License-Identifier: GPL-3.0-or-later

//! `spike-egui`: egui prototype of the M1 toolkit spike.

use std::process::ExitCode;
use std::time::Duration;

use eframe::{NativeOptions, egui_wgpu};
use egui::ViewportBuilder;
use spike_core::config::Config;
use spike_core::measure::mark_start;
use spike_core::session::{PLACEMENTS, Session};
use spike_core::thumbs;
use toolkit_egui::app::{Options, Shared, Shell, second_viewport};
use toolkit_egui::texts;

/// Adds the backend and adapter name to the report.
fn renderer_name(state: Option<&egui_wgpu::RenderState>) -> String {
    let Some(state) = state else {
        return "unbekannt (kein wgpu-Zustand)".to_owned();
    };
    let info = state.adapter.get_info();
    format!(
        "egui 0.38 / wgpu {:?} / {} ({:?}, {})",
        info.backend, info.name, info.device_type, info.driver
    )
}

struct SpikeApp {
    shell: Shell,
}

impl eframe::App for SpikeApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.shell.logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.shell.ui(ui);
    }
}

fn main() -> ExitCode {
    mark_start();
    let config = match Config::from_args() {
        Ok(config) => config,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(64);
        }
    };
    if config.bench {
        // Hard limit of the unattended run.
        let _ = std::thread::Builder::new()
            .name("spike-watchdog".to_owned())
            .spawn(|| {
                std::thread::sleep(Duration::from_secs(90));
                eprintln!("Zeitlimit von 90 s überschritten");
                std::process::exit(2);
            });
    }

    let options = NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(texts::WINDOW_TITLE)
            .with_app_id("spork-imposer-spike-egui")
            .with_inner_size([1600.0, 1000.0]),
        ..NativeOptions::default()
    };
    let bench = Options {
        bench_mode: config.bench,
        bench_seconds: config.bench_seconds,
    };
    let result = eframe::run_native(
        texts::WINDOW_TITLE,
        options,
        Box::new(move |cc| {
            toolkit_egui::fonts::install(&cc.egui_ctx);
            let session = Session::new();
            let shared = Shared::new(session.clone());
            Shell::wake_on_session_change(&session, &cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            let receiver = thumbs::load(
                config.sources.clone(),
                PLACEMENTS.min(config.count),
                config.edge,
                move || {
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                    ctx.request_repaint_of(second_viewport());
                },
            );
            let renderer = renderer_name(cc.wgpu_render_state.as_ref());
            let scale = cc.egui_ctx.native_pixels_per_point().unwrap_or(1.0);
            Ok(Box::new(SpikeApp {
                shell: Shell::new(shared, Some(receiver), renderer, scale, bench),
            }))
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
