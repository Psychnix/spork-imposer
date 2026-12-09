// SPDX-License-Identifier: GPL-3.0-or-later

//! Imposition engine: pure and deterministic (plan chapter 5, ADR-0016).
//!
//! [`plan`] turns a job into an [`ImposePlan`]; [`ImposePlan::sheet`] and
//! [`ImposePlan::impose`] give the placed sheets.

pub mod creep;
mod cutplan;
pub mod data;
pub mod fold;
mod folded;
mod form;
mod generator;
mod lines;
pub mod marks;
pub mod output;
pub mod page;
mod pipeline;
pub mod registration;
mod resolve;
pub mod sizes;
mod spine;
pub mod suggest;

pub use data::{Records, Table};
pub use marks::{LineMetrics, MonoMeasure, TextMeasure};
pub use pipeline::{ImposePlan, Input, plan};
