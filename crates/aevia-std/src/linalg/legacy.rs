//! Compatibility adapters to RSSN reference dense algebra.
//! Sequential multiplication preserves the historical first-product accumulation
//! order; all numerical work resides in the RSSN kernel.
use crate::NumericError;
#[cfg(test)]
use nalgebra::DMatrix;
use rssn::kernels::dense::reference;

/// A row-major slice as a `nalgebra` matrix, checking the shape.
#[cfg(test)]
pub(crate) fn matrix(
    rows: usize,
    cols: usize,
    a: &[f64],
) -> Result<DMatrix<f64>, NumericError> {
    if rows * cols != a.len() {
        return Err(NumericError::ShapeMismatch(format!(
            "{rows}x{cols} needs {} elements, found {}",
            rows * cols,
            a.len()
        )));
    }
    Ok(DMatrix::from_row_slice(rows, cols, a))
}

/// Compatibility `det` through RSSN's reference algebra.
///
/// # Errors
/// Invalid dimensions or numerical factorization failure.
pub fn det(
    rows: usize,
    cols: usize,
    a: &[f64],
) -> Result<f64, NumericError> {
    if rows != cols {
        return Err(NumericError::NotSquare);
    }
    reference::det(rows, cols, a).map_err(super::dense_error)
}

/// Compatibility `inv` through RSSN's reference algebra.
///
/// # Errors
/// Invalid dimensions or numerical factorization failure.
pub fn inv(
    rows: usize,
    cols: usize,
    a: &[f64],
) -> Result<Vec<f64>, NumericError> {
    if rows != cols {
        return Err(NumericError::NotSquare);
    }
    let (p, _, u) = reference::lu(rows, cols, a).map_err(super::dense_error)?;
    super::guard::LuFactors {
        rows,
        a,
        p: &p,
        u: &u,
    }
    .ensure_nonsingular()?;
    let out = reference::inv(rows, cols, a).map_err(super::dense_error)?;
    if out.iter().any(|v| !v.is_finite()) {
        return Err(NumericError::Singular);
    }
    Ok(out)
}

/// Compatibility `solve` through RSSN's reference algebra.
///
/// # Errors
/// Invalid dimensions or numerical factorization failure.
pub fn solve(
    rows: usize,
    cols: usize,
    a: &[f64],
    b: &[f64],
) -> Result<Vec<f64>, NumericError> {
    if rows != cols {
        return Err(NumericError::NotSquare);
    }
    super::check_float_input(rows, 1, b)?;
    let (p, _, u) = reference::lu(rows, cols, a).map_err(super::dense_error)?;
    super::guard::LuFactors {
        rows,
        a,
        p: &p,
        u: &u,
    }
    .ensure_nonsingular()?;
    let x = reference::solve(rows, cols, a, b).map_err(super::dense_error)?;
    if x.iter().any(|v| !v.is_finite()) {
        return Err(NumericError::Singular);
    }
    Ok(x)
}

/// Compatibility `lu` through RSSN's reference algebra.
///
/// # Errors
/// Invalid dimensions or numerical factorization failure.
pub fn lu(
    rows: usize,
    cols: usize,
    a: &[f64],
) -> Result<(Vec<f64>, Vec<f64>, Vec<f64>), NumericError> {
    if rows != cols {
        return Err(NumericError::NotSquare);
    }
    reference::lu(rows, cols, a).map_err(super::dense_error)
}

/// Compatibility `qr` through RSSN's reference algebra.
///
/// # Errors
/// Invalid dimensions or numerical factorization failure.
pub fn qr(
    rows: usize,
    cols: usize,
    a: &[f64],
) -> Result<(Vec<f64>, Vec<f64>), NumericError> {
    let count = super::output_len::<f64>(rows, rows)?;
    if rows == 0 || cols == 0 {
        super::check_storage(rows, cols, a)?;
        return Ok((super::filled(count, 0.0)?, Vec::new()));
    }
    reference::qr(rows, cols, a).map_err(super::dense_error)
}

/// Sequential kernel product retaining the historical floating-point order.
/// Inconsistent or unrepresentable dimensions return an empty buffer.
#[must_use]
pub fn matmul(
    rows: usize,
    inner: usize,
    cols: usize,
    a: &[f64],
    b: &[f64],
) -> Vec<f64> {
    let Ok(count) = super::output_len::<f64>(rows, cols) else {
        return Vec::new();
    };
    if super::check_storage(rows, inner, a).is_err()
        || super::check_storage(inner, cols, b).is_err()
    {
        return Vec::new();
    }
    if count == 0 || inner == 0 {
        return super::filled(count, 0.0).unwrap_or_default();
    }
    reference::matmul(rows, inner, cols, a, b)
}
