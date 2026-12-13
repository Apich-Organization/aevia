//! The live kernel session and the calls the runtime makes on it.
//!
//! There is one session per thread, created on first use. rssn's `Session` is
//! a `RefCell` and its `Term` borrows it, so sharing one across threads is not
//! possible; a thread-local keeps the model honest and makes `par_map` do the
//! right thing (each worker gets its own session) without the runtime having
//! to think about it.

mod scoped_theorem;
pub use scoped_theorem::SourceTheorem;

use crate::error::KernelError;
use crate::error::from_compute_error;
use crate::error::from_op_error;
use crate::value::Num;
use crate::value::Sym;
use crate::value::Val;
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::ToPrimitive;
use rssn::api::Config;
use rssn::api::Session;
use rssn::graph::DimensionMode;
use rssn::kernel::call::CallCtx;
use rssn::kernel::call::OpError;
use rssn::kernel::manifest::KernelManifest;
use rssn::kernel::signature::DimRuleInfo;
use rssn::kernel::signature::OpKey;
use rssn::kernel::signature::Signature;
use rssn::kernel::signature::TypeExpr;
use rssn::kernel::value::SessionId;
use rssn::kernel::value::TensorValue;
use rssn::kernel::value::TermRef;
use rssn::kernel::value::Value;
use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

type KeyedSessionCall = fn(&Session, &OpKey, &[Value], &CallCtx<'_>) -> Result<Value, OpError>;

const SCRATCH_VALUE_POOL_CAP: usize = 8;
const SCRATCH_VALUE_ELEMS_CAP: usize = 256;

std::thread_local! {
    static VALUE_SCRATCH_POOL: RefCell<Vec<Vec<Value>>> = const { RefCell::new(Vec::new()) };
}

struct ValueScratchGuard(Vec<Value>);

impl ValueScratchGuard {
    fn with_capacity(min_capacity: usize) -> Self {
        let mut buf = VALUE_SCRATCH_POOL
            .try_with(|pool| pool.try_borrow_mut().ok().and_then(|mut guard| guard.pop()))
            .ok()
            .flatten()
            .unwrap_or_default();
        buf.clear();
        buf.reserve(min_capacity);
        Self(buf)
    }
}

impl Drop for ValueScratchGuard {
    fn drop(&mut self) {
        let mut buf = std::mem::take(&mut self.0);
        buf.clear();
        if buf.capacity() > 0 && buf.capacity() <= SCRATCH_VALUE_ELEMS_CAP {
            let _ = VALUE_SCRATCH_POOL.try_with(|pool| {
                if let Ok(mut guard) = pool.try_borrow_mut()
                    && guard.len() < SCRATCH_VALUE_POOL_CAP
                {
                    guard.push(buf);
                }
            });
        }
    }
}

fn coherent_tensor_len(
    shape: &[usize],
    len: usize,
) -> bool {
    let Some(expected) = shape
        .iter()
        .try_fold(1_usize, |acc, &extent| acc.checked_mul(extent))
    else {
        return false;
    };
    len != 0 && expected == len
}

/// An argument to a pinned or dynamic native call, optionally borrowing a host buffer.
pub struct NativeArgument<'a>(NativeArgumentData<'a>);

#[allow(
    clippy::large_enum_variant,
    reason = "Keeps ordinary arguments inline without a separate allocation"
)]
enum NativeArgumentData<'a> {
    Value(Val),
    DenseFloat {
        shape: &'a [usize],
        data: Cow<'a, [f64]>,
    },
    DenseBool {
        shape: &'a [usize],
        data: &'a [bool],
    },
}

impl<'a> NativeArgument<'a> {
    /// Borrows a nonempty, coherent Float tensor in row-major order.
    ///
    /// Returns `None` if the shape is invalid or the tensor is empty. Empty
    /// tensors need the existing neutral conversion and dimension witness.
    #[must_use]
    pub fn dense_float(
        shape: &'a [usize],
        data: &'a [f64],
    ) -> Option<Self> {
        Self::dense_float_cow(shape, Cow::Borrowed(data))
    }

    /// Passes a nonempty, coherent Float tensor (borrowed contiguous slice or
    /// logical row-major buffer) without building an intermediate `Val::Tensor`.
    #[must_use]
    pub fn dense_float_cow(
        shape: &'a [usize],
        data: Cow<'a, [f64]>,
    ) -> Option<Self> {
        coherent_tensor_len(shape, data.len())
            .then_some(Self(NativeArgumentData::DenseFloat { shape, data }))
    }

    /// Borrows a nonempty, coherent Bool tensor without building an
    /// intermediate `Val::Tensor`.
    #[must_use]
    pub fn dense_bool(
        shape: &'a [usize],
        data: &'a [bool],
    ) -> Option<Self> {
        coherent_tensor_len(shape, data.len())
            .then_some(Self(NativeArgumentData::DenseBool { shape, data }))
    }
}

impl From<Val> for NativeArgument<'_> {
    fn from(value: Val) -> Self {
        Self(NativeArgumentData::Value(value))
    }
}

#[derive(Clone, Copy)]
enum ArgumentSlice<'b, 'a> {
    Neutral(&'b [Val]),
    Native(&'b [NativeArgument<'a>]),
}

impl ArgumentSlice<'_, '_> {
    const fn len(self) -> usize {
        match self {
            | Self::Neutral(args) => args.len(),
            | Self::Native(args) => args.len(),
        }
    }
}

/// A scoped host function using the neutral bridge value model.
///
/// Implementations may carry only thread-safe handles; interpreter state stays
/// in its owning thread and may not be borrowed across this boundary.
pub trait BridgeCallback: Send + Sync {
    /// A concrete, immutable signature captured at registration.
    fn signature(&self) -> crate::Sig;
    /// Invoke with explicit runtime dimension witnesses.
    ///
    /// # Errors
    ///
    /// Returns a bridge error when the arguments or witnesses are invalid
    /// or the callback fails.
    fn call(
        &self,
        args: &[Val],
        witnesses: &[crate::witness::DimensionWitness],
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError>;
}

struct CallbackAdapter {
    callback: Arc<dyn BridgeCallback>,
    signature: crate::Sig,
    session: SessionId,
}

// Native handles carry their unit domain inside the checked session
// object store. Numeric dimension witnesses are neither required nor inferred
// for their wire bytes. Validate the precise declared kind, never generic Value.
#[allow(
    clippy::single_call_fn,
    reason = "Isolates the opaque native tensor envelope check at the ABI boundary"
)]
fn backend_scalar_handle_tensor(
    value: &Value,
    signature: &crate::SigType,
) -> bool {
    let crate::SigType::Tensor {
        rank: Some(rank),
        shape,
        elem,
    } = signature
    else {
        return false;
    };
    let crate::SigType::Opaque(kind) = elem.as_ref() else {
        return false;
    };
    if !kind.starts_with("rssn/native/") {
        return false;
    }
    let expected_kind = kind;
    let Value::Tensor(tensor) = value else {
        return false;
    };
    if tensor.shape.len() != *rank
        || shape
            .as_ref()
            .is_some_and(|expected| expected != &tensor.shape)
        || tensor
            .shape
            .iter()
            .try_fold(1usize, |count, extent| count.checked_mul(*extent))
            != Some(tensor.data.len())
        || !matches!(&tensor.elem, rssn::kernel::signature::TypeExpr::Opaque(kind) if kind == expected_kind)
    {
        return false;
    }
    tensor.data.iter().all(|value| {
        let Value::Opaque(handle) = value else {
            return false;
        };
        if &handle.kind != expected_kind {
            return false;
        }
        let Ok(bytes) = <&[u8; 16]>::try_from(handle.bytes.as_slice()) else {
            return false;
        };
        // The store independently authenticates the owning scope and live id.
        bytes[..8].iter().any(|byte| *byte != 0) && bytes[8..].iter().any(|byte| *byte != 0)
    })
}

#[allow(
    clippy::single_call_fn,
    reason = "keeps the empty-list schema distinct from validation of actual handles"
)]
fn attach_erased_empty_handle_schema(
    value: &mut Value,
    witness: &crate::witness::DimensionWitness,
    kind: &str,
) {
    use crate::witness::DimensionWitness as W;
    use rssn::kernel::signature::TypeExpr;

    if let (
        Value::Tensor(tensor),
        W::Tensor {
            dimension,
            element: None,
            element_repr,
            elements,
        },
    ) = (value, witness)
        && tensor.data.is_empty()
        && elements.is_empty()
        && dimension.as_ref().is_none_or(aevia_dim::Dim::is_one)
        && matches!(element_repr, None | Some(crate::SigType::Dyn))
        && matches!(tensor.elem, TypeExpr::Real | TypeExpr::Dyn(_))
    {
        // An empty erased tensor contains no handles to authenticate. The
        // caller still checks its actual rank, extents, and storage length.
        tensor.elem = TypeExpr::Opaque(kind.to_owned());
    }
}

// Closed String/Bool arrays have no physical scalar leaves. Authenticate their
// actual payload and complete shape rather than inventing a numeric witness.
#[allow(
    clippy::single_call_fn,
    reason = "Checks non-metric tensors without inventing scalar dimension evidence"
)]
fn closed_nonmetric_tensor(
    value: &Value,
    signature: &crate::SigType,
) -> bool {
    let crate::SigType::Tensor {
        rank: Some(rank),
        shape,
        elem,
    } = signature
    else {
        return false;
    };
    if !matches!(elem.as_ref(), crate::SigType::Str | crate::SigType::Bool) {
        return false;
    }
    let Value::Tensor(tensor) = value else {
        return false;
    };
    if tensor.shape.len() != *rank
        || shape
            .as_ref()
            .is_some_and(|expected| expected != &tensor.shape)
        || tensor
            .shape
            .iter()
            .try_fold(1usize, |count, extent| count.checked_mul(*extent))
            != Some(tensor.data.len())
    {
        return false;
    }
    match (elem.as_ref(), &tensor.elem) {
        | (crate::SigType::Str, rssn::kernel::signature::TypeExpr::String) => {
            tensor
                .data
                .iter()
                .all(|value| matches!(value, Value::String(_)))
        },
        | (crate::SigType::Bool, rssn::kernel::signature::TypeExpr::Bool) => {
            tensor
                .data
                .iter()
                .all(|value| matches!(value, Value::Bool(_)))
        },
        | _ => false,
    }
}

/// Public callback implementations supply their own schema. Validate it
/// before conversion to RSSN `TypeExpr`: malformed or unsupported metadata must
/// never be silently weakened into a rank-only or opaque signature.
fn supported_callback_schema(ty: &crate::SigType) -> bool {
    use crate::SigType as S;
    match ty {
        | S::Opaque(name) if name == crate::registry::NATIVE_AD_VAR_KIND => true,
        | S::Int | S::Real | S::Float | S::Complex | S::Bool | S::Str => true,
        | S::Dim(inner, dim) => {
            dim.is_concrete() && matches!(inner.as_ref(), S::Int | S::Real | S::Float | S::Complex)
        },
        | S::Tensor {
            rank: Some(rank),
            shape,
            elem,
        } => {
            u64::try_from(*rank).is_ok()
                && shape.as_ref().is_none_or(|shape| {
                    shape.len() == *rank
                        && shape.iter().all(|extent| u64::try_from(*extent).is_ok())
                })
                && supported_callback_schema(elem)
        },
        | S::Record(fields) => {
            fields.iter().enumerate().all(|(index, (name, ty))| {
                !fields.iter().take(index).any(|(other, _)| other == name)
                    && supported_callback_schema(ty)
            })
        },
        | S::Variant(cases) => {
            crate::registry::option_payload(cases).is_some_and(supported_callback_schema)
        },
        | _ => false,
    }
}
impl rssn::kernel::plugin::HostCallback for CallbackAdapter {
    fn signature(&self) -> Signature {
        Signature::new(
            self.signature
                .params
                .iter()
                .map(crate::registry::to_type_expr)
                .collect(),
            crate::registry::to_type_expr(&self.signature.ret),
        )
    }

    fn call(
        &self,
        args: &[Value],
    ) -> Result<Value, OpError> {
        let map_error = |error: KernelError| {
            OpError::HostDiagnostic {
                code: error.code,
                message: error.message,
            }
        };
        let values = args
            .iter()
            .map(|v| Val::from_rssn(v, self.session))
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_error)?;
        let witnesses: Vec<_> = args
            .iter()
            .map(|v| crate::witness::extract(v, true))
            .collect();
        let (value, witness) = self.callback.call(&values, &witnesses).map_err(map_error)?;
        validate_callback_result(&value, &witness, &self.signature.ret).map_err(map_error)?;
        let mut value = value.to_rssn(self.session).map_err(map_error)?;
        crate::witness::attach(&mut value, &witness, &self.signature.ret).map_err(map_error)?;
        apply_callback_schema(&mut value, &self.signature.ret);
        Ok(value)
    }
}

// All payloads were independently checked before this point. Restore nested
// tensor metadata from the concrete callback schema after attaching witnesses;
// deriving it from a pre-attachment first element would erase dimensions.
fn apply_callback_schema(
    value: &mut Value,
    sig: &crate::SigType,
) {
    match (value, sig) {
        | (Value::Tensor(tensor), crate::SigType::Tensor { elem, .. }) => {
            for value in &mut tensor.data {
                apply_callback_schema(value, elem);
            }
            tensor.elem = crate::registry::to_type_expr(elem);
        },
        | (Value::Record(record), crate::SigType::Record(fields)) => {
            for (name, value) in &mut record.fields {
                if let Some((_, sig)) = fields.iter().find(|(n, _)| n == name) {
                    apply_callback_schema(value, sig);
                }
            }
        },
        | (Value::Variant(variant), crate::SigType::Variant(cases)) => {
            if let Some((_, fields)) = cases.iter().find(|(tag, _)| *tag == variant.tag) {
                for (value, sig) in variant.payload.iter_mut().zip(fields) {
                    apply_callback_schema(value, sig);
                }
            }
        },
        | _ => {},
    }
}

// RSSN's ordinary Float payload is also a valid dimensionless value. The
// bridge may claim that only when the host supplied an independent witness;
// an omitted witness must never silently acquire dimension 1.
// A schema on an empty container is evidence only if each representation,
// rank, named field and numeric dimension is recursively established.
fn callback_schema_proves(
    expected: &crate::SigType,
    actual: &crate::SigType,
    witness: &crate::witness::DimensionWitness,
) -> bool {
    use crate::SigType as S;
    use crate::witness::DimensionWitness as W;
    match (expected, actual, witness) {
        | (S::Opaque(expected), S::Opaque(actual), _)
            if expected == crate::registry::NATIVE_AD_VAR_KIND && actual == expected =>
        {
            true
        },
        | (S::Dim(inner, dim), repr, W::Scalar(actual_dim)) => {
            dim.is_concrete()
                && dim == actual_dim
                && callback_schema_proves(inner, repr, &W::Scalar(aevia_dim::Dim::one()))
        },
        | (S::Int, S::Int, W::Scalar(dim))
        | (S::Real, S::Int | S::Real, W::Scalar(dim))
        | (S::Float, S::Float, W::Scalar(dim))
        | (S::Complex, S::Complex, W::Scalar(dim)) => dim.is_one(),
        | (S::Bool, S::Bool, _) | (S::Str, S::Str, _) => true,
        | (
            S::Tensor {
                rank: Some(expected_rank),
                shape: expected_shape,
                elem,
            },
            S::Tensor {
                rank: Some(actual_rank),
                shape: actual_shape,
                elem: actual_elem,
            },
            W::Tensor {
                element: Some(element),
                element_repr: Some(repr),
                ..
            },
        ) => {
            expected_rank == actual_rank
                && actual_shape
                    .as_ref()
                    .is_none_or(|shape| shape.len() == *actual_rank)
                && expected_shape
                    .as_ref()
                    .is_none_or(|shape| actual_shape.as_ref() == Some(shape))
                && actual_elem.as_ref() == repr
                && callback_schema_proves(elem, actual_elem, element)
        },
        | (S::Record(expected), S::Record(actual), W::Record(witnesses)) => {
            expected.len() == actual.len()
                && expected.len() == witnesses.len()
                && expected
                    .iter()
                    .map(|(name, _)| name)
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    == expected.len()
                && expected.iter().all(|(name, field)| {
                    let mut fields = actual.iter().filter(|(n, _)| n == name);
                    let mut proof = witnesses.iter().filter(|(n, _)| n == name);
                    match (fields.next(), fields.next(), proof.next(), proof.next()) {
                        | (Some((_, repr)), None, Some((_, witness)), None) => {
                            callback_schema_proves(field, repr, witness)
                        },
                        | _ => false,
                    }
                })
        },
        | (S::Variant(expected), S::Variant(actual), W::OptionSchema(proof)) => {
            match (
                crate::registry::option_payload(expected),
                crate::registry::option_payload(actual),
            ) {
                | (Some(expected), Some(actual)) => callback_schema_proves(expected, actual, proof),
                | _ => false,
            }
        },
        | _ => false,
    }
}

// Ordinary higher-order operator arguments may contain native handles; these
// handles never enter a callback schema. Input signatures may contain dimension
// variables. A witness proves the
// actual concrete dimension; RSSN's pinned signature check then enforces all
// declared relationships between inputs and callback signatures.
fn ordinary_input_dimension(
    sig: &crate::SigType,
    witness: &crate::witness::DimensionWitness,
) -> bool {
    use crate::SigType as S;
    use crate::witness::DimensionWitness as W;
    match (sig, witness) {
        | (S::Dim(_, expected), W::Scalar(actual)) => {
            actual.is_concrete() && (!expected.is_concrete() || expected == actual)
        },
        | (S::Int | S::Real | S::Float | S::Complex, W::Scalar(actual)) => actual.is_one(),
        | _ => false,
    }
}
fn ordinary_input_schema_proves(
    expected: &crate::SigType,
    actual: &crate::SigType,
    witness: &crate::witness::DimensionWitness,
) -> bool {
    use crate::SigType as S;
    use crate::witness::DimensionWitness as W;
    match (expected, actual) {
        | (S::Opaque(expected), S::Opaque(actual))
            if crate::registry::native_object_kind(expected) && actual == expected =>
        {
            true
        },
        | (S::Dim(inner, _), actual) => {
            ordinary_input_dimension(expected, witness)
                && ordinary_input_schema_proves(inner, actual, &W::Scalar(aevia_dim::Dim::one()))
        },
        | (S::Int, S::Int)
        | (S::Real, S::Int | S::Real)
        | (S::Float, S::Float)
        | (S::Complex, S::Complex) => ordinary_input_dimension(expected, witness),
        | (S::Bool, S::Bool) | (S::Str, S::Str) => true,
        | (
            S::Tensor {
                rank: Some(er),
                shape: es,
                elem: ee,
            },
            S::Tensor {
                rank: Some(ar),
                shape: actual_shape,
                elem: ae,
            },
        ) => {
            let W::Tensor {
                element: Some(element),
                element_repr: Some(repr),
                ..
            } = witness
            else {
                return false;
            };
            er == ar
                && actual_shape.as_ref().is_none_or(|shape| shape.len() == *ar)
                && es
                    .as_ref()
                    .is_none_or(|shape| actual_shape.as_ref() == Some(shape))
                && ae.as_ref() == repr
                && ordinary_input_schema_proves(ee, ae, element)
        },
        | (S::Record(expected), S::Record(actual)) => {
            let W::Record(witnesses) = witness else {
                return false;
            };
            expected.len() == actual.len()
                && expected.len() == witnesses.len()
                && expected.iter().enumerate().all(|(index, (name, field))| {
                    if expected.iter().take(index).any(|(other, _)| other == name) {
                        return false;
                    }
                    let mut fields = actual.iter().filter(|(n, _)| n == name);
                    let mut proofs = witnesses.iter().filter(|(n, _)| n == name);
                    match (fields.next(), fields.next(), proofs.next(), proofs.next()) {
                        | (Some((_, repr)), None, Some((_, proof)), None) => {
                            ordinary_input_schema_proves(field, repr, proof)
                        },
                        | _ => false,
                    }
                })
        },
        | _ => false,
    }
}
#[allow(
    clippy::single_call_fn,
    clippy::cognitive_complexity,
    reason = "validates ordinary callback arguments including native dense Float/Bool tensors in O(1)"
)]
fn validate_ordinary_callback_arg(
    arg: &NativeArgument<'_>,
    witness: &crate::witness::DimensionWitness,
    sig: &crate::SigType,
) -> Result<(), KernelError> {
    use crate::SigType as S;
    use crate::witness::DimensionWitness as W;
    let missing = || {
        KernelError::new(
            "E1001",
            "callback input lacks matching type or dimension evidence",
        )
    };
    match &arg.0 {
        | NativeArgumentData::Value(value) => validate_ordinary_callback_input(value, witness, sig),
        | NativeArgumentData::DenseFloat { shape, data } => {
            match sig {
                | S::Dyn => Ok(()),
                | S::Tensor {
                    rank: Some(rank),
                    shape: expected_shape,
                    elem,
                } => {
                    let W::Tensor {
                        dimension, elements, ..
                    } = witness
                    else {
                        return Err(missing());
                    };
                    if shape.len() != *rank
                        || expected_shape
                            .as_ref()
                            .is_some_and(|expected| expected != shape)
                    {
                        return Err(missing());
                    }
                    if matches!(elem.as_ref(), S::Dyn) {
                        return if elements.is_empty() || elements.len() == data.len() {
                            Ok(())
                        } else {
                            Err(missing())
                        };
                    }
                    let valid_float_elem = match elem.as_ref() {
                        | S::Float => true,
                        | S::Dim(inner, _) => matches!(inner.as_ref(), S::Float),
                        | _ => false,
                    };
                    if !valid_float_elem {
                        return Err(missing());
                    }
                    let dim = dimension.as_ref().ok_or_else(missing)?;
                    let proof = W::Scalar(dim.clone());
                    if !ordinary_input_dimension(elem, &proof) {
                        return Err(missing());
                    }
                    if !elements.is_empty()
                        && (elements.len() != data.len()
                            || elements.iter().any(|item| item != &proof))
                    {
                        return Err(missing());
                    }
                    Ok(())
                },
                | _ => Err(missing()),
            }
        },
        | NativeArgumentData::DenseBool { shape, data } => {
            match sig {
                | S::Dyn => Ok(()),
                | S::Tensor {
                    rank: Some(rank),
                    shape: expected_shape,
                    elem,
                } => {
                    let W::Tensor { elements, .. } = witness else {
                        return Err(missing());
                    };
                    if shape.len() != *rank
                        || expected_shape
                            .as_ref()
                            .is_some_and(|expected| expected != shape)
                        || !matches!(elem.as_ref(), S::Bool | S::Dyn)
                        || (!elements.is_empty() && elements.len() != data.len())
                    {
                        return Err(missing());
                    }
                    Ok(())
                },
                | _ => Err(missing()),
            }
        },
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "Checks each concrete input shape against its runtime witness"
)]
fn validate_ordinary_callback_input(
    value: &Val,
    witness: &crate::witness::DimensionWitness,
    sig: &crate::SigType,
) -> Result<(), KernelError> {
    use crate::SigType as S;
    use crate::witness::DimensionWitness as W;
    let missing = || {
        KernelError::new(
            "E1001",
            "callback input lacks matching type or dimension evidence",
        )
    };
    let scalar_representation = |value: &Val, sig: &S| {
        let sig = if let S::Dim(inner, _) = sig {
            inner.as_ref()
        } else {
            sig
        };
        matches!(
            (value, sig),
            (Val::Num(Num::Int(_)), S::Int | S::Real)
                | (Val::Num(Num::Rat(_)), S::Real)
                | (Val::Num(Num::Float(_)), S::Float)
                | (Val::Complex { .. }, S::Complex)
        )
    };
    match (value, sig) {
        | (Val::Opaque { kind, bytes }, S::Opaque(name))
            if name == kind && crate::registry::native_handle_envelope(kind, bytes) =>
        {
            Ok(())
        },
        // An explicitly dynamic parameter delegates its representation checks
        // to the kernel codec. Attaching runtime witnesses is still required.
        | (Val::Bool(_), S::Bool) | (Val::Str(_), S::Str) | (_, S::Dyn) => Ok(()),
        | (
            Val::Num(_) | Val::Complex { .. },
            S::Int | S::Real | S::Float | S::Complex | S::Dim(_, _),
        ) if scalar_representation(value, sig) && ordinary_input_dimension(sig, witness) => Ok(()),
        | (Val::Quantity { value, unit }, S::Dim(inner, _))
            if matches!(witness, W::Scalar(dim) if dim == &unit.dim)
                && ordinary_input_dimension(sig, witness) =>
        {
            validate_ordinary_callback_input(value, &W::Scalar(aevia_dim::Dim::one()), inner)
        },
        | (
            Val::Tensor { shape, data },
            S::Tensor {
                rank: Some(rank),
                shape: expected_shape,
                elem,
            },
        ) => {
            let W::Tensor {
                dimension,
                element,
                element_repr,
                elements,
            } = witness
            else {
                return Err(missing());
            };
            if shape.len() != *rank
                || expected_shape
                    .as_ref()
                    .is_some_and(|expected| expected != shape)
                || shape
                    .iter()
                    .try_fold(1usize, |n, extent| n.checked_mul(*extent))
                    != Some(data.len())
            {
                return Err(missing());
            }
            if data.is_empty() {
                let actual = element_repr.as_ref().ok_or_else(missing)?;
                let fallback = dimension
                    .as_ref()
                    .map_or(W::Unknown, |dim| W::Scalar(dim.clone()));
                let proof = element.as_deref().unwrap_or(&fallback);
                if ordinary_input_schema_proves(elem, actual, proof) {
                    return Ok(());
                }
                return Err(missing());
            }
            if matches!(
                elem.as_ref(),
                S::Int | S::Real | S::Float | S::Complex | S::Dim(_, _)
            ) {
                let dim = dimension.as_ref().ok_or_else(missing)?;
                let proof = W::Scalar(dim.clone());
                if !ordinary_input_dimension(elem, &proof) {
                    return Err(missing());
                }
                if !elements.is_empty()
                    && (elements.len() != data.len() || elements.iter().any(|item| item != &proof))
                {
                    return Err(missing());
                }
                for item in data {
                    validate_ordinary_callback_input(item, &proof, elem)?;
                }
            } else {
                if !elements.is_empty() && elements.len() != data.len() {
                    return Err(missing());
                }
                for (index, item) in data.iter().enumerate() {
                    let proof = elements
                        .get(index)
                        .or(element.as_deref())
                        .unwrap_or(&W::Unknown);
                    validate_ordinary_callback_input(item, proof, elem)?;
                }
            }
            Ok(())
        },
        | (Val::Variant { tag, payload }, S::Variant(cases)) => {
            let (declared, fields) =
                option_packet_fields(tag, payload.len(), witness, cases).ok_or_else(missing)?;
            for ((value, proof), ty) in payload.iter().zip(fields).zip(declared) {
                validate_ordinary_callback_input(value, proof, ty)?;
            }
            Ok(())
        },
        | (Val::Record(fields), S::Record(schema)) => {
            let W::Record(witnesses) = witness else {
                return Err(missing());
            };
            if fields.len() != schema.len() || witnesses.len() != schema.len() {
                return Err(missing());
            }
            for (index, (name, field)) in schema.iter().enumerate() {
                if schema.iter().take(index).any(|(other, _)| other == name) {
                    return Err(missing());
                }
                let mut values = fields.iter().filter(|(n, _)| n == name);
                let mut proofs = witnesses.iter().filter(|(n, _)| n == name);
                match (values.next(), values.next(), proofs.next(), proofs.next()) {
                    | (Some((_, value)), None, Some((_, proof)), None) => {
                        validate_ordinary_callback_input(value, proof, field)?;
                    },
                    | _ => return Err(missing()),
                }
            }
            Ok(())
        },
        | _ => Err(missing()),
    }
}

// Native Option tags are permitted only with exactly the declared payload and a
// matching witness. Both boundary directions verify every field recursively.
fn option_packet_fields<'a>(
    tag: &str,
    arity: usize,
    witness: &'a crate::witness::DimensionWitness,
    cases: &'a [(String, Vec<crate::SigType>)],
) -> Option<(&'a [crate::SigType], &'a [crate::witness::DimensionWitness])> {
    crate::registry::option_payload(cases)?;
    let crate::witness::DimensionWitness::Variant {
        tag: witnessed_tag,
        fields,
    } = witness
    else {
        return None;
    };
    let (_, declared) = cases.iter().find(|(name, _)| name == tag)?;
    (witnessed_tag == tag && arity == declared.len() && fields.len() == arity)
        .then_some((declared.as_slice(), fields.as_slice()))
}

#[allow(
    clippy::too_many_lines,
    reason = "Keeps all callback result witness rules in one exhaustive check"
)]
fn validate_callback_result(
    value: &Val,
    witness: &crate::witness::DimensionWitness,
    sig: &crate::SigType,
) -> Result<(), KernelError> {
    use crate::Num;
    use crate::SigType as S;
    use crate::witness::DimensionWitness as W;
    const fn scalar(
        value: &Val,
        sig: &S,
    ) -> bool {
        matches!(
            (value, sig),
            (Val::Num(Num::Int(_)), S::Int | S::Real)
                | (Val::Num(Num::Rat(_)), S::Real)
                | (Val::Num(Num::Float(_)), S::Float)
                | (Val::Complex { .. }, S::Complex)
        )
    }
    let mismatch = || {
        KernelError::new(
            "E1003",
            "callback result does not match its concrete type and dimension witness",
        )
    };
    match (value, sig) {
        | (Val::Opaque { kind, bytes }, S::Opaque(name))
            if kind == crate::registry::NATIVE_AD_VAR_KIND && name == kind && bytes.len() == 16 =>
        {
            Ok(())
        },
        | (_, S::Dim(inner, dim))
            if dim.is_concrete()
                && scalar(value, inner)
                && matches!(witness, W::Scalar(actual) if actual == dim) =>
        {
            Ok(())
        },
        | (_, S::Int | S::Real | S::Float | S::Complex)
            if scalar(value, sig) && matches!(witness, W::Scalar(actual) if actual.is_one()) =>
        {
            Ok(())
        },
        | (Val::Bool(_), S::Bool) | (Val::Str(_), S::Str) => Ok(()),
        | (
            Val::Tensor { shape, data },
            S::Tensor {
                rank: Some(rank),
                shape: expected_shape,
                elem,
            },
        ) => {
            if shape.len() != *rank
                || expected_shape
                    .as_ref()
                    .is_some_and(|expected| expected != shape)
                || shape
                    .iter()
                    .try_fold(1usize, |n, extent| n.checked_mul(*extent))
                    != Some(data.len())
            {
                return Err(mismatch());
            }
            let W::Tensor {
                dimension,
                element,
                element_repr,
                elements,
            } = witness
            else {
                return Err(mismatch());
            };
            if data.is_empty() {
                let actual = element_repr.as_ref().ok_or_else(mismatch)?;
                let fallback = dimension
                    .as_ref()
                    .map_or(W::Unknown, |dim| W::Scalar(dim.clone()));
                let element = element.as_deref().unwrap_or(&fallback);
                if !callback_schema_proves(elem, actual, element) {
                    return Err(mismatch());
                }
                return Ok(());
            }
            if matches!(
                elem.as_ref(),
                S::Int | S::Real | S::Float | S::Complex | S::Dim(_, _)
            ) {
                let dim = match elem.as_ref() {
                    | S::Dim(_, dim) if dim.is_concrete() => dim.clone(),
                    | S::Dim(_, _) => return Err(mismatch()),
                    | _ => aevia_dim::Dim::one(),
                };
                if dimension.as_ref() != Some(&dim)
                    || elements
                        .iter()
                        .any(|w| !matches!(w, W::Scalar(actual) if *actual == dim))
                {
                    return Err(mismatch());
                }
                let scalar = W::Scalar(dim);
                for item in data {
                    validate_callback_result(item, &scalar, elem)?;
                }
            } else {
                if !elements.is_empty() && elements.len() != data.len() {
                    return Err(mismatch());
                }
                for (i, item) in data.iter().enumerate() {
                    let w = elements
                        .get(i)
                        .or(element.as_deref())
                        .unwrap_or(&W::Unknown);
                    validate_callback_result(item, w, elem)?;
                }
            }
            Ok(())
        },
        | (Val::Variant { tag, payload }, S::Variant(cases)) => {
            let (declared, fields) =
                option_packet_fields(tag, payload.len(), witness, cases).ok_or_else(mismatch)?;
            for ((value, proof), ty) in payload.iter().zip(fields).zip(declared) {
                validate_callback_result(value, proof, ty)?;
            }
            Ok(())
        },
        | (Val::Record(fields), S::Record(schema)) => {
            let W::Record(witnesses) = witness else {
                return Err(mismatch());
            };
            if fields.len() != schema.len()
                || witnesses.len() != schema.len()
                || schema
                    .iter()
                    .map(|(name, _)| name)
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    != schema.len()
            {
                return Err(mismatch());
            }
            for (name, field) in schema {
                if fields.iter().filter(|(n, _)| n == name).count() != 1
                    || witnesses.iter().filter(|(n, _)| n == name).count() != 1
                {
                    return Err(mismatch());
                }
                let (_, value) = fields
                    .iter()
                    .find(|(n, _)| n == name)
                    .ok_or_else(mismatch)?;
                let (_, witness) = witnesses
                    .iter()
                    .find(|(n, _)| n == name)
                    .ok_or_else(mismatch)?;
                validate_callback_result(value, witness, field)?;
            }
            Ok(())
        },
        | (
            _,
            S::Tensor { .. }
            | S::Record(_)
            | S::Variant(_)
            | S::Dim(_, _)
            | S::Int
            | S::Real
            | S::Float
            | S::Complex
            | S::Bool
            | S::Str,
        ) => Err(mismatch()),
        | _ => Err(KernelError::capability("core.callback.result_schema")),
    }
}

thread_local! {
    /// The session of the current thread.
    static KERNEL: RefCell<Option<Rc<Kernel>>> = const { RefCell::new(None) };
}

/// The kernel session of the current thread, created on first use.
///
/// The handle is reference counted so that a caller can hold it across a
/// callback without keeping the thread-local borrow alive.
#[must_use]
pub fn kernel() -> Rc<Kernel> {
    KERNEL.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = Some(Rc::new(Kernel::new()));
        }
        slot.as_ref()
            .map_or_else(|| Rc::new(Kernel::new()), Rc::clone)
    })
}

/// Discards the current thread's session.
///
/// Every handle taken from the old session becomes invalid, which is exactly
/// what `:reset` in the REPL wants.
pub fn reset() {
    KERNEL.with(|slot| {
        *slot.borrow_mut() = None;
    });
}

/// An expression to materialise in the kernel.
///
/// The runtime converts its own symbolic tree into this and asks for one
/// build, instead of calling `add`/`mul` itself at every node: the traversal
/// stays in Aevia and the kernel sees one visit per node.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    /// A literal number.
    Num(Num),
    /// A free symbol.
    Sym(String),
    /// An operator applied to arguments.
    App(String, Vec<Self>),
    /// A term that already lives in the session.
    Term(Sym),
}

/// How to run a request.
#[derive(Clone, Debug, Default)]
pub struct Opts {
    /// Ask for a numeric answer within this tolerance.
    pub numeric: Option<f64>,
    /// Values for free symbols.
    pub bindings: Vec<(String, f64)>,
}

impl Opts {
    /// A symbolic request.
    #[must_use]
    pub fn symbolic() -> Self {
        Self::default()
    }

    /// A numeric request within `tolerance`.
    #[must_use]
    pub const fn numeric(tolerance: f64) -> Self {
        Self {
            numeric: Some(tolerance),
            bindings: Vec::new(),
        }
    }

    /// Binds a symbol.
    #[must_use]
    pub fn bind(
        mut self,
        name: &str,
        value: f64,
    ) -> Self {
        self.bindings.push((name.to_string(), value));
        self
    }

    fn config(&self) -> Config {
        let mut config = Config::new();
        if let Some(tolerance) = self.numeric {
            config = config.numeric(tolerance);
        }
        for (name, value) in &self.bindings {
            config = config.bind(name, *value);
        }
        config
    }
}

/// The result of a whole-request call.
#[derive(Clone, Debug)]
pub struct Computed {
    /// The answer.
    pub val: Val,
    /// The numeric value, when the kernel produced one.
    pub numeric: Option<f64>,
    /// Whether the request was fully reduced.
    pub reduced: bool,
    /// Operator findings, including domain restrictions on reduced results.
    pub operator_diagnostics: Vec<rssn::kernel::Diag>,
}

/// The dimension signature of an operator defined from Aevia source.
///
/// Parameter and result dimensions follow §13.5.2. Source dimension
/// variables are represented by `DimExpr::Var`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceOpSignature {
    /// The operator name (`demo/area`).
    pub name: String,
    /// One dimension per parameter.
    pub params: Vec<rssn::kernel::signature::DimExpr>,
    /// The result's dimension.
    pub result: rssn::kernel::signature::DimExpr,
}

/// A kernel session.
pub struct Kernel {
    session: Session,
    id: SessionId,
}

impl Kernel {
    /// Evaluates a host action and releases native objects it creates.
    ///
    /// # Errors
    /// Returns an error when the underlying native object scope cannot start.
    pub fn with_native_object_scope<T>(
        &self,
        action: impl FnOnce() -> T,
    ) -> Result<T, String> {
        self.session
            .with_native_object_scope(action)
            .map_err(|error| error.to_string())
    }

    /// Creates a session with every standard rule set.
    #[must_use]
    pub fn new() -> Self {
        let session = Session::new();
        let id = session.id();
        Self { session, id }
    }

    /// Registers a plugin compiled from Aevia source (§13.5.2): kernel
    /// definitions (`name(a, b) := body`) for `@op` functions and declarative
    /// rewrites (`name: lhs => rhs`) for `@rule` functions.
    ///
    /// The operators then exist in this thread's session like any built-in
    /// one: the kernel can call, differentiate, simplify and evaluate them.
    ///
    /// # Errors
    ///
    /// The kernel's refusal: a duplicate plugin name, or a definition or
    /// rewrite that does not parse.
    pub fn register_source_plugin(
        &self,
        name: &str,
        version: &str,
        definitions: Vec<String>,
        rewrites: Vec<String>,
    ) -> Result<u32, String> {
        self.register_source_plugin_with(name, version, definitions, rewrites, Vec::new())
    }

    /// [`Kernel::register_source_plugin`] with the dimension signatures of
    /// the defined operators.
    ///
    /// Each [`SourceOpSignature`] becomes the operator's dimension rule
    /// (`rssn::graph::signature_rule`): the kernel's dimension inference then
    /// knows that `demo/area(r)` has dimension `dim(r)^2`, and a dynamic call
    /// returns a dimension witness instead of `Unknown`.
    ///
    /// # Errors
    ///
    /// As [`Kernel::register_source_plugin`], plus a signature that names an
    /// operator the definitions did not create or that the kernel cannot
    /// state (a symbolic exponent).
    pub fn register_source_plugin_with(
        &self,
        name: &str,
        version: &str,
        definitions: Vec<String>,
        rewrites: Vec<String>,
        signatures: Vec<SourceOpSignature>,
    ) -> Result<u32, String> {
        self.register_source_plugin_with_contracts(
            name,
            version,
            definitions,
            rewrites,
            signatures,
            Vec::new(),
        )
    }

    /// Publish source definitions with dimension signatures and contracts.
    ///
    /// # Errors
    /// Rejects invalid definitions, rewrites, and contracts not attached to
    /// a compatible source operator's overload.
    pub fn register_source_plugin_with_contracts(
        &self,
        name: &str,
        version: &str,
        definitions: Vec<String>,
        rewrites: Vec<String>,
        signatures: Vec<SourceOpSignature>,
        contracts: Vec<(String, crate::contract::OperatorContract)>,
    ) -> Result<u32, String> {
        use rssn::kernel::plugin::PluginError;
        let plugin = rssn::kernel::plugin::SimplePlugin::new(name, version, move |registry| {
            let texts: Vec<&str> = definitions.iter().map(String::as_str).collect();
            if !texts.is_empty() {
                registry
                    .register_definitions(&texts)
                    .map_err(|error| PluginError::Registration(error.to_string()))?;
            }
            for signature in &signatures {
                let op = registry
                    .graph()
                    .ops()
                    .lookup(&signature.name)
                    .ok_or_else(|| {
                        PluginError::Registration(format!(
                            "no operator `{}` to attach a dimension signature to",
                            signature.name
                        ))
                    })?;
                registry
                    .register_dim_signature(op, &signature.params, &signature.result)
                    .map_err(|error| PluginError::Registration(error.to_string()))?;
            }
            for (operator, contract) in &contracts {
                let op = registry.graph().ops().lookup(operator).ok_or_else(|| {
                    PluginError::Registration(format!("no operator `{operator}` for the contract"))
                })?;
                registry
                    .register_operator_contract(op, 0, contract.clone())
                    .map_err(|error| PluginError::Registration(error.to_string()))?;
            }
            let rules: Vec<&str> = rewrites.iter().map(String::as_str).collect();
            if !rules.is_empty() {
                registry
                    .register_rewrites(rssn::graph::Tier::Normalize, &rules)
                    .map_err(|error| PluginError::Registration(error.to_string()))?;
            }
            Ok(())
        })
        .with_description("compiled from Aevia source (@op/@rule)");
        self.session
            .register_shared(Box::new(plugin))
            .map(|id| id.0)
            .map_err(|error| error.to_string())
    }

    /// Registers a custom `@predicate` operator (`OpFlags::PREDICATE`) in the
    /// underlying RSSN session's `OpTable`.
    ///
    /// # Errors
    /// Returns an error string if the operator registration fails.
    pub fn register_custom_predicate(
        &self,
        name: &str,
        arity: usize,
    ) -> Result<(), String> {
        let spec = rssn::api::OperatorSpec {
            name: name.to_owned(),
            arity: Some(arity),
            flags: vec!["predicate".to_owned()],
            doc: Some(format!("Aevia @predicate {name}")),
            ..rssn::api::OperatorSpec::default()
        };
        self.session
            .register_operator_spec(&spec, None)
            .map(|_| ())
            .map_err(|err| err.to_string())
    }

    /// Registers an open [`OperatorSpec`](rssn::api::OperatorSpec) in the
    /// underlying RSSN session.
    ///
    /// # Errors
    /// Returns an error string if registration fails.
    pub fn register_operator_spec(
        &self,
        spec: &rssn::api::OperatorSpec,
    ) -> Result<(), String> {
        self.session
            .register_operator_spec(spec, None)
            .map(|_| ())
            .map_err(|err| err.to_string())
    }

    /// Installs a TPK-certified [`CustomCommutativityAxiom`](rssn::deduction::CustomCommutativityAxiom)
    /// into the underlying RSSN session's CERG.
    ///
    /// # Errors
    /// Returns an error string if installation fails.
    pub fn register_commutativity_axiom(
        &self,
        axiom: rssn::deduction::CustomCommutativityAxiom,
    ) -> Result<(), String> {
        self.session
            .register_commutativity_axiom(axiom)
            .map_err(|err| err.to_string())
    }

    /// Builds the operator application `name(args…)` as a term without
    /// reducing it: the node a source operator call denotes on symbolic
    /// arguments (§13.5.2). Unlike [`Kernel::call`] it never resolves an
    /// overload or runs the operator.
    ///
    /// # Errors
    ///
    /// An argument that has no term form, or a session failure.
    pub fn apply_node(
        &self,
        name: &str,
        args: &[Val],
    ) -> Result<Val, KernelError> {
        let mut terms = Vec::with_capacity(args.len());
        for arg in args {
            terms.push(self.as_term(name, arg)?);
        }
        let term = self
            .session
            .call(name, &terms)
            .map_err(|error| from_compute_error(&error).at_operator(name))?;
        Ok(Val::Term(Sym::new(self.id.0, term.id())))
    }

    /// The operator name and the children of a term: the structural view
    /// a host needs to take an answer such as `y(x) = C1*exp(x)` apart.
    ///
    /// # Errors
    ///
    /// A stale or foreign handle.
    pub fn structure(
        &self,
        sym: Sym,
    ) -> Result<(String, Vec<Sym>), KernelError> {
        let term = self.term(sym)?;
        let children = term
            .children()
            .into_iter()
            .map(|child| Sym::new(self.id.0, child.id()))
            .collect();
        Ok((term.op_name().to_string(), children))
    }

    /// The session's identity, for rejecting stale handles.
    #[must_use]
    pub const fn id(&self) -> SessionId {
        self.id
    }

    /// The manifest this session was built with.
    #[must_use]
    pub fn manifest(&self) -> Arc<KernelManifest> {
        self.session.manifest()
    }

    /// The semantic contract catalog of the live session.
    #[must_use]
    pub fn operator_contracts(&self) -> crate::contract::ContractCatalog {
        self.session.operator_contracts()
    }

    /// The semantic contract of one overload in the live session.
    #[must_use]
    pub fn operator_contract(
        &self,
        key: &OpKey,
    ) -> Option<crate::contract::OperatorContract> {
        self.session.operator_contract(key)
    }

    /// Calls an operator by name.
    ///
    /// # Deprecated
    ///
    /// This is the **pre-pinning** path: it hands the kernel a name and lets
    /// the kernel choose an overload, which is exactly the freedom pinning
    /// removes. It exists only because the checker still types `Rssn.<op>` as
    /// `manifest.overloads[0]`; it is scheduled for deletion, and no new
    /// caller may use it. New code resolves once with
    /// [`crate::registry::Registry::resolve`] and executes the key it got with
    /// [`Kernel::call_key`].
    ///
    /// It is kept compiling (rather than `#[deprecated]`) so that the runtime
    /// keeps working until the checker lands the pinned key; see
    /// `.workbuddy-ai/audit/bridge-fixed.md`.
    ///
    /// # Errors
    ///
    /// Maps every kernel failure onto a diagnostic.
    pub fn call(
        &self,
        name: &str,
        args: &[Val],
    ) -> Result<Val, KernelError> {
        self.call_opts(name, args, &Opts::symbolic())
    }

    /// Calls an operator by name with options.
    ///
    /// # Deprecated
    ///
    /// The pre-pinning path, as [`Kernel::call`]: it re-resolves the overload
    /// from the argument values. Deleted when the checker pins `OpKey`s.
    ///
    /// # Errors
    ///
    /// Maps every kernel failure onto a diagnostic.
    pub fn call_opts(
        &self,
        name: &str,
        args: &[Val],
        opts: &Opts,
    ) -> Result<Val, KernelError> {
        self.call_configured(name, args, opts, None)
    }

    /// Call a graph operator under the caller's exact-real premises.
    ///
    /// # Errors
    /// Reports an invalid scope, capability, argument, or kernel failure.
    pub fn call_under(
        &self,
        name: &str,
        args: &[Val],
        opts: &Opts,
        context: &rssn::deduction::Context,
    ) -> Result<Val, KernelError> {
        self.call_configured(name, args, opts, Some(context))
    }

    fn call_configured(
        &self,
        name: &str,
        args: &[Val],
        opts: &Opts,
        context: Option<&rssn::deduction::Context>,
    ) -> Result<Val, KernelError> {
        // The name-based ABI is the manifest's `dynamic_call` feature; a build
        // without it can only run pinned keys, and says so with a named
        // capability instead of an obscure failure inside the kernel.
        let registry = crate::registry::registry();
        registry.capabilities.require("core.dynamic_call")?;
        if let Some(entry) = registry.op(name) {
            registry.capabilities.require_op(entry)?;
        }
        let converted = self.convert(name, args)?;
        let mut ctx = CallCtx::new();
        if let Some(context) = context {
            ctx = ctx.with_deduction(context);
        }
        for (name, value) in &opts.bindings {
            ctx = ctx.bind(name, *value);
        }
        if let Some(tolerance) = opts.numeric {
            ctx = ctx.numeric(tolerance);
        }
        let value = self
            .session
            .call_value(name, &converted, &ctx)
            .map_err(|error| self.call_error(name, None, &converted, &ctx, &error))?;
        self.decode_call(name, &value)
    }

    /// Calls the dynamic ABI while preserving explicit input and output witnesses.
    ///
    /// # Errors
    ///
    /// Returns a bridge error if the operator is unavailable, the arguments
    /// or dimension witnesses fail validation, or the kernel call fails.
    pub fn call_with_witnesses(
        &self,
        name: &str,
        args: &[Val],
        witnesses: &[crate::witness::DimensionWitness],
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        self.call_with_witnesses_inner(name, ArgumentSlice::Neutral(args), witnesses)
    }

    /// Calls the dynamic ABI with checked, optionally borrowed native inputs
    /// while preserving explicit input and output witnesses.
    ///
    /// # Errors
    ///
    /// Reports the same capability, witness, conversion, and kernel errors as
    /// [`Self::call_with_witnesses`].
    pub fn call_with_native_arguments(
        &self,
        name: &str,
        args: &[NativeArgument<'_>],
        witnesses: &[crate::witness::DimensionWitness],
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        self.call_with_witnesses_inner(name, ArgumentSlice::Native(args), witnesses)
    }

    #[allow(
        clippy::single_call_fn,
        reason = "shared dynamic conversion path for both neutral Val and native dense buffers"
    )]
    fn convert_native_argument(
        &self,
        name: &str,
        arg: &NativeArgument<'_>,
    ) -> Result<Value, KernelError> {
        match &arg.0 {
            | NativeArgumentData::Value(value) => self.one(name, value),
            | NativeArgumentData::DenseFloat { shape, data } => {
                Ok(Value::Tensor(TensorValue {
                    shape: shape.to_vec(),
                    elem: TypeExpr::Float,
                    data: data.iter().copied().map(Value::Float).collect(),
                }))
            },
            | NativeArgumentData::DenseBool { shape, data } => {
                Ok(Value::Tensor(TensorValue {
                    shape: shape.to_vec(),
                    elem: TypeExpr::Bool,
                    data: data.iter().copied().map(Value::Bool).collect(),
                }))
            },
        }
    }

    fn convert_slice_into(
        &self,
        name: &str,
        args: ArgumentSlice<'_, '_>,
        out: &mut Vec<Value>,
    ) -> Result<(), KernelError> {
        out.clear();
        out.reserve(args.len());
        match args {
            | ArgumentSlice::Neutral(vals) => {
                for val in vals {
                    out.push(self.one(name, val)?);
                }
            },
            | ArgumentSlice::Native(native_args) => {
                for arg in native_args {
                    out.push(self.convert_native_argument(name, arg)?);
                }
            },
        }
        Ok(())
    }

    #[allow(
        clippy::too_many_lines,
        reason = "Keeps witness validation, plugin lookup and dispatch in call order"
    )]
    fn call_with_witnesses_inner(
        &self,
        name: &str,
        args: ArgumentSlice<'_, '_>,
        witnesses: &[crate::witness::DimensionWitness],
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        if args.len() != witnesses.len() {
            return Err(KernelError::new(
                "E0899",
                "kernel argument witness count differs from argument count",
            ));
        }
        let registry = crate::registry::registry();
        registry.capabilities.require("core.dynamic_call")?;
        let Some(entry) = registry.op(name) else {
            // The process registry is the startup manifest. An operator a
            // plugin registered in *this session* afterwards (§13.5.2) is
            // still callable by name; it carries no dimension witness.
            if self.session.manifest().ops.iter().any(|op| op.name == name) {
                let mut converted = ValueScratchGuard::with_capacity(args.len());
                self.convert_slice_into(name, args, &mut converted.0)?;
                let value = self
                    .session
                    .call_value(name, &converted.0, &CallCtx::new())
                    .map_err(|error| from_op_error(&error).at_operator(name))?;
                return Ok((
                    Val::from_rssn(&value, self.id)?,
                    crate::witness::DimensionWitness::Unknown,
                ));
            }
            return Err(KernelError::new(
                "E1003",
                format!("rssn has no operator `{name}`"),
            ));
        };
        registry.capabilities.require_op(entry)?;
        let mut converted = ValueScratchGuard::with_capacity(args.len());
        self.convert_slice_into(name, args, &mut converted.0)?;
        if entry.source.is_exact()
            && let [signature] = entry.signatures.as_slice()
        {
            for (index, (value, witness)) in converted.0.iter_mut().zip(witnesses).enumerate() {
                if let Some(param) = signature
                    .params
                    .get(index)
                    .or_else(|| signature.variadic.as_ref().map(|(_, _, ty)| ty))
                {
                    fn known(
                        sig: &crate::SigType,
                        witness: &crate::witness::DimensionWitness,
                    ) -> bool {
                        use crate::witness::DimensionWitness as W;
                        match (sig, witness) {
                            | (
                                crate::SigType::Dim(_, _)
                                | crate::SigType::Int
                                | crate::SigType::Real
                                | crate::SigType::Float
                                | crate::SigType::Complex,
                                W::Scalar(d),
                            ) => d.is_concrete(),
                            | (
                                crate::SigType::Tensor { elem, .. }
                                | crate::SigType::Sparse { elem, .. },
                                W::Tensor {
                                    dimension: Some(d), ..
                                },
                            ) if matches!(
                                elem.as_ref(),
                                crate::SigType::Dim(_, _)
                                    | crate::SigType::Int
                                    | crate::SigType::Real
                                    | crate::SigType::Float
                                    | crate::SigType::Complex
                            ) =>
                            {
                                d.is_concrete()
                            },
                            | (
                                crate::SigType::Tensor { elem, .. }
                                | crate::SigType::Sparse { elem, .. },
                                W::Tensor {
                                    element, elements, ..
                                },
                            ) => {
                                if elements.is_empty() {
                                    element.as_deref().is_some_and(|w| known(elem, w))
                                } else {
                                    elements.iter().all(|w| known(elem, w))
                                }
                            },
                            | (crate::SigType::Variant(cases), W::Variant { tag, fields })
                                if crate::registry::option_payload(cases).is_some() =>
                            {
                                cases.iter().find(|(name, _)| name == tag).is_some_and(
                                    |(_, schema)| {
                                        schema.len() == fields.len()
                                            && schema
                                                .iter()
                                                .zip(fields)
                                                .all(|(sig, proof)| known(sig, proof))
                                    },
                                )
                            },
                            | (crate::SigType::Variant(cases), W::OptionSchema(proof)) => {
                                crate::registry::option_payload(cases)
                                    .is_some_and(|payload| known(payload, proof))
                            },
                            | (crate::SigType::Record(fields), W::Record(values)) => {
                                fields.iter().all(|(name, ty)| {
                                    values
                                        .iter()
                                        .find(|(n, _)| n == name)
                                        .is_some_and(|(_, w)| known(ty, w))
                                })
                            },
                            | (
                                crate::SigType::Tensor { .. }
                                | crate::SigType::Sparse { .. }
                                | crate::SigType::Record(_)
                                | crate::SigType::Dim(_, _)
                                | crate::SigType::Int
                                | crate::SigType::Real
                                | crate::SigType::Float
                                | crate::SigType::Complex,
                                _,
                            ) => false,
                            | _ => true,
                        }
                    }
                    // Graph-backed signatures consume symbolic handles directly.
                    // Aevia supplies a scalar witness even when a Real is symbolic.
                    // The graph can consume the term as-is only for a unitless witness.
                    if !entry.is_value_native()
                        && matches!(witness, crate::witness::DimensionWitness::Scalar(d) if d.is_one())
                        && matches!(
                            (&*value, param),
                            (Value::Term(_), crate::SigType::Dyn)
                                | (
                                    Value::Symbol(_),
                                    crate::SigType::Dyn | crate::SigType::Symbol
                                )
                        )
                    {
                        continue;
                    }
                    if let crate::SigType::Tensor { elem, .. } = param
                        && let crate::SigType::Opaque(kind) = elem.as_ref()
                        && kind.starts_with("rssn/native/")
                    {
                        attach_erased_empty_handle_schema(value, witness, kind);
                        if !backend_scalar_handle_tensor(value, param) {
                            return Err(KernelError::new(
                                "E1003",
                                "native handle tensor has invalid shape, schema or handle cells",
                            ));
                        }
                    } else if matches!(param, crate::SigType::Tensor { elem, .. }
                        if matches!(elem.as_ref(), crate::SigType::Str | crate::SigType::Bool))
                    {
                        // Empty conversion initially has no element representation;
                        // restore only independently witnessed String/Bool metadata.
                        crate::witness::attach(value, witness, param)?;
                        if !closed_nonmetric_tensor(value, param) {
                            return Err(KernelError::new(
                                "E1003",
                                "String/Bool tensor has invalid shape, element schema or actual cells",
                            ));
                        }
                    } else if !known(param, witness)
                        // There are no leaf unit claims in an empty Value
                        // tensor. Nonempty erased tensors retain the ordinary
                        // witness checks; attachment and the native decoder
                        // still validate shape and rank in the empty case.
                        && !matches!((&*value, param),
                            (Value::Tensor(t), crate::SigType::Tensor { elem, .. })
                            if t.data.is_empty() && matches!(elem.as_ref(), crate::SigType::Dyn))
                    {
                        return Err(KernelError::capability("dim.dynamic_input_witness"));
                    }
                    crate::witness::attach(value, witness, param)?;
                }
            }
        } else {
            fn dimensionless(w: &crate::witness::DimensionWitness) -> bool {
                use crate::witness::DimensionWitness as W;
                match w {
                    | W::Unknown => true,
                    | W::Scalar(d) => d.is_one(),
                    | W::Tensor {
                        dimension,
                        element,
                        elements,
                        ..
                    } => {
                        dimension.as_ref().is_none_or(aevia_dim::Dim::is_one)
                            && element.as_ref().is_none_or(|w| dimensionless(w))
                            && elements.iter().all(dimensionless)
                    },
                    | W::Record(fields) => fields.iter().all(|(_, w)| dimensionless(w)),
                    | W::OptionSchema(payload) => dimensionless(payload),
                    | W::Variant { fields, .. } => fields.iter().all(dimensionless),
                }
            }
            if !witnesses.iter().all(dimensionless) {
                if entry.dim_rule == Some(DimRuleInfo::Dimensionless)
                    && let Some((index, dimension)) =
                        witnesses.iter().enumerate().find_map(|(index, witness)| {
                            measured_dimension(witness).map(|d| (index, d))
                        })
                {
                    return Err(KernelError::of(
                        "E0401",
                        crate::error::Failure::Type,
                        format!(
                            "argument {} must be dimensionless, got {dimension}",
                            index.saturating_add(1)
                        ),
                    )
                    .at_operator(name));
                }
                return Err(KernelError::capability("dim.dynamic_input_witness"));
            }
        }
        let ctx = witnessed_call_context(entry);
        let raw = self
            .session
            .call_value(name, &converted.0, &ctx)
            .map_err(|error| self.call_error(name, None, &converted.0, &ctx, &error))?;
        self.refuse_declined(name, &raw)?;
        if let Some(record) = self.structured_term_result(name, &raw, Some(witnesses))? {
            return Ok(record);
        }
        let trusted = (entry.source.is_exact() && entry.is_value_native())
            || result_is_dimensionless(entry, witnesses);
        let mut witness = result_witness(entry, witnesses, &raw, trusted);
        let mut value = Val::from_rssn(&raw, self.id)?;
        // A graph-backed operator answers `[[1, 1, 2], [2]]` as a `list` term.
        // For a result already known to be dimensionless, read the term back
        // into a tensor (nested when the rows differ in length) so that
        // `from_value<Tensor<..>>` can decode it. Anything else stays a term.
        if trusted
            && let Val::Term(sym) = &value
            && let Some((lifted, lifted_witness)) = self.lift_list(*sym, false)
        {
            value = lifted;
            witness = lifted_witness;
        }
        Ok((value, witness))
    }

    fn decode_call(
        &self,
        name: &str,
        raw: &Value,
    ) -> Result<Val, KernelError> {
        if let Some((value, _)) = self.structured_term_result(name, raw, None)? {
            return Ok(value);
        }
        Val::from_rssn(raw, self.id)
    }

    /// Keep pinned keys and dynamic calls on the same structural schema.
    fn structured_term_result(
        &self,
        name: &str,
        raw: &Value,
        witnesses: Option<&[crate::witness::DimensionWitness]>,
    ) -> Result<Option<(Val, crate::witness::DimensionWitness)>, KernelError> {
        match name {
            | "graph_canonical_form" | "graph_canonical_labeling" => {
                self.canonical_graph_record(raw)
            },
            | "rur" => self.rational_univariate_record(raw),
            | "eigenvals" => {
                // A real matrix can have non-real roots. Keep each root in
                // the originating session without claiming a scalar type.
                let term = self
                    .session
                    .term_of(raw)
                    .map_err(|err| from_op_error(&err))?;
                let (head, roots) = self.structure(Sym::new(self.id.0, term.id()))?;
                if head != "list" {
                    return Err(KernelError::new("E0809", "expected a list of eigenvalues")
                        .at_operator(name));
                }
                Ok(Self::term_vector(roots))
            },
            | "exp_map" | "lie_bracket" | "lorenz"
                if witnesses.is_some_and(|inputs| inputs.iter().all(scalar_or_tensor_one)) =>
            {
                let Val::Term(sym) = Val::from_rssn(raw, self.id)? else {
                    return Ok(None);
                };
                return Ok(self.lift_list(sym, true));
            },
            | _ => return Ok(None),
        }
        .map(Some)
        .map_err(|error| error.at_operator(name))
    }

    fn term_vector(entries: Vec<Sym>) -> (Val, crate::witness::DimensionWitness) {
        use crate::witness::DimensionWitness as W;
        (
            Val::Tensor {
                shape: vec![entries.len()],
                data: entries.into_iter().map(Val::Term).collect(),
            },
            W::Tensor {
                dimension: None,
                element: Some(Box::new(W::Unknown)),
                element_repr: None,
                elements: Vec::new(),
            },
        )
    }

    /// The four RUR components are symbolic terms. Keep their session
    /// identity and the kernel's fresh indeterminate across every field.
    fn rational_univariate_record(
        &self,
        raw: &Value,
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        use crate::witness::DimensionWitness as W;
        let malformed = || {
            KernelError::new(
                "E0809",
                "expected a rational univariate representation with a coordinate list",
            )
        };
        let term = self
            .session
            .term_of(raw)
            .map_err(|err| from_op_error(&err))?;
        let (op, children) = self.structure(Sym::new(self.id.0, term.id()))?;
        let [polynomial, derivative, coordinates, separator] = children.as_slice() else {
            return Err(malformed());
        };
        let (head, entries) = self.structure(*coordinates)?;
        if op != "list" || head != "list" {
            return Err(malformed());
        }
        let (numerators, proof) = Self::term_vector(entries);
        let fields = vec![
            ("polynomial".to_owned(), Val::Term(*polynomial)),
            ("derivative".to_owned(), Val::Term(*derivative)),
            ("numerators".to_owned(), numerators),
            ("separator".to_owned(), Val::Term(*separator)),
        ];
        let proofs = vec![
            ("polynomial".to_owned(), W::Unknown),
            ("derivative".to_owned(), W::Unknown),
            ("numerators".to_owned(), proof),
            ("separator".to_owned(), W::Unknown),
        ];
        Ok((Val::Record(fields), W::Record(proofs)))
    }

    /// The graph API returns a heterogeneous list of a permutation and
    /// a matrix. Preserve both ranks even for a graph with no vertices.
    fn canonical_graph_record(
        &self,
        raw: &Value,
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        use crate::witness::DimensionWitness as W;
        let malformed = || {
            KernelError::new(
                "E0809",
                "expected a canonical vertex order and square integer adjacency matrix",
            )
        };
        let term = self
            .session
            .term_of(raw)
            .map_err(|err| from_op_error(&err))?;
        let (op, children) = self.structure(Sym::new(self.id.0, term.id()))?;
        let [order, adjacency] = children.as_slice() else {
            return Err(malformed());
        };
        if op != "list" {
            return Err(malformed());
        }
        let (head, vertices) = self.structure(*order)?;
        if head != "list" {
            return Err(malformed());
        }
        let n = vertices.len();
        let mut fields = Vec::new();
        let mut proofs = Vec::new();
        let one = aevia_dim::Dim::one();
        for (name, child, expected) in [
            ("order", *order, vec![n]),
            ("adjacency", *adjacency, vec![n, n]),
        ] {
            let item = if n == 0 {
                let (head, elements) = self.structure(child)?;
                if head != "list" || !elements.is_empty() {
                    return Err(malformed());
                }
                Val::Tensor {
                    shape: expected,
                    data: Vec::new(),
                }
            } else {
                let (item, _) = self.lift_list(child, false).ok_or_else(malformed)?;
                if !matches!(&item, Val::Tensor { shape, data } if *shape == expected && data.iter().all(|v| matches!(v, Val::Num(Num::Int(_)))))
                {
                    return Err(malformed());
                }
                item
            };
            fields.push((name.to_owned(), item));
            proofs.push((
                name.to_owned(),
                W::Tensor {
                    dimension: Some(one.clone()),
                    element: Some(Box::new(W::Scalar(one.clone()))),
                    element_repr: Some(crate::SigType::Int),
                    elements: Vec::new(),
                },
            ));
        }
        Ok((Val::Record(fields), W::Record(proofs)))
    }

    /// Reads a `list(...)` term of numbers (or of such lists) as a tensor.
    ///
    /// Rows of equal shape merge into one higher-rank tensor; unequal rows
    /// stay a tensor of tensors. Returns `None` for anything that is not a
    /// well-formed, non-empty numeric list, in which case the caller keeps
    /// the term. The witness claims dimension 1: the caller must only use this
    /// where the operator's rule already made the result dimensionless.
    /// Symbolic leaves also require a reviewed real tensor contract and
    /// dimensionless evidence for every argument.
    fn lift_list(
        &self,
        sym: Sym,
        symbolic: bool,
    ) -> Option<(Val, crate::witness::DimensionWitness)> {
        use crate::witness::DimensionWitness as W;
        let (op, children) = self.structure(sym).ok()?;
        if op != "list" || children.is_empty() {
            return None;
        }
        let one = aevia_dim::Dim::one();
        let mut items: Vec<(Val, W)> = Vec::with_capacity(children.len());
        for child in children {
            let item = match self.structure(child) {
                | Ok((child_op, _)) if child_op == "list" => self.lift_list(child, symbolic)?,
                | _ => {
                    match self.value_of(child).ok()? {
                        | value @ Val::Num(_) => (value, W::Scalar(one.clone())),
                        | value @ (Val::Term(_) | Val::Symbol(_)) if symbolic => {
                            (value, W::Scalar(one.clone()))
                        },
                        | _ => return None,
                    }
                },
            };
            items.push(item);
        }
        let repr = |value: &Val| {
            match value {
                | Val::Num(Num::Int(_)) | Val::Symbol(_) | Val::Term(_) if symbolic => {
                    Some(crate::SigType::Real)
                },
                | Val::Num(Num::Int(_)) => Some(crate::SigType::Int),
                | Val::Num(Num::Rat(_)) => Some(crate::SigType::Real),
                | Val::Num(Num::Float(_)) => Some(crate::SigType::Float),
                | _ => None,
            }
        };
        if items.iter().all(|(value, _)| repr(value).is_some()) {
            // Mixed Int/Rat leaves are Real; Float never mixes with exact.
            let mut element_repr = crate::SigType::Int;
            for (value, _) in &items {
                match repr(value)? {
                    | crate::SigType::Real if element_repr == crate::SigType::Int => {
                        element_repr = crate::SigType::Real;
                    },
                    | crate::SigType::Float if element_repr == crate::SigType::Int => {
                        element_repr = crate::SigType::Float;
                    },
                    | crate::SigType::Int | crate::SigType::Real | crate::SigType::Float => {},
                    | _ => return None,
                }
            }
            let data: Vec<Val> = items.into_iter().map(|(value, _)| value).collect();
            return Some((
                Val::Tensor {
                    shape: vec![data.len()],
                    data,
                },
                W::Tensor {
                    dimension: Some(one.clone()),
                    element: Some(Box::new(W::Scalar(one))),
                    element_repr: Some(element_repr),
                    elements: Vec::new(),
                },
            ));
        }
        let n = items.len();
        if let Some(((Val::Tensor { shape: first, .. }, witness), rest)) = items.split_first()
            && rest.iter().all(|(value, proof)| {
                matches!(value, Val::Tensor { shape, .. } if shape == first) && proof == witness
            })
        {
            let mut shape = vec![n];
            shape.extend(first);
            let witness = witness.clone();
            let mut data = Vec::new();
            for (value, _) in items {
                if let Val::Tensor { data: inner, .. } = value {
                    data.extend(inner);
                }
            }
            return Some((Val::Tensor { shape, data }, witness));
        }
        // Parts of unlike kind (tensors and a number, as in the `list(core,
        // factors, error)` of a decomposition) stay a rank-1 value with one
        // witness per part: no Aevia tensor type holds them, so
        // `from_value<Tensor<1, Value>>` hands each part out as a handle and
        // `from_value<T>` decodes it.
        let witnesses: Vec<W> = items.iter().map(|(_, w)| w.clone()).collect();
        let data: Vec<Val> = items.into_iter().map(|(value, _)| value).collect();
        Some((
            Val::Tensor { shape: vec![n], data },
            W::Tensor {
                dimension: None,
                element: None,
                element_repr: None,
                elements: witnesses,
            },
        ))
    }

    /// Calls exactly the overload `key` names.
    ///
    /// This is the execution entry point of pinned calls: the key was chosen
    /// statically (or once, by [`Kernel::resolve`]) and is executed as it
    /// stands. Nothing here looks for a better match, and no error path falls
    /// back to [`Kernel::call`].
    ///
    /// # Errors
    ///
    /// `E1003` when the key does not name a live overload, plus whatever the
    /// kernel reports; every error names the operator and keeps the kernel's
    /// own `OpError` in [`KernelError::cause`].
    pub fn call_key(
        &self,
        key: &OpKey,
        args: &[Val],
    ) -> Result<Val, KernelError> {
        self.call_key_inner(key, args, &CallCtx::new(), Session::call_key)
    }

    /// Calls the pinned overload with argument diagnostics for source callers.
    ///
    /// # Errors
    /// Reports capability, conversion, stale-key, argument and evaluator errors.
    pub fn call_key_diagnosed(
        &self,
        key: &OpKey,
        args: &[Val],
    ) -> Result<Val, KernelError> {
        self.call_key_inner(key, args, &CallCtx::new(), Session::call_key_diagnosed)
    }

    /// Call a pinned overload without discarding the active exact-real scope.
    ///
    /// # Errors
    /// Reports a stale key, invalid premises, argument, or evaluator failure.
    pub fn call_key_under(
        &self,
        key: &OpKey,
        args: &[Val],
        context: &rssn::deduction::Context,
    ) -> Result<Val, KernelError> {
        self.call_key_inner(
            key,
            args,
            &CallCtx::new().with_deduction(context),
            Session::call_key_diagnosed,
        )
    }

    fn call_key_inner(
        &self,
        key: &OpKey,
        args: &[Val],
        ctx: &CallCtx<'_>,
        call: KeyedSessionCall,
    ) -> Result<Val, KernelError> {
        let registry = crate::registry::registry();
        if let Some(entry) = registry.op(&key.name) {
            registry.capabilities.require_op(entry)?;
        }
        let converted = self.convert(&key.name, args)?;
        let value = call(&self.session, key, &converted, ctx)
            .map_err(|error| self.call_error(&key.name, Some(key), &converted, ctx, &error))?;
        self.refuse_declined(&key.name, &value)?;
        self.decode_call(&key.name, &value)
    }

    // A numeric refusal can also arrive as a hard domain error, before
    // refuse_declined receives a term. Recover its structured argument.
    fn call_error(
        &self,
        name: &str,
        key: Option<&OpKey>,
        args: &[Value],
        ctx: &CallCtx<'_>,
        error: &OpError,
    ) -> KernelError {
        if matches!(
            error,
            OpError::Domain(_) | OpError::NotNumeric(_) | OpError::NotReduced(_)
        ) && let Some(diag) = self.session.explain_call_error(name, args, ctx, key)
            && diag.kind != rssn::kernel::DiagKind::Symbolic
        {
            return KernelError::from_diag(diag.in_op(name));
        }
        from_op_error(error).at_operator(name)
    }

    /// Turns a call the operator declined into the kernel's reason.
    ///
    /// An operator whose evaluator rejects its arguments leaves the call as an
    /// unreduced term headed by its own name. That is the right answer for a
    /// rewrite system and the wrong one for a caller who has been promised a
    /// number, so a result that is exactly the call is explained with
    /// `Session::explain` and refused with the finding (`rssn.diag.<kind>`,
    /// the argument at fault, the message). A symbolic argument is not a
    /// refusal: the call stays as the answer. Any other term, a heavy operator
    /// that recorded no reason included, is returned as before.
    fn refuse_declined(
        &self,
        name: &str,
        raw: &Value,
    ) -> Result<(), KernelError> {
        let Value::Term(handle) = raw else {
            return Ok(());
        };
        let term = self.term(Sym::new(self.id.0, handle.node))?;
        if &*term.op_name() != name {
            return Ok(());
        }
        match self.session.explain(term) {
            | Some(diag) if diag.kind != rssn::kernel::DiagKind::Symbolic => {
                Err(KernelError::from_diag(diag.in_op(name)))
            },
            | _ => Ok(()),
        }
    }

    /// Calls a value-native overload while carrying explicit argument and result
    /// dimension witnesses across the kernel ABI.
    ///
    /// # Errors
    /// Reports an unknown key, malformed witness list, conversion failure, or
    /// the kernel's error without replacing it with another overload.
    pub fn call_key_with_witnesses(
        &self,
        key: &OpKey,
        args: &[Val],
        witnesses: &[crate::witness::DimensionWitness],
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        self.call_key_attaching_witnesses(
            key,
            ArgumentSlice::Neutral(args),
            witnesses,
            Session::call_key,
        )
    }

    /// Calls the pinned native overload with checked, optionally borrowed input.
    ///
    /// # Errors
    ///
    /// Reports the same capability, overload, conversion and witness errors as
    /// [`Self::call_key_with_witnesses`].
    pub fn call_key_with_native_arguments(
        &self,
        key: &OpKey,
        args: &[NativeArgument<'_>],
        witnesses: &[crate::witness::DimensionWitness],
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        self.call_key_attaching_witnesses(
            key,
            ArgumentSlice::Native(args),
            witnesses,
            Session::call_key,
        )
    }

    /// Calls the pinned native overload with source-level argument diagnostics.
    ///
    /// # Errors
    /// Reports capability, witness, stale-key, argument and evaluator errors.
    pub fn call_key_with_native_arguments_diagnosed(
        &self,
        key: &OpKey,
        args: &[NativeArgument<'_>],
        witnesses: &[crate::witness::DimensionWitness],
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        self.call_key_attaching_witnesses(
            key,
            ArgumentSlice::Native(args),
            witnesses,
            Session::call_key_diagnosed,
        )
    }

    fn call_key_attaching_witnesses(
        &self,
        key: &OpKey,
        args: ArgumentSlice<'_, '_>,
        witnesses: &[crate::witness::DimensionWitness],
        call: KeyedSessionCall,
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        if args.len() != witnesses.len() {
            return Err(KernelError::new(
                "E0899",
                "kernel argument witness count differs from argument count",
            ));
        }
        let entry = crate::registry::registry().op(&key.name).ok_or_else(|| {
            KernelError::new("E1003", format!("rssn has no operator `{}`", key.name))
        })?;
        crate::registry::registry().capabilities.require_op(entry)?;
        let index = entry
            .key_index(key)
            .ok_or_else(|| KernelError::new("E1005", "kernel overload key is not registered"))?;
        let signature = entry
            .signatures
            .get(index)
            .ok_or_else(|| KernelError::new("E0899", "kernel signature is missing"))?;
        let mut converted = ValueScratchGuard::with_capacity(args.len());
        self.convert_slice_into(&key.name, args, &mut converted.0)?;
        for (index, (value, witness)) in converted.0.iter_mut().zip(witnesses).enumerate() {
            if let Some(param) = signature
                .params
                .get(index)
                .or_else(|| signature.variadic.as_ref().map(|(_, _, ty)| ty))
            {
                crate::witness::attach(value, witness, param)?;
            }
        }
        let ctx = witnessed_call_context(entry);
        let raw = call(&self.session, key, &converted.0, &ctx)
            .map_err(|error| self.call_error(&key.name, Some(key), &converted.0, &ctx, &error))?;
        self.refuse_declined(&key.name, &raw)?;
        if let Some(record) = self.structured_term_result(&key.name, &raw, Some(witnesses))? {
            return Ok(record);
        }
        let witness = result_witness(entry, witnesses, &raw, entry.source.is_exact());
        Ok((Val::from_rssn(&raw, self.id)?, witness))
    }

    /// Calls a higher-order operator with **no host callbacks**.
    ///
    /// This convenience method supplies an empty callback list and therefore
    /// follows the ordinary dynamic path. For non-empty callbacks use
    /// [`Kernel::call_ho_scoped`], which registers immutable signatures and
    /// passes thread-safe handles for the duration of the call.
    ///
    /// # Errors
    ///
    /// `E1001("core.dynamic_call")` when the build has no name-based ABI, plus
    /// whatever the kernel reports.
    pub fn call_ho(
        &self,
        name: &str,
        args: &[Val],
    ) -> Result<Val, KernelError> {
        let registry = crate::registry::registry();
        registry.capabilities.require("core.dynamic_call")?;
        if let Some(entry) = registry.op(name) {
            registry.capabilities.require_op(entry)?;
        }
        let converted = self.convert(name, args)?;
        let value = self
            .session
            .call_ho(name, &converted, &[], &CallCtx::new())
            .map_err(|error| from_op_error(&error).at_operator(name))?;
        Val::from_rssn(&value, self.id)
    }

    /// Calls a higher-order operator with explicitly scoped callbacks and
    /// physical input/output witnesses. Callback registrations live only for
    /// this call and each bank entry snapshots its concrete signature. Values
    /// and callbacks each follow the order of their slots in the manifest.
    ///
    /// # Errors
    ///
    /// Returns a bridge error if the operator, callback signatures, inputs or
    /// witnesses fail validation, or the callback or kernel operation fails.
    pub fn call_ho_scoped(
        &self,
        name: &str,
        args: &[Val],
        witnesses: &[crate::witness::DimensionWitness],
        callbacks: &[Arc<dyn BridgeCallback>],
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        self.call_ho_scoped_inner(
            name,
            None,
            ArgumentSlice::Neutral(args),
            witnesses,
            callbacks,
        )
    }

    /// Calls a higher-order operator with explicitly scoped callbacks,
    /// physical input/output witnesses, and optionally borrowed native buffers.
    ///
    /// # Errors
    ///
    /// Reports the same capability, witness, callback, and kernel errors as
    /// [`Self::call_ho_scoped`].
    pub fn call_ho_scoped_native(
        &self,
        name: &str,
        args: &[NativeArgument<'_>],
        witnesses: &[crate::witness::DimensionWitness],
        callbacks: &[Arc<dyn BridgeCallback>],
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        self.call_ho_scoped_inner(
            name,
            None,
            ArgumentSlice::Native(args),
            witnesses,
            callbacks,
        )
    }

    /// Calls exactly the manifest-pinned higher-order overload with scoped callbacks.
    ///
    /// # Errors
    /// Returns a stale-key, witness, callback, or kernel execution error.
    pub fn call_ho_scoped_key(
        &self,
        key: &OpKey,
        args: &[Val],
        witnesses: &[crate::witness::DimensionWitness],
        callbacks: &[Arc<dyn BridgeCallback>],
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        self.call_ho_scoped_inner(
            &key.name,
            Some((key, Session::call_key)),
            ArgumentSlice::Neutral(args),
            witnesses,
            callbacks,
        )
    }

    /// Calls exactly the manifest-pinned higher-order overload with scoped
    /// callbacks and optionally borrowed native buffers.
    ///
    /// # Errors
    ///
    /// Reports the same stale-key, witness, callback, or kernel execution errors
    /// as [`Self::call_ho_scoped_key`].
    pub fn call_ho_scoped_key_native(
        &self,
        key: &OpKey,
        args: &[NativeArgument<'_>],
        witnesses: &[crate::witness::DimensionWitness],
        callbacks: &[Arc<dyn BridgeCallback>],
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        self.call_ho_scoped_inner(
            &key.name,
            Some((key, Session::call_key)),
            ArgumentSlice::Native(args),
            witnesses,
            callbacks,
        )
    }

    /// Calls the exact higher-order key with source-level argument diagnostics.
    ///
    /// # Errors
    /// Reports stale-key, witness, callback, argument and evaluator errors.
    pub fn call_ho_scoped_key_native_diagnosed(
        &self,
        key: &OpKey,
        args: &[NativeArgument<'_>],
        witnesses: &[crate::witness::DimensionWitness],
        callbacks: &[Arc<dyn BridgeCallback>],
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        self.call_ho_scoped_inner(
            &key.name,
            Some((key, Session::call_key_diagnosed)),
            ArgumentSlice::Native(args),
            witnesses,
            callbacks,
        )
    }

    #[allow(
        clippy::too_many_lines,
        reason = "keeps higher-order callback registration, argument validation, and kernel invocation in call order"
    )]
    fn call_ho_scoped_inner(
        &self,
        name: &str,
        key: Option<(&OpKey, KeyedSessionCall)>,
        args: ArgumentSlice<'_, '_>,
        witnesses: &[crate::witness::DimensionWitness],
        callbacks: &[Arc<dyn BridgeCallback>],
    ) -> Result<(Val, crate::witness::DimensionWitness), KernelError> {
        if args.len() != witnesses.len() {
            return Err(KernelError::new(
                "E0899",
                "kernel argument witness count differs from argument count",
            ));
        }
        let registry = crate::registry::registry();
        registry.capabilities.require("core.dynamic_call")?;
        let entry = registry
            .op(name)
            .ok_or_else(|| KernelError::new("E1003", format!("rssn has no operator `{name}`")))?;
        if !entry.higher_order || !entry.source.is_exact() {
            return Err(KernelError::capability("core.callback.signature"));
        }
        let [signature] = entry.signatures.as_slice() else {
            return Err(KernelError::capability("core.callback.signature"));
        };
        if let Some((key, _)) = key
            && entry.key_index(key) != Some(0)
        {
            return Err(KernelError::new(
                "E1005",
                "kernel callback overload key is not registered",
            ));
        }
        let ordinary = signature
            .params
            .iter()
            .filter(|param| !matches!(param, crate::SigType::Func(..)));
        let ordinary_count = ordinary.clone().count();
        if ordinary_count != args.len()
            || signature.params.len().saturating_sub(ordinary_count) != callbacks.len()
        {
            return Err(KernelError::new(
                "E1003",
                "ordinary argument or callback count disagrees with the kernel signature",
            )
            .at_operator(name));
        }
        match args {
            | ArgumentSlice::Neutral(vals) => {
                for ((value, witness), param) in vals.iter().zip(witnesses).zip(ordinary.clone()) {
                    validate_ordinary_callback_input(value, witness, param)?;
                }
            },
            | ArgumentSlice::Native(native_args) => {
                for ((arg, witness), param) in
                    native_args.iter().zip(witnesses).zip(ordinary.clone())
                {
                    validate_ordinary_callback_arg(arg, witness, param)?;
                }
            },
        }
        let mut converted = ValueScratchGuard::with_capacity(args.len());
        self.convert_slice_into(name, args, &mut converted.0)?;
        for ((value, witness), param) in converted.0.iter_mut().zip(witnesses).zip(ordinary) {
            crate::witness::attach(value, witness, param)?;
        }
        let mut ctx = CallCtx::new();
        let mut handles = Vec::with_capacity(callbacks.len());
        for callback in callbacks {
            let sig = callback.signature();
            if sig.variadic.is_some() {
                return Err(KernelError::capability("core.callback.variadic"));
            }
            if !sig.params.iter().all(supported_callback_schema)
                || !supported_callback_schema(&sig.ret)
            {
                return Err(KernelError::capability("core.callback.signature"));
            }
            let adapter = CallbackAdapter {
                callback: Arc::clone(callback),
                signature: sig,
                session: self.id,
            };
            handles.push(
                ctx.add_callback(Arc::new(adapter))
                    .map_err(|e| from_op_error(&e))?,
            );
        }
        let raw = if handles.is_empty() {
            key.map_or_else(
                || self.session.call_value(name, &converted.0, &ctx),
                |(key, call)| call(&self.session, key, &converted.0, &ctx),
            )
        } else {
            // The kernel's host call_ho API appends handles. Use the exact
            // manifest positions here so leading and interleaved callbacks work.
            let mut values = converted.0.drain(..);
            let mut handles = handles.into_iter();
            let mut combined = ValueScratchGuard::with_capacity(signature.params.len());
            for param in &signature.params {
                let next = if matches!(param, crate::SigType::Func(..)) {
                    handles.next().map(Value::Function)
                } else {
                    values.next()
                };
                let item = next.ok_or_else(|| {
                    KernelError::new("E0899", "missing validated kernel argument")
                })?;
                combined.0.push(item);
            }
            key.map_or_else(
                || self.session.call_value(name, &combined.0, &ctx),
                |(key, call)| call(&self.session, key, &combined.0, &ctx),
            )
        }
        .map_err(|e| from_op_error(&e).at_operator(name))?;
        let witness = crate::witness::extract(&raw, true);
        Ok((Val::from_rssn(&raw, self.id)?, witness))
    }

    /// The solver's structured answer for `equation = 0`, as §8.6's record.
    ///
    /// Both domains use the kernel's structured decoder, including symbolic
    /// lists and the solver's completeness and multiplicity information.
    ///
    /// The answer is a [`Val::Record`] of the five fields, not a bare list of
    /// roots: multiplicities, conditions and completeness cannot be recovered
    /// from a list, and dropping them is what made `s.complete` a constant.
    ///
    /// # Errors
    ///
    /// `E1003` when the equation or the unknown has no term form, plus
    /// whatever the solver reports.
    pub fn solve_structured(
        &self,
        operator: &str,
        equation: &Val,
        variable: &Val,
    ) -> Result<Val, KernelError> {
        let name = match variable {
            | Val::Symbol(name) => Some(name.clone()),
            | _ => None,
        };
        let equation = self.term(self.term_of(equation)?)?;
        let variable = self.term(self.term_of(variable)?)?;
        let mut solutions = match operator {
            | "solve" => self.session.solve_structured(equation, variable),
            | "solve_complex" => self.session.solve_complex_structured(equation, variable),
            | _ => {
                return Err(KernelError::new("E0899", "expected solve or solve_complex")
                    .at_operator(operator));
            },
        }
        .map_err(|error| from_op_error(&error).at_operator(operator))?;
        // Preserve the spelling the runtime can clean of internal suffixes.
        solutions.variable = name;
        if operator == "solve_complex" {
            // The Aevia result tensor has Complex elements even for a real
            // root. Decode each closed algebraic term at this boundary so
            // re(), im() and complex arithmetic can consume every element.
            for root in &mut solutions.roots {
                if matches!(root, Value::Complex(_)) {
                    continue;
                }
                let term = self
                    .session
                    .term_of(root)
                    .map_err(|error| from_op_error(&error).at_operator(operator))?;
                let z = term
                    .eval_complex(&[])
                    .filter(|z| z.is_finite())
                    .ok_or_else(|| {
                        KernelError::new("E0806", "cannot represent a root as a finite Complex")
                            .at_operator(operator)
                    })?;
                *root =
                    Value::Complex(rssn::kernel::value::ComplexValue::Float { re: z.re, im: z.im });
            }
        }
        Val::from_solutions(&solutions, self.id)
    }

    /// Every typed overload of `name`.
    #[must_use]
    pub fn overloads(
        &self,
        name: &str,
    ) -> Vec<(OpKey, Signature)> {
        self.session.overloads(name)
    }

    /// The overload `args` belong to.
    ///
    /// This is `kernel::overload`'s lattice over the converted argument
    /// values: the one place the runtime chooses an overload, and the only
    /// thing the unkeyed path may call. A tie is `E1002` and is never resolved
    /// by a second algorithm.
    ///
    /// # Errors
    ///
    /// `E1002` when several overloads tie, `E1003` when none matches.
    pub fn resolve(
        &self,
        name: &str,
        args: &[Val],
    ) -> Result<OpKey, KernelError> {
        let converted = self.convert(name, args)?;
        self.session
            .resolve_overload(name, &converted)
            .map_err(|error| from_op_error(&error).at_operator(name))
    }

    /// Builds a request and then runs the rewriter on it.
    ///
    /// The heavy operators (`integral`, `limit`, `nsolve`, ...) are not
    /// identities: `call_value` only constructs their node, and the answer
    /// appears when the engine reduces it. This is the path §10.6.1 asks for.
    ///
    /// # Errors
    ///
    /// Maps every kernel failure onto a diagnostic.
    pub fn compute_call(
        &self,
        name: &str,
        args: &[Val],
        opts: &Opts,
    ) -> Result<Computed, KernelError> {
        let built = self.call_opts(name, args, &Opts::symbolic())?;
        let Val::Term(sym) = built else {
            // The operator answered outright; there is nothing to reduce.
            return Ok(Computed {
                val: built,
                numeric: None,
                reduced: true,
                operator_diagnostics: Vec::new(),
            });
        };
        self.compute(sym, opts)
    }

    /// Runs a whole request: rewrite to a closed form, or evaluate numerically.
    ///
    /// # Errors
    ///
    /// Maps every kernel failure onto a diagnostic.
    pub fn compute(
        &self,
        sym: Sym,
        opts: &Opts,
    ) -> Result<Computed, KernelError> {
        self.compute_configured(sym, &opts.config())
    }

    /// Run a request with exact-real premises from the caller's scope.
    ///
    /// # Errors
    /// Maps every kernel failure onto a diagnostic.
    pub fn compute_under(
        &self,
        sym: Sym,
        opts: &Opts,
        context: &rssn::deduction::Context,
    ) -> Result<Computed, KernelError> {
        self.compute_configured(sym, &opts.config().with_deduction(context.clone()))
    }

    /// Run a scoped symbolic request and keep its checked premise slice.
    ///
    /// # Errors
    /// Reports stale handles, inconsistent premises, or kernel failures.
    pub fn compute_under_with_support(
        &self,
        sym: Sym,
        opts: &Opts,
        context: &rssn::deduction::Context,
    ) -> Result<(Computed, Option<rssn::graph::EqualitySupport>), KernelError> {
        let term = self.term(sym)?;
        let scoped = self
            .session
            .compute_with_support(term, &opts.config().with_deduction(context.clone()))
            .map_err(|error| from_compute_error(&error).at_operator("compute"))?;
        let computed = self.pack_answer(&scoped.answer)?;
        Ok((computed, scoped.support))
    }

    /// Read the total exact-real sublanguage of a typed scalar kernel term.
    #[must_use]
    pub fn exact_real_form(
        &self,
        sym: Sym,
    ) -> Option<rssn::deduction::RealForm> {
        let term = self.term(sym).ok()?;
        self.session.exact_real_form(term, |_| true)
    }

    /// Recover the proof judgment carried by a symbolic condition handle.
    #[must_use]
    pub fn exact_predicate(
        &self,
        sym: Sym,
    ) -> Option<rssn::deduction::Predicate> {
        let term = self.term(sym).ok()?;
        self.session.exact_predicate(term, |_| true)
    }

    /// Interpret a condition at finite binary64 bindings in the exact-real model.
    #[must_use]
    pub fn eval_exact_predicate(
        &self,
        sym: Sym,
        bindings: &[(&str, f64)],
    ) -> Option<bool> {
        self.term(sym).ok()?.eval_exact_predicate(bindings)
    }

    /// Explain why the fixed-interval derivative rule applies or which
    /// premises it needs. The original symbolic request is retained.
    /// # Errors
    /// Reports stale handles, inconsistent premises, or kernel failures.
    pub fn explain_integral_interchange(
        &self,
        request: Sym,
        context: &rssn::deduction::Context,
    ) -> Result<rssn::deduction::IntegralInterchangeDecision, KernelError> {
        let request = self.term(request)?;
        self.session
            .explain_integral_interchange(request, &Config::new().with_deduction(context.clone()))
            .map_err(|error| from_compute_error(&error).at_operator("diff"))
    }

    /// Explain fixed-interval differentiation of a concrete composition.
    /// # Errors
    /// Reports stale handles, inconsistent premises, or kernel failures.
    pub fn explain_composed_interchange(
        &self,
        request: Sym,
        context: &rssn::deduction::Context,
    ) -> Result<rssn::deduction::ComposedInterchangeDecision, KernelError> {
        let request = self.term(request)?;
        self.session
            .explain_composed_interchange(request, &Config::new().with_deduction(context.clone()))
            .map_err(|error| from_compute_error(&error).at_operator("diff"))
    }

    /// Explain the premises of a termwise integral of an infinite series.
    /// # Errors
    /// Reports stale handles, inconsistent premises, or kernel failures.
    pub fn explain_series_interchange(
        &self,
        request: Sym,
        context: &rssn::deduction::Context,
    ) -> Result<rssn::deduction::SeriesInterchangeDecision, KernelError> {
        let request = self.term(request)?;
        self.session
            .explain_series_interchange(request, &Config::new().with_deduction(context.clone()))
            .map_err(|error| from_compute_error(&error).at_operator("defint"))
    }

    /// Explain uniform convergence and termwise integration for a geometric
    /// factor multiplying a composed amplitude.
    /// # Errors
    /// Reports stale handles, inconsistent premises, or kernel failures.
    pub fn explain_geometric_series_interchange(
        &self,
        request: Sym,
        context: &rssn::deduction::Context,
    ) -> Result<rssn::deduction::GeometricSeriesInterchangeDecision, KernelError> {
        let request = self.term(request)?;
        self.session
            .explain_geometric_series_interchange(
                request,
                &Config::new().with_deduction(context.clone()),
            )
            .map_err(|error| from_compute_error(&error).at_operator("defint"))
    }

    /// Explain the premises for changing the order of two definite integrals.
    ///
    /// # Errors
    /// Reports stale handles, inconsistent premises, or kernel failures.
    pub fn explain_rectangular_interchange(
        &self,
        request: Sym,
        context: &rssn::deduction::Context,
    ) -> Result<rssn::deduction::RectangularInterchangeDecision, KernelError> {
        let request = self.term(request)?;
        self.session
            .explain_rectangular_interchange(
                request,
                &Config::new().with_deduction(context.clone()),
            )
            .map_err(|error| from_compute_error(&error).at_operator("defint"))
    }

    /// Explain Tonelli or Fubini for a generalized measure integral.
    ///
    /// # Errors
    /// Reports stale handles, inconsistent premises, or kernel failures.
    pub fn explain_measure_integral(
        &self,
        request: Sym,
        context: &rssn::deduction::Context,
    ) -> Result<rssn::deduction::MeasureIntegralDecision, KernelError> {
        let request = self.term(request)?;
        self.session
            .explain_measure_integral(request, &Config::new().with_deduction(context.clone()))
            .map_err(|error| from_compute_error(&error).at_operator("measure_integral"))
    }

    /// Explain an integral under either disintegration of a finite joint measure.
    ///
    /// # Errors
    /// Reports stale handles, inconsistent premises, or kernel failures.
    pub fn explain_disintegrated_integral(
        &self,
        request: Sym,
        context: &rssn::deduction::Context,
    ) -> Result<rssn::deduction::DisintegratedIntegralDecision, KernelError> {
        self.session
            .explain_disintegrated_integral(
                self.term(request)?,
                &Config::new().with_deduction(context.clone()),
            )
            .map_err(|error| from_compute_error(&error).at_operator("joint_measure_integral"))
    }

    /// Replay a finite joint integral certificate against this source and scope.
    ///
    /// # Errors
    /// Reports stale handles, inconsistent premises, or kernel failures.
    pub fn check_disintegrated_integral(
        &self,
        request: Sym,
        context: &rssn::deduction::Context,
        proof: &rssn::deduction::DisintegratedIntegralCertificate,
    ) -> Result<bool, KernelError> {
        self.session
            .check_disintegrated_integral(
                self.term(request)?,
                &Config::new().with_deduction(context.clone()),
                proof,
            )
            .map_err(|error| from_compute_error(&error).at_operator("joint_measure_integral"))
    }

    /// Explain Tonelli or Fubini for a product of interval measures.
    ///
    /// # Errors
    /// Reports stale handles, inconsistent premises, or kernel failures.
    pub fn explain_product_interchange(
        &self,
        request: Sym,
        context: &rssn::deduction::Context,
    ) -> Result<rssn::deduction::ProductInterchangeDecision, KernelError> {
        let request = self.term(request)?;
        self.session
            .explain_product_interchange(request, &Config::new().with_deduction(context.clone()))
            .map_err(|error| from_compute_error(&error).at_operator("product_integral"))
    }

    /// Check convergence of a formal integral or series in this scope.
    ///
    /// # Errors
    /// Reports stale handles, inconsistent premises, or kernel failures.
    pub fn explain_convergence(
        &self,
        request: Sym,
        context: &rssn::deduction::Context,
    ) -> Result<rssn::deduction::ConvergenceDecision, KernelError> {
        let request = self.term(request)?;
        self.session
            .explain_convergence(request, &Config::new().with_deduction(context.clone()))
            .map_err(|error| from_compute_error(&error).at_operator("explain_convergence"))
    }

    /// Query the integration decision interface using existing term handles.
    ///
    /// # Errors
    /// Reports stale handles, invalid premises, or kernel failures.
    pub fn analyze_integral(
        &self,
        input: Sym,
        variable: Sym,
        context: &rssn::deduction::Context,
        elementary: bool,
    ) -> Result<rssn::api::IntegrationDecision<Sym>, KernelError> {
        let input = self.term(input)?;
        let variable = self.term(variable)?;
        let config = Config::new().with_deduction(context.clone());
        let decision = if elementary {
            self.session
                .analyze_elementary_integral(input, variable, &config)
        } else {
            self.session.analyze_integral(input, variable, &config)
        }
        .map_err(|error| from_compute_error(&error).at_operator("integral"))?;
        Ok(decision.map_terms(|term| {
            let handle = term.handle();
            Sym::new(handle.session.0, handle.node)
        }))
    }

    /// Replay an elementary integration obstruction on its supplied term
    /// handles in the same symbolic context.
    ///
    /// # Errors
    /// Reports stale handles, invalid premises, or kernel failures.
    pub fn check_integration_obstruction(
        &self,
        input: Sym,
        variable: Sym,
        context: &rssn::deduction::Context,
        certificate: &rssn::api::IntegrationCertificate,
    ) -> Result<bool, KernelError> {
        let input = self.term(input)?;
        let variable = self.term(variable)?;
        let config = Config::new().with_deduction(context.clone());
        self.session
            .check_integration_obstruction(input, variable, &config, certificate)
            .map_err(|error| from_compute_error(&error).at_operator("integral"))
    }

    fn compute_configured(
        &self,
        sym: Sym,
        config: &Config,
    ) -> Result<Computed, KernelError> {
        let term = self.term(sym)?;
        let answer = self
            .session
            .compute(term, config)
            .map_err(|error| from_compute_error(&error).at_operator("compute"))?;
        self.pack_answer(&answer)
    }

    fn pack_answer(
        &self,
        answer: &rssn::api::Answer<'_>,
    ) -> Result<Computed, KernelError> {
        let value = self
            .session
            .value_of(answer.term)
            .map_err(|error| from_op_error(&error).at_operator("compute"))?;
        Ok(Computed {
            val: Val::from_rssn(&value, self.id)?,
            numeric: answer.value,
            reduced: answer.reduced,
            operator_diagnostics: answer.operator_diagnostics.clone(),
        })
    }

    /// Materialises an expression.
    ///
    /// # Errors
    ///
    /// Propagates the kernel's failure for any node it cannot build.
    pub fn build(
        &self,
        expr: &Expr,
    ) -> Result<Val, KernelError> {
        match expr {
            | Expr::Num(number) => Ok(Val::Num(number.clone())),
            | Expr::Sym(name) => Ok(Val::Symbol(name.clone())),
            | Expr::Term(sym) => {
                // Check liveness now: a stale handle must fail here rather
                // than when the enclosing call finally runs.
                self.term(*sym)?;
                Ok(Val::Term(*sym))
            },
            | Expr::App(name, args) => {
                // Build the node, do not call the operator. `call_value`
                // resolves an overload and checks argument types, which is
                // wrong here: Aevia's checker already decided the types, and a
                // symbolic argument is a term, not a `Real`. `Session::call`
                // is the node constructor, which is what §10.6.1 asks for.
                if let Some(entry) = crate::registry::registry().op(name)
                    && !entry.accepts(args.len())
                {
                    return Err(KernelError::new(
                        "E0315",
                        format!(
                            "`{name}` takes {} argument(s), found {}",
                            entry.arity.0,
                            args.len()
                        ),
                    )
                    .at_operator(name));
                }
                let mut terms = Vec::with_capacity(args.len());
                for arg in args {
                    let value = self.build(arg)?;
                    terms.push(self.as_term(name, &value)?);
                }
                let term = self
                    .session
                    .call(name, &terms)
                    .map_err(|error| from_compute_error(&error).at_operator(name))?;
                Ok(Val::Term(Sym::new(self.id.0, term.id())))
            },
        }
    }

    /// The term a value denotes, for use as an argument.
    fn as_term(
        &self,
        operator: &str,
        value: &Val,
    ) -> Result<rssn::api::Term<'_>, KernelError> {
        Ok(match value {
            | Val::Num(Num::Int(number)) => {
                match number.to_i64() {
                    | Some(value) => self.session.int(value),
                    | None => self.parse_term(&number.to_string())?,
                }
            },
            | Val::Num(Num::Rat(ratio)) => {
                match (ratio.numer().to_i64(), ratio.denom().to_i64()) {
                    | (Some(numer), Some(denom)) => {
                        match self.session.rational(numer, denom) {
                            | Some(term) => term,
                            | None => self.parse_term(&format!("({numer})/({denom})"))?,
                        }
                    },
                    | _ => self.parse_term(&format!("({})/({})", ratio.numer(), ratio.denom()))?,
                }
            },
            | Val::Num(Num::Float(number)) => self.session.float(*number),
            | Val::Symbol(name) => self.session.sym(name),
            | Val::Term(sym) => self.term(*sym)?,
            // A unit and a quantity are values of the kernel's term graph
            // (`Value::Unit`, `Value::Quantity`), so the session is the only
            // thing that can say what term they denote. Refusing them here
            // made `Rssn.quantity(3.0, Units.m)` — which type-checks — fail at
            // the first node that used it.
            | other => {
                let value = self.one(operator, other)?;
                let term = self
                    .session
                    .term_of(&value)
                    .map_err(|error| from_op_error(&error).at_operator("build"))?;
                let node = term.id();
                self.session
                    .term_ref(TermRef {
                        session: self.id,
                        node,
                    })
                    .map_err(|error| from_op_error(&error).at_operator("build"))?
            },
        })
    }

    /// Parses a term from text, for numbers that do not fit an `i64`.
    fn parse_term(
        &self,
        text: &str,
    ) -> Result<rssn::api::Term<'_>, KernelError> {
        self.session
            .parse(text)
            .map_err(|error| from_compute_error(&error))
    }

    /// A free symbol.
    #[must_use]
    pub fn symbol(
        &self,
        name: &str,
    ) -> Val {
        Val::Symbol(name.to_string())
    }

    /// The source form of a term.
    ///
    /// Lossy on purpose: this is the `show` path, where a stale handle must
    /// still render *something*. A caller that needs to know whether the
    /// handle is live uses [`Self::try_text`] or [`Self::require_live`].
    #[must_use]
    pub fn text(
        &self,
        sym: Sym,
    ) -> String {
        match self.term(sym) {
            | Ok(term) => term.to_string(),
            | Err(_) => "<stale term>".to_string(),
        }
    }

    /// The source form of a term, or why it cannot be printed.
    ///
    /// # Errors
    ///
    /// `E0899` when the handle does not name a live node of this session.
    pub fn try_text(
        &self,
        sym: Sym,
    ) -> Result<String, KernelError> {
        Ok(self.term(sym)?.to_string())
    }

    /// Whether `sym` still names a node of this session.
    ///
    /// The runtime calls this before it trusts a symbolic value it did not
    /// build itself; a failed check is a diagnostic, never a default value.
    ///
    /// # Errors
    ///
    /// `E0899` when the session or the node is gone.
    pub fn require_live(
        &self,
        sym: Sym,
    ) -> Result<(), KernelError> {
        self.term(sym).map(|_| ())
    }

    /// Differentiates `sym` with respect to `variable`.
    ///
    /// This exists so that a failed differentiation has somewhere to go.
    /// `Term::Foreign::diff` used to call the operator and answer `0` on
    /// failure, which is a wrong answer of exactly the kind a CAS must never
    /// produce; the fallible form makes the failure a diagnostic the runtime
    /// can raise as `E0899`/`E0807`.
    ///
    /// # Errors
    ///
    /// `E0899` when the handle is not live, plus whatever the kernel reports.
    pub fn diff(
        &self,
        sym: Sym,
        variable: &str,
    ) -> Result<Val, KernelError> {
        self.require_live(sym)
            .map_err(|_| KernelError::foreign(sym, "diff"))?;
        self.call("diff", &[Val::Term(sym), Val::Symbol(variable.to_string())])
    }

    /// The free symbols of a term, or why they cannot be read.
    ///
    /// # Errors
    ///
    /// `E0899` when the handle is not live.
    pub fn try_free_symbols(
        &self,
        sym: Sym,
    ) -> Result<Vec<String>, KernelError> {
        Ok(self.term(sym)?.free_symbols())
    }

    /// The free symbols of a term.
    ///
    /// Lossy on purpose and only for the show path: a stale handle answers the
    /// empty list, which reads as "no free symbols" — that is, as a closed
    /// form. A caller that draws a conclusion from the emptiness (evaluating a
    /// term, deciding it is constant) must use [`Self::try_free_symbols`].
    #[must_use]
    pub fn free_symbols(
        &self,
        sym: Sym,
    ) -> Vec<String> {
        self.try_free_symbols(sym).unwrap_or_default()
    }

    /// Evaluates a term numerically.
    ///
    /// `None` means "no numeric value": a stale handle, a free symbol without
    /// a binding, or a result the evaluator cannot reach. The failure is in
    /// the `Option`, never in a substituted value.
    #[must_use]
    pub fn eval(
        &self,
        sym: Sym,
        bindings: &[(String, f64)],
    ) -> Option<f64> {
        let term = self.term(sym).ok()?;
        let pairs: Vec<(&str, f64)> = bindings
            .iter()
            .map(|(name, value)| (name.as_str(), *value))
            .collect();
        term.eval(&pairs)
    }

    /// Replaces `from` by `to` inside `sym`.
    ///
    /// # Errors
    ///
    /// Propagates the kernel's failure.
    pub fn substitute(
        &self,
        sym: Sym,
        from: Sym,
        to: &Val,
    ) -> Result<Val, KernelError> {
        let target = self.term(sym)?;
        let source = self.term(from)?;
        let value = self.one("substitute", to)?;
        let replacement = self
            .session
            .term_of(&value)
            .map_err(|error| from_op_error(&error).at_operator("substitute"))?;
        let result = target.substitute(&[(source, replacement)]);
        let value = self
            .session
            .value_of(result)
            .map_err(|error| from_op_error(&error).at_operator("substitute"))?;
        Val::from_rssn(&value, self.id)
    }

    /// Apply a calculus result to a point while preserving any unresolved
    /// coordinate operation in the underlying term.
    /// # Errors
    /// Reports stale handles, an invalid coordinate, or conversion failure.
    pub fn apply_at(
        &self,
        sym: Sym,
        variable: Sym,
        point: &Val,
    ) -> Result<Val, KernelError> {
        let body = self.term(sym)?;
        let coordinate = self.term(variable)?;
        let value = self.one("evaluate_at", point)?;
        let point = self
            .session
            .term_of(&value)
            .map_err(|error| from_op_error(&error).at_operator("evaluate_at"))?;
        let applied = body
            .apply_at(coordinate, point)
            .map_err(|error| from_compute_error(&error).at_operator("evaluate_at"))?;
        let value = self
            .session
            .value_of(applied)
            .map_err(|error| from_op_error(&error).at_operator("evaluate_at"))?;
        Val::from_rssn(&value, self.id)
    }

    /// The term a value denotes.
    ///
    /// # Errors
    ///
    /// `E1003` when the value has no term form.
    pub fn term_of(
        &self,
        val: &Val,
    ) -> Result<Sym, KernelError> {
        let value = self.one("term_of", val)?;
        let term = self
            .session
            .term_of(&value)
            .map_err(|error| from_op_error(&error).at_operator("term_of"))?;
        Ok(Sym::new(self.id.0, term.id()))
    }

    /// Renders a structured value as a multi-line Unicode mathematical drawing.
    ///
    /// # Errors
    /// A stale symbolic handle or a value without a mathematical term form.
    pub fn to_pretty(
        &self,
        val: &Val,
    ) -> Result<String, KernelError> {
        let sym = self.term_of(val)?;
        Ok(self.term(sym)?.to_pretty())
    }

    /// Renders a structured value as LaTeX math without parsing display text.
    ///
    /// # Errors
    /// A stale symbolic handle or a value without a mathematical term form.
    pub fn to_latex(
        &self,
        val: &Val,
    ) -> Result<String, KernelError> {
        let sym = self.term_of(val)?;
        // RSSN's symbol printer assumes identifier-like names. Aevia's
        // generated identity suffix uses '#'; keep it literal in LaTeX rather
        // than emitting a TeX parameter/comment/math-delimiter token.
        let rendered = self.term(sym)?.to_latex();
        let mut out = String::with_capacity(rendered.len());
        let mut escaped = false;
        for ch in rendered.chars() {
            if ch == '\\' {
                escaped = !escaped;
            } else {
                if !escaped && matches!(ch, '#' | '%' | '$') {
                    out.push('\\');
                }
                escaped = false;
            }
            out.push(ch);
        }
        Ok(out)
    }

    /// Renders a structured value as Typst math without parsing display text.
    ///
    /// # Errors
    /// A stale symbolic handle or a value without a mathematical term form.
    pub fn to_typst(
        &self,
        val: &Val,
    ) -> Result<String, KernelError> {
        let sym = self.term_of(val)?;
        Ok(self.term(sym)?.to_typst())
    }

    /// The value of a term.
    ///
    /// # Errors
    ///
    /// Propagates the kernel's failure.
    pub fn value_of(
        &self,
        sym: Sym,
    ) -> Result<Val, KernelError> {
        let term = self.term(sym)?;
        let value = self
            .session
            .value_of(term)
            .map_err(|error| from_op_error(&error).at_operator("value_of"))?;
        Val::from_rssn(&value, self.id)
    }

    /// The term a handle names.
    fn term(
        &self,
        sym: Sym,
    ) -> Result<rssn::api::Term<'_>, KernelError> {
        if sym.session != self.id.0 {
            return Err(KernelError::stale_term(sym, self.id.0));
        }
        self.session
            .term_ref(TermRef {
                session: self.id,
                node: sym.node,
            })
            // `term_ref` says `Internal` for a node id the graph does not
            // have. That is a dead handle, not an invariant violation, and the
            // caller has to be able to tell it from a kernel bug.
            .map_err(|error| {
                match error {
                    | OpError::Internal(_) => KernelError::foreign(sym, "term"),
                    | other => from_op_error(&other),
                }
            })
    }

    fn convert(
        &self,
        operator: &str,
        args: &[Val],
    ) -> Result<Vec<Value>, KernelError> {
        let mut converted = Vec::with_capacity(args.len());
        for arg in args {
            converted.push(self.one(operator, arg)?);
        }
        Ok(converted)
    }

    /// Converts one argument, validating a term handle against this session.
    ///
    /// The check lives here and not in [`Val::to_rssn`] because only the
    /// session can answer it: a `Val` carries no kernel, and the thread-local
    /// one is a different session whenever a caller built its own.
    fn one(
        &self,
        operator: &str,
        arg: &Val,
    ) -> Result<Value, KernelError> {
        if let Val::Term(sym) = arg {
            // A handle from another session is the call's failure, so the
            // diagnostic names the call: `E0899` without an operator is not
            // actionable in a program that calls a thousand of them.
            self.require_live(*sym)
                .map_err(|error| error.at_operator(operator))?;
        }
        arg.to_rssn(self.id)
            .map_err(|error| error.at_operator(operator))
    }
}

impl Default for Kernel {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether a handle names a live node of the current thread's session.
///
/// `Session::term_ref` checks the session and the node id, so this is a
/// convenience for callers that hold only a `Sym`. A caller with its own
/// [`Kernel`] must use [`Kernel::require_live`] instead: this function
/// consults the thread-local session, which is a different one.
#[must_use]
pub fn node_exists(sym: Sym) -> bool {
    kernel().require_live(sym).is_ok()
}

/// Builds a rational from two integers.
#[must_use]
pub fn rational(
    numer: i64,
    denom: i64,
) -> Num {
    Num::Rat(BigRational::new(BigInt::from(numer), BigInt::from(denom)))
}

fn measured_dimension(witness: &crate::witness::DimensionWitness) -> Option<&aevia_dim::Dim> {
    use crate::witness::DimensionWitness as W;
    let known = |d: &&aevia_dim::Dim| d.is_concrete() && !d.is_one();
    match witness {
        | W::Unknown => None,
        | W::Scalar(d) => Some(d).filter(known),
        | W::Tensor {
            dimension,
            element,
            elements,
            ..
        } => {
            dimension
                .as_ref()
                .filter(known)
                .or_else(|| element.as_deref().and_then(measured_dimension))
                .or_else(|| elements.iter().find_map(measured_dimension))
        },
        | W::Record(fields) => {
            fields
                .iter()
                .find_map(|(_, witness)| measured_dimension(witness))
        },
        | W::OptionSchema(payload) => measured_dimension(payload),
        | W::Variant { fields, .. } => fields.iter().find_map(measured_dimension),
    }
}

fn witnessed_call_context(entry: &crate::registry::OpEntry) -> CallCtx<'static> {
    let context = CallCtx::new();
    // These rules certify a pure result only after the kernel validates the
    // input dimensions, including compatibility for probabilities and angles.
    if matches!(
        entry.dim_rule,
        Some(
            DimRuleInfo::Dimensionless | DimRuleInfo::CompatibleDimensionless | DimRuleInfo::Angle
        )
    ) {
        context.dimensions(DimensionMode::Strict)
    } else {
        context
    }
}

fn scalar_or_tensor_one(witness: &crate::witness::DimensionWitness) -> bool {
    use crate::witness::DimensionWitness as W;
    match witness {
        | W::Scalar(d) => d.is_one(),
        | W::Tensor {
            dimension,
            element,
            elements,
            ..
        } => {
            (dimension.is_some() || element.is_some() || !elements.is_empty())
                && dimension.as_ref().is_none_or(aevia_dim::Dim::is_one)
                && element.as_deref().is_none_or(scalar_or_tensor_one)
                && elements.iter().all(scalar_or_tensor_one)
        },
        | _ => false,
    }
}

/// A symbolic scalar can remain a term even for exact numeric inputs.
/// Require a reviewed scalar contract and positive evidence for each input.
/// In particular, never infer a scalar from an opaque constructor or a list.
fn result_witness(
    entry: &crate::registry::OpEntry,
    witnesses: &[crate::witness::DimensionWitness],
    raw: &Value,
    trusted: bool,
) -> crate::witness::DimensionWitness {
    use crate::witness::DimensionWitness as W;
    if trusted
        && matches!(raw, Value::Term(_))
        && !witnesses.is_empty()
        && witnesses
            .iter()
            .all(|w| matches!(w, W::Scalar(d) if d.is_one()))
        && let Some(sigs) = crate::domains::overlay().sigs.get(&entry.name)
        && let [sig] = sigs.as_slice()
        && sig.ret == "Real"
        && sig.params.len() == witnesses.len()
        && sig.params.iter().all(|(_, ty)| ty == "Real")
    {
        return W::Scalar(aevia_dim::Dim::one());
    }
    crate::witness::extract(raw, trusted)
}

/// Whether the kernel's *own dimension rule* makes a bare numeric result
/// dimensionless.
///
/// A `Derived` signature never states a dimension, so before this rule a
/// derived operator's number could not "prove" `Int` or `Float` at
/// `from_value`, however obviously dimensionless it was (`invmod`, `binomial`,
/// `totient`). The manifest does state the rule, though:
///
/// * `Dimensionless`, `CompatibleDimensionless` and `Angle` give a pure
///   number after the kernel validates the arguments.
/// * `Same(index)` follows the dimension of the designated argument.
/// * `List`, `NonMetric` and `Compare` yield pure numbers only when
///   every argument is itself *known* to be dimensionless.
///
/// The remaining rules require more evidence than this check evaluates.
#[allow(
    clippy::single_call_fn,
    reason = "Separates the dimensionless result proof from term evaluation"
)]
fn result_is_dimensionless(
    entry: &crate::registry::OpEntry,
    witnesses: &[crate::witness::DimensionWitness],
) -> bool {
    use crate::witness::DimensionWitness as W;
    use rssn::kernel::signature::DimRuleInfo as R;
    fn known_one(w: &W) -> bool {
        match w {
            | W::Unknown => false,
            | W::Scalar(d) => d.is_one(),
            | W::Tensor {
                dimension,
                element,
                elements,
                ..
            } => {
                dimension.as_ref().is_none_or(aevia_dim::Dim::is_one)
                    && element.as_ref().is_none_or(|w| known_one(w))
                    && elements.iter().all(known_one)
            },
            | W::Record(fields) => fields.iter().all(|(_, w)| known_one(w)),
            | W::OptionSchema(payload) => known_one(payload),
            | W::Variant { fields, .. } => fields.iter().all(known_one),
        }
    }
    // A curated signature (`domains.overlay`) is the overlay's statement that
    // the operator is a pure function of dimensionless arguments, whatever its
    // (often `Custom`) kernel dimension rule says. Inputs were already checked
    // dimensionless by the caller.
    if crate::domains::overlay().sigs.contains_key(&entry.name) {
        return true;
    }
    // A witnessed overload was observed on bare numbers and bare lists and
    // answered with one: with every argument known to be dimensionless, an
    // operator whose value is a function of its arguments cannot produce a
    // dimension. This is what lets the witnessed tier of the domain modules
    // decode `Int` and `Tensor<_, Int>` results; a dimensioned argument still
    // gets no such evidence.
    if (!entry.witnessed.is_empty() || !entry.refinements.is_empty())
        && !witnesses.is_empty()
        && witnesses.iter().all(known_one)
    {
        return true;
    }
    // The same operators, when the kernel itself says the value is not a
    // physical scalar (a count, a flag, a structure): an opaque handle among
    // the arguments carries no dimension witness, and needs none.
    if (!entry.witnessed.is_empty() || !entry.refinements.is_empty())
        && matches!(&entry.dim_rule, Some(R::NonMetric | R::Container))
    {
        return true;
    }
    match &entry.dim_rule {
        | Some(R::Dimensionless | R::CompatibleDimensionless | R::Angle) => true,
        | Some(R::Same(index)) => witnesses.get(usize::from(*index)).is_some_and(known_one),
        | Some(R::List | R::NonMetric | R::Compare) => witnesses.iter().all(known_one),
        | _ => false,
    }
}

#[cfg(test)]
mod graph_result_witness_tests {
    use super::NativeArgument;
    use super::Num;
    use super::Val;
    use super::result_is_dimensionless;
    use crate::SigType;
    use crate::witness::DimensionWitness as W;
    use aevia_dim::Dim;

    #[test]
    fn eigenvalues_preserve_both_complex_roots_and_their_session() {
        let kernel = super::Kernel::new();
        let key = crate::registry::registry()
            .op("eigenvals")
            .unwrap()
            .key(0)
            .unwrap();
        let args = [Val::Tensor {
            shape: vec![2, 2],
            data: [0, -1, 1, 0]
                .into_iter()
                .map(|n| Val::Num(Num::Int(n.into())))
                .collect(),
        }];
        let inputs = [W::Tensor {
            dimension: Some(Dim::one()),
            element: Some(Box::new(W::Scalar(Dim::one()))),
            element_repr: Some(SigType::Int),
            elements: Vec::new(),
        }];
        for result in [
            kernel.call_with_witnesses("eigenvals", &args, &inputs),
            kernel.call_key_with_witnesses(key, &args, &inputs),
        ] {
            let (
                Val::Tensor { shape, data },
                W::Tensor {
                    element, dimension, ..
                },
            ) = result.unwrap()
            else {
                panic!("expected a vector of symbolic eigenvalues");
            };
            assert_eq!(shape, [2]);
            assert_eq!(element.as_deref(), Some(&W::Unknown));
            assert!(dimension.is_none());
            let mut signs = Vec::new();
            for value in data {
                let Val::Term(handle) = value else {
                    panic!("expected a term in the calling session");
                };
                let z = kernel.term(handle).unwrap().eval_complex(&[]).unwrap();
                assert!(z.re.abs() < 1e-12 && (z.im.abs() - 1.0).abs() < 1e-12);
                signs.push(z.im.is_sign_positive());
            }
            signs.sort_unstable();
            assert_eq!(signs, [false, true]);
        }
    }

    #[test]
    fn reduced_solve_preserves_kernel_domain_findings() {
        let kernel = super::Kernel::new();
        let term = kernel.parse_term("solve(x^2+1,x)").unwrap();
        let result = kernel
            .session
            .compute(term, &rssn::api::Config::new())
            .unwrap();
        let computed = kernel.pack_answer(&result).unwrap();
        assert!(computed.reduced);
        assert!(
            computed
                .operator_diagnostics
                .iter()
                .any(|d| d.op == "solve" && d.kind == rssn::kernel::DiagKind::Domain)
        );
    }

    #[test]
    fn borrowed_dense_arguments_share_pinned_witness_validation() {
        let entry = crate::registry::registry().op("num_l1_norm").unwrap();
        let key = entry.key(0).unwrap();
        let kernel = super::kernel();
        let raw = [-0.0, 2.25, -2.5, 1.25];
        let shape = [raw.len()];
        let native = NativeArgument::dense_float(&shape, &raw).unwrap();
        let neutral = Val::list(raw.map(|item| Val::Num(Num::Float(item))).to_vec());
        let proof = W::Tensor {
            dimension: Some(Dim::base("Length")),
            element: None,
            element_repr: Some(SigType::Float),
            elements: Vec::new(),
        };
        let old = kernel
            .call_key_with_witnesses(key, &[neutral], std::slice::from_ref(&proof))
            .unwrap();
        let new = kernel
            .call_key_with_native_arguments(key, &[native], std::slice::from_ref(&proof))
            .unwrap();
        assert_eq!(old, new);
        assert!(NativeArgument::dense_float(&[3], &raw).is_none());
        assert!(NativeArgument::dense_float(&[usize::MAX, 2], &raw).is_none());
        assert!(NativeArgument::dense_float(&[0], &[]).is_none());
        let no_witness = kernel
            .call_key_with_native_arguments(
                key,
                &[NativeArgument::dense_float(&[raw.len()], &raw).unwrap()],
                &[],
            )
            .unwrap_err();
        assert_eq!(no_witness.code, "E0899");

        // Dynamic native call and Cow::Owned buffer preserve exact value & witness.
        let owned =
            NativeArgument::dense_float_cow(&shape, std::borrow::Cow::Owned(raw.to_vec())).unwrap();
        let dyn_native = kernel
            .call_with_native_arguments("num_l1_norm", &[owned], std::slice::from_ref(&proof))
            .unwrap();
        assert_eq!(old, dyn_native);

        // Consecutive calls reuse TLS scratch without changing results.
        for _ in 0..4 {
            let borrowed = NativeArgument::dense_float(&shape, &raw).unwrap();
            let repeated = kernel
                .call_with_native_arguments(
                    "num_l1_norm",
                    &[borrowed],
                    std::slice::from_ref(&proof),
                )
                .unwrap();
            assert_eq!(old, repeated);
        }
    }

    #[test]
    fn callback_validation_accepts_dense_float_and_bool_native_arguments() {
        use crate::SigType as S;
        let floats = [1.5, -2.5];
        let shape = [2];
        let proof = W::Tensor {
            dimension: Some(Dim::base("Length")),
            element: None,
            element_repr: Some(S::Float),
            elements: Vec::new(),
        };
        let float_sig = S::Tensor {
            rank: Some(1),
            shape: Some(vec![2]),
            elem: Box::new(S::Dim(Box::new(S::Float), Dim::base("Length"))),
        };
        let float_arg = NativeArgument::dense_float(&shape, &floats).unwrap();
        assert!(super::validate_ordinary_callback_arg(&float_arg, &proof, &float_sig).is_ok());

        let int_sig = S::Tensor {
            rank: Some(1),
            shape: Some(vec![2]),
            elem: Box::new(S::Int),
        };
        assert!(super::validate_ordinary_callback_arg(&float_arg, &proof, &int_sig).is_err());

        let bools = [true, false];
        let bool_arg = NativeArgument::dense_bool(&shape, &bools).unwrap();
        assert!(NativeArgument::dense_bool(&[3], &bools).is_none());
        let bool_proof = W::Tensor {
            dimension: Some(Dim::one()),
            element: None,
            element_repr: Some(S::Bool),
            elements: Vec::new(),
        };
        let bool_sig = S::Tensor {
            rank: Some(1),
            shape: Some(vec![2]),
            elem: Box::new(S::Bool),
        };
        assert!(super::validate_ordinary_callback_arg(&bool_arg, &bool_proof, &bool_sig).is_ok());
        assert!(super::validate_ordinary_callback_arg(&bool_arg, &bool_proof, &float_sig).is_err());
    }

    #[test]
    fn same_rule_requires_evidence_for_its_declared_argument() {
        let entry = crate::registry::registry()
            .op("pde_poisson_integral")
            .expect("Poisson integral is present in the RSSN manifest");
        let one = W::Scalar(Dim::one());
        assert!(result_is_dimensionless(entry, &[one.clone(), W::Unknown]));
        assert!(!result_is_dimensionless(entry, &[W::Unknown, one.clone()]));
        assert!(!result_is_dimensionless(
            entry,
            &[W::Scalar(Dim::base("Temperature")), one],
        ));
        assert!(!result_is_dimensionless(entry, &[]));
    }
}

#[cfg(test)]
mod recursive_callback_witness_tests {
    use super::*;
    use crate::SigType as S;
    use crate::witness::DimensionWitness as W;
    use rssn::kernel::plugin::HostCallback;
    struct Mock {
        value: Val,
        witness: W,
        result: S,
    }
    impl BridgeCallback for Mock {
        fn signature(&self) -> crate::Sig {
            crate::Sig {
                params: vec![],
                ret: self.result.clone(),
                variadic: None,
            }
        }

        fn call(
            &self,
            _: &[Val],
            _: &[W],
        ) -> Result<(Val, W), KernelError> {
            Ok((self.value.clone(), self.witness.clone()))
        }
    }
    #[test]
    fn callback_input_evidence_is_recursive_and_allows_nonnumeric_unknowns() {
        assert!(validate_ordinary_callback_input(&Val::Bool(true), &W::Unknown, &S::Bool).is_ok());
        assert!(
            validate_ordinary_callback_input(&Val::Str("ok".into()), &W::Unknown, &S::Str).is_ok()
        );
        let length = aevia_dim::Dim::base("Length");
        let schema = S::Record(vec![
            ("flag".into(), S::Bool),
            (
                "nested".into(),
                S::Record(vec![(
                    "x".into(),
                    S::Dim(Box::new(S::Float), length.clone()),
                )]),
            ),
        ]);
        let value = Val::Record(vec![
            ("flag".into(), Val::Bool(true)),
            (
                "nested".into(),
                Val::Record(vec![("x".into(), Val::Num(Num::Float(1.0)))]),
            ),
        ]);
        let missing = W::Record(vec![
            ("flag".into(), W::Unknown),
            ("nested".into(), W::Record(vec![("x".into(), W::Unknown)])),
        ]);
        assert!(validate_ordinary_callback_input(&value, &missing, &schema).is_err());
        let proven = W::Record(vec![
            ("flag".into(), W::Unknown),
            (
                "nested".into(),
                W::Record(vec![("x".into(), W::Scalar(length))]),
            ),
        ]);
        assert!(validate_ordinary_callback_input(&value, &proven, &schema).is_ok());
        let duplicate = W::Record(vec![
            ("flag".into(), W::Unknown),
            ("flag".into(), W::Unknown),
        ]);
        assert!(validate_ordinary_callback_input(&value, &duplicate, &schema).is_err());
    }
    #[test]
    fn callbacks_validate_option_tags_arity_and_payload_dimensions() {
        let length = aevia_dim::Dim::base("Length");
        let sig = S::Variant(vec![
            ("None".into(), vec![]),
            (
                "Some".into(),
                vec![S::Dim(Box::new(S::Float), length.clone())],
            ),
        ]);
        assert!(super::supported_callback_schema(&sig));
        let variant = |tag: &str, payload| {
            Val::Variant {
                tag: tag.to_owned(),
                payload,
            }
        };
        let proof = |tag: &str, fields| {
            W::Variant {
                tag: tag.to_owned(),
                fields,
            }
        };
        let some = variant("Some", vec![Val::Num(crate::Num::Float(3.0))]);
        let none = variant("None", Vec::new());
        assert!(
            super::validate_callback_result(
                &some,
                &proof("Some", vec![W::Scalar(length.clone())]),
                &sig
            )
            .is_ok()
        );
        assert!(super::validate_callback_result(&none, &proof("None", Vec::new()), &sig).is_ok());
        for bad in [
            proof("None", Vec::new()),
            proof("Some", Vec::new()),
            proof("Some", vec![W::Scalar(aevia_dim::Dim::base("Time"))]),
            proof("Some", vec![W::Scalar(length.clone()), W::Scalar(length)]),
        ] {
            assert_eq!(
                super::validate_callback_result(&some, &bad, &sig)
                    .unwrap_err()
                    .code,
                "E1003"
            );
        }
        let unchecked = S::Variant(vec![("Some".into(), vec![S::Float])]);
        assert!(!super::supported_callback_schema(&unchecked));
        assert!(
            super::validate_callback_result(&none, &proof("None", Vec::new()), &unchecked).is_err()
        );
    }

    #[test]
    fn callback_empty_tensor_needs_actual_recursive_schema() {
        let element = S::Record(vec![("x".into(), S::Float), ("ok".into(), S::Bool)]);
        let sig = S::Tensor {
            rank: Some(1),
            shape: Some(vec![0]),
            elem: Box::new(element.clone()),
        };
        let value = Val::Tensor {
            shape: vec![0],
            data: vec![],
        };
        let unknown = W::Tensor {
            dimension: None,
            element: None,
            element_repr: None,
            elements: vec![],
        };
        assert!(validate_ordinary_callback_input(&value, &unknown, &sig).is_err());
        let proven = W::Tensor {
            dimension: None,
            element: Some(Box::new(W::Record(vec![
                ("x".into(), W::Scalar(aevia_dim::Dim::one())),
                ("ok".into(), W::Unknown),
            ]))),
            element_repr: Some(element),
            elements: vec![],
        };
        assert!(validate_ordinary_callback_input(&value, &proven, &sig).is_ok());
        let wrong = W::Tensor {
            dimension: None,
            element: Some(Box::new(W::Record(vec![
                ("x".into(), W::Unknown),
                ("ok".into(), W::Unknown),
            ]))),
            element_repr: Some(S::Record(vec![
                ("x".into(), S::Float),
                ("ok".into(), S::Bool),
            ])),
            elements: vec![],
        };
        assert!(validate_ordinary_callback_input(&value, &wrong, &sig).is_err());
    }
    #[test]
    fn nested_record_and_tensor_results_preserve_independent_witnesses() {
        let length = aevia_dim::Dim::base("Length");
        let time = aevia_dim::Dim::base("Time");
        let dim_float = |dim| S::Dim(Box::new(S::Float), dim);
        let result = S::Record(vec![
            ("length".into(), dim_float(length.clone())),
            (
                "samples".into(),
                S::Tensor {
                    rank: Some(1),
                    shape: None,
                    elem: Box::new(dim_float(time.clone())),
                },
            ),
            ("ok".into(), S::Bool),
        ]);
        let value = Val::Record(vec![
            ("length".into(), Val::Num(Num::Float(2.0))),
            (
                "samples".into(),
                Val::Tensor {
                    shape: vec![2],
                    data: vec![Val::Num(Num::Float(1.0)), Val::Num(Num::Float(3.0))],
                },
            ),
            ("ok".into(), Val::Bool(true)),
        ]);
        let tensor_witness = |dim| {
            W::Tensor {
                dimension: Some(dim),
                element: None,
                element_repr: Some(S::Float),
                elements: vec![],
            }
        };
        let witness = W::Record(vec![
            ("length".into(), W::Scalar(length)),
            ("samples".into(), tensor_witness(time.clone())),
            ("ok".into(), W::Unknown),
        ]);
        let mock = Arc::new(Mock {
            value: value.clone(),
            witness: witness.clone(),
            result: result.clone(),
        });
        let adapter = CallbackAdapter {
            callback: mock,
            signature: crate::Sig {
                params: vec![],
                ret: result.clone(),
                variadic: None,
            },
            session: SessionId(0),
        };
        let raw = adapter.call(&[]).expect("validated record");
        let Value::Record(record) = raw else {
            panic!("record")
        };
        let Value::Tensor(samples) = &record
            .fields
            .iter()
            .find(|(name, _)| name == "samples")
            .unwrap()
            .1
        else {
            panic!("tensor")
        };
        assert_eq!(
            samples.elem,
            crate::registry::to_type_expr(&dim_float(time.clone()))
        );
        let bad = W::Record(vec![
            ("length".into(), W::Unknown),
            ("samples".into(), tensor_witness(time)),
            ("ok".into(), W::Unknown),
        ]);
        assert!(validate_callback_result(&value, &bad, &result).is_err());
    }
    #[test]
    fn empty_structured_tensors_need_explicit_schema_evidence() {
        let result = S::Tensor {
            rank: Some(1),
            shape: None,
            elem: Box::new(S::Record(vec![("x".into(), S::Float)])),
        };
        let value = Val::Tensor {
            shape: vec![0],
            data: vec![],
        };
        let witness = W::Tensor {
            dimension: None,
            element: None,
            element_repr: None,
            elements: vec![],
        };
        assert!(validate_callback_result(&value, &witness, &result).is_err());
        let proof = W::Tensor {
            dimension: None,
            element: Some(Box::new(W::Record(vec![(
                "x".into(),
                W::Scalar(aevia_dim::Dim::one()),
            )]))),
            element_repr: Some(S::Record(vec![("x".into(), S::Float)])),
            elements: vec![],
        };
        assert!(validate_callback_result(&value, &proof, &result).is_ok());
        let wrong = W::Tensor {
            dimension: None,
            element: Some(Box::new(W::Record(vec![("x".into(), W::Unknown)]))),
            element_repr: Some(S::Record(vec![("x".into(), S::Float)])),
            elements: vec![],
        };
        assert!(validate_callback_result(&value, &wrong, &result).is_err());
    }

    #[test]
    fn refined_callback_extents_are_checked_for_values_and_empty_nested_schemas() {
        let inner = S::Tensor {
            rank: Some(1),
            shape: Some(vec![2]),
            elem: Box::new(S::Float),
        };
        let witness = W::Tensor {
            dimension: Some(aevia_dim::Dim::one()),
            element: Some(Box::new(W::Scalar(aevia_dim::Dim::one()))),
            element_repr: Some(S::Float),
            elements: vec![],
        };
        assert!(callback_schema_proves(&inner, &inner, &witness));
        let wrong = S::Tensor {
            rank: Some(1),
            shape: Some(vec![3]),
            elem: Box::new(S::Float),
        };
        assert!(!callback_schema_proves(&inner, &wrong, &witness));
        let rank_only = S::Tensor {
            rank: Some(1),
            shape: None,
            elem: Box::new(S::Float),
        };
        assert!(!callback_schema_proves(&inner, &rank_only, &witness));
        let payload = Val::Tensor {
            shape: vec![3],
            data: vec![Val::Num(Num::Float(0.0)); 3],
        };
        assert!(validate_callback_result(&payload, &witness, &inner).is_err());
    }
}

#[cfg(test)]
mod backend_scalar_handle_input_tests {
    use super::attach_erased_empty_handle_schema;
    use super::backend_scalar_handle_tensor;
    use crate::Num;
    use crate::SigType;
    use crate::Val;
    use rssn::kernel::signature::TypeExpr;
    use rssn::kernel::value::OpaqueValue;
    use rssn::kernel::value::TensorValue;
    use rssn::kernel::value::Value;
    const KIND: &str = "rssn/native/backend-scalar/v1";
    fn handle() -> Value {
        let mut bytes = 1_u64.to_le_bytes().to_vec();
        bytes.extend_from_slice(&1_u64.to_le_bytes());
        Value::Opaque(OpaqueValue {
            kind: KIND.into(),
            bytes,
        })
    }
    fn signature(rank: usize) -> SigType {
        SigType::Tensor {
            rank: Some(rank),
            shape: None,
            elem: Box::new(SigType::Opaque(KIND.into())),
        }
    }
    fn tensor(data: Vec<Value>) -> Value {
        Value::Tensor(TensorValue {
            shape: vec![data.len()],
            elem: TypeExpr::Opaque(KIND.into()),
            data,
        })
    }

    #[test]
    fn only_an_erased_empty_tensor_can_take_the_expected_handle_kind() {
        use crate::witness::DimensionWitness as W;

        let witness = |element_repr| {
            W::Tensor {
                dimension: Some(aevia_dim::Dim::one()),
                element: None,
                element_repr,
                elements: vec![],
            }
        };
        let empty = |elem, shape| {
            Value::Tensor(TensorValue {
                shape,
                elem,
                data: vec![],
            })
        };
        let mut erased = empty(TypeExpr::Real, vec![0]);
        attach_erased_empty_handle_schema(&mut erased, &witness(None), KIND);
        assert!(backend_scalar_handle_tensor(&erased, &signature(1)));
        assert!(!backend_scalar_handle_tensor(&erased, &signature(2)));
        let mut numeric = empty(TypeExpr::Real, vec![0]);
        attach_erased_empty_handle_schema(&mut numeric, &witness(Some(SigType::Real)), KIND);
        assert!(!backend_scalar_handle_tensor(&numeric, &signature(1)));
        let mut wrong_kind = empty(TypeExpr::Opaque("rssn/native/another/v1".into()), vec![0]);
        attach_erased_empty_handle_schema(&mut wrong_kind, &witness(None), KIND);
        assert!(!backend_scalar_handle_tensor(&wrong_kind, &signature(1)));
    }

    #[test]
    fn native_scalar_handle_exception_rejects_mixed_numeric_forged_and_malformed_tensors() {
        let valid = tensor(vec![handle(), handle()]);
        assert!(backend_scalar_handle_tensor(&valid, &signature(1)));
        assert!(!backend_scalar_handle_tensor(
            &tensor(vec![handle(), Value::Float(1.0)]),
            &signature(1)
        ));
        assert!(!backend_scalar_handle_tensor(&valid, &signature(2)));
        let constrained = SigType::Tensor {
            rank: Some(1),
            shape: Some(vec![3]),
            elem: Box::new(SigType::Opaque(KIND.into())),
        };
        assert!(!backend_scalar_handle_tensor(&valid, &constrained));
        assert!(!backend_scalar_handle_tensor(
            &valid,
            &SigType::Tensor {
                rank: Some(1),
                shape: None,
                elem: Box::new(SigType::Dyn)
            }
        ));
        for (kind, bytes) in [
            ("rssn/native/backend/v1", vec![1; 16]),
            (KIND, vec![1; 15]),
            (KIND, vec![0; 16]),
        ] {
            assert!(!backend_scalar_handle_tensor(
                &tensor(vec![Value::Opaque(OpaqueValue {
                    kind: kind.into(),
                    bytes
                })]),
                &signature(1)
            ));
        }
        let mut wrong_schema = valid.clone();
        if let Value::Tensor(t) = &mut wrong_schema {
            t.elem = TypeExpr::Float;
        }
        assert!(!backend_scalar_handle_tensor(&wrong_schema, &signature(1)));
        let mut wrong_shape = valid;
        if let Value::Tensor(t) = &mut wrong_shape {
            t.shape = vec![3];
        }
        assert!(!backend_scalar_handle_tensor(&wrong_shape, &signature(1)));
    }
    #[test]
    fn checked_bridge_passes_real_opaque_reference_columns_to_native_compilation() {
        use crate::witness::DimensionWitness as W;
        let kernel = crate::kernel();
        let scalar = |value: f64, dim: aevia_dim::Dim| {
            kernel
                .call_with_witnesses(
                    "num_backend_reference",
                    &[Val::Num(Num::Float(value))],
                    &[W::Scalar(dim)],
                )
                .unwrap()
                .0
        };
        let backend = kernel
            .call_with_witnesses("num_backend_interpreter", &[], &[])
            .unwrap()
            .0;
        let x = scalar(2.0, aevia_dim::Dim::base("Length"));
        let output = scalar(3.0, aevia_dim::Dim::base("Time"));
        let vector_witness = W::Tensor {
            dimension: Some(aevia_dim::Dim::one()),
            element: None,
            element_repr: None,
            elements: vec![],
        };
        let handle_vector_witness = W::Tensor {
            dimension: Some(aevia_dim::Dim::one()),
            element: None,
            element_repr: None,
            elements: vec![],
        };
        let compiled = kernel
            .call_with_witnesses(
                "num_backend_compile",
                &[
                    backend,
                    Val::Str("x*x".into()),
                    Val::list(vec![Val::Str("x".into())]),
                    Val::list(vec![x]),
                    output,
                    Val::Num(Num::Int(1000.into())),
                ],
                &[
                    W::Unknown,
                    W::Unknown,
                    vector_witness,
                    handle_vector_witness.clone(),
                    W::Unknown,
                    W::Scalar(aevia_dim::Dim::one()),
                ],
            )
            .unwrap()
            .0;
        let point = scalar(4.0, aevia_dim::Dim::base("Length"));
        let (value, witness) = kernel
            .call_with_witnesses(
                "num_backend_call",
                &[compiled, Val::list(vec![point])],
                &[W::Unknown, handle_vector_witness],
            )
            .unwrap();
        assert_eq!(value, Val::Num(Num::Float(12.0)));
        assert_eq!(witness, W::Scalar(aevia_dim::Dim::base("Time")));
    }
}

#[cfg(test)]
mod nonmetric_tensor_input_tests {
    use super::closed_nonmetric_tensor;
    use crate::SigType;
    use rssn::kernel::signature::TypeExpr;
    use rssn::kernel::value::TensorValue;
    use rssn::kernel::value::Value;
    fn signature(elem: SigType) -> SigType {
        SigType::Tensor {
            rank: Some(1),
            shape: Some(vec![2]),
            elem: Box::new(elem),
        }
    }
    #[test]
    fn empty_string_schema_comes_from_an_independent_element_witness() {
        use crate::witness::DimensionWitness as W;
        let schema = SigType::Tensor {
            rank: Some(1),
            shape: Some(vec![0]),
            elem: Box::new(SigType::Str),
        };
        let mut value = Value::Tensor(TensorValue {
            shape: vec![0],
            elem: TypeExpr::Real,
            data: vec![],
        });
        assert!(!closed_nonmetric_tensor(&value, &schema));
        let proof = W::Tensor {
            dimension: Some(aevia_dim::Dim::one()),
            element: Some(Box::new(W::Unknown)),
            element_repr: Some(SigType::Str),
            elements: vec![],
        };
        crate::witness::attach(&mut value, &proof, &schema).unwrap();
        assert!(closed_nonmetric_tensor(&value, &schema));
    }
    #[test]
    fn closed_primitive_arrays_require_actual_cells_and_exact_schema_shape() {
        let strings = Value::Tensor(TensorValue {
            shape: vec![2],
            elem: TypeExpr::String,
            data: vec![Value::String("x".into()), Value::String("t".into())],
        });
        let boolean = Value::Tensor(TensorValue {
            shape: vec![2],
            elem: TypeExpr::Bool,
            data: vec![Value::Bool(true), Value::Bool(false)],
        });
        assert!(closed_nonmetric_tensor(&strings, &signature(SigType::Str)));
        assert!(closed_nonmetric_tensor(&boolean, &signature(SigType::Bool)));
        assert!(!closed_nonmetric_tensor(
            &strings,
            &signature(SigType::Float)
        ));
        assert!(!closed_nonmetric_tensor(&strings, &signature(SigType::Dyn)));
        assert!(!closed_nonmetric_tensor(
            &strings,
            &signature(SigType::Bool)
        ));
        let mut mixed = strings.clone();
        if let Value::Tensor(t) = &mut mixed {
            t.data[1] = Value::Float(1.0);
        }
        assert!(!closed_nonmetric_tensor(&mixed, &signature(SigType::Str)));
        let mut malformed = strings;
        if let Value::Tensor(t) = &mut malformed {
            t.shape = vec![1, 2];
        }
        assert!(!closed_nonmetric_tensor(
            &malformed,
            &signature(SigType::Str)
        ));
        let mut wrong_schema = boolean;
        if let Value::Tensor(t) = &mut wrong_schema {
            t.elem = TypeExpr::Float;
        }
        assert!(!closed_nonmetric_tensor(
            &wrong_schema,
            &signature(SigType::Bool)
        ));
    }
}

#[cfg(test)]
mod ordinary_native_callback_arguments {
    use super::supported_callback_schema;
    use super::validate_ordinary_callback_input;
    use crate::SigType as S;
    use crate::Val;
    use crate::witness::DimensionWitness as W;
    fn handle(
        kind: &str,
        scope: u64,
        id: u64,
    ) -> Val {
        let mut bytes = scope.to_le_bytes().to_vec();
        bytes.extend(id.to_le_bytes());
        Val::Opaque {
            kind: kind.into(),
            bytes,
        }
    }
    #[test]
    fn ordinary_native_envelopes_require_exact_kind_shape_and_nonzero_identifiers() {
        let kind = "rssn/native/analysis/jacobian/v1";
        let schema = S::Opaque(kind.into());
        let valid = handle(kind, 1, 2);
        assert!(validate_ordinary_callback_input(&valid, &W::Unknown, &schema).is_ok());
        assert!(!supported_callback_schema(&schema));
        for invalid in [
            handle(kind, 0, 2),
            handle(kind, 1, 0),
            handle("rssn/native/analysis/mass/v1", 1, 2),
            handle("User/State", 1, 2),
            Val::Opaque {
                kind: kind.into(),
                bytes: vec![1; 15],
            },
        ] {
            assert!(validate_ordinary_callback_input(&invalid, &W::Unknown, &schema).is_err());
        }
        let tensor = S::Tensor {
            rank: Some(1),
            shape: Some(vec![1]),
            elem: Box::new(schema.clone()),
        };
        let proof = W::Tensor {
            dimension: None,
            element: None,
            element_repr: Some(schema.clone()),
            elements: vec![],
        };
        assert!(
            validate_ordinary_callback_input(
                &Val::Tensor {
                    shape: vec![1],
                    data: vec![valid.clone()]
                },
                &proof,
                &tensor
            )
            .is_ok()
        );
        assert!(
            validate_ordinary_callback_input(
                &Val::Tensor {
                    shape: vec![0],
                    data: vec![valid]
                },
                &proof,
                &tensor
            )
            .is_err()
        );
        let empty = S::Tensor {
            rank: Some(1),
            shape: Some(vec![0]),
            elem: Box::new(schema),
        };
        assert!(
            validate_ordinary_callback_input(
                &Val::Tensor {
                    shape: vec![0],
                    data: vec![]
                },
                &proof,
                &empty
            )
            .is_ok()
        );
        assert!(
            validate_ordinary_callback_input(
                &Val::Tensor {
                    shape: vec![0],
                    data: vec![]
                },
                &W::Unknown,
                &empty
            )
            .is_err()
        );
    }
}
