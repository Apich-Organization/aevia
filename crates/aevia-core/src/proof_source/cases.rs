//! Translate signed lexical conditions into an antichain of conjunctive
//! polynomial cases. The interpreter and its Rc terms stay on the owner
//! thread. Workers receive only canonical rational polynomials and indices.

mod affine;
mod bernstein;
mod quotient;

use std::collections::BTreeSet;

use super::Outcome;
use super::ProofDiagnostic;
use super::Rational;
use super::Relation;
use super::Term;
use super::lower_term_to_poly;
use crate::sym::Fun;
use aevia_rssn::deduction::PolySignChecker;
use aevia_rssn::deduction::PolySignWitness;
use aevia_rssn::deduction::prove_sparse_poly_sign;
use rssn::kernels::par;

type Terms = Vec<(Vec<(u32, u32)>, Rational)>;
type Atom = (Terms, Relation);
type Case = BTreeSet<usize>;
type Cover = Vec<Case>;

// Same upper bound as the scalar propositional checker. Never certify a
// truncated disjunction. An exhausted expansion retains the global SOS
// route, with no reliance on any local assumption.
const MAX_CASES: usize = 32;

fn insert(
    cover: &mut Cover,
    case: Case,
) -> Option<()> {
    if !cover.iter().any(|old| old.is_subset(&case)) {
        cover.retain(|old| !case.is_subset(old));
        cover.push(case);
    }
    (cover.len() <= MAX_CASES).then_some(())
}

fn combine(
    left: Cover,
    right: Cover,
    conjunction: bool,
) -> Option<Cover> {
    let mut result = Vec::new();
    if conjunction {
        for a in &left {
            for b in &right {
                insert(&mut result, a.union(b).copied().collect())?;
            }
        }
    } else {
        for case in left.into_iter().chain(right) {
            insert(&mut result, case)?;
        }
    }
    Some(result)
}

const fn complement(rel: Relation) -> Relation {
    match rel {
        | Relation::Ge => Relation::Lt,
        | Relation::Gt => Relation::Le,
        | Relation::Le => Relation::Gt,
        | Relation::Lt => Relation::Ge,
        | Relation::Eq => Relation::Ne,
        | Relation::Ne => Relation::Eq,
    }
}

struct Builder {
    vars: Vec<String>,
    atoms: Vec<Atom>,
    relaxed: bool,
}

impl Builder {
    fn comparison(
        &mut self,
        name: &str,
        a: &Term,
        b: &Term,
        positive: bool,
    ) -> Option<Atom> {
        let rel = match name {
            | "eq" => Relation::Eq,
            | "ne" => Relation::Ne,
            | "le" => Relation::Le,
            | "lt" => Relation::Lt,
            | "gt" => Relation::Gt,
            | "ge" => Relation::Ge,
            | _ => return None,
        };
        let left = lower_term_to_poly(a, &mut self.vars, &mut 128)?;
        let right = lower_term_to_poly(b, &mut self.vars, &mut 128)?;
        let diff = left.sub(&right);
        if !diff.within_budget() {
            return None;
        }
        Some((
            diff.into_terms(),
            if positive {
                rel
            } else {
                complement(rel)
            },
        ))
    }

    fn lower(
        &mut self,
        term: &Term,
        positive: bool,
    ) -> Option<Cover> {
        if let Term::Fun(Fun::Other(name), args) = term {
            match (*name, args.as_slice()) {
                | ("not", [child]) => return self.lower(child, !positive),
                | ("and" | "or", [left, right]) => {
                    let a = self.lower(left, positive)?;
                    let b = self.lower(right, positive)?;
                    return combine(a, b, (*name == "and") == positive);
                },
                | (op, [left, right]) => {
                    let before = self.vars.len();
                    if let Some(atom) = self.comparison(op, left, right, positive) {
                        let id = self
                            .atoms
                            .iter()
                            .position(|a| a == &atom)
                            .unwrap_or_else(|| {
                                self.atoms.push(atom);
                                self.atoms.len().saturating_sub(1)
                            });
                        return Some(vec![Case::from([id])]);
                    }
                    self.vars.truncate(before);
                },
                | _ => {},
            }
        }
        // Weaken an unsupported *signed* atom to true. A successful
        // universal proof still applies. A countermodel of the relaxation
        // need not be a countermodel of the original statement.
        self.relaxed = true;
        Some(vec![Case::new()])
    }

    fn scope(
        &mut self,
        conditions: &[Term],
    ) -> Option<Cover> {
        let mut cover = vec![Case::new()];
        for condition in conditions {
            cover = combine(cover, self.lower(condition, true)?, true)?;
        }
        Some(cover)
    }
}

/// Change the sign of the polynomial without changing its monomial order.
fn negate_terms(terms: &Terms) -> Terms {
    terms
        .iter()
        .map(|(monomial, coefficient)| (monomial.clone(), std::ops::Neg::neg(coefficient)))
        .collect()
}

pub(super) fn prove(
    conditions: &[Term],
    goal: &Terms,
    vars: Vec<String>,
    relation: Relation,
) -> Result<Outcome, ProofDiagnostic> {
    let goal_vars = vars.len();
    // Normalize the sign once. A global witness pays for the whole
    // disjunction and carries no lexical support.
    let negated: Terms;
    let (goal, relation) = if matches!(relation, Relation::Lt | Relation::Le) {
        negated = negate_terms(goal);
        (
            &negated,
            if relation == Relation::Lt {
                Relation::Gt
            } else {
                Relation::Ge
            },
        )
    } else {
        (goal, relation)
    };
    if !conditions.is_empty()
        && PolySignChecker::prove_sparse_sos(goal, goal_vars, relation).is_some()
    {
        return Ok(Outcome::Proven {
            premises: String::new(),
            theorems: "PolySign(SOS)".to_owned(),
        });
    }
    let mut builder = Builder {
        vars,
        atoms: Vec::new(),
        relaxed: false,
    };
    let Some(cover) = builder.scope(conditions) else {
        return prove_sparse_poly_sign(goal, goal_vars, &[], relation)
            .map(|_| {
                Outcome::Proven {
                    premises: String::new(),
                    theorems: "PolySign(SOS/CAD)".to_owned(),
                }
            })
            .map_err(|_| {
                ProofDiagnostic::new("polynomial case expansion")
                    .with_attempted("PolySign")
                    .with_budget_exhausted(true)
            });
    };
    let solve_case = |case: &Case| {
        let atoms = case
            .iter()
            .map(|&id| builder.atoms.get(id).cloned())
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| ProofDiagnostic::new("missing polynomial premise"))?;
        if let Some(leaves) = bernstein::prove(goal, &atoms, relation) {
            return Ok(("Bernstein", leaves));
        }
        if let Some(leaves) = affine::prove(goal, &atoms, relation) {
            return Ok(("AffineBernstein", leaves));
        }
        if quotient::prove(goal, builder.vars.len(), &atoms, relation).is_some() {
            return Ok(("TPK+SOS", 0));
        }
        prove_sparse_poly_sign(goal, builder.vars.len(), &atoms, relation).map(|proof| {
            match proof {
                | PolySignWitness::Sos { .. } => ("SOS", 0),
                | PolySignWitness::CadCells { .. } => ("CAD", 0),
            }
        })
    };
    let mut methods = BTreeSet::new();
    let mut leaves = 0_usize;
    // Bound the number of simultaneous cell tables, including on machines
    // with more workers than branches. Failures are reported in source order.
    let decisions = cover
        .chunks(4)
        .flat_map(|batch| par::map_slice(batch, 2, solve_case));
    for (index, result) in decisions.enumerate() {
        let (method, count) = result.map_err(|mut diagnostic| {
            if builder.relaxed {
                diagnostic.counterexample = None;
                diagnostic = diagnostic.with_attempted("weakened non-polynomial premises");
            }
            diagnostic.with_attempted(format!(
                "PolySign case {}/{}",
                index.saturating_add(1),
                cover.len()
            ))
        })?;
        methods.insert(method);
        leaves = leaves.saturating_add(count);
    }
    let uses_scope = methods.iter().any(|&m| m != "SOS");
    let premises = if uses_scope && !cover.iter().any(Case::is_empty) {
        conditions
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        String::new()
    };
    Ok(Outcome::Proven {
        premises,
        theorems: if uses_scope {
            let name = methods.into_iter().collect::<Vec<_>>().join("+");
            let detail = if leaves == 0 {
                String::new()
            } else {
                format!(", {leaves} leaves")
            };
            format!("PolySign({name}, {} cases{detail})", cover.len())
        } else {
            "PolySign(SOS)".to_owned()
        },
    })
}
