//! Generalized measure requests through the Aevia surface and evaluator IR.

use aevia_core::Interp;
use aevia_core::Mode;
use aevia_core::compile;
use aevia_core::sym::Fun;
use aevia_core::sym::Term;
use aevia_core::value::NumKind;
use aevia_core::value::Value;

fn report(value: Value) -> String {
    let Value::Variant(option) = value else {
        panic!("expected a diagnostic option, got {value:?}")
    };
    let [Value::Str(message)] = option.fields.as_slice() else {
        panic!("expected a diagnostic message")
    };
    message.to_string()
}

fn result_term(value: Value) -> Term {
    let Value::Variant(result) = value else {
        panic!("expected a measure result, got {value:?}")
    };
    assert_eq!(result.index, 0, "{result:?}");
    let [Value::Num(number)] = result.fields.as_slice() else {
        panic!("expected a formal scalar")
    };
    let NumKind::Sym(term) = &number.kind else {
        panic!("expected a formal integral")
    };
    term.as_ref().clone()
}

#[test]
fn triangle_joint_singularity_and_lexical_measures_in_ast_and_ir() {
    let source = r#"
let l = measure_lebesgue()
let mu = symbol("mu")
let other = symbol("mu")
fn unwrap_measure(result: Result<Real, MathError>): Real =
    match result with
        | Ok(answer) -> answer
        | Err(_) -> 0
fn triangle_slice(x: Real): Real = unwrap_measure(measure_integral(fn (y: Real) => sqrt(x-y), l, 0, x))
fn restricted_slice(x: Real): Real =
    let factor = restrict_measure(l, fn (y: Real) => y <= x)
    unwrap_measure(measure_integral(fn (y: Real) => sqrt(x-y), factor, 0, 1))
fn diagonal_slice(y: Real): Real = unwrap_measure(measure_integral(fn (x: Real) => 1/sqrt(abs(x-y)), l, 0, 1))
fn atomic_slice(y: Real): Real = unwrap_measure(measure_integral(fn (x: Real) => x-y, measure_atomic(0, 2), 0, 1))
fn named_slice(y: Real): Real = unwrap_measure(measure_integral(fn (x: Real) => 1, measure_named(mu), 0, 1))
let triangle = unwrap_measure(measure_integral(triangle_slice, l, 0, 1))
let restricted = unwrap_measure(measure_integral(restricted_slice, l, 0, 1))
let diagonal = unwrap_measure(measure_integral(diagonal_slice, l, 0, 1))
let atomic = unwrap_measure(measure_integral(atomic_slice, l, 0, 1))
let named = unwrap_measure(measure_integral(named_slice, measure_counting(), 0, 1))
let triangle_report = explain_interchange(triangle)
let restricted_report = explain_interchange(restricted)
let diagonal_report = explain_interchange(diagonal)
let atomic_report = explain_interchange(atomic)
fn explaining_named(): Option<String> = assuming(measure_sigma_finite(mu), fn () => explain_interchange(named))
let named_report = explaining_named()
let wrong_scope = assuming(measure_sigma_finite(other), fn () => explain_interchange(named))
let swapped = swap_measure_integrals(triangle)
let scoped_swap = assuming(measure_sigma_finite(mu), fn () => swap_measure_integrals(named))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let program = compile("general_measure.aev", source);
        assert!(
            !program.diagnostics.has_errors(),
            "{mode:?}: {:?}",
            program.diagnostics.items
        );
        let mut interpreter = Interp::new(&program.checked).with_mode(mode);
        let diagnostics = interpreter.load(program.module.as_ref().expect("module"));
        assert!(
            !diagnostics.has_errors(),
            "{mode:?}: {:?}",
            diagnostics.items
        );
        for binding in [
            "triangle_report",
            "restricted_report",
            "diagonal_report",
            "atomic_report",
        ] {
            let message = report(interpreter.eval_toplevel(binding).unwrap());
            assert!(message.contains("Fubini"), "{binding}: {message}");
        }
        assert!(report(interpreter.eval_toplevel("named_report").unwrap()).contains("Tonelli"));
        assert!(report(interpreter.eval_toplevel("wrong_scope").unwrap()).contains("sigma-finite"));
        let swapped = result_term(interpreter.eval_toplevel("swapped").unwrap());
        let aevia_rssn::Val::Term(handle) = aevia_core::kernel::term_val(&swapped).unwrap() else {
            panic!("expected the reversed measure product");
        };
        assert_eq!(
            aevia_rssn::kernel().structure(handle).unwrap().0,
            "measure_integral"
        );
        let guarded = result_term(interpreter.eval_toplevel("scoped_swap").unwrap());
        let Term::Fun(Fun::Guarded, conditions) = guarded else {
            panic!("the named measure requires its lexical premise");
        };
        let [condition, _, _] = conditions.as_slice() else {
            panic!("malformed scope guard")
        };
        let aevia_rssn::Val::Term(handle) = aevia_core::kernel::term_val(condition).unwrap() else {
            panic!("expected a measure condition")
        };
        assert_eq!(
            aevia_rssn::kernel().structure(handle).unwrap().0,
            "assumption_measure_sigma_finite"
        );
    }
}

#[test]
fn weighted_crossings_and_counting_atoms_in_ast_and_ir() {
    let source = r#"
let lebesgue = measure_lebesgue()
let counting = measure_counting()
fn unwrap_measure(result: Result<Real, MathError>): Real =
    match result with
        | Ok(answer) -> answer
        | Err(_) -> 0
fn crossing_slice(y: Real, k: Real): Real =
    let polynomial_weight = weight_measure(lebesgue, fn (x: Real) => 1+x*x)
    let region = restrict_measure(polynomial_weight, fn (x: Real) => x <= y)
    let gaussian = weight_measure(region, fn (x: Real) => exp(-((x-y)*(x-y)+k*k)))
    unwrap_measure(measure_integral(fn (x: Real) => 1/sqrt(abs(x*(x-y)*(x+y))), gaussian, -1, 1))
fn crossing_plane(k: Real): Real =
    unwrap_measure(measure_integral(fn (y: Real) => crossing_slice(y, k), lebesgue, -1, 1))
let weighted_counting = weight_measure(counting, fn (k: Real) => 1+k*k)
let crossing = unwrap_measure(measure_integral(crossing_plane, weighted_counting, -1, 1))
let crossing_report = explain_interchange(crossing)
let crossing_swap = swap_measure_integrals(crossing)
fn divergent_slice(k: Real): Real =
    let gaussian = weight_measure(lebesgue, fn (x: Real) => exp(-((x+k)*(x+k))))
    unwrap_measure(measure_integral(fn (x: Real) => 1/(cbrt(abs(x-k))*cbrt(abs(x-k))*cbrt(abs(x+k))*cbrt(abs(x+k))), gaussian, -1, 1))
let divergent = unwrap_measure(measure_integral(divergent_slice, counting, -1, 1))
let divergent_report = explain_interchange(divergent)
let divergent_swap = swap_measure_integrals(divergent)
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let program = compile("weighted_measure.aev", source);
        assert!(
            !program.diagnostics.has_errors(),
            "{mode:?}: {:?}",
            program.diagnostics.items
        );
        let mut interpreter = Interp::new(&program.checked).with_mode(mode);
        let diagnostics = interpreter.load(program.module.as_ref().expect("module"));
        assert!(
            !diagnostics.has_errors(),
            "{mode:?}: {:?}",
            diagnostics.items
        );
        let accepted = report(interpreter.eval_toplevel("crossing_report").unwrap());
        assert!(accepted.contains("Fubini"), "{mode:?}: {accepted}");
        let reversed = result_term(interpreter.eval_toplevel("crossing_swap").unwrap());
        let aevia_rssn::Val::Term(handle) = aevia_core::kernel::term_val(&reversed).unwrap() else {
            panic!("expected the reversed weighted product");
        };
        let kernel = aevia_rssn::kernel();
        assert_eq!(kernel.structure(handle).unwrap().0, "measure_integral");
        let decision = kernel
            .explain_measure_integral(handle, &Default::default())
            .unwrap();
        let aevia_rssn::deduction::MeasureIntegralDecision::Proven(proof) = decision else {
            panic!("the reversed weighted product must still be checkable: {decision:?}");
        };
        assert_eq!(
            proof
                .convergence_certificate()
                .unwrap()
                .joint_transverse_rank(),
            Some(2)
        );

        let rejected = report(interpreter.eval_toplevel("divergent_report").unwrap());
        assert!(
            rejected.contains("absolute integrability"),
            "{mode:?}: {rejected}"
        );
        let Value::Variant(error) = interpreter.eval_toplevel("divergent_swap").unwrap() else {
            panic!("expected a failure result");
        };
        assert_eq!(error.index, 1, "{mode:?}: {error:?}");
    }
}
