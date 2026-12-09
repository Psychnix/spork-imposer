// SPDX-License-Identifier: GPL-3.0-or-later

//! The covering LP of gang planning (spec `engine-geometrie` 7h): minimise Σ c·x subject to
//! Σ a·x ≥ q for every item and x ≥ 0, by the two-phase simplex method with Bland's rule.
//! Dense and small: one row per item, one column per pattern. Only `+ − × ÷` on `f64`, so the
//! result is the same on every system.

/// Values closer to zero than this count as zero.
const EPS: f64 = 1e-9;

/// Solves min Σ_j c_j·x_j subject to Σ_j a_ij·x_j ≥ q_i for every row i and x ≥ 0, where
/// `columns[j][i]` is a_ij ≥ 0. Returns x, or `None` when a row with q > 0 has no column that
/// covers it.
pub(crate) fn cover(columns: &[Vec<f64>], q: &[f64], c: &[f64]) -> Option<Vec<f64>> {
    let (m, n) = (q.len(), columns.len());
    // Variables: the columns, one surplus per row, one artificial per row.
    let width = n + 2 * m;
    let rhs = width;
    let mut t = vec![vec![0.0; width + 1]; m];
    for (i, row) in t.iter_mut().enumerate() {
        for (j, col) in columns.iter().enumerate() {
            row[j] = col[i];
        }
        row[n + i] = -1.0;
        row[n + m + i] = 1.0;
        row[rhs] = q[i];
    }
    let mut basis: Vec<usize> = (0..m).map(|i| n + m + i).collect();

    // Phase 1: minimise the artificials.
    let mut cost1 = vec![0.0; width];
    for v in &mut cost1[n + m..] {
        *v = 1.0;
    }
    run(&mut t, &mut basis, &cost1, width)?;
    let infeasibility: f64 = basis
        .iter()
        .zip(&t)
        .filter(|(b, _)| **b >= n + m)
        .map(|(_, row)| row[rhs])
        .sum();
    if infeasibility > EPS * (1.0 + q.iter().sum::<f64>()) {
        return None;
    }
    // Drive the artificials out of the basis where a real column can take their place.
    for i in 0..m {
        if basis[i] >= n + m
            && let Some(j) = (0..n + m).find(|&j| t[i][j].abs() > EPS)
        {
            pivot(&mut t, &mut basis, i, j);
        }
    }

    // Phase 2: the real costs; artificials may no longer enter.
    let mut cost2 = vec![0.0; width];
    cost2[..n].copy_from_slice(c);
    run(&mut t, &mut basis, &cost2, n + m)?;
    let mut x = vec![0.0; n];
    for (i, &b) in basis.iter().enumerate() {
        if b < n {
            x[b] = t[i][rhs].max(0.0);
        }
    }
    Some(x)
}

/// Simplex iterations with Bland's rule for `cost`; only the first `enter` variables may enter
/// the basis. `None` when the problem is unbounded (cannot happen for a covering LP with
/// non-negative costs) or the iteration limit is reached.
fn run(t: &mut [Vec<f64>], basis: &mut [usize], cost: &[f64], enter: usize) -> Option<()> {
    let rhs = cost.len();
    for _ in 0..100_000 {
        // Reduced costs: c_j − c_B · column j.
        let entering = (0..enter).find(|&j| {
            let reduced = cost[j]
                - basis
                    .iter()
                    .zip(t.iter())
                    .map(|(&b, row)| cost[b] * row[j])
                    .sum::<f64>();
            reduced < -EPS && !basis.contains(&j)
        });
        let Some(j) = entering else {
            return Some(());
        };
        // Ratio test; ties go to the basic variable with the smallest index.
        let mut leave: Option<(usize, f64)> = None;
        for (i, row) in t.iter().enumerate() {
            if row[j] > EPS {
                let ratio = row[rhs] / row[j];
                let better = match leave {
                    None => true,
                    Some((l, r)) => ratio < r - EPS || (ratio <= r + EPS && basis[i] < basis[l]),
                };
                if better {
                    leave = Some((i, ratio));
                }
            }
        }
        let (i, _) = leave?;
        pivot(t, basis, i, j);
    }
    None
}

/// Makes variable `j` basic in row `i`.
fn pivot(t: &mut [Vec<f64>], basis: &mut [usize], i: usize, j: usize) {
    let p = t[i][j];
    for v in &mut t[i] {
        *v /= p;
    }
    let row = t[i].clone();
    for (k, other) in t.iter_mut().enumerate() {
        if k != i {
            let f = other[j];
            if f != 0.0 {
                for (v, r) in other.iter_mut().zip(&row) {
                    *v -= f * r;
                }
            }
        }
    }
    basis[i] = j;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(x: &[f64], c: &[f64]) -> f64 {
        x.iter().zip(c).map(|(a, b)| a * b).sum()
    }

    #[test]
    fn a_mixed_pattern_beats_two_single_ones() {
        // Patterns: 8 × A; 8 × B; 4 × A + 4 × B. Need 1000 of each: 250 sheets either way,
        // the costs slightly favour the mixed pattern.
        let columns = vec![vec![8.0, 0.0], vec![0.0, 8.0], vec![4.0, 4.0]];
        let c = [1.0, 1.0, 1.0 - 1e-6];
        let x = cover(&columns, &[1000.0, 1000.0], &c).unwrap();
        assert!((x[2] - 250.0).abs() < 1e-6, "{x:?}");
        assert!(x[0].abs() < 1e-9 && x[1].abs() < 1e-9);
    }

    #[test]
    fn the_optimum_of_a_small_covering_problem() {
        // min x0 + x1 + x2 with 3x0 + x2 ≥ 9, 2x1 + x2 ≥ 8, x2 ≥ 1 … the optimum is 6.5:
        // x2 = 1 covers one of each, x0 = 8/3, x1 = 3.5.
        let columns = vec![
            vec![3.0, 0.0, 0.0],
            vec![0.0, 2.0, 0.0],
            vec![1.0, 1.0, 1.0],
        ];
        let c = [1.0, 1.0, 1.0];
        let q = [9.0, 8.0, 1.0];
        let x = cover(&columns, &q, &c).unwrap();
        assert!(
            (total(&x, &c) - (8.0 / 3.0 + 3.5 + 1.0)).abs() < 1e-9,
            "{x:?}"
        );
        for (i, &need) in q.iter().enumerate() {
            let got: f64 = columns.iter().zip(&x).map(|(col, v)| col[i] * v).sum();
            assert!(got >= need - 1e-9);
        }
    }

    #[test]
    fn a_row_no_column_covers_is_infeasible() {
        let columns = vec![vec![1.0, 0.0]];
        assert_eq!(cover(&columns, &[5.0, 3.0], &[1.0]), None);
    }

    #[test]
    fn blands_rule_picks_one_of_equal_optima() {
        // One sheet covers all three rows either with column 2 alone or with half of
        // columns 1 and 3. The degenerate ratio tests leave the row of the smallest basic
        // variable, which ends at the second.
        let columns = vec![
            vec![1.0, 0.0, 0.0],
            vec![2.0, 2.0, 0.0],
            vec![1.0, 2.0, 1.0],
            vec![0.0, 2.0, 2.0],
        ];
        let x = cover(&columns, &[1.0, 1.0, 1.0], &[1.0; 4]).unwrap();
        let want = [0.0, 0.5, 0.0, 0.5];
        assert!(
            x.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-9),
            "{x:?}"
        );
    }

    #[test]
    fn rows_with_zero_need_cost_nothing() {
        let columns = vec![vec![2.0, 1.0], vec![0.0, 4.0]];
        let x = cover(&columns, &[0.0, 8.0], &[1.0, 1.0]).unwrap();
        assert!((total(&x, &[1.0, 1.0]) - 2.0).abs() < 1e-9, "{x:?}");
    }
}
