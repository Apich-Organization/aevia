//! Exact changes of coordinates for correlated affine premises.
//!
//! Select independent normals as the rows of M, complete with coordinate
//! rows and check both inverse identities over Q. For y = M x, every row
//! a x + b becomes (a M^-1)y + b. Project only exact axis bounds, including
//! newly exposed ones after fixing singleton coordinates. Omitting other
//! rows enlarges the domain, so only a successful universal proof transfers.

#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "exact rational field operations with checked nonzero pivots and dense matrices of at most eight rows"
)]

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use num_traits::One;
use num_traits::Signed;
use num_traits::Zero;

use super::super::SparsePoly;
use super::Atom;
use super::Rational as Q;
use super::Relation;
use super::Terms;
use super::bernstein;

const DIM: usize = 8;
const ROWS: usize = 64;
const TERMS: usize = 256;
const DEGREE: u32 = 12;
const INPUT_BITS: u64 = 256;
const INTERMEDIATE_BITS: u64 = 1024;
const WORK: usize = 65_536;
type Matrix = Vec<Vec<Q>>;

fn fits(
    value: &Q,
    limit: u64,
) -> bool {
    value.numer().bits() <= limit && value.denom().bits() <= limit
}

fn bounded(value: Q) -> Option<Q> {
    fits(&value, INTERMEDIATE_BITS).then_some(value)
}

struct Budget(usize);

impl Budget {
    fn spend(
        &mut self,
        units: usize,
    ) -> Option<()> {
        self.0 = self.0.checked_sub(units)?;
        (!rssn::cancellation::is_cancelled()).then_some(())
    }
}

struct Row {
    normal: Vec<Q>,
    constant: Q,
    relation: Relation,
}

fn linear(atom: &Atom) -> bool {
    atom.1 != Relation::Ne
        && atom.0.len() <= DIM + 1
        && atom
            .0
            .iter()
            .all(|(m, _)| matches!(m.as_slice(), [] | [(_, 1)]))
}

// Keep only the connected affine component of the goal. The variable IDs
// are sparse, so never use their numeric magnitude for allocation.
fn variables(
    goal: &Terms,
    assumptions: &[Atom],
) -> Option<Vec<u32>> {
    let mut ids = BTreeSet::new();
    for (m, c) in goal {
        if !fits(c, INPUT_BITS) || m.len() > DIM {
            return None;
        }
        let mut degree = 0_u32;
        for &(id, p) in m {
            degree = degree.checked_add(p)?;
            if p == 0 || degree > DEGREE {
                return None;
            }
            ids.insert(id);
        }
    }
    if ids.is_empty() || ids.len() > DIM {
        return None;
    }
    loop {
        let before = ids.len();
        for atom in assumptions.iter().filter(|a| linear(a)) {
            let indices = || atom.0.iter().flat_map(|(m, _)| m.iter().map(|&(i, _)| i));
            if indices().any(|i| ids.contains(&i)) {
                ids.extend(indices());
                if ids.len() > DIM {
                    return None;
                }
            }
        }
        if ids.len() == before {
            return Some(ids.into_iter().collect());
        }
    }
}

fn rows(
    ids: &[u32],
    assumptions: &[Atom],
) -> Option<Vec<Row>> {
    let mut rows = Vec::new();
    'atom: for (terms, relation) in assumptions.iter().filter(|a| linear(a)) {
        let mut normal = vec![Q::zero(); ids.len()];
        let mut constant = Q::zero();
        for (m, c) in terms {
            if !fits(c, INPUT_BITS) {
                return None;
            }
            if let Some(&(i, _)) = m.first() {
                let Ok(j) = ids.binary_search(&i) else {
                    continue 'atom;
                };
                normal[j] = bounded(&normal[j] + c)?;
            } else {
                constant = bounded(constant + c)?;
            }
        }
        rows.push(Row {
            normal,
            constant,
            relation: *relation,
        });
    }
    Some(rows)
}

fn unit(
    n: usize,
    i: usize,
) -> Vec<Q> {
    let mut row = vec![Q::zero(); n];
    row[i] = Q::one();
    row
}

fn normalize(
    row: &mut [Q],
    pivot: usize,
) -> Option<()> {
    let scale = row.get(pivot)?.clone();
    if scale.is_zero() {
        return None;
    }
    for value in row {
        *value = bounded(&*value / &scale)?;
    }
    Some(())
}

fn eliminate(
    row: &mut [Q],
    pivot: usize,
    reference: &[Q],
    budget: &mut Budget,
) -> Option<()> {
    let factor = row.get(pivot)?.clone();
    if !factor.is_zero() {
        budget.spend(row.len())?;
        for (v, c) in row.iter_mut().zip(reference) {
            *v = bounded(&*v - &factor * c)?;
        }
    }
    Some(())
}

#[derive(Default)]
struct Direction {
    equality: bool,
    lower: bool,
    upper: bool,
}

fn lower(
    rel: Relation,
    coefficient: &Q,
) -> bool {
    matches!(rel, Relation::Gt | Relation::Ge) == coefficient.is_positive()
}

fn basis(
    rows: &[Row],
    n: usize,
    budget: &mut Budget,
) -> Option<Matrix> {
    let mut candidates = BTreeMap::<Vec<Q>, Direction>::new();
    for row in rows {
        let Some(pivot) = row.normal.iter().position(|v| !v.is_zero()) else {
            continue;
        };
        let mut normal = row.normal.clone();
        normalize(&mut normal, pivot)?;
        let kinds = candidates.entry(normal).or_default();
        if row.relation == Relation::Eq {
            kinds.equality = true;
        } else if lower(row.relation, &row.normal[pivot]) {
            kinds.lower = true;
        } else {
            kinds.upper = true;
        }
    }
    let mut directions: Vec<_> = candidates.into_iter().collect();
    directions.sort_by_key(|(normal, kinds)| {
        let coupled = normal.iter().filter(|v| !v.is_zero()).count() > 1;
        (!kinds.equality, !coupled, !(kinds.lower && kinds.upper))
    });
    let mut pivots = Vec::<(usize, Vec<Q>)>::new();
    let mut matrix = Vec::new();
    for normal in directions
        .into_iter()
        .map(|(r, _)| r)
        .chain((0..n).map(|i| unit(n, i)))
    {
        let mut reduced = normal.clone();
        for (i, pivot) in &pivots {
            eliminate(&mut reduced, *i, pivot, budget)?;
        }
        if let Some(col) = reduced.iter().position(|v| !v.is_zero()) {
            normalize(&mut reduced, col)?;
            pivots.push((col, reduced));
            matrix.push(normal);
            if matrix.len() == n {
                return Some(matrix);
            }
        }
    }
    None
}

fn transform(
    normal: &[Q],
    matrix: &Matrix,
    budget: &mut Budget,
) -> Option<Vec<Q>> {
    let n = normal.len();
    if matrix.len() != n || matrix.iter().any(|r| r.len() != n) {
        return None;
    }
    budget.spend(n.checked_mul(n)?)?;
    let mut out = vec![Q::zero(); n];
    for (scale, row) in normal.iter().zip(matrix) {
        for (v, c) in out.iter_mut().zip(row) {
            *v = bounded(&*v + scale * c)?;
        }
    }
    Some(out)
}

fn verified(
    matrix: &Matrix,
    inverse: &Matrix,
    budget: &mut Budget,
) -> Option<()> {
    if matrix.is_empty() || matrix.len() != inverse.len() || matrix.len() > DIM {
        return None;
    }
    for (a, b) in [(matrix, inverse), (inverse, matrix)] {
        for (i, row) in a.iter().enumerate() {
            if transform(row, b, budget)? != unit(a.len(), i) {
                return None;
            }
        }
    }
    Some(())
}

fn invert(
    matrix: &Matrix,
    budget: &mut Budget,
) -> Option<Matrix> {
    let n = matrix.len();
    if n == 0 || n > DIM || matrix.iter().any(|r| r.len() != n) {
        return None;
    }
    let mut aug = matrix.clone();
    for (i, row) in aug.iter_mut().enumerate() {
        row.extend(unit(n, i));
    }
    for col in 0..n {
        let i = (col..n).find(|&j| !aug[j][col].is_zero())?;
        aug.swap(i, col);
        normalize(&mut aug[col], col)?;
        let reference = aug[col].clone();
        for (j, row) in aug.iter_mut().enumerate() {
            if j != col {
                eliminate(row, col, &reference, budget)?;
            }
        }
    }
    let inverse = aug
        .into_iter()
        .map(|mut row| row.split_off(n))
        .collect::<Matrix>();
    verified(matrix, &inverse, budget)?;
    Some(inverse)
}

#[derive(Default)]
struct Interval {
    // The boolean is true exactly when the endpoint belongs to the domain.
    low: Option<(Q, bool)>,
    high: Option<(Q, bool)>,
}

impl Interval {
    fn tighten(
        &mut self,
        point: Q,
        is_lower: bool,
        closed: bool,
    ) {
        let endpoint = if is_lower {
            &mut self.low
        } else {
            &mut self.high
        };
        if endpoint.as_ref().is_none_or(|(v, included)| {
            if v == &point {
                *included && !closed
            } else {
                (&point > v) == is_lower
            }
        }) {
            *endpoint = Some((point, closed));
        }
    }

    fn freeze(
        &self,
        fixed: &mut Option<Q>,
    ) -> Option<bool> {
        if let (Some((a, lc)), Some((b, rc))) = (&self.low, &self.high) {
            if a > b || (a == b && !(*lc && *rc)) {
                return None;
            }
            if a == b && fixed.is_none() {
                *fixed = Some(a.clone());
                return Some(true);
            }
        }
        Some(false)
    }
}

fn holds(
    value: &Q,
    relation: Relation,
) -> bool {
    match relation {
        | Relation::Ge => !value.is_negative(),
        | Relation::Gt => value.is_positive(),
        | Relation::Le => !value.is_positive(),
        | Relation::Lt => value.is_negative(),
        | Relation::Eq => value.is_zero(),
        | Relation::Ne => !value.is_zero(),
    }
}

fn project(
    rows: &[Row],
    n: usize,
    budget: &mut Budget,
) -> Option<(Vec<Option<Q>>, Vec<Atom>)> {
    let mut bounds: Vec<_> = (0..n).map(|_| Interval::default()).collect();
    let mut fixed = vec![None::<Q>; n];
    // Each nonterminal round fixes at least one previously free axis.
    loop {
        budget.spend(n.checked_mul(rows.len())?)?;
        'row: for row in rows {
            let mut constant = row.constant.clone();
            let mut free = None;
            for (j, c) in row.normal.iter().enumerate() {
                if c.is_zero() {
                    continue;
                }
                if let Some(value) = &fixed[j] {
                    constant = bounded(constant + c * value)?;
                } else if free.is_some() {
                    continue 'row;
                } else {
                    free = Some((j, c));
                }
            }
            let Some((j, c)) = free else {
                if !holds(&constant, row.relation) {
                    return None;
                }
                continue;
            };
            let point = bounded(-constant / c)?;
            if row.relation == Relation::Eq {
                bounds[j].tighten(point.clone(), true, true);
                bounds[j].tighten(point, false, true);
            } else {
                let closed = matches!(row.relation, Relation::Le | Relation::Ge);
                bounds[j].tighten(point, lower(row.relation, c), closed);
            }
        }
        let mut changed = false;
        for (interval, value) in bounds.iter().zip(&mut fixed) {
            changed |= interval.freeze(value)?;
        }
        if !changed {
            break;
        }
    }
    let mut atoms = Vec::new();
    for (j, interval) in bounds.into_iter().enumerate() {
        if fixed[j].is_some() {
            continue;
        }
        for (low, endpoint) in [(true, interval.low), (false, interval.high)] {
            if let Some((point, closed)) = endpoint {
                let rel = match (low, closed) {
                    | (true, true) => Relation::Ge,
                    | (true, false) => Relation::Gt,
                    | (false, true) => Relation::Le,
                    | (false, false) => Relation::Lt,
                };
                atoms.push((
                    vec![
                        (vec![(u32::try_from(j).ok()?, 1)], Q::one()),
                        (vec![], -point),
                    ],
                    rel,
                ));
            }
        }
    }
    Some((fixed, atoms))
}

fn acceptable(poly: &SparsePoly) -> bool {
    poly.0.len() <= TERMS && poly.0.values().all(|q| fits(q, INTERMEDIATE_BITS))
}

fn substitute(
    goal: &Terms,
    ids: &[u32],
    inverse: &Matrix,
    fixed: &[Option<Q>],
    budget: &mut Budget,
) -> Option<Terms> {
    let mut linear = Vec::new();
    for row in inverse {
        let mut polynomial = SparsePoly::default();
        for (j, c) in row.iter().enumerate() {
            if c.is_zero() {
                continue;
            }
            let term = if let Some(value) = &fixed[j] {
                SparsePoly::constant(bounded(c * value)?)
            } else {
                let mut p = SparsePoly::default();
                p.0.insert(vec![(u32::try_from(j).ok()?, 1)], c.clone());
                p
            };
            polynomial = polynomial.add(&term);
            if !acceptable(&polynomial) {
                return None;
            }
        }
        linear.push(polynomial);
    }
    let mut output = SparsePoly::default();
    for (mono, c) in goal {
        let mut term = SparsePoly::constant(c.clone());
        for &(id, power) in mono {
            let factor = linear.get(ids.binary_search(&id).ok()?)?;
            for _ in 0..power {
                budget.spend(term.0.len().checked_mul(factor.0.len())?)?;
                term = term.mul(factor)?;
                if !acceptable(&term) {
                    return None;
                }
            }
        }
        budget.spend(output.0.len().checked_add(term.0.len())?)?;
        output = output.add(&term);
        if !acceptable(&output) {
            return None;
        }
    }
    Some(output.into_terms())
}

pub(super) fn prove(
    goal: &Terms,
    assumptions: &[Atom],
    relation: Relation,
) -> Option<usize> {
    if goal.len() > TERMS
        || assumptions.len() > ROWS
        || matches!(relation, Relation::Eq | Relation::Ne)
    {
        return None;
    }
    let mut budget = Budget(WORK);
    let ids = variables(goal, assumptions)?;
    let mut rows = rows(&ids, assumptions)?;
    let matrix = basis(&rows, ids.len(), &mut budget)?;
    let inverse = invert(&matrix, &mut budget)?;
    for row in &mut rows {
        row.normal = transform(&row.normal, &inverse, &mut budget)?;
    }
    let (fixed, atoms) = project(&rows, ids.len(), &mut budget)?;
    if fixed.iter().all(Option::is_none)
        && matrix
            .iter()
            .all(|row| row.iter().filter(|v| !v.is_zero()).count() == 1)
    {
        // With only a permutation of unfixed axes, the coordinate-box
        // tactic has already tried exactly this domain.
        return None;
    }
    let polynomial = substitute(goal, &ids, &inverse, &fixed, &mut budget)?;
    if polynomial.iter().all(|(m, _)| m.is_empty()) {
        let value = polynomial.first().map_or_else(Q::zero, |(_, c)| c.clone());
        return holds(&value, relation).then_some(1);
    }
    bernstein::prove(&polynomial, &atoms, relation)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(i: i64) -> Q {
        Q::from_integer(i.into())
    }

    fn row(
        a: i64,
        b: i64,
        c: i64,
        relation: Relation,
    ) -> Atom {
        let terms = [(vec![(0, 1)], q(a)), (vec![(1, 1)], q(b)), (vec![], q(c))]
            .into_iter()
            .filter(|(_, v)| !v.is_zero())
            .collect();
        (terms, relation)
    }

    #[test]
    fn correlated_rays_preserve_the_missing_corner() {
        // (x+y)^2 (x-y)^2 - 4.
        let goal = vec![
            (vec![(0, 4)], q(1)),
            (vec![(0, 2), (1, 2)], q(-2)),
            (vec![(1, 4)], q(1)),
            (vec![], q(-4)),
        ];
        let mut premises = [row(1, 1, -2, Relation::Gt), row(1, -1, -1, Relation::Gt)];
        assert_eq!(prove(&goal, &premises, Relation::Gt), Some(1));
        premises[0].1 = Relation::Ge;
        assert_eq!(prove(&goal, &premises, Relation::Gt), Some(1));
        premises[1].1 = Relation::Ge;
        assert_eq!(prove(&goal, &premises, Relation::Gt), None);
        assert_eq!(prove(&goal, &premises, Relation::Ge), Some(1));
    }

    #[test]
    fn dependent_rows_bound_a_strip_without_constraining_its_kernel() {
        // u(3-u) with u=x+y and 0<u<3. The second row reverses orientation.
        let goal = vec![
            (vec![(0, 1)], q(3)),
            (vec![(1, 1)], q(3)),
            (vec![(0, 2)], q(-1)),
            (vec![(0, 1), (1, 1)], q(-2)),
            (vec![(1, 2)], q(-1)),
        ];
        let conditions = [row(1, 1, 0, Relation::Gt), row(-2, -2, 6, Relation::Gt)];
        assert_eq!(prove(&goal, &conditions, Relation::Gt), Some(1));
        assert_eq!(
            prove(&vec![(vec![(0, 1)], q(1))], &conditions, Relation::Gt),
            None
        );
    }

    #[test]
    fn fixing_an_equality_exposes_new_bounds_and_constant_goals() {
        let goal = vec![(vec![(0, 1), (1, 1)], q(1))];
        let equation = row(1, 1, -3, Relation::Eq);
        let premises = [
            equation.clone(),
            row(1, 0, 0, Relation::Gt),
            row(0, 1, 0, Relation::Gt),
        ];
        assert_eq!(prove(&goal, &premises, Relation::Gt), Some(1));
        assert_eq!(prove(&equation.0, &premises, Relation::Ge), Some(1));
        assert_eq!(prove(&equation.0, &premises, Relation::Gt), None);
        let contradiction = [equation, row(1, 1, -3, Relation::Gt)];
        assert_eq!(prove(&goal, &contradiction, Relation::Ge), None);
    }

    #[test]
    fn singular_forged_and_oversized_inputs_decline() {
        let singular = vec![vec![q(1), q(2)], vec![q(2), q(4)]];
        assert!(invert(&singular, &mut Budget(WORK)).is_none());
        let matrix = vec![vec![q(0), q(2)], vec![q(3), q(1)]];
        let Some(mut inverse) = invert(&matrix, &mut Budget(WORK)) else {
            panic!("a row swap should recover the pivot");
        };
        inverse[0][0] = q(0);
        assert!(verified(&matrix, &inverse, &mut Budget(WORK)).is_none());
        assert!(invert(&matrix, &mut Budget(0)).is_none());
        let excessive = vec![(vec![(0, 13)], q(1))];
        assert_eq!(
            prove(&excessive, &[row(1, 1, -3, Relation::Eq)], Relation::Gt),
            None
        );
    }
}
