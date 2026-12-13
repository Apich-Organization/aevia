//! Exact projective Bernstein certificates on boxes and products of rays.
//!
//! An axis is the image of t ∈ [0,1] under N(t)/D(t). The numerator
//! and denominator are affine on rays and finite intervals. For a free
//! coordinate use (2t-1)/(t(1-t)), a bijection from (0,1) to R.
//! D is positive except at excluded infinite endpoints. After clearing
//! `∏ D_i^degree_i`, the Bernstein basis is nonnegative. Subdivision search
//! emits only a breadth-first stream of split axes. Replay reconstructs the
//! original rational polynomial on every leaf from its restricted charts.
//! Neither rounded evaluations nor proposed coefficients enter the checker.

#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "exact rational operations and mixed-radix indices bounded by the checked tensor volume and work budget"
)]

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use num_traits::One;
use num_traits::Signed;
use num_traits::Zero;
use rssn::kernels::par;

use super::Atom;
use super::Rational as Q;
use super::Relation;
use super::Terms;

// Coefficient work across the whole cover, shared by every wave. Exhaustion
// declines this tactic and lets the ordinary SOS/CAD engine decide.
const WORK: usize = 2_000_000;

#[derive(Clone, Debug)]
struct End {
    n: Q,
    d: Q,
    closed: bool,
}

impl End {
    fn finite(
        n: Q,
        closed: bool,
    ) -> Self {
        Self {
            n,
            d: Q::one(),
            closed,
        }
    }

    fn infinity(positive: bool) -> Self {
        Self {
            n: if positive {
                Q::one()
            } else {
                -Q::one()
            },
            d: Q::zero(),
            closed: false,
        }
    }
}

#[derive(Clone, Debug)]
struct Axis {
    id: u32,
    degree: usize,
    stride: usize,
    left: End,
    right: End,
    // Optional second affine denominator factor. Its numerator is 1.
    second: Option<(Q, Q)>,
}

#[derive(Default)]
struct Bounds {
    lower: Option<End>,
    upper: Option<End>,
}

fn tighten(
    bound: &mut Option<End>,
    value: &Q,
    lower: bool,
    closed: bool,
) {
    if bound.as_ref().is_none_or(|old| {
        if old.n == *value {
            old.closed && !closed
        } else {
            (value > &old.n) == lower
        }
    }) {
        *bound = Some(End::finite(value.clone(), closed));
    }
}

// Ignoring constraints enlarges the box. Only success is conclusive here.
fn restrict(
    atom: &Atom,
    bounds: &mut BTreeMap<u32, Bounds>,
) -> Option<()> {
    let (terms, rel) = atom;
    let mut constant = Q::zero();
    let mut linear = None;
    for (m, c) in terms {
        match m.as_slice() {
            | [] => constant = c.clone(),
            | &[(i, 1)] if linear.is_none() => linear = Some((i, c)),
            | _ => return None,
        }
    }
    let (index, coefficient) = linear?;
    if coefficient.is_zero() || *rel == Relation::Ne {
        return None;
    }
    let point = -constant / coefficient;
    let interval = bounds.entry(index).or_default();
    let closed = matches!(rel, Relation::Le | Relation::Ge | Relation::Eq);
    let lower = matches!(rel, Relation::Gt | Relation::Ge) == coefficient.is_positive();
    if lower || *rel == Relation::Eq {
        tighten(&mut interval.lower, &point, true, closed);
    }
    if !lower || *rel == Relation::Eq {
        tighten(&mut interval.upper, &point, false, closed);
    }
    Some(())
}

fn domain(
    goal: &Terms,
    assumptions: &[Atom],
) -> Option<Vec<Axis>> {
    let mut bounds = BTreeMap::new();
    for atom in assumptions {
        let _ = restrict(atom, &mut bounds);
    }
    let mut degrees = BTreeMap::<u32, usize>::new();
    for (mono, _) in goal {
        for &(i, e) in mono {
            let degree = degrees.entry(i).or_default();
            *degree = (*degree).max(e as usize);
        }
    }
    // Reserve all-free problems for global SOS/CAD. A single bound can
    // still support a proof involving arbitrarily signed free coordinates.
    if !degrees.keys().any(|id| bounds.contains_key(id)) {
        return None;
    }
    let mut stride = 1_usize;
    let mut axes = Vec::new();
    for (id, degree) in degrees {
        let interval = bounds.remove(&id).unwrap_or_default();
        let left = interval.lower.unwrap_or_else(|| End::infinity(false));
        let mut right = interval.upper.unwrap_or_else(|| End::infinity(true));
        let (degree, second) = if left.d.is_zero() && right.d.is_zero() {
            right.d = Q::one();
            (degree.checked_mul(2)?, Some((Q::one(), Q::zero())))
        } else {
            (degree, None)
        };
        if !left.d.is_zero() && !right.d.is_zero() && left.n >= right.n {
            return None;
        }
        axes.push(Axis {
            id,
            degree,
            stride,
            left,
            right,
            second,
        });
        stride = stride.checked_mul(degree.checked_add(1)?)?;
    }
    (!axes.is_empty()).then_some(axes)
}

impl Axis {
    const fn index(
        &self,
        flat: usize,
    ) -> usize {
        (flat / self.stride) % (self.degree + 1)
    }

    // Homogeneous coefficients of N^p D^(degree-p) in (1-t,t).
    fn weights(
        &self,
        p: usize,
    ) -> Vec<Q> {
        let one = Q::one();
        let mut row = vec![one.clone()];
        let order = if self.second.is_some() {
            self.degree / 2
        } else {
            self.degree
        };
        for i in 0..self.degree {
            let (l, r) = match &self.second {
                | Some(_) if i >= order && i - order < p => (&one, &one),
                | Some((l, r)) if i >= order => (l, r),
                | _ if i < p => (&self.left.n, &self.right.n),
                | _ => (&self.left.d, &self.right.d),
            };
            let mut next = vec![Q::zero(); row.len() + 1];
            for (j, c) in row.into_iter().enumerate() {
                next[j] += &c * l;
                next[j + 1] += c * r;
            }
            row = next;
        }
        row
    }

    fn bisect(&self) -> End {
        // Common positive scaling of both coordinates is immaterial.
        // Using their actual midpoint preserves the parameterisation
        // needed to agree with de Casteljau subdivision in the search.
        let two = Q::from_integer(2.into());
        End {
            n: (&self.left.n + &self.right.n) / &two,
            d: (&self.left.d + &self.right.d) / two,
            closed: true,
        }
    }
}

fn children(
    axes: &[Axis],
    index: usize,
) -> Option<[Vec<Axis>; 2]> {
    let mid = axes.get(index)?.bisect();
    let mut left = axes.to_vec();
    let mut right = axes.to_vec();
    left.get_mut(index)?.right = mid.clone();
    right.get_mut(index)?.left = mid;
    if let Some((l, r)) = &axes.get(index)?.second {
        let middle = (l + r) / Q::from_integer(2.into());
        left.get_mut(index)?.second = Some((l.clone(), middle.clone()));
        right.get_mut(index)?.second = Some((middle, r.clone()));
    }
    Some([left, right])
}

fn volume(axes: &[Axis]) -> usize {
    axes.last().map_or(1, |a| a.stride * (a.degree + 1))
}

fn charge(
    axes: &[Axis],
    terms: usize,
) -> Option<usize> {
    let degrees = axes.iter().try_fold(0_usize, |sum, a| {
        sum.checked_add(a.degree.checked_mul(a.degree)?)
    })?;
    let longest = axes.iter().map(|a| a.degree).max()?;
    volume(axes)
        .checked_mul(axes.len().checked_add(longest)?)?
        .checked_add(degrees)?
        .checked_mul(terms.checked_add(1)?)
}

fn coefficients(
    goal: &Terms,
    axes: &[Axis],
) -> Vec<Q> {
    let mut result = vec![Q::zero(); volume(axes)];
    for (mono, coeff) in goal {
        let weights = axes
            .iter()
            .map(|a| {
                let power = mono
                    .iter()
                    .find(|&&(id, _)| id == a.id)
                    .map_or(0, |&(_, p)| p as usize);
                a.weights(power)
            })
            .collect::<Vec<_>>();
        for (flat, slot) in result.iter_mut().enumerate() {
            let mut term = coeff.clone();
            for (a, row) in axes.iter().zip(&weights) {
                term *= &row[a.index(flat)];
                if term.is_zero() {
                    break;
                }
            }
            *slot += term;
        }
    }
    // Normalise to the partition-of-unity Bernstein basis.
    for a in axes {
        let mut choose = vec![Q::one()];
        for k in 1..=a.degree {
            choose.push(&choose[k - 1] * Q::new((a.degree + 1 - k).into(), k.into()));
        }
        for (flat, c) in result.iter_mut().enumerate() {
            *c /= &choose[a.index(flat)];
        }
    }
    result
}

// For strict positivity it suffices to cover all minimal *included*
// faces. An axis with two closed endpoints needs both choices, one with
// a single closed end needs just that face, an open axis needs any index.
fn accepts(
    axes: &[Axis],
    net: &[Q],
    strict: bool,
) -> bool {
    if net.iter().any(Signed::is_negative) {
        return false;
    }
    if !strict {
        return true;
    }
    let both = axes
        .iter()
        .filter(|a| a.left.closed && a.right.closed)
        .count();
    let mut faces = BTreeSet::new();
    'point: for (flat, value) in net.iter().enumerate() {
        if value.is_zero() {
            continue;
        }
        let mut face = 0_usize;
        for a in axes {
            let i = a.index(flat);
            match (a.left.closed, a.right.closed) {
                | (true, true) => {
                    if i != 0 && i != a.degree {
                        continue 'point;
                    }
                    face = 2 * face + usize::from(i != 0);
                },
                | (true, false) if i != 0 => continue 'point,
                | (false, true) if i != a.degree => continue 'point,
                | _ => {},
            }
        }
        faces.insert(face);
    }
    faces.len() == (1_usize << both)
}

struct Cell {
    axes: Vec<Axis>,
    net: Vec<Q>,
}

impl Cell {
    fn axis(&self) -> Option<usize> {
        let mut best = Q::zero();
        let mut selected = None;
        for (i, a) in self.axes.iter().enumerate() {
            let mut variation = Q::zero();
            for (flat, c) in self.net.iter().enumerate() {
                if a.index(flat) > 0 {
                    variation = variation.max((c - &self.net[flat - a.stride]).abs());
                }
            }
            if variation > best {
                best = variation;
                selected = Some(i);
            }
        }
        selected
    }

    fn split(
        &self,
        index: usize,
    ) -> Option<[Self; 2]> {
        let [left, right] = children(&self.axes, index)?;
        let a = self.axes.get(index)?;
        let mut lo = self.net.clone();
        let mut hi = self.net.clone();
        let two = Q::from_integer(2.into());
        for start in 0..self.net.len() {
            if a.index(start) != 0 {
                continue;
            }
            let mut row = (0..=a.degree)
                .map(|k| self.net[start + k * a.stride].clone())
                .collect::<Vec<_>>();
            for j in 1..=a.degree {
                for k in 0..=a.degree - j {
                    row[k] = (&row[k] + &row[k + 1]) / &two;
                }
                lo[start + j * a.stride] = row[0].clone();
                hi[start + (a.degree - j) * a.stride] = row[a.degree - j].clone();
            }
        }
        Some([Self { axes: left, net: lo }, Self { axes: right, net: hi }])
    }

    fn refine(
        &self,
        strict: bool,
    ) -> Option<(Option<usize>, Vec<Self>)> {
        if accepts(&self.axes, &self.net, strict) {
            return Some((None, Vec::new()));
        }
        // A nonpositive net cannot certify a positive interior. An
        // included corner with a bad value survives every subdivision.
        if self.net.iter().all(|v| !v.is_negative())
            || self.net.iter().all(|v| !v.is_positive())
            || self.net.iter().enumerate().any(|(i, v)| {
                (v.is_negative() || (strict && v.is_zero()))
                    && self.axes.iter().all(|a| {
                        let j = a.index(i);
                        (j == 0 && a.left.closed) || (j == a.degree && a.right.closed)
                    })
            })
        {
            return None;
        }
        let index = self.axis()?;
        Some((Some(index), Vec::from(self.split(index)?)))
    }
}

fn search(
    goal: &Terms,
    axes: &[Axis],
    strict: bool,
) -> Option<Vec<Option<usize>>> {
    let mut remaining = WORK.checked_sub(charge(axes, goal.len())?)?;
    let mut wave = vec![Cell {
        axes: axes.to_vec(),
        net: coefficients(goal, axes),
    }];
    let mut plan = Vec::new();
    let mut depth = 0_usize;
    while !wave.is_empty() {
        depth = depth.checked_add(1)?;
        if rssn::cancellation::is_cancelled() {
            return None;
        }
        remaining = remaining.checked_sub(
            charge(axes, goal.len())?
                .checked_mul(wave.len())?
                .checked_mul(depth)?,
        )?;
        let results = par::map_slice(&wave, 2, |cell| cell.refine(strict));
        wave.clear();
        for result in results {
            let (step, children) = result?;
            plan.push(step);
            wave.extend(children);
        }
    }
    Some(plan)
}

fn replay(
    goal: &Terms,
    axes: Vec<Axis>,
    strict: bool,
    plan: &[Option<usize>],
) -> Option<()> {
    let mut pending = std::collections::VecDeque::from([axes]);
    let mut leaves = Vec::new();
    for step in plan {
        let current = pending.pop_front()?;
        if let Some(i) = step {
            pending.extend(children(&current, *i)?);
        } else {
            leaves.push(current);
        }
    }
    if !pending.is_empty() {
        return None;
    }
    par::map_slice(&leaves, 2, |axes| {
        !rssn::cancellation::is_cancelled() && accepts(axes, &coefficients(goal, axes), strict)
    })
    .into_iter()
    .all(|ok| ok)
    .then_some(())
}

pub(super) fn prove(
    goal: &Terms,
    assumptions: &[Atom],
    relation: Relation,
) -> Option<usize> {
    let strict = match relation {
        | Relation::Le | Relation::Ge => false,
        | Relation::Lt | Relation::Gt => true,
        | Relation::Eq | Relation::Ne => return None,
    };
    let negated: Terms;
    let goal = if matches!(relation, Relation::Le | Relation::Lt) {
        negated = super::negate_terms(goal);
        &negated
    } else {
        goal
    };
    let axes = domain(goal, assumptions)?;
    let plan = search(goal, &axes, strict)?;
    replay(goal, axes, strict, &plan)?;
    Some(plan.iter().filter(|s| s.is_none()).count())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn q(n: i64) -> Q {
        Q::from_integer(n.into())
    }
    fn axis(
        i: u32,
        at: i64,
        rel: Relation,
    ) -> Atom {
        (vec![(vec![(i, 1)], q(1)), (vec![], q(-at))], rel)
    }

    #[test]
    fn subdivision_proves_positive_polynomial_without_admitting_incomplete_covers() {
        let bounds = vec![axis(0, 0, Relation::Ge), axis(0, 1, Relation::Le)];
        let p = vec![(vec![(0, 2)], q(8)), (vec![(0, 1)], q(-8)), (vec![], q(3))];
        let axes = domain(&p, &bounds).unwrap();
        assert_eq!(prove(&p, &bounds, Relation::Gt), Some(2));
        for plan in [
            vec![None],
            vec![Some(0), None],
            vec![Some(1), None, None],
            vec![Some(0), None, None, None],
        ] {
            assert!(replay(&p, axes.clone(), true, &plan).is_none());
        }
    }

    #[test]
    fn free_coordinate_covers_both_infinities_and_the_zero_seam() {
        // x + y² is strictly positive on x > 0, y arbitrary. The
        // y-chart crosses zero at t=1/2, which must remain included.
        let goal = vec![(vec![(0, 1)], q(1)), (vec![(1, 2)], q(1))];
        let open = [axis(0, 0, Relation::Gt)];
        let closed = [axis(0, 0, Relation::Ge)];
        assert!(prove(&goal, &open, Relation::Gt).is_some());
        assert!(prove(&goal, &closed, Relation::Gt).is_none());
        assert!(prove(&goal, &closed, Relation::Ge).is_some());
    }

    #[test]
    fn projective_ray_respects_open_and_closed_faces() {
        let p = vec![(vec![(0, 1), (1, 1)], q(-1))];
        let mut constraints = vec![axis(0, 0, Relation::Gt), axis(1, 0, Relation::Lt)];
        assert_eq!(prove(&p, &constraints, Relation::Gt), Some(1));
        constraints[0].1 = Relation::Ge;
        assert!(prove(&p, &constraints, Relation::Gt).is_none());
        assert_eq!(prove(&p, &constraints, Relation::Ge), Some(1));
        let p = vec![(vec![(0, 1)], q(1)), (vec![(0, 2)], q(-1))];
        let bounds = vec![axis(0, 0, Relation::Gt), axis(0, 1, Relation::Lt)];
        assert_eq!(prove(&p, &bounds, Relation::Gt), Some(1));
    }
}
