//! Expanded coverage tests for `aevia-ir` lowering, optimization, and IR invariants.

use std::rc::Rc;

use aevia_ir::Atom;
use aevia_ir::Block;
use aevia_ir::Capture;
use aevia_ir::Function;
use aevia_ir::Pattern;
use aevia_ir::Rhs;
use aevia_ir::Stmt;
use aevia_ir::Tail;
use aevia_ir::lower::lower_module;
use aevia_ir::optimize;

fn lower(source: &str) -> aevia_ir::Module {
    let mut sources = aevia_syntax::SourceMap::new();
    let file = sources.add("ir_cov.aev", source);
    let lexed = aevia_syntax::lex(file, source).expect("lex");
    let (module, parse) = aevia_syntax::parse_module(file, source, &lexed);
    assert!(!parse.has_errors(), "parse errors: {:?}", parse.items);
    let checked = aevia_types::check::check_module(file, &module);
    assert!(
        !checked.diagnostics.has_errors(),
        "check errors: {:?}",
        checked.diagnostics.items
    );
    lower_module(
        &module,
        &checked.module.rssn_calls,
        &checked.module.dictionaries,
    )
}

fn top_fn<'a>(
    module: &'a aevia_ir::Module,
    name: &str,
) -> &'a Rc<Function> {
    &module
        .fns
        .iter()
        .find(|d| d.name == name)
        .unwrap_or_else(|| panic!("missing fn `{name}`"))
        .function
}

fn find_closure(stmts: &[Stmt]) -> Option<Rc<Function>> {
    for stmt in stmts {
        if let Stmt::Let(item) = stmt {
            match &item.rhs {
                | Rhs::Closure(f) | Rhs::RecClosure { function: f, .. } => return Some(f.clone()),
                | _ => {},
            }
        }
    }
    None
}

fn check_atom_invariants(
    atom: &Atom,
    nslots: u32,
    ncaptures: usize,
) {
    match atom {
        | Atom::Local(slot) => {
            assert!(*slot < nslots, "Local({slot}) >= nslots({nslots})");
        },
        | Atom::Capture(idx) => {
            assert!(
                (*idx as usize) < ncaptures,
                "Capture({idx}) >= ncaptures({ncaptures})"
            );
        },
        | _ => {},
    }
}

fn check_block_invariants(
    block: &Block,
    nslots: u32,
    ncaptures: usize,
    source_len: usize,
) {
    for stmt in &block.stmts {
        match stmt {
            | Stmt::Let(item) => {
                assert!(item.slot < nslots, "let slot {} >= {nslots}", item.slot);
                assert!(
                    (item.span.end as usize) <= source_len && item.span.end > item.span.start,
                    "invalid let span {:?}",
                    item.span
                );
                match &item.rhs {
                    | Rhs::Atom(a) => check_atom_invariants(a, nslots, ncaptures),
                    | Rhs::Unary { operand, .. } => {
                        check_atom_invariants(operand, nslots, ncaptures)
                    },
                    | Rhs::Binary { left, right, .. } => {
                        check_atom_invariants(left, nslots, ncaptures);
                        check_atom_invariants(right, nslots, ncaptures);
                    },
                    | Rhs::AndOr { left, right, .. } => {
                        check_atom_invariants(left, nslots, ncaptures);
                        check_block_invariants(right, nslots, ncaptures, source_len);
                    },
                    | Rhs::Call(call) => {
                        check_atom_invariants(&call.callee, nslots, ncaptures);
                        for arg in &call.args {
                            check_atom_invariants(arg, nslots, ncaptures);
                        }
                    },
                    | Rhs::Closure(f) => check_fn_invariants(f, nslots, ncaptures, source_len),
                    | Rhs::RecClosure {
                        function: f,
                        self_capture,
                    } => {
                        if let Some(sc) = self_capture {
                            assert!((*sc as usize) < f.captures.len());
                        }
                        check_fn_invariants(f, nslots, ncaptures, source_len);
                    },
                    | Rhs::Block(inner) => {
                        check_block_invariants(inner, nslots, ncaptures, source_len);
                    },
                    | Rhs::Tuple(items)
                    | Rhs::Tensor(items)
                    | Rhs::Construct { args: items, .. } => {
                        for item in items {
                            check_atom_invariants(item, nslots, ncaptures);
                        }
                    },
                    | Rhs::Record { base, fields } => {
                        if let Some(b) = base {
                            check_atom_invariants(b, nslots, ncaptures);
                        }
                        for (_, v) in fields {
                            check_atom_invariants(v, nslots, ncaptures);
                        }
                    },
                    | _ => {},
                }
            },
            | Stmt::Bind { atom, span, .. } => {
                assert!(span.end as usize <= source_len && span.end > span.start);
                check_atom_invariants(atom, nslots, ncaptures);
            },
        }
    }
    match &block.tail {
        | Tail::Return { atom, span } => {
            assert!((span.end as usize) <= source_len && span.end > span.start);
            check_atom_invariants(atom, nslots, ncaptures);
        },
        | Tail::Call(call) => {
            assert!((call.span.end as usize) <= source_len && call.span.end > call.span.start);
            check_atom_invariants(&call.callee, nslots, ncaptures);
            for arg in &call.args {
                check_atom_invariants(arg, nslots, ncaptures);
            }
        },
        | Tail::If {
            cond,
            then_block,
            else_block,
            span,
            ..
        } => {
            assert!((span.end as usize) <= source_len && span.end > span.start);
            check_atom_invariants(cond, nslots, ncaptures);
            check_block_invariants(then_block, nslots, ncaptures, source_len);
            check_block_invariants(else_block, nslots, ncaptures, source_len);
        },
        | Tail::Match {
            scrutinee,
            arms,
            span,
        } => {
            assert!((span.end as usize) <= source_len && span.end > span.start);
            check_atom_invariants(scrutinee, nslots, ncaptures);
            for arm in arms {
                if let Some(guard) = &arm.guard {
                    check_block_invariants(guard, nslots, ncaptures, source_len);
                }
                check_block_invariants(&arm.body, nslots, ncaptures, source_len);
            }
        },
    }
}

fn check_fn_invariants(
    f: &Function,
    parent_slots: u32,
    parent_captures: usize,
    source_len: usize,
) {
    for cap in &f.captures {
        match cap {
            | Capture::Local(slot) => {
                assert!(
                    *slot < parent_slots,
                    "capture Local({slot}) >= {parent_slots}"
                );
            },
            | Capture::Capture(idx) => {
                assert!(
                    (*idx as usize) < parent_captures,
                    "capture Capture({idx}) >= {parent_captures}"
                );
            },
        }
    }
    check_block_invariants(&f.body, f.nslots, f.captures.len(), source_len);
}

#[test]
fn nested_closures_deduplicate_and_thread_captures() {
    let source = r#"
fn outer(a: Int, b: Int): Int =
    let f = fn (x: Int) =>
        let g = fn (y: Int) => a + b + a + x + y
        g(1)
    f(2)
"#;
    let module = lower(source);
    let outer = top_fn(&module, "outer");
    check_fn_invariants(outer, 0, 0, source.len());

    let f = find_closure(&outer.body.stmts).expect("closure f");
    // `f` captures `a` (slot 0) and `b` (slot 1) in first-use order, deduplicated.
    assert_eq!(f.captures, vec![Capture::Local(0), Capture::Local(1)]);

    let g = find_closure(&f.body.stmts).expect("closure g");
    // `g` captures `a` (f's capture 0), `b` (f's capture 1), and `x` (f's param slot 0).
    assert_eq!(
        g.captures,
        vec![Capture::Capture(0), Capture::Capture(1), Capture::Local(0)]
    );
}

#[test]
fn pattern_matching_lowers_ctors_tuples_records_and_guards() {
    let source = r#"
type Pair = | MkPair(Int, Int) | Empty

fn eval_pair(p: Pair): Int =
    match p with
    | MkPair(a, b) if a > b -> a - b
    | MkPair(a, b) -> b - a
    | Empty -> 0

fn destructure(t: (Int, { x: Int, y: Int })): Int =
    match t with
    | (n, { x = vx, y = _ }) -> n + vx
"#;
    let module = lower(source);
    for decl in &module.fns {
        check_fn_invariants(&decl.function, 0, 0, source.len());
    }

    let eval_pair = top_fn(&module, "eval_pair");
    let Tail::Match { arms, .. } = &eval_pair.body.tail else {
        panic!("expected Tail::Match");
    };
    assert_eq!(arms.len(), 3);
    assert!(arms[0].guard.is_some(), "first arm should have a guard");
    assert!(arms[1].guard.is_none());
    assert!(matches!(
        &arms[0].pattern,
        Pattern::Ctor { name, args, .. } if name == "MkPair" && args.len() == 2
    ));
    assert!(matches!(
        &arms[2].pattern,
        Pattern::Ctor { name, args, .. } if name == "Empty" && args.is_empty()
    ));

    let destructure = top_fn(&module, "destructure");
    let Tail::Match { arms: d_arms, .. } = &destructure.body.tail else {
        panic!("expected Tail::Match");
    };
    assert!(matches!(&d_arms[0].pattern, Pattern::Tuple(items) if items.len() == 2));
}

#[test]
fn mutual_and_self_tail_calls_are_marked_in_tail_position() {
    let source = r#"
fn is_even(n: Int): Bool =
    if n == 0 then true else is_odd(n - 1)

fn is_odd(n: Int): Bool =
    if n == 0 then false else is_even(n - 1)

fn sum_acc(n: Int, acc: Int): Int =
    if n <= 0 then acc else sum_acc(n - 1, acc + n)

fn non_tail(n: Int): Int =
    if n <= 0 then 0 else n + non_tail(n - 1)
"#;
    let module = lower(source);
    for decl in &module.fns {
        check_fn_invariants(&decl.function, 0, 0, source.len());
    }

    for (fn_name, expected_callee) in [
        ("is_even", "is_odd"),
        ("is_odd", "is_even"),
        ("sum_acc", "sum_acc"),
    ] {
        let f = top_fn(&module, fn_name);
        let Tail::If { else_block, .. } = &f.body.tail else {
            panic!("expected Tail::If in {fn_name}");
        };
        match &else_block.tail {
            | Tail::Call(call) => {
                assert!(
                    matches!(&call.callee, Atom::Global(g) if g == expected_callee),
                    "{fn_name}: expected tail call to {expected_callee}, got {:?}",
                    call.callee
                );
            },
            | other => panic!("{fn_name}: expected Tail::Call, got {other:?}"),
        }
    }

    let non_tail = top_fn(&module, "non_tail");
    let Tail::If { else_block, .. } = &non_tail.body.tail else {
        panic!("expected Tail::If");
    };
    assert!(matches!(else_block.tail, Tail::Return { .. }));
    assert!(
        else_block
            .stmts
            .iter()
            .any(|s| matches!(s, Stmt::Let(l) if matches!(l.rhs, Rhs::Call(_))))
    );
}

#[test]
fn boolean_facts_fold_dead_branches_and_isolate_sibling_arms() {
    let source = r#"
fn fold_not(): Int =
    let flag = !true
    if flag then 111 else 222

fn sibling_isolation(cond: Bool): Int =
    let x = true
    if cond then
        let _ = x
        1
    else
        if x then 2 else 3
"#;
    let mut module = lower(source);
    optimize::module(&mut module);

    let fold_not = top_fn(&module, "fold_not");
    check_fn_invariants(fold_not, 0, 0, source.len());
    match &fold_not.body.tail {
        | Tail::Return {
            atom: Atom::Int(v), ..
        } => assert_eq!(v.to_string(), "222"),
        | other => panic!("expected folded Return(222), got {other:?}"),
    }

    let sibling = top_fn(&module, "sibling_isolation");
    check_fn_invariants(sibling, 0, 0, source.len());
    // Inside `else`, `x` is still known to be `true`, so `if x then 2 else 3` folds to `2`.
    let has_folded_2 = matches!(
        &sibling.body.tail,
        Tail::If { else_block, .. }
            if matches!(&else_block.tail, Tail::Return { atom: Atom::Int(v), .. } if v.to_string() == "2")
    );
    assert!(
        has_folded_2,
        "expected else branch to fold `if x then 2 else 3` to 2: {:?}",
        sibling.body
    );
}
