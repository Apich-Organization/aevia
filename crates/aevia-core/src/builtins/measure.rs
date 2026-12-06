//! Function-style builders for exact symbolic measures. A measure builder
//! receives the freshly bound dimensionless coordinate, so restrictions
//! and densities share the symbolic lexical scope of the integrand.

use std::rc::Rc;
use std::sync::Arc;

use aevia_dim::Dim;
use aevia_rssn::deduction::AnalyticPredicate;
use aevia_rssn::deduction::DisintegratedIntegralDecision;
use aevia_rssn::deduction::DisintegratedIntegralUnknown;
use aevia_rssn::deduction::DisintegrationUnknown;
use aevia_rssn::deduction::MeasureContract;
use aevia_rssn::deduction::MeasureIntegralDecision;
use aevia_rssn::deduction::ProductIntegralTheorem;
use aevia_syntax::Span;
use num_rational::BigRational;
use num_traits::Signed;

use crate::assumptions::guard_term;
use crate::builtin_ids::BuiltinId as B;
use crate::eval::EvalError;
use crate::eval::Interp;
use crate::kernel as bridge;
use crate::sym::Fun;
use crate::sym::Term;
use crate::value::NativeFn;
use crate::value::NumKind;
use crate::value::NumVal;
use crate::value::PropValue;
use crate::value::Proposition;
use crate::value::Value;

use super::CallbackForm;
use super::apply_to_fresh;
use super::arity;
use super::err;
use super::math_result;
use super::ok;
use super::symbolic_variable;
use super::value_to_term;

pub(super) fn call(
    interp: &mut Interp,
    id: B,
    name: &str,
    args: &[Value],
    span: Span,
) -> Result<Value, EvalError> {
    match (id, args) {
        | (B::MeasureLebesgue | B::MeasureCounting, []) => {
            let operator = if id == B::MeasureLebesgue {
                "measure_lebesgue"
            } else {
                "measure_counting"
            };
            Ok(constant_measure(measure_node(operator, Vec::new())))
        },
        | (B::MeasureNamed, [subject]) => {
            let identity = symbol(subject, name, span)?;
            Ok(constant_measure(measure_node(
                "measure_named",
                vec![Term::Sym(identity)],
            )))
        },
        | (B::MeasureAtomic, [point, weight]) => {
            let point = exact(point, name, span)?;
            let weight = nonnegative_exact(weight, name, span)?;
            let atom = measure_node("measure_atom", vec![Term::Num(point), Term::Num(weight)]);
            Ok(constant_measure(measure_node("measure_atomic", vec![atom])))
        },
        | (B::RestrictMeasure | B::WeightMeasure, [measure, operand]) => {
            let measure = measure.clone();
            let operand = operand.clone();
            let builder = if id == B::WeightMeasure {
                "weight_measure"
            } else {
                "restrict_measure"
            };
            Ok(Value::Native(Rc::new(NativeFn(Box::new(
                move |interp, args, span| {
                    let [coordinate] = args.as_slice() else {
                        return Err(arity(builder, 1, args.len(), span));
                    };
                    let base = interp.apply_symbolic_callback(
                        measure.clone(),
                        coordinate.clone(),
                        span,
                    )?;
                    let applied = interp.apply_symbolic_callback(
                        operand.clone(),
                        coordinate.clone(),
                        span,
                    )?;
                    if id == B::WeightMeasure {
                        if !crate::value::value_dim(&applied).is_one() {
                            return Err(EvalError::new(
                                "E0302",
                                "a measure density must be dimensionless",
                            )
                            .at(span));
                        }
                        return Ok(symbolic(measure_node(
                            "measure_weighted",
                            vec![value_to_term(&base)?, value_to_term(&applied)?],
                        )));
                    }
                    let condition = match applied {
                        | Value::Prop(proposition) => guard_term(&proposition)?,
                        | Value::Bool(value) => {
                            measure_node(if value { "true" } else { "false" }, Vec::new())
                        },
                        | _ => {
                            return Err(EvalError::new(
                                "E0302",
                                "a measure restriction must return a proposition",
                            )
                            .at(span));
                        },
                    };
                    Ok(symbolic(measure_node(
                        "measure_restrict",
                        vec![value_to_term(&base)?, condition],
                    )))
                },
            )))))
        },
        | (B::MeasureIntegral, [_, measure, lower, upper]) => {
            let (coordinate, applied) = apply_to_fresh(
                interp,
                name,
                args,
                span,
                Dim::one(),
                CallbackForm::PreserveSyntax,
            )?;
            let coordinate = symbolic_variable(&coordinate, Dim::one());
            let descriptor =
                interp.apply_symbolic_callback(measure.clone(), coordinate.clone(), span)?;
            let dim = crate::value::value_dim(&applied);
            let request = bridge::build_scalar_request(
                "measure_integral",
                &[
                    applied,
                    coordinate,
                    descriptor,
                    lower.clone(),
                    upper.clone(),
                ],
            );
            Ok(math_result(
                request.map(|body| Value::Num(NumVal::symbolic(body, dim))),
            ))
        },
        | (B::JointMeasureIntegral, [function, fibers, lower, upper]) => {
            joint_integral(interp, function, fibers, [lower, upper], span)
        },
        | (B::SwapMeasureIntegrals, [value]) => swap(interp, value, span),
        | (B::MeasureSigmaFinite, [subject]) => {
            let name = symbol(subject, name, span)?;
            Ok(contract(
                MeasureContract::SigmaFiniteBorel(name.into()),
                "measure_sigma_finite",
                None,
            ))
        },
        | (B::MeasureMassAtMost | B::MeasureLebesgueDominated, [subject, bound]) => {
            let identity: Arc<str> = symbol(subject, name, span)?.into();
            let bound = nonnegative_exact(bound, name, span)?;
            let premise = if id == B::MeasureMassAtMost {
                MeasureContract::MassAtMost {
                    name: Arc::clone(&identity),
                    bound: bound.clone(),
                }
            } else {
                MeasureContract::LebesgueDominated {
                    name: Arc::clone(&identity),
                    density: bound.clone(),
                }
            };
            Ok(contract(premise, name, Some(bound)))
        },
        | _ => {
            let required = match id {
                | B::MeasureLebesgue | B::MeasureCounting => 0,
                | B::MeasureNamed | B::MeasureSigmaFinite | B::SwapMeasureIntegrals => 1,
                | B::MeasureIntegral | B::JointMeasureIntegral => 4,
                | _ => 2,
            };
            Err(arity(name, required, args.len(), span))
        },
    }
}

fn joint_integral(
    interp: &mut Interp,
    function: &Value,
    fibers: &Value,
    bounds: [&Value; 2],
    span: Span,
) -> Result<Value, EvalError> {
    let name = "joint_measure_integral";
    let Value::Tensor(fibers) = fibers else {
        return Err(EvalError::new("E0302", "expected a vector of measure fibers").at(span));
    };
    let &[length] = fibers.shape.as_slice() else {
        return Err(EvalError::new("E0302", "expected a vector of measure fibers").at(span));
    };
    if !(1..=64).contains(&length) {
        return Ok(err(Value::string(
            "expected between 1 and 64 labeled fibers",
        )));
    }
    let lower = exact(bounds[0], name, span)?;
    let upper = exact(bounds[1], name, span)?;
    if lower > upper {
        return Ok(err(Value::string("expected ordered observation bounds")));
    }
    let mut law = vec![Term::Num(lower), Term::Num(upper)];
    for index in 0..length {
        let Some(Value::Record(entry)) = fibers.get_flat(index) else {
            return Err(
                EvalError::new("E0302", "a fiber must be a label and a measure builder").at(span),
            );
        };
        let (Some(label), Some(measure)) = (entry.fields.get("0"), entry.fields.get("1")) else {
            return Err(
                EvalError::new("E0302", "a fiber must be a label and a measure builder").at(span),
            );
        };
        let label = exact(label, name, span)?;
        let variable = crate::symbol_identity::coordinate();
        let applied = interp.apply_symbolic_callback(
            measure.clone(),
            symbolic_variable(&variable, Dim::one()),
            span,
        )?;
        law.push(measure_node(
            "measure_fiber",
            vec![
                Term::Num(label),
                Term::Sym(variable),
                value_to_term(&applied)?,
            ],
        ));
    }
    let label = crate::symbol_identity::coordinate();
    let observation = crate::symbol_identity::coordinate();
    let args = vec![
        symbolic_variable(&label, Dim::one()),
        symbolic_variable(&observation, Dim::one()),
    ];
    let previous = std::mem::replace(&mut interp.in_symbolic_callback, true);
    let applied = interp.apply(function.clone(), args, span);
    interp.in_symbolic_callback = previous;
    let applied = applied?;
    let dimension = crate::value::value_dim(&applied);
    let inner = measure_node(
        "joint_observation_given_label",
        vec![value_to_term(&applied)?, Term::Sym(observation)],
    );
    let outer = measure_node(
        "joint_label_integral",
        vec![
            inner,
            Term::Sym(label),
            measure_node("finite_joint_measure", law),
        ],
    );
    Ok(ok(Value::Num(NumVal::symbolic(outer, dimension))))
}

pub(crate) fn is_joint_request(operator: &str) -> bool {
    matches!(
        operator,
        "joint_label_integral" | "joint_observation_integral"
    )
}

pub(crate) fn explain_joint(decision: &DisintegratedIntegralDecision) -> String {
    match decision {
        DisintegratedIntegralDecision::Proven(proof) => match proof.theorem() {
            ProductIntegralTheorem::Fubini => "Verified by Fubini with both joint measure kernels".to_owned(),
            ProductIntegralTheorem::Tonelli => "Verified by Tonelli with both joint measure kernels".to_owned(),
        },
        DisintegratedIntegralDecision::Unknown(reason) => match reason {
            DisintegratedIntegralUnknown::Cell { label, requirement, .. } => format!("Fiber {label}. {}", explain_unknown(requirement)),
            DisintegratedIntegralUnknown::RealScalar(name) => format!("Establish that {} is a finite real", crate::symbol_identity::display(name, false)),
            DisintegratedIntegralUnknown::Disintegration(DisintegrationUnknown::SigmaFinite(name)) =>
                format!("Establish that {} is sigma-finite", crate::symbol_identity::display(name, false)),
            DisintegratedIntegralUnknown::Disintegration(DisintegrationUnknown::FiberMeasurability) =>
                "Establish that the fiber restriction or density is finite and Borel measurable".to_owned(),
            DisintegratedIntegralUnknown::Disintegration(_) =>
                "Use finite exact labeled fibers with constant nonnegative weights and affine Borel restrictions".to_owned(),
            DisintegratedIntegralUnknown::Integrand(_) =>
                "Use a supported joint integrand within the finite proof budget".to_owned(),
        },
    }
}

fn reverse_joint_source(
    kernel: &aevia_rssn::Kernel,
    operator: &str,
    children: &[aevia_rssn::Sym],
    proof: &aevia_rssn::deduction::DisintegratedIntegralCertificate,
) -> Result<Option<aevia_rssn::Val>, aevia_rssn::KernelError> {
    use aevia_rssn::Val;
    let (outer, inner) = match operator {
        | "joint_label_integral" => ("joint_observation_integral", "joint_label_posterior"),
        | "joint_observation_integral" => ("joint_label_integral", "joint_observation_given_label"),
        | _ => return Ok(None),
    };
    let &[old_inner, old_outer_coordinate, law] = children else {
        return Ok(None);
    };
    let (_, operands) = kernel.structure(old_inner)?;
    let &[body, old_inner_coordinate] = operands.as_slice() else {
        return Ok(None);
    };
    // Keep the concrete body and law to which the proof is bound. Generic
    // extraction can change their spelling even when reversing needs only
    // the two binders. Replay the very same certificate on the new source.
    let inside = kernel.apply_node(inner, &[Val::Term(body), Val::Term(old_outer_coordinate)])?;
    let candidate = kernel.apply_node(
        outer,
        &[inside, Val::Term(old_inner_coordinate), Val::Term(law)],
    )?;
    let Val::Term(reversed) = candidate else {
        return Ok(None);
    };
    // Only unconditional results take this path. Scoped results still go
    // through the ordinary guarded result path below.
    let checked = kernel.check_disintegrated_integral(
        reversed,
        &aevia_rssn::deduction::Context::default(),
        proof,
    )?;
    Ok(checked.then_some(Val::Term(reversed)))
}

fn swap(
    interp: &Interp,
    value: &Value,
    span: Span,
) -> Result<Value, EvalError> {
    let source = value_to_term(value)?;
    if !interp.in_symbolic_callback {
        let aevia_rssn::Val::Term(handle) = bridge::term_val(&source)? else {
            return Ok(err(Value::string("expected nested measure integrals")));
        };
        let context = interp.assumptions.context().cloned().unwrap_or_default();
        let kernel = aevia_rssn::kernel();
        let (operator, children) = kernel
            .structure(handle)
            .map_err(|failure| bridge::error(&failure).at(span))?;
        if is_joint_request(&operator) {
            let decision = kernel
                .explain_disintegrated_integral(handle, &context)
                .map_err(|failure| bridge::error(&failure).at(span))?;
            let DisintegratedIntegralDecision::Proven(proof) = decision else {
                return Ok(err(Value::string(explain_joint(&decision))));
            };
            if let Some(reversed) = reverse_joint_source(&kernel, &operator, &children, &proof)
                .map_err(|failure| bridge::error(&failure).at(span))?
            {
                return Ok(ok(bridge::from_val(
                    &reversed,
                    crate::value::value_dim(value),
                )));
            }
        } else {
            let decision = kernel
                .explain_measure_integral(handle, &context)
                .map_err(|failure| bridge::error(&failure).at(span))?;
            match decision {
                | MeasureIntegralDecision::Proven(proof) if proof.claim().ambient.len() >= 2 => {},
                | MeasureIntegralDecision::Proven(_) => {
                    return Ok(err(Value::string(
                        "expected at least two measure integrals",
                    )));
                },
                | MeasureIntegralDecision::Unknown(reason) => {
                    return Ok(err(Value::string(explain_unknown(&reason))));
                },
            }
        }
    }
    let dim = crate::value::value_dim(value);
    let request =
        bridge::build_scalar_request("swap_measure_integrals", std::slice::from_ref(value))?;
    if interp.in_symbolic_callback {
        return Ok(ok(Value::Num(NumVal::symbolic(request, dim))));
    }
    let computed = bridge::compute_scoped_term(request, dim, &interp.assumptions);
    Ok(match computed {
        | Ok(result) if is_pending_swap(&result) => {
            err(Value::string(
                "the checked reversal could not be constructed",
            ))
        },
        | other => math_result(other),
    })
}

fn is_pending_swap(value: &Value) -> bool {
    let Ok(term) = value_to_term(value) else {
        return false;
    };
    let Ok(aevia_rssn::Val::Term(handle)) = bridge::term_val(&term) else {
        return false;
    };
    aevia_rssn::kernel()
        .structure(handle)
        .is_ok_and(|(operator, _)| operator == "swap_measure_integrals")
}

fn measure_node(
    name: &'static str,
    arguments: Vec<Term>,
) -> Term {
    Term::fun(Fun::Other(name), arguments)
}

fn symbolic(term: Term) -> Value {
    Value::Num(NumVal::symbolic(term, Dim::one()))
}

fn constant_measure(term: Term) -> Value {
    let descriptor = symbolic(term);
    Value::Native(Rc::new(NativeFn(Box::new(move |_, args, span| {
        if args.len() != 1 {
            return Err(arity("measure descriptor", 1, args.len(), span));
        }
        Ok(descriptor.clone())
    }))))
}

fn symbol(
    value: &Value,
    operator: &str,
    span: Span,
) -> Result<String, EvalError> {
    if let Some(number) = value.as_num()
        && number.dim.is_one()
        && let NumKind::Sym(term) = &number.kind
        && let Term::Sym(name) = term.as_ref()
    {
        return Ok(name.clone());
    }
    Err(EvalError::new(
        "E0302",
        format!("`{operator}` expects a symbol created by `symbol`"),
    )
    .at(span))
}

fn exact(
    value: &Value,
    operator: &str,
    span: Span,
) -> Result<BigRational, EvalError> {
    if let Some(number) = value.as_num()
        && number.dim.is_one()
        && matches!(number.kind, NumKind::Int(_) | NumKind::Exact(_))
        && let Some(value) = number.to_rational()
    {
        return Ok(value);
    }
    Err(EvalError::new(
        "E0302",
        format!("`{operator}` expects a dimensionless exact real value"),
    )
    .at(span))
}

fn nonnegative_exact(
    value: &Value,
    operator: &str,
    span: Span,
) -> Result<BigRational, EvalError> {
    let bound = exact(value, operator, span)?;
    if bound.is_negative() {
        return Err(EvalError::new(
            "E0804",
            format!("`{operator}` requires a nonnegative mass or bound"),
        )
        .at(span));
    }
    Ok(bound)
}

fn contract(
    premise: MeasureContract,
    operator: &str,
    bound: Option<BigRational>,
) -> Value {
    let identity = crate::symbol_identity::display(premise.name(), false);
    let text = bound.map_or_else(
        || format!("{operator}({identity})"),
        |bound| format!("{operator}({identity}, {bound})"),
    );
    Value::Prop(Rc::new(PropValue {
        text,
        proposition: Proposition::Analytic(AnalyticPredicate::Measure(premise)),
    }))
}

pub(crate) fn explain_unknown(reason: &aevia_rssn::deduction::MeasureIntegralUnknown) -> String {
    use aevia_rssn::deduction::MeasureIntegralUnknown as Missing;
    match reason {
        | Missing::UnsupportedForm => "Use a supported measure and exact ordered bounds".to_owned(),
        | Missing::SigmaFinite(name) => {
            format!(
                "Establish that {} is sigma-finite",
                crate::symbol_identity::display(name, false)
            )
        },
        | Missing::RealScalar(name) => {
            format!(
                "Establish that {} is a finite real",
                crate::symbol_identity::display(name, false)
            )
        },
        | Missing::RegionMeasurability => {
            "Establish that the restriction is Borel measurable on the ambient product".to_owned()
        },
        | Missing::Integrability => {
            "Establish nonnegative measurability or absolute integrability on the measured region"
                .to_owned()
        },
    }
}
