use std::cmp::Ordering;

use malachite_base::{num::conversion::traits::RoundingInto, rounding_modes::RoundingMode};
use num_bigint::{BigInt, BigUint, Sign};
use num_integer::Integer;
use num_traits::{ToPrimitive, Zero};

const MANTISSA: i64 = 53;
const LOWEST: i64 = -1074;
const HIGHEST: i64 = 971;

pub struct Rational {
    negative: bool,
    top: BigUint,
    bottom: BigUint,
}

#[derive(Debug, PartialEq)]
pub struct NotANumber;

impl Rational {
    pub fn from_integers_ref(top: &BigInt, bottom: &BigInt) -> Self {
        assert!(!bottom.is_zero(), "division by zero");
        Self {
            negative: (top.sign() == Sign::Minus) != (bottom.sign() == Sign::Minus),
            top: top.magnitude().clone(),
            bottom: bottom.magnitude().clone(),
        }
    }

    pub fn into_numerator_and_denominator(self) -> (BigUint, BigUint) {
        let shared = self.top.gcd(&self.bottom);
        (self.top / &shared, self.bottom / shared)
    }

    fn size(&self) -> f64 {
        if self.top.is_zero() {
            return 0.0;
        }
        let bits = |number: &BigUint| i64::try_from(number.bits()).unwrap_or(i64::MAX / 2);
        let difference = bits(&self.top) - bits(&self.bottom);
        let mut exponent = (difference - MANTISSA).max(LOWEST);
        loop {
            let (mut top, mut bottom) = (self.top.clone(), self.bottom.clone());
            if exponent < 0 {
                top <<= exponent.unsigned_abs();
            } else {
                bottom <<= exponent.unsigned_abs();
            }
            let (whole, rest) = top.div_rem(&bottom);
            if whole.bits() > MANTISSA.unsigned_abs() {
                exponent += 1;
                continue;
            }
            let mut whole = whole.to_u64().unwrap_or(u64::MAX);
            let up = match (rest << 1_u32).cmp(&bottom) {
                Ordering::Less => false,
                Ordering::Equal => whole % 2 == 1,
                Ordering::Greater => true,
            };
            whole += u64::from(up);
            if whole == 1 << MANTISSA {
                whole >>= 1;
                exponent += 1;
            }
            if exponent > HIGHEST {
                return f64::INFINITY;
            }
            let hidden = 1 << (MANTISSA - 1);
            if whole < hidden {
                return f64::from_bits(whole);
            }
            let exponent = (exponent - LOWEST + 1).unsigned_abs();
            return f64::from_bits((exponent << (MANTISSA - 1)) | (whole - hidden));
        }
    }
}

impl RoundingInto<f64> for Rational {
    fn rounding_into(self, _: RoundingMode) -> (f64, Ordering) {
        let size = self.size();
        let value = if self.negative { -size } else { size };
        (value, Ordering::Equal)
    }
}

impl TryFrom<f64> for Rational {
    type Error = NotANumber;

    fn try_from(value: f64) -> Result<Self, NotANumber> {
        if !value.is_finite() {
            return Err(NotANumber);
        }
        let bits = value.abs().to_bits();
        let hidden = 1_u64 << (MANTISSA - 1);
        let power = bits >> (MANTISSA - 1);
        let part = bits & (hidden - 1);
        let mantissa = if power == 0 { part } else { part | hidden };
        let exponent = i64::try_from(power.max(1)).unwrap_or(0) - 1 + LOWEST;
        let mut number = Self {
            negative: value < 0.0,
            top: mantissa.into(),
            bottom: 1_u32.into(),
        };
        if exponent < 0 {
            number.bottom <<= exponent.unsigned_abs();
        } else {
            number.top <<= exponent.unsigned_abs();
        }
        Ok(number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn divided(top: &BigInt, bottom: &BigInt) -> f64 {
        let rational = Rational::from_integers_ref(top, bottom);
        rational.rounding_into(RoundingMode::Nearest).0
    }

    #[test]
    fn small_numbers_divide_like_floats() {
        let mut seed = 7_u64;
        for _ in 0..20_000 {
            let mut next = || {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                i64::try_from(seed >> 12).unwrap() - (1 << 51)
            };
            let (top, bottom) = (next() >> 1, (next() >> 20) | 1);
            let expected = top as f64 / bottom as f64;
            assert_eq!(divided(&top.into(), &bottom.into()), expected, "{top} / {bottom}");
        }
    }

    #[test]
    fn floats_survive_becoming_a_fraction() {
        let mut seed = 3_u64;
        let mut values = vec![
            0.1,
            -2.5,
            f64::MAX,
            f64::MIN,
            f64::MIN_POSITIVE,
            f64::from_bits(1),
            f64::from_bits((1 << 52) - 1),
            1e300,
            -1e-310,
        ];
        for _ in 0..5_000 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            values.extend(Some(f64::from_bits(seed)).filter(|value| value.is_finite()));
        }
        for value in values {
            let sign = if value < 0.0 { Sign::Minus } else { Sign::Plus };
            let rational = Rational::try_from(value).unwrap();
            let (top, bottom) = rational.into_numerator_and_denominator();
            let top = BigInt::from_biguint(sign, top);
            assert_eq!(divided(&top, &bottom.into()), value);
        }
        assert!(Rational::try_from(f64::NAN).is_err());
    }

    #[test]
    fn ties_go_to_the_even_number_and_large_ones_to_infinity() {
        let one = BigInt::from(1);
        let large = BigInt::from((1_u64 << 53) + 1);
        assert_eq!(divided(&large, &one), 9_007_199_254_740_992.0);
        let large = BigInt::from((1_u64 << 53) + 3);
        assert_eq!(divided(&large, &one), 9_007_199_254_740_996.0);
        let huge = BigInt::from(1) << 1024_u32;
        assert_eq!(divided(&huge, &one), f64::INFINITY);
        assert_eq!(divided(&-huge.clone(), &one), f64::NEG_INFINITY);
        assert_eq!(divided(&one, &huge), 2_f64.powi(-1024));
        assert_eq!(divided(&one, &(huge.clone() * &huge)), 0.0);
        assert_eq!(divided(&(huge.clone() * 3), &huge), 3.0);
    }
}
