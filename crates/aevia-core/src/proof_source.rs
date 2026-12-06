//! Source entry to the checked higher-order proof kernel.

mod external;
mod graph;
mod quotation;

use std::rc::Rc;

use aevia_rssn::deduction::higher_order::CheckError;
use aevia_rssn::deduction::higher_order::Goal;
use aevia_rssn::deduction::higher_order::Limits;
use aevia_rssn::deduction::higher_order::SearchResult;
use aevia_rssn::deduction::higher_order::UnknownReason;
use aevia_rssn::deduction::higher_order::check_with_support;
use aevia_rssn::deduction::higher_order::prove;
use aevia_syntax::Span;
use aevia_types::adt;
use indexmap::IndexMap;

use crate::EvalError;
use crate::Interp;
use crate::value::RecordValue;
use crate::value::Value;
use crate::value::make_variant;

use quotation::Quotation;

pub(crate) fn call(
    interp: &Interp,
    name: &str,
    arguments: &[Value],
    span: Span,
) -> Result<Value, EvalError> {
    let (formula, context, mapping) = match arguments {
        | [Value::Str(formula)] => (formula.as_ref(), "", None),
        | [Value::Str(formula), Value::Str(context)] => (formula.as_ref(), context.as_ref(), None),
        | [
            Value::Str(formula),
            Value::Str(context),
            Value::Record(mapping),
        ] => (formula.as_ref(), context.as_ref(), Some(mapping.as_ref())),
        | _ => {
            return Err(EvalError::new(
                "E0302",
                format!("`{name}` expects a formula quotation, an optional context quotation and an optional symbol mapping record"),
            ).at(span));
        },
    };
    Ok(match run(interp, formula, context, mapping) {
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
    Proven(Value),
    Unknown(UnknownReason),
}

impl Outcome {
    fn into_value(
        self,
        report: bool,
    ) -> Value {
        let (status, sources) = match self {
            | Self::Proven(sources) => {
                (
                    "Proven",
                    make_variant(adt::OPTION_ID, 1, "Some", vec![sources]),
                )
            },
            | Self::Unknown(reason) => {
                let status = match reason {
                    | UnknownReason::Budget => "Budget",
                    | UnknownReason::Unresolved => "Unresolved",
                };
                (status, make_variant(adt::OPTION_ID, 0, "None", Vec::new()))
            },
        };
        if report {
            Value::Record(Rc::new(RecordValue {
                fields: IndexMap::from([
                    ("status".to_owned(), Value::string(status)),
                    ("sources".to_owned(), sources),
                ]),
            }))
        } else {
            sources
        }
    }
}

fn run(
    interp: &Interp,
    source: &str,
    context: &str,
    mapping: Option<&RecordValue>,
) -> Result<Outcome, String> {
    let mut quotation = Quotation::read_context(context)?;
    let conclusion = quotation.read_goal(source)?;
    let graph_budget = if let Some(mapping) = mapping {
        external::import(&mut quotation, mapping, &interp.assumptions)?
    } else {
        false
    };
    let goal = Goal {
        parameters: quotation.parameters,
        premises: quotation.premises,
        conclusion,
    };
    let limits = Limits::default();
    let certificate = match prove(&quotation.theory, &goal, limits)
        .map_err(|error| format!("invalid proof goal ({error:?})"))?
    {
        | SearchResult::Proven(certificate) => certificate,
        | SearchResult::Unknown(UnknownReason::Unresolved) if graph_budget => {
            return Ok(Outcome::Unknown(UnknownReason::Budget));
        },
        | SearchResult::Unknown(reason) => return Ok(Outcome::Unknown(reason)),
    };
    let support = match check_with_support(&quotation.theory, &goal, &certificate, limits) {
        | Ok(proof) => proof,
        | Err(CheckError::Budget) => return Ok(Outcome::Unknown(UnknownReason::Budget)),
        | Err(error) => return Err(format!("unable to replay proof sources ({error:?})")),
    };
    let premises = support
        .premises()
        .iter()
        .map(|&index| {
            quotation
                .origins
                .get(index)
                .map(String::as_str)
                .ok_or_else(|| "invalid proof source position".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?
        .join("\n");
    let theorems = support
        .theorems()
        .iter()
        .map(AsRef::as_ref)
        .collect::<Vec<&str>>()
        .join("\n");
    let fields = IndexMap::from([
        ("premises".to_owned(), Value::string(premises)),
        ("theorems".to_owned(), Value::string(theorems)),
    ]);
    Ok(Outcome::Proven(Value::Record(Rc::new(RecordValue {
        fields,
    }))))
}
