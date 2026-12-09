// SPDX-License-Identifier: GPL-3.0-or-later

//! Partition names and ids shared by JDF, XJDF, PPF and cut data (spec section 2).

use spork_geom::Side;
use spork_model::common::LayoutId;
use spork_model::{Job, SheetKey};

/// `SignatureName`: `L` and the number of the layout in the job, from 1. Layouts that are
/// not in the job get `L0`.
#[must_use]
pub fn signature_name(job: &Job, layout: LayoutId) -> String {
    let n = job
        .layouts
        .iter()
        .position(|l| l.id == layout)
        .map_or(0, |i| i + 1);
    format!("L{n}")
}

/// `SheetName`: `S` and the index of the sheet in its layout, from 1.
#[must_use]
pub fn sheet_name(key: &SheetKey) -> String {
    format!("S{}", u64::from(key.index) + 1)
}

/// `Side` partition value.
#[must_use]
pub fn side_name(side: Side) -> &'static str {
    match side {
        Side::Front => "Front",
        Side::Back => "Back",
    }
}

/// `L<n>-S<m>`, the sheet label of cut data and PPF file names.
#[must_use]
pub fn sheet_label(job: &Job, key: &SheetKey) -> String {
    format!("{}-{}", signature_name(job, key.layout), sheet_name(key))
}

/// Splits `producer` (`"<name> <version>"`, e.g. `"Spork Imposer 0.1.0"`) into the agent
/// name and version of JDF, XJDF and PPF. Without a space after a name the whole text is the
/// name.
#[must_use]
pub fn agent(producer: &str) -> (&str, Option<&str>) {
    match producer.rsplit_once(' ') {
        Some((name, version))
            if !name.is_empty() && version.starts_with(|c: char| c.is_ascii_digit()) =>
        {
            (name, Some(version))
        }
        _ => (producer, None),
    }
}

/// Hands out ids in document order: `r0001`, `r0002`, …
#[derive(Clone, Debug, Default)]
pub struct IdCounter {
    next: u32,
}

impl IdCounter {
    /// A counter starting at `r0001`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The next id.
    pub fn next_id(&mut self) -> String {
        self.next += 1;
        format!("r{:04}", self.next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_the_producer() {
        assert_eq!(
            agent("Spork Imposer 0.1.0"),
            ("Spork Imposer", Some("0.1.0"))
        );
        assert_eq!(agent("Spork Imposer"), ("Spork Imposer", None));
        assert_eq!(agent(""), ("", None));
    }

    #[test]
    fn counts_ids() {
        let mut ids = IdCounter::new();
        assert_eq!(ids.next_id(), "r0001");
        assert_eq!(ids.next_id(), "r0002");
    }

    #[test]
    fn names_sheets_and_sides() {
        let key = SheetKey {
            layout: LayoutId::from(uuid::Uuid::from_u128(7)),
            index: 2,
        };
        assert_eq!(sheet_name(&key), "S3");
        assert_eq!(side_name(Side::Back), "Back");
        let job = Job::new(spork_model::common::JobId::from(uuid::Uuid::from_u128(1)));
        assert_eq!(signature_name(&job, key.layout), "L0");
    }
}
