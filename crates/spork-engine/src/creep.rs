// SPDX-License-Identifier: GPL-3.0-or-later

//! Creep (plan 5.11): how far a leaf pushes out at the face, and the calibration aid that
//! derives the factor from a measured dummy.

use std::f64::consts::FRAC_PI_2;

use spork_model::layout::CreepModel;

/// Creep of a leaf wrapped by `depth` spine pairs of paper `leaf` points thick.
#[must_use]
pub fn amount(depth: u32, leaf: f64, factor: f64, model: CreepModel) -> f64 {
    f64::from(depth) * leaf * factor * per_layer(model)
}

/// The factor for which [`amount`] gives `measured` (points) at the innermost leaf, wrapped by
/// `depth` spine pairs; `None` when nothing wraps it or the paper has no thickness.
#[must_use]
pub fn calibrate(measured: f64, depth: u32, leaf: f64, model: CreepModel) -> Option<f64> {
    let unit = amount(depth, leaf, 1.0, model);
    (unit > 0.0).then(|| measured / unit)
}

fn per_layer(model: CreepModel) -> f64 {
    match model {
        CreepModel::Linear => 1.0,
        CreepModel::HalfPi => FRAC_PI_2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_inverts_the_formula() {
        for model in [CreepModel::Linear, CreepModel::HalfPi] {
            let creep = amount(7, 0.3, 1.25, model);
            let factor = calibrate(creep, 7, 0.3, model).expect("factor");
            assert!((factor - 1.25).abs() < 1e-12);
        }
        assert_eq!(calibrate(1.0, 0, 0.3, CreepModel::Linear), None);
        assert_eq!(calibrate(1.0, 4, 0.0, CreepModel::Linear), None);
    }
}
