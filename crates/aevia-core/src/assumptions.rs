//! Runtime scope for exact-real symbolic reasoning.

use std::collections::HashMap;

use aevia_rssn::deduction::AnalyticPredicate;
use aevia_rssn::deduction::Comparison;
use aevia_rssn::deduction::Context;
use aevia_rssn::deduction::Decision;
use aevia_rssn::deduction::Predicate;
use aevia_rssn::deduction::PremiseOrigin;
use aevia_rssn::deduction::Rational;
use aevia_rssn::deduction::RealForm;
use aevia_rssn::deduction::Relation;
use aevia_rssn::deduction::ScalarDomain;
use aevia_syntax::ast::BinOp;
use num_traits::One;
use num_traits::Zero;

use crate::EvalError;
use crate::builtins::value_to_term;
use crate::sym::Fun;
use crate::sym::Term;
use crate::value::NumKind;
use crate::value::PropValue;
use crate::value::Proposition;
use crate::value::Value;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub(crate) struct Scope {
    context: Arc<Context>,
    conditions: Vec<Term>,
    #[cfg(feature = "jit")]
    float_returns: Arc<Vec<(u64, aevia_rssn::contract::ContractPredicate)>>,
}

impl Scope {
    pub(crate) fn context(&self) -> Option<&Context> {
        (!self.context.is_empty()).then_some(self.context.as_ref())
    }

    pub(crate) fn shared_context(&self) -> Option<Arc<Context>> {
        self.context().map(|_| Arc::clone(&self.context))
    }

    pub(crate) fn retain_conclusions(
        &mut self,
        conclusions: Vec<aevia_rssn::deduction::CheckedLemma>,
    ) {
        if conclusions.is_empty() {
            return;
        }
        let context = Arc::make_mut(&mut self.context);
        for conclusion in conclusions {
            context.retain_lemma(conclusion);
        }
    }

    pub(crate) fn source_conditions(&self) -> &[Term] {
        &self.conditions
    }

    #[cfg(feature = "jit")]
    pub(crate) fn retain_float_return(
        &mut self,
        bits: u64,
        predicate: aevia_rssn::contract::ContractPredicate,
    ) {
        let returns = Arc::make_mut(&mut self.float_returns);
        if returns
            .iter()
            .any(|(known_bits, known)| *known_bits == bits && known == &predicate)
        {
            return;
        }
        if returns.len() == 16 {
            returns.remove(0);
        }
        returns.push((bits, predicate));
    }

    #[cfg(feature = "jit")]
    pub(crate) fn specialize_native_call(
        &self,
        args: &[Value],
        declaration: Option<&aevia_rssn::contract::OperatorContract>,
    ) -> Option<aevia_rssn::contract::OperatorContract> {
        if self.float_returns.is_empty() {
            return None;
        }
        let mut guards = Vec::new();
        for (index, value) in args.iter().enumerate() {
            let Some(bits) = crate::call_contract::native_float_bits(value) else {
                continue;
            };
            let Some(index) = u16::try_from(index).ok() else {
                break;
            };
            for entry in self.float_returns.iter().filter(|entry| entry.0 == bits) {
                guards.extend(crate::call_contract::native_result_guard(
                    &entry.1,
                    &aevia_rssn::contract::ContractTerm::Argument(index),
                ));
                if guards.len() == 16 {
                    break;
                }
            }
            if guards.len() == 16 {
                break;
            }
        }
        if guards.is_empty() {
            return None;
        }
        let mut contract = declaration.cloned().unwrap_or_default();
        contract.requires.extend(guards);
        Some(contract)
    }

    pub(crate) fn with_real_coordinate(
        &self,
        variable: &str,
    ) -> Self {
        Self {
            context: Arc::new(self.context.as_ref().clone().with_real(variable)),
            conditions: self.conditions.clone(),
            #[cfg(feature = "jit")]
            float_returns: Arc::clone(&self.float_returns),
        }
    }

    pub(crate) fn child(
        &self,
        proposition: &PropValue,
        condition: Term,
        positive: bool,
    ) -> Result<Option<Self>, EvalError> {
        let Some(mut premise) = judgment(proposition) else {
            return Ok(None);
        };
        if !positive {
            premise = premise.negate();
        }
        let origin = PremiseOrigin::Lexical(self.conditions.len() as u64);
        let context = self
            .context
            .as_ref()
            .clone()
            .assuming_predicate_from(premise, origin);
        if context.contradiction().is_some() {
            return Err(EvalError::new(
                "E0804",
                "the assumption contradicts this scope",
            ));
        }
        let mut conditions = self.conditions.clone();
        let condition = if positive {
            condition
        } else {
            Term::fun(Fun::Other("not"), vec![condition])
        };
        conditions.push(condition);
        Ok(Some(Self {
            context: Arc::new(context),
            conditions,
            #[cfg(feature = "jit")]
            float_returns: Arc::clone(&self.float_returns),
        }))
    }

    pub(crate) fn carry_conditions(
        &self,
        candidate: Term,
        original: Term,
        support: Option<&aevia_rssn::EqualitySupport>,
    ) -> Term {
        if candidate == original {
            return original;
        }
        let guards = support
            .and_then(|support| self.guards_from_support(support))
            .unwrap_or_else(|| self.conditions.clone());
        let Some(condition) = guards
            .into_iter()
            .reduce(|left, right| Term::fun(Fun::Other("and"), vec![left, right]))
        else {
            return candidate;
        };
        Term::fun(Fun::Guarded, vec![condition, candidate, original])
    }

    fn guards_from_support(
        &self,
        support: &aevia_rssn::EqualitySupport,
    ) -> Option<Vec<Term>> {
        let mut guards = Vec::new();
        for used in support.premises.uses() {
            let PremiseOrigin::Lexical(origin) = used.origin() else {
                return None;
            };
            let original = self.conditions.get(usize::try_from(origin).ok()?)?;
            let guard = project_guard(original, used.requirement(), &mut 256, 64)
                .unwrap_or_else(|| original.clone());
            if !guards.contains(&guard) {
                guards.push(guard);
            }
        }
        for used in support.premises.domain_uses() {
            let PremiseOrigin::Lexical(origin) = used.origin() else {
                return None;
            };
            let original = self.conditions.get(usize::try_from(origin).ok()?)?;
            let requirement = Predicate::Domain(used.claim().clone());
            let guard = project_guard(original, &requirement, &mut 256, 64)
                .unwrap_or_else(|| original.clone());
            if !guards.contains(&guard) {
                guards.push(guard);
            }
        }
        for name in &support.real_inputs {
            let subject = Term::Sym(name.to_string());
            let real = domain_guard(ScalarDomain::Real, subject.clone());
            let integer = domain_guard(ScalarDomain::Integer, subject);
            if !guards.contains(&real) && !guards.contains(&integer) {
                guards.push(real);
            }
        }
        Some(guards)
    }
}

fn project_guard(
    original: &Term,
    requirement: &Predicate,
    fuel: &mut usize,
    depth: usize,
) -> Option<Term> {
    *fuel = fuel.checked_sub(1)?;
    let remaining = depth.checked_sub(1)?;
    let predicate = kernel_predicate(original)?;
    if &predicate == requirement {
        return Some(original.clone());
    }
    if let Predicate::And(a, b) = requirement {
        let a = project_guard(original, a, fuel, remaining)?;
        let b = project_guard(original, b, fuel, remaining)?;
        return Some(Term::fun(Fun::Other("and"), vec![a, b]));
    }
    let Term::Fun(Fun::Other("and"), terms) = original else {
        return None;
    };
    terms
        .iter()
        .find_map(|term| project_guard(term, requirement, fuel, remaining))
}

fn kernel_predicate(term: &Term) -> Option<Predicate> {
    let aevia_rssn::Val::Term(term) = crate::kernel::term_val(term).ok()? else {
        return None;
    };
    aevia_rssn::kernel().exact_predicate(term)
}

fn domain_guard(
    domain: ScalarDomain,
    subject: Term,
) -> Term {
    let name = match domain {
        | ScalarDomain::Real => "assumption_real",
        | ScalarDomain::Integer => "assumption_integer",
        | ScalarDomain::NonZero => "assumption_scalar_nonzero",
    };
    Term::fun(Fun::Other(name), vec![subject])
}

/// A plain Bool can leave a scope. Only unconditional proofs may make a
/// symbolic comparison return one in the normal interpreter.
pub(crate) fn decide_unconditionally(proposition: &PropValue) -> Option<bool> {
    let goal = judgment(proposition)?;
    match Context::default().decide_predicate(&goal) {
        | Decision::Proven(_) => Some(true),
        | Decision::Refuted(_) => Some(false),
        | Decision::Inconsistent(_) | Decision::Unknown => None,
    }
}

pub(crate) fn judgment(proposition: &PropValue) -> Option<Predicate> {
    fn lower_predicate(
        proposition: &PropValue,
        fuel: &mut usize,
    ) -> Option<Predicate> {
        *fuel = fuel.checked_sub(1)?;
        match &proposition.proposition {
            | Proposition::Comparison(comparison) => {
                let (relation, _) = comparison_form(comparison.op)?;
                Some(
                    Comparison::new(
                        form_of_value(&comparison.left)?,
                        relation,
                        &form_of_value(&comparison.right)?,
                    )
                    .into(),
                )
            },
            | Proposition::Domain(domain, subject) => {
                kernel_predicate(&domain_guard(*domain, subject.as_ref().clone()))
            },
            | Proposition::Analytic(analytic) => Some(Predicate::Analytic(analytic.clone())),
            | Proposition::Not(inner) => Some(lower_predicate(inner, fuel)?.negate()),
            | Proposition::And(left, right) => {
                Some(lower_predicate(left, fuel)?.and(lower_predicate(right, fuel)?))
            },
            | Proposition::Or(left, right) => {
                Some(lower_predicate(left, fuel)?.or(lower_predicate(right, fuel)?))
            },
            | Proposition::Opaque => None,
        }
    }
    lower_predicate(proposition, &mut 192)
}

const fn comparison_form(op: BinOp) -> Option<(Relation, &'static str)> {
    Some(match op {
        | BinOp::Eq => (Relation::Eq, "eq"),
        | BinOp::Ne => (Relation::Ne, "ne"),
        | BinOp::Lt => (Relation::Lt, "lt"),
        | BinOp::Le => (Relation::Le, "le"),
        | BinOp::Gt => (Relation::Gt, "gt"),
        | BinOp::Ge => (Relation::Ge, "ge"),
        | _ => return None,
    })
}

/// Keep the original proposition in a symbolic result. A condition can be
/// represented here even when the proof theory declines one of its atoms.
pub(crate) fn guard_term(proposition: &PropValue) -> Result<Term, EvalError> {
    fn lower_guard(
        proposition: &PropValue,
        fuel: &mut usize,
    ) -> Result<Term, EvalError> {
        *fuel = fuel
            .checked_sub(1)
            .ok_or_else(|| EvalError::new("E1001", "the symbolic condition is too large"))?;
        let unsupported = || EvalError::new("E1001", "this proposition has no symbolic condition");
        match &proposition.proposition {
            | Proposition::Comparison(comparison) => {
                let (_, name) = comparison_form(comparison.op).ok_or_else(unsupported)?;
                Ok(Term::fun(
                    Fun::Other(name),
                    vec![
                        value_to_term(&comparison.left)?,
                        value_to_term(&comparison.right)?,
                    ],
                ))
            },
            | Proposition::Domain(domain, subject) => {
                Ok(domain_guard(*domain, subject.as_ref().clone()))
            },
            | Proposition::Analytic(analytic) => Ok(analytic_guard(analytic)),
            | Proposition::Not(inner) => {
                Ok(Term::fun(
                    Fun::Other("not"),
                    vec![lower_guard(inner, fuel)?],
                ))
            },
            | Proposition::And(left, right) | Proposition::Or(left, right) => {
                let name = if matches!(&proposition.proposition, Proposition::And(..)) {
                    "and"
                } else {
                    "or"
                };
                Ok(Term::fun(
                    Fun::Other(name),
                    vec![lower_guard(left, fuel)?, lower_guard(right, fuel)?],
                ))
            },
            | Proposition::Opaque => Err(unsupported()),
        }
    }
    lower_guard(proposition, &mut 192)
}

#[cfg_attr(
    not(test),
    expect(
        clippy::single_call_fn,
        reason = "encodes analytic propositions as structural kernel conditions"
    )
)]
fn analytic_guard(analytic: &AnalyticPredicate) -> Term {
    let subject = Term::Sym(analytic.function().to_owned());
    match analytic {
        | AnalyticPredicate::C1Binary(_) => Term::fun(Fun::Other("assumption_c1"), vec![subject]),
        | AnalyticPredicate::ContinuousBinary(_) => {
            Term::fun(Fun::Other("assumption_continuous"), vec![subject])
        },
        | AnalyticPredicate::MeasurableBinary(_) => {
            Term::fun(Fun::Other("assumption_measurable"), vec![subject])
        },
        | AnalyticPredicate::NonnegativeBinary(_) => {
            Term::fun(Fun::Other("assumption_nonnegative"), vec![subject])
        },
        | AnalyticPredicate::AbsolutelyIntegrableBinary(_) => {
            Term::fun(
                Fun::Other("assumption_absolutely_integrable"),
                vec![subject],
            )
        },
        | AnalyticPredicate::Measure(contract) => {
            use aevia_rssn::deduction::MeasureContract;
            match contract {
                | MeasureContract::SigmaFiniteBorel(_) => {
                    Term::fun(Fun::Other("assumption_measure_sigma_finite"), vec![subject])
                },
                | MeasureContract::MassAtMost { bound, .. } => {
                    Term::fun(
                        Fun::Other("assumption_measure_mass_at_most"),
                        vec![subject, Term::Num(bound.clone())],
                    )
                },
                | MeasureContract::LebesgueDominated { density, .. } => {
                    Term::fun(
                        Fun::Other("assumption_measure_lebesgue_dominated"),
                        vec![subject, Term::Num(density.clone())],
                    )
                },
            }
        },
        | AnalyticPredicate::GeometricMajorant(bound) => {
            let (_, first, lower, upper, coefficient, ratio) = bound.components();
            Term::fun(
                Fun::Other("assumption_geometric"),
                vec![
                    subject,
                    Term::Num(Rational::from_integer(first.clone())),
                    Term::Num(lower.clone()),
                    Term::Num(upper.clone()),
                    Term::Num(coefficient.clone()),
                    Term::Num(ratio.clone()),
                ],
            )
        },
    }
}

pub(super) fn form_of_value(value: &Value) -> Option<RealForm> {
    let Value::Num(number) = value else {
        return None;
    };
    if let NumKind::Sym(term) = &number.kind {
        lower(term, &mut 128)
    } else {
        Some(RealForm::constant(number.to_rational()?))
    }
}

fn lower(
    term: &Term,
    fuel: &mut usize,
) -> Option<RealForm> {
    *fuel = fuel.checked_sub(1)?;
    match term {
        | Term::Num(value) => Some(RealForm::constant(value.clone())),
        | Term::Sym(name) if name != "oo" => Some(RealForm::symbol(name.as_str())),
        | Term::Add(items) => {
            let mut sum = RealForm::default();
            for item in items {
                sum = sum.add(&lower(item, fuel)?);
            }
            Some(sum)
        },
        | Term::Mul(items) => {
            let mut product = RealForm::constant(Rational::one());
            for item in items {
                product = product.multiply(lower(item, fuel)?)?;
            }
            Some(product)
        },
        | Term::Pow(base, exponent) if exponent.is_integer() && *exponent.numer() == 2.into() => {
            Some(lower(base, fuel)?.square())
        },
        | Term::Foreign { sym, .. } => aevia_rssn::kernel().exact_real_form(*sym),
        | Term::Sym(_) | Term::Pow(..) | Term::Fun(..) => None,
    }
}

/// Interpret an exact-real guard at binary64 bindings without rounding its
/// intermediate expressions into machine arithmetic.
pub(crate) fn condition_value(
    term: &Term,
    bindings: &HashMap<String, f64>,
) -> Option<bool> {
    if let Term::Num(number) = term {
        return Some(!number.is_zero());
    }
    let aevia_rssn::Val::Term(sym) = crate::kernel::term_val(term).ok()? else {
        return None;
    };
    let bindings: Vec<_> = bindings
        .iter()
        .map(|(name, value)| (name.as_str(), *value))
        .collect();
    aevia_rssn::kernel().eval_exact_predicate(sym, &bindings)
}

/// Explain the strongest supported interchange for a formal calculus term.
pub(crate) fn explain_interchange(
    term: &Term,
    scope: &Scope,
) -> Result<Option<String>, EvalError> {
    use crate::kernel::clean_internal_names as spelling;
    use crate::kernel::error;
    use aevia_rssn::Val;
    use aevia_rssn::deduction::ComposedInterchangeDecision as Composed;
    use aevia_rssn::deduction::ComposedInterchangeRequirement;
    use aevia_rssn::deduction::GeometricSeriesInterchangeDecision as Geometric;
    use aevia_rssn::deduction::GeometricSeriesInterchangeRequirement;
    use aevia_rssn::deduction::IntegralInterchangeDecision as Derivative;
    use aevia_rssn::deduction::InterchangeRequirement;
    use aevia_rssn::deduction::ProductIntegralTheorem;
    use aevia_rssn::deduction::ProductInterchangeDecision as Product;
    use aevia_rssn::deduction::RectangularInterchangeDecision as Rectangle;
    use aevia_rssn::deduction::SeriesInterchangeDecision as Series;
    use aevia_rssn::deduction::SeriesInterchangeRequirement;

    let Val::Term(mut request) = crate::kernel::term_val(term)? else {
        return Ok(None);
    };
    let kernel = aevia_rssn::kernel();
    let mut context = scope.context().cloned().unwrap_or_default();
    let (mut operator, mut arguments) = kernel
        .structure(request)
        .map_err(|failure| error(&failure))?;
    if operator == "evaluate_at"
        && let [body, variable, point] = arguments.as_slice()
    {
        if let (Some(variable), Some(point)) = (
            kernel.exact_real_form(*variable),
            kernel.exact_real_form(*point),
        ) {
            context = context.assuming(Comparison::new(variable, Relation::Eq, &point));
        }
        request = *body;
        (operator, arguments) = kernel
            .structure(request)
            .map_err(|failure| error(&failure))?;
    }
    let verified = || Some("Verified under the current assumptions".to_owned());
    let conclusion = match operator.as_str() {
        | "diff" => {
            if let [_, variable] = arguments.as_slice() {
                context = context.with_real(kernel.text(*variable));
            }
            let named = kernel
                .explain_integral_interchange(request, &context)
                .map_err(|failure| error(&failure))?;
            let composed = kernel
                .explain_composed_interchange(request, &context)
                .map_err(|failure| error(&failure))?;
            match (named, composed) {
                | (Derivative::Proven(_), _) | (_, Composed::Proven(_)) => verified(),
                | (Derivative::Missing(needs), _) => Some(needs.into_iter().map(|need| match need {
                    | InterchangeRequirement::DistinctVariables => "Use distinct differentiation and integration variables".to_owned(),
                    | InterchangeRequirement::ContinuouslyDifferentiable(function) => format!("Declare c1({})", spelling(&function)),
                    | InterchangeRequirement::RealScalar(name) => format!("Establish that {} is a finite real", spelling(&name)),
                    | InterchangeRequirement::FixedBounds => "The integration bounds must be independent of the differentiation variable".to_owned(),
                }).collect::<Vec<_>>().join("\n")),
                | (_, Composed::Missing(need)) => Some(match need {
                    | ComposedInterchangeRequirement::RealScalar(name) => format!("Establish that {} is a finite real", spelling(&name)),
                    | ComposedInterchangeRequirement::FixedBounds => "The integration bounds must be independent of the differentiation variable".to_owned(),
                    | ComposedInterchangeRequirement::Integrand(need) => regularity_explanation(need),
                }),
                | (Derivative::UnsupportedBounds, _) => Some("Use finite exact-real integration bounds".to_owned()),
                | _ => None,
            }
        },
        | "defint" => {
            let named = kernel
                .explain_series_interchange(request, &context)
                .map_err(|failure| error(&failure))?;
            let geometric = kernel
                .explain_geometric_series_interchange(request, &context)
                .map_err(|failure| error(&failure))?;
            match (named, geometric) {
                | (Series::Proven(_), _) | (_, Geometric::Proven(_)) => verified(),
                | (Series::Missing(needs), _) => Some(needs.into_iter().map(|need| match need {
                    | SeriesInterchangeRequirement::DistinctVariables => "Use distinct summation and integration variables".to_owned(),
                    | SeriesInterchangeRequirement::BoundsIndependentOfIndex => "The integration bounds must be independent of the summation index".to_owned(),
                    | SeriesInterchangeRequirement::ContinuousBinary(function) => format!("Declare continuous({})", spelling(&function)),
                    | SeriesInterchangeRequirement::RealScalar(name) => format!("Establish that {} is a finite real", spelling(&name)),
                    | SeriesInterchangeRequirement::GeometricMajorant { function, first } => format!("Declare a geometric_majorant for {} starting at index {first} or earlier", spelling(&function)),
                    | SeriesInterchangeRequirement::CoveredInterval => "Place both integration bounds inside the majorant interval".to_owned(),
                }).collect::<Vec<_>>().join("\n")),
                | (_, Geometric::Missing(need)) => Some(match need {
                    | GeometricSeriesInterchangeRequirement::RealScalar(name) => format!("Establish that {} is a finite real", spelling(&name)),
                    | GeometricSeriesInterchangeRequirement::Ratio(bound) => format!("Establish the geometric ratio bound {bound}"),
                    | GeometricSeriesInterchangeRequirement::Amplitude(need) => regularity_explanation(need),
                }),
                | (Series::UnsupportedBounds, _) => Some("Use finite exact-real integration bounds".to_owned()),
                | _ => match kernel.explain_rectangular_interchange(request, &context)
                    .map_err(|failure| error(&failure))? {
                    | Rectangle::Proven(_) => verified(),
                    | Rectangle::Missing(need) => Some(regularity_explanation(need)),
                    | Rectangle::DependentBounds => Some("The inner bounds must be independent of the outer integration variable".to_owned()),
                    | Rectangle::UnsupportedBounds => Some("Use finite exact-real integration bounds".to_owned()),
                    | Rectangle::UnsupportedForm => None,
                },
            }
        },
        | op if crate::builtins::measure::is_joint_request(op) => {
            let decision = kernel
                .explain_disintegrated_integral(request, &context)
                .map_err(|failure| error(&failure))?;
            Some(crate::builtins::measure::explain_joint(&decision))
        },
        | "measure_integral" => {
            use aevia_rssn::deduction::MeasureIntegralDecision;
            match kernel
                .explain_measure_integral(request, &context)
                .map_err(|failure| error(&failure))?
            {
                | MeasureIntegralDecision::Proven(proof) => {
                    Some(match proof.theorem() {
                        | ProductIntegralTheorem::Tonelli => {
                            "Verified by Tonelli on the restricted product".to_owned()
                        },
                        | ProductIntegralTheorem::Fubini => {
                            "Verified by absolute integrability on the restricted product (Fubini)"
                                .to_owned()
                        },
                    })
                },
                | MeasureIntegralDecision::Unknown(reason) => {
                    Some(crate::builtins::measure::explain_unknown(&reason))
                },
            }
        },
        | "lebesgue_integral" | "counting_integral" => {
            match kernel
                .explain_product_interchange(request, &context)
                .map_err(|failure| error(&failure))?
            {
                | Product::Proven(proof) => {
                    Some(
                        match proof.theorem() {
                            | ProductIntegralTheorem::Tonelli => {
                                "Verified by Tonelli in the extended-real model"
                            },
                            | ProductIntegralTheorem::Fubini => {
                                "Verified by absolute integrability (Fubini)"
                            },
                        }
                        .to_owned(),
                    )
                },
                | Product::MissingMeasurability(reason) => Some(regularity_explanation(reason)),
                | Product::MissingIntegrability { bounded, .. } => {
                    Some(bounded.map_or_else(
                        || "Establish a nonnegative integrand or absolute integrability".to_owned(),
                        regularity_explanation,
                    ))
                },
                | Product::DependentBounds => {
                    Some("Use independent factors of the product measure".to_owned())
                },
                | Product::UnsupportedBounds => {
                    Some(
                        "Use exact interval endpoints or an infinity in the appropriate direction"
                            .to_owned(),
                    )
                },
                | Product::UnsupportedForm => None,
            }
        },
        | _ => None,
    };
    Ok(conclusion)
}

pub(crate) fn explain_convergence(
    term: &Term,
    scope: &Scope,
) -> Result<Option<String>, EvalError> {
    use aevia_rssn::deduction::ConvergenceConclusion as Conclusion;
    use aevia_rssn::deduction::ConvergenceDecision as Decision;
    use aevia_rssn::deduction::ConvergenceUnknown as Unknown;
    let aevia_rssn::Val::Term(request) = crate::kernel::term_val(term)? else {
        return Ok(None);
    };
    let context = scope.context().cloned().unwrap_or_default();
    let decision = aevia_rssn::kernel()
        .explain_convergence(request, &context)
        .map_err(|failure| crate::kernel::error(&failure))?;
    Ok(match decision {
        | Decision::Proven(proof) => {
            Some(
                match proof.conclusion() {
                    | Conclusion::Absolute => "Absolute convergence verified",
                    | Conclusion::NotAbsolute => "Absolute divergence verified",
                    | Conclusion::Conditional => "Conditional convergence verified",
                    | Conclusion::Convergent => "Ordinary convergence verified",
                    | Conclusion::Divergent => "Divergence verified",
                }
                .to_owned(),
            )
        },
        | Decision::Unknown(Unknown::UnsupportedForm) => None,
        | Decision::Unknown(Unknown::UnsupportedBounds) => {
            Some("Use exact interval endpoints for the tail comparison".to_owned())
        },
        | Decision::Unknown(Unknown::RealScalar(name)) => {
            Some(regularity_explanation(
                aevia_rssn::deduction::RegularityRequirement::RealScalar(name),
            ))
        },
        | Decision::Unknown(Unknown::Core(need)) => Some(regularity_explanation(need)),
        | Decision::Unknown(Unknown::TailComparison) => {
            Some("Convergence remains undecided by the available tail comparisons".to_owned())
        },
    })
}

fn regularity_explanation(need: aevia_rssn::deduction::RegularityRequirement) -> String {
    use crate::kernel::clean_internal_names as spelling;
    use aevia_rssn::deduction::Regularity;
    use aevia_rssn::deduction::RegularityRequirement as Need;

    match need {
        | Need::RealScalar(name) => format!("Establish that {} is a finite real", spelling(&name)),
        | Need::BinaryFunction(name, Regularity::C1) => format!("Declare c1({})", spelling(&name)),
        | Need::BinaryFunction(name, Regularity::Measurable | Regularity::Defined) => {
            format!("Declare measurable({})", spelling(&name))
        },
        | Need::BinaryFunction(name, _) => format!("Declare continuous({})", spelling(&name)),
        | Need::SideCondition(bound) => {
            format!("Establish {bound} throughout the domain of the interchange")
        },
        | Need::UnsupportedSideCondition(operator) => {
            format!("Establish the domain of {operator:?} throughout the interchange")
        },
        | Need::UnboundedCoordinate(index) => {
            format!("Establish a uniform bound as coordinate {index} varies")
        },
        | Need::UnsupportedExpression => {
            "The integrand is outside the supported regularity rules".to_owned()
        },
        | Need::Nonnegative => "Establish nonnegativity over the product domain".to_owned(),
        | Need::DiscontinuousStep => "Establish continuity across the step".to_owned(),
    }
}
