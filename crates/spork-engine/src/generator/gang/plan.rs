// SPDX-License-Identifier: GPL-3.0-or-later

//! Gang planning (spec `engine-geometrie` 7h): patterns from the packers (phase 1), run
//! lengths from the covering LP, rounded and improved by leaving out or merging forms
//! (phase 2), and the limit on forms.

use std::collections::BTreeMap;

use spork_geom::Rect;

use super::lp;
use super::pack::{self, BLOCK_PACKERS, PACKERS, Packer, Piece, Spec};

/// Relative cost bonus per distinct item of a pattern: of two equally good patterns the one
/// with more items wins.
const MIX_BONUS: f64 = 1e-7;

/// At most this many target runs.
const MAX_TARGETS: usize = 48;

/// What the planner works with.
pub(crate) struct Planner {
    /// Items: sizes with spacing, turnability, quantities.
    pub specs: Vec<Spec>,
    /// Bleed of each item on every edge, in points.
    pub bleed: Vec<f64>,
    /// Trimmed area of each item.
    pub area: Vec<f64>,
    /// Priority of each item.
    pub priority: Vec<u32>,
    /// Space to fill: the room plus spacing.
    pub room: (f64, f64),
    /// Area of the room, for the use of a pattern.
    pub room_area: f64,
    /// Gap between pieces.
    pub spacing: f64,
    /// Only patterns the guillotine can cut.
    pub guillotine_only: bool,
    /// Only block patterns (module `blocks`).
    pub blocks: bool,
    /// Weight of the use of a pattern in its cost (`min_waste`).
    pub lambda: f64,
    /// Cost of a form in sheets.
    pub form_cost: f64,
    /// Patterns found so far.
    pub pool: Vec<Pattern>,
    seen: BTreeMap<Vec<u32>, usize>,
    merged: BTreeMap<Vec<usize>, Option<usize>>,
}

/// Which items a sheet holds how often, and where.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pattern {
    /// Pieces per item.
    pub counts: Vec<u32>,
    /// The pieces.
    pub pieces: Vec<Piece>,
}

/// Forms with their runs: `(pattern, sheets)`, ordered by pattern.
pub(crate) type Plan = Vec<(usize, u64)>;

impl Planner {
    /// A planner without patterns.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        specs: Vec<Spec>,
        bleed: Vec<f64>,
        area: Vec<f64>,
        priority: Vec<u32>,
        room: (f64, f64),
        spacing: f64,
        (guillotine_only, blocks): (bool, bool),
        lambda: f64,
        form_cost: f64,
    ) -> Self {
        Self {
            specs,
            bleed,
            area,
            priority,
            room: (room.0 + spacing, room.1 + spacing),
            room_area: room.0 * room.1,
            spacing,
            guillotine_only,
            blocks,
            lambda,
            form_cost,
            pool: Vec::new(),
            seen: BTreeMap::new(),
            merged: BTreeMap::new(),
        }
    }

    /// The trimmed rectangle of a piece, relative to the room.
    pub fn trim(&self, p: &Piece) -> Rect {
        let b = self.bleed[p.item];
        let r = p.rect;
        Rect::new(
            r.x0 + b,
            r.y0 + b,
            r.x1 - self.spacing - b,
            r.y1 - self.spacing - b,
        )
    }

    /// The two orders: area, then longest side, both descending; ties by priority, then list.
    pub fn orders(&self) -> [Vec<usize>; 2] {
        let n = self.specs.len();
        let by = |key: &dyn Fn(usize) -> f64| {
            let mut o: Vec<usize> = (0..n).collect();
            o.sort_by(|&a, &b| {
                key(b)
                    .total_cmp(&key(a))
                    .then(self.priority[b].cmp(&self.priority[a]))
                    .then(a.cmp(&b))
            });
            o
        };
        [
            by(&|i| self.specs[i].w * self.specs[i].h),
            by(&|i| self.specs[i].w.max(self.specs[i].h)),
        ]
    }

    /// The packers that make patterns: the block packers for block patterns, else the others.
    pub fn packers(&self) -> &'static [Packer] {
        if self.blocks {
            &BLOCK_PACKERS
        } else {
            &PACKERS
        }
    }

    /// Fills a sheet; `None` when nothing fits or guillotine cuts are required and the
    /// pattern does not allow them.
    fn try_fill(&self, packer: Packer, order: &[usize], want: &[u32]) -> Option<Pattern> {
        let pieces = pack::fill(packer, self.room, &self.specs, order, want);
        if pieces.is_empty() {
            return None;
        }
        let cuttable = matches!(packer, Packer::Guillotine | Packer::Blocks { .. });
        if self.guillotine_only && !cuttable {
            let trims: Vec<Rect> = pieces.iter().map(|p| self.trim(p)).collect();
            let paper = Rect::new(0.0, 0.0, self.room.0, self.room.1);
            crate::cutplan::plan(paper, &trims).ok()?;
        }
        let mut counts = vec![0u32; self.specs.len()];
        for p in &pieces {
            counts[p.item] += 1;
        }
        Some(Pattern { counts, pieces })
    }

    /// Adds a pattern unless one with the same counts exists; its index.
    fn add(&mut self, p: Pattern) -> usize {
        if let Some(&i) = self.seen.get(&p.counts) {
            return i;
        }
        self.seen.insert(p.counts.clone(), self.pool.len());
        self.pool.push(p);
        self.pool.len() - 1
    }

    /// Phase 1: patterns for the target runs and one of each item alone.
    pub fn generate(&mut self) {
        let n = self.specs.len();
        let mut targets: Vec<u64> = self
            .specs
            .iter()
            .flat_map(|s| (1..=4).map(move |k| s.quantity.div_ceil(k)))
            .filter(|&t| t > 0)
            .collect();
        targets.sort_unstable();
        targets.dedup();
        if targets.len() > MAX_TARGETS {
            let len = targets.len();
            let mut picked: Vec<u64> = (0..MAX_TARGETS)
                .map(|j| targets[j * (len - 1) / (MAX_TARGETS - 1)])
                .collect();
            picked.dedup();
            targets = picked;
        }
        let mut wants: Vec<Vec<u32>> = targets
            .iter()
            .map(|&r| {
                self.specs
                    .iter()
                    .map(|s| u32::try_from(s.quantity.div_ceil(r)).unwrap_or(u32::MAX))
                    .collect()
            })
            .collect();
        for i in 0..n {
            let mut w = vec![0; n];
            w[i] = u32::MAX;
            wants.push(w);
        }
        let orders = self.orders();
        for want in &wants {
            for order in &orders {
                for &packer in self.packers() {
                    if let Some(p) = self.try_fill(packer, order, want) {
                        self.add(p);
                    }
                }
            }
        }
    }

    /// Cost of one sheet of pattern `p`.
    fn cost(&self, p: usize) -> f64 {
        let counts = &self.pool[p].counts;
        let used: f64 = counts
            .iter()
            .zip(&self.area)
            .map(|(&c, a)| f64::from(c) * a)
            .sum();
        let distinct = counts.iter().filter(|&&c| c > 0).count() as f64;
        (1.0 + self.lambda * used / self.room_area) * (1.0 - MIX_BONUS * distinct)
    }

    /// Cost of a plan: sheets weighted by pattern plus the forms.
    pub fn plan_cost(&self, plan: &Plan) -> f64 {
        plan.iter()
            .map(|&(p, x)| self.cost(p) * x as f64)
            .sum::<f64>()
            + self.form_cost * plan.len() as f64
    }

    /// Whether every item is on one of the patterns of `set`.
    fn covers(&self, set: &[usize]) -> bool {
        (0..self.specs.len())
            .all(|i| self.specs[i].quantity == 0 || set.iter().any(|&p| self.pool[p].counts[i] > 0))
    }

    /// The LP over the patterns of `set`; with `unit` every sheet costs 1.
    pub fn lp(&self, set: &[usize], unit: bool) -> Option<Vec<f64>> {
        let columns: Vec<Vec<f64>> = set
            .iter()
            .map(|&p| self.pool[p].counts.iter().map(|&c| f64::from(c)).collect())
            .collect();
        let q: Vec<f64> = self.specs.iter().map(|s| s.quantity as f64).collect();
        let c: Vec<f64> = set
            .iter()
            .map(|&p| if unit { 1.0 } else { self.cost(p) })
            .collect();
        lp::cover(&columns, &q, &c)
    }

    /// Sheets of the LP over every pattern with every sheet costing 1, rounded up: no plan
    /// from these patterns needs fewer.
    pub fn lp_sheets(&self) -> u64 {
        let all: Vec<usize> = (0..self.pool.len()).collect();
        self.lp(&all, true).map_or(0, |x| {
            libm::ceil(x.iter().sum::<f64>() - 1e-9).max(0.0) as u64
        })
    }

    /// Whether the plan prints every quantity.
    fn enough(&self, plan: &Plan) -> bool {
        (0..self.specs.len()).all(|i| {
            plan.iter()
                .map(|&(p, x)| u64::from(self.pool[p].counts[i]) * x)
                .sum::<u64>()
                >= self.specs[i].quantity
        })
    }

    /// The LP over `set` made whole: rounded up, or rounded down and topped up sheet by sheet;
    /// the cheaper wins, a tie goes to rounding up. Each form is then lowered sheet by sheet
    /// while every quantity stays covered. With `residual` the top-up may also use a new
    /// pattern made for what rounding down leaves missing.
    pub fn integer(&mut self, set: &[usize], residual: bool) -> Option<Plan> {
        let mut set = set.to_vec();
        set.sort_unstable();
        let x = self.lp(&set, false)?;
        let whole = |round: fn(f64) -> f64| -> Plan {
            set.iter()
                .zip(&x)
                .map(|(&p, &v)| (p, round(v).max(0.0) as u64))
                .collect()
        };
        let up = self.lower(whole(|v| libm::ceil(v - 1e-9)));
        let floor = whole(|v| libm::floor(v + 1e-9));
        let mut pool = set.clone();
        if residual {
            let missing = self.missing(&floor);
            if let Some(r) = self.residual(&missing)
                && !pool.contains(&r)
            {
                pool.push(r);
            }
        }
        let down = self.lower(self.top_up(&pool, floor));
        Some(if self.plan_cost(&down) < self.plan_cost(&up) - 1e-9 {
            down
        } else {
            up
        })
    }

    /// Adds sheets until every quantity is covered: each time one of the pattern in `set` that
    /// covers the most missing pieces per cost, a new form with its form cost; ties go to
    /// forms of the plan, then to the first pattern.
    fn top_up(&self, set: &[usize], mut plan: Plan) -> Plan {
        loop {
            let missing = self.missing(&plan);
            if missing.iter().all(|&m| m == 0) {
                return plan;
            }
            let mut best: Option<(f64, bool, usize)> = None;
            for &p in set {
                let covered: u64 = self.pool[p]
                    .counts
                    .iter()
                    .zip(&missing)
                    .map(|(&c, &m)| u64::from(c).min(m))
                    .sum();
                if covered == 0 {
                    continue;
                }
                let held = plan.iter().any(|&(q, x)| q == p && x > 0);
                let cost = self.cost(p) + if held { 0.0 } else { self.form_cost };
                let score = covered as f64 / cost;
                let better = match best {
                    None => true,
                    Some((s, h, _)) => {
                        score > s + 1e-12 || ((score - s).abs() <= 1e-12 && held && !h)
                    }
                };
                if better {
                    best = Some((score, held, p));
                }
            }
            let Some((_, _, p)) = best else {
                return plan;
            };
            match plan.iter_mut().find(|(q, _)| *q == p) {
                Some(form) => form.1 += 1,
                None => {
                    plan.push((p, 1));
                    plan.sort_unstable();
                }
            }
        }
    }

    /// Pieces each item still lacks under `plan`.
    fn missing(&self, plan: &Plan) -> Vec<u64> {
        (0..self.specs.len())
            .map(|i| {
                let got: u64 = plan
                    .iter()
                    .map(|&(p, x)| u64::from(self.pool[p].counts[i]) * x)
                    .sum();
                self.specs[i].quantity.saturating_sub(got)
            })
            .collect()
    }

    /// A pattern that wants exactly the missing pieces: of all packers and orders the one that
    /// covers the most of them, the first on a tie.
    fn residual(&mut self, missing: &[u64]) -> Option<usize> {
        if missing.iter().all(|&m| m == 0) {
            return None;
        }
        let want: Vec<u32> = missing
            .iter()
            .map(|&m| u32::try_from(m).unwrap_or(u32::MAX))
            .collect();
        let mut best: Option<(u64, Pattern)> = None;
        for order in self.orders() {
            for &packer in self.packers() {
                if let Some(p) = self.try_fill(packer, &order, &want) {
                    let covered: u64 = p
                        .counts
                        .iter()
                        .zip(missing)
                        .map(|(&c, &m)| u64::from(c).min(m))
                        .sum();
                    if best.as_ref().is_none_or(|(b, _)| covered > *b) {
                        best = Some((covered, p));
                    }
                }
            }
        }
        best.map(|(_, p)| self.add(p))
    }

    /// Lowers each form sheet by sheet while every quantity stays covered; drops empty forms.
    fn lower(&self, mut plan: Plan) -> Plan {
        loop {
            let mut changed = false;
            for k in 0..plan.len() {
                while plan[k].1 > 0 {
                    plan[k].1 -= 1;
                    if self.enough(&plan) {
                        changed = true;
                    } else {
                        plan[k].1 += 1;
                        break;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        plan.retain(|&(_, x)| x > 0);
        plan
    }

    /// A pattern holding every item of patterns `a` and `b`: the smallest target run at which
    /// each of them gets its wanted pieces.
    fn merge(&mut self, a: usize, b: usize) -> Option<usize> {
        let items: Vec<usize> = (0..self.specs.len())
            .filter(|&i| self.pool[a].counts[i] > 0 || self.pool[b].counts[i] > 0)
            .collect();
        if let Some(&known) = self.merged.get(&items) {
            return known;
        }
        let n = self.specs.len();
        let orders = self.orders();
        let attempt = |r: u64| -> Option<Pattern> {
            let mut want = vec![0u32; n];
            for &i in &items {
                want[i] = u32::try_from(self.specs[i].quantity.div_ceil(r)).unwrap_or(u32::MAX);
            }
            orders.iter().find_map(|order| {
                self.packers().iter().find_map(|&packer| {
                    let p = self.try_fill(packer, order, &want)?;
                    items.iter().all(|&i| p.counts[i] >= want[i]).then_some(p)
                })
            })
        };
        let top = items
            .iter()
            .map(|&i| self.specs[i].quantity)
            .max()
            .unwrap_or(1)
            .max(1);
        let found = attempt(top).map(|mut best| {
            let (mut lo, mut hi) = (1u64, top);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                match attempt(mid) {
                    Some(p) => {
                        best = p;
                        hi = mid;
                    }
                    None => lo = mid + 1,
                }
            }
            best
        });
        let index = found.map(|p| self.add(p));
        self.merged.insert(items, index);
        index
    }

    /// Plans that leave out one form or merge two neighbours in run order, each re-planned.
    fn candidates(&mut self, plan: &Plan) -> Vec<Plan> {
        let set: Vec<usize> = plan.iter().map(|&(p, _)| p).collect();
        let mut out = Vec::new();
        for &(p, _) in plan {
            let rest: Vec<usize> = set.iter().copied().filter(|&q| q != p).collect();
            if !rest.is_empty() && self.covers(&rest) {
                out.extend(self.integer(&rest, false));
            }
        }
        let mut by_run = plan.clone();
        by_run.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        for pair in by_run.windows(2) {
            let (a, b) = (pair[0].0, pair[1].0);
            if let Some(m) = self.merge(a, b) {
                let mut next: Vec<usize> =
                    set.iter().copied().filter(|&q| q != a && q != b).collect();
                if !next.contains(&m) {
                    next.push(m);
                }
                out.extend(self.integer(&next, false));
            }
        }
        out
    }

    /// Takes the cheapest candidate while the cost does not rise.
    pub fn improve(&mut self, mut plan: Plan) -> Plan {
        loop {
            let now = self.plan_cost(&plan);
            let best = self.cheapest(&plan);
            match best {
                Some((cost, next)) if cost <= now + 1e-9 * now.max(1.0) => plan = next,
                _ => return plan,
            }
        }
    }

    /// Takes the cheapest candidate until at most `limit` forms are left; `None` when no
    /// candidate is left.
    pub fn force(&mut self, mut plan: Plan, limit: usize) -> Option<Plan> {
        while plan.len() > limit {
            plan = self.cheapest(&plan)?.1;
        }
        Some(plan)
    }

    /// The cheapest candidate with fewer forms than `plan`; ties go to the first.
    fn cheapest(&mut self, plan: &Plan) -> Option<(f64, Plan)> {
        let mut best: Option<(f64, Plan)> = None;
        for c in self.candidates(plan) {
            if c.len() >= plan.len() {
                continue;
            }
            let cost = self.plan_cost(&c);
            if best
                .as_ref()
                .is_none_or(|(b, _)| cost < *b - 1e-9 * b.max(1.0))
            {
                best = Some((cost, c));
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planner(sizes: &[(f64, f64, u64)], room: (f64, f64), form_cost: f64) -> Planner {
        let n = sizes.len();
        let mut p = Planner::new(
            sizes
                .iter()
                .map(|&(w, h, q)| Spec {
                    w,
                    h,
                    turnable: true,
                    quantity: q,
                })
                .collect(),
            vec![0.0; n],
            sizes.iter().map(|&(w, h, _)| w * h).collect(),
            vec![0; n],
            room,
            0.0,
            (false, false),
            0.0,
            form_cost,
        );
        p.generate();
        p
    }

    /// A planner over hand-made patterns: items of area `area`, room 10 × 10.
    fn by_hand(q: &[u64], area: &[f64], patterns: &[[u32; 3]], form_cost: f64) -> Planner {
        let n = q.len();
        let mut p = Planner::new(
            q.iter()
                .map(|&quantity| Spec {
                    w: 1.0,
                    h: 1.0,
                    turnable: false,
                    quantity,
                })
                .collect(),
            vec![0.0; n],
            area.to_vec(),
            vec![0; n],
            (10.0, 10.0),
            0.0,
            (false, false),
            0.0,
            form_cost,
        );
        for c in patterns {
            p.pool.push(Pattern {
                counts: c[..n].to_vec(),
                pieces: Vec::new(),
            });
        }
        p
    }

    #[test]
    fn a_tie_between_both_roundings_goes_to_rounding_up() {
        // Three items, each pattern holds two: the LP prints half a sheet of each. Rounded
        // up and lowered, the first form goes; rounded down and topped up, the first two stay.
        // Both need two sheets.
        let mut p = by_hand(
            &[1, 1, 1],
            &[1.0; 3],
            &[[1, 1, 0], [0, 1, 1], [1, 0, 1]],
            0.0,
        );
        assert_eq!(p.integer(&[0, 1, 2], false), Some(vec![(1, 1), (2, 1)]));
    }

    #[test]
    fn rounding_down_and_topping_up_saves_a_form() {
        // The LP prints 1, ½ and ¾ sheets of patterns 1 to 3. Rounding up keeps three forms.
        // Rounding down keeps one sheet of pattern 1; topping up adds two more of it (a form
        // of the plan) and one of pattern 2. Lowering then takes back one sheet of pattern 1:
        // three sheets on two forms.
        let mut p = by_hand(
            &[1, 1, 3],
            &[1.0; 3],
            &[[1, 0, 0], [1, 0, 1], [0, 2, 1], [0, 0, 2]],
            1.0,
        );
        assert_eq!(p.integer(&[0, 1, 2, 3], false), Some(vec![(1, 2), (2, 1)]));
    }

    #[test]
    fn topping_up_prefers_forms_of_the_plan() {
        // Equal value: the form of the plan wins over the first pattern.
        let p = by_hand(
            &[2, 1, 1],
            &[1.0; 3],
            &[[1, 0, 1], [1, 1, 0], [0, 0, 1]],
            0.0,
        );
        assert_eq!(p.top_up(&[0, 1, 2], vec![(1, 1), (2, 1)]), [(1, 2), (2, 1)]);
        // A new form costs its form cost: one sheet of a held form covering one piece beats a
        // new form covering two.
        let p = by_hand(&[3, 1], &[1.0; 2], &[[2, 0, 0], [1, 1, 0]], 10.0);
        assert_eq!(p.top_up(&[0, 1], vec![(1, 1)]), [(1, 3)]);
    }

    #[test]
    fn the_sheet_bound_counts_every_sheet_alike() {
        // Pattern 0 prints three of A and one of B on a full sheet, pattern 1 two of A on a
        // fifth of one. Two sheets of pattern 0 print enough. Weighing use, one sheet of
        // pattern 0 and one and a half of pattern 1 cost less: 2.5 sheets. The bound counts
        // sheets: 2.
        let mut p = by_hand(&[6, 1], &[10.0, 70.0], &[[3, 1, 0], [2, 0, 0]], 0.0);
        p.lambda = 1.0;
        let weighed: f64 = p.lp(&[0, 1], false).unwrap().iter().sum();
        assert!((weighed - 2.5).abs() < 1e-9, "{weighed}");
        assert_eq!(p.lp_sheets(), 2);
    }

    fn solve(p: &mut Planner) -> Plan {
        let all: Vec<usize> = (0..p.pool.len()).collect();
        let first = p.integer(&all, true).expect("feasible");
        p.improve(first)
    }

    fn produced(p: &Planner, plan: &Plan, item: usize) -> u64 {
        plan.iter()
            .map(|&(k, x)| u64::from(p.pool[k].counts[item]) * x)
            .sum()
    }

    #[test]
    fn two_items_of_one_size_share_one_form() {
        // 8 pieces a sheet, 1000 of each: 250 sheets of 4 + 4.
        let mut p = planner(
            &[(100.0, 100.0, 1000), (100.0, 100.0, 1000)],
            (400.0, 200.0),
            0.0,
        );
        let plan = solve(&mut p);
        assert_eq!(plan.len(), 1, "{plan:?}");
        assert_eq!(plan[0].1, 250);
        assert_eq!(p.pool[plan[0].0].counts, [4, 4]);
    }

    #[test]
    fn quantities_three_to_one_split_the_sheet_three_to_one() {
        let mut p = planner(
            &[(100.0, 100.0, 3000), (100.0, 100.0, 1000)],
            (400.0, 200.0),
            0.0,
        );
        let plan = solve(&mut p);
        assert_eq!(plan, [(plan[0].0, 500)]);
        assert_eq!(p.pool[plan[0].0].counts, [6, 2]);
    }

    #[test]
    fn form_costs_merge_forms() {
        // Very different quantities: two forms save sheets, one form saves a form.
        let sizes = [(100.0, 100.0, 10_000), (100.0, 100.0, 100)];
        let mut cheap = planner(&sizes, (400.0, 200.0), 0.0);
        let plan = solve(&mut cheap);
        let sheets: u64 = plan.iter().map(|f| f.1).sum();
        // 10,100 pieces at 8 a sheet need at least 1,263 sheets.
        assert!(sheets <= 1_264, "{plan:?}");
        for (i, s) in sizes.iter().enumerate() {
            assert!(produced(&cheap, &plan, i) >= s.2);
        }
        let mut dear = planner(&sizes, (400.0, 200.0), 1_000.0);
        let plan = solve(&mut dear);
        assert_eq!(plan.len(), 1, "{plan:?}");
    }

    #[test]
    fn the_form_limit_is_kept() {
        let sizes = [
            (100.0, 100.0, 5000),
            (100.0, 50.0, 3000),
            (50.0, 50.0, 800),
            (200.0, 100.0, 400),
        ];
        let mut p = planner(&sizes, (400.0, 300.0), 0.0);
        let plan = solve(&mut p);
        let limited = p.force(plan, 1).expect("one form holds all");
        assert_eq!(limited.len(), 1);
        for (i, s) in sizes.iter().enumerate() {
            assert!(produced(&p, &limited, i) >= s.2);
        }
    }
}
