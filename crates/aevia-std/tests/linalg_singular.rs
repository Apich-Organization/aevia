//! Regression tests for row-scaled LU singularity checks and RHS validation.

use aevia_std::NumericError;
use aevia_std::linalg;

#[test]
fn singular_3x3_matrix_reports_singular_in_inv_and_solve() {
    let a = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
    let b = [1.0, 0.0, 0.0];
    assert_eq!(linalg::inv(3, 3, &a), Err(NumericError::Singular));
    assert_eq!(linalg::legacy::inv(3, 3, &a), Err(NumericError::Singular));
    assert_eq!(linalg::solve(3, 3, &a, &b), Err(NumericError::Singular));
    assert_eq!(
        linalg::legacy::solve(3, 3, &a, &b),
        Err(NumericError::Singular)
    );
}

#[test]
fn differently_scaled_and_huge_diagonals_remain_nonsingular() {
    let scaled = [1e8, 0.0, 0.0, 1e-8];
    let rhs = [1e8, 1e-8];
    assert_eq!(
        linalg::inv(2, 2, &scaled).expect("scaled inverse"),
        vec![1e-8, 0.0, 0.0, 1e8]
    );
    assert_eq!(
        linalg::solve(2, 2, &scaled, &rhs).expect("scaled solve"),
        vec![1.0, 1.0]
    );
    let huge = [1e308, 0.0, 0.0, 5e307];
    let huge_sol = linalg::solve(2, 2, &huge, &[1e308, 1e308]).expect("huge solve");
    assert!((huge_sol[0] - 1.0).abs() < 1e-12);
    assert!((huge_sol[1] - 2.0).abs() < 1e-12);
}

#[test]
fn solve_validates_rhs_before_singular_lu_check() {
    let singular = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
    assert!(matches!(
        linalg::solve(3, 3, &singular, &[1.0, 2.0]),
        Err(NumericError::ShapeMismatch(_))
    ));
    assert!(matches!(
        linalg::legacy::solve(3, 3, &singular, &[1.0, 2.0]),
        Err(NumericError::ShapeMismatch(_))
    ));
    assert!(matches!(
        linalg::solve(3, 3, &singular, &[1.0, f64::NAN, 0.0]),
        Err(NumericError::Domain(_))
    ));
    assert!(matches!(
        linalg::legacy::solve(3, 3, &singular, &[1.0, f64::NAN, 0.0]),
        Err(NumericError::Domain(_))
    ));
}
