//! The interpreter over the Core IR.
//!
//! This is the loop §9.2.2 asks for: blocks are straight-line statements over a
//! flat slot vector, a closure is a code pointer plus an ordered environment,
//! and a call in tail position returns to the loop instead of recursing.
//!
//! It is *not* a second runtime. Arithmetic, comparison, tensor construction,
//! indexing, pattern matching against the AST, IO, builtins, the kernel bridge
//! and `Rssn` all go through the same primitives `eval.rs` uses; what is new is
//! the shape of the walk, and the three things that shape buys:
//!
//! * a tail call is a jump, so a self-tail-recursive loop is constant stack;
//! * a variable read is a vector index, not a `HashMap` chain;
//! * every call site and every node carries a span, so a frame names its source.

#![deny(
    missing_docs,
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::nursery,
    clippy::panic,
    clippy::pedantic,
    clippy::single_call_fn,
    clippy::unwrap_used
)]

use crate::eval::EvalError;
use crate::eval::Frame;
use crate::eval::Interp;
use crate::eval::Scalar;
use crate::eval::SliceValue;
use crate::eval::logical_short_circuit;
use crate::eval::plain_scalar_binary;
use crate::eval::slice_integer;
use crate::fxhash::FxBuild;
use crate::fxhash::FxHashMap;
use crate::value::Closure;
use crate::value::ClosureBody;
use crate::value::ClosureEnv;
use crate::value::IoAction;
use crate::value::IrEnv;
use crate::value::NumKind;
use crate::value::NumVal;
use crate::value::RecordValue;
use crate::value::Scope;
use crate::value::Value;
use crate::value::{
    self,
};
use aevia_ir::Atom;
use aevia_ir::Block;
use aevia_ir::Call;
use aevia_ir::CallKind;
use aevia_ir::Capture;
use aevia_ir::DoPlan;
use aevia_ir::Function;
use aevia_ir::Pattern;
use aevia_ir::Rhs;
use aevia_ir::Slice;
use aevia_ir::Slot;
use aevia_ir::Stmt;
use aevia_ir::StrPart;
use aevia_ir::Tail;
use aevia_syntax::Span;
use indexmap::IndexMap;
use num_traits::ToPrimitive;
use rssn::kernels::reuse::ScratchPool;
use std::cell::RefCell;
use std::rc::Rc;

/// What evaluating a block produced.
///
/// A `Tail` is a call to an IR closure in tail position: the enclosing
/// `run_closure` loop rebinds its frame and continues instead of recursing.
enum Flow {
    Value(Value),
    Tail {
        closure: Rc<Closure>,
        args: Vec<Value>,
        span: Span,
        instance: Option<Rc<crate::generics::FunctionProof>>,
    },
}

/// The closure a module-level function or instance method becomes.
///
/// Its environment is empty — every top-level name resolves through the module
/// scope — but it still carries that scope, so a body that reads a top-level
/// `let` finds it exactly as the AST path's lexical chain would.
#[must_use]
pub fn module_closure(
    function: &Rc<Function>,
    scope: &Rc<Scope>,
) -> Value {
    let env = Rc::new(IrEnv {
        slots: RefCell::new(Vec::new()),
        scope: Some(scope.clone()),
    });
    build_closure(function, &[], &env, scope.types.as_ref())
}

/// Evaluates a top-level `let`'s value.
///
/// The block runs with an empty frame and the module scope; the resulting value
/// is bound by the same pattern binder the AST path uses, because a top-level
/// binding writes into the module's name table rather than a slot.
///
/// # Errors
///
/// Propagates the value's own runtime failure.
pub fn eval_top(
    interp: &mut Interp,
    block: &Block,
    nslots: u32,
    scope: &Rc<Scope>,
) -> Result<Value, EvalError> {
    let _backend = interp.rssn_source_access();
    let _cancellation = interp.cancellation_scope();
    interp.check_cancelled()?;
    let previous = interp.enter_scope(scope)?;
    let env = Rc::new(IrEnv {
        slots: RefCell::new(Vec::new()),
        scope: Some(scope.clone()),
    });
    let mut frame = vec![Value::Unit; usize::try_from(nslots).unwrap_or(0)];
    let result = eval_block(interp, block, &mut frame, &env).and_then(|flow| force(interp, flow));
    interp.restore_context(previous);
    interp.check_cancelled()?;
    result
}

/// Runs an IR closure to completion, trampolining its tail calls.
///
/// The depth guard lives in [`Interp::apply`] and counts *calls*; a tail call
/// does not add one, which is the point. A tail loop that never terminates is
/// caught by [`Interp::max_tail_calls`] instead, so "a legal program terminates,
/// a runaway one is `E0805`" still holds.
#[expect(
    clippy::too_many_lines,
    reason = "keep trampoline frame reuse, JIT and the budget in one control flow"
)]
#[expect(
    clippy::single_call_fn,
    reason = "isolate the interpreter trampoline from general function application"
)]
#[cfg_attr(
    not(feature = "jit"),
    expect(
        clippy::needless_pass_by_value,
        reason = "the JIT trampoline owns its current proof"
    )
)]
pub(crate) fn run_closure(
    interp: &mut Interp,
    closure: &Rc<Closure>,
    args: Vec<Value>,
    span: Span,
    instance: Option<Rc<crate::generics::FunctionProof>>,
) -> Result<Value, EvalError> {
    let _backend = interp.rssn_source_access();
    let _cancellation = interp.cancellation_scope();
    interp.check_cancelled().map_err(|error| error.at(span))?;
    let (ClosureBody::Ir(first), ClosureEnv::Ir(first_env)) = (&closure.body, &closure.env) else {
        return Err(EvalError::new("E0809", "not an IR closure").at(span));
    };
    let mut function = first.clone();
    let mut env = first_env.clone();
    #[cfg(feature = "jit")]
    let mut current_closure = closure.clone();
    let mut args = args;
    #[cfg(feature = "jit")]
    let mut current_instance = instance;
    #[cfg(not(feature = "jit"))]
    let _ = instance;
    let mut bindings = interp.bindings.clone();
    let mut need_scope = true;
    let mut need_bindings = false;
    if function.params.len() != args.len() {
        return Err(EvalError::new(
            "E0315",
            format!(
                "this function takes {} argument(s) but {} were given",
                function.params.len(),
                args.len()
            ),
        )
        .at(span));
    }
    interp.frames.push(Frame {
        function: function.name.clone(),
        span,
    });
    let mut tail_calls = 0usize;
    let mut return_contracts = Vec::new();
    // One frame buffer for the whole trampoline. A tail call reuses the frame
    // by definition, so allocating a fresh `Vec` per iteration made the
    // cheapest thing a loop does the most expensive: a million iterations were
    // a million allocations.
    let mut frame: Vec<Value> = interp.take_buffer(usize::try_from(function.nslots).unwrap_or(0));
    let outcome = 'run: loop {
        if let Err(error) = interp.check_cancelled() {
            break 'run Err(error.at(function.span));
        }
        if need_scope {
            if let Some(scope) = &env.scope
                && let Err(error) = interp.enter_scope(scope)
            {
                break 'run Err(error);
            }
            need_scope = false;
        }
        if need_bindings {
            interp.bindings.clone_from(&bindings);
            need_bindings = false;
        }
        #[cfg(feature = "jit")]
        let compiled_flow = if interp.cancellation.is_none()
            && (function.jit
                || (interp.jit_policy == crate::JitPolicy::Automatic
                    && !interp.on_worker
                    && !interp.folding_constant.get()
                    && current_instance
                        .as_ref()
                        .is_some_and(|proof| proof.verified)
                    && crate::jit::is_hot(&function)))
        {
            // A cancellable activation needs the interpreter's checkpoints.
            // Host calls can pass values that differ from a source signature.
            // Native specialization is permitted only by an authenticated,
            // fully concrete activation whose parameter/result kinds agree.
            let expected = current_instance
                .as_ref()
                .filter(|proof| proof.verified)
                .and_then(|proof| {
                    let aevia_types::Type::Fn(parameters, result) = &proof.signature else {
                        return None;
                    };
                    if parameters.len() != args.len()
                        || aevia_types::class::has_variables(&proof.signature)
                    {
                        return None;
                    }
                    let kind = |ty: &aevia_types::Type| {
                        match ty {
                            | aevia_types::Type::Bool => Some(crate::jit::Kind::Bool),
                            | aevia_types::Type::Scalar(aevia_types::Rep::Float, dim)
                                if dim.is_one() =>
                            {
                                Some(crate::jit::Kind::Float)
                            },
                            | aevia_types::Type::Scalar(aevia_types::Rep::Int, dim)
                                if dim.is_one() =>
                            {
                                Some(crate::jit::Kind::Int)
                            },
                            | _ => None,
                        }
                    };
                    for (parameter, value) in parameters.iter().zip(&args) {
                        match (kind(parameter), value) {
                            | (Some(crate::jit::Kind::Bool), Value::Bool(_)) => {},
                            | (
                                Some(crate::jit::Kind::Float),
                                Value::Num(crate::value::NumVal {
                                    kind: crate::value::NumKind::Float(_),
                                    dim,
                                    display: None,
                                }),
                            )
                            | (
                                Some(crate::jit::Kind::Int),
                                Value::Num(crate::value::NumVal {
                                    kind: crate::value::NumKind::Int(_),
                                    dim,
                                    display: None,
                                }),
                            ) if dim.is_one() => {},
                            | _ => return None,
                        }
                    }
                    kind(result)
                });
            let outcome = expected.and_then(|expected| {
                // Only an eligible activation needs literals from the whole body.
                let literals = crate::jit::specialization_cached(
                    &function,
                    Rc::as_ptr(&interp.context) as usize,
                    Rc::downgrade(&interp.context) as std::rc::Weak<dyn std::any::Any>,
                    interp
                        .bindings
                        .as_ref()
                        .map_or(0, |b| Rc::as_ptr(b) as usize),
                    interp
                        .bindings
                        .as_ref()
                        .map(|b| Rc::downgrade(b) as std::rc::Weak<dyn std::any::Any>),
                    |number, span| {
                        let number = match number {
                            | aevia_syntax::ast::NumberLit::Int(value) => {
                                interp.integer_literal(value, span)
                            },
                            | aevia_syntax::ast::NumberLit::Decimal(value) => {
                                interp.float_literal(value, span)
                            },
                        }
                        .ok()?;
                        match number {
                            | crate::value::NumVal {
                                kind: crate::value::NumKind::Float(value),
                                dim,
                                display: None,
                            } if dim == aevia_dim::Dim::one() => {
                                Some(crate::jit::Lit::F(value.to_bits()))
                            },
                            | crate::value::NumVal {
                                kind: crate::value::NumKind::Int(value),
                                dim,
                                display: None,
                            } if dim == aevia_dim::Dim::one() => {
                                value.as_i64().map(crate::jit::Lit::I)
                            },
                            | _ => None,
                        }
                    },
                )?;
                let remaining = interp.max_tail_calls.saturating_sub(tail_calls);
                let contract = current_instance
                    .as_ref()
                    .and_then(|proof| proof.definition.contract.as_deref());
                crate::jit::run_with_contract(
                    &function,
                    &args,
                    remaining,
                    &literals,
                    expected,
                    contract,
                    None,
                    |ask| {
                        let callee_span = match ask {
                            | crate::jit::Ask::Builtin(name) => {
                                // The global must reach the builtin: no
                                // scope, global or class method shadows it.
                                return env
                                    .scope
                                    .as_ref()
                                    .is_none_or(|scope| scope.lookup(name).is_none())
                                    && !interp.globals.contains_key(name)
                                    && !interp.method_classes.contains_key(name)
                                    && aevia_types::builtins::is_builtin(name);
                            },
                            | crate::jit::Ask::IsSelf(span) => span,
                        };
                        // Native code may loop only while this name still points to the
                        // same canonical closure and the actual recursive source call
                        // preserves every selected generic binding.
                        let Ok(target) = interp.lookup_global_at(
                            Rc::as_ptr(&function) as usize,
                            &function.name,
                            env.scope.as_ref(),
                            function.span,
                        ) else {
                            return false;
                        };
                        interp.self_specialization_matches(
                            &current_closure,
                            current_instance.as_ref(),
                            &target,
                            callee_span,
                            &args,
                        )
                    },
                )
            });
            match outcome {
                | Some(crate::jit::Outcome::Value(value)) => Some(Flow::Value(value)),
                | Some(crate::jit::Outcome::Tail { args, span, consumed }) => {
                    tail_calls = tail_calls.saturating_add(consumed);
                    if consumed > 0
                        && let Some(current) = interp.frames.last_mut()
                    {
                        current.span = span;
                    }
                    Some(Flow::Tail {
                        closure: current_closure.clone(),
                        args,
                        span,
                        instance: current_instance.clone(),
                    })
                },
                | None => None,
            }
        } else {
            None
        };
        #[cfg(not(feature = "jit"))]
        let compiled_flow: Option<Flow> = None;
        let flow = if let Some(flow) = compiled_flow {
            flow
        } else {
            let slots = usize::try_from(function.nslots).unwrap_or(0);
            frame.clear();
            frame.resize(slots, Value::Unit);
            for (pattern, argument) in function.params.iter().zip(args.iter_mut()) {
                // Move plain arguments into the reused trampoline frame.
                if !bind_parameter(pattern, argument, &mut frame) {
                    break 'run Err(EvalError::new(
                        "E0308",
                        format!("pattern does not match value {}", value::show(argument)),
                    )
                    .at(function.span));
                }
            }
            match eval_block_in(interp, &function.body, &mut frame, &env, true) {
                | Ok(flow) => flow,
                | Err(error) => break 'run Err(error),
            }
        };
        let (next, mut next_args, next_span, next_instance) = match flow {
            | Flow::Value(value) => break 'run Ok(value),
            | Flow::Tail {
                closure,
                args,
                span,
                instance,
            } => (closure, args, span, instance),
        };
        if tail_calls >= interp.max_tail_calls {
            // Not a stack overflow: a tail call reuses the frame, so the stack
            // is one frame deep however long the loop runs. Only a program that
            // never terminates reaches this budget, and calling it "stack
            // overflow" would send the reader looking for the wrong bug.
            break 'run Err(EvalError::new(
                "E0805",
                format!(
                    "the program made more than {} tail calls without terminating",
                    interp.max_tail_calls
                ),
            )
            .at(next_span)
            .with_note(
                "tail calls reuse the frame, so this is a tail-call budget, not a stack overflow"
                    .to_string(),
            )
            .with_stack(interp.frames.clone()));
        }
        tail_calls = tail_calls.saturating_add(1);
        let (ClosureBody::Ir(next_function), ClosureEnv::Ir(next_env)) = (&next.body, &next.env)
        else {
            break 'run interp.apply_instantiated(
                Value::Closure(next),
                next_args,
                next_span,
                next_instance,
            );
        };
        if next_function.params.len() != next_args.len() {
            break 'run Err(EvalError::new(
                "E0315",
                format!(
                    "this function takes {} argument(s) but {} were given",
                    next_function.params.len(),
                    next_args.len()
                ),
            )
            .at(next_span));
        }
        if !Rc::ptr_eq(&function, next_function) {
            function = next_function.clone();
        }
        if !Rc::ptr_eq(&env, next_env) {
            env = next_env.clone();
            need_scope = true;
        }
        let next_instance = match next_instance {
            | Some(instance) => Some(instance),
            | None => {
                match interp.prepare_function_call(
                    &Value::Closure(next.clone()),
                    &mut next_args,
                    None,
                ) {
                    | Ok(instance) => instance,
                    | Err(error) => break 'run Err(error),
                }
            },
        };
        if let Some(proof) = next_instance.as_ref().or(next.proof.as_ref()) {
            match crate::call_contract::ContractCall::begin(
                proof,
                &next_args,
                &interp.assumptions,
                next_span,
            ) {
                | Ok(Some(contract)) if contract.has_postconditions() => {
                    return_contracts.push(contract);
                },
                | Ok(_) => {},
                | Err(error) => break 'run Err(error),
            }
        }
        let next_bindings = next_instance
            .as_ref()
            .map(|instance| instance.bindings())
            .or_else(|| next.captured_bindings.clone());
        let bindings_same = match (&bindings, &next_bindings) {
            | (None, None) => true,
            | (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            | _ => false,
        };
        if !bindings_same {
            bindings = next_bindings;
            need_bindings = true;
        }
        #[cfg(feature = "jit")]
        {
            current_instance = next_instance;
            if !Rc::ptr_eq(&current_closure, &next) {
                current_closure = next;
            }
        }
        interp.recycle_buffer(std::mem::replace(&mut args, next_args));
        if let Some(current) = interp.frames.last_mut() {
            // A self tail call keeps the name, and cloning it per iteration was
            // one allocation per loop step.
            if current.function.as_ref() != function.name.as_ref() {
                current.function = function.name.clone();
            }
            current.span = next_span;
        }
    };
    interp.recycle_buffer(frame);
    interp.recycle_buffer(args);
    // §9.3.4: the failing function's own frame is part of the trace, so the
    // stack is taken before the frame is popped. It is taken *only* when the
    // error has no stack yet: cloning a `Vec<String>` on every return was the
    // cheapest thing a tail loop did, and a nested `apply` already attached the
    // same stack on its way out.
    let mut outcome = crate::try_control::finish_function(outcome, Some(function.span));
    for contract in return_contracts.into_iter().rev() {
        outcome = contract.finish(outcome, &mut interp.assumptions);
    }
    let needs_stack = matches!(
        &outcome,
        Err(error) if error.try_target.is_none() && error.stack.is_empty()
    );
    let stack = needs_stack.then(|| interp.frames.clone());
    interp.frames.pop();
    outcome.map_err(|error| {
        match stack {
            | Some(stack) => error.with_stack(stack),
            | None => error,
        }
    })
}

fn force(
    interp: &mut Interp,
    flow: Flow,
) -> Result<Value, EvalError> {
    match flow {
        | Flow::Value(value) => Ok(value),
        | Flow::Tail {
            closure,
            args,
            span,
            instance,
        } => interp.apply_instantiated(Value::Closure(closure), args, span, instance),
    }
}

fn eval_block(
    interp: &mut Interp,
    block: &Block,
    frame: &mut Vec<Value>,
    env: &Rc<IrEnv>,
) -> Result<Flow, EvalError> {
    eval_block_in(interp, block, frame, env, false)
}

/// Evaluates a block; `exit` says the block's value leaves the function, so
/// nothing reads `frame` once it is produced and slots may be moved out
/// instead of cloned.
fn eval_block_in(
    interp: &mut Interp,
    block: &Block,
    frame: &mut Vec<Value>,
    env: &Rc<IrEnv>,
    exit: bool,
) -> Result<Flow, EvalError> {
    interp.check_cancelled()?;
    for stmt in &block.stmts {
        interp.check_cancelled()?;
        match stmt {
            | Stmt::Let(item) => {
                let value = eval_rhs(interp, &item.rhs, frame, env, item.span)?;
                let value = interp.attach_checked_type(value, item.span);
                let value = interp.bind_source_function(value, item.span);
                set(frame, item.slot, value).ok_or_else(|| {
                    EvalError::new("E0899", "internal: local slot is too large").at(item.span)
                })?;
            },
            | Stmt::Bind { pattern, atom, span } => {
                let value = eval_atom(interp, atom, frame, env, *span)?;
                if !match_pattern(pattern, &value, frame) {
                    return Err(EvalError::new(
                        "E0308",
                        format!("pattern does not match value {}", value::show(&value)),
                    )
                    .at(*span));
                }
            },
        }
    }
    interp.check_cancelled()?;
    eval_tail(interp, &block.tail, frame, env, exit)
}

#[expect(
    clippy::single_call_fn,
    reason = "keep tail-position control flow separate from statement evaluation"
)]
fn eval_tail(
    interp: &mut Interp,
    tail: &Tail,
    frame: &mut Vec<Value>,
    env: &Rc<IrEnv>,
    exit: bool,
) -> Result<Flow, EvalError> {
    match tail {
        | Tail::Return { atom, span } => {
            // A return can move its slot when this frame is about to die.
            let value = if exit
                && let Atom::Local(slot) = atom
                && let Some(value) = frame.get_mut(*slot as usize)
            {
                std::mem::replace(value, Value::Unit)
            } else {
                eval_atom(interp, atom, frame, env, *span)?
            };
            let value = interp.attach_checked_type(value, *span);
            Ok(Flow::Value(interp.bind_source_function(value, *span)))
        },
        | Tail::Call(call) => eval_call(interp, call, frame, env, true, exit),
        | Tail::If {
            cond,
            cond_span,
            then_block,
            else_block,
            ..
        } => {
            match eval_atom(interp, cond, frame, env, *cond_span)? {
                | Value::Bool(true) => eval_block_in(interp, then_block, frame, env, exit),
                | Value::Bool(false) => eval_block_in(interp, else_block, frame, env, exit),
                | other => {
                    Err(EvalError::new(
                        "E0302",
                        format!("`if` expects a Bool condition, found {}", other.type_name()),
                    )
                    .at(*cond_span))
                },
            }
        },
        | Tail::Match {
            scrutinee,
            arms,
            span,
        } => {
            let subject = eval_atom(interp, scrutinee, frame, env, *span)?;
            for arm in arms {
                if !match_pattern(&arm.pattern, &subject, frame) {
                    continue;
                }
                if let Some(guard) = &arm.guard {
                    let produced = eval_block(interp, guard, frame, env)?;
                    match force(interp, produced)? {
                        | Value::Bool(true) => {},
                        | Value::Bool(false) => continue,
                        | other => {
                            return Err(EvalError::new(
                                "E0308",
                                format!("a match guard must be Bool, found {}", other.type_name()),
                            )
                            .at(*span));
                        },
                    }
                }
                return eval_block_in(interp, &arm.body, frame, env, exit);
            }
            Err(EvalError::new(
                "E0309",
                format!("no match arm accepted {}", value::show(&subject)),
            )
            .at(*span))
        },
    }
}

fn eval_call(
    interp: &mut Interp,
    call: &Call,
    frame: &mut [Value],
    env: &Rc<IrEnv>,
    tail: bool,
    exit: bool,
) -> Result<Flow, EvalError> {
    // Each kind has its own function so that a call's native frame is the
    // frame of the kind it is, not of all four at once (see [`eval_rhs`]).
    match &call.kind {
        | CallKind::Normal => eval_normal_call(interp, call, frame, env, tail, exit),
        | CallKind::Typed { types } => eval_typed_call(interp, call, types, frame, env, tail, exit),
        | CallKind::Rssn { site } => {
            let values = eval_call_args(interp, call, frame, env, false)?;
            Ok(Flow::Value(
                interp.call_pinned_rssn(&site.key, call.span, values)?,
            ))
        },
        | CallKind::Dictionary { method, .. } => {
            eval_dictionary_call(interp, call, method, frame, env, tail)
        },
    }
}

/// A source call's last step: a jump when it is in tail position and the
/// callee is an IR closure, an application otherwise.
fn finish_source_call(
    interp: &mut Interp,
    call: &Call,
    function: Value,
    values: Vec<Value>,
    instance: Option<Rc<crate::generics::FunctionProof>>,
    tail: bool,
) -> Result<Flow, EvalError> {
    if tail
        && let Value::Closure(closure) = &function
        && matches!(closure.body, ClosureBody::Ir(_))
    {
        return Ok(Flow::Tail {
            closure: closure.clone(),
            args: values,
            span: call.span,
            instance,
        });
    }
    if instance.is_some() {
        Ok(Flow::Value(interp.apply_instantiated(
            function, values, call.span, instance,
        )?))
    } else {
        Ok(Flow::Value(interp.apply_source_call(
            function,
            values,
            call.span,
            call.callee_span,
            &call.arg_spans,
        )?))
    }
}

#[expect(
    clippy::single_call_fn,
    reason = "bound the native stack size of normal calls"
)]
fn eval_normal_call(
    interp: &mut Interp,
    call: &Call,
    frame: &mut [Value],
    env: &Rc<IrEnv>,
    tail: bool,
    exit: bool,
) -> Result<Flow, EvalError> {
    let function = eval_atom(interp, &call.callee, frame, env, call.callee_span)?;
    let mut values = eval_call_args(interp, call, frame, env, tail && exit)?;
    let instance = interp.prepare_function_call(&function, &mut values, Some(call.callee_span))?;
    finish_source_call(interp, call, function, values, instance, tail)
}

#[inline(never)]
#[expect(
    clippy::single_call_fn,
    reason = "bound the native stack size of explicitly typed calls"
)]
fn eval_typed_call(
    interp: &mut Interp,
    call: &Call,
    types: &[aevia_syntax::ast::Ty],
    frame: &mut [Value],
    env: &Rc<IrEnv>,
    tail: bool,
    exit: bool,
) -> Result<Flow, EvalError> {
    let function = eval_atom(interp, &call.callee, frame, env, call.span)?;
    let mut values = eval_call_args(interp, call, frame, env, tail && exit)?;
    let function = interp.type_apply_value(function, types, call.callee_span);
    let instance = interp.prepare_function_call(&function, &mut values, Some(call.callee_span))?;
    finish_source_call(interp, call, function, values, instance, tail)
}

#[inline(never)]
#[expect(
    clippy::single_call_fn,
    reason = "bound the native stack size of dictionary dispatch"
)]
fn eval_dictionary_call(
    interp: &mut Interp,
    call: &Call,
    method: &str,
    frame: &mut [Value],
    env: &Rc<IrEnv>,
    tail: bool,
) -> Result<Flow, EvalError> {
    let values = eval_call_args(interp, call, frame, env, false)?;
    // Borrow the checker's record in place: it was cloned (class, head and
    // key strings included) on every call.
    let context = interp.context.clone();
    let Some(use_site) = context
        .evidence
        .dictionaries
        .get(&call.span)
        .and_then(|uses| uses.iter().find(|use_site| use_site.method == method))
    else {
        let function = eval_atom(interp, &call.callee, frame, env, call.span)?;
        return Ok(Flow::Value(interp.apply(function, values, call.span)?));
    };
    // A dictionary call in tail position is a tail call like any other.
    // Applying the instance body here would spend Rust stack on every step of
    // a recursive instance method, which is exactly what the trampoline exists
    // to avoid.
    match interp.resolve_dictionary(use_site, method, &values, call.span)? {
        | crate::eval::Dispatch::Instance(body) => {
            let mut values = values;
            let instance =
                interp.prepare_function_call(&body, &mut values, Some(call.callee_span))?;
            if tail
                && let Value::Closure(closure) = &body
                && matches!(closure.body, ClosureBody::Ir(_))
            {
                return Ok(Flow::Tail {
                    closure: closure.clone(),
                    args: values,
                    span: call.span,
                    instance,
                });
            }
            Ok(Flow::Value(
                interp.apply_instantiated(body, values, call.span, instance)?,
            ))
        },
        | crate::eval::Dispatch::Builtin => {
            Ok(Flow::Value(interp.call_named(method, values, call.span)?))
        },
    }
}

/// Evaluates a call's arguments. When the frame is dead after the call,
/// move each local into its last argument position instead of cloning it.
fn eval_call_args(
    interp: &mut Interp,
    call: &Call,
    frame: &mut [Value],
    env: &Rc<IrEnv>,
    last_use: bool,
) -> Result<Vec<Value>, EvalError> {
    // Wide calls can spend more time scanning suffixes than moving values.
    if last_use && call.args.len() >= 64 {
        return eval_wide_tail_args(interp, call, frame, env);
    }
    let mut values = interp.take_buffer(call.args.len());
    for (index, atom) in call.args.iter().enumerate() {
        let span = call.arg_spans.get(index).copied().unwrap_or(call.span);
        let value = if last_use
            && let Atom::Local(slot) = atom
            && call
                .args
                .get(index.saturating_add(1)..)
                .is_some_and(|rest| !rest.contains(atom))
            && let Some(value) = frame.get_mut(*slot as usize)
        {
            std::mem::replace(value, Value::Unit)
        } else {
            eval_atom(interp, atom, frame, env, span)?
        };
        values.push(interp.attach_checked_type(value, span));
    }
    Ok(values)
}

#[expect(
    clippy::single_call_fn,
    reason = "keep the last-use index out of the ordinary call stack"
)]
#[inline(never)]
fn eval_wide_tail_args(
    interp: &mut Interp,
    call: &Call,
    frame: &mut [Value],
    env: &Rc<IrEnv>,
) -> Result<Vec<Value>, EvalError> {
    let argc = call.args.len();
    if frame.len() <= argc.saturating_mul(4) {
        static LAST_USES: ScratchPool<usize> = ScratchPool::new(8, 64 * 1024);
        let mut last = LAST_USES.checkout_for(frame.len());
        last.resize(frame.len(), argc);
        for (index, atom) in call.args.iter().enumerate() {
            if let Atom::Local(slot) = atom
                && let Some(position) = last.get_mut(*slot as usize)
            {
                *position = index;
            }
        }
        return read_call_args(interp, call, frame, env, |index, slot| {
            last.get(slot as usize) == Some(&index)
        });
    }

    // A sparse call can refer to slots anywhere in a much larger frame.
    let mut last = FxHashMap::with_capacity_and_hasher(argc, FxBuild::default());
    for (index, atom) in call.args.iter().enumerate() {
        if let Atom::Local(slot) = atom {
            last.insert(*slot, index);
        }
    }
    read_call_args(interp, call, frame, env, |index, slot| {
        last.get(&slot) == Some(&index)
    })
}

fn read_call_args(
    interp: &mut Interp,
    call: &Call,
    frame: &mut [Value],
    env: &Rc<IrEnv>,
    is_last: impl Fn(usize, Slot) -> bool,
) -> Result<Vec<Value>, EvalError> {
    let mut values = interp.take_buffer(call.args.len());
    for (index, atom) in call.args.iter().enumerate() {
        let span = call.arg_spans.get(index).copied().unwrap_or(call.span);
        let value = if let Atom::Local(slot) = atom
            && is_last(index, *slot)
            && let Some(value) = frame.get_mut(*slot as usize)
        {
            std::mem::replace(value, Value::Unit)
        } else {
            eval_atom(interp, atom, frame, env, span)?
        };
        values.push(interp.attach_checked_type(value, span));
    }
    Ok(values)
}

#[expect(
    clippy::single_call_fn,
    reason = "isolate argument reads for multi-element expressions"
)]
fn eval_atoms(
    interp: &mut Interp,
    atoms: &[Atom],
    frame: &[Value],
    env: &Rc<IrEnv>,
    span: Span,
) -> Result<Vec<Value>, EvalError> {
    let mut values = Vec::with_capacity(atoms.len());
    for atom in atoms {
        values.push(eval_atom(interp, atom, frame, env, span)?);
    }
    Ok(values)
}

/// A borrowed view of a plain scalar atom: a frame slot holding a
/// dimensionless `Int`/`Float`, or a literal of one of those.
fn scalar_view<'a>(
    atom: &'a Atom,
    frame: &'a [Value],
) -> Option<Scalar<'a>> {
    match atom {
        | Atom::Local(slot) => {
            match frame.get(*slot as usize)? {
                | Value::Num(number) => Scalar::of(number),
                | _ => None,
            }
        },
        | Atom::Int(value) => Some(Scalar::of_int(value)),
        | Atom::Float(value) => Some(Scalar::Float(*value)),
        | _ => None,
    }
}

fn eval_atom(
    interp: &mut Interp,
    atom: &Atom,
    frame: &[Value],
    env: &Rc<IrEnv>,
    span: Span,
) -> Result<Value, EvalError> {
    Ok(match atom {
        // A slot outside the frame is a lowering bug, not a program. Reading it
        // as `Unit` would turn that bug into a silent wrong value, which is the
        // hardest kind to attribute, so it is an error.
        | Atom::Local(slot) => {
            frame.get(*slot as usize).cloned().ok_or_else(|| {
                EvalError::new(
                    "E0899",
                    format!(
                        "internal: local slot {slot} is outside a frame of {}",
                        frame.len()
                    ),
                )
                .at(span)
            })?
        },
        | Atom::Capture(index) => {
            env.slots
                .borrow()
                .get(*index as usize)
                .cloned()
                .ok_or_else(|| {
                    EvalError::new(
                        "E0899",
                        format!(
                            "internal: capture {index} is outside an environment of {}",
                            env.slots.borrow().len()
                        ),
                    )
                    .at(span)
                })?
        },
        | Atom::Global(name) => {
            let site = std::ptr::from_ref(atom) as usize;
            interp.lookup_global_at(site, name, env.scope.as_ref(), span)?
        },
        | Atom::Int(value) => Value::Num(NumVal::int(value)),
        | Atom::Exact(value) => Value::Num(NumVal::exact(value.clone(), aevia_dim::Dim::one())),
        | Atom::Float(value) => Value::Num(NumVal::float(*value, aevia_dim::Dim::one())),
        | Atom::Complex { re, im } => {
            Value::Num(NumVal {
                kind: NumKind::Complex(*re, *im),
                dim: aevia_dim::Dim::one(),
                display: None,
            })
        },
        | Atom::Bool(value) => Value::Bool(*value),
        | Atom::Str(text) => Value::string(text.clone()),
        | Atom::Unit => Value::Unit,
    })
}

fn set(
    frame: &mut Vec<Value>,
    slot: u32,
    value: Value,
) -> Option<()> {
    let index = slot as usize;
    if index >= frame.len() {
        frame.resize(index.checked_add(1)?, Value::Unit);
    }
    *frame.get_mut(index)? = value;
    Some(())
}

fn build_closure(
    function: &Rc<Function>,
    frame: &[Value],
    env: &Rc<IrEnv>,
    bindings: Option<&Rc<crate::generics::CallBindings>>,
) -> Value {
    let mut slots = Vec::with_capacity(function.captures.len());
    for capture in &function.captures {
        slots.push(match capture {
            | Capture::Local(slot) => frame.get(*slot as usize).cloned().unwrap_or(Value::Unit),
            | Capture::Capture(index) => {
                env.slots
                    .borrow()
                    .get(*index as usize)
                    .cloned()
                    .unwrap_or(Value::Unit)
            },
        });
    }
    Value::Closure(Rc::new(Closure {
        canonical_origin: std::rc::Weak::new(),
        params: Vec::new(),
        body: ClosureBody::Ir(function.clone()),
        env: ClosureEnv::Ir(Rc::new(IrEnv {
            slots: RefCell::new(slots),
            scope: env.scope.clone(),
        })),
        name: Some(function.name.clone()),
        proof: env.scope.as_ref().and_then(|scope| {
            scope.context.as_ref().and_then(|context| {
                crate::generics::FunctionProof::at(context, function.span, bindings)
            })
        }),
        captured_bindings: bindings.cloned(),
    }))
}

/// Evaluates a statement's right-hand side.
///
/// The arms on a recursion's path (atoms, arithmetic, calls, blocks) are
/// here; everything else is in [`eval_rhs_rest`]. One `match` over every form
/// had a ~47 KB native frame in a debug build — every arm's temporaries get
/// their own slots — and that frame is paid once per *nested source call*,
/// so it, not memory, decided how deep a non-tail recursion could go.
#[expect(
    clippy::single_call_fn,
    reason = "keep common recursive expressions in a small native stack frame"
)]
fn eval_rhs(
    interp: &mut Interp,
    rhs: &Rhs,
    frame: &mut Vec<Value>,
    env: &Rc<IrEnv>,
    span: Span,
) -> Result<Value, EvalError> {
    match rhs {
        | Rhs::Atom(atom) => eval_atom(interp, atom, frame, env, span),
        | Rhs::Binary { op, left, right } => {
            let proposition = interp.is_proposition_comparison(*op, span);
            // Operands that are frame slots or literals are read in place;
            // cloning them (a `BigInt` allocation each) to feed an operator
            // that only reads them was most of an arithmetic step.
            if !proposition
                && let (Some(a), Some(b)) = (scalar_view(left, frame), scalar_view(right, frame))
                && let Some(value) = plain_scalar_binary(*op, a, b)
            {
                return Ok(value);
            }
            let left = eval_atom(interp, left, frame, env, span)?;
            let right = eval_atom(interp, right, frame, env, span)?;
            if proposition {
                Interp::compare_proposition(*op, left, right, span)
            } else {
                interp.binary(*op, left, right, span)
            }
        },
        | Rhs::Call(call) => {
            match eval_call(interp, call, frame, env, false, false)? {
                | Flow::Value(value) => Ok(value),
                | Flow::Tail { .. } => unreachable!("a value-position call is not trampolined"),
            }
        },
        | Rhs::Assuming {
            condition,
            cond_span,
            body,
        } => {
            let prop = eval_atom(interp, condition, frame, env, *cond_span)?;
            crate::builtins::eval_assuming(interp, prop, span, |interp| {
                let produced = eval_block(interp, body, frame, env)?;
                force(interp, produced)
            })
        },
        | Rhs::Block(block) => {
            let produced = eval_block(interp, block, frame, env)?;
            force(interp, produced)
        },
        | _ => eval_rhs_rest(interp, rhs, frame, env, span),
    }
}

#[inline(never)]
#[expect(
    clippy::single_call_fn,
    reason = "isolate larger IR variants from the hot evaluator frame"
)]
#[expect(
    clippy::too_many_lines,
    reason = "exhaustively dispatch the independent remainder of the IR expressions"
)]
fn eval_rhs_rest(
    interp: &mut Interp,
    rhs: &Rhs,
    frame: &mut Vec<Value>,
    env: &Rc<IrEnv>,
    span: Span,
) -> Result<Value, EvalError> {
    match rhs {
        | Rhs::Atom(atom) => eval_atom(interp, atom, frame, env, span),
        | Rhs::ClassMethodRef { class, method } => {
            Ok(Interp::class_method_value(
                class.clone(),
                method.clone(),
                env.scope.clone().unwrap_or_else(|| interp.root()),
            ))
        },
        | Rhs::TypeApply { callee, types } => {
            let function = eval_atom(interp, callee, frame, env, span)?;
            Ok(interp.type_apply_value(function, types, span))
        },
        | Rhs::Error { code, message } => Err(EvalError::new(code, message.clone()).at(span)),
        | Rhs::Unary { op, operand } => {
            let value = eval_atom(interp, operand, frame, env, span)?;
            interp.unary(*op, value, span)
        },
        | Rhs::Binary { op, left, right } => {
            let left = eval_atom(interp, left, frame, env, span)?;
            let right = eval_atom(interp, right, frame, env, span)?;
            interp.binary(*op, left, right, span)
        },
        | Rhs::AndOr { op, left, right } => {
            let left = eval_atom(interp, left, frame, env, span)?;
            if logical_short_circuit(*op, &left) {
                return Ok(left);
            }
            let produced = eval_block(interp, right, frame, env)?;
            let right = force(interp, produced)?;
            interp.binary(*op, left, right, span)
        },
        | Rhs::Call(call) => {
            match eval_call(interp, call, frame, env, false, false)? {
                | Flow::Value(value) => Ok(value),
                | Flow::Tail { .. } => unreachable!("a value-position call is not trampolined"),
            }
        },
        | Rhs::Closure(function) => {
            Ok(build_closure(
                function,
                frame,
                env,
                interp.bindings.as_ref(),
            ))
        },
        | Rhs::RecClosure {
            function,
            self_capture,
        } => {
            let closure = build_closure(function, frame, env, interp.bindings.as_ref());
            if let (Some(index), Value::Closure(inner)) = (self_capture, &closure)
                && let ClosureEnv::Ir(ir_env) = &inner.env
            {
                set(&mut ir_env.slots.borrow_mut(), *index, closure.clone()).ok_or_else(|| {
                    EvalError::new("E0899", "internal: recursive capture slot is too large")
                        .at(span)
                })?;
            }
            Ok(closure)
        },
        | Rhs::Assuming {
            condition,
            cond_span,
            body,
        } => {
            let prop = eval_atom(interp, condition, frame, env, *cond_span)?;
            crate::builtins::eval_assuming(interp, prop, span, |interp| {
                let produced = eval_block(interp, body, frame, env)?;
                force(interp, produced)
            })
        },
        | Rhs::Block(block) => {
            let produced = eval_block(interp, block, frame, env)?;
            force(interp, produced)
        },
        | Rhs::Field {
            base,
            qualified,
            name,
        } => {
            if let Some(qualified) = qualified
                && (env
                    .scope
                    .as_ref()
                    .is_some_and(|scope| scope.lookup(qualified).is_some())
                    || interp.globals.contains_key(qualified))
            {
                return interp.lookup_global(qualified, env.scope.as_ref(), span);
            }
            let base = eval_atom(interp, base, frame, env, span)?;
            match base {
                | Value::Record(record) => {
                    record.fields.get(name).cloned().ok_or_else(|| {
                        EvalError::new("E0306", format!("no field `{name}`")).at(span)
                    })
                },
                | other => {
                    Err(EvalError::new(
                        "E0302",
                        format!("field access expects a record, found {}", other.type_name()),
                    )
                    .at(span))
                },
            }
        },
        | Rhs::ConstantRegion(expr) => {
            let scope = env
                .scope
                .clone()
                .unwrap_or_else(|| interp.module_scope(Vec::new()));
            match interp.constant_region_rep(span) {
                | Some(rep) => interp.eval_constant_region(expr, rep, &scope),
                | None => interp.eval(expr, &scope),
            }
        },
        | Rhs::NumericLiteral(number) => {
            interp.memoized_literal(span, |interp| {
                Ok(Value::Num(match number {
                    | aevia_syntax::ast::NumberLit::Int(value) => {
                        interp.integer_literal(value, span)?
                    },
                    | aevia_syntax::ast::NumberLit::Decimal(text) => {
                        interp.float_literal(text, span)?
                    },
                }))
            })
        },
        | Rhs::RssnMember { name } => Ok(crate::rssn_module::member(name)),
        | Rhs::Record { base, fields } => {
            let mut record = if let Some(base) = base {
                match eval_atom(interp, base, frame, env, span)? {
                    | Value::Record(record) => record,
                    | other => {
                        return Err(EvalError::new(
                            "E0302",
                            format!(
                                "record update expects a record, found {}",
                                other.type_name()
                            ),
                        )
                        .at(span));
                    },
                }
            } else {
                Rc::new(RecordValue {
                    fields: IndexMap::with_capacity(fields.len()),
                })
            };
            for (name, atom) in fields {
                let value = eval_atom(interp, atom, frame, env, span)?;
                Rc::make_mut(&mut record).fields.insert(name.clone(), value);
            }
            Ok(Value::Record(record))
        },
        | Rhs::Construct {
            adt,
            index,
            name,
            args,
        } => {
            let mut fields = Vec::with_capacity(args.len());
            for atom in args {
                fields.push(eval_atom(interp, atom, frame, env, span)?);
            }
            Ok(interp.construct_checked(*adt, *index, name, fields, span))
        },
        | Rhs::Tuple(items) => {
            let mut fields = IndexMap::new();
            for (index, atom) in items.iter().enumerate() {
                let value = eval_atom(interp, atom, frame, env, span)?;
                fields.insert(index.to_string(), value);
            }
            Ok(Value::Record(Rc::new(RecordValue { fields })))
        },
        | Rhs::Tensor(items) => {
            let values = eval_atoms(interp, items, frame, env, span)?;
            interp.tensor_from_values(values, span)
        },
        | Rhs::Index { base, indices } => {
            let base = eval_atom(interp, base, frame, env, span)?;
            if !matches!(base, Value::Tensor(_) | Value::Str(_) | Value::Sparse(_)) {
                return Err(
                    EvalError::new("E0302", "indexing expects a tensor or a string").at(span),
                );
            }
            let mut resolved = Vec::with_capacity(indices.len());
            let mut selector =
                |atom: &Atom| slice_integer(&eval_atom(interp, atom, frame, env, span)?, span);
            for index in indices {
                let resolved_index = match index {
                    | Slice::Index(atom) => SliceValue::Index(selector(atom)?),
                    | Slice::Range {
                        start,
                        end,
                        inclusive,
                        step,
                    } => {
                        SliceValue::Range {
                            start: start.as_ref().map(&mut selector).transpose()?,
                            end: end.as_ref().map(&mut selector).transpose()?,
                            inclusive: *inclusive,
                            step: step.as_ref().map(&mut selector).transpose()?,
                        }
                    },
                };
                resolved.push(resolved_index);
            }
            interp.index_resolved(base, &resolved, span)
        },
        | Rhs::Quantity {
            value,
            unit,
            as_float,
        } => interp.memoized_literal(span, |interp| interp.quantity(value, unit, span, *as_float)),
        | Rhs::Str(parts) => {
            let mut out = String::new();
            for part in parts {
                match part {
                    | StrPart::Text(text) => out.push_str(text),
                    | StrPart::Atom(atom) => {
                        let value = eval_atom(interp, atom, frame, env, span)?;
                        out.push_str(&value::show(&interp.system_display(value)));
                    },
                }
            }
            Ok(Value::string(out))
        },
        | Rhs::Try(atom) => {
            let mut value = eval_atom(interp, atom, frame, env, span)?;
            interp.try_value(&mut value, span)
        },
        | Rhs::Factorial { value, double } => {
            let value = eval_atom(interp, value, frame, env, span)?;
            let n = match &value {
                | Value::Num(num) => {
                    match &num.kind {
                        | NumKind::Int(value) => {
                            value
                                .to_i64()
                                .ok_or_else(|| EvalError::new("E0801", "factorial is too large"))?
                        },
                        | _ => {
                            return Err(
                                EvalError::new("E0302", "factorial expects an Int").at(span)
                            );
                        },
                    }
                },
                | _ => {
                    return Err(EvalError::new("E0302", "factorial expects an Int").at(span));
                },
            };
            let result = crate::eval::factorial(interp, n, *double, span)?;
            Ok(Value::Num(NumVal::int(result)))
        },
        | Rhs::Do(plan) => Ok(build_do(interp, plan, frame, env)),
    }
}

#[expect(
    clippy::single_call_fn,
    reason = "construct the saved environment for deferred IO"
)]
fn build_do(
    interp: &Interp,
    plan: &Rc<DoPlan>,
    frame: &[Value],
    env: &Rc<IrEnv>,
) -> Value {
    let mut slots = Vec::with_capacity(plan.captures.len());
    for capture in &plan.captures {
        slots.push(match capture {
            | Capture::Local(slot) => frame.get(*slot as usize).cloned().unwrap_or(Value::Unit),
            | Capture::Capture(index) => {
                env.slots
                    .borrow()
                    .get(*index as usize)
                    .cloned()
                    .unwrap_or(Value::Unit)
            },
        });
    }
    let parent = env.scope.clone().unwrap_or_else(|| interp.root());
    let scope = Scope::child_with_types(&parent, interp.bindings.clone());
    let env = Rc::new(IrEnv {
        slots: RefCell::new(slots),
        scope: Some(Rc::clone(&scope)),
    });
    Value::Io(Rc::new(IoAction::Do(crate::io_do::DoBlock::ir(
        interp,
        plan.clone(),
        env,
        scope,
    ))))
}

#[expect(
    clippy::single_call_fn,
    reason = "use the same block evaluator from the IO cursor"
)]
pub(crate) fn eval_do_expression(
    interp: &mut Interp,
    block: &Block,
    frame: &mut Vec<Value>,
    env: &Rc<IrEnv>,
) -> Result<Value, EvalError> {
    eval_block(interp, block, frame, env).and_then(|flow| force(interp, flow))
}
pub(crate) fn bind_do_pattern(
    pattern: &Pattern,
    value: &Value,
    frame: &mut Vec<Value>,
    span: Span,
) -> Result<(), EvalError> {
    if match_pattern(pattern, value, frame) {
        Ok(())
    } else {
        Err(EvalError::new(
            "E0308",
            "IO binding pattern does not match the action result",
        )
        .at(span))
    }
}

/// Matches a pattern, writing its binders into the frame's slots.
///
/// A failed arm may have written some slots; the next arm uses different slots,
/// so nothing leaks — the same guarantee the AST path gets from a fresh child
/// scope per arm.
/// Binds one parameter, moving the value when the pattern is a plain binder.
///
/// `match_pattern` takes `&Value` and clones, which is right for a match arm
/// (the scrutinee is still needed) and wasteful for a parameter, whose vector
/// the caller has already given up.
#[expect(
    clippy::single_call_fn,
    reason = "move plain arguments into the trampoline frame"
)]
fn bind_parameter(
    pattern: &Pattern,
    value: &mut Value,
    frame: &mut Vec<Value>,
) -> bool {
    match pattern {
        | Pattern::Bind { slot, inner: None } => {
            set(frame, *slot, std::mem::replace(value, Value::Unit)).is_some()
        },
        | other => match_pattern(other, value, frame),
    }
}

fn match_pattern(
    pattern: &Pattern,
    value: &Value,
    frame: &mut Vec<Value>,
) -> bool {
    let Some(bindings) = crate::pattern::ir(pattern, value) else {
        return false;
    };
    for binding in bindings {
        if let crate::pattern::Binding::Slot(slot, value) = binding
            && set(frame, slot, value).is_none()
        {
            return false;
        }
    }
    true
}
