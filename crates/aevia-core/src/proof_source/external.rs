//! Import explicit nominal bindings from Aevia's active assumption scope.

use std::collections::BTreeMap;

use aevia_rssn::deduction::Rational;
use aevia_rssn::deduction::higher_order::Sort;
use aevia_rssn::deduction::higher_order::Term;
use num_traits::Zero;

use super::graph;
use super::quotation::Quotation;
use super::quotation::complement;
use super::quotation::negate;
use crate::assumptions::Scope;
use crate::builtins::value_to_term;
use crate::sym::Fun;
use crate::sym::Term as Symbolic;
use crate::value::RecordValue;

pub(super) fn import(
    quotation: &mut Quotation,
    mapping: &RecordValue,
    scope: &Scope,
) -> Result<bool, String> {
    let mut nominal = BTreeMap::new();
    let mut mapped = Vec::new();
    for (alias, value) in &mapping.fields {
        let Some((ordinal, Sort::Real)) = quotation.parameter(alias) else {
            return Err(format!(
                "proof mapping field `{alias}` must name a declared Real parameter"
            ));
        };
        let term = value_to_term(value).map_err(|error| error.message)?;
        if matches!(&term, Symbolic::Sym(identity) if identity == "oo")
            || !crate::value::value_dim(value).is_one()
        {
            return Err(format!(
                "proof mapping field `{alias}` needs a dimensionless symbolic scalar"
            ));
        }
        match &term {
            | Symbolic::Sym(identity) => {
                if let Some((original, index)) = nominal.get(identity) {
                    quotation.add_premise(
                        Term::Parameter(*index).equal(Term::Parameter(ordinal)),
                        format!("nominal alias `{original}` = `{alias}`"),
                    );
                } else {
                    nominal.insert(identity.clone(), (alias.as_str(), ordinal));
                }
            },
            | Symbolic::Add(_) | Symbolic::Mul(_) | Symbolic::Pow(_, _) => {},
            | _ => {
                return Err(format!(
                    "proof mapping field `{alias}` needs a nominal scalar or a supported exact symbolic expression"
                ));
            },
        }
        mapped.push((alias.as_str(), ordinal, term));
    }
    for (index, condition) in scope.source_conditions().iter().enumerate() {
        if let Some(premise) = predicate(condition, &nominal, true, &mut 256) {
            quotation.add_premise(
                premise,
                format!("assuming[{}] {condition}", index.saturating_add(1)),
            );
        }
    }
    graph::import(quotation, &nominal, &mapped, scope)
}

pub(super) type Identities<'a> = BTreeMap<String, (&'a str, u32)>;

fn predicate(
    source: &Symbolic,
    identities: &Identities<'_>,
    may_project: bool,
    fuel: &mut usize,
) -> Option<Term> {
    *fuel = fuel.checked_sub(1)?;
    if let Symbolic::Num(value) = source {
        return Some(if value.is_zero() {
            Term::Falsehood
        } else {
            Term::Truth
        });
    }
    let Symbolic::Fun(Fun::Other(operator), children) = source else {
        return None;
    };
    match (*operator, children.as_slice()) {
        | ("and", [a, b]) => {
            let a = predicate(a, identities, may_project, fuel);
            let b = predicate(b, identities, may_project, fuel);
            match (a, b) {
                | (Some(a), Some(b)) => Some(a.and(b)),
                | (Some(part), None) | (None, Some(part)) if may_project => Some(part),
                | _ => None,
            }
        },
        | ("or", [a, b]) => {
            let a = predicate(a, identities, may_project, fuel)?;
            Some(a.or(predicate(b, identities, may_project, fuel)?))
        },
        | ("not", [value]) => Some(complement(predicate(value, identities, false, fuel)?)),
        | (operator, [a, b]) if matches!(operator, "eq" | "ne" | "le" | "lt" | "ge" | "gt") => {
            let a = real(a, identities, fuel)?;
            let b = real(b, identities, fuel)?;
            Some(match operator {
                | "eq" => a.equal(b),
                | "ne" => a.equal(b).implies(Term::Falsehood),
                | "le" => a.less_equal(b),
                | "lt" => a.less(b),
                | "ge" => b.less_equal(a),
                | "gt" => b.less(a),
                | _ => return None,
            })
        },
        | _ => None,
    }
}

fn real(
    source: &Symbolic,
    identities: &Identities<'_>,
    fuel: &mut usize,
) -> Option<Term> {
    *fuel = fuel.checked_sub(1)?;
    match source {
        | Symbolic::Num(value) => Some(Term::Real(value.clone())),
        | Symbolic::Sym(name) => Some(Term::Parameter(identities.get(name)?.1)),
        | Symbolic::Add(values) => {
            values
                .iter()
                .try_fold(Term::Real(Rational::default()), |a, b| {
                    Some(a.add_real(real(b, identities, fuel)?))
                })
        },
        | Symbolic::Mul(values) => {
            values
                .iter()
                .try_fold(Term::Real(Rational::from_integer(1.into())), |a, b| {
                    Some(a.multiply_real(real(b, identities, fuel)?))
                })
        },
        | Symbolic::Pow(value, exponent) if *exponent == Rational::from_integer(2.into()) => {
            let base = real(value, identities, fuel)?;
            Some(base.clone().multiply_real(base))
        },
        | Symbolic::Fun(Fun::Other("subtract"), values) => {
            let [a, b] = values.as_slice() else {
                return None;
            };
            Some(real(a, identities, fuel)?.add_real(negate(real(b, identities, fuel)?)))
        },
        | _ => None,
    }
}
