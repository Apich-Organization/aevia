//! `Prop` structure and logical evaluation through both source backends.

use aevia_core::Interp;
use aevia_core::Mode;
use aevia_core::compile;
use aevia_core::value::PropValue;
use aevia_core::value::Proposition;
use aevia_core::value::Value;
use aevia_syntax::Span;
use aevia_syntax::ast::BinOp;
use std::rc::Rc;

fn load(
    source: &str,
    mode: Mode,
) -> Interp {
    let program = compile("propositions.aev", source);
    assert!(
        !program.diagnostics.has_errors(),
        "{mode:?}: {:?}",
        program.diagnostics.items
    );
    let mut interp = Interp::new(&program.checked).with_mode(mode);
    let diagnostics = interp.load(program.module.as_ref().expect("module"));
    assert!(
        !diagnostics.has_errors(),
        "{mode:?}: {:?}",
        diagnostics.items
    );
    interp
}

fn proposition(
    interp: &mut Interp,
    name: &str,
) -> Rc<PropValue> {
    let value = interp.eval_toplevel(name).expect("binding");
    let Value::Prop(proposition) = value else {
        panic!("expected a proposition for {name}, got {value:?}");
    };
    proposition
}

#[test]
fn source_preserves_atoms_and_nested_connectives() {
    let source = r#"let x = symbol("x")
let one: Real = 1
let condition: Prop = !(x > 0) || ((x < 2) && (one > 0))
let same: Bool = (x > 0) == (x > 0)
let another = symbol("x")
let different: Bool = (x > 0) != (another > 0)
let different_operands: Bool = (one > 0) != (one > -1)
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        let compound = proposition(&mut interp, "condition");
        let Proposition::Or(left, right) = &compound.proposition else {
            panic!("expected an `Or`, got {compound:?}");
        };
        let Proposition::Not(inner) = &left.proposition else {
            panic!("expected a negation, got {left:?}");
        };
        assert_eq!(
            inner.comparison().expect("negated comparison").op,
            BinOp::Gt
        );
        let Proposition::And(symbolic, concrete) = &right.proposition else {
            panic!("expected a conjunction, got {right:?}");
        };
        assert_eq!(
            symbolic.comparison().expect("symbolic comparison").op,
            BinOp::Lt
        );
        let atom = concrete.comparison().expect("concrete Real comparison");
        assert_eq!(atom.op, BinOp::Gt);
        assert_eq!(atom.left.as_f64(), Some(1.0));
        assert_eq!(atom.right.as_f64(), Some(0.0));

        for binding in ["same", "different", "different_operands"] {
            assert!(
                matches!(interp.eval_toplevel(binding), Ok(Value::Bool(true))),
                "{mode:?}: {binding}"
            );
        }
    }
}

#[test]
fn short_circuit_preserves_result_type_and_uses_unconditional_truth() {
    let source = r#"let one: Real = 1
let x = symbol("x")
fn blocked(): Prop = (one / 0) > 0
let conjunction: Prop = (one < 0) && blocked()
let disjunction: Prop = (one > 0) || blocked()
let ordinary: Bool = false && (zeros(2)[5] == 1.0)
fn requires_rhs(): Prop = assuming(x > 0, fn () => (x > 0) || blocked())
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interp = load(source, mode);
        let conjunction = proposition(&mut interp, "conjunction");
        let disjunction = proposition(&mut interp, "disjunction");
        assert_eq!(
            conjunction.comparison().expect("left operand").op,
            BinOp::Lt
        );
        assert_eq!(
            disjunction.comparison().expect("left operand").op,
            BinOp::Gt
        );
        assert!(matches!(
            interp.eval_toplevel("ordinary"),
            Ok(Value::Bool(false))
        ));

        let requires_rhs = interp.eval_toplevel("requires_rhs").expect("function");
        let error = interp
            .apply(requires_rhs, Vec::new(), Span::default())
            .expect_err("a local premise cannot short-circuit an undecidable proposition");
        assert_eq!(error.code, "E0801", "{mode:?}");
    }
}
