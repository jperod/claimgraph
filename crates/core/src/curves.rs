//! Curves, and the repeatable random numbers that draw from them.
//!
//! Every curve answers one question: which value sits `z` standard deviations from the middle of a normal curve?
//! That makes shared causes simple, because they only have to move `z`.
//!
//! All functions come from `libm`, so Python and the browser give identical results.

use crate::model::{NamedCurve, Scale};
use crate::solver::find_zero;

/// Distance from the middle of a normal curve to its 10th or 90th percentile.
pub const RANGE_EDGE: f64 = 1.281_551_565_544_600_4;

#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    /// A normal curve on `scale`, with its own width on each side of the middle. The widths are on that scale;
    /// the middle is kept as entered, so that it comes back without rounding.
    Range {
        scale: Scale,
        middle: f64,
        width_below: f64,
        width_above: f64,
    },
    Beta {
        alpha: f64,
        beta: f64,
    },
}

impl Curve {
    /// The curve whose 10th, 50th and 90th percentiles are the three numbers given.
    pub fn from_range(scale: Scale, low: f64, middle: f64, high: f64) -> Result<Self, String> {
        if !(low < middle && middle < high) {
            return Err("low, middle and high must rise".into());
        }
        let [low, centre, high] = [low, middle, high].map(|value| to_scale(scale, value));
        if !(low.is_finite() && high.is_finite()) {
            return Err(match scale {
                Scale::Share => "a share must stay between 0% and 100%, both excluded".into(),
                _ => "a positive number must stay above zero".to_string(),
            });
        }
        Ok(Self::Range {
            scale,
            middle,
            width_below: (centre - low) / RANGE_EDGE,
            width_above: (high - centre) / RANGE_EDGE,
        })
    }

    /// `unit_scale` converts the numbers as entered (say, percent) to plain numbers.
    pub fn from_named(named: &NamedCurve, unit_scale: f64) -> Result<Self, String> {
        let symmetric = |scale, middle, width: f64| {
            if width > 0.0 {
                Ok(Self::Range { scale, middle, width_below: width, width_above: width })
            } else {
                Err("the standard deviation must be above zero".to_string())
            }
        };
        match *named {
            NamedCurve::Normal { mean, standard_deviation } => {
                symmetric(Scale::Plain, mean * unit_scale, standard_deviation * unit_scale)
            }
            NamedCurve::LogNormal { median, .. } if median <= 0.0 => {
                Err("the median of a log-normal curve must be above zero".into())
            }
            NamedCurve::LogNormal { median, log_standard_deviation } => {
                symmetric(Scale::Positive, median * unit_scale, log_standard_deviation)
            }
            NamedCurve::Beta { alpha, beta } if alpha > 0.0 && beta > 0.0 => Ok(Self::Beta { alpha, beta }),
            NamedCurve::Beta { .. } => Err("alpha and beta must be above zero".into()),
        }
    }

    /// The same curve moved to a new middle, keeping its width.
    pub fn moved_to(&self, new_middle: f64) -> Result<Self, String> {
        match self {
            Self::Range { scale, width_below, width_above, .. } => {
                if !to_scale(*scale, new_middle).is_finite() {
                    return Err("the new middle is outside the metric's scale".into());
                }
                Ok(Self::Range {
                    scale: *scale,
                    middle: new_middle,
                    width_below: *width_below,
                    width_above: *width_above,
                })
            }
            Self::Beta { .. } => Err("a beta curve can't be moved by its middle alone".into()),
        }
    }

    /// The value `z` standard deviations from the middle.
    pub fn at(&self, z: f64) -> f64 {
        match *self {
            Self::Range { middle, .. } if z == 0.0 => middle,
            Self::Range { scale, middle, width_below, width_above } => {
                let moved = to_scale(scale, middle) + z * if z < 0.0 { width_below } else { width_above };
                match scale {
                    Scale::Plain => moved,
                    Scale::Positive => libm::exp(moved),
                    Scale::Share => 1.0 / (1.0 + libm::exp(-moved)),
                }
            }
            Self::Beta { alpha, beta } => beta_quantile(normal_share_below(z), alpha, beta),
        }
    }
}

fn to_scale(scale: Scale, value: f64) -> f64 {
    match scale {
        Scale::Plain => value,
        Scale::Positive => libm::log(value),
        Scale::Share => libm::log(value / (1.0 - value)),
    }
}

/// Share of a standard normal curve that lies below `z`.
pub fn normal_share_below(z: f64) -> f64 {
    0.5 * libm::erfc(-z / core::f64::consts::SQRT_2)
}

/// The `z` with the given share of a standard normal curve below it (Wichura's algorithm AS 241).
pub fn normal_quantile(share: f64) -> f64 {
    let ratio = |r: f64, top: [f64; 8], bottom: [f64; 7]| {
        let up = top.iter().rev().fold(0.0, |sum, c| sum * r + c);
        let down = bottom.iter().rev().fold(0.0, |sum, c| sum * r + c) * r + 1.0;
        up / down
    };
    let q = share - 0.5;
    if q.abs() <= 0.425 {
        return q * ratio(
            0.180625 - q * q,
            [
                3.387_132_872_796_366_5,
                133.141_667_891_784_38,
                1_971.590_950_306_551_3,
                13_731.693_765_509_46,
                45_921.953_931_549_87,
                67_265.770_927_008_7,
                33_430.575_583_588_13,
                2_509.080_928_730_122_7,
            ],
            [
                42.313_330_701_600_91,
                687.187_007_492_057_9,
                5_394.196_021_424_751,
                21_213.794_301_586_597,
                39_307.895_800_092_71,
                28_729.085_735_721_943,
                5_226.495_278_852_545,
            ],
        );
    }
    let r = libm::sqrt(-libm::log(if q < 0.0 { share } else { 1.0 - share }));
    let distance = if r <= 5.0 {
        ratio(
            r - 1.6,
            [
                1.423_437_110_749_683_5,
                4.630_337_846_156_546,
                5.769_497_221_460_691,
                3.647_848_324_763_204_5,
                1.270_458_252_452_368_4,
                0.241_780_725_177_450_6,
                0.022_723_844_989_269_184,
                7.745_450_142_783_414e-4,
            ],
            [
                2.053_191_626_637_759,
                1.676_384_830_183_803_8,
                0.689_767_334_985_1,
                0.148_103_976_427_480_08,
                0.015_198_666_563_616_457,
                5.475_938_084_995_345e-4,
                1.050_750_071_644_416_9e-9,
            ],
        )
    } else {
        ratio(
            r - 5.0,
            [
                6.657_904_643_501_103,
                5.463_784_911_164_114,
                1.784_826_539_917_291_3,
                0.296_560_571_828_504_87,
                0.026_532_189_526_576_124,
                0.001_242_660_947_388_078_4,
                2.711_555_568_743_487_6e-5,
                2.010_334_399_292_288_1e-7,
            ],
            [
                0.599_832_206_555_888,
                0.136_929_880_922_735_8,
                0.014_875_361_290_850_615,
                7.868_691_311_456_133e-4,
                1.846_318_317_510_054_8e-5,
                1.421_511_758_316_446e-7,
                2.044_263_103_389_939_8e-15,
            ],
        )
    };
    if q < 0.0 { -distance } else { distance }
}

/// Share of a beta curve that lies below `x`.
fn beta_share_below(x: f64, alpha: f64, beta: f64) -> f64 {
    if x <= 0.0 || x >= 1.0 {
        return if x <= 0.0 { 0.0 } else { 1.0 };
    }
    // The fraction converges quickly only on this side; the other side follows by symmetry.
    if x > (alpha + 1.0) / (alpha + beta + 2.0) {
        1.0 - beta_fraction(1.0 - x, beta, alpha)
    } else {
        beta_fraction(x, alpha, beta)
    }
}

/// The share below `x` as a continued fraction (Lentz's method).
fn beta_fraction(x: f64, alpha: f64, beta: f64) -> f64 {
    let front = libm::exp(
        libm::lgamma(alpha + beta) - libm::lgamma(alpha) - libm::lgamma(beta)
            + alpha * libm::log(x)
            + beta * libm::log(1.0 - x),
    ) / alpha;
    let away_from_zero = |v: f64| if v.abs() < 1e-300 { 1e-300 } else { v };
    let mut c = 1.0;
    let mut d = 1.0 / away_from_zero(1.0 - (alpha + beta) * x / (alpha + 1.0));
    let mut fraction = d;
    for step in 1..300 {
        let m = f64::from(step);
        let even = m * (beta - m) * x / ((alpha + 2.0 * m - 1.0) * (alpha + 2.0 * m));
        let odd = -(alpha + m) * (alpha + beta + m) * x / ((alpha + 2.0 * m) * (alpha + 2.0 * m + 1.0));
        let mut change = 1.0;
        for term in [even, odd] {
            d = 1.0 / away_from_zero(1.0 + term * d);
            c = away_from_zero(1.0 + term / c);
            change = c * d;
            fraction *= change;
        }
        if (change - 1.0).abs() < 1e-14 {
            break;
        }
    }
    front * fraction
}

fn beta_quantile(share: f64, alpha: f64, beta: f64) -> f64 {
    let gap = |tried: &[f64]| vec![beta_share_below(tried[0], alpha, beta) - share];
    find_zero(vec![0.0], vec![1.0], vec![-share], vec![1.0 - share], gap).0[0]
}

/// A repeatable stream of standard normal numbers.
///
/// Each stream depends only on the seed and its own name. Adding an assumption therefore leaves the draws of all
/// others unchanged, and a changed number is not drowned out by new randomness.
#[derive(Clone, Copy)]
pub struct Stream(u64);

impl Stream {
    pub fn new(seed: u64, name: &str) -> Self {
        // FNV-1a turns the name into a number.
        let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        Self(mix(hash ^ mix(seed)))
    }

    /// A number strictly between 0 and 1.
    pub fn uniform(self, index: u64) -> f64 {
        let bits = mix(self.0.wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        ((bits >> 12) as f64 + 0.5) / (1_u64 << 52) as f64
    }

    pub fn normal(self, index: u64) -> f64 {
        normal_quantile(self.uniform(index))
    }
}

/// SplitMix64's mixing step.
fn mix(mut bits: u64) -> u64 {
    bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    bits ^ (bits >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tolerance: f64) {
        assert!((a - b).abs() < tolerance, "{a} is not within {tolerance} of {b}");
    }

    #[test]
    fn a_range_returns_its_own_three_numbers() {
        for (scale, low, middle, high) in [
            (Scale::Plain, 0.10, 0.178, 0.21),
            (Scale::Positive, 1.2, 1.8, 3.0),
            (Scale::Share, 0.20, 0.40, 0.80),
        ] {
            let curve = Curve::from_range(scale, low, middle, high).unwrap();
            close(curve.at(-RANGE_EDGE), low, 1e-12);
            assert_eq!(curve.at(0.0), middle);
            close(curve.at(RANGE_EDGE), high, 1e-12);
        }
    }

    #[test]
    fn moving_the_middle_keeps_the_width() {
        let curve = Curve::from_range(Scale::Plain, 1.0, 2.0, 4.0).unwrap().moved_to(10.0).unwrap();
        close(curve.at(-RANGE_EDGE), 9.0, 1e-12);
        close(curve.at(RANGE_EDGE), 12.0, 1e-12);
    }

    #[test]
    fn refuses_impossible_ranges() {
        assert!(Curve::from_range(Scale::Plain, 3.0, 2.0, 4.0).is_err());
        assert!(Curve::from_range(Scale::Positive, 0.0, 2.0, 4.0).is_err());
        assert!(Curve::from_range(Scale::Share, 0.2, 0.5, 1.0).is_err());
    }

    #[test]
    fn normal_quantile_undoes_the_normal_curve() {
        for z in [-7.0, -3.0, -1.0, 0.0, 0.5, 2.0, 5.0] {
            close(normal_quantile(normal_share_below(z)), z, 1e-8);
        }
        close(normal_quantile(0.9), RANGE_EDGE, 1e-14);
    }

    #[test]
    fn beta_matches_known_values() {
        // Beta(2, 3) has 0.6875 of its area below 0.5. Beta(1, 1) is flat.
        close(beta_share_below(0.5, 2.0, 3.0), 0.6875, 1e-12);
        close(beta_quantile(0.6875, 2.0, 3.0), 0.5, 1e-10);
        close(beta_quantile(0.3, 1.0, 1.0), 0.3, 1e-10);
    }

    #[test]
    fn streams_are_standard_normal_and_independent() {
        let (a, b) = (Stream::new(1, "a"), Stream::new(1, "b"));
        let count = 100_000_u64;
        let mean = |f: &dyn Fn(u64) -> f64| (0..count).map(f).sum::<f64>() / count as f64;
        close(mean(&|i| a.normal(i)), 0.0, 0.015);
        close(mean(&|i| a.normal(i).powi(2)), 1.0, 0.02);
        close(mean(&|i| a.normal(i) * b.normal(i)), 0.0, 0.015);
        assert_eq!(a.normal(5), Stream::new(1, "a").normal(5));
    }
}
