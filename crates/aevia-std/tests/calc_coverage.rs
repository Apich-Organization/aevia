//! Expanded coverage tests for `aevia_std::calc::{optim, ad, roots, quad}`.

use aevia_std::NumericError;
use aevia_std::calc::Dual;
use aevia_std::calc::ad_derivative;
use aevia_std::calc::ad_grad;
use aevia_std::calc::ad_jacobian;
use aevia_std::calc::ad_reverse_grad;
use aevia_std::calc::gauss_legendre_nodes_weights;
use aevia_std::calc::least_squares_lm;
use aevia_std::calc::linprog;
use aevia_std::calc::minimize_bfgs;
use aevia_std::calc::minimize_box;
use aevia_std::calc::minimize_cg;
use aevia_std::calc::minimize_lbfgs;
use aevia_std::calc::poly_roots;
use aevia_std::calc::quad_clenshaw_curtis;
use aevia_std::calc::quad_gauss_kronrod;
use aevia_std::calc::quad_gauss_legendre;
use aevia_std::calc::quad_improper;
use aevia_std::calc::quad_romberg;
use aevia_std::calc::quad_tanh_sinh;
use aevia_std::calc::root_brent;
use aevia_std::calc::root_halley;
use aevia_std::calc::solve_system_broyden;
use aevia_std::calc::solve_system_dogleg;

fn rosenbrock(x: &[f64]) -> f64 {
    let a = 1.0 - x[0];
    let b = x[1] - x[0] * x[0];
    a * a + 100.0 * b * b
}

fn rosenbrock_grad(x: &[f64]) -> Vec<f64> {
    let dx0 = -2.0 * (1.0 - x[0]) - 400.0 * x[0] * (x[1] - x[0] * x[0]);
    let dx1 = 200.0 * (x[1] - x[0] * x[0]);
    vec![dx0, dx1]
}

fn quad_fn(x: &[f64]) -> f64 {
    (x[0] - 3.0).powi(2) + (x[1] + 2.0).powi(2)
}

fn quad_grad(x: &[f64]) -> Vec<f64> {
    vec![2.0 * (x[0] - 3.0), 2.0 * (x[1] + 2.0)]
}

#[test]
fn optim_solvers_converge_on_quadratic_and_rosenbrock() {
    let x_q_bfgs = minimize_bfgs(&mut quad_fn, &mut quad_grad, &[0.0, 0.0], 1e-10, 200)
        .expect("bfgs quadratic");
    assert!((x_q_bfgs[0] - 3.0).abs() < 1e-6 && (x_q_bfgs[1] + 2.0).abs() < 1e-6);

    let x_r_bfgs = minimize_bfgs(
        &mut rosenbrock,
        &mut rosenbrock_grad,
        &[-1.2, 1.0],
        1e-8,
        500,
    )
    .expect("bfgs rosenbrock");
    assert!((x_r_bfgs[0] - 1.0).abs() < 1e-4 && (x_r_bfgs[1] - 1.0).abs() < 1e-4);

    let x_r_lbfgs = minimize_lbfgs(
        &mut rosenbrock,
        &mut rosenbrock_grad,
        &[-1.2, 1.0],
        5,
        1e-8,
        500,
    )
    .expect("lbfgs rosenbrock");
    assert!((x_r_lbfgs[0] - 1.0).abs() < 1e-4 && (x_r_lbfgs[1] - 1.0).abs() < 1e-4);

    let x_q_cg =
        minimize_cg(&mut quad_fn, &mut quad_grad, &[0.0, 0.0], 1e-8, 200).expect("cg quadratic");
    assert!((x_q_cg[0] - 3.0).abs() < 1e-5 && (x_q_cg[1] + 2.0).abs() < 1e-5);
}

#[test]
fn optim_rejects_empty_nonfinite_and_invalid_gradient_length() {
    assert_eq!(
        minimize_bfgs(&mut quad_fn, &mut quad_grad, &[], 1e-6, 10),
        Err(NumericError::Empty)
    );
    assert!(matches!(
        minimize_bfgs(&mut quad_fn, &mut quad_grad, &[f64::NAN, 0.0], 1e-6, 10),
        Err(NumericError::Domain(_))
    ));
    assert!(matches!(
        minimize_lbfgs(
            &mut quad_fn,
            &mut quad_grad,
            &[0.0, f64::INFINITY],
            3,
            1e-6,
            10
        ),
        Err(NumericError::Domain(_))
    ));
    assert!(matches!(
        minimize_cg(&mut quad_fn, &mut quad_grad, &[0.0, 0.0], -1.0, 10),
        Err(NumericError::Domain(_))
    ));

    let mut bad_grad = |_x: &[f64]| vec![1.0];
    assert!(matches!(
        minimize_bfgs(&mut quad_fn, &mut bad_grad, &[0.0, 0.0], 1e-6, 10),
        Err(NumericError::ShapeMismatch(_))
    ));
    assert!(matches!(
        minimize_lbfgs(&mut quad_fn, &mut bad_grad, &[0.0, 0.0], 3, 1e-6, 10),
        Err(NumericError::ShapeMismatch(_))
    ));
    assert!(matches!(
        minimize_cg(&mut quad_fn, &mut bad_grad, &[0.0, 0.0], 1e-6, 10),
        Err(NumericError::ShapeMismatch(_))
    ));
}

#[test]
fn autodiff_forward_and_reverse_match_analytical_derivatives() {
    // d/dx [sin(x) * exp(x)] = (cos(x) + sin(x)) * exp(x)
    let x = 0.7;
    let (val, deriv) = ad_derivative(&mut |t: Dual| t.sin() * t.exp(), x);
    let expected_val = x.sin() * x.exp();
    let expected_deriv = (x.cos() + x.sin()) * x.exp();
    assert!((val - expected_val).abs() < 1e-14);
    assert!((deriv - expected_deriv).abs() < 1e-14);

    // f(x, y) = x^2 * y + sin(y) -> grad = [2*x*y, x^2 + cos(y)]
    let pt: [f64; 2] = [2.0, 0.5];
    let expected_grad = [2.0 * pt[0] * pt[1], pt[0] * pt[0] + pt[1].cos()];
    let fwd = ad_grad(&mut |v| v[0] * v[0] * v[1] + v[1].sin(), &pt).expect("forward grad");
    let (rev_val, rev) = ad_reverse_grad(&mut |v| &(&(&v[0] * &v[0]) * &v[1]) + &v[1].sin(), &pt)
        .expect("reverse grad");
    assert!((rev_val - (pt[0] * pt[0] * pt[1] + pt[1].sin())).abs() < 1e-14);
    for i in 0..2 {
        assert!((fwd[i] - expected_grad[i]).abs() < 1e-14);
        assert!((rev[i] - expected_grad[i]).abs() < 1e-14);
    }

    // Jacobian of [x*y, x^2 - y] at (2, 3): [[3, 2], [4, -1]]
    let jac =
        ad_jacobian(&mut |v| vec![v[0] * v[1], v[0] * v[0] - v[1]], &[2.0, 3.0]).expect("jacobian");
    assert_eq!(jac.len(), 4);
    assert!((jac[0] - 3.0).abs() < 1e-14);
    assert!((jac[1] - 2.0).abs() < 1e-14);
    assert!((jac[2] - 4.0).abs() < 1e-14);
    assert!((jac[3] + 1.0).abs() < 1e-14);

    assert_eq!(ad_grad(&mut |v| v[0], &[]), Err(NumericError::Empty));
    assert_eq!(
        ad_reverse_grad(&mut |v| v[0].clone(), &[]),
        Err(NumericError::Empty)
    );
}

#[test]
fn roots_brent_halley_systems_and_polynomial_edge_cases() {
    let r_brent = root_brent(&mut |x| x * x - 2.0, 1.0, 2.0, 1e-12, 100).expect("brent");
    assert!((r_brent - std::f64::consts::SQRT_2).abs() < 1e-11);

    assert!(matches!(
        root_brent(&mut |x| x * x + 1.0, -1.0, 1.0, 1e-12, 100),
        Err(NumericError::Domain(_))
    ));

    let r_halley = root_halley(
        &mut |x| x * x * x - 8.0,
        &mut |x| 3.0 * x * x,
        &mut |x| 6.0 * x,
        3.0,
        1e-12,
        50,
    )
    .expect("halley");
    assert!((r_halley - 2.0).abs() < 1e-12);

    // System: x^2 + y^2 - 1 = 0, x - y = 0 -> (1/sqrt(2), 1/sqrt(2))
    let sys = |v: &[f64]| vec![v[0] * v[0] + v[1] * v[1] - 1.0, v[0] - v[1]];
    let broyden = solve_system_broyden(&mut |v| sys(v), &[0.8, 0.6], 1e-10, 100).expect("broyden");
    let dogleg = solve_system_dogleg(&mut |v| sys(v), &[0.8, 0.6], 1e-10, 100).expect("dogleg");
    let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
    assert!((broyden[0] - inv_sqrt2).abs() < 1e-8 && (broyden[1] - inv_sqrt2).abs() < 1e-8);
    assert!((dogleg[0] - inv_sqrt2).abs() < 1e-8 && (dogleg[1] - inv_sqrt2).abs() < 1e-8);
    assert_eq!(
        solve_system_broyden(&mut |v| sys(v), &[], 1e-10, 10),
        Err(NumericError::Empty)
    );

    // Polynomial roots: 1 + 0*x + 1*x^2 = 0 -> ±i
    let roots = poly_roots(&[1.0, 0.0, 1.0]).expect("poly_roots");
    assert_eq!(roots.len(), 2);
    assert!(
        roots
            .iter()
            .all(|z| z.re.abs() < 1e-12 && (z.im.abs() - 1.0).abs() < 1e-12)
    );
    assert_eq!(poly_roots(&[]), Err(NumericError::Empty));
    assert!(matches!(poly_roots(&[5.0]), Err(NumericError::Domain(_))));
}

#[test]
fn quadrature_methods_and_edge_cases() {
    let (nodes, weights) = gauss_legendre_nodes_weights(4).expect("gl rule");
    assert_eq!(nodes.len(), 4);
    assert_eq!(weights.len(), 4);
    assert!((weights.iter().sum::<f64>() - 2.0).abs() < 1e-14);
    assert!(matches!(
        gauss_legendre_nodes_weights(0),
        Err(NumericError::Domain(_))
    ));

    // Integrate x^3 from 0 to 2 -> 4.0
    let f = |x: f64| x * x * x;
    assert!((quad_gauss_legendre(&mut |x| f(x), 0.0, 2.0, 2).unwrap() - 4.0).abs() < 1e-14);
    assert!((quad_gauss_kronrod(&mut |x| f(x), 0.0, 2.0, 1e-12).unwrap() - 4.0).abs() < 1e-12);
    assert!((quad_clenshaw_curtis(&mut |x| f(x), 0.0, 2.0, 8).unwrap() - 4.0).abs() < 1e-12);
    assert!((quad_romberg(&mut |x| f(x), 0.0, 2.0, 1e-12, 10).unwrap() - 4.0).abs() < 1e-12);
    assert!((quad_tanh_sinh(&mut |x| f(x), 0.0, 2.0, 1e-12, 8).unwrap() - 4.0).abs() < 1e-10);

    // Zero-width interval [a, a] -> 0.0
    assert_eq!(
        quad_gauss_kronrod(&mut |x| f(x), 1.5, 1.5, 1e-8).unwrap(),
        0.0
    );
    assert_eq!(quad_romberg(&mut |x| f(x), 1.5, 1.5, 1e-8, 6).unwrap(), 0.0);

    // Invalid bounds & tolerances
    assert!(matches!(
        quad_gauss_kronrod(&mut |x| f(x), 2.0, 1.0, 1e-8),
        Err(NumericError::Domain(_))
    ));
    assert!(matches!(
        quad_gauss_kronrod(&mut |x| f(x), 0.0, f64::INFINITY, 1e-8),
        Err(NumericError::Domain(_))
    ));
    assert!(matches!(
        quad_romberg(&mut |x| f(x), 0.0, 1.0, 1e-8, 1),
        Err(NumericError::Domain(_))
    ));
}

#[test]
fn improper_quadrature_and_box_lm_linprog_match_analytical_values() {
    // Improper integrals:
    // int_0^inf exp(-x) dx = 1
    let semi_pos =
        quad_improper(&mut |x| (-x).exp(), 0.0, f64::INFINITY, 1e-10).expect("semi-infinite +inf");
    assert!((semi_pos - 1.0).abs() < 1e-9, "got {semi_pos}");

    // int_-inf^0 exp(x) dx = 1
    let semi_neg =
        quad_improper(&mut |x| x.exp(), f64::NEG_INFINITY, 0.0, 1e-10).expect("semi-infinite -inf");
    assert!((semi_neg - 1.0).abs() < 1e-9, "got {semi_neg}");

    // int_-inf^inf exp(-x^2) dx = sqrt(pi)
    let full = quad_improper(
        &mut |x| (-x * x).exp(),
        f64::NEG_INFINITY,
        f64::INFINITY,
        1e-10,
    )
    .expect("doubly infinite");
    assert!(
        (full - std::f64::consts::PI.sqrt()).abs() < 1e-9,
        "got {full}"
    );

    assert_eq!(
        quad_improper(&mut |x| x, 2.0, 2.0, 1e-8).expect("zero width"),
        0.0
    );
    assert!(matches!(
        quad_improper(&mut |x| x, f64::INFINITY, f64::INFINITY, 1e-8),
        Err(NumericError::Domain(_))
    ));
    assert!(matches!(
        quad_improper(&mut |x| x, f64::NAN, 1.0, 1e-8),
        Err(NumericError::Domain(_))
    ));

    // Box-constrained minimization: unconstrained min at (3, -2), clamped to [0, 2] x [-1, 1] -> (2, -1)
    let x_box = minimize_box(
        &mut quad_fn,
        &mut quad_grad,
        &[0.5, 0.0],
        &[0.0, -1.0],
        &[2.0, 1.0],
        1e-10,
        200,
    )
    .expect("minimize_box");
    assert!((x_box[0] - 2.0).abs() < 1e-5 && (x_box[1] + 1.0).abs() < 1e-5);
    assert!(matches!(
        minimize_box(
            &mut quad_fn,
            &mut quad_grad,
            &[0.0, 0.0],
            &[0.0],
            &[1.0, 1.0],
            1e-8,
            10
        ),
        Err(NumericError::ShapeMismatch(_))
    ));
    assert!(matches!(
        minimize_box(
            &mut quad_fn,
            &mut quad_grad,
            &[0.0, 0.0],
            &[2.0, 0.0],
            &[1.0, 1.0],
            1e-8,
            10
        ),
        Err(NumericError::Domain(_))
    ));

    // Levenberg-Marquardt nonlinear least squares
    let lm = least_squares_lm(
        &mut |v| vec![v[0] * v[0] + v[1] * v[1] - 1.0, v[0] - v[1]],
        &[0.8, 0.5],
        1e-10,
        200,
    )
    .expect("least_squares_lm");
    let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
    assert!((lm[0] - inv_sqrt2).abs() < 1e-7 && (lm[1] - inv_sqrt2).abs() < 1e-7);
    assert_eq!(
        least_squares_lm(&mut |v| v.to_vec(), &[], 1e-8, 10),
        Err(NumericError::Empty)
    );

    // Linear programming: min -x0 - 2*x1 s.t. x0 + x1 <= 4, x0 <= 2, x1 <= 3, x >= 0 -> (1, 3), val = -7
    let (lp_x, lp_val) = linprog(
        &[-1.0, -2.0],
        &[1.0, 1.0, 1.0, 0.0, 0.0, 1.0],
        &[4.0, 2.0, 3.0],
    )
    .expect("linprog");
    assert!((lp_x[0] - 1.0).abs() < 1e-9 && (lp_x[1] - 3.0).abs() < 1e-9);
    assert!((lp_val + 7.0).abs() < 1e-9);
    assert!(matches!(
        linprog(&[-1.0], &[1.0], &[-1.0]),
        Err(NumericError::Domain(_))
    ));
}
