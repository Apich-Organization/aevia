//! Verified binder rules published and applied through Aevia source.

use aevia_core::Interp;
use aevia_core::Mode;
use aevia_core::sym::Fun;
use aevia_core::sym::Term;
use aevia_core::value::NumKind;
use aevia_core::value::NumVal;
use aevia_core::value::Value;
use aevia_rssn::Sym;
use aevia_rssn::Val;
use aevia_syntax::Span;

const DECLARE: &str = r#"
@rule("verified/equal-points", verified = true)
fn equal_points() = (
  "evaluate_at(evaluate_at(meta(f,j,i),j,meta(b)),i,meta(a))",
  "meta(f,meta(a),meta(a))",
  "eq(meta(a),meta(b))"
)
"#;

const CALLERS: &str = r#"
let a = symbol("a")
let c = symbol("c")
fn plain(t: Real[1]) = simplify(t)
fn under(t: Real[1]) = assuming(a > 0 && c >= 0 && c <= 0, fn () => simplify(t))
"#;

fn load(
    source: &str,
    mode: Mode,
) -> (Interp, Vec<String>) {
    let compilation = aevia_core::compile("scoped-theorem.aev", source);
    assert!(
        !compilation.diagnostics.has_errors(),
        "{mode:?}: {:?}",
        compilation.diagnostics.items
    );
    let mut interpreter = Interp::new(&compilation.checked).with_mode(mode);
    let diagnostics = interpreter.load(compilation.module.as_ref().unwrap());
    let errors = diagnostics
        .items
        .into_iter()
        .filter(|item| item.code.starts_with('E'))
        .map(|item| format!("{}: {}", item.code, item.message))
        .collect();
    (interpreter, errors)
}

// The fixture is a raw foreign symbolic expression. Both simplifying
// functions and the verified rule itself run through normal Aevia source.
fn nested_points(
    y: &str,
    x: &str,
) -> Value {
    let kernel = aevia_rssn::kernel();
    let a = kernel.symbol("a");
    let c = kernel.symbol("c");
    let x = kernel.symbol(x);
    let y = kernel.symbol(y);
    let at_inner = kernel.apply_node("add", &[a.clone(), c]).unwrap();
    let abstract_body = kernel
        .apply_node(
            "apply",
            &[kernel.symbol("proof_fixture"), y.clone(), x.clone()],
        )
        .unwrap();
    let inner = kernel
        .apply_node("evaluate_at", &[abstract_body, y, at_inner])
        .unwrap();
    let outer = kernel.apply_node("evaluate_at", &[inner, x, a]).unwrap();
    let handle = kernel.term_of(&outer).unwrap();
    Value::Num(NumVal::symbolic(
        Term::foreign(handle, kernel.text(handle)),
        aevia_dim::Dim::one(),
    ))
}

fn invoke(
    interpreter: &mut Interp,
    name: &str,
    input: Value,
) -> Value {
    let function = interpreter.eval_toplevel(name).unwrap();
    interpreter
        .apply(function, vec![input], Span::default())
        .unwrap()
}

fn term(value: &Value) -> &Term {
    let Value::Num(NumVal {
        kind: NumKind::Sym(term),
        ..
    }) = value
    else {
        panic!("expected a formal term, got {value:?}");
    };
    term
}

fn argument_handles(term: &Term) -> (Sym, Sym) {
    let Val::Term(handle) = aevia_core::kernel::term_val(term).unwrap() else {
        panic!("expected a function application");
    };
    let (operator, children) = aevia_rssn::kernel().structure(handle).unwrap();
    assert_eq!(operator, "apply");
    let [_, first, second] = children.as_slice() else {
        panic!("expected a symbolic two-argument function");
    };
    (*first, *second)
}

#[test]
fn a_source_theorem_replays_conditions_and_preserves_a_fallback() {
    for mode in [Mode::Ast, Mode::Ir] {
        let (mut interpreter, errors) = load(&format!("{DECLARE}\n{CALLERS}"), mode);
        assert!(errors.is_empty(), "{mode:?}: {errors:?}");
        let fixture = nested_points("j", "i");
        let plain = invoke(&mut interpreter, "plain", fixture.clone());
        let (p, q) = argument_handles(term(&plain));
        assert_ne!(p, q, "{mode:?}");

        let conditional = invoke(&mut interpreter, "under", fixture);
        let Term::Fun(Fun::Guarded, args) = term(&conditional) else {
            panic!("{mode:?}: a scoped result must carry its fallback");
        };
        let [_, chosen, fallback] = args.as_slice() else {
            panic!("invalid symbolic conditional");
        };
        let (p, q) = argument_handles(chosen);
        assert_eq!(p, q, "{mode:?}");
        let Val::Term(fallback) = aevia_core::kernel::term_val(fallback).unwrap() else {
            panic!("expected the original formal request");
        };
        assert_eq!(
            aevia_rssn::kernel().structure(fallback).unwrap().0,
            "evaluate_at"
        );
    }
}

#[test]
fn the_same_source_pattern_accepts_alpha_renamed_input_binders() {
    for mode in [Mode::Ast, Mode::Ir] {
        let (mut interpreter, errors) = load(&format!("{DECLARE}\n{CALLERS}"), mode);
        assert!(errors.is_empty(), "{mode:?}: {errors:?}");
        let outcome = invoke(
            &mut interpreter,
            "under",
            nested_points("renamed_y", "renamed_x"),
        );
        let Term::Fun(Fun::Guarded, args) = term(&outcome) else {
            panic!("{mode:?}: expected an applied theorem after alpha renaming");
        };
        let [_, chosen, _] = args.as_slice() else {
            panic!("invalid symbolic conditional");
        };
        let (p, q) = argument_handles(chosen);
        assert_eq!(p, q, "{mode:?}");
    }
}

#[test]
fn source_cannot_replace_the_proof_with_a_true_guard() {
    let forged = DECLARE.replace("\"meta(f,meta(a),meta(a))\"", "\"7\"");
    for mode in [Mode::Ast, Mode::Ir] {
        let (mut interpreter, errors) = load(&format!("{forged}\n{CALLERS}"), mode);
        assert!(errors.is_empty(), "{mode:?}: {errors:?}");
        let value = invoke(&mut interpreter, "under", nested_points("j", "i"));
        assert_ne!(value.as_f64(), Some(7.0), "{mode:?}");
        let (p, q) = argument_handles(term(&value));
        assert_ne!(p, q, "{mode:?}");
    }
}

#[test]
fn malformed_scope_dependencies_fail_publication() {
    for bad in ["meta(f,j,outside)", "meta(f,j,j)"] {
        let bad = DECLARE.replace("meta(f,j,i)", bad);
        for mode in [Mode::Ast, Mode::Ir] {
            let (_, errors) = load(&bad, mode);
            assert!(
                errors.iter().any(|message| message.starts_with("E1006")),
                "{mode:?}: {errors:?}"
            );
        }
    }
}

#[test]
fn verified_rules_must_be_literals_and_cannot_execute_a_callback() {
    let bad = DECLARE.replace(
        "\"meta(f,meta(a),meta(a))\"",
        "if true then \"7\" else \"8\"",
    );
    let result = aevia_core::compile("scoped-theorem-bad.aev", &bad);
    assert!(
        result
            .diagnostics
            .items
            .iter()
            .any(|diagnostic| diagnostic.code == "E0210")
    );
}

#[test]
fn matching_refuses_capture_of_an_undeclared_binder_dependency() {
    // The syntax itself is legal. The pattern fails on this input because
    // the body of proof_fixture depends on the omitted outer variable.
    let limited = DECLARE
        .replace("meta(f,j,i)", "meta(f,j)")
        .replace("meta(f,meta(a),meta(a))", "meta(f,meta(a))");
    for mode in [Mode::Ast, Mode::Ir] {
        let (mut interpreter, errors) = load(&format!("{limited}\n{CALLERS}"), mode);
        assert!(errors.is_empty(), "{mode:?}: {errors:?}");
        let result = invoke(&mut interpreter, "under", nested_points("j", "i"));
        let (p, q) = argument_handles(term(&result));
        assert_ne!(p, q, "{mode:?}");
    }
}
