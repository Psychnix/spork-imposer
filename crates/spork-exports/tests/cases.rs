// SPDX-License-Identifier: GPL-3.0-or-later

//! The reference jobs of the export tests impose without errors and cover what the exports
//! need: signatures, cut plans, a gang run, tiles, paper and press.

mod common;

use spork_model::Severity;

#[test]
fn reference_jobs_impose() {
    let cases = common::cases();
    assert_eq!(cases.len(), 5);
    for case in &cases {
        assert!(!case.imposed.sheets.is_empty(), "{}: no sheets", case.name);
        let errors: Vec<_> = case
            .imposed
            .issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{}: {errors:?}", case.name);
        assert!(!case.outputs[0].sides.is_empty());
    }
    let by_name = |n: &str| cases.iter().find(|c| c.name == n).expect(n);
    assert!(!by_name("cards-cut").imposed.cut_plans.is_empty());
    assert!(!by_name("gang").imposed.gang_plans.is_empty());
    assert!(
        by_name("saddle-16")
            .imposed
            .sheets
            .iter()
            .all(|s| s.back.is_some())
    );
    assert!(by_name("perfect-sections").imposed.signature_plan.len() >= 3);
}
