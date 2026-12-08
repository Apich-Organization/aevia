//! End-to-end formal proving, PolySign, scoped assuming, and contract tests in Aevia.

use std::rc::Rc;

use aevia_core::Interp;
use aevia_core::Mode;
use aevia_core::compile;
use aevia_core::value::RecordValue;
use aevia_core::value::Value;

fn load(
    source: &str,
    mode: Mode,
) -> Interp {
    let compiled = compile("extreme-formal.aev", source);
    assert!(
        !compiled.diagnostics.has_errors(),
        "{mode:?}: {:?}",
        compiled.diagnostics.items
    );
    let mut interpreter = Interp::new(&compiled.checked).with_mode(mode);
    let diagnostics = interpreter.load(compiled.module.as_ref().unwrap());
    assert!(
        !diagnostics.has_errors(),
        "{mode:?}: {:?}",
        diagnostics.items
    );
    interpreter
}

fn unwrap_report(value: Value) -> (String, Option<Rc<RecordValue>>, String) {
    let Value::Variant(result) = value else {
        panic!("expected Result")
    };
    assert_eq!(result.index, 0, "prove_report failed: {:?}", result.fields);
    let [Value::Record(report)] = result.fields.as_slice() else {
        panic!("expected report record")
    };
    let status = match report.fields.get("status") {
        | Some(Value::Str(s)) => s.to_string(),
        | _ => panic!("missing status"),
    };
    let diag = match report.fields.get("diagnostic") {
        | Some(Value::Str(s)) => s.to_string(),
        | _ => panic!("missing diagnostic"),
    };
    let sources = match report.fields.get("sources") {
        | Some(Value::Variant(opt)) if opt.index == 1 => {
            let [Value::Record(rec)] = opt.fields.as_slice() else {
                panic!("expected source record")
            };
            Some(Rc::clone(rec))
        },
        | _ => None,
    };
    (status, sources, diag)
}

#[test]
fn nonlinear_polysign_and_abductive_diagnostics_in_aevia() {
    let source = r#"
let x = symbol("x")
let y = symbol("y")
let sos_ok = prove_report(x^4 + 2 * y^2 + 1 > 0)
let bad_refuted = prove_report(x^2 - 1 > 0)
"#;

    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        let (status, sources, _) = unwrap_report(interp.eval_toplevel("sos_ok").unwrap());
        assert_eq!(
            status, "Proven",
            "{mode:?}: SOS x^4 + 2*y^2 + 1 > 0 should prove"
        );
        let rec = sources.expect("proven sources");
        let theorems = match rec.fields.get("theorems") {
            | Some(Value::Str(s)) => s.to_string(),
            | _ => String::new(),
        };
        assert!(
            theorems.contains("PolySign") || theorems.contains("DeductionContext"),
            "{mode:?}: expected PolySign or DeductionContext attribution, got `{theorems}`"
        );

        let (bad_status, bad_sources, bad_diag) =
            unwrap_report(interp.eval_toplevel("bad_refuted").unwrap());
        assert_ne!(bad_status, "Proven", "{mode:?}: x^2 - 1 > 0 must not prove");
        assert!(bad_sources.is_none());
        assert!(
            !bad_diag.is_empty(),
            "{mode:?}: expected non-empty abductive diagnostic"
        );
    }
}

#[test]
fn scoped_assuming_and_contracts_end_to_end() {
    let source = r#"
@contract(requires = x > 0)
fn inv_pos(x: Real): Real = 1 / x

let x = symbol("x")
let scoped = assuming x > 0 {
    prove(x > 0)
}
let contracted = inv_pos(2.0)
"#;

    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        let val = interp.eval_toplevel("scoped").unwrap();
        let Value::Variant(res) = val else {
            panic!("expected Result");
        };
        assert_eq!(res.index, 0, "{mode:?}: Result::Ok expected");
        let [Value::Variant(opt)] = res.fields.as_slice() else {
            panic!("expected Option");
        };
        assert_eq!(
            opt.index, 1,
            "{mode:?}: Option::Some expected for assuming x > 0"
        );
        let _ = interp.eval_toplevel("contracted").unwrap();
    }
}

#[test]
fn declared_predicate_and_theorem_participate_in_kernel_and_prove_report() {
    let source = r#"
@predicate
fn smooth_kernel(k: Real): Prop = k > 0

@theorem
fn pos_step(x: Real): Prop where x >= 0 = x + 1 >= 1

let x = symbol("x")
let via_thm = assuming x >= 0 { prove_report(x + 1 >= 1) }
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        assert!(interp.predicates.contains_key("smooth_kernel"));
        assert!(interp.theorems.contains_key("pos_step"));
        assert!(
            aevia_rssn::kernel()
                .manifest()
                .op("smooth_kernel")
                .is_some(),
            "{mode:?}: @predicate should be registered in RSSN OpTable"
        );
        let (status, sources, _) = unwrap_report(interp.eval_toplevel("via_thm").unwrap());
        assert_eq!(
            status, "Proven",
            "{mode:?}: @theorem should prove x + 1 >= 1 under x >= 0"
        );
        assert!(sources.is_some());
    }
}
