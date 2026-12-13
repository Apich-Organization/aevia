# `Math`

Source: `stdlib/Math.aev`

The `Math` module of §8.20.

## `let acos`

```aevia
let acos = acos
```

Inverse cosine in radians.

**Signature:** `acos : Scalar<ρ,1> -> Scalar<ρ,1>`

**Kernel signature** (overlay):
- `acos : (Real) -> Real`
- `acos : (Dyn<term>) -> Dyn<term>`

**Dimensions:** the result is dimensionless

The argument must be dimensionless and in [-1, 1]; outside that range it is a runtime error (E0806).

**Examples:**
```text
acos(0.5)
```

*Source: Aevia standard library guide.*
## `let acosh`

```aevia
let acosh = acosh
```

Inverse hyperbolic cosine.

**Signature:** `acosh : Scalar<ρ,1> -> Scalar<ρ,1>`

**Kernel signature** (overlay):
- `acosh : (Real) -> Real`
- `acosh : (Dyn<term>) -> Dyn<term>`

**Dimensions:** the result is dimensionless

The argument must be at least 1; smaller arguments are a runtime error (E0806).

**Examples:**
```text
acosh(2.0)
```

*Source: Aevia standard library guide.*
## `let asin`

```aevia
let asin = asin
```

Inverse sine in radians.

**Signature:** `asin : Scalar<ρ,1> -> Scalar<ρ,1>`

**Kernel signature** (overlay):
- `asin : (Real) -> Real`
- `asin : (Dyn<term>) -> Dyn<term>`

**Dimensions:** the result is dimensionless

The argument must be dimensionless and in [-1, 1]; outside that range it is a runtime error (E0806).

**Examples:**
```text
asin(1.0)
```

*Source: Aevia standard library guide.*
## `let asinh`

```aevia
let asinh = asinh
```

Inverse hyperbolic sine of a dimensionless argument.

**Signature:** `asinh : Scalar<ρ,1> -> Scalar<ρ,1>`

**Kernel signature** (overlay):
- `asinh : (Real) -> Real`
- `asinh : (Dyn<term>) -> Dyn<term>`

**Dimensions:** the result is dimensionless

Defined for every real input.

**Examples:**
```text
asinh(1.0)
```

*Source: Aevia standard library guide.*
## `let atan`

```aevia
let atan = atan
```

Inverse tangent in radians, in (-pi/2, pi/2).

**Signature:** `atan : Scalar<ρ,1> -> Scalar<ρ,1>`

**Kernel signature** (overlay):
- `atan : (Real) -> Real`
- `atan : (Dyn<term>) -> Dyn<term>`

**Dimensions:** the result is dimensionless

For the angle of a point (x, y) use atan2, which also knows the quadrant.

**Examples:**
```text
atan(1.0)
```

*Source: Aevia standard library guide.*
## `let atan2`

```aevia
let atan2 = atan2
```

The angle, in radians in (-pi, pi], of the point (x, y) measured from the positive x axis; note the order atan2(y, x).

**Signature:** `atan2 : (Scalar<ρ,d>, Scalar<ρ,d>) -> Scalar<ρ,1>`

**Kernel signature** (overlay):
- `atan2 : (Real, Real) -> Real`
- `atan2 : (Dyn<term>, Dyn<term>) -> Dyn<term>`

**Dimensions:** the result is an angle (dimensionless)

Both arguments must have the same dimension, so lengths work directly and the result is dimensionless.

**Examples:**
```text
atan2(1.0, -1.0)
atan2(2.0 m, 2.0 m)
```

*Source: Aevia standard library guide.*
## `let atanh`

```aevia
let atanh = atanh
```

Inverse hyperbolic tangent.

**Signature:** `atanh : Scalar<ρ,1> -> Scalar<ρ,1>`

**Kernel signature** (overlay):
- `atanh : (Real) -> Real`
- `atanh : (Dyn<term>) -> Dyn<term>`

**Dimensions:** the result is dimensionless

The argument must lie between -1 and 1; beyond that range it is a runtime error (E0806), and at exactly 1 or -1 a Float gives an infinity.

**Examples:**
```text
atanh(0.5)
```

*Source: Aevia standard library guide.*
## `let cbrt`

```aevia
let cbrt = cbrt
```

Cube root of an Int, Real or Float.

**Signature:** `cbrt : Scalar<ρ,d> -> Scalar<ρ,d^(1/3)>`

**Kernel signature** (overlay):
- `cbrt : (Real) -> Real`
- `cbrt : (Dyn<term>) -> Dyn<term>`

**Dimensions:** kernel rule `Root(3)`

The result dimension is the argument's dimension to the power 1/3, so cbrt(8 m^3) is 2 m. Negative arguments give the real cube root.

**Examples:**
```text
cbrt(27.0)
cbrt(8 m^3)
```

*Source: Aevia standard library guide.*
## `let cos`

```aevia
let cos = cos
```

Trigonometric function.

**Signature:** `cos : Scalar<ρ,1> -> Scalar<ρ,1>`

**Signature:** `cos : Complex[1] -> Complex[1]`

**Kernel signature** (overlay):
- `cos : (Real) -> Real`
- `cos : (Dyn<term>) -> Dyn<term>`

**Dimensions:** the result is dimensionless

Its argument must be dimensionless; angle units such as deg carry an exact conversion scale.

**Examples:**
```text
sin(30 deg)
cos(0.0)
```

*Source: Aevia standard library guide.*
## `let cosh`

```aevia
let cosh = cosh
```

Hyperbolic cosine of a dimensionless argument.

**Signature:** `cosh : Scalar<ρ,1> -> Scalar<ρ,1>`

**Kernel signature** (overlay):
- `cosh : (Real) -> Real`
- `cosh : (Dyn<term>) -> Dyn<term>`

**Dimensions:** the result is dimensionless

**Examples:**
```text
cosh(0.0)
```

*Source: Aevia standard library guide.*
## `let curry`

```aevia
let curry = curry
```

curry(f) turns a two-argument function into a function that takes one argument and returns a function waiting for the other.

**Signature:** `curry : ((a, b) -> c) -> (a -> (b -> c))`

**Examples:**
```text
curry(fn (a, b) => a + b)(1)(2)
```

*Source: Aevia standard library guide.*
## `let e`

```aevia
let e = e
```

Euler's number 2.718…, as an exact symbolic Real constant.

**Signature:** `e : Real[1]`

It stays exact until you ask for a Float with approx, so exp(1) and e are the same value.

**Examples:**
```text
approx(e)
```

*Source: Aevia standard library guide.*
## `let exp`

```aevia
let exp = exp
```

Exponential or logarithmic function on a dimensionless input.

**Signature:** `exp : Scalar<ρ,1> -> Scalar<ρ,1>`

**Kernel signature** (overlay):
- `exp : (Real) -> Real`
- `exp : (Dyn<term>) -> Dyn<term>`

**Dimensions:** the result is dimensionless

Domain failures and unresolved symbolic values are distinct from a numerical approximation.

**Examples:**
```text
exp(1)
ln(2.0)
```

*Source: Aevia standard library guide.*
## `let hypot`

```aevia
let hypot = hypot
```

The length of the vector (a, b), sqrt(a^2 + b^2), computed without intermediate overflow.

**Signature:** `hypot : (Scalar<ρ,d>, Scalar<ρ,d>) -> Scalar<ρ,d>`

Both arguments must share a dimension, which the result keeps.

**Examples:**
```text
hypot(3.0 m, 4.0 m)
```

*Source: Aevia standard library guide.*
## `let i`

```aevia
let i = i
```

The imaginary unit as a Complex constant, so 3 + 4*i builds a complex number.

**Signature:** `i : Complex[1]`

Complex arithmetic follows the usual rules, i*i == -1.

**Examples:**
```text
i * i
```

*Source: Aevia standard library guide.*
## `let ln`

```aevia
let ln = ln
```

Natural logarithm of a dimensionless argument.

**Signature:** `ln : Scalar<ρ,1> -> Scalar<ρ,1>`

**Kernel signature** (overlay):
- `ln : (Real) -> Real`
- `ln : (Dyn<term>) -> Dyn<term>`
- `ln : (Float) -> Float`

**Dimensions:** the result is dimensionless

It is the inverse of `exp` on the positive real line.

**Examples:**
```text
ln(2.0)
```

*Source: Aevia standard library guide.*
## `let log`

```aevia
let log = log
```

Natural logarithm of one dimensionless argument.

**Signature:** `log : Scalar<ρ,1> -> Scalar<ρ,1>`

This is the same function as `ln`.

**Examples:**
```text
log(2.0)
```

*Source: Aevia standard library guide.*
## `let log10`

```aevia
let log10 = log10
```

Base-10 logarithm of a dimensionless argument.

**Signature:** `log10 : Scalar<ρ,1> -> Scalar<ρ,1>`

A tenfold increase adds one to the logarithm.

**Examples:**
```text
log10(100.0)
```

*Source: Aevia standard library guide.*
## `let log2`

```aevia
let log2 = log2
```

Base-2 logarithm of a dimensionless argument.

**Signature:** `log2 : Scalar<ρ,1> -> Scalar<ρ,1>`

Doubling the input adds one to the logarithm.

**Examples:**
```text
log2(8.0)
```

*Source: Aevia standard library guide.*
## `let nan`

```aevia
let nan = nan
```

The IEEE not-a-number Float.

**Signature:** `nan : Float[1]`

It compares unequal to everything, itself included, so test it with is_nan rather than ==.

**Examples:**
```text
is_nan(nan)
```

*Source: Aevia standard library guide.*
## `let oo`

```aevia
let oo = oo
```

Positive infinity as an exact Real.

**Signature:** `oo : Real[1]`

**Kernel signature** (overlay):
- `oo : () -> Real`
- `oo : () -> Dyn<term>`

**Dimensions:** dimensionally polymorphic

Write -oo for negative infinity. Use it as a limit or integration bound; combinations that would need NaN stay symbolic instead of producing one.

**Examples:**
```text
limit(fn x => 1 / x, oo)
```

*Source: Aevia standard library guide.*
## `let partial`

```aevia
let partial = partial
```

partial(f, a) fixes the first argument of a two-argument function and returns a function of the second.

**Signature:** `partial : ((a, b) -> c, a) -> (b -> c)`

**Examples:**
```text
partial(fn (a, b) => a * b, 3)(4)
```

*Source: Aevia standard library guide.*
## `let pi`

```aevia
let pi = pi
```

The exact symbolic constant pi.

**Signature:** `pi : Real[1]`

**Kernel signature** (overlay):
- `pi : () -> Real`
- `pi : () -> Dyn<term>`

**Dimensions:** the result is dimensionless

It is not a pre-rounded Float; use approx for a numerical approximation.

**Examples:**
```text
pi
approx(pi)
```

*Source: Aevia standard library guide.*
## `let sin`

```aevia
let sin = sin
```

Trigonometric function.

**Signature:** `sin : Scalar<ρ,1> -> Scalar<ρ,1>`

**Kernel signature** (derived):
- `sin : (Real) -> Real`
- `sin : (Dyn<term>) -> Dyn<term>`
- `sin : (Float) -> Float`

**Dimensions:** the result is dimensionless

Its argument must be dimensionless; angle units such as deg carry an exact conversion scale.

**Examples:**
```text
sin(30 deg)
cos(0.0)
```

*Source: Aevia standard library guide.*
## `let sinh`

```aevia
let sinh = sinh
```

Hyperbolic sine of a dimensionless argument.

**Signature:** `sinh : Scalar<ρ,1> -> Scalar<ρ,1>`

**Kernel signature** (overlay):
- `sinh : (Real) -> Real`
- `sinh : (Dyn<term>) -> Dyn<term>`

**Dimensions:** the result is dimensionless

**Examples:**
```text
sinh(1.0)
```

*Source: Aevia standard library guide.*
## `let sqrt`

```aevia
let sqrt = sqrt
```

Compute a square root.

**Signature:** `sqrt : Scalar<ρ,d> -> Scalar<ρ,d^(1/2)>`

**Kernel signature** (overlay):
- `sqrt : (Real) -> Real`
- `sqrt : (Dyn<term>) -> Dyn<term>`

**Dimensions:** kernel rule `Root(2)`

Exact inputs may remain exact or symbolic; Float inputs produce numerical results. A quantity's dimension is raised to one half.

**Examples:**
```text
sqrt(16.0)
sqrt(9 m^2)
```

*Source: Aevia standard library guide.*
## `let tan`

```aevia
let tan = tan
```

Trigonometric function.

**Signature:** `tan : Scalar<ρ,1> -> Scalar<ρ,1>`

**Kernel signature** (overlay):
- `tan : (Real) -> Real`
- `tan : (Dyn<term>) -> Dyn<term>`

**Dimensions:** the result is dimensionless

Its argument must be dimensionless; angle units such as deg carry an exact conversion scale.

**Examples:**
```text
sin(30 deg)
cos(0.0)
```

*Source: Aevia standard library guide.*
## `let tanh`

```aevia
let tanh = tanh
```

Hyperbolic tangent of a dimensionless argument.

**Signature:** `tanh : Scalar<ρ,1> -> Scalar<ρ,1>`

**Kernel signature** (overlay):
- `tanh : (Real) -> Real`
- `tanh : (Dyn<term>) -> Dyn<term>`

**Dimensions:** the result is dimensionless

The result is always in (-1, 1).

**Examples:**
```text
tanh(0.5)
```

*Source: Aevia standard library guide.*
## `let uncurry`

```aevia
let uncurry = uncurry
```

uncurry(f) turns a function of the form a => b => c into one that takes both arguments together.

**Signature:** `uncurry : ((a -> (b -> c))) -> ((a, b) -> c)`

**Signature:** `uncurry : (a -> (b -> c)) -> ((a, b) -> c)`

**Examples:**
```text
uncurry(fn a => fn b => a + b)(1, 2)
```

*Source: Aevia standard library guide.*
