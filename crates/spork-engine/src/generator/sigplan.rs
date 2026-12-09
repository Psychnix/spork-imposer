// SPDX-License-Identifier: GPL-3.0-or-later

//! The signature plan "Auto" (plan 5.4, catalog C07): how often to take each allowed fold
//! scheme, and in which order the signatures follow each other.
//!
//! The search is exact. For every capacity a largest signature can have, a dynamic programme
//! over the covered pages finds the cheapest counts of the schemes no larger than it; the
//! cheapest plan over all of them wins.

use spork_model::layout::{Collect, PlanWeights, SmallSignatures};

/// What a plan costs besides its blank pages.
pub(super) struct Costs {
    /// Sheets of one section.
    pub sheets: u32,
    /// Signature positions on a printed sheet.
    pub per_sheet: u32,
    /// Every position carries the same signature (double production).
    pub repeat: bool,
    /// Forms of a printed sheet: 2 with a back form of its own, else 1.
    pub forms_per_sheet: u32,
    /// Weights of the targets.
    pub weights: PlanWeights,
}

impl Costs {
    /// Weighted forms of `k` signatures of one scheme, plus `per_sig` for each of them.
    fn of(&self, k: u32, per_sig: u64) -> u64 {
        let sections = u64::from(k) * u64::from(self.sheets);
        let printed = if self.repeat {
            sections
        } else {
            sections.div_ceil(u64::from(self.per_sheet.max(1)))
        };
        u64::from(self.weights.forms) * printed * u64::from(self.forms_per_sheet)
            + per_sig * u64::from(k)
    }
}

/// Counts per scheme for `needed` pages, where one signature of scheme `i` holds
/// `capacities[i]` pages; ties go to fewer blank pages, then fewer signatures, then the plan
/// with larger schemes found first.
pub(super) fn optimise(needed: u32, capacities: &[u32], costs: &Costs) -> Vec<u32> {
    let n = capacities.len();
    let Some(&largest) = capacities.iter().max() else {
        return Vec::new();
    };
    if needed == 0 || largest == 0 {
        return vec![0; n];
    }
    // A plan that covers `needed + largest` pages or more has a signature it can do without.
    let limit = (needed + largest - 1) as usize;
    let w = costs.weights;
    let mut tops: Vec<u32> = capacities.to_vec();
    tops.sort_unstable_by(|a, b| b.cmp(a));
    tops.dedup();

    // (total cost, blank pages, signatures, counts)
    let mut best: Option<(u64, u32, u32, Vec<u32>)> = None;
    for &top in tops.iter().filter(|&&c| c > 0) {
        let groups: Vec<usize> = (0..n)
            .filter(|&i| capacities[i] > 0 && capacities[i] <= top)
            .collect();
        // dp[c] = (cost, signatures) of the cheapest counts covering exactly c pages.
        let mut dp: Vec<Option<(u64, u32)>> = vec![None; limit + 1];
        dp[0] = Some((0, 0));
        // choice[g][c] = how many signatures of group g the best state at c takes.
        let mut choice: Vec<Vec<u32>> = Vec::with_capacity(groups.len());
        for &i in &groups {
            let cap = capacities[i] as usize;
            let small = if capacities[i] < top { w.small } else { 0 };
            let per_sig = u64::from(w.signatures) + u64::from(small);
            let mut next: Vec<Option<(u64, u32)>> = vec![None; limit + 1];
            let mut picked = vec![0u32; limit + 1];
            for (c, state) in dp.iter().enumerate() {
                let Some((cost, sigs)) = *state else {
                    continue;
                };
                let mut k = 0u32;
                let mut at = c;
                while at <= limit {
                    let candidate = (cost + costs.of(k, per_sig), sigs + k);
                    if next[at].is_none_or(|old| candidate < old) {
                        next[at] = Some(candidate);
                        picked[at] = k;
                    }
                    k += 1;
                    at += cap;
                }
            }
            dp = next;
            choice.push(picked);
        }
        for (c, state) in dp.iter().enumerate().skip(needed as usize) {
            let Some((cost, sigs)) = *state else {
                continue;
            };
            let blanks = u32::try_from(c).unwrap_or(u32::MAX) - needed;
            let total = cost + u64::from(w.blanks) * u64::from(blanks);
            if best
                .as_ref()
                .is_some_and(|b| (total, blanks, sigs) >= (b.0, b.1, b.2))
            {
                continue;
            }
            let mut counts = vec![0u32; n];
            let mut at = c;
            for (g, &i) in groups.iter().enumerate().rev() {
                let k = choice[g][at];
                counts[i] = k;
                at -= k as usize * capacities[i] as usize;
            }
            best = Some((total, blanks, sigs, counts));
        }
    }
    best.map_or_else(|| vec![0; n], |b| b.3)
}

/// Where the smaller signatures go in the middle of gathered `large` ones: a place where
/// splitting them costs no printed sheet, as near the middle as that allows (on a tie the
/// earlier one). Free are both ends, every change of scheme and every place where the
/// signatures of the run before it fill whole printed sheets.
fn middle(large: &[usize], costs: &Costs) -> usize {
    let per_sheet = u64::from(costs.per_sheet.max(1));
    let mut run_start = 0usize;
    let mut best = 0usize;
    for at in 0..=large.len() {
        if at > 0 && at < large.len() && large[at] != large[at - 1] {
            run_start = at;
        }
        let in_run = (at - run_start) as u64;
        let free = at == large.len()
            || costs.repeat
            || (in_run * u64::from(costs.sheets)).is_multiple_of(per_sheet);
        if free && (2 * at).abs_diff(large.len()) < (2 * best).abs_diff(large.len()) {
            best = at;
        }
    }
    best
}

/// Scheme indices in plan order for `counts` (see the spec, section 7b): the largest
/// signatures in scheme order, the smaller ones by size at the place `small` gives. Each
/// scheme's signatures fill printed sheets as [`Costs`] counts them.
pub(super) fn order(
    counts: &[u32],
    capacities: &[u32],
    small: SmallSignatures,
    collect: Collect,
    costs: &Costs,
) -> Vec<usize> {
    let top = (0..counts.len())
        .filter(|&i| counts[i] > 0)
        .map(|i| capacities[i])
        .max()
        .unwrap_or(0);
    let expand = |i: usize| std::iter::repeat_n(i, counts[i] as usize);
    let large: Vec<usize> = (0..counts.len())
        .filter(|&i| capacities[i] == top)
        .flat_map(expand)
        .collect();
    let mut smaller: Vec<usize> = (0..counts.len()).filter(|&i| capacities[i] < top).collect();
    // Largest first; stable, so equal sizes keep their scheme order.
    smaller.sort_by(|&a, &b| capacities[b].cmp(&capacities[a]));
    let descending: Vec<usize> = smaller.iter().copied().flat_map(expand).collect();
    let ascending: Vec<usize> = descending.iter().rev().copied().collect();
    let place = match (small, collect) {
        (SmallSignatures::Auto, Collect::Gathering) => SmallSignatures::End,
        (SmallSignatures::Auto, Collect::Inserting) => SmallSignatures::Middle,
        (other, _) => other,
    };
    match (place, collect) {
        (SmallSignatures::Start, _) | (SmallSignatures::End, Collect::Inserting) => {
            [ascending, large].concat()
        }
        (SmallSignatures::Middle, Collect::Gathering) => {
            let at = middle(&large, costs);
            [&large[..at], &descending[..], &large[at..]].concat()
        }
        _ => [large, descending].concat(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn costs(forms_per_sheet: u32) -> Costs {
        Costs {
            sheets: 1,
            per_sheet: 1,
            repeat: false,
            forms_per_sheet,
            weights: PlanWeights::default(),
        }
    }

    #[test]
    fn fifty_two_pages_take_three_sixteens_and_a_four() {
        // F16, F8, F4 on a sheet for F16, work and back.
        assert_eq!(optimise(52, &[16, 8, 4], &costs(2)), [3, 0, 1]);
        // With F32 on the sheet: F32 + F16 + F4.
        assert_eq!(optimise(52, &[16, 32, 8, 4], &costs(2)), [1, 1, 0, 1]);
    }

    #[test]
    fn one_scheme_repeats_until_every_page_has_a_place() {
        assert_eq!(optimise(52, &[16], &costs(2)), [4]);
        assert_eq!(optimise(64, &[16, 8, 4], &costs(2)), [4, 0, 0]);
        assert_eq!(optimise(0, &[16, 8], &costs(2)), [0, 0]);
    }

    #[test]
    fn weights_decide_between_blanks_and_forms() {
        // 60 pages: 3 × F16 + F8 + F4 has no blanks; 4 × F16 adds 4 but saves two forms
        // and two signatures.
        assert_eq!(optimise(60, &[16, 8, 4], &costs(2)), [3, 1, 1]);
        let mut c = costs(2);
        c.weights.blanks = 1;
        assert_eq!(optimise(60, &[16, 8, 4], &c), [4, 0, 0]);
    }

    #[test]
    fn small_signatures_go_where_the_setting_says() {
        let counts = [3, 1, 1];
        let caps = [16, 8, 4];
        let g = Collect::Gathering;
        let i = Collect::Inserting;
        let one = costs(2);
        assert_eq!(
            order(&counts, &caps, SmallSignatures::Auto, g, &one),
            [0, 0, 0, 1, 2]
        );
        assert_eq!(
            order(&counts, &caps, SmallSignatures::Start, g, &one),
            [2, 1, 0, 0, 0]
        );
        assert_eq!(
            order(&counts, &caps, SmallSignatures::Middle, g, &one),
            [0, 1, 2, 0, 0]
        );
        assert_eq!(
            order(&counts, &caps, SmallSignatures::Auto, i, &one),
            [0, 0, 0, 1, 2]
        );
        assert_eq!(
            order(&counts, &caps, SmallSignatures::End, i, &one),
            [2, 1, 0, 0, 0]
        );
    }

    #[test]
    fn small_signatures_in_the_middle_split_no_printed_sheet() {
        let g = Collect::Gathering;
        let mid = SmallSignatures::Middle;
        let mut two = costs(2);
        two.per_sheet = 2;
        // Two F16 share a sheet: the F4 goes before them, not between.
        assert_eq!(order(&[2, 1], &[16, 4], mid, g, &two), [1, 0, 0]);
        // Four: after the first sheet, the middle.
        assert_eq!(order(&[4, 1], &[16, 4], mid, g, &two), [0, 0, 1, 0, 0]);
        // Three: after the first sheet, nearer the middle than the ends.
        assert_eq!(order(&[3, 1], &[16, 4], mid, g, &two), [0, 0, 1, 0]);
        // Two sheets a section fill a sheet with each signature.
        two.sheets = 2;
        assert_eq!(order(&[2, 1], &[32, 8], mid, g, &two), [0, 1, 0]);
        // A change of scheme is free: F16a | F16b.
        two.sheets = 1;
        assert_eq!(order(&[1, 1, 1], &[16, 16, 4], mid, g, &two), [0, 2, 1]);
        // Double production prints each signature on its own sheets.
        two.repeat = true;
        assert_eq!(order(&[2, 1], &[16, 4], mid, g, &two), [0, 1, 0]);
        let mut three = costs(2);
        three.per_sheet = 3;
        // Six F16 on sheets of three: after the third.
        assert_eq!(
            order(&[6, 1], &[16, 4], mid, g, &three),
            [0, 0, 0, 1, 0, 0, 0]
        );
    }
}
