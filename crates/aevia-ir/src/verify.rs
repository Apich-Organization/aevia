//! Inter-procedural static contract verification and hybrid discharge over
//! Core IR modules.

use crate::Atom;
use crate::Block;
use crate::Function;
use crate::Module;
use crate::Rhs;
use crate::Stmt;
use crate::Tail;
use crate::facts::FactEnv;
use crate::facts::FunctionSummary;
use aevia_rssn::deduction::ProofDiagnostic;
use aevia_syntax::Span;
use aevia_syntax::ast::BinOp;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::rc::Rc;

/// A static verification diagnostic emitted by Core IR contract checking.
#[derive(Clone, Debug)]
pub struct VerifyDiagnostic {
    /// Source span of the offending expression or call site.
    pub span: Span,
    /// Structured proof diagnostic detailing the goal and missing premises.
    pub proof: ProofDiagnostic,
    /// Whether this finding is a hard error (e.g. statically refuted or `strict`).
    pub is_error: bool,
}

/// Result of running static verification over a Core IR [`Module`].
#[derive(Clone, Debug, Default)]
pub struct VerifyReport {
    /// Function summaries keyed by function name.
    pub summaries: BTreeMap<String, FunctionSummary>,
    /// Diagnostics emitted during verification.
    pub diagnostics: Vec<VerifyDiagnostic>,
    /// Spans of checks statically proved safe across the module.
    pub elided_spans: BTreeSet<Span>,
}

/// Verifies all functions in `module`, propagating static facts inter-procedurally
/// and recording elided check spans on each mutable `Function`.
#[must_use]
pub fn verify_module(module: &mut Module) -> VerifyReport {
    let mut report = VerifyReport::default();
    for decl in &mut module.fns {
        let mut env = FactEnv::default();
        let mut elided = BTreeSet::new();
        let strict = decl.function.strict_contract;
        let summary = verify_block(
            &decl.function.body,
            &mut env,
            &report.summaries,
            &mut elided,
            &mut report.diagnostics,
            strict,
        );
        report.summaries.insert(decl.name.clone(), summary);
        report.elided_spans.extend(elided.iter().copied());
        if let Some(func) = Rc::get_mut(&mut decl.function) {
            func.elided_spans = elided;
        }
    }
    report
}

fn verify_block(
    block: &Block,
    env: &mut FactEnv,
    summaries: &BTreeMap<String, FunctionSummary>,
    elided: &mut BTreeSet<Span>,
    diagnostics: &mut Vec<VerifyDiagnostic>,
    strict: bool,
) -> FunctionSummary {
    for stmt in &block.stmts {
        if let Stmt::Let(let_stmt) = stmt {
            verify_rhs(
                &let_stmt.rhs,
                let_stmt.span,
                env,
                summaries,
                elided,
                diagnostics,
                strict,
            );
            env.transfer_rhs(let_stmt.slot, &let_stmt.rhs);
        }
    }
    verify_tail(&block.tail, env, summaries, elided, diagnostics, strict)
}

#[allow(clippy::single_call_fn, reason = "factored RHS verification helper")]
fn verify_rhs(
    rhs: &Rhs,
    span: Span,
    env: &FactEnv,
    summaries: &BTreeMap<String, FunctionSummary>,
    elided: &mut BTreeSet<Span>,
    diagnostics: &mut Vec<VerifyDiagnostic>,
    strict: bool,
) {
    match rhs {
        | Rhs::Binary {
            op: BinOp::Div,
            right,
            ..
        } => {
            let safe = match right {
                | Atom::Local(slot) => env.get(*slot).nonzero,
                | Atom::Float(v) => *v != 0.0,
                | Atom::Int(n) => {
                    use num_traits::Zero;
                    !n.is_zero()
                },
                | Atom::Exact(q) => {
                    use num_traits::Zero;
                    !q.is_zero()
                },
                | _ => false,
            };
            if safe {
                elided.insert(span);
            } else if strict {
                diagnostics.push(VerifyDiagnostic {
                    span,
                    proof: ProofDiagnostic::new("divisor != 0").with_attempted("IR::FactEnv"),
                    is_error: true,
                });
            }
        },
        | Rhs::Assuming { condition, body, .. } => {
            let mut scoped_env = env.assume_atom(condition, true);
            let _ = verify_block(
                body,
                &mut scoped_env,
                summaries,
                elided,
                diagnostics,
                strict,
            );
        },
        | Rhs::Block(inner) => {
            let mut inner_env = env.clone();
            let _ = verify_block(
                inner,
                &mut inner_env,
                summaries,
                elided,
                diagnostics,
                strict,
            );
        },
        | Rhs::Call(call) => {
            if let Atom::Global(name) = &call.callee
                && let Some(summary) = summaries.get(name)
                && summary.returns_finite
            {
                elided.insert(span);
            }
        },
        | _ => {},
    }
}

#[allow(clippy::single_call_fn, reason = "factored tail verification helper")]
fn verify_tail(
    tail: &Tail,
    env: &FactEnv,
    summaries: &BTreeMap<String, FunctionSummary>,
    elided: &mut BTreeSet<Span>,
    diagnostics: &mut Vec<VerifyDiagnostic>,
    strict: bool,
) -> FunctionSummary {
    match tail {
        | Tail::Return { atom, .. } => {
            match atom {
                | Atom::Local(slot) => {
                    let fact = env.get(*slot);
                    FunctionSummary {
                        returns_finite: fact.finite,
                        returns_nonzero: fact.nonzero,
                    }
                },
                | Atom::Float(v) => {
                    FunctionSummary {
                        returns_finite: v.is_finite(),
                        returns_nonzero: *v != 0.0,
                    }
                },
                | Atom::Int(n) => {
                    use num_traits::Zero;
                    FunctionSummary {
                        returns_finite: true,
                        returns_nonzero: !n.is_zero(),
                    }
                },
                | _ => FunctionSummary::default(),
            }
        },
        | Tail::If {
            cond,
            then_block,
            else_block,
            ..
        } => {
            let mut then_env = env.assume_atom(cond, true);
            let mut else_env = env.assume_atom(cond, false);
            let t_sum = verify_block(
                then_block,
                &mut then_env,
                summaries,
                elided,
                diagnostics,
                strict,
            );
            let e_sum = verify_block(
                else_block,
                &mut else_env,
                summaries,
                elided,
                diagnostics,
                strict,
            );
            FunctionSummary {
                returns_finite: t_sum.returns_finite && e_sum.returns_finite,
                returns_nonzero: t_sum.returns_nonzero && e_sum.returns_nonzero,
            }
        },
        | Tail::Match { arms, .. } => {
            let mut all_finite = !arms.is_empty();
            let mut all_nonzero = !arms.is_empty();
            for arm in arms {
                let mut arm_env = env.clone();
                let sum = verify_block(
                    &arm.body,
                    &mut arm_env,
                    summaries,
                    elided,
                    diagnostics,
                    strict,
                );
                all_finite &= sum.returns_finite;
                all_nonzero &= sum.returns_nonzero;
            }
            FunctionSummary {
                returns_finite: all_finite,
                returns_nonzero: all_nonzero,
            }
        },
        | Tail::Call(call) => {
            if let Atom::Global(name) = &call.callee
                && let Some(summary) = summaries.get(name)
            {
                return summary.clone();
            }
            FunctionSummary::default()
        },
    }
}

/// Checks whether `function` has statically elided `span`.
#[must_use]
pub fn is_check_elided(
    function: &Function,
    span: Span,
) -> bool {
    function.elided_spans.contains(&span)
}
