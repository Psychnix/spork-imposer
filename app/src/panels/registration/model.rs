// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panel "Passerkorrektur" computes and sends (`docs/specs/ui/panels-domain.md` 13),
//! without drawing: the effective correction (`engine-passer.md` 3), the readings and the rule
//! for "Calculate", and the requests of the actions.

use serde_json::Value;
use spork_geom::{DecimalStyle, Length, Unit};
use spork_model::layout::{DuplexOffset, SheetSetup, WorkStyle};
use spork_model::{EntityPath, LayoutId, PropertyPath};
use spork_session::{Command, DocId, Label, RegistrationPoint, RegistrationReading, Request};

use crate::inspector::fields::number::{self, NumberKind, Value as Number};

/// The history text of "apply to this layout".
pub const LABEL: &str = "history-apply-registration";

/// The measuring points in the order of the table (A top left, B top right, C bottom right,
/// D bottom left, E centre).
pub const POINTS: [(RegistrationPoint, &str); 5] = [
    (RegistrationPoint::A, "A"),
    (RegistrationPoint::B, "B"),
    (RegistrationPoint::C, "C"),
    (RegistrationPoint::D, "D"),
    (RegistrationPoint::E, "E"),
];

/// The typed text of each point, X then Y.
pub type Texts = [[String; 2]; 5];

/// Where the effective correction comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The sheet setup of the layout.
    Sheet,
    /// The press.
    Press,
    /// Neither.
    None,
}

impl Source {
    /// The Fluent key of the name.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Sheet => "panel-registration-source-sheet",
            Self::Press => "panel-registration-source-press",
            Self::None => "panel-registration-source-none",
        }
    }
}

/// The correction in effect: that of the sheet setup, else that of the press, else none.
#[must_use]
pub fn effective(
    sheet: Option<DuplexOffset>,
    press: Option<DuplexOffset>,
) -> (Source, DuplexOffset) {
    match (sheet, press) {
        (Some(offset), _) => (Source::Sheet, offset),
        (None, Some(offset)) => (Source::Press, offset),
        (None, None) => (Source::None, DuplexOffset::default()),
    }
}

/// Whether the work style prints the back with a form of its own, which the correction needs.
#[must_use]
pub const fn has_own_back(style: WorkStyle) -> bool {
    matches!(style, WorkStyle::WorkAndBack | WorkStyle::Perfecting)
}

/// What a test sheet is printed with: the correction in effect, the sheet setup (sheet size,
/// press, work style …), the press and the output settings (back rotation, orientation …).
/// The session rebuilds the sheet from all of them when it computes, so readings only fit
/// while none changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Printed {
    /// The correction in effect.
    pub offset: DuplexOffset,
    /// The sheet setup of the layout.
    pub sheet: SheetSetup,
    /// The press as it applies (job copy, else library).
    pub press: Option<spork_model::library::Press>,
    /// The output settings of the job.
    pub output: spork_model::output::OutputSettings,
}

impl Printed {
    /// What a test sheet of `layout` is printed with now, on `press`.
    #[must_use]
    pub fn of(
        job: &spork_model::Job,
        layout: &spork_model::layout::Layout,
        press: Option<&spork_model::library::Press>,
    ) -> Self {
        let (_, offset) = effective(
            layout.sheet.back_registration,
            press.and_then(|p| p.back_registration),
        );
        Self {
            offset,
            sheet: layout.sheet.clone(),
            press: press.cloned(),
            output: job.output.clone(),
        }
    }
}

/// A calculation and what its readings were taken with.
#[derive(Clone, Debug, PartialEq)]
pub struct Calculation {
    /// The layout.
    pub layout: LayoutId,
    /// The number the answer is kept under.
    pub ticket: u64,
    /// The press of the layout at the time.
    pub press: Option<spork_model::AssetId>,
    /// What the measured sheet was printed with.
    pub basis: Printed,
}

impl Calculation {
    /// Whether the readings were taken for this layout on this press.
    #[must_use]
    pub fn belongs_to(&self, layout: LayoutId, press: Option<&spork_model::AssetId>) -> bool {
        self.layout == layout && self.press.as_ref() == press
    }

    /// Whether the correction or the sheet setup changed since, so the result no longer fits
    /// (applying it would correct twice, or fit the readings at other places).
    #[must_use]
    pub fn stale(&self, now: &Printed) -> bool {
        self.basis != *now
    }
}

/// A field that does not read as a length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;

/// The text of one reading; `Ok(None)` for an empty field.
///
/// # Errors
/// The text is not a length.
pub fn value(text: &str, style: DecimalStyle) -> Result<Option<Length>, Unreadable> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    match number::parse(NumberKind::Length(Unit::Mm), text, style) {
        Ok(Number::Length(length)) => Ok(Some(length)),
        _ => Err(Unreadable),
    }
}

/// The points at which something was read; a field that does not read counts as not read.
#[must_use]
pub fn readings(texts: &Texts, style: DecimalStyle) -> Vec<RegistrationReading> {
    POINTS
        .iter()
        .zip(texts)
        .filter_map(|((point, _), [x, y])| {
            let x = value(x, style).ok().flatten();
            let y = value(y, style).ok().flatten();
            (x.is_some() || y.is_some()).then_some(RegistrationReading {
                point: *point,
                x,
                y,
            })
        })
        .collect()
}

/// Why "Calculate" is not possible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotReady {
    /// A field does not read as a length.
    Invalid,
    /// An axis has fewer than three readings.
    TooFew,
    /// The three readings of an axis are on one line.
    Line,
    /// The test sheet was printed with another correction than the one in effect.
    Reprint,
}

impl NotReady {
    /// The Fluent key of the reason.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Invalid => "panel-registration-why-invalid",
            Self::TooFew => "panel-registration-why-three",
            Self::Line => "panel-registration-why-line",
            Self::Reprint => "panel-registration-why-reprint",
        }
    }
}

/// Whether the points (bit 0 = A … bit 4 = E) are on one line: only A, E, C and B, E, D are.
const fn on_one_line(points: u8) -> bool {
    const AEC: u8 = 0b1_0101;
    const BED: u8 = 0b1_1010;
    points == AEC || points == BED
}

/// Whether each axis has at least three readings at points that are not on one line.
///
/// # Errors
/// The reason "Calculate" is greyed.
pub fn ready(texts: &Texts, style: DecimalStyle) -> Result<(), NotReady> {
    let mut points = [0_u8; 2];
    for (at, row) in texts.iter().enumerate() {
        for (axis, text) in row.iter().enumerate() {
            match value(text, style) {
                Ok(Some(_)) => points[axis] |= 1 << at,
                Ok(None) => {}
                Err(Unreadable) => return Err(NotReady::Invalid),
            }
        }
    }
    if points.iter().any(|p| p.count_ones() < 3) {
        return Err(NotReady::TooFew);
    }
    if points.iter().any(|p| on_one_line(*p)) {
        return Err(NotReady::Line);
    }
    Ok(())
}

fn set(doc: DocId, layout: LayoutId, value: Value, revision: Option<u64>) -> Request {
    Request::Dispatch {
        doc,
        command: Command::SetProperty {
            path: PropertyPath {
                target: EntityPath::Layout { id: layout },
                pointer: "/sheet/back_registration".to_owned(),
            },
            value,
        },
        if_revision: revision,
    }
}

/// The direct input: the whole correction of the sheet setup, or none (`null`).
#[must_use]
pub fn set_direct(
    doc: DocId,
    layout: LayoutId,
    offset: Option<DuplexOffset>,
    revision: u64,
) -> Request {
    let value = serde_json::to_value(offset).unwrap_or(Value::Null);
    set(doc, layout, value, Some(revision))
}

/// "Apply to this layout": one transaction.
#[must_use]
pub fn apply(doc: DocId, layout: LayoutId, offset: DuplexOffset, revision: u64) -> Vec<Request> {
    let value = serde_json::to_value(offset).unwrap_or(Value::Null);
    vec![
        Request::BeginTx {
            doc,
            label: Some(Label::new(LABEL)),
            if_revision: Some(revision),
        },
        set(doc, layout, value, None),
        Request::CommitTx { doc },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(cells: &[(usize, usize, &str)]) -> Texts {
        let mut texts = Texts::default();
        for (point, axis, text) in cells {
            texts[*point][*axis] = (*text).to_owned();
        }
        texts
    }

    fn both(points: &[usize]) -> Texts {
        let mut texts = Texts::default();
        for &p in points {
            texts[p] = ["0".to_owned(), "0".to_owned()];
        }
        texts
    }

    #[test]
    fn three_points_on_a_line_are_not_enough() {
        let style = DecimalStyle::Point;
        // A, E, C and B, E, D.
        assert_eq!(ready(&both(&[0, 4, 2]), style), Err(NotReady::Line));
        assert_eq!(ready(&both(&[1, 4, 3]), style), Err(NotReady::Line));
        assert_eq!(ready(&both(&[0, 1]), style), Err(NotReady::TooFew));
        assert_eq!(ready(&both(&[0, 1, 2]), style), Ok(()));
        assert_eq!(ready(&both(&[0, 1, 4]), style), Ok(()));
        assert_eq!(ready(&both(&[0, 2, 4, 1]), style), Ok(()));
    }

    #[test]
    fn each_axis_counts_on_its_own() {
        let style = DecimalStyle::Point;
        let t = texts(&[
            (0, 0, "1"),
            (1, 0, "1"),
            (2, 0, "1"),
            (0, 1, "1"),
            (1, 1, "1"),
        ]);
        assert_eq!(ready(&t, style), Err(NotReady::TooFew));
        let t = texts(&[(0, 0, "x")]);
        assert_eq!(ready(&t, style), Err(NotReady::Invalid));
    }

    #[test]
    fn readings_leave_out_what_was_not_read() {
        let t = texts(&[(0, 0, "0,4"), (2, 1, "-0,3"), (3, 0, " ")]);
        let read = readings(&t, DecimalStyle::Comma);
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].point, RegistrationPoint::A);
        assert_eq!(read[0].x, Some(Length::mm(0.4)));
        assert_eq!(read[0].y, None);
        assert_eq!(read[1].y, Some(Length::mm(-0.3)));
    }

    #[test]
    fn a_result_holds_for_its_press_and_its_correction_only() {
        let layout = LayoutId(uuid::Uuid::from_u128(1));
        let other = LayoutId(uuid::Uuid::from_u128(2));
        let a = spork_model::AssetId::new("press.a").expect("id");
        let b = spork_model::AssetId::new("press.b").expect("id");
        let printed = Printed {
            offset: DuplexOffset {
                dx: Length::mm(0.2),
                ..DuplexOffset::default()
            },
            sheet: SheetSetup::default(),
            press: None,
            output: spork_model::output::OutputSettings::default(),
        };
        let calc = Calculation {
            layout,
            ticket: 1,
            press: Some(a.clone()),
            basis: printed.clone(),
        };
        assert!(calc.belongs_to(layout, Some(&a)));
        // Another press, even with the same correction, or another layout.
        assert!(!calc.belongs_to(layout, Some(&b)));
        assert!(!calc.belongs_to(other, Some(&a)));
        assert!(!calc.stale(&printed));
        // The correction changed after the sheet was printed (applied, edited, or a new sheet
        // exported with it).
        let corrected = Printed {
            offset: DuplexOffset::default(),
            ..printed.clone()
        };
        assert!(calc.stale(&corrected));
        // The sheet setup changed: the points are elsewhere on the rebuilt sheet.
        let mut other = printed;
        other.sheet.work_style = WorkStyle::WorkAndTurn;
        assert!(calc.stale(&other));
        // The output turns the back otherwise: the errors read in other directions.
        let mut turned = calc.basis.clone();
        turned.output.back_rotation = Some(spork_model::output::BackRotation::R180);
        assert!(calc.stale(&turned));
    }

    #[test]
    fn the_sheet_setup_goes_before_the_press() {
        let a = DuplexOffset {
            rotation: 1.0,
            ..DuplexOffset::default()
        };
        let b = DuplexOffset {
            rotation: 2.0,
            ..DuplexOffset::default()
        };
        assert_eq!(effective(Some(a), Some(b)), (Source::Sheet, a));
        assert_eq!(effective(None, Some(b)), (Source::Press, b));
        assert_eq!(
            effective(None, None),
            (Source::None, DuplexOffset::default())
        );
        assert!(has_own_back(WorkStyle::WorkAndBack));
        assert!(!has_own_back(WorkStyle::WorkAndTurn));
        assert!(!has_own_back(WorkStyle::Simplex));
    }
}
