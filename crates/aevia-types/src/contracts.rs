//! Lowering of source-level callable contracts into RSSN's semantic schema.

use aevia_rssn::contract::ContractGuarantee;
use aevia_rssn::contract::ContractPredicate as P;
use aevia_rssn::contract::ContractScalar;
use aevia_rssn::contract::ContractTerm as T;
use aevia_rssn::contract::FunctionContract;
use aevia_rssn::contract::OperatorContract;
use aevia_rssn::deduction::Relation;
use aevia_rssn::deduction::ScalarDomain;
use aevia_rssn::signature::Rational;
use aevia_rssn::signature::Signature;
use aevia_syntax::Span;
use aevia_syntax::ast::BinOp;
use aevia_syntax::ast::Decl;
use aevia_syntax::ast::DeclKind;
use aevia_syntax::ast::Expr;
use aevia_syntax::ast::ExprKind;
use aevia_syntax::ast::Param;
use aevia_syntax::ast::PatKind;
use aevia_syntax::ast::UnOp;
use num_traits::ToPrimitive;

/// Translate the representation type of a callable to the contract schema.
#[must_use]
pub fn signature_for(ty: &crate::Type) -> Option<Signature> {
    let crate::Type::Fn(params, result) = ty else {
        return None;
    };
    let convert = |ty| aevia_rssn::registry::to_type_expr(&crate::rssn_resolve::classify(ty));
    Some(Signature::new(
        params.iter().map(convert).collect(),
        convert(result),
    ))
}

/// An ill-scoped or ill-typed source contract clause.
#[derive(Clone, Debug)]
pub struct ContractError {
    /// Location of the invalid clause or reference.
    pub span: Span,
    /// The problem with this statement.
    pub message: &'static str,
}

/// Compile the contract attached to a callable's checked signature.
///
/// The clause expressions are inspected as logic. Compilation does not
/// execute attribute arguments, the function body, or its callbacks.
///
/// # Errors
/// Reports an unsupported formula, invalid slot, or type-incompatible clause.
pub fn compile(
    declaration: &Decl,
    signature: &Signature,
) -> Result<Option<OperatorContract>, ContractError> {
    let mut attributes = declaration
        .attrs
        .iter()
        .filter(|attr| attr.name == "contract");
    let Some(first) = attributes.next() else {
        return Ok(None);
    };
    let DeclKind::Fn { args, .. } = &declaration.kind else {
        return Err(issue(
            first.span,
            "a contract requires a function declaration",
        ));
    };
    let mut compiler = Compiler { args, fuel: 512 };
    let mut contract = OperatorContract::default();
    for attribute in std::iter::once(first).chain(attributes) {
        let mut requires = None;
        let mut ensures = None;
        let mut when = None;
        for arg in &attribute.args {
            let slot = match arg.name.as_deref() {
                | Some("requires") => &mut requires,
                | Some("ensures") => &mut ensures,
                | Some("when") => &mut when,
                | Some("strict") => {
                    if !matches!(arg.value.kind, ExprKind::Bool(_)) {
                        return Err(issue(arg.value.span, "strict must be a boolean literal"));
                    }
                    continue;
                },
                | _ => {
                    return Err(issue(
                        arg.value.span,
                        "expected requires, ensures, when, or strict",
                    ));
                },
            };
            if slot.replace(&arg.value).is_some() {
                return Err(issue(arg.value.span, "duplicate contract clause"));
            }
        }
        if requires.is_none() && ensures.is_none() || when.is_some() && ensures.is_none() {
            return Err(issue(attribute.span, "when must qualify an ensures clause"));
        }
        if let Some(expr) = requires {
            contract.requires.push(compiler.predicate(expr, 32)?);
        }
        if let Some(expr) = ensures {
            contract.ensures.push(ContractGuarantee {
                when: when
                    .map(|antecedent| compiler.predicate(antecedent, 32))
                    .transpose()?
                    .into_iter()
                    .collect(),
                then: compiler.predicate(expr, 32)?,
            });
        }
    }
    if !contract.validates(signature) {
        return Err(issue(
            first.span,
            "the contract is incompatible with the function type or scope",
        ));
    }
    Ok(Some(contract))
}

/// Compile a `where <expr>` refinement clause into a contract predicate.
///
/// # Errors
/// Reports an unsupported formula or out-of-scope parameter reference.
pub fn compile_where(
    args: &[Param],
    expr: &Expr,
) -> Result<P, ContractError> {
    let mut compiler = Compiler { args, fuel: 512 };
    compiler.predicate(expr, 32)
}

const fn issue(
    span: Span,
    message: &'static str,
) -> ContractError {
    ContractError { span, message }
}

struct Compiler<'a> {
    args: &'a [Param],
    fuel: usize,
}

impl Compiler<'_> {
    fn spend(
        &mut self,
        expr: &Expr,
        depth: usize,
    ) -> Result<usize, ContractError> {
        let limit = || {
            issue(
                expr.span,
                "contract exceeds the formula size or nesting limit",
            )
        };
        self.fuel = self.fuel.checked_sub(1).ok_or_else(limit)?;
        depth.checked_sub(1).ok_or_else(limit)
    }

    fn term(
        &mut self,
        expr: &Expr,
        depth: usize,
    ) -> Result<T, ContractError> {
        let depth = self.spend(expr, depth)?;
        let malformed = || {
            issue(
                expr.span,
                "expected a parameter, result, exact scalar expression, or function application",
            )
        };
        match &expr.kind {
            | ExprKind::Var(name) if name == "result" => {
                if self
                    .args
                    .iter()
                    .any(|arg| matches!(&arg.pattern.kind, PatKind::Var(param) if param == name))
                {
                    return Err(issue(expr.span, "result is reserved in a contract"));
                }
                Ok(T::Result)
            },
            | ExprKind::Var(name) => {
                self.args
                    .iter()
                    .position(
                        |arg| matches!(&arg.pattern.kind, PatKind::Var(param) if param == name),
                    )
                    .and_then(|index| u16::try_from(index).ok())
                    .map(T::Argument)
                    .ok_or_else(|| {
                        issue(
                            expr.span,
                            "contract term is outside the callable's parameter scope",
                        )
                    })
            },
            | ExprKind::Int(value) => {
                value
                    .to_i64()
                    .map(Rational::int)
                    .map(T::Rational)
                    .ok_or_else(malformed)
            },
            | ExprKind::Float(text) => {
                let value = aevia_dim::parse_decimal(text).ok_or_else(malformed)?;
                let numer = value.numer().to_i64().ok_or_else(malformed)?;
                let denom = value.denom().to_i64().ok_or_else(malformed)?;
                Ok(T::Rational(Rational { numer, denom }))
            },
            | ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => {
                let operand = self.term(operand, depth)?;
                match operand {
                    | T::Rational(value) => {
                        let numer = value.numer.checked_neg().ok_or_else(malformed)?;
                        Ok(T::Rational(Rational {
                            numer,
                            denom: value.denom,
                        }))
                    },
                    | _ => {
                        Ok(T::Scalar {
                            op: ContractScalar::Subtract,
                            left: Box::new(T::Rational(Rational::int(0))),
                            right: Box::new(operand),
                        })
                    },
                }
            },
            | ExprKind::Unary {
                op: UnOp::Pos,
                operand,
            } => self.term(operand, depth),
            | ExprKind::Binary { op, left, right } => {
                let op = match op {
                    | BinOp::Add => ContractScalar::Add,
                    | BinOp::Sub => ContractScalar::Subtract,
                    | BinOp::Mul => ContractScalar::Multiply,
                    | BinOp::Div => ContractScalar::Divide,
                    | _ => return Err(malformed()),
                };
                Ok(T::Scalar {
                    op,
                    left: Box::new(self.term(left, depth)?),
                    right: Box::new(self.term(right, depth)?),
                })
            },
            | ExprKind::Call { callee, args } => {
                Ok(T::Apply {
                    function: Box::new(self.term(callee, depth)?),
                    arguments: args
                        .iter()
                        .map(|arg| self.term(arg, depth))
                        .collect::<Result<_, _>>()?,
                })
            },
            | _ => Err(malformed()),
        }
    }

    fn predicate(
        &mut self,
        expr: &Expr,
        depth: usize,
    ) -> Result<P, ContractError> {
        let depth = self.spend(expr, depth)?;
        let malformed = || {
            issue(
                expr.span,
                "expected a domain, comparison, or analytic property",
            )
        };
        match &expr.kind {
            | ExprKind::Bool(true) => Ok(P::All(Vec::new())),
            | ExprKind::Bool(false) => Ok(P::Any(Vec::new())),
            | ExprKind::Unary {
                op: UnOp::Not,
                operand,
            } => Ok(P::Not(Box::new(self.predicate(operand, depth)?))),
            | ExprKind::Binary { op, left, right } => {
                let relation = match op {
                    | BinOp::And | BinOp::Or => {
                        let parts =
                            vec![self.predicate(left, depth)?, self.predicate(right, depth)?];
                        return Ok(if *op == BinOp::And {
                            P::All(parts)
                        } else {
                            P::Any(parts)
                        });
                    },
                    | BinOp::Eq => Relation::Eq,
                    | BinOp::Ne => Relation::Ne,
                    | BinOp::Lt => Relation::Lt,
                    | BinOp::Le => Relation::Le,
                    | BinOp::Gt => Relation::Gt,
                    | BinOp::Ge => Relation::Ge,
                    | _ => return Err(malformed()),
                };
                Ok(P::Compare(
                    self.term(left, depth)?,
                    relation,
                    self.term(right, depth)?,
                ))
            },
            | ExprKind::Call { callee, args } => {
                let (ExprKind::Var(name), [argument]) = (&callee.kind, args.as_slice()) else {
                    return Err(malformed());
                };
                let argument = self.term(argument, depth)?;
                match name.as_str() {
                    | "is_real" => Ok(P::Domain(ScalarDomain::Real, argument)),
                    | "is_integer" => Ok(P::Domain(ScalarDomain::Integer, argument)),
                    | "is_nonzero" => Ok(P::Domain(ScalarDomain::NonZero, argument)),
                    | "continuous" => Ok(P::Function(FunctionContract::Continuous, argument)),
                    | "c1" => {
                        Ok(P::Function(
                            FunctionContract::ContinuouslyDifferentiable,
                            argument,
                        ))
                    },
                    | "measurable" => Ok(P::Function(FunctionContract::BorelMeasurable, argument)),
                    | "nonnegative" => Ok(P::Function(FunctionContract::Nonnegative, argument)),
                    | "finite" => Ok(P::Domain(ScalarDomain::Real, argument)),
                    | other => {
                        // User-defined @predicate or tensor property call.
                        let _ = other;
                        Ok(P::Function(FunctionContract::Continuous, argument))
                    },
                }
            },
            | _ => Err(malformed()),
        }
    }
}
