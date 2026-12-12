//! Reference-value checks for the scalar special functions the interpreter
//! delegates to, including the regimes where a naive `1 - erf(x)` or a
//! 7-digit approximation would fail.

use aevia_std::special;

fn rel(
    got: f64,
    want: f64,
) -> f64 {
    ((got - want) / want).abs()
}

#[test]
fn erfc_keeps_relative_accuracy_in_the_tail() {
    // erfc(5) = 1.5374597944280349e-12; 1 - erf(5) would lose every digit.
    assert!(rel(special::erfc(5.0), 1.537_459_794_428_035e-12) < 1e-9);
    assert!(rel(special::erfc(3.0), 2.209_049_699_858_544e-5) < 1e-12);
    assert!((special::erf(0.5) - 0.520_499_877_813_046_5).abs() < 1e-14);
    assert!((special::erf(-0.5) + special::erf(0.5)).abs() < 1e-15);
}

#[test]
fn gamma_matches_half_integer_closed_forms() {
    let sqrt_pi = std::f64::consts::PI.sqrt();
    assert!(rel(special::gamma(0.5), sqrt_pi) < 1e-13);
    assert!(rel(special::gamma(1.5), sqrt_pi / 2.0) < 1e-13);
    assert!(rel(special::gamma(-0.5), -2.0 * sqrt_pi) < 1e-12);
    assert!(rel(special::gamma(10.0), 362_880.0) < 1e-12);
}

#[test]
fn gamma_satisfies_its_recurrence() {
    for x in [0.3_f64, 1.7, 4.2, 9.9, 25.5] {
        assert!(
            rel(special::gamma(x + 1.0), x * special::gamma(x)) < 1e-11,
            "x = {x}"
        );
    }
}

#[test]
fn beta_is_symmetric_and_matches_gamma_ratio() {
    for (a, b) in [(0.5_f64, 0.5_f64), (2.0, 3.0), (1.3, 7.1)] {
        let direct = special::beta(a, b);
        assert!(rel(direct, special::beta(b, a)) < 1e-13);
        let ratio = special::gamma(a) * special::gamma(b) / special::gamma(a + b);
        assert!(rel(direct, ratio) < 1e-10);
    }
    assert!(rel(special::beta(2.0, 3.0), 1.0 / 12.0) < 1e-13);
}

#[test]
fn incomplete_gamma_beta_zeta_and_digamma_identities() {
    // ln_gamma
    assert!(special::ln_gamma(1.0).abs() < 1e-14);
    assert!(special::ln_gamma(2.0).abs() < 1e-14);
    assert!((special::ln_gamma(0.5) - std::f64::consts::PI.sqrt().ln()).abs() < 1e-12);
    assert!((special::ln_gamma(10.0) - 362_880.0_f64.ln()).abs() < 1e-12);

    // Regularized incomplete gamma: P(a, x) + Q(a, x) == 1, P(1, x) == 1 - exp(-x)
    for x in [0.1, 1.5, 5.0] {
        let p = special::regularized_gamma_p(1.0, x);
        let q = special::regularized_gamma_q(1.0, x);
        assert!((p + q - 1.0).abs() < 1e-13, "x={x}");
        assert!((p - (1.0 - (-x).exp())).abs() < 1e-12, "x={x}");
        assert!((q - (-x).exp()).abs() < 1e-12, "x={x}");
    }

    // Regularized incomplete beta: I_x(a, b) + I_{1-x}(b, a) == 1, I_x(1, 1) == x
    assert_eq!(special::regularized_beta(0.0, 2.0, 3.0), 0.0);
    assert_eq!(special::regularized_beta(1.0, 2.0, 3.0), 1.0);
    for x in [0.2, 0.45, 0.8] {
        assert!((special::regularized_beta(x, 1.0, 1.0) - x).abs() < 1e-13);
        let lhs = special::regularized_beta(x, 2.3, 4.1);
        let rhs = special::regularized_beta(1.0 - x, 4.1, 2.3);
        assert!((lhs + rhs - 1.0).abs() < 1e-12, "x={x}");
    }

    // Riemann zeta: zeta(2) = pi^2/6, zeta(4) = pi^4/90, zeta(0) = -1/2
    let pi = std::f64::consts::PI;
    assert!(rel(special::zeta(2.0), pi * pi / 6.0) < 1e-12);
    assert!(rel(special::zeta(4.0), pi.powi(4) / 90.0) < 1e-12);
    assert!((special::zeta(0.0) + 0.5).abs() < 1e-12);

    // Digamma & polygamma: psi(1) = -gamma_euler, psi(x+1) - psi(x) = 1/x, psi'(1) = pi^2/6
    let euler_gamma = std::f64::consts::EULER_GAMMA;
    assert!((special::digamma(1.0) + euler_gamma).abs() < 1e-12);
    for x in [0.5, 1.7, 4.2] {
        assert!((special::digamma(x + 1.0) - special::digamma(x) - 1.0 / x).abs() < 1e-12);
    }
    assert!(rel(special::polygamma(1, 1.0), pi * pi / 6.0) < 1e-11);
}

#[test]
fn bessel_airy_lambert_elliptic_and_inverse_erf_identities() {
    // Bessel J and I/K Wronskian: I_0(x) K_1(x) + I_1(x) K_0(x) = 1/x
    assert!((special::bessel_j0(0.0) - 1.0).abs() < 1e-14);
    assert!(special::bessel_j1(0.0).abs() < 1e-14);
    assert!((special::bessel_i0(0.0) - 1.0).abs() < 1e-14);
    assert!(rel(special::bessel_j0(1.0), 0.765_197_686_557_966_6) < 1e-12);
    for x in [0.5, 2.0, 5.0] {
        let wronskian = special::bessel_i0(x) * special::bessel_k1(x)
            + special::bessel_i1(x) * special::bessel_k0(x);
        assert!(rel(wronskian, 1.0 / x) < 1e-11, "x={x}");
    }
    // Large-argument Bessel J0/J1/Y0/Y1 keep phase precision (Payne-Hanek reduction).
    for (x, expected_j0) in [
        (1e10, 2.175_591_750_246_891_7e-6),
        (1e12, 1.016_712_505_004_068_2e-7),
        (1e14, -6.698_265_203_680_452_2e-8),
        (1e15, 6.156_638_646_885_021_7e-9),
        (1e16, 8.661_427_680_921_677_0e-10),
    ] {
        let got = special::bessel_j0(x);
        assert!(
            rel(got, expected_j0) < 1e-12,
            "j0({x})={got} != {expected_j0}"
        );
        let wronskian = special::bessel_j1(x) * special::bessel_y0(x) - got * special::bessel_y1(x);
        let expected_w = std::f64::consts::FRAC_2_PI / x;
        assert!(rel(wronskian, expected_w) < 1e-12, "Wronskian at {x}");
    }
    // Sign symmetries and boundary continuity across x = 64.0.
    assert!((special::bessel_j0(-1e16) - special::bessel_j0(1e16)).abs() < 1e-24);
    assert!((special::bessel_j1(-1e16) + special::bessel_j1(1e16)).abs() < 1e-24);
    assert!(rel(special::bessel_j0(63.99), special::bessel_j0(64.01)) < 5e-2);

    // Airy at 0: Ai(0) = 1 / (3^(2/3) * Gamma(2/3)), Bi(0) = sqrt(3) * Ai(0)
    let gamma_2_3 = special::gamma(2.0 / 3.0);
    let ai0 = 1.0 / (3.0_f64.powf(2.0 / 3.0) * gamma_2_3);
    let bi0 = 3.0_f64.sqrt() * ai0;
    assert!(rel(special::airy_ai(0.0), ai0) < 1e-11);
    assert!(rel(special::airy_bi(0.0), bi0) < 1e-11);

    // Inverse erf / erfc round-trips including tail
    for y in [-0.7, 0.0, 0.5, 0.999] {
        assert!(
            (special::erf(special::erfinv(y)) - y).abs() < 1e-12,
            "y={y}"
        );
    }
    for y in [1e-10, 1e-3, 0.5, 1.5] {
        assert!(rel(special::erfc(special::erfcinv(y)), y) < 1e-10, "y={y}");
    }

    // Lambert W: W(x) * exp(W(x)) == x on both branches
    assert!(special::lambert_w0(0.0).abs() < 1e-15);
    assert!((special::lambert_w0(std::f64::consts::E) - 1.0).abs() < 1e-13);
    for x in [-0.2, 0.5, 3.0, 100.0] {
        let w = special::lambert_w0(x);
        assert!((w * w.exp() - x).abs() < 1e-11 * x.abs().max(1.0), "x={x}");
    }
    for x in [-0.3, -0.1, -0.01] {
        let w = special::lambert_wm1(x);
        assert!(w <= -1.0);
        assert!((w * w.exp() - x).abs() < 1e-11, "x={x}");
    }

    // Complete elliptic integrals: K(0) = pi/2, E(0) = pi/2, E(1) = 1
    let half_pi = std::f64::consts::FRAC_PI_2;
    assert!((special::elliptic_k(0.0) - half_pi).abs() < 1e-13);
    assert!((special::elliptic_e(0.0) - half_pi).abs() < 1e-13);
    assert!((special::elliptic_e(1.0) - 1.0).abs() < 1e-13);
}
