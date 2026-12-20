//! Sign transfer through a polynomial quotient with real slack variables.
//!
//! Lift each g ≥ 0 (respectively g > 0) to g = s² with fresh s (s ≠ 0).
//! Every point of the original case extends to such a point. Negative
//! inequalities reverse g. A disequality can simply be omitted.
//!
//! Sparse elimination proposes p - r = Σ qᵢ fᵢ where fᵢ are the lifted
//! equations. Replay that identity in RSSN's typed kernel against the
//! original generators. Independently certify the sign of r over *all*
//! parameters, except that an even monomial in strict slacks is positive.
//! No completeness or confluence assumption on the divisors is needed.

#![allow(
    clippy::arithmetic_side_effects,
    reason = "exact rational field operations with nonzero leading coefficients and bounded monomials"
)]

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;

use aevia_rssn::deduction::higher_order::Certificate;
use aevia_rssn::deduction::higher_order::Goal;
use aevia_rssn::deduction::higher_order::Limits;
use aevia_rssn::deduction::higher_order::PolynomialIdentity;
use aevia_rssn::deduction::higher_order::Sort;
use aevia_rssn::deduction::higher_order::Term;
use aevia_rssn::deduction::higher_order::Theory;
use aevia_rssn::deduction::higher_order::check;
use num_traits::One;
use num_traits::Signed;
use num_traits::Zero;

use super::Atom;
use super::PolySignChecker;
use super::Rational as Q;
use super::Relation;
use super::Terms;

// Limits on this search only. Reaching one resumes the other case solvers.
const MAX_DEGREE: usize = 32;
const MAX_TERMS: usize = 256;
const MAX_BITS: u64 = 2048;

// Mixed terms can turn a sparse Gram matrix into a dense one during
// exact elimination. Bound its input separately from the diagonal path.
const MAX_GRAM_TERMS: usize = 32;
const MAX_GRAM_BITS: u64 = 4096;

fn checked_sos(
    terms: &Terms,
    vars: usize,
    relation: Relation,
) -> Option<()> {
    if rssn::cancellation::is_cancelled() {
        return None;
    }
    let diagonal = terms.iter().all(|(powers, q)| {
        powers.is_empty() || (q.is_positive() && powers.iter().all(|(_, e)| e.is_multiple_of(2)))
    });
    if !diagonal {
        if terms.len() > MAX_GRAM_TERMS {
            return None;
        }
        terms.iter().try_fold(MAX_GRAM_BITS, |bits, (_, q)| {
            bits.checked_sub(q.numer().bits())?
                .checked_sub(q.denom().bits())
        })?;
    }
    PolySignChecker::prove_sparse_sos(terms, vars, relation).map(|_| ())
}

// Block degree first, then total degree and the sorted multiset of
// parameter IDs. This is a multiplicative order, and any term containing
// an original variable outranks any product of slack variables.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Mono(usize, usize, Vec<u32>);

impl Mono {
    fn new(
        powers: &[(u32, u32)],
        original: u32,
    ) -> Option<Self> {
        let mut factors = Vec::new();
        for &(id, exponent) in powers {
            let count = usize::try_from(exponent).ok()?;
            if count == 0 || factors.len().checked_add(count)? > MAX_DEGREE {
                return None;
            }
            factors.extend(std::iter::repeat_n(id, count));
        }
        if !factors.is_sorted() {
            return None;
        }
        Some(Self(
            factors.partition_point(|&i| i < original),
            factors.len(),
            factors,
        ))
    }

    fn quotient(
        &self,
        divisor: &Self,
    ) -> Option<Self> {
        let degree = self.1.checked_sub(divisor.1)?;
        let mut rest = Vec::with_capacity(degree);
        let mut needed = divisor.2.iter().peekable();
        for id in &self.2 {
            if needed.peek().copied() == Some(id) {
                needed.next();
            } else if rest.len() == degree {
                return None;
            } else {
                rest.push(*id);
            }
        }
        needed
            .next()
            .is_none()
            .then_some(Self(self.0.checked_sub(divisor.0)?, degree, rest))
    }

    fn product(
        &self,
        other: &Self,
    ) -> Option<Self> {
        let degree = self.1.checked_add(other.1)?;
        if degree > MAX_DEGREE {
            return None;
        }
        let mut factors = self.2.clone();
        factors.extend(&other.2);
        factors.sort_unstable();
        Some(Self(self.0 + other.0, degree, factors))
    }

    fn powers(&self) -> Option<Vec<(u32, u32)>> {
        self.2
            .chunk_by(|x, y| x == y)
            .map(|ids| Some((*ids.first()?, u32::try_from(ids.len()).ok()?)))
            .collect()
    }
}

type Poly = BTreeMap<Mono, Q>;

fn accumulate(
    poly: &mut Poly,
    mono: Mono,
    value: Q,
) -> Option<()> {
    let value = poly.remove(&mono).unwrap_or_default() + value;
    if value.numer().bits().max(value.denom().bits()) > MAX_BITS {
        return None;
    }
    if !value.is_zero() {
        poly.insert(mono, value);
    }
    (poly.len() <= MAX_TERMS).then_some(())
}

fn read(
    terms: &Terms,
    original: u32,
) -> Option<Poly> {
    let mut poly = Poly::new();
    for (powers, value) in terms {
        let mono = Mono::new(powers, original)?;
        if mono.0 != mono.1 {
            return None;
        }
        accumulate(&mut poly, mono, value.clone())?;
    }
    Some(poly)
}

#[derive(Default)]
struct Row {
    polynomial: Poly,
    // polynomial = seed + Σ coordinates[i] * generators[i].
    // The seed is zero for divisors, p for the final reduction.
    coordinates: BTreeMap<usize, Poly>,
}

fn subtract_multiple(
    dest: &mut Poly,
    source: &Poly,
    shift: &Mono,
    scale: &Q,
    work: &mut usize,
) -> Option<()> {
    for (mono, value) in source {
        *work = work.checked_sub(1)?;
        accumulate(dest, mono.product(shift)?, -(scale * value))?;
    }
    Some(())
}

impl Row {
    fn reduce(
        &mut self,
        basis: &[Self],
        work: &mut usize,
    ) -> Option<()> {
        let mut remainder = Poly::new();
        while let Some((head, scalar)) = self.polynomial.last_key_value() {
            if rssn::cancellation::is_cancelled() {
                return None;
            }
            *work = work.checked_sub(basis.len().saturating_add(1))?;
            let pivot = basis.iter().find_map(|row| {
                let (leading, value) = row.polynomial.last_key_value()?;
                Some((row, head.quotient(leading)?, scalar / value))
            });
            let Some((row, shift, scale)) = pivot else {
                let (mono, coeff) = self.polynomial.pop_last()?;
                remainder.insert(mono, coeff);
                if remainder.len() > MAX_TERMS {
                    return None;
                }
                continue;
            };
            subtract_multiple(&mut self.polynomial, &row.polynomial, &shift, &scale, work)?;
            for (&index, source) in &row.coordinates {
                let dest = self.coordinates.entry(index).or_default();
                subtract_multiple(dest, source, &shift, &scale, work)?;
                if dest.is_empty() {
                    self.coordinates.remove(&index);
                }
            }
        }
        self.polynomial = remainder;
        Some(())
    }
}

fn balanced(
    items: &[Term],
    combine: fn(Term, Term) -> Term,
) -> Term {
    match items {
        | [] => Term::Real(Q::zero()),
        | [only] => only.clone(),
        | _ => {
            let (left, right) = items.split_at(items.len() / 2);
            combine(balanced(left, combine), balanced(right, combine))
        },
    }
}

fn typed(
    poly: &Poly,
    fuel: &mut usize,
) -> Option<Term> {
    // Limit allocations before building the sequent, independently of
    // the kernel's subsequent normalization and replay budget.
    for mono in poly.keys() {
        *fuel = fuel.checked_sub(2 * (mono.1 + 1))?;
    }
    let terms = poly
        .iter()
        .map(|(mono, value)| {
            let factors = std::iter::once(Term::Real(value.clone()))
                .chain(mono.2.iter().copied().map(Term::Parameter))
                .collect::<Vec<_>>();
            balanced(&factors, Term::multiply_real)
        })
        .collect::<Vec<_>>();
    Some(balanced(&terms, Term::add_real))
}

struct Lift {
    original: u32,
    variables: u32,
    generators: Vec<Poly>,
    strict: BTreeSet<u32>,
}

impl Lift {
    fn new(
        vars: usize,
        atoms: &[Atom],
    ) -> Option<Self> {
        if atoms.len() > 32 || vars > MAX_TERMS {
            return None;
        }
        let original = u32::try_from(vars).ok()?;
        let mut lift = Self {
            original,
            variables: original,
            generators: Vec::new(),
            strict: BTreeSet::new(),
        };
        for (terms, rel) in atoms {
            if *rel == Relation::Ne {
                continue;
            }
            let mut poly = read(terms, original)?;
            if !poly.keys().any(|m| m.0 > 0) {
                continue;
            }
            if *rel != Relation::Eq {
                let id = lift.variables;
                lift.variables = id.checked_add(1)?;
                if matches!(rel, Relation::Gt | Relation::Lt) {
                    lift.strict.insert(id);
                }
                // g ≤ 0 gives g + s² = 0, g ≥ 0 gives g - s² = 0.
                let sign = if matches!(rel, Relation::Lt | Relation::Le) {
                    Q::one()
                } else {
                    -Q::one()
                };
                accumulate(&mut poly, Mono::new(&[(id, 2)], original)?, sign)?;
            }
            lift.generators.push(poly);
        }
        (!lift.generators.is_empty()).then_some(lift)
    }

    fn eliminate(
        &self,
        goal: &Poly,
    ) -> Option<Row> {
        let mut work = Limits::default().steps;
        let mut basis = Vec::new();
        // Echelonize the generators as well. Two guards with the same
        // leading monomial can expose a new independent constraint.
        for (index, poly) in self.generators.iter().enumerate() {
            let unit = Poly::from([(Mono::default(), Q::one())]);
            let mut row = Row {
                polynomial: poly.clone(),
                coordinates: BTreeMap::from([(index, unit)]),
            };
            row.reduce(&basis, &mut work)?;
            if row
                .polynomial
                .last_key_value()
                .is_some_and(|(m, _)| m.0 > 0)
            {
                basis.push(row);
            }
        }
        let mut row = Row {
            polynomial: goal.clone(),
            ..Row::default()
        };
        row.reduce(&basis, &mut work)?;
        (!row.coordinates.is_empty()).then_some(row)
    }

    fn replay(
        &self,
        goal: &Poly,
        row: &Row,
    ) -> Option<()> {
        let mut fuel = Limits::default().steps;
        let mut premises = Vec::new();
        let mut cofactors = Vec::new();
        for (&idx, value) in &row.coordinates {
            let hypothesis = Certificate::Hypothesis(u32::try_from(premises.len()).ok()?);
            premises
                .push(typed(self.generators.get(idx)?, &mut fuel)?.equal(Term::Real(Q::zero())));
            cofactors.push((typed(value, &mut fuel)?, Arc::new(hypothesis)));
        }
        // The recorded sign convention is r - p = Σ qᵢ fᵢ.
        let conclusion = typed(&row.polynomial, &mut fuel)?.equal(typed(goal, &mut fuel)?);
        let certificate = Certificate::Polynomial(Arc::new(PolynomialIdentity {
            conclusion: conclusion.clone(),
            power: 1,
            guards: Vec::new(),
            squares: Vec::new(),
            cofactors,
        }));
        let sequent = Goal {
            parameters: vec![Sort::Real; usize::try_from(self.variables).ok()?],
            premises,
            conclusion,
        };
        check(
            &Theory::default(),
            &sequent,
            &certificate,
            Limits::default(),
        )
        .ok()
    }

    // Divide by the largest common even power of each nonzero slack.
    // For example, s²(z² - 2z + 2) is strictly positive when s ≠ 0,
    // although it has no positive lower bound over all real s.
    fn cancel_positive_factors(
        &self,
        terms: &mut Terms,
    ) {
        let Some((first, _)) = terms.first() else {
            return;
        };
        let mut common = first
            .iter()
            .copied()
            .filter(|(id, e)| self.strict.contains(id) && *e >= 2)
            .collect::<BTreeMap<_, _>>();
        for (powers, _) in terms.iter().skip(1) {
            common.retain(|id, minimum| {
                let Some((_, e)) = powers.iter().find(|(var, _)| var == id) else {
                    return false;
                };
                *minimum = (*minimum).min(*e);
                *minimum >= 2
            });
            if common.is_empty() {
                return;
            }
        }
        for (powers, _) in terms {
            powers.retain_mut(|(id, e)| {
                if let Some(minimum) = common.get(id) {
                    *e -= minimum - minimum % 2;
                }
                *e != 0
            });
        }
    }

    fn sign(
        &self,
        remainder: &Poly,
        relation: Relation,
    ) -> Option<()> {
        if relation == Relation::Eq {
            return remainder.is_empty().then_some(());
        }
        let vars = usize::try_from(self.variables).ok()?;
        let mut terms = remainder
            .iter()
            .map(|(mono, value)| Some((mono.powers()?, value.clone())))
            .collect::<Option<Terms>>()?;
        self.cancel_positive_factors(&mut terms);
        let verify = |terms: &Terms| {
            if checked_sos(terms, vars, relation).is_some() {
                return Some(());
            }
            if !matches!(relation, Relation::Gt | Relation::Ne) {
                return None;
            }
            // Remove one strictly positive summand, then demand a checked
            // nonnegative remainder. Weak slacks can vanish at the boundary.
            let index = terms.iter().position(|(powers, q)| {
                q.is_positive()
                    && !powers.is_empty()
                    && powers
                        .iter()
                        .all(|(id, exp)| self.strict.contains(id) && exp.is_multiple_of(2))
            })?;
            let mut rest = terms.clone();
            rest.remove(index);
            checked_sos(&rest, vars, Relation::Ge)
        };
        verify(&terms).or_else(|| {
            if relation != Relation::Ne {
                return None;
            }
            for (_, value) in &mut terms {
                *value = -value.clone();
            }
            verify(&terms)
        })
    }
}

pub(super) fn prove(
    goal: &Terms,
    vars: usize,
    atoms: &[Atom],
    relation: Relation,
) -> Option<()> {
    let lift = Lift::new(vars, atoms)?;
    let goal = read(goal, lift.original)?;
    let row = lift.eliminate(&goal)?;
    lift.sign(&row.polynomial, relation)?;
    lift.replay(&goal, &row)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(n: i32) -> Q {
        Q::from_integer(n.into())
    }

    #[test]
    fn nonlinear_equalities_transfer_a_square_and_reject_a_forgery() {
        // xy = z, p = x²y² - 2z + 2, r = (z - 1)² + 1.
        let equation = vec![(vec![(0, 1), (1, 1)], q(1)), (vec![(2, 1)], q(-1))];
        let goal = vec![
            (vec![(0, 2), (1, 2)], q(1)),
            (vec![(2, 1)], q(-2)),
            (vec![], q(2)),
        ];
        let lift = Lift::new(3, &[(equation, Relation::Eq)]).unwrap();
        let p = read(&goal, 3).unwrap();
        let mut row = lift.eliminate(&p).unwrap();
        assert!(lift.sign(&row.polynomial, Relation::Gt).is_some());
        assert!(lift.replay(&p, &row).is_some());
        row.coordinates.clear();
        assert!(lift.replay(&p, &row).is_none());
    }

    #[test]
    fn products_of_slacks_preserve_strictness_only_off_the_boundary() {
        // xy > 1, z < 0 entail (1 - xy)z > 0.
        let xy = vec![(vec![(0, 1), (1, 1)], q(1)), (vec![], q(-1))];
        let z = vec![(vec![(2, 1)], q(1))];
        let p = vec![(vec![(2, 1)], q(1)), (vec![(0, 1), (1, 1), (2, 1)], q(-1))];
        let mut atoms = [(xy, Relation::Gt), (z, Relation::Lt)];
        assert!(prove(&p, 3, &atoms, Relation::Gt).is_some());
        assert!(prove(&p, 3, &atoms, Relation::Ne).is_some());
        atoms[1].1 = Relation::Le;
        assert!(prove(&p, 3, &atoms, Relation::Gt).is_none());
        assert!(prove(&p, 3, &atoms, Relation::Ne).is_none());
        assert!(prove(&p, 3, &atoms, Relation::Ge).is_some());
    }

    #[test]
    fn cancellation_keeps_weak_factors_and_requires_a_common_factor() {
        let a = vec![(vec![(0, 1)], q(1))];
        let b = vec![(vec![(1, 1)], q(1))];
        let lift = Lift::new(2, &[(a, Relation::Gt), (b, Relation::Ge)]).unwrap();
        let mut terms = vec![(vec![(2, 4), (3, 2)], q(1)), (vec![(2, 2), (3, 2)], q(-1))];
        lift.cancel_positive_factors(&mut terms);
        assert_eq!(
            terms,
            vec![(vec![(2, 2), (3, 2)], q(1)), (vec![(3, 2)], q(-1)),]
        );
        let original = terms.clone();
        lift.cancel_positive_factors(&mut terms);
        assert_eq!(terms, original);
    }

    #[test]
    fn dense_search_limits_do_not_disable_diagonal_squares() {
        let mut terms = (0..=u32::try_from(MAX_GRAM_TERMS).unwrap())
            .map(|id| (vec![(id, 2)], q(1)))
            .collect::<Terms>();
        let vars = terms.len();
        assert!(checked_sos(&terms, vars, Relation::Ge).is_some());
        // This is still SOS, but now requires a mixed Gram lift.
        terms.push((vec![(0, 1), (1, 1)], q(-2)));
        assert!(checked_sos(&terms, vars, Relation::Ge).is_none());
    }

    #[test]
    fn coincident_pivots_expose_an_independent_equation() {
        let a = vec![(vec![(0, 2)], q(1)), (vec![(1, 1)], q(-1))];
        let b = vec![(vec![(0, 2)], q(1)), (vec![(2, 1)], q(-1))];
        let p = vec![(vec![(1, 1)], q(1)), (vec![(2, 1)], q(-1))];
        let atoms = [(a, Relation::Eq), (b, Relation::Eq)];
        assert!(prove(&p, 3, &atoms, Relation::Eq).is_some());
        assert!(prove(&p, 3, &atoms[..1], Relation::Eq).is_none());
        assert!(read(&vec![(vec![(0, u32::MAX)], q(1))], 1).is_none());
    }
}
