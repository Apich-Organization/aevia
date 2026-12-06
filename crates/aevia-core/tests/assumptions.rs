//! Source-level behavior of exact-real assumptions in both evaluators.

use std::collections::HashMap;

use aevia_core::Interp;
use aevia_core::Mode;
use aevia_core::compile;
use aevia_core::sym::Fun;
use aevia_core::sym::Term;
use aevia_core::value::NumKind;
use aevia_core::value::Value;
use aevia_syntax::Span;

#[test]
fn symbolic_truth_does_not_bypass_the_runtime_selector() {
    let source = r#"let f = symfun2("f")
let x = symbol("x")
let p = c1(f)
let unresolved = by_cases(p || !p, fn () => 17, fn () => 23)
let original = by_cases(x > 0 && (p || !p), fn () => 17, fn () => 23)
let simplified = assuming(x > 0, fn () => simplify(original))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        for binding in ["unresolved", "original", "simplified"] {
            let value = value(&mut interpreter, binding);
            let term = term(&value);
            let aevia_rssn::Val::Term(handle) = aevia_core::kernel::term_val(term).unwrap() else {
                panic!("{mode:?} {binding}: expected a piecewise term");
            };
            let kernel = aevia_rssn::kernel();
            assert_eq!(kernel.structure(handle).unwrap().0, "exact_ite");
            let input = [("x".to_owned(), 1.0)];
            assert_eq!(kernel.eval(handle, &input), None, "{mode:?} {binding}");
            assert!(
                term.eval(&HashMap::from(input)).is_err(),
                "{mode:?} {binding}"
            );
        }
    }
}

#[test]
fn guards_from_checked_equalities_keep_the_relevant_conjunct() {
    let source = r#"let f = symfun2("f")
let x = symbol("x")
let refined = assuming(x > 0 && c1(f), fn () => simplify(sqrt(x^2)))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        let value = interpreter.eval_toplevel("refined").unwrap();
        let term = term(&value);
        let Term::Fun(Fun::Guarded, args) = term else {
            panic!("expected an explicit fallback")
        };
        let [condition, _, _] = args.as_slice() else {
            panic!("malformed guarded term")
        };
        let aevia_rssn::Val::Term(guard) = aevia_core::kernel::term_val(condition).unwrap() else {
            panic!("expected exact guard")
        };
        let kernel = aevia_rssn::kernel();
        assert_eq!(
            kernel.eval_exact_predicate(guard, &[("x", 2.0)]),
            Some(true),
            "{mode:?}"
        );
        assert_eq!(
            kernel.eval_exact_predicate(guard, &[("x", -2.0)]),
            Some(false),
            "{mode:?}"
        );
        assert_eq!(term.eval(&HashMap::from([("x".to_owned(), -2.0)])), Ok(2.0));
    }
}

fn load(
    source: &str,
    mode: Mode,
) -> Interp {
    let compilation = compile("assumptions.aev", source);
    assert!(
        !compilation.diagnostics.has_errors(),
        "{mode:?}: {:?}",
        compilation.diagnostics.items
    );
    let mut interp = Interp::new(&compilation.checked).with_mode(mode);
    let diagnostics = interp.load(compilation.module.as_ref().expect("parsed module"));
    assert!(
        !diagnostics.has_errors(),
        "{mode:?}: {:?}",
        diagnostics.items
    );
    interp
}

fn value(
    interp: &mut Interp,
    name: &str,
) -> Value {
    interp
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

fn guarded_arms(value: &Value) -> (&Term, &Term) {
    let original = term(value);
    let Term::Fun(Fun::Guarded, arguments) = original else {
        panic!("expected guarded symbolic result, got {original:?}");
    };
    let [_, when_true, when_false] = arguments.as_slice() else {
        panic!("expected a condition and two branches");
    };
    (when_true, when_false)
}

#[test]
fn scoped_calculus_closures_evaluate_the_ordinary_fallback_at_the_argument() {
    let source = r#"let p = symbol("p")
let ordinary = assuming(p > 0, fn () => diff(fn (t: Real) => t^2))
let d = assuming(p > 0, fn () => diff(fn (t: Real) => sqrt(p^2) * t^2))
let i = assuming(p > 0, fn () => antiderivative(fn (t: Real) => sqrt(p^2) * t^2))
let base = ordinary(3)
let d_pos = subst(p, 2, d(3))
let d_neg = subst(p, -2, d(3))
let i_pos = subst(p, 2, i(3))
let i_neg = subst(p, -2, i(3))
let constant = approx(assuming(p > 0, fn () => simplify(2 + 3)))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        let observed = ["base", "d_pos", "d_neg", "i_pos", "i_neg"]
            .map(|name| value(&mut interp, name).as_f64());
        assert_eq!(
            observed,
            [Some(6.0), Some(12.0), Some(12.0), Some(18.0), Some(18.0)],
            "{mode:?}"
        );
        assert!(
            matches!(value(&mut interp, "constant"), Value::Variant(result)
            if result.name == "Ok" && result.fields.first().and_then(Value::as_f64) == Some(5.0))
        );
    }
}

#[test]
fn source_symbol_spelling_cannot_impersonate_lexical_identity() {
    let source = r#"let first = symbol("x")
let second = symbol("x")
let literal = symbol("x#2")
let coordinate = symbol("x#diff1")
let refined = assuming(second > 0, fn () => simplify(sqrt(literal^2)))
let independence = subst(literal, -3, refined)
let d = diff(fn (x: Real) => coordinate * x)
let outside = subst(coordinate, 42, d(2))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        let second = value(&mut interp, "second");
        let literal = value(&mut interp, "literal");
        assert_ne!(term(&second), term(&literal));
        assert_eq!(aevia_core::value::show(&literal), "x#2");
        assert_eq!(value(&mut interp, "independence").as_f64(), Some(3.0));
        assert_eq!(value(&mut interp, "outside").as_f64(), Some(42.0));
    }
}

#[test]
fn guarded_values_keep_exact_lazy_semantics_in_kernel_round_trips() {
    let variable = Term::Sym("x".to_owned());
    let condition = Term::fun(
        Fun::Other("gt"),
        vec![Term::add(variable, Term::int(1)), Term::Sym("y".to_owned())],
    );
    let refinement = Term::fun(Fun::Guarded, vec![condition, Term::int(19), Term::int(23)]);
    let encoded = aevia_core::kernel::term_val(&refinement).expect("encode refinement");
    let foreign = aevia_core::kernel::term_of(&encoded).expect("decode symbolic handle");
    for term in [refinement, foreign] {
        assert_eq!(
            term.eval(&HashMap::from([
                ("x".to_owned(), 1e30),
                ("y".to_owned(), 1e30)
            ])),
            Ok(19.0)
        );
        assert_eq!(
            term.eval(&HashMap::from([
                ("x".to_owned(), f64::INFINITY),
                ("y".to_owned(), 1e30)
            ])),
            Ok(23.0)
        );
        assert_eq!(term.eval(&HashMap::new()), Ok(23.0));
    }
}

#[test]
fn relational_assumptions_enable_rewrites_and_keep_a_fallback() {
    let source = r#"let x = symbol("x")
let y = symbol("y")
let original = sqrt(x^2)
let before = eval(original)
let guarded = assuming(x > y, fn () => assuming(y > 1, fn () => simplify(original)))
let after = simplify(original)
let inside = subst(y, 2, subst(x, 4, guarded))
let wrong_order = subst(y, 2, subst(x, -4, guarded))
let wrong_bound = subst(y, -3, subst(x, -2, guarded))
let ordinary = assuming(x > y, fn () => assuming(y > 1, fn () => decide(x > 0)))
let unconditional = decide(x^2 >= 0)
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        let original = value(&mut interp, "original");
        let symbol = value(&mut interp, "x");
        let before = value(&mut interp, "before");
        let after = value(&mut interp, "after");
        assert_ne!(term(&before), term(&symbol), "{mode:?}");
        assert_eq!(term(&before), term(&after), "{mode:?}");

        let guarded = value(&mut interp, "guarded");
        let (candidate, fallback) = guarded_arms(&guarded);
        assert_eq!(candidate, term(&symbol), "{mode:?}");
        assert_eq!(fallback, term(&original), "{mode:?}");

        for (binding, expected) in [("inside", 4.0), ("wrong_order", 4.0), ("wrong_bound", 2.0)] {
            assert_eq!(
                value(&mut interp, binding).as_f64(),
                Some(expected),
                "{mode:?} {binding}"
            );
        }
        assert!(
            matches!(value(&mut interp, "ordinary"), Value::Variant(option) if option.name == "None")
        );
        assert!(
            matches!(value(&mut interp, "unconditional"), Value::Variant(option) if matches!(option.fields.as_slice(), [Value::Bool(true)]))
        );
    }
}

#[test]
fn contradictory_assumptions_restore_the_interpreter_scope() {
    let source = r#"let x = symbol("x")
let y = symbol("y")
fn contradiction(): Real =
    assuming(x > y, fn () => assuming(y > 1, fn () => assuming(x <= 1, fn () => eval(sqrt(x^2)))))
fn probe(): Real = simplify(sqrt(x^2))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        let probe = value(&mut interp, "probe");
        let before = interp
            .apply(probe.clone(), Vec::new(), Span::default())
            .expect("probe before");
        let contradiction = value(&mut interp, "contradiction");
        let error = interp
            .apply(contradiction, Vec::new(), Span::default())
            .expect_err("inconsistent context");
        assert_eq!(error.code, "E0804", "{mode:?}");
        let after = interp
            .apply(probe, Vec::new(), Span::default())
            .expect("probe after");
        assert_eq!(term(&after), term(&before), "{mode:?}");
    }
}

#[test]
fn same_named_symbols_and_piecewise_branches_substitute_independently() {
    let source = r#"let x = symbol("shared")
let y = symbol("shared")
let scoped = assuming(x > 0, fn () => assuming(y < 0, fn () => eval(sqrt(y^2))))
let obeys = subst(x, 2, subst(y, -3, scoped))
let violates = subst(x, 2, subst(y, 3, scoped))
let cases = by_cases(x > 0, fn () => 10, fn () => 20)
let positive = subst(x, 2, cases)
let nonpositive = subst(x, 0, cases)
let one: Real = 1
let chosen = by_cases(one > 0, fn () => 31, fn () => 47)
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        let x = value(&mut interp, "x");
        let y = value(&mut interp, "y");
        let (Term::Sym(first), Term::Sym(second)) = (term(&x), term(&y)) else {
            panic!("expected two free symbols");
        };
        assert_ne!(first, second, "{mode:?}");
        let scoped = value(&mut interp, "scoped");
        let (candidate, _) = guarded_arms(&scoped);
        let bindings = HashMap::from([(first.clone(), 2.0), (second.clone(), 3.0)]);
        assert_eq!(
            candidate.eval(&bindings),
            Ok(-3.0),
            "{mode:?}: selected a negative-root rewrite for y"
        );

        for (binding, expected) in [
            ("obeys", 3.0),
            ("violates", 3.0),
            ("positive", 10.0),
            ("nonpositive", 20.0),
            ("chosen", 31.0),
        ] {
            assert_eq!(
                value(&mut interp, binding).as_f64(),
                Some(expected),
                "{mode:?} {binding}"
            );
        }
    }
}

#[test]
fn compound_premises_cross_the_source_and_kernel_boundary() {
    let source = r#"let x = symbol("x")
let y = symbol("y")
let disjunctive = assuming((x > 1) || (x > 2), fn () => simplify(sqrt(x^2)))
let with_nonpositive_path = assuming((x > 1) || (y > 2), fn () => simplify(sqrt(x^2)))
let selected = by_cases((x < 0) || (y > 1), fn () => 10, fn () => 20)
let first_alt = subst(y, 0, subst(x, -1, selected))
let second_alt = subst(y, 2, subst(x, 1, selected))
let neither_alt = subst(y, 0, subst(x, 1, selected))
let exhaustive = decide((x > y) || (x <= y))
fn contradiction(): Real =
    assuming((x > 0) || (y > 0), fn () => assuming((x <= 0) && (y <= 0), fn () => eval(sqrt(x^2))))
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        let x = value(&mut interp, "x");
        let result = value(&mut interp, "disjunctive");
        let (candidate, _) = guarded_arms(&result);
        assert_eq!(candidate, term(&x), "{mode:?}");
        let result = value(&mut interp, "with_nonpositive_path");
        if let Term::Fun(Fun::Guarded, _) = term(&result) {
            let (candidate, _) = guarded_arms(&result);
            assert_ne!(candidate, term(&x), "{mode:?}");
        } else {
            assert_ne!(term(&result), term(&x), "{mode:?}");
        }
        for (binding, expected) in [
            ("first_alt", 10.0),
            ("second_alt", 10.0),
            ("neither_alt", 20.0),
        ] {
            assert_eq!(
                value(&mut interp, binding).as_f64(),
                Some(expected),
                "{mode:?}"
            );
        }
        assert!(matches!(
            value(&mut interp, "exhaustive"),
            Value::Variant(option) if matches!(option.fields.as_slice(), [Value::Bool(true)])
        ));
        let contradiction = value(&mut interp, "contradiction");
        assert_eq!(
            interp
                .apply(contradiction, Vec::new(), Span::default())
                .expect_err("the local conjunction closes both alternatives")
                .code,
            "E0804"
        );
    }
}

#[test]
fn unknown_guard_preserves_the_original_value() {
    let condition = Term::fun(Fun::Other("gt"), vec![Term::Sym("x".into()), Term::int(0)]);
    let candidate = Term::Sym("unbound".into());
    let original = Term::int(7);
    let guarded = Term::fun(
        Fun::Guarded,
        vec![condition.clone(), candidate.clone(), original.clone()],
    );
    let piecewise = Term::fun(Fun::ExactIte, vec![condition, candidate, original]);
    assert_eq!(guarded.eval(&HashMap::new()), Ok(7.0));
    assert!(piecewise.eval(&HashMap::new()).is_err());
}

#[test]
fn source_piecewise_conditions_keep_exact_three_valued_semantics_across_the_bridge() {
    let source = r#"let x = symbol("x")
let y = symbol("y")
let z = symbol("z")
let plain = by_cases(x > 0, fn () => 17, fn () => 23)
let disjunction = by_cases(x > 0 || y > 0, fn () => 17, fn () => 23)
let conjunction = by_cases(x > 0 && y > 0, fn () => 17, fn () => 23)
let rounding = by_cases(x + 1 > y, fn () => 17, fn () => 23)
let cancelled = by_cases(x + y > x, fn () => 17, fn () => 23)
let cancelled_or = by_cases(x + y > x || z > 0, fn () => 17, fn () => 23)
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        for (binding, inputs, expected) in [
            ("plain", vec![("x", f64::INFINITY)], None),
            ("plain", vec![("x", f64::NAN)], None),
            ("plain", vec![("x", 1.0), ("unused", f64::NAN)], Some(17.0)),
            ("disjunction", vec![("x", 1.0)], Some(17.0)),
            (
                "disjunction",
                vec![("x", 1.0), ("y", f64::INFINITY)],
                Some(17.0),
            ),
            ("disjunction", vec![("x", -1.0)], None),
            ("disjunction", vec![("x", -1.0), ("y", -1.0)], Some(23.0)),
            ("conjunction", vec![("x", -1.0)], Some(23.0)),
            (
                "conjunction",
                vec![("x", f64::NAN), ("y", -1.0)],
                Some(23.0),
            ),
            ("conjunction", vec![("x", 1.0)], None),
            ("rounding", vec![("x", 1e30), ("y", 1e30)], Some(17.0)),
            ("cancelled", vec![("y", 1.0)], None),
            ("cancelled", vec![("x", f64::INFINITY), ("y", 1.0)], None),
            ("cancelled", vec![("x", 1e30), ("y", 1.0)], Some(17.0)),
            ("cancelled_or", vec![("z", 1.0)], Some(17.0)),
            ("cancelled_or", vec![("z", -1.0)], None),
        ] {
            let value = value(&mut interpreter, binding);
            let local = term(&value);
            assert!(matches!(local, Term::Fun(Fun::ExactIte, _)));
            let encoded = aevia_core::kernel::term_val(local).expect("encode piecewise");
            let aevia_rssn::Val::Term(handle) = &encoded else {
                panic!("expected piecewise handle");
            };
            assert_eq!(
                aevia_rssn::kernel().structure(*handle).unwrap().0,
                "exact_ite"
            );
            let foreign = aevia_core::kernel::term_of(&encoded).expect("decode piecewise");
            let bindings = inputs
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value))
                .collect();
            for formula in [local, &foreign] {
                assert_eq!(
                    formula.eval(&bindings).ok(),
                    expected,
                    "{mode:?} {binding}: {formula:?}"
                );
            }
        }
    }
}
