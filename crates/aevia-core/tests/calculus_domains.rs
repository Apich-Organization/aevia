//! Symbolic callback expansion preserves the original real domain.

use aevia_core::Interp;
use aevia_core::Mode;
use aevia_core::compile;
use aevia_core::sym::Fun;
use aevia_core::sym::Term;
use aevia_core::value::NumKind;
use aevia_core::value::Value;
use aevia_rssn::Val;

fn term(value: &Value) -> &Term {
    if let Value::Num(number) = value
        && let NumKind::Sym(term) = &number.kind
    {
        return term;
    }
    panic!("expected a formal calculus result, got {value:?}");
}

fn operator(term: &Term) -> String {
    let Val::Term(handle) = aevia_core::kernel::term_val(term).expect("encode term") else {
        panic!("no kernel operator for {term:?}");
    };
    aevia_rssn::kernel().structure(handle).expect("operator").0
}

#[test]
fn c1_interchange_checks_the_uncancelled_source_domain() {
    let source = r#"let f = symfun2("f")
let p = symbol("p")
fn integrand(kind: Int, x: Real, t: Real): Real =
    let multiplier = match kind with
        | 0 -> 1 / (t - t + 1)
        | 1 -> t / t
        | 2 -> sqrt(t)^2
        | 3 -> sqrt(t) - sqrt(t) + 1
        | 4 -> exp(ln(t))
        | 5 -> cancel(t / t)
        | 6 -> simplify(t / t)
        | 7 -> 1 / (t - 1/4)
        | _ -> 1 + 0 * (-(1/t))
    f(x, t) * multiplier
fn integrated(kind: Int, x: Real): Real =
    let result = defint(fn (t: Real) => integrand(kind, x, t), -1, 1)
    match result with
        | Ok(answer) -> answer
        | Err(_) -> 0
fn under_c1(kind: Int): Real = assuming(c1(f), fn () => diff_at(fn (x: Real) => integrated(kind, x), p))
let regular = under_c1(0)
let ratio = under_c1(1)
let root = under_c1(2)
let difference = under_c1(3)
let inverse = under_c1(4)
let cancelled = under_c1(5)
let simplified = under_c1(6)
let pole = under_c1(7)
let zero_product = under_c1(8)
let ordinary = p / p
"#;

    for mode in [Mode::Ast, Mode::Ir] {
        let program = compile("calculus_domains.aev", source);
        assert!(
            !program.diagnostics.has_errors(),
            "{mode:?}: {:?}",
            program.diagnostics.items
        );
        let mut interpreter = Interp::new(&program.checked).with_mode(mode);
        let loaded = interpreter.load(program.module.as_ref().expect("module"));
        assert!(!loaded.has_errors(), "{mode:?}: {:?}", loaded.items);
        let regular = interpreter.eval_toplevel("regular").expect("regular case");
        let Term::Fun(Fun::Guarded, arms) = term(&regular) else {
            panic!("{mode:?}: a globally nonzero denominator permits interchange: {regular:?}");
        };
        let [_, candidate, fallback] = arms.as_slice() else {
            panic!("expected a refinement with two branches");
        };
        assert_eq!(operator(candidate), "defint");
        assert_eq!(operator(fallback), "diff");

        for binding in [
            "ratio",
            "root",
            "difference",
            "inverse",
            "cancelled",
            "simplified",
            "pole",
            "zero_product",
        ] {
            let value = interpreter.eval_toplevel(binding).expect(binding);
            assert_eq!(operator(term(&value)), "diff", "{mode:?}: {binding}");
        }
        let ordinary = interpreter
            .eval_toplevel("ordinary")
            .expect("ordinary expression");
        assert_eq!(ordinary.as_f64(), Some(1.0), "{mode:?}");
    }
}
