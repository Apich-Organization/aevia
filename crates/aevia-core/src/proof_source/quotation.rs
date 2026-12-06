//! Elaborate Aevia quotations into typed RSSN proof terms without evaluation.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use aevia_rssn::deduction::Rational;
use aevia_rssn::deduction::higher_order::Goal;
use aevia_rssn::deduction::higher_order::Limits;
use aevia_rssn::deduction::higher_order::SearchResult;
use aevia_rssn::deduction::higher_order::Sort;
use aevia_rssn::deduction::higher_order::Term;
use aevia_rssn::deduction::higher_order::Theory;
use aevia_rssn::deduction::higher_order::prove;
use aevia_syntax::Diagnostics;
use aevia_syntax::Span;
use aevia_syntax::ast::BinOp;
use aevia_syntax::ast::Decl;
use aevia_syntax::ast::DeclKind;
use aevia_syntax::ast::DimAst;
use aevia_syntax::ast::Expr;
use aevia_syntax::ast::ExprKind;
use aevia_syntax::ast::Param;
use aevia_syntax::ast::PatKind;
use aevia_syntax::ast::StrPiece;
use aevia_syntax::ast::Ty;
use aevia_syntax::ast::TyKind;
use aevia_syntax::ast::UnOp;
use num_traits::Zero;

const MAX_DECLARATIONS: usize = 64;
const MAX_QUOTE_BYTES: usize = 65_536;
const MAX_TERM_NODES: usize = 2048;

#[derive(Default)]
pub(super) struct Quotation {
    pub(super) theory: Theory,
    pub(super) parameters: Vec<Sort>,
    pub(super) premises: Vec<Term>,
    pub(super) origins: Vec<String>,
    bindings: BTreeMap<String, Term>,
    names: BTreeSet<String>,
}

impl Quotation {
    pub(super) fn read_context(source: &str) -> Result<Self, String> {
        check_size(source)?;
        let lexed = aevia_syntax::lex(0, source).map_err(diagnostic)?;
        let (module, diagnostics) = aevia_syntax::parse_module(0, source, &lexed);
        if diagnostics.has_errors() {
            return Err(diagnostic(diagnostics));
        }
        if module.name.is_some() {
            return Err("a proof context expects declarations without a module header".to_owned());
        }
        if module.decls.len() > MAX_DECLARATIONS {
            return Err(format!(
                "a proof context accepts up to {MAX_DECLARATIONS} declarations"
            ));
        }
        let mut quotation = Self::default();
        for declaration in &module.decls {
            quotation.declare(declaration)?;
        }
        Ok(quotation)
    }

    pub(super) fn read_goal(
        &self,
        source: &str,
    ) -> Result<Term, String> {
        check_size(source)?;
        let expression = aevia_syntax::parse_expression(0, source).map_err(diagnostic)?;
        self.lower(&expression)
    }

    pub(super) fn parameter(
        &self,
        name: &str,
    ) -> Option<(u32, &Sort)> {
        let Term::Parameter(index) = self.bindings.get(name)? else {
            return None;
        };
        Some((*index, self.parameters.get(*index as usize)?))
    }

    pub(super) fn add_premise(
        &mut self,
        premise: Term,
        origin: String,
    ) {
        self.premises.push(premise);
        self.origins.push(origin);
    }

    fn lower(
        &self,
        expression: &Expr,
    ) -> Result<Term, String> {
        Lower {
            globals: &self.bindings,
            bound: Vec::new(),
            fuel: MAX_TERM_NODES,
        }
        .term(expression)
    }

    fn declare(
        &mut self,
        declaration: &Decl,
    ) -> Result<(), String> {
        match &declaration.kind {
            | DeclKind::Let {
                pattern,
                ty,
                value,
                rec: false,
            } if declaration.attrs.is_empty() => {
                let PatKind::Var(name) = &pattern.kind else {
                    return Err(at(pattern.span, "a proof declaration needs a single name"));
                };
                if !self.names.insert(name.clone()) {
                    return Err(at(
                        pattern.span,
                        format!("proof name `{name}` is already declared"),
                    ));
                }
                self.declare_binding(name, ty.as_ref(), value)
            },
            | DeclKind::Fn {
                name,
                params,
                args,
                ret,
                body,
            } if params.is_empty() && args.is_empty() => {
                if ret
                    .as_ref()
                    .is_some_and(|ty| !matches!(ty.kind, TyKind::Bool | TyKind::Prop))
                {
                    return Err(at(
                        declaration.span,
                        "a theorem quotation concludes a proposition",
                    ));
                }
                let identity = theorem_identity(declaration)?;
                if !self.names.insert(name.clone()) {
                    return Err(at(
                        declaration.span,
                        format!("proof name `{name}` is already declared"),
                    ));
                }
                let goal = Goal::closed(self.lower(body)?);
                let limits = Limits::default();
                let certificate = match prove(&self.theory, &goal, limits) {
                    | Ok(SearchResult::Proven(certificate)) => certificate,
                    | Ok(SearchResult::Unknown(reason)) => {
                        return Err(at(
                            declaration.span,
                            format!("theorem `{identity}` was not established ({reason:?})"),
                        ));
                    },
                    | Err(error) => {
                        return Err(at(
                            declaration.span,
                            format!("invalid theorem `{identity}` ({error:?})"),
                        ));
                    },
                };
                self.theory
                    .register(identity.as_str(), goal.conclusion, &certificate, limits)
                    .map_err(|error| {
                        at(
                            declaration.span,
                            format!("theorem `{identity}` failed registration ({error:?})"),
                        )
                    })
            },
            | _ => {
                Err(at(
                    declaration.span,
                    "expected a proof binding or a verified zero-argument theorem",
                ))
            },
        }
    }

    fn declare_binding(
        &mut self,
        label: &str,
        ty: Option<&Ty>,
        value: &Expr,
    ) -> Result<(), String> {
        let ExprKind::Call { callee, args } = &value.kind else {
            return Err(at(
                value.span,
                "use `parameter()`, `constant()` or `premise(formula)`",
            ));
        };
        match (&callee.kind, args.as_slice()) {
            | (ExprKind::Var(name), []) if name == "constant" || name == "parameter" => {
                let sort =
                    sort(ty.ok_or_else(|| at(value.span, "declare the binding's proof type"))?)?;
                let term = if name == "constant" {
                    self.theory.declare(label, sort).map_err(|error| {
                        at(
                            value.span,
                            format!("invalid constant `{label}` ({error:?})"),
                        )
                    })?;
                    Term::constant(label)
                } else {
                    let ordinal = u32::try_from(self.parameters.len())
                        .map_err(|_| at(value.span, "too many proof parameters"))?;
                    self.parameters.push(sort);
                    Term::Parameter(ordinal)
                };
                self.bindings.insert(label.to_owned(), term);
                Ok(())
            },
            | (ExprKind::Var(name), [expression]) if name == "premise" => {
                if ty.is_some_and(|ty| !matches!(ty.kind, TyKind::Bool | TyKind::Prop)) {
                    return Err(at(value.span, "a premise must have proposition type"));
                }
                let premise = self.lower(expression)?;
                self.add_premise(premise, label.to_owned());
                Ok(())
            },
            | _ => {
                Err(at(
                    value.span,
                    "use `parameter()`, `constant()` or `premise(formula)`",
                ))
            },
        }
    }
}

struct Lower<'a> {
    globals: &'a BTreeMap<String, Term>,
    bound: Vec<Option<&'a str>>,
    fuel: usize,
}

impl<'a> Lower<'a> {
    fn term(
        &mut self,
        expression: &'a Expr,
    ) -> Result<Term, String> {
        let at_expression = |message| at(expression.span, message);
        self.fuel = self
            .fuel
            .checked_sub(1)
            .ok_or_else(|| at_expression("proof quotation is too large"))?;
        match &expression.kind {
            | ExprKind::Bool(value) => {
                Ok(if *value {
                    Term::Truth
                } else {
                    Term::Falsehood
                })
            },
            | ExprKind::Int(value) => Ok(Term::Real(Rational::from_integer(value.clone()))),
            | ExprKind::Float(text) => {
                aevia_dim::rat::parse_decimal(text)
                    .map(Term::Real)
                    .ok_or_else(|| at_expression("expected a finite exact decimal"))
            },
            | ExprKind::Var(name) => {
                self.term_name(name)
                    .ok_or_else(|| at(expression.span, format!("undeclared proof name `{name}`")))
            },
            | ExprKind::Lambda { params, ret, body } => {
                if ret.is_some() {
                    return Err(at_expression(
                        "use parameter types and omit the lambda return annotation in a proof quotation",
                    ));
                }
                self.bind(params, body, Term::lambda)
            },
            | ExprKind::Call { callee, args } => {
                if let ExprKind::Var(name) = &callee.kind
                    && self.term_name(name).is_none()
                {
                    match (name.as_str(), args.as_slice()) {
                        | ("forall", [argument]) => return self.quantify(argument, Term::forall),
                        | ("exists", [argument]) => return self.quantify(argument, Term::exists),
                        | ("implies", [a, b]) => return Ok(self.term(a)?.implies(self.term(b)?)),
                        | ("forall" | "exists" | "implies", _) => {
                            return Err(at_expression("malformed logical application"));
                        },
                        | _ => {},
                    }
                }
                if args.is_empty() {
                    return Err(at_expression(
                        "a proof function application needs at least one argument",
                    ));
                }
                let mut applied = self.term(callee)?;
                for argument in args {
                    applied = applied.apply(self.term(argument)?);
                }
                Ok(applied)
            },
            | ExprKind::Unary { op, operand } => {
                let operand = self.term(operand)?;
                match op {
                    | UnOp::Not => Ok(complement(operand)),
                    | UnOp::Neg => Ok(negate(operand)),
                    | UnOp::Pos => Ok(operand),
                    | _ => {
                        Err(at_expression(
                            "unsupported unary operator in a proof quotation",
                        ))
                    },
                }
            },
            | ExprKind::Binary { op, left, right } => {
                binary(*op, self.term(left)?, self.term(right)?).ok_or_else(|| {
                    at_expression("unsupported exact operation in a proof quotation")
                })
            },
            | _ => {
                Err(at_expression(
                    "expected a typed logical term, lambda or function application",
                ))
            },
        }
    }

    fn term_name(
        &self,
        name: &str,
    ) -> Option<Term> {
        self.bound
            .iter()
            .rev()
            .position(|binding| *binding == Some(name))
            .and_then(|index| u32::try_from(index).ok())
            .map(Term::Bound)
            .or_else(|| self.globals.get(name).cloned())
    }

    fn quantify(
        &mut self,
        argument: &'a Expr,
        quantifier: fn(Sort, Term) -> Term,
    ) -> Result<Term, String> {
        let ExprKind::Lambda {
            params,
            ret: None,
            body,
        } = &argument.kind
        else {
            return Err(at(
                argument.span,
                "a quantifier expects a lambda with typed parameters",
            ));
        };
        self.bind(params, body, quantifier)
    }

    fn bind(
        &mut self,
        params: &'a [Param],
        body: &'a Expr,
        constructor: fn(Sort, Term) -> Term,
    ) -> Result<Term, String> {
        if params.is_empty() {
            return Err(at(body.span, "a proof binder needs at least one parameter"));
        }
        let before = self.bound.len();
        let mut sorts = Vec::with_capacity(params.len());
        let mut names = BTreeSet::new();
        for param in params {
            let name = match &param.pattern.kind {
                | PatKind::Var(name) if names.insert(name.as_str()) => Some(name.as_str()),
                | PatKind::Wildcard => None,
                | _ => {
                    return Err(at(
                        param.span,
                        "a proof binder needs a fresh name or wildcard for each parameter",
                    ));
                },
            };
            let ty = param
                .ty
                .as_ref()
                .ok_or_else(|| at(param.span, "write the proof parameter's type"))?;
            sorts.push(sort(ty)?);
            self.bound.push(name);
        }
        let result = self.term(body);
        self.bound.truncate(before);
        Ok(sorts
            .into_iter()
            .rev()
            .fold(result?, |body, sort| constructor(sort, body)))
    }
}

fn binary(
    op: BinOp,
    a: Term,
    b: Term,
) -> Option<Term> {
    Some(match op {
        | BinOp::Eq => a.equal(b),
        | BinOp::Ne => a.equal(b).implies(Term::Falsehood),
        | BinOp::Lt => a.less(b),
        | BinOp::Le => a.less_equal(b),
        | BinOp::Gt => b.less(a),
        | BinOp::Ge => b.less_equal(a),
        | BinOp::And => a.and(b),
        | BinOp::Or => a.or(b),
        | BinOp::Add => a.add_real(b),
        | BinOp::Sub => a.add_real(negate(b)),
        | BinOp::Mul => a.multiply_real(b),
        | BinOp::Div => {
            let Term::Real(reciprocal) = b else {
                return None;
            };
            if reciprocal.is_zero() {
                return None;
            }
            a.multiply_real(Term::Real(reciprocal.recip()))
        },
        | BinOp::Pow => {
            if !matches!(b, Term::Real(power) if power == Rational::from_integer(2.into())) {
                return None;
            }
            a.clone().multiply_real(a)
        },
        | _ => return None,
    })
}

pub(super) fn complement(term: Term) -> Term {
    match term {
        | Term::Truth => Term::Falsehood,
        | Term::Falsehood => Term::Truth,
        | Term::Less(left, right) => Term::LessEqual(right, left),
        | Term::LessEqual(left, right) => Term::Less(right, left),
        | _ => term.implies(Term::Falsehood),
    }
}

pub(super) fn negate(term: Term) -> Term {
    Term::Real(Rational::from_integer((-1).into())).multiply_real(term)
}

fn sort(ty: &Ty) -> Result<Sort, String> {
    match &ty.kind {
        | TyKind::Prop | TyKind::Bool => Ok(Sort::Prop),
        | TyKind::Real(DimAst::One) => Ok(Sort::Real),
        | TyKind::Int => Ok(Sort::base("Int")),
        | TyKind::Named { path, args } if !path.is_empty() && args.is_empty() => {
            Ok(Sort::base(path.join(".")))
        },
        | TyKind::Fn(arguments, result) if !arguments.is_empty() => {
            arguments
                .iter()
                .rev()
                .try_fold(sort(result)?, |tail, arg| Ok(Sort::arrow(sort(arg)?, tail)))
        },
        | _ => {
            Err(at(
                ty.span,
                "expected dimensionless Real, Prop, a named sort or an arrow type",
            ))
        },
    }
}

fn theorem_identity(declaration: &Decl) -> Result<String, String> {
    let bad = || {
        at(
            declaration.span,
            "a theorem requires `@rule(\"name\", verified = true)`",
        )
    };
    let [attribute] = declaration.attrs.as_slice() else {
        return Err(bad());
    };
    let [name, flag] = attribute.args.as_slice() else {
        return Err(bad());
    };
    if attribute.name != "rule"
        || name.name.is_some()
        || flag.name.as_deref() != Some("verified")
        || !matches!(flag.value.kind, ExprKind::Bool(true))
    {
        return Err(bad());
    }
    let ExprKind::Str(parts) = &name.value.kind else {
        return Err(bad());
    };
    let identity: Option<String> = parts
        .iter()
        .map(|piece| {
            match piece {
                | StrPiece::Text(text) => Some(text.as_str()),
                | StrPiece::Expr(_) => None,
            }
        })
        .collect();
    identity
        .filter(|name| !name.trim().is_empty() && !name.chars().any(char::is_control))
        .ok_or_else(bad)
}

fn check_size(source: &str) -> Result<(), String> {
    if source.len() <= MAX_QUOTE_BYTES {
        Ok(())
    } else {
        Err("proof quotation is too large".to_owned())
    }
}

fn diagnostic(errors: Diagnostics) -> String {
    errors.items.into_iter().next().map_or_else(
        || "invalid proof quotation".to_owned(),
        |error| at(error.span, error.message),
    )
}

fn at(
    span: Span,
    message: impl AsRef<str>,
) -> String {
    format!("proof quotation byte {}: {}", span.start, message.as_ref())
}
