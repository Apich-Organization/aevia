//! Analytic assumptions through ordinary source expressions in each evaluator.

use std::collections::HashMap;

use aevia_core::Interp;
use aevia_core::Mode;
use aevia_core::compile;
use aevia_core::sym::Fun;
use aevia_core::sym::Term;
use aevia_core::value::NumKind;
use aevia_core::value::Proposition;
use aevia_core::value::Value;
use aevia_rssn::Val;
use aevia_rssn::deduction::AnalyticPredicate;
use aevia_rssn::deduction::Predicate;
use aevia_syntax::Span;

fn load(
    source: &str,
    mode: Mode,
) -> Interp {
    let program = compile("analytic_assumptions.aev", source);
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
    interpreter
}

fn value(
    interpreter: &mut Interp,
    name: &str,
) -> Value {
    interpreter
        .eval_toplevel(name)
        .unwrap_or_else(|error| panic!("{name}: {error:?}"))
}

fn term(value: &Value) -> &Term {
    if let Value::Num(number) = value
        && let NumKind::Sym(term) = &number.kind
    {
        return term;
    }
    panic!("expected a symbolic value, got {value:?}");
}

fn operator(term: &Term) -> String {
    let aevia_rssn::Val::Term(handle) = aevia_core::kernel::term_val(term).expect("encode term")
    else {
        panic!("no kernel operator for {term:?}");
    };
    aevia_rssn::kernel().structure(handle).expect("operator").0
}

fn guard(value: &Value) -> (&Term, &Term, &Term) {
    let Term::Fun(Fun::Guarded, args) = term(value) else {
        panic!("expected a guarded result, got {value:?}");
    };
    let [condition, candidate, fallback] = args.as_slice() else {
        panic!("malformed guard");
    };
    (condition, candidate, fallback)
}

fn math_output(value: Value) -> Value {
    if let Value::Variant(result) = &value
        && result.name == "Ok"
        && let [output] = result.fields.as_slice()
    {
        return output.clone();
    }
    panic!("expected a successful calculus result, got {value:?}");
}

#[test]
fn analytic_atoms_refer_to_callable_identity_and_keep_their_connectives() {
    let source = r#"let constructor = symfun2
let f = constructor("f")
let g = constructor("f")
let alias = f
let same = c1(f) == c1(alias)
let distinct = c1(f) != c1(g)
let condition = c1(f) && (!continuous(g) || geometric_majorant(alias, 0, 0, 1, 2, 0.5))
let decision = decide(continuous(f))
let x = symbol("x")
let branches = by_cases(continuous(f) || x > 0, fn () => 17, fn () => 23)
fn spoof(): Prop = c1(fn (x: Real, y: Real) => x + y)
fn invalid(): Prop = geometric_majorant(f, 0, 0, 1, 2, 1)
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        for binding in ["same", "distinct"] {
            assert!(
                matches!(value(&mut interpreter, binding), Value::Bool(true)),
                "{mode:?} {binding}"
            );
        }
        let Value::Prop(proposition) = value(&mut interpreter, "condition") else {
            panic!("expected proposition");
        };
        let Proposition::And(left, right) = &proposition.proposition else {
            panic!("expected a conjunction");
        };
        let Proposition::Analytic(AnalyticPredicate::C1Binary(f)) = &left.proposition else {
            panic!("expected C1 atom");
        };
        let Proposition::Or(left, right) = &right.proposition else {
            panic!("expected a disjunction");
        };
        let Proposition::Not(inner) = &left.proposition else {
            panic!("expected a negation");
        };
        let Proposition::Analytic(AnalyticPredicate::ContinuousBinary(g)) = &inner.proposition
        else {
            panic!("expected a continuity atom");
        };
        let Proposition::Analytic(AnalyticPredicate::GeometricMajorant(bound)) = &right.proposition
        else {
            panic!("expected a geometric-majorant atom");
        };
        assert_ne!(f, g);
        assert_eq!(f.as_ref(), bound.function());
        assert!(
            matches!(value(&mut interpreter, "decision"), Value::Variant(option) if option.name == "None")
        );

        let branches = value(&mut interpreter, "branches");
        let encoded = aevia_core::kernel::term_val(term(&branches)).expect("encode condition");
        let foreign = aevia_core::kernel::term_of(&encoded).expect("decode condition");
        for condition in [term(&branches), &foreign] {
            assert_eq!(
                condition.eval(&HashMap::from([
                    ("x".into(), 1.0),
                    ("unused".into(), f64::NAN)
                ])),
                Ok(17.0)
            );
        }

        for (binding, code) in [("spoof", "E0302"), ("invalid", "E0804")] {
            let function = value(&mut interpreter, binding);
            let error = interpreter
                .apply(function, Vec::new(), Span::default())
                .expect_err(binding);
            assert_eq!(error.code, code, "{mode:?} {binding}: {error:?}");
        }
    }
}

#[test]
fn fixed_interval_differentiation_checks_a_scoped_c1_premise() {
    let source = r#"let f = symfun2("f")
let other = symfun2("f")
let p = symbol("p")
fn integrated(x: Real): Real =
    match defint(fn (t: Real) => f(x, t), 0, 1) with
        | Ok(result) -> result
        | Err(_) -> 0
let ordinary = diff_at(integrated, p)
let unrelated = assuming(c1(other), fn () => diff_at(integrated, p))
let insufficient = assuming(c1(f) || c1(other), fn () => diff_at(integrated, p))
let local = assuming(c1(f), fn () => diff_at(integrated, p))
let after = diff_at(integrated, p)
let missing = explain_interchange(ordinary)
let proven = assuming(c1(f), fn () => explain_interchange(ordinary))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        for binding in ["ordinary", "unrelated", "insufficient", "after"] {
            assert_eq!(
                operator(term(&value(&mut interpreter, binding))),
                "diff",
                "{mode:?} {binding}"
            );
        }
        let local = value(&mut interpreter, "local");
        let (premise, candidate, fallback) = guard(&local);
        let aevia_rssn::Val::Term(condition) =
            aevia_core::kernel::term_val(premise).expect("condition")
        else {
            panic!("expected a structured guard");
        };
        fn requires_c1(predicate: &Predicate) -> bool {
            match predicate {
                | Predicate::Analytic(AnalyticPredicate::C1Binary(_)) => true,
                | Predicate::And(a, b) => requires_c1(a) || requires_c1(b),
                | _ => false,
            }
        }
        assert!(
            aevia_rssn::kernel()
                .exact_predicate(condition)
                .as_ref()
                .is_some_and(requires_c1)
        );
        assert_eq!(operator(candidate), "defint");
        assert_eq!(operator(fallback), "diff");
        for (binding, fragment) in [("missing", "Declare c1(f)"), ("proven", "Verified")] {
            let report = value(&mut interpreter, binding);
            assert!(
                matches!(report, Value::Variant(option) if option.name == "Some"
                && matches!(option.fields.as_slice(), [Value::Str(text)] if text.contains(fragment)))
            );
        }
    }
}

#[test]
fn numeric_application_of_a_held_calculus_result_keeps_its_coordinate() {
    let source = r#"let f = symfun2("f")
let ordinary = diff_at(fn (t: Real) => f(t, t), 3)
let polynomial = diff_at(fn (t: Real) => t^2, 3)
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        let ordinary = value(&mut interpreter, "ordinary");
        let Val::Term(handle) = aevia_core::kernel::term_val(term(&ordinary)).unwrap() else {
            panic!("expected a formal point evaluation");
        };
        let kernel = aevia_rssn::kernel();
        let (op, children) = kernel.structure(handle).unwrap();
        assert_eq!(op, "evaluate_at", "{mode:?}");
        let [body, variable, point] = children.as_slice() else {
            panic!("expected three operands")
        };
        let (op, original) = kernel.structure(*body).unwrap();
        assert_eq!(op, "diff");
        assert_eq!(original.get(1), Some(variable));
        assert_eq!(kernel.text(*point), "3");
        assert_eq!(value(&mut interpreter, "polynomial").as_f64(), Some(6.0));
    }
}

#[test]
fn mixed_algebraic_and_transcendental_antiderivative_runs_from_source() {
    let source = r#"let f = antiderivative(fn (x: Real) => x*exp(atan(x))/(1+x^2)^(3/2))
let minus_two = approx(f(-2))
let zero = approx(f(0))
let three = approx(f(3))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        for (binding, x) in [("minus_two", -2.0_f64), ("zero", 0.0), ("three", 3.0)] {
            let actual = math_output(value(&mut interpreter, binding));
            let y = actual.as_f64().expect("a numeric antiderivative");
            let expected = (x - 1.0) * x.atan().exp() / (2.0 * (1.0 + x * x).sqrt());
            assert!((y - expected).abs() <= 1e-12, "{mode:?} at {x}: {actual:?}");
        }
    }
}

#[test]
fn explains_repeated_integral_order_under_lexical_continuity() {
    let source = r#"let f = symfun2("f")
fn inner(y: Real): Real =
    match defint(fn (x: Real) => f(x,y), 1, 0) with
        | Ok(result) -> result
        | Err(_) -> 0
fn moving(y: Real): Real =
    match defint(fn (x: Real) => f(x,y), 0, y) with
        | Ok(result) -> result
        | Err(_) -> 0
fn report(result: Result<Real, MathError>): Option<String> =
    match result with
        | Ok(value) -> explain_interchange(value)
        | Err(_) -> None
let ordinary = defint(inner, 0, 1)
let dependent = defint(moving, 0, 1)
let missing = report(ordinary)
let proven = assuming(continuous(f), fn () => report(ordinary))
let rejected = assuming(continuous(f), fn () => report(dependent))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        for (binding, fragment) in [
            ("missing", "Declare continuous(f)"),
            ("proven", "Verified"),
            ("rejected", "independent of the outer integration variable"),
        ] {
            let report = value(&mut interpreter, binding);
            assert!(
                matches!(&report, Value::Variant(option) if option.name == "Some"
                && matches!(option.fields.as_slice(), [Value::Str(text)] if text.contains(fragment))),
                "{mode:?} {binding}: {report:?}"
            );
        }
    }
}

#[test]
fn tonelli_requires_joint_measurability_and_nonnegativity_on_an_unbounded_product() {
    let source = r#"let f = symfun2("f")
let unrelated = symfun2("f")
fn inner(y: Real): Real =
    match lebesgue_integral(fn (x: Real) => f(x,y), 0, oo) with
        | Ok(result) -> result
        | Err(_) -> 0
fn report(result: Result<Real, MathError>): Option<String> =
    match result with
        | Ok(value) -> explain_interchange(value)
        | Err(_) -> None
let ordinary = counting_integral(inner, 0, oo)
let signed = lebesgue_integral(inner, 0, oo)
let missing_measurability = assuming(nonnegative(f), fn () => report(ordinary))
let missing_sign = assuming(measurable(f) && nonnegative(unrelated), fn () => report(ordinary))
let verified = assuming(measurable(f) && nonnegative(f), fn () => report(ordinary))
let fubini = assuming(absolutely_integrable(f), fn () => report(signed))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        for (binding, fragment) in [
            ("missing_measurability", "Declare measurable(f)"),
            ("missing_sign", "nonnegative integrand"),
            ("verified", "Verified by Tonelli"),
            ("fubini", "Fubini"),
        ] {
            let report = value(&mut interpreter, binding);
            assert!(
                matches!(&report, Value::Variant(option) if option.name == "Some"
                && matches!(option.fields.as_slice(), [Value::Str(text)] if text.contains(fragment))),
                "{mode:?} {binding}: {report:?}"
            );
        }
    }
}

#[test]
fn convergence_diagnostics_analyze_the_callback_before_any_closed_form() {
    let source = r#"let algebraic_tail = explain_convergence(fn (x: Real) => 1/(1+x^2), -oo, oo)
let harmonic_tail = explain_convergence(fn (x: Real) => 1/x, 1, oo)
let geometric_tail = explain_series_convergence(fn (k: Real) => (1/2)^k, 0, oo)
let finite_endpoint = explain_convergence(fn (x: Real) => 1/sqrt(x), 0, 1)
let oscillatory_tail = explain_convergence(fn (x: Real) => sin(x)/x, 1, oo)
let alternating_tail = explain_series_convergence(fn (k: Real) => (-1)^k/k, 1, oo)
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        for (binding, fragment) in [
            ("algebraic_tail", "Absolute convergence"),
            ("harmonic_tail", "Divergence"),
            ("geometric_tail", "Absolute convergence"),
            ("finite_endpoint", "Absolute convergence"),
            ("oscillatory_tail", "Conditional convergence"),
            ("alternating_tail", "Conditional convergence"),
        ] {
            let report = value(&mut interpreter, binding);
            assert!(
                matches!(&report, Value::Variant(option) if option.name == "Some"
                && matches!(option.fields.as_slice(), [Value::Str(text)] if text.contains(fragment))),
                "{mode:?} {binding}: {report:?}"
            );
        }
    }
}

#[test]
fn geometric_majorant_and_continuity_unlock_termwise_integration() {
    let source = r#"let f = symfun2("f")
let continuous_terms = continuous(f)
let bound = geometric_majorant(f, 0, 0, 1, 2, 0.5)
fn integral(): Result<Real, MathError> = defint(fn (t: Real) => sum(fn (k: Real) => f(k, t), 0, oo), 0, 1)
fn direct_sum(): Real = sum(fn (k: Real) => f(k, 0), 0, oo)
let ordinary = integral()
let insufficient = assuming(bound, integral)
let local = assuming(continuous_terms && bound, integral)
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        for binding in ["ordinary", "insufficient"] {
            let result = math_output(value(&mut interpreter, binding));
            assert_eq!(operator(term(&result)), "defint", "{mode:?} {binding}");
        }
        let result = math_output(value(&mut interpreter, "local"));
        let (premise, candidate, fallback) = guard(&result);
        let aevia_rssn::Val::Term(condition) =
            aevia_core::kernel::term_val(premise).expect("condition")
        else {
            panic!("expected structured conditions");
        };
        let Some(Predicate::And(left, right)) = aevia_rssn::kernel().exact_predicate(condition)
        else {
            panic!("expected a conjunction in the kernel");
        };
        assert!(matches!(
            left.as_ref(),
            Predicate::Analytic(AnalyticPredicate::ContinuousBinary(_))
        ));
        assert!(matches!(
            right.as_ref(),
            Predicate::Analytic(AnalyticPredicate::GeometricMajorant(_))
        ));
        assert_eq!(operator(candidate), "sum");
        assert_eq!(operator(fallback), "defint");

        let direct = value(&mut interpreter, "direct_sum");
        let failure = interpreter
            .apply(direct, Vec::new(), Span::default())
            .expect_err("direct sum still requires a closed form");
        assert_eq!(failure.code, "E0808", "{mode:?}");
    }
}
