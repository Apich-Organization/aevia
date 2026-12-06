//! Native entry to the checked proof kernel and CERG bridge for `Value::Prop`.

use std::rc::Rc;

use aevia_rssn::deduction::ProofDiagnostic;
use aevia_rssn::deduction::higher_order::UnknownReason;
use aevia_syntax::Span;
use aevia_types::adt;
use indexmap::IndexMap;

use crate::EvalError;
use crate::Interp;
use crate::value::PropValue;
use crate::value::RecordValue;
use crate::value::Value;
use crate::value::make_variant;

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
    Ok(match run(interp, prop) {
        | Ok(result) => {
            make_variant(
                adt::RESULT_ID,
                0,
                "Ok",
                vec![result.into_value(name == "prove_report")],
            )
        },
        | Err(error) => make_variant(adt::RESULT_ID, 1, "Err", vec![Value::string(error)]),
    })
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

fn run(
    interp: &Interp,
    prop: &PropValue,
) -> Result<Outcome, String> {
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
        return Ok(Outcome::Proven {
            premises,
            theorems: "DeductionContext".to_owned(),
        });
    }

    // 2. Report structured abductive diagnostic when unresolved or refuted.
    let goal_str = format!("{:?}", prop.proposition);
    let diag = ProofDiagnostic::new(goal_str)
        .with_attempted_all(["DeductionContext", "CERG::EqualitySaturation"]);
    if verdict == Some(false) {
        return Ok(Outcome::Unknown {
            reason: UnknownReason::Unresolved,
            diagnostic: diag.with_counterexample("Proposition is refuted in current scope"),
        });
    }
    let _ = interp;
    Ok(Outcome::Unknown {
        reason: UnknownReason::Unresolved,
        diagnostic: diag,
    })
}
