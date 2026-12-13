//! Runtime glue for §3.5.3 (tensors and units), §4.9.3 (`Dyn` arithmetic) and
//! §8.9 (`odeint`'s flatten contract).
//!
//! Assertions are semantic: an element dimension, a storage class, a payload
//! value, a diagnostic code. `show`/`to` appear only where a display unit *is*
//! the observable.

#![allow(
    clippy::result_large_err,
    reason = "test harnesses propagate rich EvalError/TypeError directly"
)]

use aevia_core::Interp;
use aevia_core::compile;
use aevia_core::value::NumKind;
use aevia_core::value::Value;
use aevia_dim::Dim;
use aevia_syntax::Span;
use std::rc::Rc;

// ---------------------------------------------------------------------------
// harness
// ---------------------------------------------------------------------------

fn interp(source: &str) -> Interp {
    let compilation = compile("runtime_dim.aev", source);
    assert!(
        !compilation.diagnostics.has_errors(),
        "compile errors in:\n{source}\n{:?}",
        compilation
            .diagnostics
            .items
            .iter()
            .map(|item| (&item.code, &item.message))
            .collect::<Vec<_>>()
    );
    let module = compilation.module.expect("a parsed module");
    let mut interpreter = Interp::new(&compilation.checked).with_buffer();
    let diagnostics = interpreter.load(&module);
    assert!(
        !diagnostics.has_errors(),
        "load errors in:\n{source}\n{:?}",
        diagnostics
            .items
            .iter()
            .map(|item| (&item.code, &item.message))
            .collect::<Vec<_>>()
    );
    interpreter
}

fn value(
    source: &str,
    name: &str,
) -> Value {
    interp(source)
        .eval_toplevel(name)
        .expect("the name is bound")
}

fn num(
    source: &str,
    name: &str,
) -> aevia_core::value::NumVal {
    match value(source, name) {
        | Value::Num(number) => number,
        | other => panic!("expected a scalar, found {}", other.type_name()),
    }
}

fn tensor(
    source: &str,
    name: &str,
) -> Rc<aevia_core::value::TensorData> {
    match value(source, name) {
        | Value::Tensor(tensor) => tensor,
        | other => panic!("expected a tensor, found {}", other.type_name()),
    }
}

fn float_of(value: &Value) -> f64 {
    value.as_f64().expect("a number")
}

fn length() -> Dim {
    Dim::base("Length")
}

fn time() -> Dim {
    Dim::base("Time")
}

fn scalar(
    value: f64,
    dim: Dim,
) -> Value {
    Value::Num(aevia_core::value::NumVal::float(value, dim))
}

// ---------------------------------------------------------------------------
// §3.5.3 / §4.5.2 — a unit scales a tensor elementwise
// ---------------------------------------------------------------------------

/// `A * u` multiplies every element's dimension by the unit's, keeps the
/// element representation (`Float` stays `Float`), and the display unit travels
/// with the tensor so `show`/`to`/`value_in` report the scaled quantity.
#[test]
fn a_tensor_scaled_by_a_unit_carries_the_dimension_of_every_element() {
    let source = r#"let t = [[1.0, 2.0], [3.0, 4.0]] * ohm
let x = t[0, 0]
let in_ohm = value_in(ohm, x)
let scaled = [1000.0, 2000.0] * m
let in_km = value_in(km, scaled[0])
let per_second = [1.0, 2.0] / s
"#;
    let mut interpreter = interp(source);
    let t = match interpreter.eval_toplevel("t").expect("t") {
        | Value::Tensor(tensor) => tensor,
        | other => panic!("t is a tensor, found {}", other.type_name()),
    };
    assert_eq!(t.shape, vec![2, 2], "scaling a tensor does not reshape it");
    assert!(
        matches!(t.storage, aevia_core::value::Storage::Dense(_)),
        "a Float tensor stays an f64 buffer after a unit scale"
    );

    // The element of the scaled tensor carries the tensor's element dimension,
    // and `value_in` converts from the display unit: `1 Ω` is `1 Ω`.
    let x = match interpreter.eval_toplevel("x").expect("x") {
        | Value::Num(number) => number,
        | other => panic!("x is a number, found {}", other.type_name()),
    };
    assert!(matches!(x.kind, NumKind::Float(value) if value == 1.0));
    assert_eq!(
        x.dim, t.dim,
        "an element of the scaled tensor carries its element dimension"
    );
    assert!(
        x.display.is_some(),
        "the element is displayed in the unit it was scaled by"
    );
    assert_eq!(
        float_of(&interpreter.eval_toplevel("in_ohm").expect("in_ohm")),
        1.0
    );

    // `[1000, 2000] * m` read in km is `[1, 2]`.
    assert_eq!(
        float_of(&interpreter.eval_toplevel("in_km").expect("in_km")),
        1.0,
        "value_in(km, 1000 m) is 1 km"
    );

    // `A / u` divides the element dimension.
    let per_second = match interpreter.eval_toplevel("per_second").expect("per_second") {
        | Value::Tensor(tensor) => tensor,
        | other => panic!("per_second is a tensor, found {}", other.type_name()),
    };
    let expected = num("let w = 1 / (1 s)\n", "w").dim;
    assert_eq!(
        per_second.dim, expected,
        "Tensor / Unit divides the element dimension"
    );
}

/// `Unit * A` is the same operation with the operands swapped, and the scale is
/// dimensional metadata rather than an elementwise pass, so the buffer is
/// shared with the unscaled source.
#[test]
fn a_unit_on_the_left_scales_the_same_way_and_shares_the_buffer() {
    let source = r#"let plain = [[1.0, 2.0], [3.0, 4.0]]
let a = plain * ohm
let b = ohm * [[1.0, 2.0], [3.0, 4.0]]
"#;
    let mut interpreter = interp(source);
    let plain = match interpreter.eval_toplevel("plain").expect("plain") {
        | Value::Tensor(tensor) => tensor,
        | other => panic!("plain is a tensor, found {}", other.type_name()),
    };
    let a = match interpreter.eval_toplevel("a").expect("a") {
        | Value::Tensor(tensor) => tensor,
        | other => panic!("a is a tensor, found {}", other.type_name()),
    };
    let b = match interpreter.eval_toplevel("b").expect("b") {
        | Value::Tensor(tensor) => tensor,
        | other => panic!("b is a tensor, found {}", other.type_name()),
    };
    assert_eq!(a.shape, b.shape);
    assert_eq!(
        a.dim, b.dim,
        "unit * tensor multiplies the element dimension"
    );
    assert_eq!(
        a.elements().iter().map(float_of).collect::<Vec<_>>(),
        b.elements().iter().map(float_of).collect::<Vec<_>>()
    );
    assert!(
        Rc::ptr_eq(
            plain.buffer().expect("plain buffer"),
            a.buffer().expect("scaled buffer")
        ),
        "a unit scale is dimensional metadata, not an elementwise pass"
    );
}

// ---------------------------------------------------------------------------
// §4.9.3 — Dyn arithmetic
// ---------------------------------------------------------------------------

fn dyn_of(value: Value) -> Value {
    aevia_core::builtins::call_simple("dyn", vec![value]).expect("dyn wraps a scalar")
}

fn dyn_value(value: &Value) -> Rc<aevia_core::value::DynValue> {
    match value {
        | Value::Dyn(dynamic) => dynamic.clone(),
        | other => panic!("expected a Dyn, found {}", other.type_name()),
    }
}

fn binary(
    name: &str,
    left: Value,
    right: Value,
) -> Result<Value, aevia_core::EvalError> {
    let mut interpreter = Interp::new(&aevia_types::CheckedModule::default());
    interpreter.apply_binary(name, left, right, Span::default())
}

/// `+` and `-` require equal run-time dimensions and keep them (§4.9.3).
#[test]
fn dyn_addition_keeps_the_dimension_and_rejects_a_mismatch() {
    let metre = length();
    let left = dyn_of(scalar(1.5, metre.clone()));
    let right = dyn_of(scalar(2.5, metre.clone()));
    let sum = binary("+", left, right).expect("same dimensions add");
    assert_eq!(dyn_value(&sum).dim, metre);
    assert_eq!(
        dyn_value(&sum).value.to_f64().expect("a number"),
        4.0,
        "the payloads add"
    );

    let seconds = dyn_of(scalar(1.0, time()));
    let error =
        binary("+", dyn_of(scalar(1.0, metre)), seconds).expect_err("adding L and T must fail");
    assert_eq!(error.code, "E0412", "Dyn dimension check failed");

    // `-` is the same rule.
    let difference = binary(
        "-",
        dyn_of(scalar(3.0, length())),
        dyn_of(scalar(1.0, length())),
    )
    .expect("same dimensions subtract");
    assert_eq!(dyn_value(&difference).dim, length());
    assert_eq!(
        dyn_value(&difference).value.to_f64().expect("a number"),
        2.0
    );
}

/// `*` adds the dimensions, `/` subtracts them (§4.9.3).
#[test]
fn dyn_multiplication_and_division_combine_dimensions() {
    let product = binary(
        "*",
        dyn_of(scalar(2.0, length())),
        dyn_of(scalar(3.0, length())),
    )
    .expect("multiply");
    let dynamic = dyn_value(&product);
    assert_eq!(dynamic.dim, length().mul(&length()), "L * L = L^2");
    assert_eq!(dynamic.value.to_f64().expect("a number"), 6.0);

    let quotient = binary(
        "/",
        dyn_of(scalar(6.0, length())),
        dyn_of(scalar(3.0, time())),
    )
    .expect("divide");
    let dynamic = dyn_value(&quotient);
    assert_eq!(dynamic.dim, length().div(&time()), "L / T");
    assert!((dynamic.value.to_f64().expect("a number") - 2.0).abs() < 1e-12);
}

/// `Dyn ^ Int` multiplies the dimension exponent; `sqrt(Dyn)` halves it.
#[test]
fn dyn_powers_and_roots_scale_the_dimension_exponent() {
    let squared = binary("^", dyn_of(scalar(3.0, length())), Value::int(2)).expect("Dyn ^ Int");
    let dynamic = dyn_value(&squared);
    assert_eq!(dynamic.payload().to_f64().expect("a number"), 9.0);
    let factors = dynamic.dim.base_factors();
    assert_eq!(factors.len(), 1, "one base dimension");
    assert_eq!(
        *factors[0].1,
        num_rational::BigRational::from_integer(2.into()),
        "the exponent is multiplied: L^2"
    );

    let root = aevia_core::builtins::call_simple(
        "sqrt",
        vec![dyn_of(scalar(9.0, length().mul(&length())))],
    )
    .expect("sqrt of a Dyn");
    let dynamic = dyn_value(&root);
    assert_eq!(dynamic.dim, length(), "sqrt of L^2 is L");
    assert_eq!(dynamic.payload().to_f64().expect("a number"), 3.0);
}

/// §4.9.4: a `Dyn` must be `check`ed before it meets a `Scalar`; the mixed
/// operation is an error at run time, not a silent conversion.
#[test]
fn dyn_and_scalar_do_not_mix_implicitly() {
    let error = binary("+", dyn_of(scalar(1.0, length())), scalar(2.0, length()))
        .expect_err("Dyn + Scalar is not defined");
    assert_eq!(error.code, "E0302");
}

// ---------------------------------------------------------------------------
// §4.9.4 — `check<d>` compares the materialised dimension at run time
// ---------------------------------------------------------------------------

/// The checker materialises `d` for `check<d>` and records it by span; the
/// runtime compares it with the dimension the `Dyn` carries. A mismatch is the
/// `Err(DimError)` (`E0412`) the signature promises, a match is the scalar.
#[test]
fn check_compares_the_materialised_dimension() {
    let source = r#"fn main(): IO Unit = do
    let time = dyn(1.0 s)
    let wrong = check<L>(time)
    match wrong with
    | Ok(_) -> println("accepted")
    | Err(_) -> println("rejected")
    let length = dyn(2.0 m)
    let right = check<L>(length)
    match right with
    | Ok(value) -> println("value {value}")
    | Err(_) -> println("rejected")
"#;
    let mut interpreter = interp(source);
    interpreter.run_main().expect("main runs");
    let output = interpreter.captured();
    assert_eq!(
        output, "rejected\nvalue 2.0 m\n",
        "check<L> rejects a Time Dyn and accepts a Length Dyn"
    );
}

/// Unary `-` preserves the dimension of a `Dyn` (§4.9.3).
#[test]
fn negating_a_dyn_preserves_its_dimension() {
    let source = r#"let d = dyn(2.0 m)
let negated = check<L>(-d)
"#;
    let mut interpreter = interp(source);
    let negated = interpreter.eval_toplevel("negated").expect("negated");
    let Value::Variant(result) = negated else {
        panic!("check answers a Result")
    };
    assert_eq!(result.index, 0, "the dimension is preserved: {result:?}");
    let Value::Num(number) = &result.fields[0] else {
        panic!("the payload is a scalar")
    };
    assert_eq!(number.to_f64().expect("a number"), -2.0);
    assert_eq!(number.dim, length(), "- preserves L");
}

// ---------------------------------------------------------------------------
// §6.10 — rng and par_map
// ---------------------------------------------------------------------------

/// `rng(seed)` is the pure generator: the same seed reproduces the same stream,
/// a different seed gives a different one, and successive calls advance.
#[test]
fn rng_is_a_pure_reproducible_stream() {
    let source = r#"let g = rng(7)
let first = g()
let second = g()
let same_seed = rng(7)
let again = same_seed()
let other_seed = rng(8)
let other = other_seed()
"#;
    let first = float_of(&value(source, "first"));
    let second = float_of(&value(source, "second"));
    let again = float_of(&value(source, "again"));
    let other = float_of(&value(source, "other"));
    assert_eq!(first, again, "same seed, same stream");
    assert_ne!(first, other, "a different seed gives a different stream");
    assert_ne!(first, second, "each call advances the stream");
    assert!((0.0..1.0).contains(&first));
}

/// `rng(0)` must not emit `0.0` then replay `rng(1)` shifted by one step, and
/// adjacent seeds `0..5` must not form a constant step progression mod 1.
#[test]
fn rng_decorrelates_zero_and_adjacent_seeds() {
    let source = r#"let a = rng(0)
let b = rng(1)
let a0 = a()
let a1 = a()
let a2 = a()
let b0 = b()
let b1 = b()
let s0 = rng(0)()
let s1 = rng(1)()
let s2 = rng(2)()
let s3 = rng(3)()
"#;
    let a0 = float_of(&value(source, "a0"));
    let a1 = float_of(&value(source, "a1"));
    let a2 = float_of(&value(source, "a2"));
    let b0 = float_of(&value(source, "b0"));
    let b1 = float_of(&value(source, "b1"));
    assert_ne!(a0, 0.0, "rng(0) first draw must not stick at 0.0");
    assert_ne!(a1, b0, "rng(0) stream must not replay rng(1) shifted by 1");
    assert_ne!(a2, b1, "rng(0) stream must remain distinct from rng(1)");

    let s0 = float_of(&value(source, "s0"));
    let s1 = float_of(&value(source, "s1"));
    let s2 = float_of(&value(source, "s2"));
    let s3 = float_of(&value(source, "s3"));
    let d01 = (s1 - s0).rem_euclid(1.0);
    let d12 = (s2 - s1).rem_euclid(1.0);
    let d23 = (s3 - s2).rem_euclid(1.0);
    assert!((d01 - d12).abs() > 1e-6 || (d12 - d23).abs() > 1e-6);
}

/// `par_map(f, xs)` applies `f` to every element and preserves the input order
/// (§6.10); the result has the input's length and the mapped element values.
#[test]
fn par_map_preserves_the_input_order() {
    let source = r#"let ints = par_map(fn x => x * 2, [1, 2, 3, 4])
let floats = par_map(fn x => x - 0.5, [1.0, 2.0, 3.0])
"#;
    let ints = tensor(source, "ints");
    assert_eq!(ints.shape, vec![4]);
    assert_eq!(
        ints.elements().iter().map(float_of).collect::<Vec<_>>(),
        vec![2.0, 4.0, 6.0, 8.0]
    );
    let floats = tensor(source, "floats");
    assert_eq!(
        floats.elements().iter().map(float_of).collect::<Vec<_>>(),
        vec![0.5, 1.5, 2.5]
    );
}

// ---------------------------------------------------------------------------
// §8.9 — odeint's flatten contract
// ---------------------------------------------------------------------------

/// A record state with `RateOf` fields — the §11.2 shape — integrates through
/// the flatten/rebuild contract: the result is a `Tensor<1, State>` whose
/// elements carry the same fields, in the same order, with the values the ODE
/// produces. The state is chosen so a field swap cannot pass: with `x' = v`,
/// `v' = a`, `x(0)=0`, `v(0)=1`, at `t=1` the answer is `x=1.5`, `v=2`.
#[test]
fn an_ode_with_a_record_state_flattens_and_rebuilds_in_field_order() {
    let source = r#"type State = {
    x: Float[L],
    v: Float[L/T],
}


type Rate = {
    x: Float[L/T],
    v: Float[L/T^2],
}

fn rhs(_t: Float[T], s: State): Rate =
    {
        x = s.v,
        v = 1.0 m/s^2,
    }

let path = odeint(
    rhs,
    { x = 0.0 m, v = 1.0 m/s },
    linspace(0.0 s, 1.0 s, 11),
)
let last = path[-1]
"#;
    let mut interpreter = interp(source);
    let path = match interpreter.eval_toplevel("path").expect("path") {
        | Value::Tensor(tensor) => tensor,
        | other => panic!("the trajectory is a tensor, found {}", other.type_name()),
    };
    assert_eq!(
        path.shape,
        vec![11],
        "one state per time point, Tensor<1, State>"
    );
    let last = interpreter.eval_toplevel("last").expect("last");
    let Value::Record(last) = last else {
        panic!("a trajectory element is a State record")
    };
    let x = float_of(&last.fields["x"]);
    let v = float_of(&last.fields["v"]);
    assert!(
        (x - 1.5).abs() < 1e-3,
        "x(1) = v0*t + a*t^2/2 = 1.5, found {x}"
    );
    assert!((v - 2.0).abs() < 1e-3, "v(1) = v0 + a*t = 2, found {v}");
    // Every element is a full State: a short or reordered flatten would drop a
    // field here.
    let elements = path.elements();
    let Value::Record(first) = &elements[0] else {
        panic!("the first trajectory element is a record")
    };
    assert_eq!(
        first.fields.keys().map(String::as_str).collect::<Vec<_>>(),
        vec!["x", "v"],
        "the record is rebuilt with its declared field order"
    );
}

#[test]
fn an_ode_record_rate_is_matched_by_field_name() {
    let source = r#"type State = { x: Float[L], v: Float[L/T] }
type Rate = { x: Float[L/T], v: Float[L/T^2] }
fn rhs(_t: Float[T], s: State): Rate = { v = 1.0 m/s^2, x = s.v }
let path = odeint(rhs, { x = 0.0 m, v = 1.0 m/s }, [0.0 s, 1.0 s])
let last = path[-1]
"#;
    let Value::Record(last) = value(source, "last") else {
        panic!("expected a state")
    };
    assert!((float_of(&last.fields["x"]) - 1.5).abs() < 1e-6);
    assert!((float_of(&last.fields["v"]) - 2.0).abs() < 1e-6);
}

#[test]
fn native_ode_rhs_must_match_shape_and_rate_dimension() {
    use aevia_core::value::NativeFn;
    let run = |rhs_value: Value, initial: Value| {
        let rhs = Value::Native(Rc::new(NativeFn(Box::new(
            move |_interp: &mut Interp, _args: Vec<Value>, _span: Span| Ok(rhs_value.clone()),
        ))));
        let times = aevia_core::eval::build_tensor(
            vec![scalar(0.0, time()), scalar(1.0, time())],
            vec![2],
            time(),
        );
        let mut interpreter = Interp::new(&aevia_types::CheckedModule::default());
        interpreter.call_named("odeint", vec![rhs, initial, times], Span::default())
    };
    // A dimensionless derivative of a length state is not length/time.
    let error = run(Value::float(1.0), scalar(0.0, length())).expect_err("wrong rate dimension");
    assert_eq!(error.code, "E0401");
    // Same number of elements, but a different tensor shape.
    let initial =
        aevia_core::eval::build_tensor(vec![Value::float(0.0); 4], vec![2, 2], Dim::one());
    let derivative = aevia_core::eval::build_tensor(
        vec![scalar(1.0, Dim::one().div(&time())); 4],
        vec![4],
        Dim::one().div(&time()),
    );
    let error = run(derivative, initial).expect_err("wrong rate shape");
    assert_eq!(error.code, "E0302");
}

/// A right-hand side that answers a different number of components than the
/// state is a runtime error, not a silently zero-padded integration. The
/// checker's `RateOf` prevents this from a well-typed program, so the guard is
/// driven through the builtin with a native right-hand side.
#[test]
fn an_ode_rhs_with_the_wrong_rate_count_is_an_error() {
    use aevia_core::value::NativeFn;
    let rhs = Value::Native(Rc::new(NativeFn(Box::new(
        |_interp: &mut Interp, _args: Vec<Value>, _span: Span| {
            // Two rates for a one-component state.
            Ok(aevia_core::eval::build_tensor(
                vec![Value::float(1.0), Value::float(2.0)],
                vec![2],
                Dim::one(),
            ))
        },
    ))));
    let initial = Value::float(0.0);
    let times = aevia_core::eval::build_tensor(
        vec![
            Value::float(0.0),
            Value::float(0.25),
            Value::float(0.5),
            Value::float(1.0),
        ],
        vec![4],
        time(),
    );
    let mut interpreter = Interp::new(&aevia_types::CheckedModule::default());
    let error = interpreter
        .call_named("odeint", vec![rhs, initial, times], Span::default())
        .expect_err("a rate-count mismatch is an error");
    assert_eq!(error.code, "E0302");
    assert!(
        error.message.contains("2 rate") && error.message.contains("1 component"),
        "the message names both counts: {}",
        error.message
    );
}

/// `delta_to` shows a difference with the unit's scale only (§5.4.1): the
/// offset of an affine unit applies to points, not to differences.
#[test]
fn delta_to_displays_a_temperature_difference_without_the_offset() {
    let shown = match value(
        "let shown = show(delta_to(degC, 10.0 K))
",
        "shown",
    ) {
        | Value::Str(text) => text.to_string(),
        | other => panic!("expected a string, found {}", other.type_name()),
    };
    assert!(shown.contains("10"), "{shown}");
    assert!(!shown.contains("263"), "{shown}");
}

#[test]
fn point_minus_difference_cools_without_losing_display_unit() {
    let cooled = match value("let cooled = show(25.0 °C - 10.0 K)\n", "cooled") {
        | Value::Str(text) => text.to_string(),
        | other => panic!("expected a string, found {}", other.type_name()),
    };
    assert!(cooled.contains("15"), "{cooled}");
    assert!(cooled.contains("°C"), "{cooled}");

    let num = value("let r = 25.0 °C - 10.0 K\n", "r");
    let Value::Num(num) = num else {
        panic!("expected a number, found {}", num.type_name());
    };
    let k = num.to_f64().expect("float");
    assert!((k - 288.15).abs() < 1e-9, "got {k}");
}

#[test]
fn normalized_unit_display_omits_zero_and_unit_exponents() {
    let text = |src: &str, name: &str| {
        match value(src, name) {
            | Value::Str(s) => s.to_string(),
            | other => panic!("expected string, got {}", other.type_name()),
        }
    };

    assert_eq!(text("let s = show(1.0 m^0)\n", "s"), "1.0");
    assert_eq!(text("let a = 1.0 m^0\nlet s = show(a + 1.0)\n", "s"), "2.0");
    assert_eq!(text("let a = 1.0 m^0\nlet s = show(a * 2.0)\n", "s"), "2.0");
    assert_eq!(text("let s = show(1.0 (m^(2/2)))\n", "s"), "1.0 m");
    assert_eq!(text("let s = show(1.0 (m^1.0))\n", "s"), "1.0 m");
    assert_eq!(text("let s = show(1.0 (m/m))\n", "s"), "1.0");
}

#[test]
fn parenthesised_numeric_quantity_literals_work() {
    let source = concat!(
        "let half: Real[L] = (1/2) m\n",
        "let half_inferred = (1/2) m\n",
        "let sum_len = (2 + 3) km\n",
        "let dec_len: Float[L] = (1.5) km\n",
    );
    let Value::Num(half) = value(source, "half") else {
        panic!("expected number");
    };
    assert_eq!(half.to_f64().expect("float"), 0.5);
    let Value::Num(half_inferred) = value(source, "half_inferred") else {
        panic!("expected number");
    };
    assert_eq!(half_inferred.to_f64().expect("float"), 0.5);
    let Value::Num(sum_len) = value(source, "sum_len") else {
        panic!("expected number");
    };
    assert_eq!(sum_len.to_f64().expect("float"), 5000.0);
    let Value::Num(dec_len) = value(source, "dec_len") else {
        panic!("expected number");
    };
    assert_eq!(dec_len.to_f64().expect("float"), 1500.0);
}

#[test]
fn percent_unit_value_converts_and_combines_with_units() {
    let text = |src: &str, name: &str| {
        match value(src, name) {
            | Value::Str(s) => s.to_string(),
            | other => panic!("expected string, got {}", other.type_name()),
        }
    };

    assert_eq!(text("let s = show(to(%, 0.5))\n", "s"), "50.0 %");
    assert_eq!(text("let s = show(to(%, 1 / 2))\n", "s"), "50 %");
    assert_eq!(text("let s = show(value_in(%, 0.5))\n", "s"), "50.0");
    assert_eq!(text("let s = show(to(m * %, 0.5 m))\n", "s"), "50.0 m*%");
    let rate = value("let r = 2.0 (%/s)\n", "r");
    let Value::Num(num) = rate else {
        panic!("expected num, got {}", rate.type_name());
    };
    assert!((num.to_f64().expect("float") - 0.02).abs() < 1e-12);
    let out = text(
        "let rate_unit = % / s\nlet out = show(to(rate_unit, 0.02 / s))\n",
        "out",
    );
    assert_eq!(out, "2.0 %/s");
}

#[test]
fn unit_exponentiation_supports_integer_negative_and_rational_powers() {
    let source = concat!(
        "let sq = show(m^2)\n",
        "let inv = show(s^-1)\n",
        "let root = show(m^(1/2))\n",
        "let scaled = 5 * km^2\n",
        "let area_str = show(scaled)\n",
    );
    let Value::Str(sq) = value(source, "sq") else {
        panic!("expected string");
    };
    assert_eq!(sq.as_ref(), "m^2");

    let Value::Str(inv) = value(source, "inv") else {
        panic!("expected string");
    };
    assert_eq!(inv.as_ref(), "s^-1");

    let Value::Str(root) = value(source, "root") else {
        panic!("expected string");
    };
    assert_eq!(root.as_ref(), "m^(1/2)");

    let Value::Num(scaled) = value(source, "scaled") else {
        panic!("expected scaled quantity");
    };
    assert_eq!(scaled.to_f64().expect("float"), 5_000_000.0);
    let Value::Str(area_str) = value(source, "area_str") else {
        panic!("expected string");
    };
    assert!(area_str.contains("km^2"), "{area_str}");
}

#[test]
fn min_unit_value_works_with_to_value_in_and_unit_params() {
    let program = r#"fn convert(u: Unit[T], t: Float[T]): Float = value_in(u, t)
let u: Unit[T] = min
let shown = show(to(min, 90.0 s))
let direct = value_in(min, 90.0 s)
let indirect = convert(min, 90.0 s)
let bound = value_in(u, 120.0 s)
let smaller = min(3, 5)
"#;
    let shown = match value(program, "shown") {
        | Value::Str(text) => text.to_string(),
        | other => panic!("expected a string, found {}", other.type_name()),
    };
    assert_eq!(shown, "1.5 min");

    let Value::Num(direct) = value(program, "direct") else {
        panic!("expected a number");
    };
    assert!((direct.to_f64().expect("float") - 1.5).abs() < 1e-9);

    let Value::Num(indirect) = value(program, "indirect") else {
        panic!("expected a number");
    };
    assert!((indirect.to_f64().expect("float") - 1.5).abs() < 1e-9);

    let Value::Num(bound) = value(program, "bound") else {
        panic!("expected a number");
    };
    assert!((bound.to_f64().expect("float") - 2.0).abs() < 1e-9);

    let Value::Num(smaller) = value(program, "smaller") else {
        panic!("expected a number");
    };
    assert_eq!(smaller.to_f64().expect("float"), 3.0);
}
#[test]
fn closed_decimal_literal_folds_exactly_in_do_block_on_ast_and_ir() {
    let source = concat!(
        "fn main(): IO Unit = do\n",
        "    println(1/3 + 0.1)\n",
        "    println(0.1 + 1/3)\n",
        "    let x: Real = 1/3\n",
        "    println(x + 0.1)\n",
        "    println((1/3 + 0.1) + 0.2)\n",
        "    println(repr(1.0 / 3.0 + 0.1))\n",
    );
    for mode in [aevia_core::Mode::Ast, aevia_core::Mode::Ir] {
        let compilation = compile("runtime_dim.aev", source);
        assert!(!compilation.diagnostics.has_errors());
        assert!(
            !compilation
                .diagnostics
                .items
                .iter()
                .any(|item| item.code == "W0302"),
            "unexpected W0302 warning in mode {mode:?}"
        );
        let module = compilation.module.expect("module");
        let mut interpreter = Interp::new(&compilation.checked)
            .with_mode(mode)
            .with_buffer();
        let load_diags = interpreter.load(&module);
        assert!(!load_diags.has_errors());
        interpreter.run_main().expect("main runs");
        let out = interpreter.captured();
        let lines: Vec<_> = out.lines().collect();
        assert_eq!(lines.len(), 5, "mode {mode:?} output:\n{out}");
        assert_eq!(lines[0], "13/30", "mode {mode:?}");
        assert_eq!(lines[1], "13/30", "mode {mode:?}");
        assert_eq!(lines[2], "13/30", "mode {mode:?}");
        assert_eq!(lines[3], "19/30", "mode {mode:?}");
        assert!(
            lines[4].contains('.'),
            "expected Float repr with decimal point in mode {mode:?}, got `{}`",
            lines[4]
        );
    }
}

#[test]
fn atan2_and_hypot_exact_symbolic_and_float_work_on_ast_and_ir() {
    let source = r#"fn main(): IO Unit = do
    println(repr(hypot(9007199254740993, 0)))
    println(repr(hypot(3, 4)))
    println(hypot(3 m, 4 m))
    println(repr(hypot(1, 1)))
    println(repr(hypot(3.0, 4.0)))
    println(decide(atan2(1, 1) == pi / 4))
    println(decide(atan2(-1, -1) == -3 * pi / 4))
    match approx(hypot(1, 1)) with
    | Ok(v) -> println(approx_eq(v, sqrt(2.0), 1e-11))
    | Err(e) -> println("err: {e}")
    match approx(atan2(3, 4)) with
    | Ok(v) -> println(approx_eq(v, atan2(3.0, 4.0), 1e-11))
    | Err(e) -> println("err: {e}")
    println(approx_eq(atan2(3.0, 4.0), 0.6435011087932844, 1e-12))
    match approx(hypot(10^200, 1)) with
    | Ok(v) -> println(approx_eq(v, 1e200, 1e188))
    | Err(e) -> println("err: {e}")
    match approx(hypot(1 / 10^200, 1 / 10^200)) with
    | Ok(v) -> println(approx_eq(v, sqrt(2.0) * 1e-200, 1e-212))
    | Err(e) -> println("err: {e}")
    match approx(atan2(10^400, 2 * 10^400)) with
    | Ok(v) -> println(approx_eq(v, atan2(1.0, 2.0), 1e-11))
    | Err(e) -> println("err: {e}")
"#;
    let compilation = aevia_core::compile("atan2_hypot.aev", source);
    assert!(
        !compilation.diagnostics.has_errors(),
        "unexpected diagnostics: {:?}",
        compilation.diagnostics.items
    );
    let module = compilation.module.as_ref().expect("parsed");
    for mode in [aevia_core::Mode::Ast, aevia_core::Mode::Ir] {
        let mut interp = Interp::new(&compilation.checked)
            .with_buffer()
            .with_mode(mode);
        interp.load(module);
        interp.run_main().expect("main runs");
        assert_eq!(
            interp.captured(),
            "9007199254740993\n5\n5 m\nsqrt(2)\n5.0\nSome(true)\nSome(true)\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\n"
        );
    }
}

#[test]
fn affine_temperature_conversions_stay_exact_on_ast_and_ir() {
    let source = concat!(
        "fn main(): IO Unit = do\n",
        "    println(show(to(degF, 100 degC)))\n",
        "    println(show(to(degC, 212 degF)))\n",
        "    println(show(to(degF, 0 degC)))\n",
        "    println(show(to(degC, 32 degF)))\n",
        "    println(show(to(degF, 37 degC)))\n",
        "    println(show(to(K, 100 degC)))\n",
        "    println(show(to(degC, 32 degF) == 0 degC))\n",
        "    println(show(to(degC, 32.0 degF) == 0.0 degC))\n",
        "    println(show(value_in(degC, 32 degF) == 0.0))\n",
        "    println(show(value_in(degF, 100 degC) == 212.0))\n",
        "    println(show(to(degC, point(32.0, degF))))\n",
        "    println(show(9007199254740993.0 degC == point(9007199254740993.0, degC)))\n",
    );
    let expected = [
        "212 °F", "100 °C", "32 °F", "0 °C", "98.6 °F", "373.15 K", "true", "true", "true", "true",
        "0.0 °C", "true",
    ];
    for mode in [aevia_core::Mode::Ast, aevia_core::Mode::Ir] {
        let compilation = compile("runtime_dim.aev", source);
        assert!(
            !compilation.diagnostics.has_errors(),
            "compile errors: {:?}",
            compilation.diagnostics.items
        );
        let module = compilation.module.expect("module");
        let mut interpreter = Interp::new(&compilation.checked)
            .with_mode(mode)
            .with_buffer();
        let load_diags = interpreter.load(&module);
        assert!(
            !load_diags.has_errors(),
            "load errors: {:?}",
            load_diags.items
        );
        interpreter.run_main().expect("main runs");
        let out = interpreter.captured();
        let lines: Vec<_> = out.lines().collect();
        assert_eq!(lines, expected, "mode {mode:?}");
    }
}

#[test]
fn to_converts_exact_and_symbolic_pi_units() {
    let cases = [
        ("let a = show(to(deg, pi / 6))\n", "a", "30 °"),
        ("let b = show(to(deg, 30 deg))\n", "b", "30 °"),
        ("let c = show(to(arcmin, 1 deg))\n", "c", "60 arcmin"),
        ("let d = show(to(arcsec, 1 arcmin))\n", "d", "60 arcsec"),
        ("let z = show(to(deg, 0))\n", "z", "0 °"),
    ];
    for (src, name, expected) in cases {
        let got = match value(src, name) {
            | Value::Str(text) => text.to_string(),
            | other => panic!("expected a string, found {}", other.type_name()),
        };
        assert_eq!(got, expected, "for `{src}`");
    }
    let one_deg = match value("let x = show(to(deg, 1))\n", "x") {
        | Value::Str(text) => text.to_string(),
        | other => panic!("expected a string, found {}", other.type_name()),
    };
    assert!(
        one_deg.starts_with("57.2957795") && one_deg.ends_with(" °"),
        "expected converted float with degree unit, got `{one_deg}`"
    );
    let one_deg_repr = match value("let x = repr(to(deg, 1))\n", "x") {
        | Value::Str(text) => text.to_string(),
        | other => panic!("expected a string, found {}", other.type_name()),
    };
    assert_eq!(one_deg_repr, "1");
    let tiny_deg = match value("let x = show(to(deg, 1 / 10^325))\n", "x") {
        | Value::Str(text) => text.to_string(),
        | other => panic!("expected a string, found {}", other.type_name()),
    };
    assert_ne!(tiny_deg, "0 °");
    assert!(
        !tiny_deg.ends_with(" °"),
        "unexpected deg fallback `{tiny_deg}`"
    );
}

#[test]
fn inch_unit_in_works_end_to_end_on_ast_and_ir() {
    let source = concat!(
        "fn main(): IO Unit = do\n",
        "    let len = 1.0 in\n",
        "    let foot = 12 in\n",
        "    let two_ft = 24 in\n",
        "    let let_in = let x = 1.0 in in x\n",
        "    let sub_in = let x = 3.0 in - 1.0 in in x\n",
        "    let neg_body = let x = 2 in -1\n",
        "    let qual_in = let x = 1.0 Units.SI.in in x\n",
        "    println(show(value_in(cm, len)))\n",
        "    println(show(foot == 1 ft))\n",
        "    println(show(value_in(ft, two_ft)))\n",
        "    println(show(value_in(cm, let_in)))\n",
        "    println(show(value_in(cm, sub_in)))\n",
        "    println(show(neg_body))\n",
        "    println(show(value_in(cm, qual_in)))\n",
    );
    let expected = ["2.54", "true", "2.0", "2.54", "5.08", "-1", "2.54"];
    for mode in [aevia_core::Mode::Ast, aevia_core::Mode::Ir] {
        let compilation = compile("runtime_dim.aev", source);
        assert!(
            !compilation.diagnostics.has_errors(),
            "compile errors: {:?}",
            compilation.diagnostics.items
        );
        let module = compilation.module.expect("module");
        let mut interpreter = Interp::new(&compilation.checked)
            .with_mode(mode)
            .with_buffer();
        let load_diags = interpreter.load(&module);
        assert!(
            !load_diags.has_errors(),
            "load errors: {:?}",
            load_diags.items
        );
        interpreter.run_main().expect("main runs");
        let out = interpreter.captured();
        let lines: Vec<_> = out.lines().collect();
        assert_eq!(lines, expected, "mode {mode:?}");
    }
}

#[test]
fn approx_float_and_tolerance_work_on_ast_and_ir() {
    let source = r#"fn g(x: Float): Float = x
fn gm(x: Float[L]): Float[L] = x
fn main(): IO Unit = do
    println(approx(g(1.0)))
    println(approx(1/3, 1e-6))
    println(approx(sqrt(2), 1e-6))
    println(approx(1/3, sqrt(2) / 1000000))
    println(approx(gm(2.5 m), 1e-6))
    println(approx(sqrt(2), 0.0))
    println(approx(sqrt(2), -1.0))
"#;
    let compilation = aevia_core::compile("approx_tol.aev", source);
    assert!(
        !compilation.diagnostics.has_errors(),
        "unexpected diagnostics: {:?}",
        compilation.diagnostics.items
    );
    let module = compilation.module.as_ref().expect("parsed");
    for mode in [aevia_core::Mode::Ast, aevia_core::Mode::Ir] {
        let mut interp = Interp::new(&compilation.checked)
            .with_buffer()
            .with_mode(mode);
        interp.load(module);
        interp.run_main().expect("main runs");
        let lines: Vec<String> = interp.captured().lines().map(ToString::to_string).collect();
        assert_eq!(lines.len(), 7, "lines = {lines:?}");
        assert_eq!(lines[0], "Ok(1.0)");
        assert!(lines[1].starts_with("Ok(0.333333"), "{}", lines[1]);
        assert!(lines[2].starts_with("Ok(1.414213"), "{}", lines[2]);
        assert!(lines[3].starts_with("Ok(0.333333"), "{}", lines[3]);
        assert_eq!(lines[4], "Ok(2.5 m)");
        assert!(lines[5].starts_with("Err("), "{}", lines[5]);
        assert!(lines[6].starts_with("Err("), "{}", lines[6]);
    }
}

#[test]
fn log2_and_log10_exact_folding_and_approx_work_on_ast_and_ir() {
    let source = r#"fn main(): IO Unit = do
    println(repr(log10(1000)))
    println(repr(log10(1/100)))
    println(approx(log10(1000)))
    println(repr(log2(1024)))
    println(approx(log2(1024)))
    println(log10(0))
    println(log2(0))
    println(log10(1000.0))
    let a = approx(log10(2))
    let b = approx(log2(3))
    match a with
    | Ok(v) -> println(approx_eq(v, 0.3010299956639812, 1e-11))
    | Err(e) -> println("err: {e}")
    match b with
    | Ok(v) -> println(approx_eq(v, 1.584962500721156, 1e-11))
    | Err(e) -> println("err: {e}")
    let neg = approx(log10(-1))
    match neg with
    | Ok(v) -> println("unexpected ok: {v}")
    | Err(_) -> println("domain err")
"#;
    let compilation = aevia_core::compile("log_exact.aev", source);
    assert!(
        !compilation.diagnostics.has_errors(),
        "unexpected diagnostics: {:?}",
        compilation.diagnostics.items
    );
    let module = compilation.module.as_ref().expect("parsed");
    for mode in [aevia_core::Mode::Ast, aevia_core::Mode::Ir] {
        let mut interp = Interp::new(&compilation.checked)
            .with_buffer()
            .with_mode(mode);
        interp.load(module);
        interp.run_main().expect("main runs");
        assert_eq!(
            interp.captured(),
            "3\n-2\nOk(3.0)\n10\nOk(10.0)\n-oo\n-oo\n3.0\ntrue\ntrue\ndomain err\n"
        );
    }
}

#[test]
fn do_let_generalized_bindings_run_on_ast_and_ir() {
    let source = r#"fn main(): IO Unit = do
    let id = fn (x) => x
    let add = fn (x, y) => x + y
    println(id(1))
    println(id(true))
    println(id("hi"))
    println(add(1 m, 2 m))
    println(add(1 s, 2 s))
"#;
    let compilation = aevia_core::compile("do_let.aev", source);
    assert!(
        !compilation.diagnostics.has_errors(),
        "unexpected diagnostics: {:?}",
        compilation.diagnostics.items
    );
    let module = compilation.module.as_ref().expect("parsed");
    for mode in [aevia_core::Mode::Ast, aevia_core::Mode::Ir] {
        let mut interp = Interp::new(&compilation.checked)
            .with_buffer()
            .with_mode(mode);
        interp.load(module);
        interp.run_main().expect("main runs");
        assert_eq!(interp.captured(), "1\ntrue\nhi\n3 m\n3 s\n");
    }
}

#[test]
fn two_arg_round_preserves_exact_int_and_real_on_ast_and_ir() {
    let source = r#"fn main(): IO Unit = do
    println(repr(round(12345, 0)))
    println(repr(round(25/10, 0)))
    println(repr(round(201/200, 2)))
    println(decide(round(201/200, 2) == 101/100))
    let a: Real = round(1/3, 2)
    println(decide(a == 33/100))
    println(repr(a * 300))
    println(repr(round(1250, -2)))
    println(repr(round(-1250, -2)))
    println(repr(round(12345, -1000000)))
    println(decide(round(-201/200, 2) == -101/100))
    println(round((25/10) m, 0))
    println(repr(round(1.5, 0)))
    let x = symbol("x")
    let expr: Real = round(x, 2)
    println(repr(subst(x, 1/3, expr)))
"#;
    let compilation = aevia_core::compile("round_exact.aev", source);
    assert!(
        !compilation.diagnostics.has_errors(),
        "unexpected diagnostics: {:?}",
        compilation.diagnostics.items
    );
    let module = compilation.module.as_ref().expect("parsed");
    for mode in [aevia_core::Mode::Ast, aevia_core::Mode::Ir] {
        let mut interp = Interp::new(&compilation.checked)
            .with_buffer()
            .with_mode(mode);
        interp.load(module);
        interp.run_main().expect("main runs");
        assert_eq!(
            interp.captured(),
            "12345\n3\n101/100\nSome(true)\nSome(true)\n99\n1300\n-1300\n0\nSome(true)\n3 m\n2.0\n33/100\n"
        );
    }
}

#[test]
fn repr_preserves_zero_sized_multi_rank_tensor_shape_on_ast_and_ir() {
    let source = r#"fn main(): IO Unit = do
    let a = zeros(0, 2)
    let c = zeros(0, 0)
    let row_empty = zeros(2, 0)
    let mid_zero = zeros(2, 0, 3)
    let v0 = zeros(0)
    let adim = zeros(0, 2) * 1 m
    println(repr(a))
    println(repr(c))
    println(repr(a) == repr(c))
    println(repr(row_empty))
    println(repr(mid_zero))
    println(repr(v0))
    println(repr(adim))
"#;
    let compilation = aevia_core::compile("repr_zeros.aev", source);
    assert!(
        !compilation.diagnostics.has_errors(),
        "unexpected diagnostics: {:?}",
        compilation.diagnostics.items
    );
    let module = compilation.module.as_ref().expect("parsed");
    let expected_lines = [
        ("zeros(0, 2)", vec![0, 2], Dim::one()),
        ("zeros(0, 0)", vec![0, 0], Dim::one()),
        ("false", vec![], Dim::one()),
        ("[[], []]", vec![2, 0], Dim::one()),
        ("zeros(2, 0, 3)", vec![2, 0, 3], Dim::one()),
        ("[]", vec![0], Dim::one()),
        ("zeros(0, 2) * 1 m", vec![0, 2], length()),
    ];
    for mode in [aevia_core::Mode::Ast, aevia_core::Mode::Ir] {
        let mut interp = Interp::new(&compilation.checked)
            .with_buffer()
            .with_mode(mode);
        interp.load(module);
        interp.run_main().expect("main runs");
        let lines: Vec<String> = interp.captured().lines().map(ToString::to_string).collect();
        let expected_text: Vec<&str> = expected_lines.iter().map(|(text, _, _)| *text).collect();
        assert_eq!(lines, expected_text);
    }

    for (repr_expr, expected_shape, expected_dim) in [
        ("zeros(0, 2)", vec![0, 2], Dim::one()),
        ("zeros(0, 0)", vec![0, 0], Dim::one()),
        ("zeros(2, 0, 3)", vec![2, 0, 3], Dim::one()),
        ("zeros(0, 2) * 1 m", vec![0, 2], length()),
    ] {
        let roundtrip_source = format!("let roundtrip = {repr_expr}\n");
        let parsed = tensor(&roundtrip_source, "roundtrip");
        assert_eq!(parsed.shape, expected_shape, "repr = {repr_expr}");
        assert_eq!(parsed.dim, expected_dim, "repr = {repr_expr}");
    }
}

#[test]
fn enumerate_destructuring_works_on_ast_and_ir() {
    let source = r#"fn main(): IO Unit = do
    let e = enumerate([5, 6])
    println(e)
    match e[0] with
    | { index = i, value = v } -> println("record ok: {i}, {v}")
    let rows = enumerate([[1, 2], [3, 4]])
    match rows[1] with
    | { index = i, value = row } -> println("row {i}: {row}")
"#;
    let compilation = aevia_core::compile("enum_record.aev", source);
    assert!(
        !compilation.diagnostics.has_errors(),
        "unexpected diagnostics: {:?}",
        compilation.diagnostics.items
    );
    let module = compilation.module.as_ref().expect("parsed");
    for mode in [aevia_core::Mode::Ast, aevia_core::Mode::Ir] {
        let mut interp = Interp::new(&compilation.checked)
            .with_buffer()
            .with_mode(mode);
        interp.load(module);
        interp.run_main().expect("main runs");
        assert_eq!(
            interp.captured(),
            "[{ index = 0, value = 5 }, { index = 1, value = 6 }]\nrecord ok: 0, 5\nrow 1: [3, 4]\n"
        );
    }
}

#[test]
fn map_operations_work_on_ast_and_ir() {
    let source = r#"fn main(): IO Unit = do
    let empty: Map<String, Int> = map_empty()
    println(show(empty))
    println(repr(empty))
    let m = map_of([("b", 2), ("a", 1), ("b", 20)])
    println(show(m))
    println(repr(m))
    println(length(m))
    println(map_get("b", m))
    println(map_get("z", m))
    println(map_contains("a", m))
    println(map_keys(m))
    println(map_values(m))
    let m2 = map_insert(m, "c", 3)
    println(length(m))
    println(length(m2))
    let m3 = map_remove(m2, "c")
    println(m == m3)
    println(map_entries(m3))
"#;
    let compilation = aevia_core::compile("map_ops.aev", source);
    assert!(
        !compilation.diagnostics.has_errors(),
        "unexpected diagnostics: {:?}",
        compilation.diagnostics.items
    );
    let module = compilation.module.as_ref().expect("parsed");
    for mode in [aevia_core::Mode::Ast, aevia_core::Mode::Ir] {
        let mut interp = Interp::new(&compilation.checked)
            .with_buffer()
            .with_mode(mode);
        interp.load(module);
        interp.run_main().expect("main runs");
        assert_eq!(
            interp.captured(),
            "Map {}\nmap_empty()\nMap { a => 1, b => 20 }\nmap_of([(\"a\", 1), (\"b\", 20)])\n2\nSome(20)\nNone\ntrue\n[\"a\", \"b\"]\n[1, 20]\n2\n3\ntrue\n[(\"a\", 1), (\"b\", 20)]\n"
        );
    }
}
