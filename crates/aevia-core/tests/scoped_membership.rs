//! Source membership guards through the AST, Core IR and RSSN round trip.

use std::collections::HashMap;

use aevia_core::Interp;
use aevia_core::Mode;
use aevia_core::compile;
use aevia_core::sym::Fun;
use aevia_core::sym::Term;
use aevia_core::value::NumKind;
use aevia_core::value::Value;
use aevia_syntax::Span;

const CONCRETE: &str = r#"let integer_real: Bool = is_real(3)
let integer_member: Bool = is_integer(3)
let float_real: Bool = is_real(2.5)
let float_integer: Bool = is_integer(2.5)
let rational_integer = decide(is_integer(3 / 2))
let infinite_real = decide(is_real(oo))
let x = symbol("x")
let ordinary_verdict = assuming(is_integer(x), fn () => decide(is_integer(x)))
"#;

const LEXICAL: &str = r#"let n = symbol("n")
let other = symbol("n")
let f = symfun2("f")
let original = floor(n)
let scoped = assuming(is_integer(n) && c1(f), fn () => simplify(original))
let disjunctive = assuming(is_integer(n) || is_integer(other), fn () => simplify(original))
let shadow = assuming(is_integer(other), fn () => simplify(original))
let finite = assuming(is_real(n), fn () => simplify(sqrt(n^2)))
"#;

const SELECTORS: &str = r#"let x = symbol("x")
let y = symbol("y")
let precise = by_cases(is_integer((x + 1) / 2), fn () => 17, fn () => 23)
let partial = by_cases(is_integer(x) || is_real(y), fn () => 17, fn () => 23)
let tautology = simplify(by_cases(is_real(x) || !is_real(x), fn () => 17, fn () => 23))
let finite = by_cases(is_real(x), fn () => 17, fn () => 23)
"#;

const CONTRADICTION: &str = r#"let x = symbol("x")
fn contradictory(): Real = assuming(is_integer(x), fn () => assuming(!is_real(x), fn () => simplify(floor(x))))
"#;

fn load(
    source: &str,
    mode: Mode,
) -> Interp {
    let compilation = compile("memberships.aev", source);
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

fn term(value: &Value) -> &Term {
    if let Value::Num(number) = value
        && let NumKind::Sym(term) = &number.kind
    {
        return term;
    }
    panic!("expected a symbolic value, got {value:?}");
}

fn native(term: &Term) -> aevia_rssn::Sym {
    let aevia_rssn::Val::Term(sym) = aevia_core::kernel::term_val(term).unwrap() else {
        panic!("expected a retained term")
    };
    sym
}

fn runtime(
    term: &Term,
    data: &[(&str, f64)],
    expected: Option<f64>,
) {
    let bindings: Vec<_> = data
        .iter()
        .map(|(name, value)| ((*name).to_owned(), *value))
        .collect();
    assert_eq!(aevia_rssn::kernel().eval(native(term), &bindings), expected);
    assert_eq!(term.eval(&HashMap::from_iter(bindings)).ok(), expected);
}

#[test]
fn real_and_integer_memberships_use_static_numeric_representations() {
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(CONCRETE, mode);
        for (binding, expected) in [
            ("integer_real", true),
            ("integer_member", true),
            ("float_real", true),
            ("float_integer", false),
        ] {
            assert!(
                matches!(interp.eval_toplevel(binding).unwrap(), Value::Bool(value) if value == expected)
            );
        }
        let Value::Variant(fractional) = interp.eval_toplevel("rational_integer").unwrap() else {
            panic!("expected Option")
        };
        assert!(matches!(fractional.fields.as_slice(), [Value::Bool(false)]));
        let Value::Variant(infinite) = interp.eval_toplevel("infinite_real").unwrap() else {
            panic!("expected Option")
        };
        assert!(matches!(infinite.fields.as_slice(), [Value::Bool(false)]));
        let Value::Variant(conditional) = interp.eval_toplevel("ordinary_verdict").unwrap() else {
            panic!("expected Option")
        };
        assert!(
            conditional.fields.is_empty(),
            "an assumption cannot escape as Bool"
        );
    }
}

#[test]
fn symbolic_domains_normalize_locally_and_replay_only_the_checked_guard() {
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(LEXICAL, mode);
        let original = interp.eval_toplevel("original").unwrap();
        let scoped = interp.eval_toplevel("scoped").unwrap();
        let Term::Fun(Fun::Guarded, args) = term(&scoped) else {
            panic!("expected integer refinement")
        };
        let [condition, candidate, fallback] = args.as_slice() else {
            panic!("expected guarded operands")
        };
        assert!(matches!(candidate, Term::Sym(_)));
        assert_eq!(fallback, term(&original));
        let condition = native(condition);
        let kernel = aevia_rssn::kernel();
        assert_eq!(kernel.structure(condition).unwrap().0, "assumption_integer");
        assert_eq!(
            kernel.eval_exact_predicate(condition, &[("n", 3.0)]),
            Some(true)
        );
        assert_eq!(
            kernel.eval_exact_predicate(condition, &[("n", 3.5)]),
            Some(false)
        );
        runtime(term(&scoped), &[("n", 3.5)], Some(3.0));
        for name in ["disjunctive", "shadow"] {
            let value = interp.eval_toplevel(name).unwrap();
            assert_eq!(
                kernel.structure(native(term(&value))).unwrap(),
                kernel.structure(native(term(&original))).unwrap(),
            );
            runtime(term(&value), &[("n", 3.5)], Some(3.0));
        }
        let finite = interp.eval_toplevel("finite").unwrap();
        let Term::Fun(Fun::Guarded, args) = term(&finite) else {
            panic!("expected real refinement")
        };
        let [condition, _, _] = args.as_slice() else {
            panic!("expected guarded operands")
        };
        assert_eq!(
            kernel.structure(native(condition)).unwrap().0,
            "assumption_real"
        );
        runtime(term(&finite), &[("n", -3.5)], Some(3.5));
    }
}

#[test]
fn exact_domain_selectors_preserve_partial_bindings_and_finite_checks() {
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(SELECTORS, mode);
        let precise = interp.eval_toplevel("precise").unwrap();
        runtime(
            term(&precise),
            &[("x", 18_014_398_509_481_984.0)],
            Some(23.0),
        );
        runtime(term(&precise), &[("x", 3.0)], Some(17.0));
        runtime(term(&precise), &[], None);
        let partial = interp.eval_toplevel("partial").unwrap();
        runtime(term(&partial), &[("x", -0.0)], Some(17.0));
        runtime(term(&partial), &[("x", 0.5)], None);
        runtime(
            term(&partial),
            &[("x", 0.5), ("y", f64::INFINITY)],
            Some(23.0),
        );
        let finite = interp.eval_toplevel("finite").unwrap();
        runtime(term(&finite), &[("x", f64::NAN)], Some(23.0));
        runtime(term(&finite), &[("x", f64::NEG_INFINITY)], Some(23.0));
        let tautology = interp.eval_toplevel("tautology").unwrap();
        runtime(term(&tautology), &[], None);
        runtime(term(&tautology), &[("x", f64::INFINITY)], Some(17.0));
    }
}

#[test]
fn a_negated_real_domain_conflicts_with_an_integer_assumption() {
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(CONTRADICTION, mode);
        let probe = interp.eval_toplevel("contradictory").unwrap();
        let error = interp
            .apply(probe, Vec::new(), Span::default())
            .unwrap_err();
        assert_eq!(error.code, "E0804");
    }
}
