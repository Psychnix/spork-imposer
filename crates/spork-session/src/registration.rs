// SPDX-License-Identifier: GPL-3.0-or-later

//! The duplex registration test sheet of a layout (spec `engine-passer` 4 and 6) and the
//! correction computed from its readings. Export and calibration build the sheet with the
//! same function, so the sheet the operator measures is the sheet the calibration assumes.

use serde::{Deserialize, Serialize};
use spork_engine::MonoMeasure;
use spork_engine::output::{SheetOutline, plan_output, press_output};
use spork_engine::registration::{
    CalibrationError, MeasurePoint, Reading, TestSheetError, calibrate, test_sheet,
};
use spork_geom::{Length, Side, Size};
use spork_model::compose::ComposePage;
use spork_model::layout::DuplexOffset;
use spork_model::output::{OutputSettings, SheetOrder, SplitMode};
use spork_model::{ImposedJob, ImposedSheet, Job, LayoutId};

/// Why there is no test sheet or no correction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RegistrationError {
    /// The layout has no press, or the job holds no snapshot of it.
    #[error("the layout has no press")]
    NoPress,
    /// The layout has no sheet, so there is no sheet size to print on.
    #[error("the layout has no sheet")]
    NoSheet,
    /// The printable area of the sheet is smaller than the test sheet needs.
    #[error("the printable area of the sheet is smaller than 80 mm")]
    TestSheetTooSmall,
    /// An axis has fewer than three readings, or all of them on one line.
    #[error("each axis needs three readings at points not on one line")]
    TooFewReadings,
    /// The readings give a correction that collapses or mirrors the back.
    #[error("the readings give no usable correction")]
    Degenerate,
}

impl RegistrationError {
    /// The error code of the wire protocol (spec `session-rpc` 12).
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::NoPress => "no-press",
            Self::NoSheet => "no-sheet",
            Self::TestSheetTooSmall => "test-sheet-too-small",
            Self::TooFewReadings => "too-few-readings",
            Self::Degenerate => "degenerate",
        }
    }
}

impl From<TestSheetError> for RegistrationError {
    fn from(error: TestSheetError) -> Self {
        match error {
            TestSheetError::TooSmall => Self::TestSheetTooSmall,
        }
    }
}

impl From<CalibrationError> for RegistrationError {
    fn from(error: CalibrationError) -> Self {
        match error {
            CalibrationError::TooFewReadings => Self::TooFewReadings,
            CalibrationError::Degenerate => Self::Degenerate,
        }
    }
}

/// The registration test sheet of a layout, ready to compose.
#[derive(Clone, Debug)]
pub struct RegistrationSheet {
    /// The sheet.
    pub imposed: ImposedJob,
    /// The output settings to compose it with: those of the job, in one file.
    pub settings: OutputSettings,
    /// The output pages: the front, then the back, with the layout's correction on the back.
    pub pages: Vec<ComposePage>,
}

impl RegistrationSheet {
    /// The sheet.
    ///
    /// # Panics
    /// Never: the sheet exists by construction.
    #[must_use]
    pub fn sheet(&self) -> &ImposedSheet {
        &self.imposed.sheets[0]
    }

    /// The back output page.
    ///
    /// # Panics
    /// Never: the back exists by construction.
    #[must_use]
    pub fn back(&self) -> &ComposePage {
        self.pages
            .iter()
            .find(|p| p.side == Side::Back)
            .expect("the test sheet has a back page")
    }
}

/// Builds the registration test sheet for `layout` of `job`.
///
/// `job` is the job with the library snapshots embedded (`job.overrides`). `outlines` are the
/// outlines of its sheets; the first sheet of the layout gives the paper size. `titles` are the
/// texts printed on front and back. The pages follow the output settings of the job
/// (orientation, back rotation, media) and carry the correction in force for the layout, so
/// the readings measure the result of that correction (spec `engine-passer` 6).
///
/// # Errors
/// [`RegistrationError::NoPress`], [`RegistrationError::NoSheet`] and
/// [`RegistrationError::TestSheetTooSmall`].
pub fn registration_sheet(
    job: &Job,
    layout: LayoutId,
    outlines: &[SheetOutline],
    titles: [&str; 2],
) -> Result<RegistrationSheet, RegistrationError> {
    let found = job.layouts.iter().find(|l| l.id == layout);
    let press = found
        .and_then(|l| l.sheet.press.as_ref())
        .and_then(|id| job.overrides.presses.get(id))
        .ok_or(RegistrationError::NoPress)?;
    let paper = outlines
        .iter()
        .find(|o| o.id.layout == layout)
        .map(|o| o.paper_rect)
        .ok_or(RegistrationError::NoSheet)?;
    let size = Size::new(paper.width(), paper.height());
    let imposed = test_sheet(press, size, titles, &MonoMeasure)?;
    let settings = OutputSettings {
        split: SplitMode::Single,
        sheet_order: SheetOrder::Ascending,
        separate_variable_data: false,
        ..job.output.clone()
    };
    let sheets: Vec<SheetOutline> = imposed
        .sheets
        .iter()
        .map(|s| SheetOutline::of(s, false))
        .collect();
    let pages = plan_output(&sheets, &settings, &|_| {
        press_output(job, &job.overrides, layout)
    })
    .into_iter()
    .flat_map(|f| f.pages)
    .collect();
    Ok(RegistrationSheet {
        imposed,
        settings,
        pages,
    })
}

/// A measuring point of the test sheet, as named in the wire protocol.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RegistrationPoint {
    /// Top left.
    A,
    /// Top right.
    B,
    /// Bottom right.
    C,
    /// Bottom left.
    D,
    /// Centre.
    E,
}

impl From<RegistrationPoint> for MeasurePoint {
    fn from(point: RegistrationPoint) -> Self {
        match point {
            RegistrationPoint::A => Self::A,
            RegistrationPoint::B => Self::B,
            RegistrationPoint::C => Self::C,
            RegistrationPoint::D => Self::D,
            RegistrationPoint::E => Self::E,
        }
    }
}

/// What the operator read at one measuring point; a value not read is missing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RegistrationReading {
    /// The point.
    pub point: RegistrationPoint,
    /// Where the back's measuring line crosses the X scale; right is positive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Length>,
    /// Where the back's measuring line crosses the Y scale; up is positive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<Length>,
}

/// The correction computed from `readings` taken on the test sheet `sheet`, and the largest
/// distance in millimetres of a reading from the computed model.
///
/// # Errors
/// [`RegistrationError::TooFewReadings`] and [`RegistrationError::Degenerate`].
pub fn calibrate_readings(
    sheet: &RegistrationSheet,
    readings: &[RegistrationReading],
) -> Result<(DuplexOffset, f64), RegistrationError> {
    let readings: Vec<Reading> = readings
        .iter()
        .map(|r| Reading {
            point: r.point.into(),
            x: r.x,
            y: r.y,
        })
        .collect();
    let calibration = calibrate(sheet.sheet(), sheet.back(), &readings)?;
    Ok((calibration.offset, calibration.residual))
}
