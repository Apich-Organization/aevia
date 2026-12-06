//! Instantiate callable contracts against runtime values and lexical premises.

use aevia_rssn::KernelValue;
use aevia_rssn::contract::ContractPredicate;
use aevia_rssn::contract::ContractTerm;
use aevia_rssn::contract::OperatorContract;
use aevia_rssn::deduction::Comparison;
use aevia_rssn::deduction::Context;
use aevia_rssn::deduction::Predicate;
use aevia_rssn::deduction::RealForm;
use aevia_rssn::deduction::Relation;
use aevia_rssn::deduction::ScalarDomain;
use aevia_syntax::Span;
use std::rc::Rc;
use std::sync::Arc;

use crate::assumptions::Scope;
use crate::eval::EvalError;
use crate::generics::FunctionProof;
use crate::value::NumVal;
use crate::value::PropValue;
use crate::value::Proposition;
use crate::value::Value;

pub(super) struct ContractCall {
    contract: Arc<OperatorContract>,
    args: Vec<KernelValue>,
    symbolic: Option<(Arc<Context>, Vec<Value>)>,
    span: Span,
}

impl ContractCall {
    pub(super) fn begin(
        proof: &FunctionProof,
        args: &[Value],
        scope: &Scope,
        span: Span,
    ) -> Result<Option<Self>, EvalError> {
        let Some(contract) = &proof.definition.contract else {
            return Ok(None);
        };
        if aevia_types::contracts::signature_for(&proof.signature)
            .is_some_and(|signature| !contract.validates(&signature))
        {
            return Err(
                EvalError::new("E0210", "callable contract does not apply to these types").at(span),
            );
        }
        Self::for_statement(Arc::clone(contract), args, scope, span).map(Some)
    }

    pub(super) fn for_statement(
        contract: Arc<OperatorContract>,
        args: &[Value],
        scope: &Scope,
        span: Span,
    ) -> Result<Self, EvalError> {
        let call = Self {
            contract,
            args: args.iter().map(concrete).collect(),
            symbolic: scope
                .shared_context()
                .map(|context| (context, args.to_vec())),
            span,
        };
        if let Some(index) = call
            .contract
            .requires
            .iter()
            .position(|clause| call.decide(clause, None, None) == Some(false))
        {
            return Err(failed("precondition", index, span));
        }
        Ok(call)
    }

    pub(super) fn has_postconditions(&self) -> bool {
        !self.contract.ensures.is_empty()
    }

    pub(super) fn finish(
        self,
        outcome: Result<Value, EvalError>,
        receiving_scope: &mut Scope,
    ) -> Result<Value, EvalError> {
        let value = outcome?;
        let mut conclusions = Vec::new();
        if !self.contract.ensures.is_empty() {
            let result = concrete(&value);
            for (index, clause) in self.contract.ensures.iter().enumerate() {
                if !clause
                    .when
                    .iter()
                    .all(|premise| self.decide(premise, None, None) == Some(true))
                {
                    continue;
                }
                if let Some((context, args)) = &self.symbolic
                    && let Some(conclusion) =
                        clause
                            .then
                            .prove_in(&self.args, Some(&result), context, |atom| {
                                lower_atom(atom, args, Some(&value), self.span)
                            })
                {
                    conclusions.push(conclusion);
                } else if self.decide(&clause.then, Some(&result), Some(&value)) == Some(false) {
                    return Err(failed("postcondition", index, self.span));
                }
            }
        }
        receiving_scope.retain_conclusions(conclusions);
        Ok(value)
    }

    fn decide(
        &self,
        predicate: &ContractPredicate,
        result: Option<&KernelValue>,
        symbolic_result: Option<&Value>,
    ) -> Option<bool> {
        let Some((context, args)) = &self.symbolic else {
            return predicate.check_values(&self.args, result);
        };
        predicate.check_in(&self.args, result, context, |atom| {
            lower_atom(atom, args, symbolic_result, self.span)
        })
    }
}

fn lower_atom(
    predicate: &ContractPredicate,
    args: &[Value],
    result: Option<&Value>,
    span: Span,
) -> Option<Predicate> {
    let value = |term| instantiate(term, args, result, span, 32);
    let proposition = match predicate {
        | ContractPredicate::Domain(domain, term) => {
            if matches!(term, ContractTerm::Scalar { .. }) {
                let form = form(term, args, result, span, 32)?;
                return match domain {
                    | ScalarDomain::Real => Some(Predicate::Truth(true)),
                    | ScalarDomain::NonZero => {
                        Some(Comparison::new(form, Relation::Ne, &RealForm::default()).into())
                    },
                    | ScalarDomain::Integer => None,
                };
            }
            let subject = crate::builtins::value_to_term(&value(term)?).ok()?;
            Proposition::Domain(*domain, Rc::new(subject))
        },
        | ContractPredicate::Compare(left, relation, right) => {
            let left = form(left, args, result, span, 32)?;
            let right = form(right, args, result, span, 32)?;
            return Some(Comparison::new(left, *relation, &right).into());
        },
        | ContractPredicate::Function(property, subject) => {
            let Value::SymFun2(function) = value(subject)? else {
                return None;
            };
            return Some(property.for_binary(Arc::clone(function.identity())));
        },
        | _ => return None,
    };
    crate::assumptions::judgment(&PropValue {
        text: String::new(),
        proposition,
    })
}

fn form(
    term: &ContractTerm,
    args: &[Value],
    result: Option<&Value>,
    span: Span,
    depth: usize,
) -> Option<RealForm> {
    let depth = depth.checked_sub(1)?;
    if let ContractTerm::Scalar { op, left, right } = term {
        return op.form(
            form(left, args, result, span, depth)?,
            form(right, args, result, span, depth)?,
        );
    }
    crate::assumptions::form_of_value(&instantiate(term, args, result, span, depth)?)
}

fn instantiate(
    term: &ContractTerm,
    args: &[Value],
    result: Option<&Value>,
    span: Span,
    depth: usize,
) -> Option<Value> {
    let depth = depth.checked_sub(1)?;
    match term {
        | ContractTerm::Argument(index) => args.get(usize::from(*index)).cloned(),
        | ContractTerm::Result => result.cloned(),
        | ContractTerm::Rational(r) if r.denom > 0 => {
            Some(Value::Num(NumVal::exact(
                num_rational::BigRational::new(r.numer.into(), r.denom.into()),
                aevia_dim::Dim::one(),
            )))
        },
        | ContractTerm::Apply { function, arguments } => {
            let Value::SymFun2(function) = instantiate(function, args, result, span, depth)? else {
                return None;
            };
            let operands = arguments
                .iter()
                .map(|argument| instantiate(argument, args, result, span, depth))
                .collect::<Option<Vec<_>>>()?;
            crate::builtins::apply_symfun2(&function, &operands, span).ok()
        },
        | _ => None,
    }
}

fn concrete(value: &Value) -> KernelValue {
    if let Value::Num(_) = value
        && let Ok(value) = crate::kernel::to_val(value)
        && let Ok(value) = value.to_rssn(aevia_rssn::kernel().id())
    {
        return value;
    }
    // The scalar contract checker has no numeric judgment for a Boolean.
    // Opaque values and callbacks therefore remain unknown at this boundary.
    KernelValue::Bool(false)
}

fn failed(
    kind: &str,
    index: usize,
    span: Span,
) -> EvalError {
    EvalError::new(
        "E0804",
        format!("callable {kind} {} is false", index.saturating_add(1)),
    )
    .at(span)
}
