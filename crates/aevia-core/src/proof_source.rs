//! Native entry to the checked proof kernel and CERG bridge for `Value::Prop`.

mod cases;

use std::collections::BTreeMap;
use std::rc::Rc;

use aevia_rssn::deduction::ProofDiagnostic;
use aevia_rssn::deduction::Rational;
use aevia_rssn::deduction::Relation;
use aevia_rssn::deduction::higher_order::UnknownReason;
use aevia_syntax::Span;
use aevia_syntax::ast::BinOp;
use aevia_types::adt;
use indexmap::IndexMap;
use num_traits::One;
use num_traits::Signed;
use num_traits::ToPrimitive;
use num_traits::Zero;

use crate::EvalError;
use crate::Interp;
use crate::sym::Term;
use crate::value::NumKind;
use crate::value::PropValue;
use crate::value::RecordValue;
use crate::value::Value;
use crate::value::make_variant;

#[allow(
    clippy::single_call_fn,
    reason = "native proof entry point dispatched from builtins"
)]
pub(crate) fn call(
    interp: &Interp,
    name: &str,
    arguments: &[Value],
    span: Span,
) -> Result<Value, EvalError> {
    let [Value::Prop(prop)] = arguments else {
        return Err(EvalError::new(
            "E0302",
            format!("`{name}` expects a single proposition `Prop`"),
        )
        .at(span));
    };
    Ok(make_variant(
        adt::RESULT_ID,
        0,
        "Ok",
        vec![run(interp, prop).into_value(name == "prove_report")],
    ))
}

enum Outcome {
    Proven {
        premises: String,
        theorems: String,
    },
    Unknown {
        reason: UnknownReason,
        diagnostic: ProofDiagnostic,
    },
}

impl Outcome {
    fn into_value(
        self,
        report: bool,
    ) -> Value {
        let (status, sources, diagnostic) = match self {
            | Self::Proven { premises, theorems } => {
                let record = Value::Record(Rc::new(RecordValue {
                    fields: IndexMap::from([
                        ("premises".to_owned(), Value::string(premises)),
                        ("theorems".to_owned(), Value::string(theorems)),
                    ]),
                }));
                (
                    "Proven",
                    make_variant(adt::OPTION_ID, 1, "Some", vec![record]),
                    String::new(),
                )
            },
            | Self::Unknown { reason, diagnostic } => {
                let status = match reason {
                    | UnknownReason::Budget => "Budget",
                    | UnknownReason::Unresolved => "Unresolved",
                };
                (
                    status,
                    make_variant(adt::OPTION_ID, 0, "None", Vec::new()),
                    diagnostic.summary(),
                )
            },
        };
        if report {
            Value::Record(Rc::new(RecordValue {
                fields: IndexMap::from([
                    ("status".to_owned(), Value::string(status)),
                    ("sources".to_owned(), sources),
                    ("diagnostic".to_owned(), Value::string(diagnostic)),
                ]),
            }))
        } else {
            sources
        }
    }
}

#[allow(
    clippy::single_call_fn,
    reason = "top-level proof runner kept separate from builtin Value marshaling"
)]
fn run(
    interp: &Interp,
    prop: &PropValue,
) -> Outcome {
    // 1. Check active deduction context and exact-real / PolySign theories.
    let verdict = interp
        .assumptions
        .decide_in_scope(prop)
        .or_else(|| crate::builtins::decide_prop(prop));
    if verdict == Some(true) {
        let premises = interp
            .assumptions
            .source_conditions()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        return Outcome::Proven {
            premises,
            theorems: "DeductionContext".to_owned(),
        };
    }

    // 2. Fallback to nonlinear PolySign (SOS / CAD) for polynomial comparisons.
    let mut poly_diag: Option<ProofDiagnostic> = None;
    if verdict.is_none()
        && let Some(cmp) = prop.comparison()
        && let Some(outcome_or_diag) = try_poly_sign(interp, cmp)
    {
        match outcome_or_diag {
            | Ok(outcome) => return outcome,
            | Err(diag) => poly_diag = Some(diag),
        }
    }

    // 3. Check user-declared `@theorem` lemmas retained on `Interp`.
    if verdict.is_none()
        && poly_diag
            .as_ref()
            .is_none_or(|d| d.counterexample.is_none())
        && let Some(outcome) = try_declared_theorem(interp, prop)
    {
        return outcome;
    }

    // 4. Report structured abductive diagnostic when unresolved or refuted.
    let goal_str = format!("{:?}", prop.proposition);
    let diag = poly_diag.unwrap_or_else(|| {
        ProofDiagnostic::new(goal_str).with_attempted_all([
            "DeductionContext",
            "PolySign(SOS/CAD)",
            "CERG::EqualitySaturation",
        ])
    });
    if verdict == Some(false) {
        return Outcome::Unknown {
            reason: UnknownReason::Unresolved,
            diagnostic: diag.with_counterexample("Proposition is refuted in current scope"),
        };
    }
    Outcome::Unknown {
        reason: if diag.budget_exhausted {
            UnknownReason::Budget
        } else {
            UnknownReason::Unresolved
        },
        diagnostic: diag,
    }
}

fn normalize_prop_text(text: &str) -> String {
    text.trim().to_owned()
}

fn try_declared_theorem(
    interp: &Interp,
    prop: &PropValue,
) -> Option<Outcome> {
    let target = normalize_prop_text(&prop.text);
    let active_sources: Vec<String> = interp
        .assumptions
        .source_conditions()
        .iter()
        .map(|s| normalize_prop_text(&s.to_string()))
        .collect();
    for thm in interp.theorems.values() {
        if normalize_prop_text(&thm.body) != target {
            continue;
        }
        if let Some(cond) = &thm.condition {
            let norm_cond = normalize_prop_text(cond);
            if !active_sources.iter().any(|src| src == &norm_cond) {
                continue;
            }
        }
        return Some(Outcome::Proven {
            premises: thm.condition.clone().unwrap_or_default(),
            theorems: format!("@theorem {}", thm.name),
        });
    }
    None
}

#[derive(Clone, Default)]
struct SparsePoly(BTreeMap<Vec<(u32, u32)>, Rational>);

#[allow(
    clippy::arithmetic_side_effects,
    reason = "exact BigRational and bounded polynomial degrees cannot overflow"
)]
impl SparsePoly {
    // Bound exact arithmetic before a nested power can multiply an
    // already huge numerator or denominator again.
    fn within_budget(&self) -> bool {
        self.0.len() <= 256
            && self
                .0
                .values()
                .all(|v| v.numer().bits() <= 16_384 && v.denom().bits() <= 16_384)
    }

    fn constant(c: Rational) -> Self {
        let mut map = BTreeMap::new();
        if !c.is_zero() {
            map.insert(Vec::new(), c);
        }
        Self(map)
    }

    #[allow(
        clippy::single_call_fn,
        reason = "variable constructor mirrors constant constructor on SparsePoly"
    )]
    fn variable(idx: u32) -> Self {
        let mut map = BTreeMap::new();
        map.insert(vec![(idx, 1)], Rational::one());
        Self(map)
    }

    fn add(
        &self,
        other: &Self,
    ) -> Self {
        let mut out = self.0.clone();
        for (mono, coeff) in &other.0 {
            let entry = out.entry(mono.clone()).or_insert_with(Rational::zero);
            *entry = &*entry + coeff;
            if entry.is_zero() {
                out.remove(mono);
            }
        }
        Self(out)
    }

    fn sub(
        &self,
        other: &Self,
    ) -> Self {
        let mut out = self.0.clone();
        for (mono, coeff) in &other.0 {
            let entry = out.entry(mono.clone()).or_insert_with(Rational::zero);
            *entry = &*entry - coeff;
            if entry.is_zero() {
                out.remove(mono);
            }
        }
        Self(out)
    }

    fn mul(
        &self,
        other: &Self,
    ) -> Option<Self> {
        if !self.within_budget() || !other.within_budget() {
            return None;
        }
        let mut out = BTreeMap::new();
        for (m1, c1) in &self.0 {
            for (m2, c2) in &other.0 {
                let prod = c1 * c2;
                if prod.is_zero() {
                    continue;
                }
                let mono = mul_mono(m1, m2)?;
                let entry = out.entry(mono).or_insert_with(Rational::zero);
                *entry = &*entry + &prod;
                if entry.numer().bits() > 16_384 || entry.denom().bits() > 16_384 {
                    return None;
                }
                if entry.is_zero() {
                    out.remove(&mul_mono(m1, m2)?);
                }
                if out.len() > 256 {
                    return None;
                }
            }
        }
        Some(Self(out))
    }

    fn pow(
        &self,
        exp: u32,
    ) -> Option<Self> {
        if exp > 8 {
            return None;
        }
        let mut acc = Self::constant(Rational::one());
        let mut power = exp;
        let mut base = self.clone();
        while power > 0 {
            if power & 1 != 0 {
                acc = acc.mul(&base)?;
            }
            power >>= 1;
            if power > 0 {
                base = base.mul(&base)?;
            }
        }
        Some(acc)
    }

    fn into_terms(self) -> Vec<(Vec<(u32, u32)>, Rational)> {
        self.0.into_iter().collect()
    }
}

fn mul_mono(
    a: &[(u32, u32)],
    b: &[(u32, u32)],
) -> Option<Vec<(u32, u32)>> {
    let mut map: BTreeMap<u32, u32> = BTreeMap::new();
    for &(v, e) in a.iter().chain(b) {
        let exponent = map.entry(v).or_default();
        *exponent = exponent.checked_add(e)?;
    }
    Some(map.into_iter().filter(|&(_, e)| e > 0).collect())
}

fn lower_value_to_poly(
    value: &crate::value::Value,
    vars: &mut Vec<String>,
) -> Option<SparsePoly> {
    let Value::Num(number) = value else {
        return None;
    };
    if let NumKind::Sym(term) = &number.kind {
        lower_term_to_poly(term, vars, &mut 128)
    } else {
        Some(SparsePoly::constant(number.to_rational()?))
    }
}

fn lower_term_to_poly(
    term: &Term,
    vars: &mut Vec<String>,
    fuel: &mut usize,
) -> Option<SparsePoly> {
    *fuel = fuel.checked_sub(1)?;
    match term {
        | Term::Num(val) => Some(SparsePoly::constant(val.clone())),
        | Term::Sym(name) if name != "oo" => {
            let idx = if let Some(pos) = vars.iter().position(|v| v == name) {
                u32::try_from(pos).ok()?
            } else {
                let pos = u32::try_from(vars.len()).ok()?;
                vars.push(name.clone());
                pos
            };
            Some(SparsePoly::variable(idx))
        },
        | Term::Add(items) => {
            let mut sum = SparsePoly::default();
            for item in items {
                sum = sum.add(&lower_term_to_poly(item, vars, fuel)?);
                if !sum.within_budget() {
                    return None;
                }
            }
            Some(sum)
        },
        | Term::Mul(items) => {
            let mut prod = SparsePoly::constant(Rational::one());
            for item in items {
                prod = prod.mul(&lower_term_to_poly(item, vars, fuel)?)?;
            }
            Some(prod)
        },
        | Term::Pow(base, exp) if exp.is_integer() && !exp.is_negative() => {
            let e = exp.numer().to_u32()?;
            lower_term_to_poly(base, vars, fuel)?.pow(e)
        },
        | _ => None,
    }
}

#[allow(
    clippy::single_call_fn,
    reason = "PolySign fallback factored out of main proof runner"
)]
fn try_poly_sign(
    interp: &Interp,
    cmp: &crate::value::Comparison,
) -> Option<Result<Outcome, ProofDiagnostic>> {
    let rel = match cmp.op {
        | BinOp::Lt => Relation::Lt,
        | BinOp::Le => Relation::Le,
        | BinOp::Gt => Relation::Gt,
        | BinOp::Ge => Relation::Ge,
        | BinOp::Eq => Relation::Eq,
        | BinOp::Ne => Relation::Ne,
        | _ => return None,
    };
    let mut vars = Vec::new();
    let lhs = lower_value_to_poly(&cmp.left, &mut vars)?;
    let rhs = lower_value_to_poly(&cmp.right, &mut vars)?;
    let diff = lhs.sub(&rhs);
    if !diff.within_budget() {
        return Some(Err(
            ProofDiagnostic::new("polynomial expansion").with_budget_exhausted(true)
        ));
    }
    Some(
        cases::prove(
            interp.assumptions.source_conditions(),
            &diff.into_terms(),
            vars,
            rel,
        )
        .map_err(|diag| diag.with_attempted("DeductionContext")),
    )
}
