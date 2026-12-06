//! The typed finite joint measure builder in the AST and IR evaluators.

use aevia_core::Interp;
use aevia_core::Mode;
use aevia_core::compile;
use aevia_core::value::NumKind;
use aevia_core::value::Value;
use aevia_rssn::deduction::DisintegratedIntegralDecision;
use aevia_rssn::deduction::KernelVersion;
use aevia_rssn::deduction::Rational;

const SOURCE: &str = r#"
let lebesgue = measure_lebesgue()
let first = restrict_measure(lebesgue, fn (y: Real) => y <= 2)
let second = restrict_measure(weight_measure(lebesgue, fn (y: Real) => 2), fn (y: Real) => y >= 1)
fn unwrap_joint(result: Result<Real, MathError>): Real =
    match result with
        | Ok(answer) -> answer
        | Err(_) -> 0
fn g(x: Real, y: Real): Real = x*y
let joint = unwrap_joint(joint_measure_integral(g, [(0, first), (1, second), (0, measure_atomic(1,2)), (1, measure_atomic(1,1))], 0, 3))
let swapped = swap_measure_integrals(joint)
let report = explain_interchange(joint)
let mu = symbol("unresolved")
let unknown = unwrap_joint(joint_measure_integral(g, [(0, measure_named(mu))], 0, 1))
let failure = swap_measure_integrals(unknown)
"#;

fn handle(value: &Value) -> aevia_rssn::Sym {
    let Value::Num(number) = value else {
        panic!("expected symbolic integral")
    };
    let NumKind::Sym(term) = &number.kind else {
        panic!("expected an exact formal term")
    };
    let aevia_rssn::Val::Term(handle) = aevia_core::kernel::term_val(term).unwrap() else {
        panic!("expected an RSSN term handle");
    };
    handle
}

#[test]
fn finite_joint_measure_roundtrips_with_its_posterior_in_both_modes() {
    for mode in [Mode::Ast, Mode::Ir] {
        let program = compile("joint_measure.aev", SOURCE);
        assert!(
            !program.diagnostics.has_errors(),
            "{mode:?}: {:?}",
            program.diagnostics.items
        );
        let mut interpreter = Interp::new(&program.checked).with_mode(mode);
        let diagnostics = interpreter.load(program.module.as_ref().unwrap());
        assert!(
            !diagnostics.has_errors(),
            "{mode:?}: {:?}",
            diagnostics.items
        );
        let Value::Variant(report) = interpreter.eval_toplevel("report").unwrap() else {
            panic!("expected explanatory option")
        };
        assert!(
            matches!(report.fields.as_slice(), [Value::Str(report)] if report.contains("Fubini"))
        );
        let original = handle(&interpreter.eval_toplevel("joint").unwrap());
        let Value::Variant(result) = interpreter.eval_toplevel("swapped").unwrap() else {
            panic!("expected a result")
        };
        assert_eq!(result.index, 0, "{result:?}");
        let reverse = handle(&result.fields[0]);
        let kernel = aevia_rssn::kernel();
        let (outer, children) = kernel.structure(reverse).unwrap();
        assert_eq!(outer, "joint_observation_integral");
        assert_eq!(
            kernel.structure(children[0]).unwrap().0,
            "joint_label_posterior"
        );
        let context = Default::default();
        let DisintegratedIntegralDecision::Proven(proof) = kernel
            .explain_disintegrated_integral(original, &context)
            .unwrap()
        else {
            panic!("expected a proof")
        };
        assert!(
            kernel
                .check_disintegrated_integral(reverse, &context, &proof)
                .unwrap()
        );
        let KernelVersion::OnSupport(posterior) = proof
            .disintegration()
            .posterior_at(&Rational::from_integer(1.into()))
        else {
            panic!("expected the atomic posterior")
        };
        assert_eq!(posterior[0].weight, Rational::new(2.into(), 3.into()));
        let Value::Variant(failure) = interpreter.eval_toplevel("failure").unwrap() else {
            panic!("expected a failure result")
        };
        assert_eq!(failure.index, 1);
    }
}
