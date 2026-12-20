//! Native typed `Prop` proofs and structured diagnostics through both Aevia evaluators.

use aevia_core::Interp;
use aevia_core::Mode;
use aevia_core::compile;
use aevia_core::value::RecordValue;
use aevia_core::value::Value;
use std::rc::Rc;

fn load(
    source: &str,
    mode: Mode,
) -> Interp {
    let compiled = compile("typed-proof.aev", source);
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

fn sources(value: Value) -> Option<Rc<RecordValue>> {
    let Value::Variant(result) = value else {
        panic!("expected Result")
    };
    assert_eq!(result.index, 0, "proof request failed: {:?}", result.fields);
    let [option] = result.fields.as_slice() else {
        panic!("expected proof payload")
    };
    optional_sources(option)
}

fn optional_sources(value: &Value) -> Option<Rc<RecordValue>> {
    let Value::Variant(option) = value else {
        panic!("expected proof Option")
    };
    if option.index == 0 {
        return None;
    }
    let [Value::Record(record)] = option.fields.as_slice() else {
        panic!("expected proof sources")
    };
    Some(Rc::clone(record))
}

fn report(value: Value) -> (String, Option<Rc<RecordValue>>, String) {
    let Value::Variant(result) = value else {
        panic!("expected Result")
    };
    assert_eq!(result.index, 0, "proof request failed: {:?}", result.fields);
    let [Value::Record(report)] = result.fields.as_slice() else {
        panic!("expected proof report")
    };
    (
        source_field(report, "status"),
        optional_sources(report.fields.get("sources").unwrap()),
        source_field(report, "diagnostic"),
    )
}

fn source_field(
    record: &RecordValue,
    name: &str,
) -> String {
    let Some(Value::Str(value)) = record.fields.get(name) else {
        panic!("missing proof source field {name}")
    };
    value.to_string()
}

#[test]
fn native_prop_proofs_and_diagnostics_work_in_ast_and_ir() {
    let source = r#"
@theorem
@budget(nodes = 4096, time_ms = 500)
fn pos_preserved(x: Real): Prop where x > 0 = x > 0

let x = symbol("x")
let proven = prove(x^2 >= 0)
let unresolved = prove_report(x > 0)
let scoped = assuming x > 0 { prove_report(x > 0) }
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        let proven = interp.eval_toplevel("proven").unwrap();
        assert!(sources(proven).is_some(), "{mode:?}: x^2 >= 0 should prove");

        let unresolved = interp.eval_toplevel("unresolved").unwrap();
        let (status, src, diag) = report(unresolved);
        assert_eq!(status, "Unresolved", "{mode:?}");
        assert!(src.is_none(), "{mode:?}");
        assert!(
            diag.contains("DeductionContext"),
            "{mode:?}: expected diagnostic to list attempted strategies, got: {diag}"
        );

        let scoped = interp.eval_toplevel("scoped").unwrap();
        let (status, src, _diag) = report(scoped);
        assert_eq!(status, "Proven", "{mode:?}");
        assert!(src.is_some(), "{mode:?}");
    }
}

#[test]
fn nonlinear_proofs_cover_every_lexical_case_in_both_evaluators() {
    let source = r#"
let x = symbol("x")
let y = symbol("y")
let oblique = assuming (x+y > 2) && (x-y > 1) { prove_report((x+y)^2*(x-y)^2 > 4) }
let both = assuming (x > 2) || (x < -2) { prove_report(x^4 > 16) }
let one = assuming (x > 2) || (x < 0) { prove_report(x^4 > 16) }
let outside = prove_report(x^4 > 16)
let lifted = assuming x > 0 { prove_report(x^4 - 2*x^2*y^2 + y^4 + 1 > 0) }
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        let (status, src, diag) = report(interp.eval_toplevel("oblique").unwrap());
        assert_eq!(status, "Proven", "{mode:?}: {diag}");
        assert!(!source_field(&src.unwrap(), "premises").is_empty());
        let (status, src, diag) = report(interp.eval_toplevel("both").unwrap());
        assert_eq!(status, "Proven", "{mode:?}: {diag}");
        let used = src.unwrap();
        assert!(!source_field(&used, "premises").is_empty());
        for name in ["one", "outside"] {
            let (status, src, _) = report(interp.eval_toplevel(name).unwrap());
            assert_eq!(status, "Unresolved", "{mode:?}: {name}");
            assert!(src.is_none());
        }
        let (status, src, diag) = report(interp.eval_toplevel("lifted").unwrap());
        assert_eq!(status, "Proven", "{mode:?}: {diag}");
        let used = src.unwrap();
        assert_eq!(source_field(&used, "premises"), "");
        assert!(source_field(&used, "theorems").contains("SOS"));
    }
}

#[test]
fn nonlinear_slacks_respect_scope_and_zero_boundaries() {
    let source = r#"
let x = symbol("x")
let y = symbol("y")
let z = symbol("z")
let strict = assuming (x^2 > y) && (z < 0) { prove_report((y - x^2)*z > 0) }
let weak = assuming (x^2 >= y) && (z < 0) { prove_report((y - x^2)*z >= 0) }
let boundary = assuming (x^2 >= y) && (z < 0) { prove_report((y - x^2)*z > 0) }
let escaped = prove_report((y - x^2)*z > 0)
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        for name in ["strict", "weak"] {
            let (status, src, diagnostic) = report(interp.eval_toplevel(name).unwrap());
            assert_eq!(status, "Proven", "{mode:?} {name} {diagnostic}");
            let used = src.unwrap();
            assert!(source_field(&used, "theorems").contains("TPK+SOS"));
            assert!(!source_field(&used, "premises").is_empty());
        }
        for name in ["boundary", "escaped"] {
            let (status, src, _) = report(interp.eval_toplevel(name).unwrap());
            assert_ne!(status, "Proven", "{mode:?} {name}");
            assert!(src.is_none());
        }
    }
}

#[test]
fn positive_quadratic_preserves_a_nonlinear_guards_sign() {
    let source = r#"
let x = symbol("x")
let y = symbol("y")
let z = symbol("z")
let p = (x^2 - y)*(z^2 - 2*z + 2)
let positive = assuming x^2 > y { prove(p > 0) }
let negative = assuming x^2 < y { prove_report(p < 0) }
let nonzero = assuming (x^2 < y) || (x^2 > y) { prove_report(p != 0) }
let closed = assuming (x^2 <= y) || (x^2 > y) { prove_report(p != 0) }
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        let used = sources(interp.eval_toplevel("positive").unwrap()).unwrap();
        assert!(source_field(&used, "theorems").contains("TPK+SOS"));
        for name in ["negative", "nonzero"] {
            let (status, src, diagnostic) = report(interp.eval_toplevel(name).unwrap());
            assert_eq!(status, "Proven", "{mode:?} {name} {diagnostic}");
            let methods = source_field(&src.unwrap(), "theorems");
            assert!(methods.contains("TPK+SOS"), "{mode:?} {name} {methods}");
            if name == "nonzero" {
                assert!(methods.contains("2 cases"), "{mode:?} {methods}");
            }
        }
        let (status, src, _) = report(interp.eval_toplevel("closed").unwrap());
        assert_ne!(status, "Proven", "{mode:?}");
        assert!(src.is_none());
    }
}
