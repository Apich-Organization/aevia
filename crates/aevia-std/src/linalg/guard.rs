//! Post-LU singularity guard shared by the optimized and legacy dense solvers.

use crate::NumericError;

/// Inputs and LU factors checked for row-scaled pivot underflow.
pub struct LuFactors<'a> {
    /// Row/column count of the square matrix.
    pub rows: usize,
    /// Row-major source matrix entries.
    pub a: &'a [f64],
    /// Row-major permutation matrix `P` from `P A = L U`.
    pub p: &'a [f64],
    /// Row-major upper-triangular factor `U`.
    pub u: &'a [f64],
}

impl LuFactors<'_> {
    /// Rejects matrices whose LU diagonal has a pivot indistinguishable from
    /// floating-point rounding noise relative to its permuted source row norm.
    pub fn ensure_nonsingular(&self) -> Result<(), NumericError> {
        if self.rows == 0 {
            return Ok(());
        }
        let n_f64 = f64::from(u32::try_from(self.rows).unwrap_or(u32::MAX));
        for i in 0..self.rows {
            self.check_pivot(i, n_f64)?;
        }
        Ok(())
    }

    #[allow(
        clippy::single_call_fn,
        reason = "isolates per-row LU pivot validation from the loop"
    )]
    fn check_pivot(
        &self,
        i: usize,
        n_f64: f64,
    ) -> Result<(), NumericError> {
        let Some(p_base) = i.checked_mul(self.rows) else {
            return Err(NumericError::Singular);
        };
        let row_max = self.source_row_max(p_base)?;
        let Some(piv) = p_base
            .checked_add(i)
            .and_then(|idx| self.u.get(idx))
            .copied()
        else {
            return Err(NumericError::Singular);
        };
        if row_max == 0.0 {
            return Err(NumericError::Singular);
        }
        if !piv.is_finite() {
            return Err(NumericError::Singular);
        }
        let threshold = (row_max * 1e-13) * n_f64;
        if piv.abs() <= threshold {
            return Err(NumericError::Singular);
        }
        Ok(())
    }

    #[allow(
        clippy::single_call_fn,
        reason = "isolates permuted source-row norm lookup"
    )]
    fn source_row_max(
        &self,
        p_base: usize,
    ) -> Result<f64, NumericError> {
        let Some(src_row) = (0..self.rows).find(|&j| {
            p_base
                .checked_add(j)
                .and_then(|idx| self.p.get(idx))
                .is_some_and(|&v| v != 0.0)
        }) else {
            return Err(NumericError::Singular);
        };
        let Some(row_start) = src_row.checked_mul(self.rows) else {
            return Err(NumericError::Singular);
        };
        let Some(row_end) = row_start.checked_add(self.rows) else {
            return Err(NumericError::Singular);
        };
        let Some(row_slice) = self.a.get(row_start..row_end) else {
            return Err(NumericError::Singular);
        };
        Ok(row_slice
            .iter()
            .copied()
            .fold(0.0_f64, |acc, v| acc.max(v.abs())))
    }
}
