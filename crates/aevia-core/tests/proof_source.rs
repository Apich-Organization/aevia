//! Typed proofs through both ordinary Aevia evaluators.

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

fn report(value: Value) -> (String, Option<Rc<RecordValue>>) {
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

fn error(value: Value) -> String {
    let Value::Variant(result) = value else {
        panic!("expected Result")
    };
    assert_eq!(result.index, 1, "expected quotation rejection");
    let [Value::Str(error)] = result.fields.as_slice() else {
        panic!("expected a diagnostic string")
    };
    error.to_string()
}

fn quote(value: &str) -> String {
    format!(
        "\"{}\"",
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
    )
}

#[test]
fn a_source_proof_returns_checked_or_unknown_for_typed_quantifier_goals() {
    let source = r#"
let solved = prove("forall(fn (f: (Real) -> Real) => exists(fn (g: (Real) -> Real) => forall(fn (x: Real) => g(x) == f(f(x)))))")
let arithmetic = prove("forall(fn (x: Real) => implies(0 <= x, 1 <= x + 1))")
let unproved = prove("false")
let ill_typed = prove("forall(fn (f: (Real) -> Real) => f(true) == 1)")
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        let solved = sources(interpreter.eval_toplevel("solved").unwrap()).unwrap();
        assert_eq!(source_field(&solved, "premises"), "");
        assert!(sources(interpreter.eval_toplevel("arithmetic").unwrap()).is_some());
        assert!(sources(interpreter.eval_toplevel("unproved").unwrap()).is_none());
        assert!(error(interpreter.eval_toplevel("ill_typed").unwrap()).contains("Type"));
    }
}

#[test]
fn the_quotation_checks_closed_declarations_before_using_their_theorem_names() {
    let context = r#"let h: (Real) -> Real = constant()
@rule("proof/lambda", verified = true)
fn lemma() = forall(fn (f: (Real) -> Real) => exists(fn (g: (Real) -> Real) => true && g == (fn (x: Real) => f(x))))"#;
    let goal = "exists(fn (g: (Real) -> Real) => true && g == (fn (x: Real) => h(h(x))))";
    let fake = r#"@rule("fake", verified = true)
fn fake() = false"#;
    let open = r#"let x: Real = parameter()
let assumed = premise(x > 0)
@rule("open", verified = true)
fn open_statement() = x > 0"#;
    let source = format!(
        "let checked = prove({}, {})\nlet forged = prove(\"true\", {})\nlet open_attempt = prove(\"true\", {})\n",
        quote(goal),
        quote(context),
        quote(fake),
        quote(open)
    );
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(&source, mode);
        let checked = sources(interpreter.eval_toplevel("checked").unwrap()).unwrap();
        assert_eq!(source_field(&checked, "theorems"), "proof/lambda");
        assert!(
            error(interpreter.eval_toplevel("forged").unwrap())
                .contains("theorem `fake` was not established")
        );
        assert!(
            error(interpreter.eval_toplevel("open_attempt").unwrap())
                .contains("invalid theorem `open`")
        );
    }
}

#[test]
fn external_assumptions_follow_the_mapped_nominal_value_and_keep_the_original_source() {
    let source = r#"
let first = symbol("x")
let second = symbol("x")
let f = symfun2("f")
let context = "let selected: Real = parameter()"
let checked = assuming(first > 0 && c1(f), fn () => prove("selected > 0", context, { selected = first }))
let mapped = assuming(first > 0 && c1(f), fn () => prove_report("selected > 0", context, { selected = first }))
let negated = assuming(!(first > 0), fn () => prove("selected <= 0", context, { selected = first }))
let shadow = assuming(first > 0, fn () => prove("selected > 0", context, { selected = second }))
let disjunction = assuming(first > 0 || second > 0, fn () => prove("selected > 0", context, { selected = first }))
let outside = prove("selected > 0", context, { selected = first })
let missing = prove("selected > 0", context, { other = first })
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        let checked = sources(interpreter.eval_toplevel("checked").unwrap()).unwrap();
        let premises = source_field(&checked, "premises");
        assert!(premises.starts_with("assuming[1] "));
        assert_eq!(source_field(&checked, "theorems"), "");
        let (status, mapped) = report(interpreter.eval_toplevel("mapped").unwrap());
        assert_eq!(status, "Proven");
        assert_eq!(source_field(&mapped.unwrap(), "premises"), premises);
        let negated = sources(interpreter.eval_toplevel("negated").unwrap()).unwrap();
        assert!(source_field(&negated, "premises").starts_with("assuming[1] "));
        for binding in ["shadow", "disjunction", "outside"] {
            assert!(
                sources(interpreter.eval_toplevel(binding).unwrap()).is_none(),
                "{mode:?}: {binding}"
            );
        }
        assert!(
            error(interpreter.eval_toplevel("missing").unwrap())
                .contains("declared Real parameter")
        );
    }
}

#[test]
fn quotation_premise_labels_survive_checked_arithmetic_and_quantifier_elimination() {
    let context =
        "let x: Real = parameter()\nlet lower = premise(0 <= x)\nlet unused = premise(true)";
    let source = format!("let checked = prove(\"1 <= 1 + x\", {})\n", quote(context));
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(&source, mode);
        let checked = sources(interpreter.eval_toplevel("checked").unwrap()).unwrap();
        assert_eq!(source_field(&checked, "premises"), "lower");
    }
}

#[test]
fn report_replays_composed_elimination_and_names_its_theorem_and_premises() {
    let context = r#"let first: Carrier = constant()
let witness: Carrier = constant()
let f: (Carrier) -> Carrier = constant()
let g: (Carrier) -> Carrier = constant()
let gate: (Carrier) -> Prop = constant()
let ready: (Carrier) -> Prop = constant()
let tile: (Carrier, Carrier) -> Prop = constant()
let packed = premise(forall(fn (z: Carrier) => implies(gate(z), forall(fn (x: Carrier) => true && tile(x, f(f(x)))))))
let available = premise(gate(witness))
let equal = premise(forall(fn (x: Carrier) => implies(ready(x), f(x) == g(x))))
let unused = premise(true)
@rule("proof/gate-identity", verified = true)
fn gate_identity() = forall(fn (x: Carrier) => implies(gate(x), gate(x)))"#;
    let conclusion = "forall(fn (x: Carrier) => implies(ready(x), tile(x, f(g(x))))) && forall(fn (x: Carrier) => implies(gate(x), gate(x)))";
    let blocked = context.replace("premise(gate(witness))", "premise(true)");
    let source = format!(
        "let checked = prove_report({}, {})\nlet blocked = prove_report({}, {})\n",
        quote(conclusion),
        quote(context),
        quote(conclusion),
        quote(&blocked),
    );
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(&source, mode);
        let (status, support) = report(interpreter.eval_toplevel("checked").unwrap());
        assert_eq!(status, "Proven", "{mode:?}");
        let support = support.unwrap();
        assert_eq!(
            source_field(&support, "premises"),
            "packed\navailable\nequal"
        );
        assert_eq!(source_field(&support, "theorems"), "proof/gate-identity");
        let (status, support) = report(interpreter.eval_toplevel("blocked").unwrap());
        assert!(
            matches!(status.as_str(), "Budget" | "Unresolved"),
            "{mode:?}"
        );
        assert!(support.is_none());
    }
}

#[test]
fn report_replays_equality_substitution_inside_an_ordered_real_formula() {
    let context = r#"let a: Real = parameter()
let f: (Real) -> Real = constant()
let g: (Real) -> Real = constant()
let h: (Real) -> Real = constant()
let below = premise(f(a) + 1 <= h(a))
let equal = premise(f(a) == g(a))"#;
    let source = format!(
        "let forward = prove_report(\"g(a) + 1 <= h(a)\", {})\nlet reversed = prove_report(\"h(a) <= g(a) + 1\", {})\n",
        quote(context),
        quote(context),
    );
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(&source, mode);
        let (status, support) = report(interpreter.eval_toplevel("forward").unwrap());
        assert_eq!(status, "Proven", "{mode:?}");
        let support = support.unwrap();
        assert_eq!(source_field(&support, "premises"), "below\nequal");
        assert!(source_field(&support, "theorems").is_empty());
        let (status, support) = report(interpreter.eval_toplevel("reversed").unwrap());
        assert_eq!(status, "Unresolved", "{mode:?}");
        assert!(support.is_none());
    }
}

#[test]
fn report_distinguishes_search_budget_from_unresolved_and_invalid_quotations() {
    let guard = "let guard = premise(forall(fn (x: Carrier) => implies(gate(x), implies(ready(x), claim))))";
    let mut context = [
        "let gate: (Carrier) -> Prop = constant()",
        "let ready: (Carrier) -> Prop = constant()",
        "let claim: Prop = constant()",
        guard,
    ]
    .join("\n");
    for index in 0..25 {
        context.push_str(&format!(
            "\nlet d{index:02}: Carrier = constant()\nlet trial{index:02} = premise(gate(d{index:02}))"
        ));
    }
    context.push_str("\nlet available = premise(implies(true, ready(d24)))");
    let focused = [
        "let gate: (Carrier) -> Prop = constant()",
        "let ready: (Carrier) -> Prop = constant()",
        "let claim: Prop = constant()",
        guard,
        "let d24: Carrier = constant()",
        "let trial24 = premise(gate(d24))",
        "let available = premise(implies(true, ready(d24)))",
    ]
    .join("\n");
    let source = format!(
        r#"let bounded = prove_report("claim", {})
let legacy = prove("claim", {})
let focused = prove_report("claim", {})
let unresolved: Result<{{status: String, sources: Option<{{premises: String, theorems: String}}>}}, String> = prove_report("false")
let invalid = prove_report("1")
"#,
        quote(&context),
        quote(&context),
        quote(&focused),
    );
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(&source, mode);
        for (binding, expected) in [("bounded", "Budget"), ("unresolved", "Unresolved")] {
            let (status, support) = report(interpreter.eval_toplevel(binding).unwrap());
            assert_eq!(status, expected, "{mode:?}: {binding}");
            assert!(support.is_none());
        }
        assert!(sources(interpreter.eval_toplevel("legacy").unwrap()).is_none());
        let (status, support) = report(interpreter.eval_toplevel("focused").unwrap());
        assert_eq!(status, "Proven", "{mode:?}");
        assert_eq!(
            source_field(&support.unwrap(), "premises"),
            "guard\ntrial24\navailable"
        );
        assert!(error(interpreter.eval_toplevel("invalid").unwrap()).contains("Type"));
    }
}

#[test]
fn report_replays_symbolic_mapping_equalities_only_in_the_current_nominal_scope() {
    let source = r#"
let a = symbol("x")
let shadow = symbol("x")
let b = symbol("y")
let context = "let base_a: Real = parameter()\nlet base_b: Real = parameter()\nlet other_x: Real = parameter()\nlet selected: Real = parameter()\nlet endpoint: Real = parameter()"
let checked = assuming(a == b, fn () => prove_report("selected == endpoint", context, { selected = a + 1, endpoint = b + 1, base_a = a, base_b = b, other_x = shadow }))
let other_branch = assuming(!(a == b), fn () => prove_report("selected == endpoint", context, { selected = a + 1, endpoint = b + 1, base_a = a, base_b = b, other_x = shadow }))
let outside = prove_report("selected == endpoint", context, { selected = a + 1, endpoint = b + 1, base_a = a, base_b = b, other_x = shadow })
let wrong_symbol = assuming(a == b, fn () => prove_report("selected == endpoint", context, { selected = shadow + 1, endpoint = b + 1, base_a = a, base_b = b, other_x = shadow }))
let captured = assuming(a == b, fn () => prove_report("forall(fn (selected: Real) => selected == endpoint)", context, { selected = a + 1, endpoint = b + 1, base_a = a, base_b = b, other_x = shadow }))
let unmapped = prove_report("selected == endpoint", context, { selected = a + 1, endpoint = b + 1, base_b = b })
"#;
    for mode in [Mode::Ast, Mode::Ir] {
        let mut interpreter = load(source, mode);
        let (status, support) = report(interpreter.eval_toplevel("checked").unwrap());
        assert_eq!(status, "Proven", "{mode:?}");
        let source = source_field(&support.unwrap(), "premises");
        assert!(
            source.contains("symbolic equality `selected` = `endpoint`"),
            "{source}"
        );
        assert!(source.contains("\nassuming[1] "), "{source}");
        for binding in ["other_branch", "outside", "wrong_symbol", "captured"] {
            let (status, support) = report(interpreter.eval_toplevel(binding).unwrap());
            assert_eq!(status, "Unresolved", "{mode:?}: {binding}");
            assert!(support.is_none());
        }
        assert!(
            error(interpreter.eval_toplevel("unmapped").unwrap())
                .contains("explicitly mapped scalar symbols")
        );
    }
}
