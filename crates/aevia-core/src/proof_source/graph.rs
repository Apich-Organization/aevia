//! Verify equality between explicitly mapped values in an isolated symbolic graph.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use aevia_rssn::deduction::higher_order::Term;
use rssn::deduction::PremiseOrigin;
use rssn::deduction::Rational;
use rssn::deduction::higher_order::Limits;
use rssn::deduction::higher_order::Sort;
use rssn::deduction::higher_order::Theory;
use rssn::deduction::higher_order::UnknownReason;
use rssn::graph::Budget;
use rssn::graph::Engine;
use rssn::graph::Env;
use rssn::graph::Graph;
use rssn::graph::NodeId;
use rssn::graph::Number;
use rssn::graph::Saturate;
use rssn::graph::TypedGraphQuery;
use rssn::graph::TypedGraphResult;
use rssn::graph::op::core;
use rssn::graph::prove_typed_graph_candidate;

use super::external::Identities;
use super::quotation::Quotation;
use crate::assumptions::Scope;
use crate::sym::Fun;
use crate::sym::Term as Symbolic;

const MAX_CANDIDATES: usize = 24;

pub(super) fn import(
    quotation: &mut Quotation,
    nominal: &Identities<'_>,
    mapped: &[(&str, u32, Symbolic)],
    scope: &Scope,
) -> Result<bool, String> {
    if mapped
        .iter()
        .all(|(_, _, term)| matches!(term, Symbolic::Sym(_)))
    {
        return Ok(false);
    }
    let mut graph = Graph::new();
    let engine =
        Engine::install(&mut graph, &[rssn::rules::arith()]).map_err(|error| error.to_string())?;
    let leaves = nominal
        .keys()
        .map(|name| (name.as_str(), graph.sym(name)))
        .collect::<BTreeMap<_, _>>();
    let bindings = leaves
        .values()
        .map(|&node| (node, Sort::Real))
        .collect::<Vec<_>>();
    let mut roots = Vec::new();
    let mut fuel = 2_048;
    for (alias, index, term) in mapped {
        let root = scalar(&mut graph, &leaves, term, &mut fuel, 48).ok_or_else(|| {
            format!("proof mapping field `{alias}` requires bounded exact arithmetic with explicitly mapped scalar symbols")
        })?;
        roots.push((*alias, *index, root, !matches!(term, Symbolic::Sym(_))));
    }
    let mut guards = Vec::new();
    for condition in scope.source_conditions() {
        equality_candidates(&mut graph, &leaves, condition, &mut guards, &mut fuel, 48);
    }
    let targets = roots
        .iter()
        .map(|(_, _, root, _)| *root)
        .collect::<Vec<_>>();
    graph.rebuild();
    let _ = engine.run(
        &mut graph,
        &targets,
        &Env::symbolic(),
        &Saturate,
        &Budget::default(),
    );

    let context = nominal.keys().fold(
        scope.context().cloned().unwrap_or_default(),
        |context, name| context.with_real(name.as_str()),
    );
    let theory = Theory::default();
    let mut remaining = MAX_CANDIDATES;
    let mut exhausted = false;
    for (position, &(alias, left_index, left, compound)) in roots.iter().enumerate() {
        for &(other, right_index, right, other_compound) in &roots[position + 1..] {
            if !(compound || other_compound) || !graph.same(left, right) {
                continue;
            }
            let Some(next) = remaining.checked_sub(1) else {
                return Ok(true);
            };
            remaining = next;
            let query = TypedGraphQuery {
                left,
                right,
                bindings: &bindings,
                premises: &guards,
            };
            match prove_typed_graph_candidate(&graph, &context, &theory, &query, Limits::default())
            {
                | Ok(TypedGraphResult::Proven(proof)) => {
                    let mut origins = BTreeSet::new();
                    for premise in &proof.premises {
                        for used in premise.support.premises.uses() {
                            origins.insert(match used.origin() {
                                | PremiseOrigin::Lexical(index) => index,
                                | _ => continue,
                            });
                        }
                        for used in premise.support.premises.domain_uses() {
                            origins.insert(match used.origin() {
                                | PremiseOrigin::Lexical(index) => index,
                                | _ => continue,
                            });
                        }
                    }
                    let mut label = format!("symbolic equality `{alias}` = `{other}`");
                    for index in origins {
                        if let Ok(position) = usize::try_from(index)
                            && let Some(condition) = scope.source_conditions().get(position)
                        {
                            label.push_str(&format!(
                                "\nassuming[{}] {condition}",
                                index.saturating_add(1)
                            ));
                        }
                    }
                    quotation.add_premise(
                        Term::Parameter(left_index).equal(Term::Parameter(right_index)),
                        label,
                    );
                },
                | Ok(TypedGraphResult::Unknown(UnknownReason::Budget)) => exhausted = true,
                | Ok(TypedGraphResult::Unknown(UnknownReason::Unresolved)) => {},
                | Err(error) => {
                    return Err(format!(
                        "unable to check symbolic equality (`{alias}`, `{other}`) ({error:?})"
                    ));
                },
            }
        }
    }
    Ok(exhausted)
}

fn scalar(
    graph: &mut Graph,
    leaves: &BTreeMap<&str, NodeId>,
    term: &Symbolic,
    fuel: &mut usize,
    depth: usize,
) -> Option<NodeId> {
    *fuel = fuel.checked_sub(1)?;
    let depth = depth.checked_sub(1)?;
    match term {
        | Symbolic::Sym(name) => leaves.get(name.as_str()).copied(),
        | Symbolic::Num(value) => Some(graph.num(Number::from(value.clone()))),
        | Symbolic::Add(children) | Symbolic::Mul(children) => {
            let op = if matches!(term, Symbolic::Add(_)) {
                core::ADD
            } else {
                core::MUL
            };
            let children = children
                .iter()
                .map(|child| scalar(graph, leaves, child, fuel, depth))
                .collect::<Option<Vec<_>>>()?;
            graph.try_node(op, &children)
        },
        | Symbolic::Pow(base, exponent) if *exponent == Rational::from_integer(2.into()) => {
            let base = scalar(graph, leaves, base, fuel, depth)?;
            graph.try_node(core::MUL, &[base, base])
        },
        | _ => None,
    }
}

fn equality_candidates(
    graph: &mut Graph,
    leaves: &BTreeMap<&str, NodeId>,
    condition: &Symbolic,
    guards: &mut Vec<NodeId>,
    fuel: &mut usize,
    depth: usize,
) {
    let Some(next) = fuel.checked_sub(1) else {
        return;
    };
    *fuel = next;
    let Some(depth) = depth.checked_sub(1) else {
        return;
    };
    match condition {
        | Symbolic::Fun(Fun::Other("and"), children) => {
            for child in children {
                equality_candidates(graph, leaves, child, guards, fuel, depth);
            }
        },
        | Symbolic::Fun(Fun::Other("eq"), children) => {
            let [left, right] = children.as_slice() else {
                return;
            };
            if let (Some(left), Some(right)) = (
                scalar(graph, leaves, left, fuel, depth),
                scalar(graph, leaves, right, fuel, depth),
            ) {
                guards.push(graph.node(core::EQ, &[left, right]));
                // Only a proposal in this private graph. The bridge checks every
                // premise it imports against the active ordinary context.
                graph.union(left, right);
            }
        },
        | _ => {},
    }
}
