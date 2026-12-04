//! Ordered axis reductions over dense and exact tensor storage.
#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::nursery,
        clippy::panic,
        clippy::pedantic,
        clippy::single_call_fn,
        clippy::unwrap_used
    )
)]

use super::checked_element_count;
use super::exact_number;
use super::exact_values;
use super::float_tensor;
use super::numeric_error;
use super::record_of;
use super::sequence::reserve_items;
use super::tensor_entries;
use super::zero_of;
use crate::eval::EvalError;
use crate::eval::Interp;
use crate::eval::build_tensor;
use crate::eval::empty_tensor_like;
use crate::int::Int;
use crate::value::ExactRep;
use crate::value::NumKind;
use crate::value::NumVal;
use crate::value::Storage;
use crate::value::TensorData;
use crate::value::Value;
use crate::value::sum_f64;
use aevia_dim::Dim;
use aevia_std::stats;
use aevia_syntax::Span;
use num_rational::BigRational;
use num_traits::ToPrimitive;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::rc::Rc;

fn shape_error(span: Span) -> EvalError {
    EvalError::new("E0802", "tensor shape and storage disagree").at(span)
}

/// Whole-tensor extrema retain the first tie and skip NaN unless all elements are NaN.
#[expect(clippy::single_call_fn, reason = "shared by min_all and max_all")]
pub(super) fn extremum(
    tensor: &TensorData,
    minimum: bool,
    span: Span,
) -> Result<Value, EvalError> {
    let count = tensor.storage.len();
    if tensor.checked_element_count() != Some(count) {
        return Err(shape_error(span));
    }
    let empty = || EvalError::new("E0802", "empty tensor").at(span);
    if let Some(values) = tensor.dense_flat() {
        let (&first, rest) = values.split_first().ok_or_else(empty)?;
        let value = if minimum {
            rest.iter().copied().fold(first, |a, b| {
                if b.is_nan() {
                    a
                } else if a.is_nan() || b < a {
                    b
                } else {
                    a
                }
            })
        } else {
            rest.iter().copied().fold(first, |a, b| {
                if b.is_nan() {
                    a
                } else if a.is_nan() || b > a {
                    b
                } else {
                    a
                }
            })
        };
        let mut num = NumVal::float(value, tensor.dim.clone());
        num.display.clone_from(&tensor.display);
        return Ok(Value::Num(num));
    }
    let winner = if minimum {
        std::cmp::Ordering::Less
    } else {
        std::cmp::Ordering::Greater
    };
    if let Storage::Exact(items) | Storage::TypedExact(items, _) = &tensor.storage {
        // Compare the stored rationals in place. Only the winner needs an
        // Int/Real scalar wrapper and the tensor's display metadata.
        let index = exact_extremum_index(items, winner).ok_or_else(empty)?;
        return tensor.get_flat(index).ok_or_else(|| shape_error(span));
    }
    let preferable = |candidate: &Value, best: &Value| {
        candidate.as_num().zip(best.as_num()).is_some_and(|(a, b)| {
            if matches!(a.kind, NumKind::Float(v) if v.is_nan()) {
                false
            } else if matches!(b.kind, NumKind::Float(v) if v.is_nan()) {
                true
            } else {
                a.numeric_cmp(b) == Some(winner)
            }
        })
    };
    if let Storage::Boxed(items) = &tensor.storage {
        let (first, rest) = items.split_first().ok_or_else(empty)?;
        let best = rest.iter().fold(first, |best, item| {
            if preferable(item, best) {
                item
            } else {
                best
            }
        });
        return Ok(best.clone());
    }
    if count == 0 {
        return Err(empty());
    }
    let mut best = tensor.get_flat(0).ok_or_else(|| shape_error(span))?;
    for index in 1..count {
        let element = tensor.get_flat(index).ok_or_else(|| shape_error(span))?;
        if preferable(&element, &best) {
            best = element;
        }
    }
    Ok(best)
}

/// The first winner under exact rational ordering, including integers above 2^53.
fn exact_extremum_index(
    items: &[BigRational],
    winner: Ordering,
) -> Option<usize> {
    items
        .iter()
        .enumerate()
        .reduce(|a, b| {
            if b.1.cmp(a.1) == winner {
                b
            } else {
                a
            }
        })
        .map(|(index, _)| index)
}

/// Rank-one index reductions skip NaNs, retaining the earliest equal value.
#[expect(
    clippy::single_call_fn,
    reason = "the argmin/argmax builtins dispatch here"
)]
pub(super) fn extremum_index(
    tensor: &TensorData,
    minimum: bool,
    name: &str,
    span: Span,
) -> Result<usize, EvalError> {
    let count = tensor.storage.len();
    if tensor.checked_element_count() != Some(count) {
        return Err(shape_error(span));
    }
    let winner = if minimum {
        Ordering::Less
    } else {
        Ordering::Greater
    };
    let no_winner = || {
        let message = if count == 0 {
            format!("`{name}` of an empty tensor")
        } else {
            format!("`{name}` has only NaN elements")
        };
        EvalError::new("E0802", message).at(span)
    };
    if let Storage::Exact(items) | Storage::TypedExact(items, _) = &tensor.storage {
        return exact_extremum_index(items, winner).ok_or_else(no_winner);
    }
    if let Some(values) = tensor.dense() {
        let best = values
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, value)| !value.is_nan())
            .reduce(|a, b| {
                if b.1.partial_cmp(&a.1) == Some(winner) {
                    b
                } else {
                    a
                }
            });
        return best.map(|(index, _)| index).ok_or_else(no_winner);
    }
    let mut best: Option<(usize, NumVal)> = None;
    for index in 0..count {
        let item = tensor.get_flat(index).ok_or_else(|| shape_error(span))?;
        let non_numeric = || {
            EvalError::new(
                "E0302",
                format!(
                    "`{name}` needs numeric elements, found {}",
                    item.type_name()
                ),
            )
            .at(span)
        };
        let num = item.as_num().ok_or_else(non_numeric)?;
        if !matches!(num.kind, NumKind::Int(_) | NumKind::Exact(_))
            && num.to_f64().ok_or_else(non_numeric)?.is_nan()
        {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|(_, current)| num.numeric_cmp(current) == Some(winner))
        {
            best = Some((index, num.clone()));
        }
    }
    best.map(|(index, _)| index).ok_or_else(no_winner)
}

#[expect(clippy::single_call_fn, reason = "the axis reduction dispatches here")]
pub(super) fn sum_axis(
    interp: &mut Interp,
    tensor: &Rc<TensorData>,
    axis: usize,
    span: Span,
) -> Result<Value, EvalError> {
    let Some((_, [extent, tail @ ..])) = tensor.shape.split_at_checked(axis) else {
        return Err(EvalError::new("E0802", "axis out of range").at(span));
    };
    if tensor.checked_element_count() != Some(tensor.storage.len()) {
        return Err(shape_error(span));
    }
    let mut shape = tensor.shape.clone();
    *shape.get_mut(axis).ok_or_else(|| shape_error(span))? = 1;
    let count = checked_element_count(&shape, span)?;
    if count == 0 {
        return Ok(empty_tensor_like(tensor, shape));
    }
    if *extent == 0 {
        let mut values = reserve_items(count, span)?;
        values.resize(count, Value::Num(zero_of(tensor)));
        return Ok(build_tensor(values, shape, tensor.dim.clone()));
    }
    let stride = checked_element_count(tail, span)?;
    let block_len = stride
        .checked_mul(*extent)
        .ok_or_else(|| shape_error(span))?;
    if stride == 0 || block_len == 0 {
        return Err(shape_error(span));
    }
    if *extent == 1 {
        return Ok(Value::Tensor(tensor.clone()));
    }
    if let Some(values) = tensor.dense_flat() {
        let mode = interp.execution_mode();
        if aevia_rssn::should_split_for_mode(values.len(), 65_536, mode) && count >= 64 {
            let mut sums = reserve_items(count, span)?;
            sums.resize(count, 0.0);
            let source = values.as_ref();
            aevia_rssn::par_for_chunks_mut_in_mode(&mut sums, 64, 64, mode, |base, chunk| {
                for (local, slot) in chunk.iter_mut().enumerate() {
                    let idx = base.saturating_add(local);
                    let block_idx = idx.checked_div(stride).unwrap_or(0);
                    let offset = idx.checked_rem(stride).unwrap_or(0);
                    let block_start = block_idx.saturating_mul(block_len);
                    let block_end = block_start.saturating_add(block_len);
                    if let Some(sequence) = source
                        .get(block_start..block_end)
                        .and_then(|block| block.get(offset..))
                    {
                        *slot = sum_f64(sequence.iter().step_by(stride).copied());
                    }
                }
            });
            interp.check_cancelled()?;
            return Ok(float_tensor(shape, sums, tensor.dim.clone()));
        }
        let mut sums = reserve_items(count, span)?;
        for block in values.chunks_exact(block_len) {
            interp.check_cancelled()?;
            for offset in 0..stride {
                let sequence = block.get(offset..).ok_or_else(|| shape_error(span))?;
                sums.push(sum_f64(sequence.iter().step_by(stride).copied()));
            }
        }
        return Ok(float_tensor(shape, sums, tensor.dim.clone()));
    }
    let elements = if let Storage::Boxed(items) = &tensor.storage {
        Cow::Borrowed(items.as_slice())
    } else {
        let mut elements = reserve_items(tensor.storage.len(), span)?;
        for index in 0..tensor.storage.len() {
            elements.push(tensor.get_flat(index).ok_or_else(|| shape_error(span))?);
        }
        Cow::Owned(elements)
    };
    fold_elements(
        interp, tensor, shape, count, stride, block_len, &elements, span,
    )
}

#[expect(
    clippy::single_call_fn,
    clippy::too_many_arguments,
    reason = "folds the boxed representation with the same checked axis geometry"
)]
fn fold_elements(
    interp: &mut Interp,
    tensor: &TensorData,
    shape: Vec<usize>,
    count: usize,
    stride: usize,
    block_len: usize,
    elements: &[Value],
    span: Span,
) -> Result<Value, EvalError> {
    let all_float = elements.iter().all(|element| {
        matches!(
            element,
            Value::Num(NumVal {
                kind: NumKind::Float(_),
                ..
            })
        )
    });
    let mut sums = reserve_items(count, span)?;
    for block in elements.chunks_exact(block_len) {
        interp.check_cancelled()?;
        for offset in 0..stride {
            let mut sequence = block
                .get(offset..)
                .ok_or_else(|| shape_error(span))?
                .iter()
                .step_by(stride);
            if all_float {
                let total = sum_f64(sequence.map(|value| value.as_f64().unwrap_or(f64::NAN)));
                sums.push(Value::Num(NumVal::float(total, tensor.dim.clone())));
            } else {
                let first = sequence.next().ok_or_else(|| shape_error(span))?.clone();
                let total = sequence.try_fold(first, |sum, item| {
                    interp.apply_binary("+", sum, item.clone(), span)
                })?;
                sums.push(total);
            }
        }
    }
    Ok(build_tensor(sums, shape, tensor.dim.clone()))
}

#[expect(
    clippy::single_call_fn,
    reason = "the descriptive reduction dispatches here"
)]
pub(super) fn mean(
    tensor: &TensorData,
    span: Span,
) -> Result<Value, EvalError> {
    let dim = tensor.dim.clone();
    if let Some(values) = tensor.dense_flat() {
        if values.is_empty() {
            // The Float mean of an empty tensor is IEEE NaN (§6.6.6).
            return Ok(Value::Num(NumVal::float(f64::NAN, dim)));
        }
        let average = stats::mean(&values).map_err(|error| numeric_error("mean", error, span))?;
        return Ok(Value::Num(NumVal::float(average, dim)));
    }
    if let Some(values) = exact_values(tensor) {
        let average =
            stats::mean_exact(&values).map_err(|error| numeric_error("mean", error, span))?;
        return Ok(exact_number(average, dim));
    }
    let values = tensor_entries(tensor).map_err(|error| error.at(span))?;
    let average = stats::mean(&values).map_err(|error| numeric_error("mean", error, span))?;
    Ok(Value::Num(NumVal::float(average, dim)))
}

fn sort_exact_sample(values: &mut Cow<'_, [BigRational]>) {
    if !values.is_sorted() {
        values.to_mut().sort_unstable();
    }
}

fn has_float_storage(tensor: &TensorData) -> bool {
    matches!(
        tensor.storage.backing(),
        Storage::Dense(_) | Storage::View(_)
    )
}

#[expect(clippy::single_call_fn, reason = "the scalar quantile dispatches here")]
pub(super) fn quantile(
    tensor: &TensorData,
    fraction: &NumVal,
    span: Span,
) -> Result<Value, EvalError> {
    let failed = |error| numeric_error("quantile", error, span);
    if !has_float_storage(tensor)
        && let Some(mut sample) = exact_values(tensor)
        && let Some(probability) = fraction.to_rational()
    {
        sort_exact_sample(&mut sample);
        let value = stats::quantile_exact(&sample, &probability).map_err(failed)?;
        return Ok(exact_number(value, tensor.dim.clone()));
    }
    let probability = fraction
        .to_f64()
        .ok_or_else(|| EvalError::new("E0806", "`quantile` needs a concrete fraction").at(span))?;
    let sample = tensor_entries(tensor).map_err(|error| error.at(span))?;
    let value = stats::quantile(&sample, probability).map_err(failed)?;
    Ok(Value::Num(NumVal::float(value, tensor.dim.clone())))
}

#[expect(clippy::single_call_fn, reason = "the batch quantile dispatches here")]
pub(super) fn quantiles(
    tensor: &TensorData,
    probabilities: &TensorData,
    span: Span,
) -> Result<Value, EvalError> {
    if tensor.shape.len() != 1 || probabilities.shape.len() != 1 {
        return Err(EvalError::new("E0802", "`quantiles` needs two vectors").at(span));
    }
    if !probabilities.dim.is_one() {
        return Err(
            EvalError::new("E0401", "`quantiles` needs dimensionless probabilities").at(span),
        );
    }
    let failed = |error| numeric_error("quantiles", error, span);
    let storage = if !has_float_storage(tensor)
        && !has_float_storage(probabilities)
        && let Some(queries) = exact_values(probabilities)
        && let Some(mut sample) = exact_values(tensor)
    {
        if !queries.is_empty() {
            sort_exact_sample(&mut sample);
        }
        let results = stats::quantiles_exact(&sample, &queries).map_err(failed)?;
        Storage::TypedExact(results, ExactRep::Real)
    } else {
        let sample = tensor_entries(tensor).map_err(|error| error.at(span))?;
        let queries = tensor_entries(probabilities).map_err(|error| error.at(span))?;
        let results = stats::quantiles(&sample, &queries).map_err(failed)?;
        Storage::Dense(Rc::new(results))
    };
    Ok(Value::Tensor(Rc::new(TensorData::new(
        probabilities.shape.clone(),
        storage,
        tensor.dim.clone(),
        tensor.display.clone(),
    ))))
}

#[expect(
    clippy::single_call_fn,
    reason = "variance and deviation share the same reduction path"
)]
pub(super) fn variance_or_std(
    tensor: &TensorData,
    name: &str,
    population: bool,
    span: Span,
) -> Result<Value, EvalError> {
    let variance = name == "var";
    let dim = if variance {
        tensor.dim.pow(&BigRational::from_integer(2.into()))
    } else {
        tensor.dim.clone()
    };
    let failed = |error| numeric_error(name, error, span);
    if let Some(values) = exact_values(tensor) {
        let value = stats::var_exact(&values, population).map_err(failed)?;
        if variance {
            return Ok(exact_number(value, dim));
        }
        return Ok(match aevia_std::linalg::exact_sqrt(&value) {
            | Some(root) => exact_number(root, dim),
            | None => Value::Num(NumVal::float(aevia_dim::rat::to_f64(&value).sqrt(), dim)),
        });
    }
    let values = tensor_entries(tensor).map_err(|error| error.at(span))?;
    let value = if variance {
        stats::var(&values, population)
    } else {
        stats::std_dev(&values, population)
    }
    .map_err(failed)?;
    Ok(Value::Num(NumVal::float(value, dim)))
}

#[expect(
    clippy::single_call_fn,
    reason = "keeps validated histogram allocation out of the dispatcher"
)]
pub(super) fn histogram(
    tensor: &TensorData,
    bins: &Int,
    span: Span,
) -> Result<Value, EvalError> {
    let bins = bins.to_usize().filter(|bins| *bins > 0).ok_or_else(|| {
        EvalError::new("E0802", "`histogram` needs a positive bin count").at(span)
    })?;
    let edge_count = bins
        .checked_add(1)
        .ok_or_else(|| EvalError::new("E0802", "`histogram` has too many bins").at(span))?;
    checked_element_count(&[edge_count], span)?;
    let sample = tensor_entries(tensor).map_err(|error| error.at(span))?;
    let (counts, edges) =
        stats::histogram(&sample, bins).map_err(|error| numeric_error("histogram", error, span))?;
    let counts = counts.into_iter().map(Value::int).collect();
    Ok(record_of(vec![
        ("counts", build_tensor(counts, vec![bins], Dim::one())),
        (
            "edges",
            Value::Tensor(Rc::new(TensorData::new(
                vec![edge_count],
                Storage::Dense(Rc::new(edges)),
                tensor.dim.clone(),
                tensor.display.clone(),
            ))),
        ),
    ]))
}
