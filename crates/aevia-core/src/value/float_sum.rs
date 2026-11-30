//! Exact binary64 accumulation with one round-to-nearest-even conversion.

#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "limb bounds follow from the IEEE binary64 encoding and the iterator length"
)]

use std::cmp::Ordering::Equal;
use std::cmp::Ordering::Greater;
use std::cmp::Ordering::Less;

// The largest finite binary64 value occupies 2098 bits in units of 2^-1074.
// An addressable tensor adds at most usize::BITS more bits.
const LIMBS: usize = (2098 + usize::BITS as usize).div_ceil(64);
const FRACTION_MASK: u64 = (1 << 52) - 1;
const SIGN_BIT: u64 = 1 << 63;

type Magnitude = [u64; LIMBS];

/// Sum the represented binary values exactly. The two unsigned magnitudes
/// make cancellation and merging integer operations, regardless of grouping.
pub struct FloatSum {
    positive: Magnitude,
    negative: Magnitude,
    special: u8,
}

impl FloatSum {
    pub const fn new() -> Self {
        Self {
            positive: [0; LIMBS],
            negative: [0; LIMBS],
            special: 0,
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the low word is extracted deliberately"
    )]
    pub fn add(
        &mut self,
        value: f64,
    ) {
        let bits = value.to_bits();
        let exponent = ((bits >> 52) & 0x7ff) as usize;
        let negative = bits & SIGN_BIT != 0;
        let fraction = bits & FRACTION_MASK;
        if exponent == 0x7ff {
            self.special |= if fraction != 0 {
                4
            } else if negative {
                2
            } else {
                1
            };
            return;
        }
        let significand = if exponent == 0 {
            fraction
        } else {
            fraction | (1 << 52)
        };
        let shift = exponent.saturating_sub(1);
        let words = if negative {
            &mut self.negative
        } else {
            &mut self.positive
        };
        let wide = u128::from(significand) << (shift % 64);
        let index = shift / 64;
        let (low, carry) = words[index].overflowing_add(wide as u64);
        let (high, carry) = words[index + 1].carrying_add((wide >> 64) as u64, carry);
        words[index] = low;
        words[index + 1] = high;
        if carry {
            carry_one(&mut words[index + 2..]);
        }
    }

    pub fn merged(
        mut self,
        other: &Self,
    ) -> Self {
        for (destination, source) in [
            (&mut self.positive, &other.positive),
            (&mut self.negative, &other.negative),
        ] {
            let mut carry = false;
            for (word, &part) in destination.iter_mut().zip(source) {
                (*word, carry) = word.carrying_add(part, carry);
            }
            debug_assert!(!carry);
        }
        self.special |= other.special;
        self
    }

    pub fn finish(mut self) -> f64 {
        match self.special {
            | 0 => {},
            | 1 => return f64::INFINITY,
            | 2 => return f64::NEG_INFINITY,
            | _ => return f64::NAN,
        }

        let (large, small, sign) = match self.positive.iter().rev().cmp(self.negative.iter().rev())
        {
            | Greater => (&mut self.positive, &self.negative, 0),
            | Less => (&mut self.negative, &self.positive, SIGN_BIT),
            | Equal => return 0.0,
        };
        let mut borrow = false;
        for (word, &part) in large.iter_mut().zip(small) {
            (*word, borrow) = word.borrowing_sub(part, borrow);
        }
        round(large, sign)
    }
}

#[expect(
    clippy::single_call_fn,
    reason = "rare carry propagation stays outside the common update"
)]
fn carry_one(words: &mut [u64]) {
    for word in words {
        *word = word.wrapping_add(1);
        if *word != 0 {
            return;
        }
    }
    debug_assert!(false, "tensor sum exceeded its accumulator");
}

#[expect(
    clippy::single_call_fn,
    reason = "keeps IEEE encoding separate from magnitude subtraction"
)]
fn round(
    words: &Magnitude,
    sign: u64,
) -> f64 {
    let Some(index) = words.iter().rposition(|&word| word != 0) else {
        return 0.0;
    };
    let highest = 64 * index + (63 - words[index].leading_zeros() as usize);
    if highest < 52 {
        return f64::from_bits(sign | words[0]);
    }

    let cut = highest - 52;
    let index = cut / 64;
    let offset = cut % 64;
    let mut significand = words[index] >> offset;
    if offset != 0 {
        significand |= words.get(index + 1).copied().unwrap_or(0) << (64 - offset);
    }
    if cut != 0 {
        let half_bit = cut - 1;
        let index = half_bit / 64;
        let half = 1_u64 << (half_bit % 64);
        let sticky = words[index] & (half - 1) != 0 || words[..index].iter().any(|&word| word != 0);
        if words[index] & half != 0 && (sticky || significand & 1 != 0) {
            significand += 1;
        }
    }
    // Adding the full significand handles a carry into the exponent and
    // rounding into infinity. Large exact totals can already exceed the range.
    if highest >= 2098 {
        return f64::from_bits(sign | (0x7ff << 52));
    }
    f64::from_bits(sign | (((highest as u64 - 52) << 52) + significand))
}

/// Preserves singleton bits and otherwise rounds only the exact total.
pub fn sum_f64(mut values: impl ExactSizeIterator<Item = f64>) -> f64 {
    match values.len() {
        | 0 => return 0.0,
        | 1 => return values.next().unwrap_or(0.0),
        | 2 => {
            let sum = values.next().unwrap_or(0.0) + values.next().unwrap_or(0.0);
            return if sum.is_nan() {
                f64::NAN
            } else if sum == 0.0 {
                0.0
            } else {
                sum
            };
        },
        | _ => {},
    }
    accumulate(values).finish()
}

pub fn accumulate(values: impl Iterator<Item = f64>) -> FloatSum {
    let mut sum = FloatSum::new();
    for value in values {
        sum.add(value);
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::accumulate;
    use super::sum_f64;

    #[test]
    fn exact_cancellation_and_rounding_boundaries() {
        let tiny = f64::from_bits(1);
        let half_ulp = f64::from_bits(0x3ca0_0000_0000_0000);
        let one_up = f64::from_bits(1.0_f64.to_bits() + 1);
        for values in [
            [f64::MAX, f64::MAX, -f64::MAX, -f64::MAX, tiny],
            [tiny, -f64::MAX, f64::MAX, -f64::MAX, f64::MAX],
        ] {
            assert_eq!(sum_f64(values.into_iter()).to_bits(), 1);
            let [a, b, c, d, e] = values;
            assert_eq!(
                accumulate([c, d, e].into_iter())
                    .merged(&accumulate([a, b].into_iter()))
                    .finish()
                    .to_bits(),
                1
            );
        }
        assert_eq!(
            sum_f64([1.0, half_ulp, 0.0].into_iter()).to_bits(),
            1.0_f64.to_bits()
        );
        assert_eq!(
            sum_f64([1.0, half_ulp, tiny].into_iter()).to_bits(),
            one_up.to_bits()
        );
        assert_eq!(
            sum_f64([one_up, half_ulp, 0.0].into_iter()).to_bits(),
            one_up.to_bits() + 1
        );
        assert!(sum_f64([f64::MAX, f64::MAX, 1.0].into_iter()).is_infinite());
        assert!(sum_f64([f64::INFINITY, f64::NEG_INFINITY, 0.0].into_iter()).is_nan());
        assert_eq!(sum_f64([-0.0].into_iter()).to_bits(), (-0.0_f64).to_bits());
    }
}
