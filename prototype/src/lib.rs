// SPDX-License-Identifier: GPL-3.0-or-later

//! Clickable design prototype of Spork Imposer (milestone M1).
//!
//! Sample data only: no engine, no session, no PDF access, no network. The binary
//! `spork-prototype` is a thin shell around [`app::App`]; the tests drive the same `App`
//! through `egui_kittest` without a window.

pub mod app;
pub mod canvas;
pub mod domain;
pub mod fonts;
pub mod geometry;
pub mod icons;
pub mod impose;
pub mod inspector;
pub mod lang;
pub mod menu;
pub mod model;
pub mod output;
pub mod pages;
pub mod palette;
pub mod panels;
pub mod sample;
pub mod sheet_paint;
pub mod shell;
pub mod start;
pub mod state;
pub mod texts;
pub mod tokens;
pub mod units;
pub mod view;
pub mod widgets;
