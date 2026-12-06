use aevia_core::Interp;
use aevia_core::Mode;
use aevia_core::compile;
use aevia_core::value::NumKind;
use aevia_core::value::Value;
use aevia_syntax::Span;

fn load(
    source: &str,
    mode: Mode,
) -> Interp {
    let compilation = compile("callable-contracts.aev", source);
    assert!(
        !compilation.diagnostics.has_errors(),
        "{mode:?}: {:?}",
        compilation.diagnostics.items
    );
    let mut interpreter = Interp::new(&compilation.checked).with_mode(mode);
    let diagnostics = interpreter.load(compilation.module.as_ref().unwrap());
    assert!(
        !diagnostics.has_errors(),
        "{mode:?}: {:?}",
        diagnostics.items
    );
    interpreter
}

#[test]
fn contracts_follow_source_aliases_and_generic_calls_in_both_evaluators() {
    let source = r#"
@contract(requires = x >= 0, ensures = result >= 0)
fn keep(x: Real): Real = x
let alias = keep
fn forward<a>(f: Real -> a, x: Real): a = f(x)
fn accepted(): Real = forward(alias, 2)
fn rejected(): Real = forward(alias, -2)
@contract(ensures = result > 0, when = x > 0)
fn broken(x: Real): Real = -x
fn violates_post(): Real = broken(2)
fn inactive_post(): Real = broken(-2)
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        for binding in ["accepted", "inactive_post"] {
            let function = interp.eval_toplevel(binding).unwrap();
            let value = interp.apply(function, Vec::new(), Span::default()).unwrap();
            assert!(matches!(value, Value::Num(_)), "{mode:?} {binding}");
        }
        for (binding, clause) in [
            ("rejected", "precondition"),
            ("violates_post", "postcondition"),
        ] {
            let function = interp.eval_toplevel(binding).unwrap();
            let failure = interp
                .apply(function, Vec::new(), Span::default())
                .unwrap_err();
            assert_eq!(failure.code, "E0804", "{mode:?} {binding}: {failure:?}");
            assert!(
                failure.message.contains(clause),
                "{mode:?} {binding}: {failure:?}"
            );
        }
    }
}

#[test]
fn published_source_operator_has_the_same_contract_as_its_aevia_callable() {
    let source = r#"
@op("contract/scale")
@contract(requires = x >= 0, ensures = is_real(result))
fn scale(x: Real, y: Real): Real = x * y
let n = symbol("n")
fn rejected(): Real = scale(-2, 3)
fn rejected_symbolic(): Real = scale(-2, n)
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        aevia_rssn::reset();
        let mut interpreter = load(source, mode);
        let registered = aevia_rssn::kernel().operator_contracts();
        let (key, contract) = registered
            .entries
            .iter()
            .find(|(key, _)| key.name == "contract/scale")
            .expect("operator semantic metadata published to RSSN");
        assert_eq!(contract.requires.len(), 1);
        assert_eq!(contract.ensures.len(), 1);
        assert_eq!(
            aevia_rssn::kernel().operator_contract(key).as_ref(),
            Some(contract)
        );
        let kernel = aevia_rssn::kernel();
        let values = [
            aevia_rssn::Val::Num(aevia_rssn::Num::Float(-2.0)),
            kernel.symbol("z"),
        ];
        let dynamic = kernel.call("contract/scale", &values).unwrap_err();
        let pinned = kernel.call_key(key, &values).unwrap_err();
        for error in [dynamic, pinned] {
            assert!(error.to_string().contains("precondition"), "{error:?}");
        }
        for binding in ["rejected", "rejected_symbolic"] {
            let function = interpreter.eval_toplevel(binding).unwrap();
            let error = interpreter
                .apply(function, Vec::new(), Span::default())
                .unwrap_err();
            assert_eq!(error.code, "E0804", "{mode:?} {binding}");
        }
    }
}

#[test]
fn tail_calls_replay_preconditions_and_keep_pending_postconditions() {
    let source = r#"
@contract(requires = n >= 0)
fn descend(n: Int): Int = if n == 0 then 0 else descend(n - 1)
@contract(ensures = result >= 1, when = n == 1)
fn inner_failure(n: Int): Int = if n == 0 then 0 else inner_failure(n - 1)
fn entry(): Int = descend(32)
fn failure(): Int = inner_failure(32)
"#;
    let mut interpreter = load(source, Mode::Ir);
    interpreter.max_depth = 8;
    let function = interpreter.eval_toplevel("entry").unwrap();
    assert!(matches!(
        interpreter
            .apply(function, Vec::new(), Span::default())
            .unwrap(),
        Value::Num(_)
    ));
    let function = interpreter.eval_toplevel("failure").unwrap();
    let error = interpreter
        .apply(function, Vec::new(), Span::default())
        .unwrap_err();
    assert_eq!(error.code, "E0804");
    assert!(error.message.contains("postcondition"));
}

#[test]
fn native_contract_preserves_the_unknown_case_of_a_nonfinite_comparison() {
    let source = r#"
@jit
@contract(requires = !(x > 0))
fn gated(x: Float): Float = x
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        let function = interpreter.eval_toplevel("gated").unwrap();
        let value = interpreter
            .apply(function.clone(), vec![Value::float(-0.0)], Span::default())
            .unwrap();
        assert!(
            matches!(value, Value::Num(num) if matches!(num.kind, NumKind::Float(v) if v.to_bits() == (-0.0_f64).to_bits()))
        );
        let value = interpreter
            .apply(
                function.clone(),
                vec![Value::float(f64::NAN)],
                Span::default(),
            )
            .unwrap();
        assert!(
            matches!(value, Value::Num(num) if matches!(num.kind, NumKind::Float(v) if v.is_nan()))
        );
        let failure = interpreter
            .apply(function, vec![Value::float(1.0)], Span::default())
            .unwrap_err();
        assert_eq!(failure.code, "E0804", "{mode:?}");
    }
}

#[test]
fn a_native_value_recursive_call_checks_the_contract_before_the_caller_uses_it() {
    let source = r#"
@jit
@contract(ensures = result > 0)
fn invalid_inside(n: Int): Float = if n <= 0 then -1.0 else invalid_inside(n - 1) + 2.0
@jit
@contract(ensures = result > 0)
fn checked(n: Int): Float = if n <= 0 then 4.0 else 1.0 + ln(checked(n - 1))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        let invalid = interpreter.eval_toplevel("invalid_inside").unwrap();
        let error = interpreter
            .apply(invalid, vec![Value::int(2)], Span::default())
            .unwrap_err();
        assert_eq!(error.code, "E0804", "{mode:?}: {error:?}");
        let checked = interpreter.eval_toplevel("checked").unwrap();
        let value = interpreter
            .apply(checked, vec![Value::int(2)], Span::default())
            .unwrap();
        let expected = 1.0 + (1.0 + 4.0_f64.ln()).ln();
        assert!(
            value
                .as_f64()
                .is_some_and(|got| (expected - got).abs() < 1e-14)
        );
    }
}

#[test]
fn symbolic_contracts_query_the_same_lexical_premises_as_assuming() {
    let source = r#"
let first = symbol("x")
let second = symbol("x")
@contract(requires = x >= 0)
fn declared(x: Real): Real = x
fn rejected(): Real = assuming(first < 0, fn () => declared(first))
fn unrelated(): Real = assuming(first < 0, fn () => declared(second))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        let rejected = interpreter.eval_toplevel("rejected").unwrap();
        let error = interpreter
            .apply(rejected, Vec::new(), Span::default())
            .unwrap_err();
        assert_eq!(error.code, "E0804", "{mode:?}");
        let unrelated = interpreter.eval_toplevel("unrelated").unwrap();
        assert!(
            interpreter
                .apply(unrelated, Vec::new(), Span::default())
                .is_ok(),
            "{mode:?}"
        );
    }
}

#[test]
fn symbolic_call_results_pass_through_generic_callbacks_without_exporting_branch_facts() {
    let source = r#"
let first = symbol("x")
let second = symbol("x")
@contract(ensures = result != 0, when = x > 0)
fn shift(x: Real): Real = x + 1
let alias = shift
@contract(requires = x != 0)
fn use_nonzero(x: Real): Real = x
fn forward<a>(f: Real -> a, x: Real): a = f(x)
fn composed(): Real = assuming(first > 0, fn () => forward(use_nonzero, forward(alias, first)))
fn other_branch(): Real = assuming(first < -1, fn () => forward(alias, first))
fn unrelated(): Real = assuming(first > 0, fn () => forward(alias, second))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        for binding in ["composed", "other_branch", "unrelated"] {
            let function = interpreter.eval_toplevel(binding).unwrap();
            let result = interpreter.apply(function, Vec::new(), Span::default());
            assert!(
                matches!(result, Ok(Value::Num(_))),
                "{mode:?} {binding}: {result:?}"
            );
        }
    }
}

#[test]
fn structural_scalar_contracts_use_exact_arithmetic_on_both_numeric_representations() {
    let source = r#"
@contract(requires = x*x + y/2 < 5, ensures = result == x+y)
fn sum_guarded(x: Real, y: Real): Real = x+y
fn accepted(): Real = sum_guarded(1, 2)
fn impossible(): Real = sum_guarded(3, 0)
@contract(requires = x/y >= 0)
fn quotient_guard(x: Real, y: Real): Real = x
fn undefined_quotient(): Real = quotient_guard(1, 0)
@jit
@contract(requires = x + 1 > x)
fn retain_large(x: Float): Float = x
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        for binding in ["accepted", "undefined_quotient"] {
            let function = interpreter.eval_toplevel(binding).unwrap();
            let result = interpreter.apply(function, Vec::new(), Span::default());
            assert!(
                matches!(result, Ok(Value::Num(_))),
                "{mode:?} {binding}: {result:?}"
            );
        }
        let function = interpreter.eval_toplevel("impossible").unwrap();
        let failure = interpreter
            .apply(function, Vec::new(), Span::default())
            .unwrap_err();
        assert_eq!(failure.code, "E0804");
        let function = interpreter.eval_toplevel("retain_large").unwrap();
        let large = 9_007_199_254_740_992.0;
        let result = interpreter
            .apply(function, vec![Value::float(large)], Span::default())
            .unwrap();
        assert_eq!(result.as_f64(), Some(large));
    }
}
