//! Number traits, unit-typed quantities and 2D geometry. `Number` and its sub-traits make code generic
//! over the primitive numbers, `metric::Metric` is an `f64` tagged with a unit and a magnitude,
//! `geometry` holds `Point`, `Rectangle`, `Circle` and `Span`, and `Math`, got with `as_math()`, holds the maths on a number or a slice,
//! the float functions that std can't call in a `const` among it.

pub use traits::*;

use super::*;
use std::ops::*;
use serde::*;

/// The maths on a value, got from it with `as_math()`, so that `mean`, `median` and `rem_euclid` are not names on every slice and number.
pub struct Math<T> {inner: T}

mod traits {

    use super::*;
    use geometry::*;

    /// `Destruct` is asked for so a generic `const fn` can take the `Attempt` of `from_f64` apart: without it the compiler can't drop an `Attempt<T>` at compile time.
    pub const trait Number: Copy + [const] PartialOrd + [const] Destruct {

        const NAME: &'static str;
        const ZERO: Self;
        const ONE: Self;
        const TWO: Self;

        fn addition(self, other: Self) -> Self;

        fn subtract(self, other: Self) -> Self;

        fn multiply(self, other: Self) -> Self;

        fn divide(self, other: Self) -> Self;
    
        fn into_f64(self) -> f64;

        fn from_f64(value: f64) -> Attempt<Self>;

    }

    pub const trait Natural: Number {}

    pub const trait Integer: Number {

        fn pow10(self) -> f64;

    }

    pub const trait Real: Number {}

    pub const trait Shape<T = u32,const N: usize = 2> where T: [const] Number {

        fn bounds(&self) -> Rectangle<T,N>;

        /// This shape, given relative to the corner of `parent`'s bounds, as it stands where `parent` stands.
        fn out_of(self, parent: &(impl [const] Shape<T,N> + ?Sized)) -> Self where Self: Sized;

        /// The other way: this shape as it stands relative to the corner of `parent`'s bounds.
        fn within(self, parent: &(impl [const] Shape<T,N> + ?Sized)) -> Self where Self: Sized;

        fn centre(&self) -> Point<T,N> {return self.bounds().centre()}

        /// Whether `p` is in the bounds: a shape that does not fill its bounds, a round one say, must give its own.
        fn contains(&self, p: &Point<T,N>) -> bool {return self.bounds().contains(p)}

        fn size(&self) -> Point<T,N> {return self.bounds().size()}

        fn width(&self) -> T {return self.bounds().width()}

        fn height(&self) -> T {return self.bounds().height()}

    }

    /// A physical unit, implemented once for each scale `S` it can be measured on.
    pub const trait Unit<S: Scale>: Copy {
        
        const NAME: &'static str;
        /// Every scale the unit is measured on, the same list whichever `S` it is read through; a saved value's scale is looked up here by name.
        const SCALES: &'static [metric::OnScale];
    
    }

    /// A family of magnitudes, such as the SI prefixes, given as parallel lists with one entry per member.
    pub const trait Scale {

        type Base: [const] Magnitude;

        const NAME: &'static str;
        const LABELS: &'static [&'static str];
        const SYMBOL: &'static [&'static str];
        /// How many of `Base` each member is.
        const MUL: &'static [f64];
        /// Each member's size in the root's base, as `(up, down)`: a millisecond is 1 and 1000, an hour 3600 and 1.
        const SIZES: &'static [(f64, f64)];
        
        fn ratio(from: usize, to: usize) -> (f64, f64) {return (Self::MUL[from], Self::MUL[to]);}

        /// `x` of member `from`, as member `to`.
        fn between(x: f64, from: usize, to: usize) -> f64 {

            let (up, down) = Self::ratio(from, to);

            return x * up / down;

        }

    }

    /// One member of a `Scale`, as a marker type.
    pub const trait Magnitude: Copy {

        type Scale: [const] Scale;
        type Inverse: Magnitude;

        const IDX: usize;
        const NAME: &'static str = <Self::Scale as Scale>::LABELS[Self::IDX];
        const SYMBOL: &'static str = <Self::Scale as Scale>::SYMBOL[Self::IDX];
        const MUL: f64 = <Self::Scale as Scale>::MUL[Self::IDX];
        /// `(up, down)`: one of these is `up / down` of the root's base; each impl writes `= Self::size();`, since as a default here the root would be defined in terms of itself.
        const SIZE: (f64, f64);

        /// Works `SIZE` out: a scale whose `Base` is one of its own members is the root, and any other is counted through its base.
        fn size() -> (f64, f64) {

            if <Self::Scale as Scale>::NAME == <<<Self::Scale as Scale>::Base as Magnitude>::Scale as Scale>::NAME {

                return <Self::Scale as Scale>::ratio(Self::IDX, <<Self::Scale as Scale>::Base as Magnitude>::IDX);

            }

            let (up, down) = <<Self::Scale as Scale>::Base as Magnitude>::size();

            return (up * Self::MUL, down);

        }
    
    }

    /// Implemented on whatever the maths is to be done on, a reference included: it gives the pieces, and `as_math` gives the maths on them.
    pub const trait AsMath: Sized {

        type Pieces;

        fn pieces(self) -> Self::Pieces;

        fn as_math(self) -> Math<Self::Pieces> {return Math {inner: self.pieces()};}

    }

    mod implementations {

        use super::*;

        const impl AsMath for f32 {type Pieces = Self; fn pieces(self) -> Self {return self;}}
        const impl AsMath for f64 {type Pieces = Self; fn pieces(self) -> Self {return self;}}
        const impl<T: Number> AsMath for &[T] {type Pieces = Self; fn pieces(self) -> Self {return self;}}
        const impl<T: Number> AsMath for &mut [T] {type Pieces = Self; fn pieces(self) -> Self {return self;}}
        const impl<T: Number,const N: usize> AsMath for &[Point<T,N>] {type Pieces = Self; fn pieces(self) -> Self {return self;}}

        mod natural {

            use super::*;

            macro_rules! Natural {

                ($($T:ident),*) => {

                    $(

                        const impl Number for $T {

                            const NAME: &'static str = stringify!($T);
                            const ZERO: Self = 0;
                            const ONE: Self = 1;
                            const TWO: Self = 2;

                            fn addition(self, other: Self) -> Self {return self.checked_add(other).expect(concat!("Number::addition: past what ", stringify!($T), " holds"));}

                            fn subtract(self, other: Self) -> Self {return self.checked_sub(other).expect(concat!("Number::subtract: past what ", stringify!($T), " holds"));}

                            fn multiply(self, other: Self) -> Self {return self.checked_mul(other).expect(concat!("Number::multiply: past what ", stringify!($T), " holds"));}

                            fn divide(self, other: Self) -> Self {return self.checked_div(other).expect(concat!("Number::divide: by zero, or past what ", stringify!($T), " holds"));}

                            fn into_f64(self) -> f64 {return self as f64;}

                            /// Towards zero, as `as` goes, so anything above -1.0 and below `MAX + 1` still counts as in reach.
                            fn from_f64(value: f64) -> Attempt<Self> {

                                if value.is_nan() {return Err!(concat!("Number::from_f64: not a number, so not a ", stringify!($T)));}
                                if value <= -1.0 {return Err!("Number::from_f64: less than zero");}
                                // One past MAX. For the widest types `MAX as f64` already rounds up to that, and the `+ 1.0` changes nothing.
                                if value.trunc() >= ($T::MAX as f64) + 1.0 {return Err!(concat!("Number::from_f64: more than what ", stringify!($T), " holds"));}

                                return Ok(value as $T);

                            }

                        }

                        const impl Natural for $T {}

                    )*
                    
                };

            }

            Natural!(u8, u16, u32, usize, u64, u128);

        }

        mod integer {

            use super::*;

            macro_rules! Integer {

                ($($T:ident),*) => {

                    $(

                        const impl Number for $T {

                            const NAME: &'static str = stringify!($T);
                            const ZERO: Self = 0;
                            const ONE: Self = 1;
                            const TWO: Self = 2;

                            fn addition(self, other: Self) -> Self {return self.checked_add(other).expect(concat!("Number::addition: past what ", stringify!($T), " holds"));}

                            fn subtract(self, other: Self) -> Self {return self.checked_sub(other).expect(concat!("Number::subtract: past what ", stringify!($T), " holds"));}

                            fn multiply(self, other: Self) -> Self {return self.checked_mul(other).expect(concat!("Number::multiply: past what ", stringify!($T), " holds"));}

                            fn divide(self, other: Self) -> Self {return self.checked_div(other).expect(concat!("Number::divide: by zero, or past what ", stringify!($T), " holds"));}

                            fn into_f64(self) -> f64 {return self as f64;}

                            /// Towards zero, as `as` goes, so anything above `MIN - 1` and below `MAX + 1` still counts as in reach.
                            fn from_f64(value: f64) -> Attempt<Self> {

                                if value.is_nan() {return Err!(concat!("Number::from_f64: not a number, so not a ", stringify!($T)));}
                                if value.trunc() < ($T::MIN as f64) {return Err!(concat!("Number::from_f64: less than what ", stringify!($T), " holds"));}
                                // One past MAX. For the widest types `MAX as f64` already rounds up to that, and the `+ 1.0` changes nothing.
                                if value.trunc() >= ($T::MAX as f64) + 1.0 {return Err!(concat!("Number::from_f64: more than what ", stringify!($T), " holds"));}

                                return Ok(value as $T);

                            }

                        }

                        const impl Integer for $T {

                            fn pow10(self) -> f64 {

                                // 10^22 is the largest power of ten an f64 holds exactly, so build it in exact steps of at most
                                // that and multiply them: up to 10^44 that is one rounding, which gives the same f64 as the literal.
                                let mut p: f64 = 1.0;
                                let mut left = self.unsigned_abs();

                                while left > 0 {

                                    let step = if left > 22 {22} else {left};

                                    let mut chunk: f64 = 1.0;
                                    let mut i = 0;

                                    while i < step {chunk *= 10.0; i += 1;}

                                    p *= chunk;
                                    left -= step;

                                }

                                if self < 0 {return 1.0 / p;}

                                return p;

                            }

                        }

                    )*
                    
                };

            }

            Integer!(i8, i16, i32, isize, i64, i128);

        }

        mod real {

            use super::*;

            macro_rules! Real {

                ($($T:ident),*) => {

                    $(

                        const impl Number for $T {

                            const NAME: &'static str = stringify!($T);
                            const ZERO: Self = 0.0;
                            const ONE: Self = 1.0;
                            const TWO: Self = 2.0;

                            fn addition(self, other: Self) -> Self {return self + other;}

                            fn subtract(self, other: Self) -> Self {return self - other;}

                            fn multiply(self, other: Self) -> Self {return self * other;}

                            fn divide(self, other: Self) -> Self {return self / other;}

                            fn into_f64(self) -> f64 {return self as f64;}

                            fn from_f64(value: f64) -> Attempt<Self> {return Ok(value as Self);}

                        }

                        const impl Real for $T {}

                    )*
                    
                };

            }

            Real!(f32, f64);

        }

    }

}

mod math {

    use super::*;

    /// What the floats' own methods of these names give, to the last bit, where those can't be called in a `const` (tests `the_exact_ones_are_stds_to_the_last_bit`, `a_square_root_is_stds_to_the_last_bit`).
    macro_rules! Exact {

        ($($T:ident, $U:ident, $I:ident, $W:ident, $P:literal, $E:literal);*) => {

            $(

                impl Math<$T> {

                    pub const fn rem_euclid(self, by: $T) -> $T {

                        let rest = self.inner % by;

                        return if rest < 0.0 {rest + by.abs()} else {rest};

                    }

                    /// Whether `other` is less than `within` away, either side.
                    pub const fn near(self, other: $T, within: $T) -> bool {return (self.inner - other).abs() < within;}

                    pub const fn div_euclid(self, by: $T) -> $T {

                        let whole = (self.inner / by).trunc();

                        if self.inner % by < 0.0 {return if by > 0.0 {whole - 1.0} else {whole + 1.0};}

                        return whole;

                    }

                    pub const fn total_cmp(self, other: $T) -> std::cmp::Ordering {

                        // the bits read as a signed whole number, with those of a negative turned over so that they too rise with the value
                        let (a, b) = (self.inner.to_bits() as $I, other.to_bits() as $I);
                        let (a, b) = (a ^ (((a >> ($U::BITS - 1)) as $U) >> 1) as $I, b ^ (((b >> ($U::BITS - 1)) as $U) >> 1) as $I);

                        return if a < b {std::cmp::Ordering::Less} else if a > b {std::cmp::Ordering::Greater} else {std::cmp::Ordering::Equal};

                    }

                    /// By repeated squaring. Std's own is free to differ in the last bits where it is worked out another way; on Linux it doesn't.
                    pub const fn powi(self, to: i32) -> $T {

                        let (mut base, mut left, mut out) = (self.inner, to.unsigned_abs(), 1.0);

                        while left > 0 {

                            if left & 1 == 1 {out *= base;}

                            left >>= 1;

                            if left > 0 {base *= base;}

                        }

                        return if to < 0 {1.0 / out} else {out};

                    }

                    pub const fn sqrt(self) -> $T {

                        const BIAS: i32 = (1 << ($E - 1)) - 1;

                        let x = self.inner;

                        if x.is_nan() || x < 0.0 {return $T::NAN;}
                        if x == 0.0 || x == $T::INFINITY {return x;}

                        // x = whole * 2^exp, with `whole` filling the $P bits of the mantissa
                        let (field, part) = ((x.to_bits() >> ($P - 1)) as i32, x.to_bits() & ((1 << ($P - 1)) - 1));

                        let (whole, exp) = match field {

                            0 => {let up = part.leading_zeros() - $E; (part << up, 1 - BIAS - ($P - 1) - up as i32)},

                            _ => (part | (1 << ($P - 1)), field - BIAS - ($P - 1)),

                        };

                        // shifted so that the root has $P bits exactly and what is left of the exponent halves
                        let shift: i32 = if (exp - $P) % 2 == 0 {$P} else {$P - 1};
                        let wide = (whole as $W) << shift;
                        let below = wide.isqrt();

                        // past the halfway point between `below` and the next, the next is the nearer
                        let root = if wide - below * below > below {below + 1} else {below};

                        return root as $T * $T::from_bits((((exp - shift) / 2 + BIAS) as $U) << ($P - 1));

                    }

                }

            )*

        };

    }

    Exact!(f32, u32, i32, u64, 24, 8; f64, u64, i64, u128, 53, 11);

    /// Each is within a few units in the last place of the float's own method of the same name (three at most over two million values each, measured on Linux), not always equal to it: the test named beside each holds a limit.
    impl Math<f64> {

        /// ln(2) in two parts, the first short enough that a whole number of them is exact.
        const LN_2: [f64; 2] = [f64::from_bits(0x3FE62E42FEE00000), f64::from_bits(0x3DEA39EF35793C76)];
        /// A quarter turn in three parts, each short enough that a whole number of them is exact.
        const QUARTER: [f64; 3] = [f64::from_bits(0x3FF921FB54400000), f64::from_bits(0x3DD0B4611A600000), f64::from_bits(0x3BA3198A2E037073)];
        /// What is left of an eighth of a turn past the last bit of `FRAC_PI_4`.
        const EIGHTH_REST: f64 = 3.061616997868383e-17;

        /// A whole `to` goes through `powi`; any other is `exp(to * ln(x))`, out by up to about four units in the last place for each one of `|to * ln(x)|` (test `powers_are_close_to_stds`).
        pub const fn powf(self, to: f64) -> f64 {

            let (x, whole) = (self.inner, to == to.trunc());

            if x == 1.0 {return 1.0;}
            if whole && to.abs() <= i32::MAX as f64 {return self.powi(to as i32);}
            if x < 0.0 && !whole {return f64::NAN;}

            // a whole number too large for `powi` is even, and so is an infinite one for this: the sign of `x` is lost
            return Math {inner: to * Math {inner: x.abs()}.ln()}.exp();

        }

        /// Test `roots_are_close_to_stds`.
        pub const fn cbrt(self) -> f64 {

            let x = self.inner;

            if x.is_nan() || x.is_infinite() || x == 0.0 {return x;}

            // |x| = part * 8^third, with `part` from 1 up to 8
            let (part, exp) = Math {inner: x.abs()}.split();
            let (third, part) = (exp.div_euclid(3), part * (1u32 << exp.rem_euclid(3)) as f64);

            // Newton's steps from a start that is within a factor of two
            let (mut root, mut step) = ((part + 2.0) / 3.0, 0);

            while step < 8 {root = (2.0 * root + part / (root * root)) / 3.0; step += 1;}

            // one more with the cube worked out past the last bit, so that a whole cube gives its whole root
            let square = root * root;
            let over = square.mul_add(root, -part) + root.mul_add(root, -square) * root;

            return Math {inner: root - over / (3.0 * square)}.scaled(third).copysign(x);

        }

        /// Test `roots_are_close_to_stds`.
        pub const fn hypot(self, other: f64) -> f64 {

            let (a, b) = (self.inner.abs(), other.abs());

            if a.is_infinite() || b.is_infinite() {return f64::INFINITY;}
            if a.is_nan() || b.is_nan() {return f64::NAN;}

            let (long, short) = if a > b {(a, b)} else {(b, a)};

            if long == 0.0 {return 0.0;}

            // both brought down by the size of the longer, so the squares can't run past what an `f64` holds
            let (_, exp) = Math {inner: long}.split();
            let (long, short) = (Math {inner: long}.scaled(-exp), Math {inner: short}.scaled(-exp));

            let (wide, thin) = (long * long, short * short);
            let root = Math {inner: wide + thin}.sqrt();

            // one Newton's step with each square worked out past its last bit: it takes off what the rounding of the sum put on
            let square = root * root;
            let over = ((square - wide) - thin) + (root.mul_add(root, -square) - long.mul_add(long, -wide) - short.mul_add(short, -thin));

            return Math {inner: root - over / (2.0 * root)}.scaled(exp);

        }

        /// Test `exp_and_ln_are_close_to_stds`.
        pub const fn exp(self) -> f64 {

            let x = self.inner;

            if x.is_nan() {return x;}
            if x > 709.782712893384 {return f64::INFINITY;}
            if x < -745.1332191019412 {return 0.0;}

            // x = halvings * ln(2) + rest, with ln(2) in two parts so that the first product is exact
            let halvings = (x * std::f64::consts::LOG2_E).round();
            let rest = (x - halvings * Self::LN_2[0]) - halvings * Self::LN_2[1];

            // 1 + rest (1 + rest/2 (1 + rest/3 (..))), from the inside out
            let (mut sum, mut term) = (1.0, 22);

            while term > 0 {sum = 1.0 + rest / term as f64 * sum; term -= 1;}

            return Math {inner: sum}.scaled(halvings as i32);

        }

        /// Test `exp_and_ln_are_close_to_stds`.
        pub const fn ln(self) -> f64 {

            let x = self.inner;

            if x.is_nan() || x < 0.0 {return f64::NAN;}
            if x == 0.0 {return f64::NEG_INFINITY;}
            if x.is_infinite() {return x;}

            // x = part * 2^exp, with `part` kept near 1, where the series below is shortest
            let (mut part, mut exp) = Math {inner: x}.split();

            if part > std::f64::consts::SQRT_2 {part /= 2.0; exp += 1;}

            // ln(part) = 2 (s + s^3/3 + s^5/5 + ..) for s = (part - 1) / (part + 1)
            let s = (part - 1.0) / (part + 1.0);
            let (mut sum, mut term) = (0.0, 16);

            while term >= 0 {sum = 1.0 / (2 * term + 1) as f64 + s * s * sum; term -= 1;}

            return exp as f64 * Self::LN_2[0] + (exp as f64 * Self::LN_2[1] + 2.0 * s * sum);

        }

        /// Good for angles up to about a million radians; past that the turns taken off lose what is left (test `sin_cos_and_atan_are_close_to_stds`).
        pub const fn sin(self) -> f64 {return self.wave(0);}

        /// As `sin`.
        pub const fn cos(self) -> f64 {return self.wave(1);}

        /// Test `sin_cos_and_atan_are_close_to_stds`.
        pub const fn atan(self) -> f64 {

            let x = self.inner;

            if x.is_nan() {return x;}

            // folded in two steps to within a sixteenth of a turn of nothing, where the series below is short: across the eighth turn, then about it
            let (ratio, turned) = if x.abs() > 1.0 {(1.0 / x.abs(), true)} else {(x.abs(), false)};
            let (ratio, eighth) = if ratio > 0.41421356237309503 {((ratio - 1.0) / (ratio + 1.0), true)} else {(ratio, false)};

            // ratio (1 - ratio^2/3 + ratio^4/5 - ..)
            let (mut sum, mut term) = (0.0, 24);

            while term >= 0 {sum = 1.0 / (2 * term + 1) as f64 - ratio * ratio * sum; term -= 1;}

            let mut angle = ratio * sum;

            // each turn added with the part of it that an `f64` drops, so the whole eighths and quarters come out as themselves
            if eighth {angle = std::f64::consts::FRAC_PI_4 + (angle + Self::EIGHTH_REST);}
            if turned {angle = std::f64::consts::FRAC_PI_2 - (angle - 2.0 * Self::EIGHTH_REST);}

            return angle.copysign(x);

        }

        /// The angle of the point (`x`, this value), as the float's own `atan2`, which is called on the `y` (test `sin_cos_and_atan_are_close_to_stds`).
        pub const fn atan2(self, x: f64) -> f64 {

            use std::f64::consts::*;

            let y = self.inner;

            if x.is_nan() || y.is_nan() {return f64::NAN;}

            // the half of the plane where `x` is negative is half a turn round
            let behind = x.is_sign_negative();

            let angle = match (y == 0.0, x == 0.0, y.is_infinite(), x.is_infinite()) {

                (true, ..) => if behind {PI} else {0.0},
                (_, true, ..) => FRAC_PI_2,
                (_, _, true, true) => if behind {3.0 * FRAC_PI_4} else {FRAC_PI_4},
                (_, _, true, false) => FRAC_PI_2,
                (_, _, false, true) => if behind {PI} else {0.0},

                _ => {let angle = Math {inner: (y / x).abs()}.atan(); if behind {PI - angle} else {angle}},

            };

            return angle.copysign(y);

        }

        /// The value times 2^`by`, in steps that each stay within what an `f64` holds.
        const fn scaled(self, by: i32) -> f64 {

            let (mut x, mut by) = (self.inner, by);

            while by > 1000 {x *= f64::from_bits(2023 << 52); by -= 1000;}
            while by < -1000 {x *= f64::from_bits(23 << 52); by += 1000;}

            return x * f64::from_bits(((by + 1023) as u64) << 52);

        }

        /// A positive, finite value as (part, exp): `part * 2^exp`, with `part` from 1 up to 2.
        const fn split(self) -> (f64, i32) {

            let (field, part) = ((self.inner.to_bits() >> 52) as i32, self.inner.to_bits() & ((1 << 52) - 1));

            // too small to have a leading bit of its own: scaled up until it has
            if field == 0 {let (part, exp) = Math {inner: self.inner * f64::from_bits(1077 << 52)}.split(); return (part, exp - 54);}

            return (f64::from_bits(part | 1023 << 52), field - 1023);

        }

        /// sin of the value moved on by `quarters` quarter turns, so that `cos` is `wave(1)`.
        const fn wave(self, quarters: i64) -> f64 {

            let x = self.inner;

            if x.is_nan() || x.is_infinite() {return f64::NAN;}

            // x = turns quarter turns + rest, with `rest` within an eighth of a turn either way
            let turns = (x * std::f64::consts::FRAC_2_PI).round();
            let rest = ((x - turns * Self::QUARTER[0]) - turns * Self::QUARTER[1]) - turns * Self::QUARTER[2];
            let (square, quarter) = (rest * rest, (turns as i64).wrapping_add(quarters).rem_euclid(4));

            // odd quarters swap sin for cos: sin = rest (1 - rest^2/(2*3) (1 - rest^2/(4*5) (..))), cos = 1 - rest^2/(1*2) (1 - rest^2/(3*4) (..))
            let (mut sum, mut term, odd) = (1.0, 12, quarter % 2);

            while term > 0 {sum = 1.0 - square / ((2 * term - odd) * (2 * term + 1 - odd)) as f64 * sum; term -= 1;}

            let wave = if odd == 0 {rest * sum} else {sum};

            return if quarter >= 2 {-wave} else {wave};

        }

    }

    /// Worked out as an `f64` and then rounded, which is nearer than the same steps taken in `f32` would be.
    impl Math<f32> {

        pub const fn powf(self, to: f32) -> f32 {return Math {inner: self.inner as f64}.powf(to as f64) as f32;}

        pub const fn cbrt(self) -> f32 {return Math {inner: self.inner as f64}.cbrt() as f32;}

        pub const fn hypot(self, other: f32) -> f32 {return Math {inner: self.inner as f64}.hypot(other as f64) as f32;}

        pub const fn exp(self) -> f32 {return Math {inner: self.inner as f64}.exp() as f32;}

        pub const fn ln(self) -> f32 {return Math {inner: self.inner as f64}.ln() as f32;}

        pub const fn sin(self) -> f32 {return Math {inner: self.inner as f64}.sin() as f32;}

        pub const fn cos(self) -> f32 {return Math {inner: self.inner as f64}.cos() as f32;}

        pub const fn atan(self) -> f32 {return Math {inner: self.inner as f64}.atan() as f32;}

        pub const fn atan2(self, x: f32) -> f32 {return Math {inner: self.inner as f64}.atan2(x as f64) as f32;}

    }

    /// On anything that reads as a slice of numbers. Where there are no values to give an answer from, the answer is `None`.
    impl<T: Number,S: Deref<Target = [T]>> Math<S> {

        pub fn sum(&self) -> f64 {return self.inner.iter().map(|value| value.into_f64()).sum();}

        pub fn mean(&self) -> Option<f64> {return (!self.inner.is_empty()).then(|| self.sum() / self.inner.len() as f64);}

        /// A value that is not a number is passed over, unless every value is one.
        pub fn min(&self) -> Option<T> {
            
            return self.inner.iter().copied().reduce(|least, value| if value < least || least != least {value} else {least});
        
        }

        /// As `min`.
        pub fn max(&self) -> Option<T> {
            
            return self.inner.iter().copied().reduce(|most, value| if value > most || most != most {value} else {most});
        
        }

        /// From the least value to the greatest.
        pub fn range(&self) -> Option<geometry::Span<T>> {
            
            return Some(geometry::Span(self.min()?, self.max()?));
        
        }

        /// How spread the values are about their mean, taking them as all there are: the mean of the squares of their distances from it.
        pub fn variance(&self) -> Option<f64> {

            let mean = self.mean()?;

            return Some(self.inner.iter().map(|value| {let far = value.into_f64() - mean; far * far}).sum::<f64>() / self.inner.len() as f64);

        }

        /// As `variance`, taking the values as a sample of more: divided by one less than the count, so it is `None` for fewer than two.
        pub fn sample_variance(&self) -> Option<f64> {

            let count = self.inner.len() as f64;

            return if count < 2.0 {None} else {Some(self.variance()? * count / (count - 1.0))};

        }

        /// The standard deviation, taking the values as all there are: the square root of `variance`.
        pub fn deviation(&self) -> Option<f64> {return Some(self.variance()?.sqrt());}

        /// The standard deviation, taking the values as a sample of more: the square root of `sample_variance`.
        pub fn sample_deviation(&self) -> Option<f64> {return Some(self.sample_variance()?.sqrt());}

    }

    /// On points.
    impl<T: Number,const N: usize,S: Deref<Target = [geometry::Point<T,N>]>> Math<S> {

        /// The mean along each axis; `None` for no points. Not named `mean`: that would clash with the numbers' own.
        pub fn middle(&self) -> Option<geometry::Point<f64,N>> {

            let (points, count): (&[geometry::Point<T,N>], f64) = (&self.inner, self.inner.len() as f64);

            if points.is_empty() {return None;}

            return Some(points.iter().fold(geometry::Point::ORIGIN, |sum, point| sum + geometry::Point::new(point.ary.map(|part| part.into_f64()))) / count);

        }

    }

    /// On a slice of numbers that may be reordered: each of these reorders it to find its answer, without sorting it through or copying it.
    impl<T: Number,S: DerefMut<Target = [T]>> Math<S> {

        /// The middle value, or for an even count the mean of the middle two.
        pub fn median(&mut self) -> Option<f64> {return self.quantile(0.5);}

        /// The value a `share` of the way up from the least (0) to the greatest (1), between two values where it falls between them; `None` for a share outside that.
        pub fn quantile(&mut self, share: f64) -> Option<f64> {return self.ranked(share, |value| value.into_f64());}

        /// The median of the values' distances from their median: a measure of spread that a few far-off values don't move.
        pub fn median_deviation(&mut self) -> Option<f64> {

            let median = self.median()?;

            return self.ranked(0.5, |value| (value.into_f64() - median).abs());

        }

        /// `quantile`, of what `measure` makes of each value.
        fn ranked(&mut self, share: f64, measure: impl Fn(&T) -> f64) -> Option<f64> {

            let values: &mut [T] = &mut self.inner;

            if values.is_empty() || !(0.0..=1.0).contains(&share) {return None;}

            // a value that is not a number has its place in this order too, past the rest, so the others' places don't depend on where it stood
            let order = |a: &T, b: &T| measure(a).total_cmp(&measure(b));

            // the place in the order, which may fall between two values
            let place = share * (values.len() - 1) as f64;
            let (_, lower, above) = values.select_nth_unstable_by(place as usize, order);
            let lower = measure(lower);

            // the value after it in the order is the least of those above
            let upper = above.iter().map(&measure).fold(f64::INFINITY, f64::min);

            return Some(if place.fract() == 0.0 {lower} else {lower + place.fract() * (upper - lower)});

        }

    }

    impl<T> std::ops::Deref for Math<T> {type Target = T; fn deref(&self) -> &T {return &self.inner;}}
    impl<T> std::ops::DerefMut for Math<T> {fn deref_mut(&mut self) -> &mut T {return &mut self.inner;}}

    #[cfg(test)]
    mod tests {

        use super::*;

        #[test]
        fn rem_euclid_is_never_negative_and_works_in_const() {

            const TURN: f64 = (-1.5f64).as_math().rem_euclid(6.0);
            const HALF: f32 = (-1.5f32).as_math().rem_euclid(2.0);

            assert_eq!((TURN, HALF), (4.5, 0.5));

            for (x, by) in [(7.5f64, 2.0), (-7.5, 2.0), (7.5, -2.0), (-7.5, -2.0), (0.0, 3.0), (-6.0, 3.0)] {assert_eq!(x.as_math().rem_euclid(by), f64::rem_euclid(x, by));}

        }

        /// Numbers that look random and are the same every run.
        struct Dice(u64);

        impl Dice {

            fn bits(&mut self) -> u64 {self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; return self.0;}

            /// From `low` up to `high`, spread evenly.
            fn within(&mut self, low: f64, high: f64) -> f64 {return low + (self.bits() >> 11) as f64 / (1u64 << 53) as f64 * (high - low);}

            /// Spread evenly over sizes, from 2^`low` to 2^`high`.
            fn sized(&mut self, low: f64, high: f64) -> f64 {return self.within(low, high).exp2();}

        }

        /// How many representable values apart two results are.
        fn apart(a: f64, b: f64) -> u64 {return if a == b || (a.is_nan() && b.is_nan()) {0} else {(a.to_bits() as i64).abs_diff(b.to_bits() as i64)};}

        fn apart32(a: f32, b: f32) -> u64 {return if a == b || (a.is_nan() && b.is_nan()) {0} else {(a.to_bits() as i32).abs_diff(b.to_bits() as i32) as u64};}

        const SPECIAL: [f64; 14] = [0.0, -0.0, 1.0, -1.0, 2.0, 0.5, f64::INFINITY, f64::NEG_INFINITY, f64::NAN, f64::MIN_POSITIVE, 5e-324, f64::MAX, f64::MIN, 1e-310];

        #[test]
        fn the_exact_ones_are_stds_to_the_last_bit() {

            let mut dice = Dice(0x9E3779B97F4A7C15);

            // every pattern of bits is a value, so these take in the infinite, the not-a-number and the too small for a leading bit
            let mut pairs: Vec<(f64, f64)> = (0..100_000).map(|at| if at % 2 == 0 {(f64::from_bits(dice.bits()), f64::from_bits(dice.bits()))} else {(dice.within(-1e6, 1e6), dice.within(-50.0, 50.0))}).collect();

            pairs.extend(SPECIAL.iter().flat_map(|a| SPECIAL.iter().map(move |b| (*a, *b))));

            for (a, b) in pairs {

                let (to, narrow, other) = ((b.to_bits() % 81) as i32 - 40, a as f32, b as f32);

                assert_eq!(apart(a.as_math().rem_euclid(b), a.rem_euclid(b)), 0, "{a:e}.rem_euclid({b:e})");
                assert_eq!(apart(a.as_math().div_euclid(b), a.div_euclid(b)), 0, "{a:e}.div_euclid({b:e})");
                assert_eq!(a.as_math().total_cmp(b), a.total_cmp(&b), "{a:e}.total_cmp({b:e})");
                assert_eq!(apart(a.as_math().powi(to), a.powi(to)), 0, "{a:e}.powi({to})");

                assert_eq!(apart32(narrow.as_math().rem_euclid(other), narrow.rem_euclid(other)), 0, "{narrow:e}.rem_euclid({other:e})");
                assert_eq!(apart32(narrow.as_math().div_euclid(other), narrow.div_euclid(other)), 0, "{narrow:e}.div_euclid({other:e})");
                assert_eq!(narrow.as_math().total_cmp(other), narrow.total_cmp(&other), "{narrow:e}.total_cmp({other:e})");
                assert_eq!(apart32(narrow.as_math().powi(to), narrow.powi(to)), 0, "{narrow:e}.powi({to})");

            }

        }

        #[test]
        fn a_square_root_is_stds_to_the_last_bit() {

            const ROOT: f64 = 2f64.as_math().sqrt();
            const SIDE: f32 = 2f32.as_math().sqrt();

            assert_eq!((ROOT, SIDE), (std::f64::consts::SQRT_2, std::f32::consts::SQRT_2));

            let mut dice = Dice(0x2545F4914F6CDD1D);

            for a in (0..200_000).map(|_| f64::from_bits(dice.bits())).chain(SPECIAL).chain((0..2000).map(|n| (n * n) as f64)) {

                // which not-a-number comes of a negative is not laid down, so any of them is taken for any other
                assert!(a.as_math().sqrt().to_bits() == a.sqrt().to_bits() || (a.as_math().sqrt().is_nan() && a.sqrt().is_nan()), "sqrt({a:e})");

                // the same bits as an `f32`, and the value narrowed: between them every size an `f32` has
                for a in [f32::from_bits(a.to_bits() as u32), a as f32] {

                    assert!(a.as_math().sqrt().to_bits() == a.sqrt().to_bits() || (a.as_math().sqrt().is_nan() && a.sqrt().is_nan()), "sqrt({a:e}f32)");

                }

            }

        }

        #[test]
        fn roots_are_close_to_stds() {

            const EDGE: f64 = 27f64.as_math().cbrt();
            const LONG: f64 = 3f64.as_math().hypot(4.0);

            assert_eq!((EDGE, LONG, (-8f64).as_math().cbrt(), 1e300f64.as_math().hypot(1e300).is_finite()), (3.0, 5.0, -2.0, true));

            let mut dice = Dice(0x9E3779B97F4A7C15);

            for _ in 0..100_000 {

                let (wide, a, b) = (f64::from_bits(dice.bits()), dice.sized(-500.0, 500.0), -dice.sized(-500.0, 500.0));

                if wide.is_finite() {assert!(apart(wide.as_math().cbrt(), wide.cbrt()) <= 1, "cbrt({wide:e})");}

                assert!(apart(a.as_math().hypot(b), a.hypot(b)) <= 2, "hypot({a:e}, {b:e})");
                assert!(apart32((a as f32).as_math().hypot(b as f32), (a as f32).hypot(b as f32)) <= 1 && apart32((a as f32).as_math().cbrt(), (a as f32).cbrt()) <= 1, "{a:e}f32, {b:e}f32");

            }

            for a in SPECIAL {

                assert!(apart(a.as_math().cbrt(), a.cbrt()) == 0 && apart(a.as_math().hypot(3.0), a.hypot(3.0)) <= 1 && apart(3f64.as_math().hypot(a), 3f64.hypot(a)) <= 1, "{a:e}");

            }

        }

        #[test]
        fn exp_and_ln_are_close_to_stds() {

            const E: f64 = 1f64.as_math().exp();
            const NONE: f64 = 1f64.as_math().ln();

            assert_eq!((apart(E, std::f64::consts::E) <= 1, NONE, 0f64.as_math().exp()), (true, 0.0, 1.0));

            let mut dice = Dice(0x9E3779B97F4A7C15);

            for _ in 0..100_000 {

                let (any, wide) = (dice.within(-745.0, 709.0), f64::from_bits(dice.bits() >> 1));

                // the answers too small for a leading bit are rounded twice on the way, so one more is allowed them
                assert!(apart(any.as_math().exp(), any.exp()) <= if any < -708.0 {3} else {2}, "exp({any})");
                assert!(apart((any / 10.0).as_math().exp(), (any / 10.0).exp()) <= 2, "exp({})", any / 10.0);
                assert!(apart32((any as f32 / 10.0).as_math().exp(), (any as f32 / 10.0).exp()) <= 1, "exp({}f32)", any / 10.0);

                if wide.is_finite() {assert!(apart(wide.as_math().ln(), wide.ln()) <= 4, "ln({wide:e})");}

                assert!(apart((any / 700.0 + 2.0).as_math().ln(), (any / 700.0 + 2.0).ln()) <= 4, "ln({})", any / 700.0 + 2.0);
                assert!(apart32((any as f32 / 700.0 + 2.0).as_math().ln(), (any as f32 / 700.0 + 2.0).ln()) <= 1, "ln({}f32)", any / 700.0 + 2.0);

            }

            for a in SPECIAL {assert_eq!((apart(a.as_math().exp(), a.exp()) <= 1, apart(a.as_math().ln(), a.ln()) <= 1), (true, true), "{a:e}");}

        }

        #[test]
        fn sin_cos_and_atan_are_close_to_stds() {

            const UP: f64 = std::f64::consts::FRAC_PI_2.as_math().sin();
            const EIGHTH: f64 = 1f64.as_math().atan2(1.0);

            assert_eq!((UP, EIGHTH, 0f64.as_math().sin(), 0f64.as_math().cos()), (1.0, std::f64::consts::FRAC_PI_4, 0.0, 1.0));

            let mut dice = Dice(0x9E3779B97F4A7C15);

            for _ in 0..100_000 {

                let (angle, a, b) = (dice.within(-1e6, 1e6), dice.sized(-40.0, 40.0), -dice.sized(-40.0, 40.0));

                for angle in [angle, angle / 1e5] {

                    assert!(apart(angle.as_math().sin(), angle.sin()) <= 4 && apart(angle.as_math().cos(), angle.cos()) <= 4, "sin, cos({angle})");

                }

                let turn = (angle / 1e3) as f32;

                assert!(apart32(turn.as_math().sin(), turn.sin()) <= 1 && apart32(turn.as_math().cos(), turn.cos()) <= 1, "sin, cos({turn}f32)");

                for (y, x) in [(a, b), (b, a), (a, a), (b, b), (a, 1.0), (b, 1.0)] {

                    assert!(apart(y.as_math().atan(), y.atan()) <= 4 && apart(y.as_math().atan2(x), y.atan2(x)) <= 4, "atan({y:e}), atan2({y:e}, {x:e})");
                    assert!(apart32((y as f32).as_math().atan2(x as f32), (y as f32).atan2(x as f32)) <= 1, "atan2({y:e}f32, {x:e}f32)");

                }

            }

            // every pairing of the zeros, the infinite and the rest lands in the quarter std puts it in
            for y in SPECIAL {

                assert!(apart(y.as_math().atan(), y.atan()) <= 1, "atan({y:e})");

                // past a million radians `sin` and `cos` say they are not to be relied on
                if y.abs() <= 1e6 || !y.is_finite() {assert!(apart(y.as_math().sin(), y.sin()) <= 1 && apart(y.as_math().cos(), y.cos()) <= 1, "sin, cos({y:e})");}

                for x in SPECIAL {assert!(apart(y.as_math().atan2(x), y.atan2(x)) <= 1, "atan2({y:e}, {x:e}): {} for {}", y.as_math().atan2(x), y.atan2(x));}

            }

        }

        #[test]
        fn powers_are_close_to_stds() {

            const CUBE: f64 = 2f64.as_math().powf(3.0);
            const ROOT: f64 = 9f64.as_math().powf(0.5);

            assert_eq!((CUBE, ROOT, (-8f64).as_math().powf(1.0 / 3.0).is_nan(), f64::NAN.as_math().powf(0.0)), (8.0, 3.0, true, 1.0));
            assert_eq!(((-2f64).as_math().powf(f64::INFINITY), 0.5f64.as_math().powf(f64::INFINITY), 0f64.as_math().powf(-1.5), (-2f64).as_math().powf(1e300)), (f64::INFINITY, 0.0, f64::INFINITY, f64::INFINITY));

            let mut dice = Dice(0x9E3779B97F4A7C15);

            for _ in 0..100_000 {

                let (base, to) = (dice.sized(-30.0, 30.0), dice.within(-9.0, 9.0));
                let (mine, stds) = (base.as_math().powf(to), base.powf(to));

                assert!(apart(mine, stds) as f64 <= 4.0 + 4.0 * (to * base.ln()).abs(), "{base:e}.powf({to}): {mine:e} for {stds:e}");
                assert_eq!(apart(base.as_math().powf(to.round()), base.powi(to.round() as i32)), 0, "{base:e}.powf({})", to.round());
                assert!(apart32((base as f32).as_math().powf(to as f32), (base as f32).powf(to as f32)) <= 1, "{base:e}f32.powf({to}f32)");

            }

        }

        #[test]
        fn the_mean_of_a_slice_that_is_only_read() {

            let values: &[u32] = &[1, 2, 6];

            assert_eq!(values.as_math().mean(), Some(3.0));
            assert_eq!((vec![1.5, 2.5].as_math().mean(), [4i32, -4].as_math().mean()), (Some(2.0), Some(0.0)));
            assert_eq!(Vec::<f64>::new().as_math().mean(), None);

        }

        #[test]
        fn the_median_is_the_middle_value_or_the_mean_of_the_middle_two() {

            assert_eq!([5.0, 1.0, 3.0].as_mut_slice().as_math().median(), Some(3.0));
            assert_eq!([4.0, 1.0, 3.0, 2.0].as_mut_slice().as_math().median(), Some(2.5));
            assert_eq!(vec![7u32].as_mut_slice().as_math().median(), Some(7.0));
            assert_eq!(Vec::<f64>::new().as_mut_slice().as_math().median(), None);

            // what may be reordered may also be read
            let mut values = vec![9u32, 2, 2, 4];
            let mut maths = values.as_mut_slice().as_math();

            assert_eq!((maths.median(), maths.mean()), (Some(3.0), Some(4.25)));

        }

        #[test]
        fn the_spread_of_values_about_their_mean() {

            let values = [2u32, 4, 4, 4, 5, 5, 7, 9];
            let maths = values.as_math();

            assert_eq!((maths.sum(), maths.mean(), maths.min(), maths.max(), maths.range()), (40.0, Some(5.0), Some(2), Some(9), Some(geometry::Span(2, 9))));
            assert_eq!((maths.variance(), maths.deviation(), maths.sample_variance()), (Some(4.0), Some(2.0), Some(32.0 / 7.0)));
            assert_eq!(maths.sample_deviation(), Some((32.0f64 / 7.0).sqrt()));

            // one value has no spread, and is not a sample to judge one by
            let one = [3.5];

            assert_eq!((one.as_math().variance(), one.as_math().sample_variance(), one.as_math().sample_deviation()), (Some(0.0), None, None));

            let none: [f64; 0] = [];
            let maths = none.as_math();

            assert_eq!((maths.sum(), maths.mean(), maths.min(), maths.max(), maths.range(), maths.variance(), maths.deviation()), (0.0, None, None, None, None, None, None));

            // what is not a number is passed over, wherever it stands
            assert_eq!(([f64::NAN, 3.0, -1.0].as_math().min(), [2.0, f64::NAN, 8.0].as_math().max(), [1.0, 5.0, f64::NAN].as_math().range()), (Some(-1.0), Some(8.0), Some(geometry::Span(1.0, 5.0))));
            assert!([f64::NAN, f64::NAN].as_math().min().is_some_and(f64::is_nan));

        }

        #[test]
        fn a_quantile_is_a_share_of_the_way_through_the_order() {

            let mut values = [5, 1, 4, 2, 3];
            let mut maths = values.as_mut_slice().as_math();

            assert_eq!((maths.quantile(0.0), maths.quantile(0.25), maths.quantile(0.5), maths.quantile(1.0)), (Some(1.0), Some(2.0), Some(3.0), Some(5.0)));
            assert!((maths.quantile(0.9).unwrap() - 4.6).abs() < 1e-12, "between the fourth and the fifth");
            assert_eq!((maths.quantile(-0.1), maths.quantile(1.5), maths.quantile(f64::NAN)), (None, None, None));

            assert_eq!(([7.5].as_mut_slice().as_math().quantile(0.3), Vec::<u8>::new().as_mut_slice().as_math().quantile(0.5)), (Some(7.5), None));

            // against the whole order, for every share that lands on a value
            let mut values: Vec<u32> = (0..101).map(|n| n * 7919 % 101).collect();

            for place in 0..=100 {assert_eq!(values.as_mut_slice().as_math().quantile(place as f64 / 100.0).map(f64::round), Some(place as f64));}

        }

        #[test]
        fn the_median_deviation_is_not_moved_by_a_far_off_value() {

            // median 2, distances from it 1 1 0 0 2 4 7, of which the middle is 1
            assert_eq!([1, 1, 2, 2, 4, 6, 9].as_mut_slice().as_math().median_deviation(), Some(1.0));
            assert_eq!([1, 1, 2, 2, 4, 6, 9000].as_mut_slice().as_math().median_deviation(), Some(1.0));
            assert_eq!([1.0, 2.0, 4.0, 8.0].as_mut_slice().as_math().median_deviation(), Some(1.5), "median 3, distances 2 1 1 5, of which the middle two are 1 and 2");
            assert_eq!(Vec::<f64>::new().as_mut_slice().as_math().median_deviation(), None);

        }

        #[test]
        fn the_middle_of_points_and_whether_two_numbers_are_near() {

            use geometry::Point;

            const CLOSE: bool = 1.0f64.as_math().near(1.0 + 1e-10, 1e-9) && !1.0f64.as_math().near(1.0 + 1e-8, 1e-9) && 2.5f32.as_math().near(2.0, 0.6);

            assert!(CLOSE && !1.0f64.as_math().near(f64::NAN, 1.0));

            let points = [Point::new([0u32, 0]), Point::new([4, 2]), Point::new([2, 10])];

            assert_eq!((points.as_math().middle(), vec![Point::new([-1.5, 3.0])].as_math().middle(), Vec::<Point<f64>>::new().as_math().middle()), (Some(Point::new([2.0, 4.0])), Some(Point::new([-1.5, 3.0])), None));

        }

        #[test]
        fn a_structure_of_ones_own_gives_its_pieces_and_gets_the_same_maths() {

            struct Offsets {name: &'static str, by: Vec<i32>}

            impl<'a> AsMath for &'a mut Offsets {type Pieces = &'a mut [i32]; fn pieces(self) -> &'a mut [i32] {return &mut self.by;}}

            let mut pins = Offsets {name: "pins", by: vec![4, -2, 10]};

            assert_eq!((pins.as_math().median(), pins.as_math().mean(), pins.name), (Some(4.0), Some(4.0), "pins"));

        }

    }

}

/// Unit-typed `f64` quantities: `Metric`, the SI and time scales, and their units.
pub mod metric {

    use super::*;
    use wire::*;

    /// One scale a unit is measured on: the scale's name, what the unit is called there, and the scale's `SYMBOL` and `SIZES`.
    pub type OnScale = (&'static str, &'static str, &'static [&'static str], &'static [(f64, f64)]);
    /// A `Metric` that holds a whole count: exact, ordered, and either side of nothing.
    pub type Exact<U,M> = Metric<U,M,i128>;

    #[allow(non_camel_case_types)]
    pub type ms = Metric<Second,Milli>;
    #[allow(non_camel_case_types)]
    pub type ns = Metric<Second,Nano>;
    pub type Hz = Metric<Hertz>;

    /// The decimal prefixes, femto to peta.
    #[derive(Clone, Copy)]
    pub struct ScaleSI;
    /// Minutes, hours, days and weeks, counted in seconds.
    #[derive(Clone, Copy)]
    pub struct ScaleTime;

    /// A value tagged with a unit `U` and a magnitude `M`: `Metric<Second,Milli>` is milliseconds as an `f64`, and `Exact<Second,Milli>` a whole count of them.
    #[derive(Clone, Copy)]
    pub struct Metric<U: Unit<M::Scale>, M: Magnitude = Base,T = f64> {
        
        pub value: T,
        unit: core::marker::PhantomData<U>,
        magnitude: core::marker::PhantomData<M>,
    
    }

    /// Each member's place comes from an enum written in the same order as the scale's lists, so the two cannot drift apart.
    macro_rules! Members {

        ($Scale:ident, $Idx:ident, $([$Ident:ident, $New:ident, $As:ident, $Inv:ident]),*) => {

            #[allow(dead_code)]
            #[repr(usize)]
            enum $Idx {$($Ident),*}

            $(

                #[derive(Debug, Clone, Copy)]
                pub struct $Ident;

                const impl Magnitude for $Ident {

                    type Scale = $Scale;
                    type Inverse = $Inv;

                    const IDX: usize = $Idx::$Ident as usize;
                    const SIZE: (f64, f64) = Self::size();

                }

                impl<U: Unit<$Scale>,T> Metric<U,$Ident,T> {

                    pub const fn $New(value: T) -> Self {return Self::new(value);}

                }

                impl<U: Unit<M::Scale> + Unit<$Scale>,M: Magnitude> Exact<U,M> {

                    pub const fn $As(&self) -> Exact<U,$Ident> {return self.convert::<$Ident>();}

                }

                impl<U: Unit<M::Scale> + Unit<$Scale>,M: Magnitude> Metric<U,M> {

                    pub const fn $As(&self) -> Metric<U,$Ident> {return self.convert::<$Ident>();}

                }

            )*
            
        };

    }

    macro_rules! SI {

        ($([$Ident:ident, $Label:literal, $Pow:literal, $Symbol:literal, $New:ident, $As:ident, $Inv:ident]),*) => {

            Members!(ScaleSI, IdxSI, $([$Ident, $New, $As, $Inv]),*);

            impl ScaleSI {

                /// Each member's decimal exponent (`ScaleSI::POW[Milli::IDX]` is −3): conversions scale by an exact power of ten built from exponent differences,
                /// never by dividing two `MUL`s (`1e-12 / 1e-15` is 999.9999999999999 in f64, since they are rounded).
                pub const POW: &'static [i32] = &[$($Pow),*];

            }

            const impl Scale for ScaleSI {

                type Base = Base;

                const NAME: &'static str = "si";
                const LABELS: &'static [&'static str] = &[$($Label),*];
                const SYMBOL: &'static [&'static str] = &[$($Symbol),*];
                /// `10^POW` as a scalar, derived from `POW` (correctly rounded, so identical to the literal).
                const MUL: &'static [f64] = &[$({let pow: i32 = $Pow; pow.pow10()}),*];
                const SIZES: &'static [(f64, f64)] = &[$(<$Ident as Magnitude>::SIZE),*];

                /// `10^d` for the difference `d` of the two exponents, on the side it belongs: a multiplier when
                /// `d ≥ 0`, a divisor when `d < 0`, so milli to nano is one multiply by an exact 1,000,000.
                fn ratio(from: usize, to: usize) -> (f64, f64) {

                    let d = Self::POW[from] - Self::POW[to];

                    return if d >= 0 {(d.pow10(), 1.0)} else {(1.0, (-d).pow10())};

                }

            }

            $(const _: () = assert!(ScaleSI::POW[<$Inv as Magnitude>::IDX] == -$Pow, "Inverse must have the negated exponent");)*
            
        };

    }

    macro_rules! Time {

        ($([$Ident:ident, $Label:literal, $Seconds:literal, $Symbol:literal, $New:ident, $As:ident]),*) => {

            // There is no "per hour" magnitude, so a reciprocal comes out in the base: 1/h is Hz.
            Members!(ScaleTime, IdxTime, $([$Ident, $New, $As, Base]),*);

            const impl Scale for ScaleTime {

                /// SI's base, the second: the bridge between the two scales.
                type Base = Base;

                const NAME: &'static str = "time";
                const LABELS: &'static [&'static str] = &[$($Label),*];
                const SYMBOL: &'static [&'static str] = &[$($Symbol),*];
                const MUL: &'static [f64] = &[$($Seconds),*];
                const SIZES: &'static [(f64, f64)] = &[$(<$Ident as Magnitude>::SIZE),*];

            }
            
        };

    }

    macro_rules! Unit {

        ($([$Ident:ident, $([$Scale:ident, $Name:literal]),+]),*) => {

            $(

                #[derive(Debug, Clone, Copy)]
                pub struct $Ident;

                impl $Ident {
                    
                    const SCALES: &'static [OnScale] = &[$((<$Scale as Scale>::NAME, $Name, <$Scale as Scale>::SYMBOL, <$Scale as Scale>::SIZES)),+];
                
                }

                $(

                    const impl Unit<$Scale> for $Ident {
                        
                        const NAME: &'static str = $Name;
                        const SCALES: &'static [OnScale] = $Ident::SCALES;
                    
                    }

                )+

            )*
            
        };

    }

    SI!(

        [Femto, "femto", -15, "f", femto, as_femto, Peta],
        [Pico, "pico", -12, "p", pico, as_pico, Tera],
        [Nano, "nano", -9, "n", nano, as_nano, Giga],
        [Micro, "micro", -6, "µ", micro, as_micro, Mega],
        [Milli, "milli", -3, "m", milli, as_milli, Kilo],
        [Centi, "centi", -2, "c", centi, as_centi, Hecto],
        [Deci, "deci", -1, "d", deci, as_deci, Deca],
        [Base, "", 0, "", base, as_base, Base],
        [Deca, "deca", 1, "da", deca, as_deca, Deci],
        [Hecto, "hecto", 2, "h", hecto, as_hecto, Centi],
        [Kilo, "kilo", 3, "k", kilo, as_kilo, Milli],
        [Mega, "mega", 6, "M", mega, as_mega, Micro],
        [Giga, "giga", 9, "G", giga, as_giga, Nano],
        [Tera, "tera", 12, "T", tera, as_tera, Pico],
        [Peta, "peta", 15, "P", peta, as_peta, Femto]
    
    );

    Time!(

        [Minute, "minute", 60.0, "min", minute, as_minute],
        [Hour, "hour", 3_600.0, "h", hour, as_hour],
        [Day, "day", 86_400.0, "d", day, as_day],
        [Week, "week", 604_800.0, "wk", week, as_week]

    );

    // A time symbol stands for the whole unit (`2h`, not `2hs`), so seconds have no name of their own on that scale.
    Unit!(

        [Second, [ScaleSI, "s"], [ScaleTime, ""]],
        [Hertz, [ScaleSI, "Hz"]],
        [Volt, [ScaleSI, "V"]],
        [Ampere, [ScaleSI, "A"]],
        [Ohm, [ScaleSI, "Ω"]],
        [Farad, [ScaleSI, "F"]],
        [Henry, [ScaleSI, "H"]],
        [Watt, [ScaleSI, "W"]],
        [Joule, [ScaleSI, "J"]],
        [Newton, [ScaleSI, "N"]],
        [Pascal, [ScaleSI, "Pa"]],
        [Coulomb, [ScaleSI, "C"]],
        [Lumen, [ScaleSI, "lm"]]

    );

    /// What every `Metric` has, whatever it holds. Only what is called on a value, or tells its kind by what it is given, can be here and on `Exact` both:
    /// a second `Metric::name` for another kind of value would leave `Metric::name(..)` with two to choose from.
    mod generic {

        use super::*;

        impl<U: Unit<M::Scale>,M: Magnitude,T> Metric<U,M,T> {

            pub const fn new(value: T) -> Self {return Self {value, magnitude: core::marker::PhantomData, unit: core::marker::PhantomData};}

        }

        impl<U: Unit<M::Scale>,M: Magnitude,T> Deref for Metric<U,M,T> {type Target = T; fn deref(&self) -> &Self::Target {return &self.value;}}
        impl<U: Unit<M::Scale>,M: Magnitude,T> DerefMut for Metric<U,M,T> {fn deref_mut(&mut self) -> &mut Self::Target {return &mut self.value;}}

        impl<U: Unit<M::Scale>,M: Magnitude,T: core::fmt::Display> core::fmt::Display for Metric<U,M,T> {

            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {

                // Forward the value to its own Display so `{:.3}`, `{:+}`, width etc.
                // still apply to the number, then append the symbol and unit.
                core::fmt::Display::fmt(&self.value, f)?;

                f.write_str(M::SYMBOL)?;

                return f.write_str(<U as Unit<M::Scale>>::NAME);

            }

        }

        impl<U: Unit<M::Scale>,M: Magnitude,T: core::fmt::Debug> core::fmt::Debug for Metric<U,M,T> {

            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {

                core::fmt::Debug::fmt(&self.value, f)?;

                f.write_str(M::SYMBOL)?;

                return f.write_str(<U as Unit<M::Scale>>::NAME);

            }

        }

        impl<U: Unit<M::Scale>,M: Magnitude,T: Copy + serde::Serialize> serde::Serialize for Metric<U,M,T> {

            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {

                return serde::ser::Serialize::serialize(&Wire::of::<U,M>(self.value), serializer);

            }

        }

    }

    mod inner {

        use super::*;

        impl<U: Unit<M::Scale>, M: Magnitude> Metric<U,M> {

            pub const MUL: f64 = M::MUL;
            pub const SYMBOL: &'static str = M::SYMBOL;
            pub const UNIT: &'static str = <U as Unit<M::Scale>>::NAME;
            pub const ZERO: Self = Self::new(0.0);

            pub const fn convert<N: Magnitude>(&self) -> Metric<U,N> where U: Unit<N::Scale> {
                
                return Metric::new(self.rescale::<N>());
            
            }

            /// The value as it would read in `N`, the quotient of the two sizes applied in one step so it is rounded once (test `conversion_rounds_once`): hours to milliseconds is a single multiply by 3,600,000.
            pub const fn rescale<N: Magnitude>(&self) -> f64 {

                let ((up, down), (to_up, to_down)) = (M::SIZE, N::SIZE);

                return Self::scale(self.value, up * to_down, down * to_up);

            }

            /// `x · up / down` in a single scaling step where it can; every cross-magnitude operation does its raw
            /// arithmetic first and then calls this, so they all round the same way.
            pub const fn scale(x: f64, up: f64, down: f64) -> f64 {

                if up == down {return x;}

                if up % down == 0.0 {return x * (up / down);}

                if down % up == 0.0 {return x / (down / up);}

                return x * up / down;

            }

        }

        impl<U: Unit<M::Scale>,M: Magnitude> From<Exact<U,M>> for Metric<U,M> {fn from(exact: Exact<U,M>) -> Self {return exact.as_metric();}}

        /// Reads a value saved on any scale the unit is measured on, and converts it on the way in: a saved
        /// `2 h` may be read into a field of milliseconds.
        impl<'de,U: Unit<M::Scale>,M: Magnitude> serde::Deserialize<'de> for Metric<U,M> {

            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {

                // Both sizes are in the root's base, so their quotient is the saved magnitude in terms of `M`.
                let ((value, (saved_up, saved_down)), (up, down)) = (Wire::deserialize(deserializer)?.read::<U,M,_>()?, M::SIZE);

                return Result::Ok(Self::new(Self::scale(value, saved_up * down, saved_down * up)));

            }

        }

        impl<U: Unit<M1::Scale> + Unit<M2::Scale>,M1: Magnitude,M2: Magnitude> PartialEq<Metric<U,M1>> for Metric<U,M2> {
            
            fn eq(&self, other: &Metric<U,M1>) -> bool {

                // Compare in the smaller unit, so the rescale is a multiply by an exact integer — the same
                // operation whichever side is on the left, which keeps equality symmetric.
                let ((up2, down2), (up1, down1)) = (M2::SIZE, M1::SIZE);

                if up2 * down1 >= up1 * down2 {return self.rescale::<M1>() == other.value;}

                return self.value == other.rescale::<M2>();
            
            }
        
        }

        impl<U: Unit<M1::Scale> + Unit<M2::Scale>,M1: Magnitude,M2: Magnitude> PartialOrd<Metric<U,M1>> for Metric<U,M2> {
            
            fn partial_cmp(&self, other: &Metric<U,M1>) -> Option<core::cmp::Ordering> {

                let ((up2, down2), (up1, down1)) = (M2::SIZE, M1::SIZE);

                if up2 * down1 >= up1 * down2 {return self.rescale::<M1>().partial_cmp(&other.value);}

                return self.value.partial_cmp(&other.rescale::<M2>());
            
            }
        
        }

        impl<U: Unit<M::Scale>, M: Magnitude> Neg for Metric<U,M> {type Output = Self; fn neg(mut self) -> Self::Output {self.value = -self.value; return self;}}

        // Addition
        impl<U: Unit<M1::Scale> + Unit<M2::Scale>, M1: Magnitude, M2: Magnitude> Add<Metric<U,M1>> for Metric<U,M2> {type Output = Self; fn add(self, rhs: Metric<U,M1>) -> Self::Output {return Self::new(self.value + rhs.rescale::<M2>());}}
        impl<U: Unit<M::Scale>, M: Magnitude> Add<f64> for Metric<U,M> {type Output = Self; fn add(self, rhs: f64) -> Self::Output {return Self::new(self.value + rhs);}}
        impl<U: Unit<M::Scale>, M: Magnitude> Add<Metric<U,M>> for f64 {type Output = Metric<U,M>; fn add(self, rhs: Metric<U,M>) -> Self::Output {return Metric::new(self + rhs.value);}}

        // Subtraction
        impl<U: Unit<M1::Scale> + Unit<M2::Scale>, M1: Magnitude, M2: Magnitude> Sub<Metric<U,M1>> for Metric<U,M2> {type Output = Self; fn sub(self, rhs: Metric<U,M1>) -> Self::Output {return Self::new(self.value - rhs.rescale::<M2>());}}
        impl<U: Unit<M::Scale>, M: Magnitude> Sub<f64> for Metric<U,M> {type Output = Self; fn sub(self, rhs: f64) -> Self::Output {return Self::new(self.value - rhs);}}
        impl<U: Unit<M::Scale>, M: Magnitude> Sub<Metric<U,M>> for f64 {type Output = Metric<U,M>; fn sub(self, rhs: Metric<U,M>) -> Self::Output {return Metric::new(self - rhs.value);}}
        
        // Multiplication
        impl<U: Unit<M::Scale>, M: Magnitude> Mul<f64> for Metric<U,M> {type Output = Self; fn mul(self, rhs: f64) -> Self::Output {return Self::new(self.value * rhs);}}
        impl<U: Unit<M::Scale>, M: Magnitude> Mul<Metric<U,M>> for f64 {type Output = Metric<U,M>; fn mul(self, rhs: Metric<U,M>) -> Self::Output {return Metric::new(self * rhs.value);}}

        // A rate times a time is a plain count: the raw product, scaled by both magnitudes' sizes at once.
        impl<M1: Magnitude, M2: Magnitude> Mul<Metric<Hertz,M1>> for Metric<Second,M2> where Hertz: Unit<M1::Scale>, Second: Unit<M2::Scale> {
            
            type Output = f64;
            
            fn mul(self, rhs: Metric<Hertz,M1>) -> f64 {

                let ((up1, down1), (up2, down2)) = (M1::SIZE, M2::SIZE);

                return Self::scale(self.value * rhs.value, up1 * up2, down1 * down2);

            }
        
        }

        impl<M1: Magnitude, M2: Magnitude> Mul<Metric<Second,M1>> for Metric<Hertz,M2> where Second: Unit<M1::Scale>, Hertz: Unit<M2::Scale> {type Output = f64; fn mul(self, rhs: Metric<Second,M1>) -> f64 {return rhs * self;}}

        // Division
        // A reciprocal comes out in the magnitude's `Inverse`. For an SI pair the two sizes cancel and the value is
        // just `1 / x`; for an hour, whose inverse is the base, the 3600 is divided out.
        impl<M: Magnitude> Div<Metric<Second,M>> for f64 where Second: Unit<M::Scale>, Hertz: Unit<<M::Inverse as Magnitude>::Scale> {
            
            type Output = Metric<Hertz,M::Inverse>;
            
            fn div(self, rhs: Metric<Second,M>) -> Self::Output {

                let ((up, down), (inverse_up, inverse_down)) = (M::SIZE, <M::Inverse as Magnitude>::SIZE);

                return Metric::new(Self::Output::scale(self / rhs.value, down * inverse_down, up * inverse_up));

            }
        
        }

        impl<M: Magnitude> Div<Metric<Hertz,M>> for f64 where Hertz: Unit<M::Scale>, Second: Unit<<M::Inverse as Magnitude>::Scale> {
            
            type Output = Metric<Second,M::Inverse>;
            
            fn div(self, rhs: Metric<Hertz,M>) -> Self::Output {

                let ((up, down), (inverse_up, inverse_down)) = (M::SIZE, <M::Inverse as Magnitude>::SIZE);

                return Metric::new(Self::Output::scale(self / rhs.value, down * inverse_down, up * inverse_up));

            }
        
        }

        // (x of M2) / (y of M1) is x/y lots of M2-per-M1: the same number that x/y of M2 reads as in M1.
        impl<U: Unit<M1::Scale> + Unit<M2::Scale>, M1: Magnitude, M2: Magnitude> Div<Metric<U,M1>> for Metric<U,M2> {type Output = f64; fn div(self, rhs: Metric<U,M1>) -> Self::Output {return Self::new(self.value / rhs.value).rescale::<M1>();}}
        impl<U: Unit<M::Scale>, M: Magnitude> Div<f64> for Metric<U,M> {type Output = Self; fn div(self, rhs: f64) -> Self::Output {return Self::new(self.value / rhs);}}

    }

    mod exact {

        use super::*;

        impl<U: Unit<M::Scale>,M: Magnitude> Exact<U,M> {

            /// The same amount counted in `N`: exact into a smaller magnitude, and into a larger one what doesn't make a whole one is dropped, towards nothing.
            pub const fn convert<N: Magnitude>(&self) -> Exact<U,N> where U: Unit<N::Scale> {return Metric::new(self.rescale::<N>());}

            /// The count as it would read in `N`, as `convert` gives it.
            pub const fn rescale<N: Magnitude>(&self) -> i128 {

                let ((up, down), (to_up, to_down)) = (M::SIZE, N::SIZE);

                assert!(up.fract() == 0.0 && down.fract() == 0.0 && to_up.fract() == 0.0 && to_down.fract() == 0.0, "Exact: a scale whose sizes are not whole can't be counted in");

                // each size is a whole number an `f64` holds exactly, and their products may not be: so those are worked out as whole numbers
                let (up, down) = (up as i128 * to_down as i128, down as i128 * to_up as i128);

                if up % down == 0 {return self.value.checked_mul(up / down).expect("Exact: past what an i128 holds");}

                if down % up == 0 {return self.value / (down / up);}

                return self.value.checked_mul(up).expect("Exact: past what an i128 holds") / down;

            }

            /// The count as an `f64`, for the maths that isn't whole.
            pub const fn as_metric(&self) -> Metric<U,M> {return Metric::new(self.value as f64);}

        }

        impl<U: Unit<M::Scale>,M: Magnitude> Metric<U,M> {

            /// Rounded to the nearest whole count.
            pub const fn as_exact(&self) -> Exact<U,M> {return Metric::new(self.value.round() as i128);}

        }

        /// As the `f64` kind reads, from any scale the unit is measured on; what was saved must come to a whole count of `M`, or it is refused and not rounded.
        impl<'de,U: Unit<M::Scale>,M: Magnitude> serde::Deserialize<'de> for Exact<U,M> {

            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {

                let ((value, (saved_up, saved_down)), (up, down)): ((i128, _), _) = (Wire::deserialize(deserializer)?.read::<U,M,_>()?, M::SIZE);
                let (up, down) = (saved_up as i128 * down as i128, saved_down as i128 * up as i128);

                return match value.checked_mul(up) {

                    Some(whole) if whole % down == 0 => Result::Ok(Self::new(whole / down)),

                    _ => Result::Err(serde::de::Error::custom(format_args!("{value} of what was saved is not a whole number of {}{}", M::SYMBOL, <U as Unit<M::Scale>>::NAME))),

                };

            }

        }

        // Compared in the smaller of the two magnitudes, which the larger goes into exactly.
        impl<U: Unit<M1::Scale> + Unit<M2::Scale>,M1: Magnitude,M2: Magnitude> PartialEq<Exact<U,M1>> for Exact<U,M2> {

            fn eq(&self, other: &Exact<U,M1>) -> bool {return self.partial_cmp(other) == Some(core::cmp::Ordering::Equal);}

        }

        impl<U: Unit<M1::Scale> + Unit<M2::Scale>,M1: Magnitude,M2: Magnitude> PartialOrd<Exact<U,M1>> for Exact<U,M2> {

            fn partial_cmp(&self, other: &Exact<U,M1>) -> Option<core::cmp::Ordering> {

                let ((up2, down2), (up1, down1)) = (M2::SIZE, M1::SIZE);

                if up2 * down1 >= up1 * down2 {return Some(self.rescale::<M1>().cmp(&other.value));}

                return Some(self.value.cmp(&other.rescale::<M2>()));

            }

        }

        impl<U: Unit<M::Scale>,M: Magnitude> Eq for Exact<U,M> {}
        impl<U: Unit<M::Scale>,M: Magnitude> Ord for Exact<U,M> {fn cmp(&self, other: &Self) -> core::cmp::Ordering {return self.value.cmp(&other.value);}}
        impl<U: Unit<M::Scale>,M: Magnitude> core::hash::Hash for Exact<U,M> {fn hash<H: core::hash::Hasher>(&self, state: &mut H) {self.value.hash(state);}}

        // Added and taken only in one magnitude, so nothing is dropped without `convert` being written.
        impl<U: Unit<M::Scale>,M: Magnitude> Neg for Exact<U,M> {type Output = Self; fn neg(self) -> Self {return Self::new(-self.value);}}
        impl<U: Unit<M::Scale>,M: Magnitude> Add for Exact<U,M> {type Output = Self; fn add(self, other: Self) -> Self {return Self::new(self.value + other.value);}}
        impl<U: Unit<M::Scale>,M: Magnitude> Sub for Exact<U,M> {type Output = Self; fn sub(self, other: Self) -> Self {return Self::new(self.value - other.value);}}
        impl<U: Unit<M::Scale>,M: Magnitude> Rem for Exact<U,M> {type Output = Self; fn rem(self, other: Self) -> Self {return Self::new(self.value % other.value);}}

        // A bare number counts in the magnitude of what it is put with.
        impl<U: Unit<M::Scale>,M: Magnitude> Add<i128> for Exact<U,M> {type Output = Self; fn add(self, by: i128) -> Self {return Self::new(self.value + by);}}
        impl<U: Unit<M::Scale>,M: Magnitude> Add<Exact<U,M>> for i128 {type Output = Exact<U,M>; fn add(self, to: Exact<U,M>) -> Exact<U,M> {return Metric::new(self + to.value);}}
        impl<U: Unit<M::Scale>,M: Magnitude> Sub<i128> for Exact<U,M> {type Output = Self; fn sub(self, by: i128) -> Self {return Self::new(self.value - by);}}
        impl<U: Unit<M::Scale>,M: Magnitude> Sub<Exact<U,M>> for i128 {type Output = Exact<U,M>; fn sub(self, from: Exact<U,M>) -> Exact<U,M> {return Metric::new(self - from.value);}}
        impl<U: Unit<M::Scale>,M: Magnitude> Mul<i128> for Exact<U,M> {type Output = Self; fn mul(self, by: i128) -> Self {return Self::new(self.value * by);}}
        impl<U: Unit<M::Scale>,M: Magnitude> Mul<Exact<U,M>> for i128 {type Output = Exact<U,M>; fn mul(self, of: Exact<U,M>) -> Exact<U,M> {return Metric::new(self * of.value);}}
        impl<U: Unit<M::Scale>,M: Magnitude> Div<i128> for Exact<U,M> {type Output = Self; fn div(self, by: i128) -> Self {return Self::new(self.value / by);}}
        impl<U: Unit<M::Scale>,M: Magnitude> Rem<i128> for Exact<U,M> {type Output = Self; fn rem(self, by: i128) -> Self {return Self::new(self.value % by);}}

        /// How many whole `other`s there are in this, whatever magnitude each is in: both are counted in the smaller of the two, so only what is less than one `other` is dropped.
        impl<U: Unit<M1::Scale> + Unit<M2::Scale>,M1: Magnitude,M2: Magnitude> Div<Exact<U,M1>> for Exact<U,M2> {

            type Output = i128;

            fn div(self, other: Exact<U,M1>) -> i128 {

                let ((up2, down2), (up1, down1)) = (M2::SIZE, M1::SIZE);

                return if up2 * down1 >= up1 * down2 {self.rescale::<M1>() / other.value} else {self.value / other.rescale::<M2>()};

            }

        }

        /// A rate times a time is a plain count, as it is for the `f64` kind: here the whole part of it.
        impl<M1: Magnitude,M2: Magnitude> Mul<Exact<Hertz,M1>> for Exact<Second,M2> where Hertz: Unit<M1::Scale>, Second: Unit<M2::Scale> {

            type Output = i128;

            fn mul(self, rate: Exact<Hertz,M1>) -> i128 {

                let ((up1, down1), (up2, down2)) = (M1::SIZE, M2::SIZE);

                return (self.value * rate.value).checked_mul(up1 as i128 * up2 as i128).expect("Exact: past what an i128 holds") / (down1 as i128 * down2 as i128);

            }

        }

        impl<M1: Magnitude,M2: Magnitude> Mul<Exact<Second,M1>> for Exact<Hertz,M2> where Second: Unit<M1::Scale>, Hertz: Unit<M2::Scale> {type Output = i128; fn mul(self, time: Exact<Second,M1>) -> i128 {return time * self;}}

        // Between the two kinds. A whole count is always an `f64` amount (a near one, past 2^53); the other way is taken only when nothing would be lost.
        impl<U: Unit<M::Scale>,M: Magnitude> TryFrom<Metric<U,M>> for Exact<U,M> {

            type Error = Fail;

            fn try_from(amount: Metric<U,M>) -> Result<Self,Fail> {

                if amount.value.fract() != 0.0 || !amount.value.is_finite() || amount.value.abs() >= 2f64.powi(127) {return Result::Err(Fail!("{amount} is not a whole count"));}

                return Result::Ok(Self::new(amount.value as i128));

            }

        }

        impl<U: Unit<M1::Scale> + Unit<M2::Scale>,M1: Magnitude,M2: Magnitude> PartialEq<Exact<U,M1>> for Metric<U,M2> {fn eq(&self, other: &Exact<U,M1>) -> bool {return *self == other.as_metric();}}
        impl<U: Unit<M1::Scale> + Unit<M2::Scale>,M1: Magnitude,M2: Magnitude> PartialEq<Metric<U,M1>> for Exact<U,M2> {fn eq(&self, other: &Metric<U,M1>) -> bool {return self.as_metric() == *other;}}
        impl<U: Unit<M1::Scale> + Unit<M2::Scale>,M1: Magnitude,M2: Magnitude> PartialOrd<Exact<U,M1>> for Metric<U,M2> {fn partial_cmp(&self, other: &Exact<U,M1>) -> Option<core::cmp::Ordering> {return self.partial_cmp(&other.as_metric());}}
        impl<U: Unit<M1::Scale> + Unit<M2::Scale>,M1: Magnitude,M2: Magnitude> PartialOrd<Metric<U,M1>> for Exact<U,M2> {fn partial_cmp(&self, other: &Metric<U,M1>) -> Option<core::cmp::Ordering> {return self.as_metric().partial_cmp(other);}}

        // One of each kind together is an `f64` amount, in the magnitude of the one on the left.
        impl<U: Unit<M1::Scale> + Unit<M2::Scale>,M1: Magnitude,M2: Magnitude> Add<Exact<U,M1>> for Metric<U,M2> {type Output = Metric<U,M2>; fn add(self, other: Exact<U,M1>) -> Self::Output {return self + other.as_metric();}}
        impl<U: Unit<M1::Scale> + Unit<M2::Scale>,M1: Magnitude,M2: Magnitude> Add<Metric<U,M1>> for Exact<U,M2> {type Output = Metric<U,M2>; fn add(self, other: Metric<U,M1>) -> Self::Output {return self.as_metric() + other;}}
        impl<U: Unit<M1::Scale> + Unit<M2::Scale>,M1: Magnitude,M2: Magnitude> Sub<Exact<U,M1>> for Metric<U,M2> {type Output = Metric<U,M2>; fn sub(self, other: Exact<U,M1>) -> Self::Output {return self - other.as_metric();}}
        impl<U: Unit<M1::Scale> + Unit<M2::Scale>,M1: Magnitude,M2: Magnitude> Sub<Metric<U,M1>> for Exact<U,M2> {type Output = Metric<U,M2>; fn sub(self, other: Metric<U,M1>) -> Self::Output {return self.as_metric() - other;}}

    }

    mod wire {

        use super::*;

        /// A value saved without `scale` is read as SI.
        #[derive(serde::Serialize, serde::Deserialize)]
        pub struct Wire<'a,T> {value: T, #[serde(default)] scale: &'a str, si: &'a str, unit: &'a str}

        impl<'a,T> Wire<'a,T> {

            /// What a `Metric` of `U` in `M` is saved as.
            pub fn of<U: Unit<M::Scale>,M: Magnitude>(value: T) -> Self {return Wire {value, scale: <M::Scale as Scale>::NAME, si: M::SYMBOL, unit: <U as Unit<M::Scale>>::NAME};}

            /// The value, and the size of the magnitude it was saved in: looked up in the scales `U` is measured on, of which the one `M` is on need not be it.
            pub fn read<U: Unit<M::Scale>,M: Magnitude,E: serde::de::Error>(self) -> Result<(T, (f64, f64)), E> {

                let scale = if self.scale.is_empty() {<ScaleSI as Scale>::NAME} else {self.scale};

                // The unit's own list is the only place the saved scale's name can be turned into its symbols and sizes.
                let Some((_, name, symbols, sizes)) = <U as Unit<M::Scale>>::SCALES.iter().find(|(known, ..)| *known == scale) else {

                    return Result::Err(E::custom(format_args!("scale mismatch: {} is not measured on a scale called {:?}", <U as Unit<M::Scale>>::NAME, scale)));

                };

                if self.unit != *name {

                    return Result::Err(E::custom(format_args!("unit mismatch: expected {}, got {}", name, self.unit)));

                }

                let Some(idx) = symbols.iter().position(|symbol| *symbol == self.si) else {

                    return Result::Err(E::custom(format_args!("unknown symbol {:?} on the {} scale", self.si, scale)));

                };

                return Result::Ok((self.value, sizes[idx]));

            }

        }

    }

    #[cfg(test)]
    mod tests {

        use super::*;

        #[test]
        fn a_whole_count_converts_exactly_down_and_drops_the_rest_up() {

            const TWO_HOURS: Exact<Second,Nano> = Exact::<Second,Hour>::hour(2).convert();

            assert_eq!(TWO_HOURS.value, 7_200_000_000_000);
            assert_eq!((Exact::<Second,Minute>::minute(150).as_hour().value, Exact::<Second,Minute>::minute(-150).as_hour().value, Exact::<Second,Milli>::milli(1999).as_base().value), (2, -2, 1));
            assert_eq!((Exact::<Second,Week>::week(1).as_nano().value, Exact::<Second,Peta>::peta(1).rescale::<Femto>()), (604_800_000_000_000, 10i128.pow(30)));

            // where an `f64` would have rounded: one more than it can hold exactly, there and back
            let big = Exact::<Second,Milli>::new((1i128 << 53) + 1);

            assert_eq!((big.as_micro().as_milli(), big.as_metric().value as i128 == big.value, big.to_string()), (big, false, "9007199254740993ms".to_string()));
            assert_eq!((Metric::<Second,Milli>::new(2.5).as_exact().value, Metric::<Second,Milli>::new(-2.4).as_exact().value, Metric::from(Exact::<Second,Hour>::new(3)).value), (3, -2, 3.0));

        }

        #[test]
        fn whole_counts_are_ordered_across_magnitudes_and_add_within_one() {

            let (hour, minutes) = (Exact::<Second,Hour>::hour(1), Exact::<Second,Minute>::minute(60));

            assert!(hour == minutes && minutes == hour && hour < Exact::<Second,Minute>::minute(61) && Exact::<Second,Nano>::nano(1) < hour && hour > Exact::<Second,Nano>::nano(-1));
            assert_eq!(((minutes + minutes).value, (minutes - minutes * 3).value, (-minutes / 7).value, minutes.max(Exact::new(61)).value), (120, -120, -8, 61));

            let mut set = std::collections::BTreeSet::from([Exact::<Second,Milli>::new(5), Exact::new(-5), Exact::new(0)]);

            assert_eq!((set.pop_first().map(|least| least.value), std::collections::HashSet::from([hour, hour]).len()), (Some(-5), 1));

        }

        #[test]
        fn whole_counts_divide_into_whole_parts_and_what_is_left() {

            let seconds = Exact::<Second,Base>::base(7384);

            // two hours, three minutes and four seconds
            assert_eq!((seconds / Exact::<Second,Hour>::hour(1), (seconds % Exact::<Second,Hour>::hour(1).convert()) / Exact::<Second,Minute>::minute(1), (seconds % 60).value), (2, 3, 4));
            assert_eq!((Exact::<Second,Hour>::hour(2) / Exact::<Second,Minute>::minute(45), Exact::<Second,Minute>::minute(-150) / Exact::<Second,Hour>::hour(1)), (2, -2));
            assert_eq!(((2 * seconds).value, (seconds * 2).value, (seconds + 16).value, (16 + seconds).value, (seconds - 384).value, (8000 - seconds).value), (14_768, 14_768, 7400, 7400, 7000, 616));

            // 250 times a second for two minutes; and a rate too slow to come to a whole one
            assert_eq!((Exact::<Second,Minute>::minute(2) * Exact::<Hertz,Base>::base(250), Exact::<Hertz,Kilo>::kilo(3) * Exact::<Second,Milli>::milli(1500), Exact::<Second,Milli>::milli(999) * Exact::<Hertz,Base>::base(1)), (30_000, 4500, 0));

        }

        #[test]
        fn the_two_kinds_meet_as_an_f64_and_part_only_where_nothing_is_lost() {

            let (whole, float) = (Exact::<Second,Minute>::minute(90), Metric::<Second,Hour>::hour(1.5));

            assert!(whole == float && float == whole && whole < Metric::<Second,Hour>::hour(1.6) && float > Exact::<Second,Base>::base(5399));
            assert_eq!(((float + whole).value, (whole + float).value, (float - whole).value, (whole - float).value), (3.0, 180.0, 0.0, 0.0));

            let back: Metric<Second,Minute> = whole.into();

            assert_eq!((back.value, Exact::try_from(back).ok(), Exact::try_from(Metric::<Second,Minute>::minute(-7.0)).ok().map(|whole| whole.value)), (90.0, Some(whole), Some(-7)));
            assert!(Exact::try_from(float).is_err() && Exact::try_from(Metric::<Second,Hour>::hour(f64::NAN)).is_err() && Exact::try_from(Metric::<Second,Hour>::hour(f64::INFINITY)).is_err() && Exact::try_from(Metric::<Second,Hour>::hour(1e40)).is_err());
            assert_eq!((float.as_exact().value, float.convert::<Minute>().as_exact(), Exact::try_from(float.convert::<Minute>()).ok()), (2, whole, Some(whole)));

        }

        #[test]
        fn the_two_kinds_share_their_makers_and_their_saved_form() {

            // one `hour` for both, told apart by what it is given
            let (float, whole): (Metric<Second,Hour>, Exact<Second,Hour>) = (Metric::hour(2.0), Metric::hour(2));

            assert_eq!((float.value, whole.value, serde_json::to_string(&float).unwrap(), serde_json::to_string(&whole).unwrap()), (2.0, 2, r#"{"value":2.0,"scale":"time","si":"h","unit":""}"#.to_string(), r#"{"value":2,"scale":"time","si":"h","unit":""}"#.to_string()));

            // read into another magnitude, exactly; and refused where it would not be a whole count
            let saved = serde_json::to_string(&whole).unwrap();

            assert_eq!((serde_json::from_str::<Exact<Second,Milli>>(&saved).unwrap().value, serde_json::from_str::<Exact<Second,Hour>>(&saved).unwrap()), (7_200_000, whole));
            assert!(serde_json::from_str::<Exact<Second,Day>>(&saved).is_err() && serde_json::from_str::<Exact<Second,Hour>>(r#"{"value":2.5,"scale":"time","si":"h","unit":""}"#).is_err());
            assert_eq!(serde_json::from_str::<Exact<Second,Nano>>(r#"{"value":-3,"si":"m","unit":"s"}"#).unwrap().value, -3_000_000, "no scale named is SI");

        }

        #[test]
        fn pow10_matches_the_literals_across_every_conversion() {

            let literals = [1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22, 1e23, 1e24, 1e25, 1e26, 1e27, 1e28, 1e29, 1e30];

            for (power, literal) in literals.iter().enumerate() {assert_eq!((power as i32).pow10(), *literal, "10^{power}");}

            // The widest step there is: Peta down to Femto.
            assert_eq!(Metric::<Second,Peta>::peta(1.0).as_femto().value, 1e30);

            // Going down divides by 10^30, which no f64 holds exactly, so the last bit can differ from the literal.
            let down = Metric::<Second,Femto>::femto(1.0).as_peta().value;
            assert!((down / 1e-30 - 1.0).abs() <= f64::EPSILON, "{down:e}");

            assert_eq!((-3i8).pow10(), 1e-3);

        }

        #[test]
        fn from_f64_takes_both_ends_of_every_width() {

            assert_eq!((u8::from_f64(255.0).unwrap(), u8::from_f64(255.9).unwrap(), u8::from_f64(-0.9).unwrap()), (255, 255, 0));
            assert!(u8::from_f64(256.0).is_err() && u8::from_f64(-1.0).is_err() && u8::from_f64(f64::NAN).is_err() && u8::from_f64(f64::INFINITY).is_err());

            assert_eq!((i8::from_f64(127.9).unwrap(), i8::from_f64(-128.0).unwrap(), i8::from_f64(-128.9).unwrap()), (127, -128, -128));
            assert!(i8::from_f64(128.0).is_err() && i8::from_f64(-129.0).is_err() && i8::from_f64(f64::NEG_INFINITY).is_err());

            assert_eq!((u32::from_f64(u32::MAX as f64).unwrap(), i32::from_f64(i32::MIN as f64).unwrap(), i32::from_f64(i32::MAX as f64).unwrap()), (u32::MAX, i32::MIN, i32::MAX));
            assert!(u32::from_f64(4294967296.0).is_err() && i32::from_f64(-2147483649.0).is_err());

            // The widest types can't tell MAX from MAX + 1 as an f64, so the first value refused is 2^64 (or 2^63).
            assert_eq!(i64::from_f64(i64::MIN as f64).unwrap(), i64::MIN);
            assert!(u64::from_f64(18446744073709551616.0).is_err() && i64::from_f64(9223372036854775808.0).is_err());

        }

        #[test]
        fn time_converts_within_its_scale_and_across_to_si() {

            const DAY: Metric<Second,Day> = Metric::<Second,Day>::day(1.0);
            const HOURS: f64 = DAY.as_hour().value;

            assert_eq!((HOURS, DAY.as_minute().value, DAY.as_base().value, DAY.as_milli().value), (24.0, 1_440.0, 86_400.0, 86_400_000.0));
            assert_eq!(Metric::<Second,Milli>::milli(5_400_000.0).as_hour().value, 1.5);
            assert_eq!(Metric::<Second,Week>::week(2.0).as_day().value, 14.0);
            assert_eq!(Metric::<Second,Minute>::minute(90.0).as_kilo().value, 5.4);

            // Comparing, adding and dividing work across the two scales as they do across prefixes.
            let (hour, minutes) = (Metric::<Second,Hour>::hour(1.0), Metric::<Second,Minute>::minute(60.0));

            assert!(hour == minutes && minutes == hour && hour > Metric::<Second,Kilo>::kilo(3.5) && Metric::<Second,Base>::base(3_600.0) == hour);
            assert_eq!(((hour + minutes).value, (minutes - hour).value, DAY / hour, hour / Metric::<Second,Milli>::milli(1.0)), (2.0, 0.0, 24.0, 3_600_000.0));

            // A rate times a time is a count, whatever the two are measured in.
            assert_eq!((Metric::<Hertz,Kilo>::kilo(2.0) * minutes, minutes * Metric::<Hertz,Kilo>::kilo(2.0)), (7_200_000.0, 7_200_000.0));
            assert_eq!(Metric::<Hertz,Mega>::mega(2.0) * Metric::<Second,Milli>::milli(3.0), 6_000.0);

            // 1/ms is kHz, untouched; 1/h has no partner on its scale, so it is plain Hz.
            let per_hour: Metric<Hertz,Base> = 1.0 / hour;

            assert_eq!(((1.0 / Metric::<Second,Milli>::milli(4.0)).value, per_hour.value, (9.0 / Metric::<Second,Minute>::minute(3.0)).value), (0.25, 1.0 / 3_600.0, 0.05));

            // One multiply, where going through seconds first would be two.
            assert_eq!(Metric::<Second,Hour>::hour(0.07).as_milli().value, 0.07 * 3_600_000.0);

        }

        /// A scale counted in a member of the time scale, which is itself counted in SI's base: two steps from the root.
        #[derive(Clone, Copy)]
        struct ScaleShift;

        #[derive(Debug, Clone, Copy)]
        struct Shift;

        const impl Scale for ScaleShift {

            type Base = Hour;

            const NAME: &'static str = "shift";
            const LABELS: &'static [&'static str] = &["shift"];
            const SYMBOL: &'static [&'static str] = &["sh"];
            const MUL: &'static [f64] = &[8.0];
            const SIZES: &'static [(f64, f64)] = &[Shift::SIZE];

        }

        const impl Magnitude for Shift {type Scale = ScaleShift; type Inverse = Base; const IDX: usize = 0; const SIZE: (f64, f64) = Self::size();}

        const impl Unit<ScaleShift> for Second {const NAME: &'static str = ""; const SCALES: &'static [OnScale] = Second::SCALES;}

        #[test]
        fn scales_stack_to_any_depth() {

            const SHIFTS: Metric<Second,Shift> = Metric::new(3.0);
            const IN_MILLIS: f64 = SHIFTS.convert::<Milli>().value;

            assert_eq!((IN_MILLIS, SHIFTS.convert::<Day>().value, SHIFTS.convert::<Hour>().value, SHIFTS.convert::<Base>().value), (86_400_000.0, 1.0, 24.0, 86_400.0));
            assert_eq!((Metric::<Second,Kilo>::kilo(57.6).convert::<Shift>().value, Metric::<Second,Week>::week(1.0).convert::<Shift>().value), (2.0, 21.0));
            assert!(SHIFTS == Metric::<Second,Day>::day(1.0) && Metric::<Second,Milli>::milli(1.0) < SHIFTS);
            assert_eq!((1.0 / Metric::<Second,Shift>::new(1.0)).value, 1.0 / 28_800.0);

        }

        #[test]
        fn each_member_reads_its_row_of_the_scale() {

            assert_eq!((Milli::NAME, Milli::SYMBOL, Milli::MUL, ScaleSI::POW[Milli::IDX], Milli::IDX), ("milli", "m", 1e-3, -3, 4));
            assert_eq!((Hour::NAME, Hour::SYMBOL, Hour::MUL, Hour::IDX), ("hour", "h", 3_600.0, 1));
            assert_eq!((<ScaleSI as Scale>::NAME, <ScaleTime as Scale>::NAME, <ScaleTime as Scale>::LABELS), ("si", "time", &["minute", "hour", "day", "week"][..]));
            assert_eq!((Metric::<Second,Hour>::SYMBOL, Metric::<Second,Hour>::UNIT, Metric::<Second,Milli>::UNIT, Metric::<Second,Milli>::MUL), ("h", "", "s", 1e-3));

        }

        #[test]
        fn time_shows_and_saves_with_its_scale() {

            assert_eq!((Metric::<Second,Hour>::hour(2.0).to_string(), Metric::<Second,Milli>::milli(2.0).to_string(), format!("{:?}", Metric::<Second,Minute>::minute(1.5))), ("2h".to_string(), "2ms".to_string(), "1.5min".to_string()));

            // `h` is hour on the time scale and hecto on SI; the saved scale says which.
            let saved = serde_json::to_string(&Metric::<Second,Hour>::hour(2.0)).unwrap();

            assert_eq!(saved, r#"{"value":2.0,"scale":"time","si":"h","unit":""}"#);
            assert_eq!(serde_json::from_str::<Metric<Second,Minute>>(&saved).unwrap().value, 120.0);
            assert_eq!(serde_json::from_str::<Metric<Second,Base>>(r#"{"value":2.0,"scale":"si","si":"h","unit":"s"}"#).unwrap().value, 200.0);

            // Saved before scales existed: read as SI.
            assert_eq!(serde_json::from_str::<Metric<Hertz,Base>>(r#"{"value":350.0,"si":"m","unit":"Hz"}"#).unwrap().value, 0.35);

            // A value saved on one scale may be read into a field on another, as long as the unit is measured on both.
            assert_eq!(serde_json::from_str::<Metric<Second,Milli>>(&saved).unwrap().value, 7_200_000.0);
            assert_eq!(serde_json::from_str::<Metric<Second,Hour>>(r#"{"value":5400.0,"scale":"si","si":"","unit":"s"}"#).unwrap().value, 1.5);
            assert_eq!(serde_json::from_str::<Metric<Hertz,Nano>>(r#"{"value":1234.5,"scale":"si","si":"m","unit":"Hz"}"#).unwrap().value, 1_234_500_000.0);

            // Volts aren't measured in hours, a symbol has to be on the scale it names, and the unit has to match.
            assert!(serde_json::from_str::<Metric<Volt,Base>>(r#"{"value":1.0,"scale":"time","si":"h","unit":""}"#).is_err());
            assert!(serde_json::from_str::<Metric<Second,Hour>>(r#"{"value":1.0,"scale":"time","si":"k","unit":""}"#).is_err());
            assert!(serde_json::from_str::<Metric<Second,Base>>(r#"{"value":1.0,"scale":"si","si":"k","unit":"Hz"}"#).is_err());
            assert!(serde_json::from_str::<Metric<Second,Base>>(r#"{"value":1.0,"scale":"moon","si":"k","unit":"s"}"#).is_err());

        }

        #[test]
        fn derived_exp_matches_the_literals() {

            assert_eq!(Femto::MUL, 1e-15); assert_eq!(Pico::MUL, 1e-12); assert_eq!(Nano::MUL, 1e-9);
            assert_eq!(Micro::MUL, 1e-6); assert_eq!(Milli::MUL, 1e-3); assert_eq!(Centi::MUL, 1e-2);
            assert_eq!(Deci::MUL, 1e-1); assert_eq!(Base::MUL, 1.0); assert_eq!(Deca::MUL, 1e1);
            assert_eq!(Hecto::MUL, 1e2); assert_eq!(Kilo::MUL, 1e3); assert_eq!(Mega::MUL, 1e6);
            assert_eq!(Giga::MUL, 1e9); assert_eq!(Tera::MUL, 1e12); assert_eq!(Peta::MUL, 1e15);

        }

        /// Scaling by one magnitude and then dividing by the other rounds twice, and gives 1234499999.9999998 for the first case here.
        #[test]
        fn conversion_rounds_once() {

            assert_eq!(Metric::<Hertz,Milli>::milli(1234.5).as_nano().value, 1_234_500_000.0);
            assert_eq!(Metric::<Hertz,Milli>::milli(350.0).as_base().value, 0.35);
            assert_eq!(Metric::<Hertz,Base>::base(0.35).as_milli().value, 350.0);

        }

        #[test]
        fn equality_is_symmetric() {

            let a = Metric::<Hertz,Milli>::milli(350.0);
            let b = Metric::<Hertz,Base>::base(0.35);

            assert!(a == b && b == a);

        }

        #[test]
        fn cross_magnitude_arithmetic() {

            assert_eq!((Metric::<Hertz,Base>::base(1.0) - Metric::<Hertz,Milli>::milli(250.0)).value, 0.75);
            assert_eq!((Metric::<Hertz,Base>::base(1.0) + Metric::<Hertz,Milli>::milli(250.0)).value, 1.25);
            assert_eq!(Metric::<Hertz,Base>::base(1.0) / Metric::<Hertz,Milli>::milli(250.0), 4.0);

        }

    }

}

/// Points in time and stretches of it: a `Moment`, an `Offset` from UTC and the `Date` a moment is at one, and a `TimeInterval` between two points of either clock. Amounts of time are `metric`'s.
pub mod time {

    use super::*;
    use metric::*;
    use std::time::*;

    /// A point in time, as the whole nanoseconds from the start of 1970 (UTC) to it: exact, ordered, and the same after it has been saved and read.
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Moment {since: Exact<Second,Nano>}

    /// How far ahead of UTC a clock reads: what makes a day and a time of day of a `Moment`. It is fixed, and knows nothing of the seasons a place changes its clocks by.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Offset {ahead: Exact<Second,Base>}

    /// A `Moment` as a calendar and a clock read it at an `Offset`. Made by hand it may be a day there isn't, which `moment` refuses.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Date {pub year: i64, pub month: u8, pub day: u8, pub hour: u8, pub minute: u8, pub second: u8, pub nanos: u32, pub offset: Offset}

    crate::ListedEnum!(Weekday {Mon, Tue, Wed, Thu, Fri, Sat, Sun});

    /// A stretch of time held as three linked values (start, finish and duration), any two giving the third; each is filled in once through `&self`, so it can be a `static`.
    /// Use it as a stopwatch (`start` ... `finish`), or as a deadline by giving it a duration or a finish ahead of time; the `set_*` methods and `reset` replace values and need `&mut self`.
    #[derive(Clone, Debug)]
    pub struct TimeInterval<T = Instant> {start: OnceLock<T>, finish: OnceLock<T>, duration: OnceLock<Duration>}

    mod moment {

        use super::*;

        impl Moment {

            pub fn now() -> Self {return SystemTime::now().into();}

            pub const fn new(since: Exact<Second,Nano>) -> Self {return Self {since};}

            /// How long after the start of 1970 (UTC) it is; before it, less than nothing.
            pub const fn since(&self) -> Exact<Second,Nano> {return self.since;}

            pub const fn date(&self, offset: Offset) -> Date {

                // counted down from the moment, so a time before 1970 still has its day behind it and its time of day ahead
                let local = self.since.value + offset.ahead.value * 1_000_000_000;
                let (secs, nanos) = (local.div_euclid(1_000_000_000) as i64, local.rem_euclid(1_000_000_000) as u32);
                let ((year, month, day), clock) = (Date::of_days(secs.div_euclid(86_400)), secs.rem_euclid(86_400));

                return Date {year, month, day, hour: (clock / 3600) as u8, minute: (clock / 60 % 60) as u8, second: (clock % 60) as u8, nanos, offset};

            }

            /// The date and time this machine's own clock showed at this moment (see `Offset::local_at`).
            pub fn local(&self) -> Attempt<Date> {return Ok(self.date(Offset::local_at(*self)?));}

            /// How long from this moment to `later`; nothing if `later` is not after it.
            pub fn until(&self, later: Moment) -> Duration {return (later - *self).as_duration().unwrap_or_default();}

            /// As `Instant`'s: how long from `earlier` to this moment; nothing if `earlier` is not.
            pub fn saturating_duration_since(&self, earlier: Moment) -> Duration {return earlier.until(*self);}

            /// As `Instant`'s, and always `Some`: there is no moment a `Duration` away that this can't hold.
            pub fn checked_add(&self, duration: Duration) -> Option<Moment> {return Some(*self + duration);}

            /// As `checked_add`.
            pub fn checked_sub(&self, duration: Duration) -> Option<Moment> {return Some(*self - duration);}

        }

        impl From<SystemTime> for Moment {

            fn from(time: SystemTime) -> Self {

                return Moment::new(match time.duration_since(UNIX_EPOCH) {

                    Result::Ok(after) => after.into(),
                    Result::Err(before) => -Exact::from(before.duration()),

                });

            }

        }

        impl From<Moment> for SystemTime {

            fn from(moment: Moment) -> Self {

                return match moment.since.as_duration() {

                    Ok(after) => UNIX_EPOCH + after,
                    Err(_) => UNIX_EPOCH - (-moment.since).as_duration().unwrap_or_default(),

                };

            }

        }

        // An amount in any magnitude goes on in nanoseconds, into which every time magnitude that is whole nanoseconds goes exactly.
        impl<M: Magnitude> Add<Exact<Second,M>> for Moment where Second: Unit<M::Scale> {type Output = Moment; fn add(self, amount: Exact<Second,M>) -> Moment {return Moment::new(Metric::new(self.since.value + amount.rescale::<Nano>()));}}
        impl<M: Magnitude> Sub<Exact<Second,M>> for Moment where Second: Unit<M::Scale> {type Output = Moment; fn sub(self, amount: Exact<Second,M>) -> Moment {return Moment::new(Metric::new(self.since.value - amount.rescale::<Nano>()));}}

        impl Add<Duration> for Moment {type Output = Moment; fn add(self, amount: Duration) -> Moment {return Moment::new(self.since + Exact::<Second,Nano>::from(amount));}}
        impl Sub<Duration> for Moment {type Output = Moment; fn sub(self, amount: Duration) -> Moment {return Moment::new(self.since - Exact::<Second,Nano>::from(amount));}}

        /// From `earlier` to this one: less than nothing if it is the later of the two.
        impl Sub for Moment {type Output = Exact<Second,Nano>; fn sub(self, earlier: Moment) -> Self::Output {return self.since - earlier.since;}}

        /// As UTC in the form of RFC 3339, `2026-12-14T09:30:00Z`: what it is saved as, and what parsing one reads.
        impl std::fmt::Display for Moment {fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return std::fmt::Display::fmt(&self.date(Offset::UTC), f);}}
        impl std::fmt::Debug for Moment {fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return std::fmt::Display::fmt(self, f);}}

        impl std::str::FromStr for Moment {type Err = Fail; fn from_str(text: &str) -> Result<Self,Fail> {return Result::Ok(text.parse::<Date>()?.moment()?);}}

        impl Serialize for Moment {fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok,S::Error> {return serializer.collect_str(self);}}

        impl<'de> Deserialize<'de> for Moment {

            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self,D::Error> {

                return String::deserialize(deserializer)?.parse().map_err(|fail: Fail| serde::de::Error::custom(fail.msg().trim()));

            }

        }

    }

    mod offset {

        use super::*;

        impl Offset {

            pub const UTC: Offset = Offset {ahead: Exact::new(0)};

            /// `ahead` of UTC, or behind it by less than nothing; what is less than a second is dropped.
            pub const fn new<M: Magnitude>(ahead: Exact<Second,M>) -> Self where Second: Unit<M::Scale> {return Offset {ahead: Metric::new(ahead.rescale::<Base>())};}

            pub const fn ahead(&self) -> Exact<Second,Base> {return self.ahead;}

            /// How far ahead of UTC this machine's clock stands now, by the place it is set to.
            pub fn local() -> Attempt<Self> {return Self::local_at(Moment::now());}

            /// As `local`, as it stood at `moment`: a place that changes its clocks with the seasons has more than one offset, and the system knows which was in force when.
            #[cfg(unix)]
            pub fn local_at(moment: Moment) -> Attempt<Self> {

                /// The nine whole numbers every system's `struct tm` begins with, and room past them for whatever else one has (56 bytes in all on Linux and macOS).
                #[repr(C, align(8))]
                struct Tm {parts: [std::ffi::c_int; 9], _rest: [u64; 8]}

                unsafe extern "C" {fn localtime_r(time: *const std::ffi::c_long, out: *mut Tm) -> *mut Tm;}

                let secs = moment.since().value.div_euclid(1_000_000_000);
                let (Result::Ok(time), mut tm) = (std::ffi::c_long::try_from(secs), Tm {parts: [0; 9], _rest: [0; 8]}) else {return Err!("{moment} is past what this system's clock holds");};

                // sound because `time` and `tm` are both this function's own, and `Tm` is no smaller than the system's
                if unsafe {localtime_r(&time, &mut tm)}.is_null() {return Err!("this system has no local time for {moment}");}

                // what the local clock read then, less what UTC's did
                let [second, minute, hour, day, month, year, ..] = tm.parts;
                let local = Date::days(year as i64 + 1900, month as u8 + 1, day as u8) as i128 * 86_400 + hour as i128 * 3600 + minute as i128 * 60 + second as i128;

                return Ok(Offset {ahead: Exact::new(local - secs)});

            }

            /// Only Unix is asked: elsewhere it is an error and not a guess.
            #[cfg(not(unix))]
            pub fn local_at(moment: Moment) -> Attempt<Self> {return Err!("the local time for {moment} is not read on this system");}

        }

    }

    mod date {

        use super::*;

        impl Date {

            /// The moment this date and time is, if there is such a day and such a time on it.
            pub fn moment(&self) -> Attempt<Moment> {

                let long = match self.month {4 | 6 | 9 | 11 => 30, 2 if self.year % 4 == 0 && (self.year % 100 != 0 || self.year % 400 == 0) => 29, 2 => 28, _ => 31};

                if !(1..=12).contains(&self.month) || !(1..=long).contains(&self.day) {return Err!("there is no day {} of month {} in the year {}", self.day, self.month, self.year);}
                if self.hour > 23 || self.minute > 59 || self.second > 59 || self.nanos > 999_999_999 {return Err!("there is no time {:02}:{:02}:{:02} and {} nanoseconds", self.hour, self.minute, self.second, self.nanos);}

                let secs = Self::days(self.year, self.month, self.day) as i128 * 86_400 + self.hour as i128 * 3600 + self.minute as i128 * 60 + self.second as i128 - self.offset.ahead.value;

                return Ok(Moment::new(Exact::new(secs * 1_000_000_000 + self.nanos as i128)));

            }

            pub const fn weekday(&self) -> Weekday {

                // the first day of 1970 was a Thursday
                return Weekday::ALL[(Self::days(self.year, self.month, self.day) + 3).rem_euclid(7) as usize];

            }

            /// How many whole minutes into its day it is.
            pub const fn minutes(&self) -> u32 {return self.hour as u32 * 60 + self.minute as u32;}

            /// The time of day, as `13:59:44`.
            pub fn clock(&self) -> impl std::fmt::Display + use<> {

                let (hour, minute, second) = (self.hour, self.minute, self.second);

                return std::fmt::from_fn(move |f| write!(f, "{hour:02}:{minute:02}:{second:02}"));

            }

            /// The day, as `2026-12-14`.
            pub fn calendar(&self) -> impl std::fmt::Display + use<> {

                let (year, month, day) = (self.year, self.month, self.day);

                return std::fmt::from_fn(move |f| write!(f, "{year:04}-{month:02}-{day:02}"));

            }

            /// The days from the first of 1970 to a date, counted in years that begin in March so that the day a leap year adds comes last.
            pub(super) const fn days(year: i64, month: u8, day: u8) -> i64 {

                let (year, month) = if month <= 2 {(year - 1, month as i64 + 9)} else {(year, month as i64 - 3)};
                let (era, of_era) = (year.div_euclid(400), year.rem_euclid(400));

                return era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + (153 * month + 2) / 5 + day as i64 - 1 - 719_468;

            }

            /// `days` the other way: the year, month and day that many days from the first of 1970.
            pub(super) const fn of_days(days: i64) -> (i64, u8, u8) {

                let (era, of_era) = ((days + 719_468).div_euclid(146_097), (days + 719_468).rem_euclid(146_097));
                let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
                let of_year = of_era - (365 * year + year / 4 - year / 100);
                let month = (5 * of_year + 2) / 153;

                return (year + era * 400 + (month >= 10) as i64, (if month < 10 {month + 3} else {month - 9}) as u8, (of_year - (153 * month + 2) / 5 + 1) as u8);

            }

        }

        /// In the form of RFC 3339, with its offset: `2026-12-14T19:30:00+10:00`, or `Z` for none; what is less than a second is given only if there is any.
        impl std::fmt::Display for Date {

            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {

                write!(f, "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", self.year, self.month, self.day, self.hour, self.minute, self.second)?;

                if self.nanos > 0 {write!(f, ".{}", format!("{:09}", self.nanos).trim_end_matches('0'))?;}

                let ahead = self.offset.ahead.value;

                if ahead == 0 {return f.write_str("Z");}

                return write!(f, "{}{:02}:{:02}", if ahead < 0 {'-'} else {'+'}, ahead.abs() / 3600, ahead.abs() / 60 % 60);

            }

        }

        impl std::str::FromStr for Date {

            type Err = Fail;

            fn from_str(text: &str) -> Result<Self,Fail> {

                let bytes = text.as_bytes();

                // `count` digits from `from`, as a number
                let digits = |from: usize, count: usize| -> Option<u32> {bytes.get(from..from + count)?.iter().try_fold(0, |number, byte| byte.is_ascii_digit().then(|| number * 10 + (byte - b'0') as u32))};
                let is = |at: usize, any: &[u8]| bytes.get(at).is_some_and(|byte| any.contains(byte));

                let read = || -> Option<Date> {

                    if !(is(4, b"-") && is(7, b"-") && is(10, b"Tt ") && is(13, b":") && is(16, b":")) {return None;}

                    // what is less than a second: a point and at least one digit, of which nine are kept
                    let part = if is(19, b".") {bytes[20..].iter().take_while(|byte| byte.is_ascii_digit()).count()} else {0};

                    if is(19, b".") && part == 0 {return None;}

                    let nanos = (0..9).fold(0, |nanos, at| nanos * 10 + if at < part {(bytes[20 + at] - b'0') as u32} else {0});
                    let zone = if part > 0 {20 + part} else {19};

                    let ahead = match bytes.get(zone)? {

                        b'Z' | b'z' if bytes.len() == zone + 1 => 0,

                        sign @ (b'+' | b'-') if bytes.len() == zone + 6 && is(zone + 3, b":") => (digits(zone + 1, 2)? * 3600 + digits(zone + 4, 2)? * 60) as i128 * if *sign == b'-' {-1} else {1},

                        _ => return None,

                    };

                    return Some(Date {year: digits(0, 4)? as i64, month: digits(5, 2)? as u8, day: digits(8, 2)? as u8, hour: digits(11, 2)? as u8, minute: digits(14, 2)? as u8, second: digits(17, 2)? as u8, nanos, offset: Offset {ahead: Exact::new(ahead)}});

                };

                return match read() {Some(date) => Result::Ok(date), None => Result::Err(Fail!("{text:?} is not a date and time as `2026-12-14T09:30:00Z`"))};

            }

        }

    }

    mod weekday {

        use super::*;

        // `ListedEnum!` gives an enum its list and its names, and none of these.
        impl PartialEq for Weekday {fn eq(&self, other: &Self) -> bool {return self.as_usize() == other.as_usize();}}
        impl Eq for Weekday {}
        impl std::hash::Hash for Weekday {fn hash<H: std::hash::Hasher>(&self, state: &mut H) {self.as_usize().hash(state);}}
        impl std::fmt::Debug for Weekday {fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return f.write_str(self.name());}}
        impl std::fmt::Display for Weekday {fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return f.write_str(self.name());}}

    }

    /// Amounts of time to and from std's `Duration`, which holds none less than nothing.
    mod duration {

        use super::*;

        impl From<Duration> for Exact<Second,Nano> {fn from(amount: Duration) -> Self {return Exact::new(amount.as_nanos() as i128);}}
        impl From<Duration> for Metric<Second,Base> {fn from(amount: Duration) -> Self {return Metric::new(amount.as_secs_f64());}}

        impl<M: Magnitude> Exact<Second,M> where Second: Unit<M::Scale> {

            /// An error for an amount less than nothing, or more than a `Duration` holds.
            pub fn as_duration(&self) -> Attempt<Duration> {

                let nanos = self.rescale::<Nano>();

                return match (u64::try_from(nanos / 1_000_000_000), nanos >= 0) {

                    (Result::Ok(secs), true) => Ok(Duration::new(secs, (nanos % 1_000_000_000) as u32)),

                    _ => Err!("{self} is not an amount of time a Duration holds"),

                };

            }

        }

        impl<M: Magnitude> Metric<Second,M> where Second: Unit<M::Scale> {

            /// An error for an amount less than nothing, or one that is not a number.
            pub fn as_duration(&self) -> Attempt<Duration> {

                return match Duration::try_from_secs_f64(self.rescale::<Base>()) {Result::Ok(amount) => Ok(amount), Result::Err(_) => Err!("{self} is not an amount of time a Duration holds")};

            }

        }

    }

    mod interval {

        use super::*;

        const MILLISECOND: u64 = 1;
        const SECOND: u64 = MILLISECOND * 1000;
        const MINUTE: u64 = SECOND * 60;
        const HOUR: u64 = MINUTE * 60;
        const DAY: u64 = HOUR * 24;
        const WEEK: u64 = DAY * 7;
        const FORTNIGHT: u64 = WEEK * 2;
        const MONTH: u64 = YEAR / 12;
        const YEAR: u64 = DAY * 365;
        const DECADE: u64 = YEAR * 10;
        const CENTURY: u64 = YEAR * 100;

        /// The whole of a `TimeInterval` over one clock, which has to have what `Instant` has by these names: `now`, `checked_add`, `checked_sub`, `saturating_duration_since`.
        /// A macro and not a trait: the clocks are this module's two, and a trait would be a name in the crate that nobody outside could do anything with.
        macro_rules! Interval {

            ($T:ty) => {

                impl TimeInterval<$T> {

                    /// Starts it now if it hasn't started; either way, returns when it started.
                    pub fn start(&self) -> &$T {

                        return self.start.get_or_init(|| 

                            match (self.duration.get(), self.finish.get()) {

                                (Some(d), Some(f)) => f.checked_sub(*d).unwrap_or(*f),

                                (Some(d), None) => {

                                    let s = <$T>::now();
                                    let f = s.checked_add(*d).unwrap_or_else(|| s + Duration::from_millis(CENTURY));
                                    let _ = self.finish.set(f);

                                    s

                                },

                                (None, Some(f)) => {

                                    let mut s = <$T>::now();

                                    if &s > f {s = *f;}

                                    let _ = self.duration.set(f.saturating_duration_since(s));

                                    s

                                },

                                (None, None) => <$T>::now(),

                            }

                        );

                    }

                    /// Finishes it now if it has no finish yet (starting it first if needed); either way, returns the finish.
                    pub fn finish(&self) -> &$T {

                        return self.finish.get_or_init(|| 

                            match (self.start.get(), self.duration.get()) {

                                (Some(s), Some(d)) => s.checked_add(*d).unwrap_or_else(|| *s + Duration::from_millis(CENTURY)),

                                (Some(s), None) => {

                                    let f = <$T>::now().max(*s);

                                    let _ = self.duration.set(f.saturating_duration_since(*s));

                                    f

                                },

                                (None, Some(d)) => {

                                    let f = <$T>::now();

                                    let _ = self.start.set(f.checked_sub(*d).unwrap_or(f));

                                    f

                                },

                                (None, None) => <$T>::now(),

                            }

                        );

                    }

                    pub fn duration(&self) -> Option<&Duration> {

                        if let Some(duration) = self.duration.get() {return Some(duration);}

                        let (start, finish) = (self.start.get()?, self.finish.get()?);

                        return Some(self.duration.get_or_init(|| finish.saturating_duration_since(*start)));

                    }

                    pub fn set_start(&mut self, instant: $T) -> Attempt<Option<$T>> {

                        if let Some(finish) = self.finish.get() {

                            if &instant > finish {

                                return Err!("Start instant cannot be after finish instant.");

                            }

                            self.duration.take();

                            let _ = self.duration.set(finish.saturating_duration_since(instant));

                        } else if let Some(duration) = self.duration.get() {

                            let Some(finish) = instant.checked_add(*duration) else {

                                return Err!("Finish instant cannot be represented with the given duration.");

                            };

                            let _ = self.finish.set(finish);

                        }

                        let output = self.start.take();

                        let _ = self.start.set(instant);

                        return Ok(output);

                    }

                    pub fn set_finish(&mut self, instant: $T) -> Attempt<Option<$T>> {

                        if let Some(start) = self.start.get() {

                            if &instant < start {

                                return Err!("Finish instant cannot be before start instant.");

                            }

                            self.duration.take();

                            let _ = self.duration.set(instant.saturating_duration_since(*start));

                        } else if let Some(duration) = self.duration.get() {

                            let Some(start) = instant.checked_sub(*duration) else {

                                return Err!("Start instant cannot be represented with the given duration.");

                            };

                            let _ = self.start.set(start);

                        }

                        let output = self.finish.take();

                        let _ = self.finish.set(instant);

                        return Ok(output);

                    }

                    pub fn set_duration(&mut self, duration: Duration) -> Attempt<Option<Duration>> {

                        match (self.start.get(), self.finish.get()) {

                            (Some(start), _) => {

                                let Some(finish) = start.checked_add(duration) else {

                                    return Err!("Finish instant cannot be represented with the given duration.");

                                };

                                self.finish.take();
                                let _ = self.finish.set(finish);

                            },

                            (_, Some(finish)) => {

                                let Some(start) = finish.checked_sub(duration) else {

                                    return Err!("Start instant cannot be represented with the given duration.");

                                };

                                self.start.take();
                                let _ = self.start.set(start);

                            },

                            _ => {}

                        }

                        let output = self.duration.take();

                        let _ = self.duration.set(duration);

                        return Ok(output);

                    }

                    // Setting the ends (each only takes effect once) --------------------------------------------------------------

                    /// Sets the finish to `instant`, no earlier than the start; false if a finish was already set. Starts it if needed.
                    pub fn finish_at(&self, instant: $T) -> bool {return self.finish.set(instant.max(*self.start())).is_ok();}

                    /// Sets the finish `duration` after the start, starting it if needed; false if a finish was already set.
                    /// A duration too long to represent means "never" (a century on).
                    pub fn finish_after(&self, duration: Duration) -> bool {

                        let start = *self.start();

                        return self.finish_at(start.checked_add(duration).unwrap_or_else(|| start + Duration::from_millis(CENTURY)));

                    }

                    /// Clears all three, ready to be used again. (A duration left behind would fix the finish on the next `start`.)
                    pub fn reset(&mut self) -> (Option<$T>, Option<$T>, Option<Duration>) {

                        return (self.start.take(), self.finish.take(), self.duration.take());

                    }

                    // Reading it --------------------------------------------------------------------------------------------------

                    /// When it started, if it has been started (possibly at a time still to come).
                    pub fn started(&self) -> Option<&$T> {return self.start.get();}

                    /// Its finish, if one is set: a past one it stopped at, or a future one it is heading for.
                    pub fn finished(&self) -> Option<&$T> {return self.finish.get();}

                    pub fn has_started(&self) -> bool {return self.started().is_some_and(|start| <$T>::now() >= *start);}

                    /// A finish is set and has passed.
                    pub fn is_over(&self) -> bool {return self.finished().is_some_and(|finish| <$T>::now() >= *finish);}

                    /// Started and not over.
                    pub fn is_running(&self) -> bool {return self.has_started() && !self.is_over();}

                    /// Time from the start to now, or to the finish once that has passed (it stops counting there).
                    /// Zero if it hasn't started.
                    pub fn elapsed(&self) -> Duration {

                        let Some(start) = self.started() else {return Duration::ZERO;};

                        let end = self.finished().map_or_else(<$T>::now, |finish| (*finish).min(<$T>::now()));

                        return end.saturating_duration_since(*start);

                    }

                    /// Time left until the finish, zero once it is over; None if no finish is set.
                    /// The value to hand to a `wait_until_for` or a `sleep`.
                    pub fn remaining(&self) -> Option<Duration> {

                        return Some(self.finished()?.saturating_duration_since(<$T>::now()));

                    }

                    /// Time since the finish passed; zero before that, or if no finish is set.
                    pub fn overrun(&self) -> Duration {

                        return self.finished().map_or(Duration::ZERO, |finish| <$T>::now().saturating_duration_since(*finish));

                    }

                    /// How far through it is, from 0.0 to 1.0; None if no finish is set. An empty interval is 1.0.
                    pub fn progress(&self) -> Option<f64> {

                        let duration = self.duration()?;

                        if duration.is_zero() {return Some(1.0);}

                        return Some((self.elapsed().as_secs_f64() / duration.as_secs_f64()).min(1.0));

                    }

                    /// Blocks the thread until the finish; returns at once if it is over or no finish is set.
                    pub fn sleep_remaining(&self) {if let Some(left) = self.remaining() {std::thread::sleep(left);}}

                    // Against other times -----------------------------------------------------------------------------------------

                    /// `start <= instant < finish`; with no finish set, any instant from the start on. False if not started.
                    pub fn contains(&self, instant: &$T) -> bool {

                        return self.started().is_some_and(|start| start <= instant) && self.finished().is_none_or(|finish| instant < finish);

                    }

                    /// Whether the two share any time (an unset finish counts as open-ended). Touching end to start is not
                    /// overlapping, and an interval that hasn't started overlaps nothing.
                    pub fn overlaps(&self, other: &Self) -> bool {

                        let (Some(a), Some(b)) = (self.started(), other.started()) else {return false;};

                        return other.finished().is_none_or(|finish| a < finish) && self.finished().is_none_or(|finish| b < finish);

                    }

                }

                impl From<$T> for TimeInterval<$T> {fn from(instant: $T) -> Self {return (Some(instant), None, None).into();}}

                impl From<Duration> for TimeInterval<$T> {fn from(duration: Duration) -> Self {return (None, None, Some(duration)).into();}}

                /// A start after the finish is swapped with it, the two ends override a duration given with them, and a duration that puts an end out of the clock's range panics.
                impl From<(Option<$T>, Option<$T>, Option<Duration>)> for TimeInterval<$T> {

                    fn from((mut start, mut finish, duration): (Option<$T>, Option<$T>, Option<Duration>)) -> Self {

                        let mut output = <Self as Default>::default();

                        if let (Some(start), Some(finish)) = (start.as_mut(), finish.as_mut()) {

                            if start > finish {std::mem::swap(start, finish);}

                        }

                        if let Some(duration) = duration {output.duration.set(duration).unwrap();}

                        if let Some(instant) = start {output.set_start(instant).unwrap();}

                        if let Some(instant) = finish {output.set_finish(instant).unwrap();}

                        return output;

                    }

                }

                impl From<($T,$T)> for TimeInterval<$T> {

                    fn from((start, finish): ($T,$T)) -> Self {

                        return (Some(start), Some(finish), None).into();

                    }

                }

                impl From<[$T; 2]> for TimeInterval<$T> {

                    fn from([start, finish]: [$T; 2]) -> Self {

                        return (Some(start), Some(finish), None).into();

                    }

                }

                impl From<($T,Duration)> for TimeInterval<$T> {

                    fn from((start, duration): ($T,Duration)) -> Self {

                        return (Some(start), None, Some(duration)).into();

                    }

                }

                impl From<(Duration,$T)> for TimeInterval<$T> {

                    fn from((duration, finish): (Duration,$T)) -> Self {

                        return (None, Some(finish), Some(duration)).into();

                    }

                }

                /// `not started`, `1.2s` (no finish set), `1.2s of 5s` (heading for a finish), or `5s (over by 300ms)`.
                impl std::fmt::Display for TimeInterval<$T> {

                    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {

                        // Whole milliseconds: nobody reads the nanoseconds.
                        let round = |duration: Duration| Duration::from_millis(duration.as_millis() as u64);

                        if self.started().is_none() {return write!(f, "not started");}

                        let Some(duration) = self.duration() else {return write!(f, "{:?}", round(self.elapsed()));};

                        if self.is_over() {return write!(f, "{:?} (over by {:?})", round(*duration), round(self.overrun()));}

                        return write!(f, "{:?} of {:?}", round(self.elapsed()), round(*duration));

                    }

                }

            };

        }

        impl<T> Default for TimeInterval<T> {fn default() -> Self {return Self {start: OnceLock::new(), finish: OnceLock::new(), duration: OnceLock::new()};}}

        /// The steady clock's, with what only it has: `TimeInterval::NAME` finds these, and another kind having them too would leave it two to choose from.
        mod instant {

            use super::*;

            Interval!(Instant);

            impl TimeInterval {

                pub const MILLISECOND: Duration = Duration::from_millis(MILLISECOND);
                pub const SECOND: Duration = Duration::from_millis(SECOND);
                pub const MINUTE: Duration = Duration::from_millis(MINUTE);
                pub const HOUR: Duration = Duration::from_millis(HOUR);
                pub const DAY: Duration = Duration::from_millis(DAY);
                pub const WEEK: Duration = Duration::from_millis(WEEK);
                pub const FORTNIGHT: Duration = Duration::from_millis(FORTNIGHT);
                pub const MONTH: Duration = Duration::from_millis(MONTH);
                pub const YEAR: Duration = Duration::from_millis(YEAR);
                pub const DECADE: Duration = Duration::from_millis(DECADE);
                pub const CENTURY: Duration = Duration::from_millis(CENTURY);

                pub const fn default() -> Self {
                
                    return Self {start: OnceLock::new(), finish: OnceLock::new(), duration: OnceLock::new()};
            
                }

                /// A start after the finish is swapped with it, the two ends override a duration given with them, and a duration that puts an end out of `Instant`'s range panics.
                pub fn new(start: Option<Instant>, finish: Option<Instant>, duration: Option<Duration>) -> Self {return (start, finish, duration).into();}

            }

        }

        /// The calendar's: an interval between two `Moment`s has dates for its ends, and so can be saved.
        mod moment {

            use super::*;

            Interval!(Moment);

            #[derive(Serialize, Deserialize)]
            struct Saved {start: Option<Moment>, finish: Option<Moment>, duration: Option<Duration>}

            impl Serialize for TimeInterval<Moment> {

                fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok,S::Error> {

                    return Saved {start: self.started().copied(), finish: self.finished().copied(), duration: self.duration().copied()}.serialize(serializer);

                }

            }

            impl<'de> Deserialize<'de> for TimeInterval<Moment> {

                fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self,D::Error> {

                    let Saved {start, finish, duration} = Saved::deserialize(deserializer)?;

                    return Result::Ok((start, finish, duration).into());

                }

            }

        }

        #[cfg(test)]
        mod tests {

            use super::*;

            #[test]
            fn an_interval_between_moments_has_dates_for_its_ends_and_can_be_saved() {

                let start: Moment = "2000-03-01T09:30:00Z".parse().unwrap();
                let job: TimeInterval<Moment> = (start, Duration::from_secs(5400)).into();

                assert_eq!((job.finished().map(|finish| finish.to_string()), job.duration().copied(), job.contains(&(start + Duration::from_secs(60)))), (Some("2000-03-01T11:00:00Z".to_string()), Some(Duration::from_secs(5400)), true));

                // long over, by the calendar's clock
                assert!(job.is_over() && job.overrun() > TimeInterval::YEAR && job.elapsed() == Duration::from_secs(5400) && job.progress() == Some(1.0));

                let saved = serde_json::to_string(&job).unwrap();
                let back: TimeInterval<Moment> = serde_json::from_str(&saved).unwrap();

                assert_eq!(saved, r#"{"start":"2000-03-01T09:30:00Z","finish":"2000-03-01T11:00:00Z","duration":{"secs":5400,"nanos":0}}"#);
                assert_eq!((back.started(), back.finished(), back.duration()), (job.started(), job.finished(), job.duration()));

                // one still to run, and one with nothing set, which only the type tells from the steady clock's
                let ahead: TimeInterval<Moment> = Duration::from_secs(3600).into();
                let unset = TimeInterval::<Moment>::default();

                assert!(ahead.start() <= &Moment::now() && !ahead.is_over() && ahead.remaining().unwrap() > Duration::from_secs(3590) && ahead.overlaps(&ahead) && !unset.overlaps(&ahead));
                assert_eq!((unset.started(), serde_json::to_string(&unset).unwrap().as_str()), (None, r#"{"start":null,"finish":null,"duration":null}"#));

            }

            const SEC: Duration = TimeInterval::SECOND;

            /// Fixed instants around now, far enough apart that the test's own running time doesn't matter.
            fn at(seconds: i64) -> Instant {

                let now = Instant::now();

                return if seconds >= 0 {now + SEC * seconds as u32} else {now - SEC * (-seconds) as u32};

            }

            /// Both ends measured from one reading of the clock, so the length is exact.
            fn between(start: i64, finish: i64) -> TimeInterval {

                let begin = at(start);

                return TimeInterval::new(Some(begin), Some(begin + SEC * (finish - start) as u32), None);

            }

            #[test]
            fn any_two_give_the_third() {

                let (start, finish) = (at(0), at(0) + SEC * 10);

                let ends = TimeInterval::new(Some(start), Some(start + SEC * 10), None);
                assert_eq!(ends.duration(), Some(&(SEC * 10)));

                let from_start: TimeInterval = (start, SEC * 10).into();
                assert_eq!(from_start.finished(), Some(&(start + SEC * 10)));

                let from_finish: TimeInterval = (SEC * 10, finish).into();
                assert_eq!(from_finish.started(), Some(&(finish - SEC * 10)));

                let swapped: TimeInterval = [start + SEC * 10, start].into();
                assert_eq!((swapped.started(), swapped.duration()), (Some(&start), Some(&(SEC * 10))), "a start after the finish is swapped");

                let lone: TimeInterval = start.into();
                assert_eq!((lone.started(), lone.finished(), lone.duration()), (Some(&start), None, None), "a lone start stays the start");

            }

            #[test]
            fn a_static_stopwatch_fills_each_value_once() {

                static WATCH: TimeInterval = TimeInterval::default();

                assert!(!WATCH.has_started() && WATCH.elapsed().is_zero() && WATCH.to_string() == "not started");
                assert_eq!(WATCH.duration(), None);

                let start = *WATCH.start();
                assert_eq!(*WATCH.start(), start, "a second start changes nothing");

                assert_eq!(WATCH.duration(), None, "asking for the duration doesn't stop it");
                assert!(WATCH.is_running() && WATCH.remaining().is_none());

                std::thread::sleep(Duration::from_millis(20));

                let finish = *WATCH.finish();
                assert_eq!(*WATCH.finish(), finish, "a second finish changes nothing");
                assert!(!WATCH.finish_after(SEC) && WATCH.is_over());

                let length = *WATCH.duration().unwrap();
                assert!(length >= Duration::from_millis(20) && length == finish - start);

                std::thread::sleep(Duration::from_millis(10));
                assert_eq!(WATCH.elapsed(), length, "elapsed stops counting at the finish");

            }

            #[test]
            fn a_duration_given_first_becomes_a_deadline_on_start() {

                let timer: TimeInterval = (SEC * 5).into();

                assert!(timer.started().is_none() && timer.finished().is_none());

                let start = *timer.start();

                assert_eq!(timer.finished(), Some(&(start + SEC * 5)));
                assert!(timer.remaining().unwrap() > SEC * 4);

            }

            #[test]
            fn a_deadline_counts_down() {

                let (past, live, future) = (between(-20, -10), between(-10, 30), between(10, 20));

                assert!(past.is_over() && past.has_started() && !past.is_running());
                assert!(live.is_running() && !live.is_over());
                assert!(!future.has_started() && !future.is_running() && !future.is_over());

                assert_eq!((past.remaining(), future.elapsed(), live.overrun()), (Some(Duration::ZERO), Duration::ZERO, Duration::ZERO));
                assert!(live.remaining().unwrap() > SEC * 29 && live.remaining().unwrap() <= SEC * 30);
                assert!(past.overrun() >= SEC * 10 && past.elapsed() == SEC * 10);

                assert_eq!((past.progress(), future.progress()), (Some(1.0), Some(0.0)));
                assert!((live.progress().unwrap() - 0.25).abs() < 0.01);
                assert_eq!(between(5, 5).progress(), Some(1.0), "an empty interval is complete");
                assert_eq!(TimeInterval::default().progress(), None);

            }

            #[test]
            fn the_setters_replace_and_refuse_impossible_ends() {

                let mut interval = between(0, 10);
                let (start, finish) = (*interval.started().unwrap(), *interval.finished().unwrap());

                assert!(interval.set_start(finish + SEC).is_err() && interval.set_finish(start - SEC).is_err());
                assert_eq!((interval.started(), interval.finished()), (Some(&start), Some(&finish)), "a refused set changes nothing");

                assert_eq!(interval.set_start(start + SEC * 4).unwrap(), Some(start));
                assert_eq!(interval.duration(), Some(&(SEC * 6)));

                assert_eq!(interval.set_duration(SEC * 2).unwrap(), Some(SEC * 6));
                assert_eq!(interval.finished(), Some(&(start + SEC * 6)), "with a start, the finish moves to fit");

                assert_eq!(interval.set_finish(start + SEC * 9).unwrap(), Some(start + SEC * 6));
                assert_eq!(interval.duration(), Some(&(SEC * 5)));

                assert!(interval.set_duration(Duration::MAX).is_err());

                interval.reset();
                assert_eq!((interval.started(), interval.finished(), interval.duration()), (None, None, None));

            }

            #[test]
            fn the_lazy_fills_never_panic() {

                let endless: TimeInterval = Duration::MAX.into();
                endless.start();
                assert!(!endless.is_over() && endless.remaining().unwrap() > TimeInterval::YEAR * 99);

                let never = TimeInterval::default();
                assert!(never.finish_after(Duration::MAX) && !never.is_over());

                let ahead: TimeInterval = at(10).into();
                assert!(!ahead.finish_at(at(5)) || ahead.duration() == Some(&Duration::ZERO), "a finish before the start is pulled up to it");
                assert_eq!(ahead.finish(), ahead.start(), "finishing before a start still to come lands on the start");

            }

            #[test]
            fn comparing_intervals() {

                let (a, b, c) = (between(0, 10), between(5, 15), between(20, 30));

                assert!(a.overlaps(&b) && b.overlaps(&a) && !a.overlaps(&c));

                let next: TimeInterval = (*a.finished().unwrap()).into();
                assert!(!a.overlaps(&next) && !next.overlaps(&a), "touching end to start is not overlapping");

                let open: TimeInterval = at(25).into();
                assert!(open.overlaps(&c) && !open.overlaps(&a), "no finish means open-ended");
                assert!(!TimeInterval::default().overlaps(&a));

                assert!(a.contains(a.started().unwrap()) && !a.contains(a.finished().unwrap()));
                assert!(open.contains(&at(1000)) && !TimeInterval::default().contains(&at(0)));

            }

            #[test]
            fn sleep_and_display() {

                let interval = TimeInterval::default();

                interval.finish_after(Duration::from_millis(30));
                interval.sleep_remaining();
                assert!(interval.is_over() && interval.to_string().starts_with("30ms (over by "), "{interval}");

                let text = between(-2, 8).to_string();
                assert!(text.starts_with("2") && text.ends_with("s of 10s"), "{text}");

                let running: TimeInterval = at(-3).into();
                assert!(running.to_string().starts_with("3"), "{running}");

            }

        }

    }

    #[cfg(test)]
    mod tests {

        use super::*;

        fn at(secs: i128) -> Moment {return Moment::new(Exact::base(secs).convert());}

        #[test]
        fn a_moment_reads_as_the_date_it_is() {

            // worked out elsewhere: the seconds, the text and the weekday
            let known = [
                (0, "1970-01-01T00:00:00Z", "Thu"), (-1, "1969-12-31T23:59:59Z", "Wed"), (86_399, "1970-01-01T23:59:59Z", "Thu"),
                (951_782_400, "2000-02-29T00:00:00Z", "Tue"), (951_868_800, "2000-03-01T00:00:00Z", "Wed"), (1_709_164_799, "2024-02-28T23:59:59Z", "Wed"),
                (1_709_251_200, "2024-03-01T00:00:00Z", "Fri"), (1_767_225_600, "2026-01-01T00:00:00Z", "Thu"), (1_797_240_600, "2026-12-14T09:30:00Z", "Mon"),
                (-2_208_988_800, "1900-01-01T00:00:00Z", "Mon"), (4_102_444_800, "2100-01-01T00:00:00Z", "Fri"), (253_402_300_799, "9999-12-31T23:59:59Z", "Fri"),
                (-62_135_596_800, "0001-01-01T00:00:00Z", "Mon"),
            ];

            for (secs, text, weekday) in known {

                let date = at(secs).date(Offset::UTC);

                assert_eq!((at(secs).to_string(), date.weekday().name()), (text.to_string(), weekday));
                assert_eq!((text.parse::<Moment>().unwrap(), date.moment().unwrap()), (at(secs), at(secs)));

            }

            const NEW_YEAR: Date = Moment::new(Exact::new(1_767_225_600_000_000_000)).date(Offset::UTC);

            assert_eq!((NEW_YEAR.year, NEW_YEAR.month, NEW_YEAR.day, NEW_YEAR.weekday()), (2026, 1, 1, Weekday::Thu));
            assert_eq!((Weekday::LEN, Weekday::NAMES[0], Weekday::find("Sun"), Weekday::find("sun"), Weekday::Sat.to_string()), (7, "Mon", Some(Weekday::Sun), None, "Sat".to_string()));

        }

        #[test]
        fn every_day_follows_the_one_before_and_goes_back_to_its_moment() {

            let (mut last, mut weekday) = (at(-150_000 * 86_400 - 86_400).date(Offset::UTC), at(-150_000 * 86_400).date(Offset::UTC).weekday() as usize);

            // some four centuries either side of 1970, a day at a time
            for day in -150_000..150_000i128 {

                let moment = at(day * 86_400 + 45_296);
                let date = moment.date(Offset::UTC);

                assert_eq!((date.moment().unwrap(), date.weekday() as usize, (date.hour, date.minute, date.second)), (moment, weekday, (12, 34, 56)), "{date}");

                // the next day of the same month, or the first of the next month, or of the next year
                let next = (date.year, date.month, date.day) == (last.year, last.month, last.day + 1) || ((date.year, date.month, date.day) == (last.year, last.month + 1, 1) && last.day >= 28) || (date.year, date.month, date.day, last.month, last.day) == (last.year + 1, 1, 1, 12, 31);

                assert!(next, "{last} then {date}");

                (last, weekday) = (date, (weekday + 1) % 7);

            }

        }

        #[test]
        fn an_offset_moves_the_clock_and_not_the_moment() {

            let moment: Moment = "2026-12-14T09:30:00Z".parse().unwrap();
            let (east, west) = (Offset::new(Exact::hour(10)), Offset::new(Exact::minute(-210)));

            assert_eq!((moment.date(east).to_string(), moment.date(west).to_string()), ("2026-12-14T19:30:00+10:00".to_string(), "2026-12-14T06:00:00-03:30".to_string()));
            assert_eq!((moment.date(east).moment().unwrap(), moment.date(west).moment().unwrap(), moment.date(east).minutes()), (moment, moment, 19 * 60 + 30));
            assert_eq!(("2026-12-14T19:30:00+10:00".parse::<Moment>().unwrap(), "2026-12-14 06:00:00-03:30".parse::<Moment>().unwrap()), (moment, moment));

            // late on Monday in one place is early on Tuesday in another
            let late: Moment = "2026-12-14T20:00:00Z".parse().unwrap();

            assert_eq!((late.date(Offset::UTC).weekday(), late.date(east).weekday(), late.date(east).day, east.ahead().value), (Weekday::Mon, Weekday::Tue, 15, 36_000));

        }

        #[test]
        fn a_date_gives_its_day_and_its_time_of_day_apart() {

            let date = "2026-12-14T03:05:09.5Z".parse::<Moment>().unwrap().date(Offset::new(Exact::hour(11)));

            assert_eq!((date.clock().to_string(), date.calendar().to_string(), format!("{} {}", date.weekday(), date.clock())), ("14:05:09".to_string(), "2026-12-14".to_string(), "Mon 14:05:09".to_string()));

        }

        /// Against the system's own `date`, asked what it makes of the same two moments: one in each half of the year, so a place that changes its clocks is asked for both.
        #[test]
        #[cfg(target_os = "linux")]
        #[cfg_attr(miri, ignore)]
        fn the_local_offset_is_the_systems_own() {

            for secs in [1_782_000_000i128, 1_797_240_600] {

                let moment = at(secs);
                let said = std::process::Command::new("date").args(["-d", &format!("@{secs}"), "+%z %H:%M:%S %a"]).output().unwrap();
                let said = String::from_utf8(said.stdout).unwrap();
                let (zone, rest) = said.trim().split_once(' ').unwrap();

                let (offset, local) = (Offset::local_at(moment).unwrap(), moment.local().unwrap());
                let ahead = offset.ahead().value;
                let written = format!("{}{:02}{:02}", if ahead < 0 {'-'} else {'+'}, ahead.abs() / 3600, ahead.abs() / 60 % 60);

                assert_eq!((written.as_str(), format!("{} {}", local.clock(), local.weekday())), (zone, rest.to_string()));
                assert_eq!(local.moment().unwrap(), moment);

            }

            assert!(Offset::local().ok().is_some_and(|offset| offset.ahead().value.abs() <= 18 * 3600));

        }

        #[test]
        fn text_keeps_what_is_less_than_a_second_and_refuses_what_is_not_a_date() {

            let moment: Moment = "2026-12-14T09:30:00.25Z".parse().unwrap();

            assert_eq!((moment.to_string(), moment.date(Offset::UTC).nanos), ("2026-12-14T09:30:00.25Z".to_string(), 250_000_000));
            assert_eq!("2026-12-14T09:30:00.123456789123Z".parse::<Moment>().unwrap().to_string(), "2026-12-14T09:30:00.123456789Z", "nine digits are kept");
            assert_eq!((at(0) + Exact::<Second,Nano>::new(1)).to_string(), "1970-01-01T00:00:00.000000001Z");

            for wrong in ["", "2026-12-14", "2026-12-14T09:30:00", "2026-12-14T09:30:00.Z", "2026-12-14T09:30:00+10", "2026-12-14T09:30:00Zz", "2026-02-30T00:00:00Z", "2025-02-29T00:00:00Z", "2026-13-01T00:00:00Z", "2026-12-14T24:00:00Z", "2026-12-14T09:60:00Z", "26-12-14T09:30:00Z", "2026-1२-14T09:30:00Z"] {

                assert!(wrong.parse::<Moment>().is_err(), "{wrong:?}");

            }

            assert!("2024-02-29T00:00:00Z".parse::<Moment>().is_ok() && "2100-02-29T00:00:00Z".parse::<Moment>().is_err() && "2000-02-29T00:00:00Z".parse::<Moment>().is_ok());

        }

        #[test]
        fn a_moment_is_saved_as_its_text_and_read_back_the_same() {

            let moment = at(1_797_240_600) + Exact::<Second,Nano>::new(7);
            let saved = serde_json::to_string(&moment).unwrap();

            assert_eq!((saved.as_str(), serde_json::from_str::<Moment>(&saved).unwrap()), ("\"2026-12-14T09:30:00.000000007Z\"", moment));
            assert!(serde_json::from_str::<Moment>("\"next Tuesday\"").is_err() && serde_json::from_str::<Moment>("12").is_err());

            // and through the system's own clock, either side of 1970
            for moment in [moment, at(-1) - Exact::<Second,Nano>::new(7), Moment::now()] {assert_eq!(Moment::from(SystemTime::from(moment)), moment);}

            assert!(Moment::now() > at(1_700_000_000) && (Moment::now() - Moment::now()).value <= 0);

        }

        #[test]
        fn moments_take_amounts_of_time_and_give_the_time_between() {

            let (early, late) = (at(1000), at(1000) + Exact::hour(2));

            assert_eq!(((late - early).value, (early - late).value, late - early == Exact::<Second,Base>::new(7200)), (7_200_000_000_000, -7_200_000_000_000, true));
            assert_eq!((early.until(late), late.until(early), late - Duration::from_secs(7200), early + Duration::from_secs(7200)), (Duration::from_secs(7200), Duration::ZERO, early, late));
            assert_eq!((late - Exact::minute(120), early + Exact::week(1) - Exact::day(7), early < late, early.max(late)), (early, early, true, late));

            let mut heap = std::collections::BinaryHeap::from([std::cmp::Reverse(late), std::cmp::Reverse(early)]);

            assert_eq!(heap.pop().map(|first| first.0), Some(early));

        }

        #[test]
        fn amounts_of_time_go_to_and_from_a_duration() {

            let amount = Exact::<Second,Milli>::new(1500);

            assert_eq!((amount.as_duration().unwrap(), Exact::<Second,Nano>::from(Duration::from_millis(1500)) == amount, Metric::<Second,Base>::from(Duration::from_millis(1500)).value), (Duration::from_millis(1500), true, 1.5));
            assert_eq!((Metric::<Second,Hour>::hour(0.5).as_duration().unwrap(), Exact::<Second,Hour>::hour(2).as_duration().unwrap()), (Duration::from_secs(1800), Duration::from_secs(7200)));
            assert!(Exact::<Second,Milli>::new(-1).as_duration().is_err() && Metric::<Second,Base>::new(-1.0).as_duration().is_err() && Metric::<Second,Base>::new(f64::NAN).as_duration().is_err());

        }

    }

}

/// Shapes over any `Number`: `Point` and `Rectangle` in any number of dimensions, two unless said, and `Circle` and `Span`.
pub mod geometry {

    pub use traits::*;

    use super::*;

    /// So far along each of `N` axes from the origin: a place, or the way from one place to another.
    #[derive(Debug, PartialEq, Eq)]
    pub struct Point<T = u32,const N: usize = 2> {pub ary: [T; N]}

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Rectangle<T = u32,const N: usize = 2> {pub nw: Point<T,N>, pub se: Point<T,N>}

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[repr(transparent)]
    pub struct Circle<T = u32,const N: usize = 2>(Rectangle<T,N>);

    /// From one number to another, both counted in.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Span<T = f64>(pub T, pub T);

    impl Span<f64> {

        /// Every number from nothing up.
        pub const ANY: Span<f64> = Span(0.0, f64::INFINITY);

    }

    macro_rules! Shape {

        ($Type:ty, $parent:ident => $as_type:expr) => {

            impl<T: Number,const N: usize> Default for $Type {fn default() -> Self {return Self::DEFAULT;}}

            impl<T: Number,const N: usize> Mul<f64> for $Type {type Output = $Type; fn mul(self, rhs: f64) -> Self::Output {return self.scaled(rhs);}}

            const impl<T: [const] Number,const N: usize> Shape<T,N> for $Type {

                fn centre(&self) -> Point<T,N> {return <$Type>::centre(self);}

                fn bounds(&self) -> Rectangle<T,N> {return <$Type>::bounds(self);}

                fn contains(&self, p: &Point<T,N>) -> bool {return <$Type>::contains(self, p);}

                fn size(&self) -> Point<T,N> {return <$Type>::size(self);}

                fn width(&self) -> T {return <$Type>::width(self);}

                fn height(&self) -> T {return <$Type>::height(self);}

                fn out_of(self, $parent: &(impl [const] Shape<T,N> + ?Sized)) -> Self {let $parent = &$parent.bounds(); return <$Type>::outward($as_type, self);}

                fn within(self, $parent: &(impl [const] Shape<T,N> + ?Sized)) -> Self {let $parent = &$parent.bounds(); return <$Type>::inward($as_type, self);}

            }

        };

    }

    mod span {

        use super::*;

        impl<T: PartialOrd> Span<T> {

            pub fn has(&self, value: T) -> bool {return self.0 <= value && value <= self.1;}

        }

    }

    mod point {

        use super::*;

        impl<const N: usize,T> Point<T,N> {

            pub const fn new(ary: [T; N]) -> Self {return Point {ary};}

        }

        impl<const N: usize,T: Real> Point<T,N> {

            /// Each part to the nearest whole number; none if any is under zero.
            pub const fn rounded(self) -> Option<Point<u32,N>> where T: [const] Number {

                let mut whole = [0; N];

                ConstIter!(0..N, |i| {
                    
                    let part = self.ary[i].into_f64();
                    
                    if !(part >= 0.0) {return None;} 
                    
                    whole[i] = part.round() as u32;
                
                });

                return Some(Point {ary: whole});

            }

        }

        impl<const N: usize,T: Number> Point<T,N> {

            pub const ORIGIN: Self = Point {ary: [T::ZERO; N]};

            pub const fn max(&self, other: Self) -> Self where T: [const] Number {

                let mut most = self.ary;

                ConstIter!(0..N, |i| if !(most[i] > other.ary[i]) {most[i] = other.ary[i];});

                return Point {ary: most};

            }

            pub const fn min(&self, other: Self) -> Self where T: [const] Number {

                let mut least = self.ary;

                ConstIter!(0..N, |i| if !(least[i] < other.ary[i]) {least[i] = other.ary[i];});

                return Point {ary: least};

            }

            pub const fn clamp(mut self, min: Self, max: Self) -> Self where T: [const] Number {

                ConstIter!(0..N, |i| {

                    assert!(min.ary[i] <= max.ary[i], "Point::clamp: min past max");

                    if self.ary[i] < min.ary[i] {self.ary[i] = min.ary[i];} else if self.ary[i] > max.ary[i] {self.ary[i] = max.ary[i];}

                });

                return self;

            }

            /// Panics when a part would go under zero (plain `-` would wrap in release); `to` gives the signed way between two.
            pub const fn sub(mut self, other: Self) -> Self where T: [const] Number {

                ConstIter!(0..N, |i| self.ary[i] = self.ary[i].subtract(other.ary[i]));

                return self;

            }

            /// Each axis times `by`, to the nearest whole; a panic when that is past what the number holds.
            pub const fn scaled(mut self, by: f64) -> Self where T: [const] Number {

                const fn nearest<T: [const] Number>(value: T, by: f64) -> T {

                    return match T::from_f64((value.into_f64() * by).round()) {Ok(scaled) => scaled, Err(_) => panic!("Point::scaled: past what the number holds")};

                }

                ConstIter!(0..N, |i| self.ary[i] = nearest(self.ary[i], by));

                return self;

            }

            /// The way from this point to `other`: signed, so it holds for points of a number that can't go under zero.
            pub const fn to(self, other: Self) -> Point<f64,N> where T: [const] Number {

                let mut way = [0.0; N];

                ConstIter!(0..N, |i| way[i] = other.ary[i].into_f64() - self.ary[i].into_f64());

                return Point {ary: way};

            }

            /// This point moved by `by`; `rounded` makes a whole point of it again.
            pub const fn moved(self, by: Point<f64,N>) -> Point<f64,N> where T: [const] Number {

                let mut moved = by.ary;

                ConstIter!(0..N, |i| moved[i] += self.ary[i].into_f64());

                return Point {ary: moved};

            }

            pub const fn dot(self, other: Self) -> T where T: [const] Number {

                let mut sum = T::ZERO;

                ConstIter!(0..N, |i| sum = sum.addition(self.ary[i].multiply(other.ary[i])));

                return sum;

            }

            pub fn distance(self, other: Self) -> f64 {return self.ary.iter().zip(other.ary).fold(0.0, |far: f64, (a, b)| far.hypot(a.into_f64() - b.into_f64()));}

            pub fn length(self) -> f64 {return self.ary.iter().fold(0.0, |far: f64, part| far.hypot(part.into_f64()));}

            /// The same direction at length 1; none for the origin.
            pub fn unit(self) -> Option<Point<f64,N>> {

                let length = self.length();

                // divided, not scaled by the inverse: 3 / 5 is 0.6, and 3 * (1 / 5) is not quite
                return (length > 0.0).then(|| Point {ary: self.ary.map(|part| part.into_f64() / length)});

            }

        }

        impl<const N: usize,T: Copy> Copy for Point<T,N> {}
        impl<const N: usize,T: Clone> Clone for Point<T,N> {fn clone(&self) -> Self {return Point{ary: self.ary.clone()};}}

        const impl<const N: usize,T> std::ops::Deref for Point<T,N> {type Target = [T; N]; fn deref(&self) -> &Self::Target {return &self.ary;}}
        const impl<const N: usize,T> std::ops::DerefMut for Point<T,N> {fn deref_mut(&mut self) -> &mut Self::Target {return &mut self.ary;}}

        impl<const N: usize,T: Default> Default for Point<T,N> {fn default() -> Self {return Point{ary: std::array::from_fn(|_| T::default())};}}

        impl<const N: usize,T: Copy + Add<Output = T>> Add for Point<T,N> {
            
            type Output = Point<T,N>;
            
            fn add(mut self, other: Point<T,N>) -> Point<T,N> {

                ConstIter!(0..N, |i| self.ary[i] = self.ary[i] + other.ary[i]);

                return self;
            
            }
        
        }

        impl<const N: usize,T: Number> Sub for Point<T,N> {type Output = Point<T,N>; fn sub(self, other: Point<T,N>) -> Point<T,N> {return Point::sub(self, other);}}

        /// Each axis on its own, not in turn as a derive would: (5, 100) and (6, 0) are neither before nor after each other.
        impl<const N: usize,T: PartialOrd> PartialOrd for Point<T,N> {

            fn partial_cmp(&self, other: &Point<T,N>) -> Option<std::cmp::Ordering> {

                use std::cmp::Ordering::*;

                let mut whole = Equal;

                for (a, b) in self.ary.iter().zip(&other.ary) {

                    whole = match (whole, a.partial_cmp(b)?) {

                        (so_far, Equal) => so_far,
                        (Equal, axis) => axis,
                        (Less, Less) => Less,
                        (Greater, Greater) => Greater,
                        _ => return None,

                    };

                }

                return Some(whole);

            }

        }

        // What differs by the kind of number: a whole point times a factor is rounded, a real one is not, and only whole points are made real.
        impl<const N: usize> Mul<f64> for Point<u32,N> {type Output = Self; fn mul(self, by: f64) -> Self {return self.scaled(by);}}
        impl<const N: usize> Mul<f64> for Point<i32,N> {type Output = Self; fn mul(self, by: f64) -> Self {return self.scaled(by);}}
        impl<const N: usize> Mul<f64> for Point<f64,N> {type Output = Self; fn mul(self, by: f64) -> Self {return Point {ary: self.ary.map(|part| part * by)};}}
        impl<const N: usize> Div<f64> for Point<f64,N> {type Output = Self; fn div(self, by: f64) -> Self {return Point {ary: self.ary.map(|part| part / by)};}}

        const impl<T: Copy> From<(T, T)> for Point<T> {fn from((x, y): (T, T)) -> Self {return Point {ary: [x, y]};}}
        const impl<const N: usize,T: Copy> From<[T; N]> for Point<T,N> {fn from(ary: [T; N]) -> Self {return Point {ary};}}
        const impl<const N: usize,T: Copy> From<&[T; N]> for Point<T,N> {fn from(ary: &[T; N]) -> Self {return Point {ary: *ary};}}

        const impl<T: Copy> From<Point<T>> for (T, T) {fn from(p: Point<T>) -> (T, T) {return (p.ary[0], p.ary[1]);}}
        const impl<const N: usize,T: Copy> From<Point<T,N>> for [T; N] {fn from(p: Point<T,N>) -> [T; N] {return p.ary;}}

        const impl<const N: usize> From<Point<u32,N>> for Point<f64,N> {fn from(p: Point<u32,N>) -> Self {let mut real = [0.0; N]; ConstIter!(0..N, |i| real[i] = p.ary[i] as f64); return Point {ary: real};}}
        const impl<const N: usize> From<Point<i32,N>> for Point<f64,N> {fn from(p: Point<i32,N>) -> Self {let mut real = [0.0; N]; ConstIter!(0..N, |i| real[i] = p.ary[i] as f64); return Point {ary: real};}}

        // No derive reaches an array of any length, so a point is saved by hand: as the list of its parts.
        impl<const N: usize,T: Serialize> Serialize for Point<T,N> {

            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                
                return serializer.collect_seq(&self.ary);
            
            }

        }

        impl<'de,const N: usize,T: Deserialize<'de>> Deserialize<'de> for Point<T,N> {

            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {

                let parts = Vec::<T>::deserialize(deserializer)?;
                let found = parts.len();

                return match <[T; N]>::try_from(parts) {

                    Result::Ok(ary) => Result::Ok(Point {ary}),
                    Result::Err(_) => Result::Err(serde::de::Error::custom(format!("a point of {N} parts, given {found}"))),

                };

            }

        }

    }

    mod rectangle {

        use super::*;

        /// `se` is exclusive, the first point outside.
        impl<const N: usize,T: Number> Rectangle<T,N> {

            pub const DEFAULT: Self = Rectangle {nw: Point::ORIGIN, se: Point::ORIGIN};

            pub const fn new(nw: Point<T,N>, se: Point<T,N>) -> Self where T: [const] Number {

                ConstIter!(0..N, |i| assert!(nw.ary[i] <= se.ary[i], "Rectangle::new: nw past se"));

                return Rectangle {nw, se};

            }

            pub const fn bounds(&self) -> Self {return *self;}

            pub const fn as_circle(&self) -> &Circle<T,N> {

                // sound because Circle is repr(transparent) over Rectangle: same size, alignment and layout, and it adds no rule a rectangle could break
                return unsafe {std::mem::transmute(self)};

            }

            /// How far it runs along the first axis.
            pub const fn width(&self) -> T where T: [const] Number {return self.size().ary[0];}

            /// How far it runs along the second axis.
            pub const fn height(&self) -> T where T: [const] Number {return self.size().ary[1];}

            pub const fn size(&self) -> Point<T,N> where T: [const] Number {return self.se.sub(self.nw);}

            pub const fn centre(&self) -> Point<T,N> where T: [const] Number {

                let (mut centre, size) = (self.nw, self.size());

                ConstIter!(0..N, |i| centre.ary[i] = centre.ary[i].addition(size.ary[i].divide(T::TWO)));

                return centre;

            }

            pub const fn contains(&self, p: &Point<T,N>) -> bool where T: [const] Number {

                ConstIter!(0..N, |i| if !(p.ary[i] >= self.nw.ary[i] && p.ary[i] < self.se.ary[i]) {return false;});

                return true;

            }

            /// `by` wider on every side; a corner that would go under what the number holds stops at zero.
            pub const fn grown(&self, by: T) -> Self where T: [const] Number {

                const fn less<T: [const] Number>(value: T, by: T) -> T {

                    return match T::from_f64(value.into_f64() - by.into_f64()) {
                        
                        Ok(less) => less,

                        Err(_) => T::ZERO
                    
                    };

                }

                let mut grown = *self;

                ConstIter!(0..N, |i| {
                    
                    grown.nw.ary[i] = less(grown.nw.ary[i], by);
                    
                    grown.se.ary[i] = grown.se.ary[i].addition(by);
                
                });

                return grown;

            }

            pub const fn intersection(&self, other: &Self) -> Self where T: [const] Number {

                let (nw, se) = (self.nw.max(other.nw), self.se.min(other.se));

                ConstIter!(0..N, |i| if !(nw.ary[i] < se.ary[i]) {return Rectangle {nw: self.nw, se: self.nw};});

                return Rectangle {nw, se};

            }

            /// The smallest rectangle that holds both.
            pub const fn hull(self, other: Self) -> Self where T: [const] Number {return Rectangle {nw: self.nw.min(other.nw), se: self.se.max(other.se)};}

            pub const fn outward(&self, inner: Self) -> Self where T: [const] Number {return Rectangle::new(self.outward_point(inner.nw), self.outward_point(inner.se));}

            pub const fn inward(&self, outer: Self) -> Self where T: [const] Number {return Rectangle::new(self.inward_point(outer.nw), self.inward_point(outer.se));}

            pub const fn outward_point(&self, mut inner: Point<T,N>) -> Point<T,N> where T: [const] Number {

                ConstIter!(0..N, |i| inner.ary[i] = inner.ary[i].addition(self.nw.ary[i]));

                return inner;

            }

            pub const fn inward_point(&self, outer: Point<T,N>) -> Point<T,N> where T: [const] Number {return outer.clamp(self.nw, self.se).sub(self.nw);}

            pub const fn clamp_point(&self, p: &Point<T,N>) -> Point<T,N> where T: [const] Number {

                let mut last = self.se;

                ConstIter!(0..N, |i| {

                    assert!(self.nw.ary[i] < self.se.ary[i], "Rectangle::clamp_point: empty rectangle");

                    last.ary[i] = last.ary[i].subtract(T::ONE);

                });

                return p.clamp(self.nw, last);

            }

            pub const fn scaled(self, by: f64) -> Self where T: [const] Number {return Rectangle {nw: self.nw.scaled(by), se: self.se.scaled(by)};}

            pub const fn enclosed(&self, by: &Self) -> bool where T: [const] Number {

                ConstIter!(0..N, |i| if !(by.nw.ary[i] <= self.nw.ary[i] && self.se.ary[i] <= by.se.ary[i]) {return false;});

                return true;

            }

            pub const fn overlaps(&self, other: &Self) -> bool where T: [const] Number {

                ConstIter!(0..N, |i| if !(self.nw.ary[i] < other.se.ary[i] && other.nw.ary[i] < self.se.ary[i]) {return false;});

                return true;

            }

        }

        /// What only a flat one has.
        impl<T: Number> Rectangle<T> {

            pub const fn dimensions(&self) -> (T, T) where T: [const] Number {return (self.width(), self.height());}

            /// The grid from `nw`, `across` apart in a row and `down` between rows, a row at a time; none for a step of zero or less.
            pub fn points(&self, across: T, down: T) -> impl Iterator<Item = Point<T>> {

                let (nw, se) = (self.nw, self.se);

                // the room left is measured before the step is added, so the last step can't run past what the number holds
                let along = |from: T, to: T, step: T| std::iter::successors((step > T::ZERO && from < to).then_some(from), move |at| (to.subtract(*at) > step).then(|| at.addition(step)));

                return along(nw[1], se[1], down).flat_map(move |y| along(nw[0], se[0], across).map(move |x| Point::new([x, y])));

            }

            pub const fn clamped(&self, w: T, h: T) -> Self where T: [const] Number {

                let (min, max) = (Point::ORIGIN, Point::new([w, h]));

                return Rectangle {nw: self.nw.clamp(min, max), se: self.se.clamp(min, max)};

            }

        }

        impl<const N: usize,T: Real> Rectangle<T,N> {

            /// Each corner as `Point::rounded` gives it; `None` if either has none.
            pub const fn rounded(self) -> Option<Rectangle<u32,N>> where T: [const] Number {

                return match (self.nw.rounded(), self.se.rounded()) {(Some(nw), Some(se)) => Some(Rectangle {nw, se}), _ => None};

            }

        }

        Shape!(Rectangle<T,N>, parent => parent);

        impl<T: Number> From<[T; 4]> for Rectangle<T> {

            fn from([a1, a2, a3, a4]: [T; 4]) -> Rectangle<T> {return Rectangle::new(Point::new([a1, a2]), Point::new([a3, a4]));}

        }

        impl<const N: usize,T: Number,NW: Into<Point<T,N>>,SE: Into<Point<T,N>>> From<(NW, SE)> for Rectangle<T,N> {

            fn from((nw, se): (NW, SE)) -> Rectangle<T,N> {return Rectangle::new(nw.into(), se.into());}

        }

    }

    mod circle {

        use super::*;

        impl<T: Number,const N: usize> Circle<T,N> {

            pub const DEFAULT: Self = Circle(Rectangle::DEFAULT);

            /// The square around the circle itself, which is narrower than `rect` when that isn't square.
            pub const fn bounds(&self) -> Rectangle<T,N> where T: [const] Number {return Circle::new(self.centre(), self.radius()).0;}

        }

        /// The circle in a square, held as that square (a ball in a box, with more axes). An unsigned one past the origin panics.
        impl<T,const N: usize> Circle<T,N> {

            pub const fn new(center: Point<T,N>, radius: T) -> Self where T: [const] Number {

                let (mut nw, mut se) = (center, center);

                ConstIter!(0..N, |i| {nw.ary[i] = nw.ary[i].subtract(radius); se.ary[i] = se.ary[i].addition(radius);});

                return Circle(Rectangle::new(nw, se));

            }

            pub const fn rect(&self) -> &Rectangle<T,N> {return &self.0;}

            pub const fn size(&self) -> Point<T,N> where T: [const] Number {return Point::new([self.radius().addition(self.radius()); N]);}

            pub const fn width(&self) -> T where T: [const] Number {return self.size().ary[0];}

            pub const fn height(&self) -> T where T: [const] Number {return self.size().ary[1];}

            pub const fn grown(&self, by: T) -> Self where T: [const] Number {return Circle(self.0.grown(by));}

            pub const fn scaled(self, by: f64) -> Self where T: [const] Number {return Circle(self.0.scaled(by));}

            pub const fn outward(&self, inner: Self) -> Self where T: [const] Number {return Circle(self.0.outward(inner.0));}

            pub const fn inward(&self, outer: Self) -> Self where T: [const] Number {return Circle(self.0.inward(outer.0));}

            pub const fn outward_point(&self, inner: Point<T,N>) -> Point<T,N> where T: [const] Number {return self.0.outward_point(inner);}

            pub const fn inward_point(&self, outer: Point<T,N>) -> Point<T,N> where T: [const] Number {return self.0.inward_point(outer);}

            /// Half of its square's shortest side.
            pub const fn radius(&self) -> T where T: [const] Number {

                let size = self.0.size();
                let mut least = size.ary[0];

                ConstIter!(1..N, |i| if size.ary[i] < least {least = size.ary[i];});

                return least.divide(T::ONE.addition(T::ONE));

            }

            pub const fn centre(&self) -> Point<T,N> where T: [const] Number {return self.0.centre();}

            pub const fn contains(&self, p: &Point<T,N>) -> bool where T: [const] Number {

                let (centre, r) = (self.centre(), self.radius().into_f64());
                let mut apart = 0.0;

                ConstIter!(0..N, |i| {let along = centre.ary[i].into_f64() - p.ary[i].into_f64(); apart += along * along;});

                return apart < r * r;

            }

            pub fn clamp_point(&self, p: &Point<T,N>) -> Point<T,N> where T: Number {

                assert!(self.radius() > T::ZERO, "Circle::clamp_point: empty circle");

                if self.contains(p) {return *p;}

                let centre = self.centre();
                let reach = (self.radius().into_f64() - 1.0) / p.distance(centre);
                // towards zero, so rounding can't carry the point back out over the edge
                let along = |from: T, by: f64| match T::from_f64(from.into_f64() + (by * reach).trunc()) {Ok(at) => at, Err(e) => panic!("Circle::clamp_point: {}", e.msg().trim())};

                return Point::new(std::array::from_fn(|i| along(centre.ary[i], p.ary[i].into_f64() - centre.ary[i].into_f64())));

            }

            pub fn enclosed(&self, by: &Self) -> bool where T: Number {return self.centre().distance(by.centre()) + self.radius().into_f64() <= by.radius().into_f64();}

            pub fn overlaps(&self, other: &Self) -> bool where T: Number {return self.centre().distance(other.centre()) < self.radius().into_f64() + other.radius().into_f64();}

        }

        impl<T> Circle<T> {

            pub const fn dimensions(&self) -> (T, T) where T: [const] Number {return (self.width(), self.height());}

        }

        /// Circles of moves, on a grid of whole steps either side of the origin.
        impl<const N: usize> Circle<i32,N> {

            /// The square of how far `p` is from the centre: what orders the points of a circle from its centre outward.
            pub const fn apart(&self, p: &Point<i32,N>) -> u64 {

                let (centre, mut apart) = (self.centre(), 0);

                ConstIter!(0..N, |i| {let along = centre.ary[i].abs_diff(p.ary[i]) as u64; apart += along * along;});

                return apart;

            }

            /// The circle on a grid `by` times coarser: its centre and radius divided, the radius rounded up with one to spare so nothing inside is lost.
            pub const fn coarser(&self, by: u32) -> Self {

                let mut centre = self.centre();

                ConstIter!(0..N, |i| centre.ary[i] = centre.ary[i].div_euclid(by as i32));

                return Circle::new(centre, (self.radius() as u32).div_ceil(by) as i32 + 1);

            }

        }

        impl Circle<i32> {

            /// Every whole point inside, the nearest the centre first.
            pub fn nearest_first(&self) -> Vec<Point<i32>> {

                let (centre, r) = (self.centre(), self.radius());
                let mut points: Vec<Point<i32>> = (centre[1] - r..=centre[1] + r)
                    .flat_map(|y| (centre[0] - r..=centre[0] + r)
                    .map(move |x| Point::new([x, y]))).filter(|p| self.contains(p))
                    .collect();

                points.sort_by_key(|p| self.apart(p));

                return points;

            }

        }

        /// What is worked out on a flat page.
        impl Circle<f64> {

            /// The circle that most of `points` lie on, within `on` of its edge, and how many do: the best of `tries` circles through three of them, of those `keep` passes (a size, a place). Each point is counted for each try, so many points and many tries are slow. `None` when no three give a circle that is kept.
            pub fn fitted(points: &[Point<f64>], on: f64, tries: usize, keep: impl Fn(&Circle<f64>) -> bool) -> Option<(Self, usize)> {

                if points.len() < 3 {return None;}

                // the same triples every time, so the same points always give the same circle
                let mut seeded = Seeded::new(0x9E3779B97F4A7C15);
                let mut best = None;

                for _ in 0..tries {

                    let Some(circle) = Circle::through(*seeded.pick(points)?, *seeded.pick(points)?, *seeded.pick(points)?) else {continue};

                    if !keep(&circle) {continue;}

                    let (centre, radius) = (circle.centre(), circle.radius());
                    let count = points.iter().filter(|point| (point.distance(centre) - radius).abs() < on).count();

                    if best.as_ref().is_none_or(|(_, most)| count > *most) {best = Some((circle, count));}

                }

                return best;

            }

            /// The circle through three points; `None` when they lie on one line, which no circle passes through.
            pub fn through(a: impl Into<Point<f64>>, b: impl Into<Point<f64>>, c: impl Into<Point<f64>>) -> Option<Self> {

                // measured from `a`, so points far from the origin lose nothing to the size of their coordinates
                let (a, b, c) = (a.into(), b.into(), c.into());
                let (b, c) = (b - a, c - a);
                let cross = b[0] * c[1] - b[1] * c[0];

                if cross.abs() <= 1e-12 * b.length() * c.length() {return None;}

                let (b2, c2) = (b[0] * b[0] + b[1] * b[1], c[0] * c[0] + c[1] * c[1]);
                let centre = Point::new([(c[1] * b2 - b[1] * c2) / (2.0 * cross), (b[0] * c2 - c[0] * b2) / (2.0 * cross)]);

                return (centre[0].is_finite() && centre[1].is_finite()).then(|| Circle::new(centre + a, centre.length()));

            }

            /// Every pixel the circle covers, a row at a time: of each row, the pixels its chord crosses. A circle that runs past the origin gives only what lies on the page.
            pub fn points(&self) -> impl Iterator<Item = Point<u32>> {

                let (centre, radius) = (self.centre(), self.radius());

                return ((centre[1] - radius).max(0.0) as u32..(centre[1] + radius).ceil().max(0.0) as u32).flat_map(move |y| {

                    let half = (radius * radius - (y as f64 + 0.5 - centre[1]).powi(2)).max(0.0).sqrt();

                    return ((centre[0] - half).max(0.0) as u32..(centre[0] + half).ceil().max(0.0) as u32).map(move |x| Point::new([x, y]));

                });

            }

        }

        Shape!(Circle<T,N>, parent => parent.as_circle());

        impl<T: Number,const N: usize,C: Into<Point<T,N>>> From<(C, T)> for Circle<T,N> {

            fn from((center, radius): (C, T)) -> Circle<T,N> {return Circle::new(center.into(), radius);}

        }

    }

    #[cfg(test)]
    mod tests {

        use super::*;

        #[test]
        fn a_circle_is_fitted_to_noisy_points_the_same_each_time() {

            let mut seeded = Seeded::new(11);
            let mut jitter = |spread: f64| (seeded.below(1000) as f64 / 1000.0 - 0.5) * spread;

            // most of a ring of radius 30 about (100, 80), a little rough, and a scatter that is on no circle
            let mut points: Vec<Point<f64>> = (0..300).map(|step| {let turn = step as f64 * 0.019; Point::new([100.0 + (30.0 + jitter(1.0)) * turn.cos(), 80.0 + (30.0 + jitter(1.0)) * turn.sin()])}).collect();

            points.extend((0..120).map(|_| Point::new([60.0 + jitter(90.0), 80.0 + jitter(90.0)])));

            let (circle, on) = Circle::fitted(&points, 1.5, 400, |_| true).unwrap();

            assert!(circle.centre().distance(Point::new([100.0, 80.0])) < 1.0 && (circle.radius() - 30.0).abs() < 1.0 && on >= 280, "{circle:?} with {on}");
            assert_eq!(Circle::fitted(&points, 1.5, 400, |_| true), Some((circle, on)), "the same points, the same circle");

            // only circles of a size that isn't there; too few points; and points all on one line
            assert!(Circle::fitted(&points, 1.5, 400, |circle| circle.radius() < 3.0).is_none_or(|(_, on)| on < 40) && Circle::fitted(&points, 1.5, 400, |_| false).is_none());
            assert_eq!((Circle::fitted(&points[..2], 1.5, 400, |_| true), Circle::fitted(&[Point::new([0.0, 0.0]), Point::new([1.0, 1.0]), Point::new([2.0, 2.0])], 1.5, 50, |_| true)), (None, None));

        }

        #[test]
        fn the_hull_of_two_rectangles_holds_both_and_folds() {

            let (a, b, c): (Rectangle, Rectangle, Rectangle) = ([2, 3, 5, 6].into(), [4, 1, 9, 4].into(), [0, 5, 1, 8].into());

            assert_eq!(a.hull(b), [2, 1, 9, 6].into());
            assert_eq!([a, b, c].into_iter().reduce(Rectangle::hull), Some([0, 1, 9, 8].into()));
            assert_eq!(std::iter::empty::<Rectangle>().reduce(Rectangle::hull), None);

            const HULL: Rectangle = Rectangle::new(Point::new([0, 0]), Point::new([1, 1])).hull(Rectangle::new(Point::new([3, 3]), Point::new([4, 4])));

            assert_eq!(HULL, [0, 0, 4, 4].into());

        }

        #[test]
        fn the_points_of_a_rectangle_step_across_and_down_inside_it() {

            let area: Rectangle = [10, 20, 17, 37].into();
            let points: Vec<(u32, u32)> = area.points(3, 8).map(Into::into).collect();

            // as two `step_by` loops over the half-open ranges give them
            let looped: Vec<(u32, u32)> = (20..37).step_by(8).flat_map(|y| (10..17).step_by(3).map(move |x| (x, y))).collect();

            assert_eq!(points, looped);
            assert_eq!(points, [(10, 20), (13, 20), (16, 20), (10, 28), (13, 28), (16, 28), (10, 36), (13, 36), (16, 36)]);
            assert_eq!(area.points(1, 1).count(), 7 * 17);
            assert_eq!((area.points(0, 1).count(), area.points(1, 0).count(), Rectangle::<u32>::DEFAULT.points(1, 1).count()), (0, 0, 0));

            // the last step is not taken past what the number holds
            let edge: Rectangle = [u32::MAX - 5, 0, u32::MAX, 1].into();

            assert_eq!(edge.points(4, 1).map(|p| p[0]).collect::<Vec<_>>(), [u32::MAX - 5, u32::MAX - 1]);

            let real: Rectangle<f64> = Rectangle::new(Point::new([0.0, 0.0]), Point::new([1.0, 0.5]));

            assert_eq!(real.points(0.5, 0.25).count(), 4);

        }

        #[test]
        fn a_circle_through_three_points() {

            let circle = Circle::through((0.0, 5.0), (5.0, 0.0), (-5.0, 0.0)).unwrap();

            assert!(circle.centre().length() < 1e-9 && (circle.radius() - 5.0).abs() < 1e-9);

            // pixel coordinates far from the origin, in any order
            let (a, b, c) = (Point::new([1003u32, 2004]), Point::new([1000, 2000]), Point::new([1007, 2001]));
            let circle = Circle::through(c, a, b).unwrap();

            for point in [a, b, c] {assert!((circle.centre().distance(point.into()) - circle.radius()).abs() < 1e-9);}

            assert!(Circle::through((0.0, 0.0), (1.0, 1.0), (5.0, 5.0)).is_none(), "three points on a line");
            assert!(Circle::through((2.0, 2.0), (2.0, 2.0), (5.0, 1.0)).is_none(), "two of them the same point");

        }

        #[test]
        fn points_add_subtract_and_scale() {
            let (a, b): (Point, Point) = (Point::new([10, 20]), Point::new([4, 8]));
            assert_eq!((a - b)[0], 6);
            assert_eq!((a + b)[1], 28);
            assert_eq!((a * 0.5)[1], 10);
            assert_eq!(Point::new([3, 4]).length(), 5.0);
            assert_eq!(a.distance(a), 0.0);
                    }

        #[test]
        fn a_rectangle_rounds_each_corner_as_a_point() {

            const PART: Rectangle<f64> = Rectangle {nw: Point::new([0.104, 0.25]), se: Point::new([0.5, 0.756])};
            const WHOLE: Option<Rectangle> = PART.scaled(100.0).rounded();

            assert_eq!(WHOLE, Some(Rectangle::new(Point::new([10, 25]), Point::new([50, 76]))));
            assert_eq!(Rectangle {nw: Point::new([-0.1, 0.0]), se: Point::new([0.5, 0.5])}.scaled(100.0).rounded(), None);
            assert_eq!(Rectangle {nw: Point::new([0.0, 0.0]), se: Point::new([f64::NAN, 0.5])}.rounded(), None);
            assert_eq!(Rectangle {nw: Point::new([0.4f32, 1.5]), se: Point::new([2.5, 3.6])}.rounded(), Some(Rectangle::new(Point::new([0, 2]), Point::new([3, 4]))));

        }

        #[test]
        fn any_shape_is_read_and_carried_in_a_const() {

            const fn read<S: [const] Shape<u32> + Copy>(shape: S, parent: &Rectangle) -> (Point, u32, bool, S) {

                return (shape.centre(), shape.width(), shape.contains(&shape.centre()), shape.out_of(parent).within(parent));

            }

            const PARENT: Rectangle = Rectangle::new(Point::new([70, 50]), Point::new([130, 110]));
            const SQUARE: Rectangle = Rectangle::new(Point::new([0, 0]), Point::new([20, 20]));
            const ROUND: Circle = Circle::new(Point::new([10, 10]), 5);
            const READ: ((Point, u32, bool, Rectangle), (Point, u32, bool, Circle)) = (read(SQUARE, &PARENT), read(ROUND, &PARENT));

            assert_eq!(READ, ((Point::new([10, 10]), 20, true, SQUARE), (Point::new([10, 10]), 10, true, ROUND)));

        }

        #[test]
        fn the_way_between_two_points_is_signed_and_moves_a_third() {

            let (a, b): (Point, Point) = (Point::new([30, 10]), Point::new([10, 40]));

            // signed, where the points' own subtraction would panic
            assert_eq!((a.to(b), b.to(a), a.to(a)), (Point::new([-20.0, 30.0]), Point::new([20.0, -30.0]), Point::ORIGIN));
            assert_eq!((a.to(b)[0], a.to(b)[1], a.to(b).length()), (-20.0, 30.0, a.distance(b)));
            assert_eq!((a.moved(a.to(b)).rounded(), a.moved(a.to(b) * 0.5).rounded()), (Some(b), Some(Point::new([20, 25]))));
            assert_eq!(Point::new([1u32, 1]).moved(Point::new([-5.0, 0.0])).rounded(), None, "moved off the edge of what a whole point holds");

            // a step of a set length along the way
            let step = a.to(b).unit().unwrap() * 13.0;

            assert!((step.length() - 13.0).abs() < 1e-9 && Point::<f64>::ORIGIN.unit().is_none());
            assert_eq!(Point::new([3.0, 4.0]).unit(), Some(Point::new([0.6, 0.8])));

            const DOT: i32 = Point::new([4, -5]).dot(Point::new([2, 3]));
            const BETWEEN: Point<f64> = Point::<u32>::new([9, 9]).to(Point::new([0, 0]));
            const MOVED: Option<Point> = Point::<u32>::new([9, 9]).moved(Point::new([-4.4, 0.6])).rounded();
            const HELD: Point<i32> = Point::new([7, -7]).clamp(Point::new([0, 0]), Point::new([5, 5])).max(Point::new([1, 1])).min(Point::new([9, 0]));

            assert_eq!((DOT, BETWEEN, MOVED, HELD), (-7, Point::new([-9.0, -9.0]), Some(Point::new([5, 10])), Point::new([5, 0])));

        }

        #[test]
        fn a_point_and_a_rectangle_have_as_many_axes_as_their_type_says() {

            let (up, along): (Point<f64,3>, Point<f64,3>) = (Point::new([0.0, 0.0, 2.0]), Point::from([3.0, 4.0, 0.0]));

            assert_eq!((along.length(), (up + along)[2], up.dot(along), up.distance(along), up.to(along)), (5.0, 2.0, 0.0, 29f64.sqrt(), Point::new([3.0, 4.0, -2.0])));
            assert_eq!(((along * 2.0)[0], along.unit().unwrap()[1], Point::<i32,4>::ORIGIN.dot(Point::new([1, 2, 3, 4]))), (6.0, 0.8, 0));
            assert_eq!((along.rounded(), Point::new([1.0, -1.0, 1.0]).rounded(), Point::<u8,3>::default()), (Some(Point::new([3, 4, 0])), None, Point::new([0, 0, 0])));
            assert!(Point::new([1, 2, 3]) < Point::new([1, 3, 3]) && Point::new([1, 2, 3]).partial_cmp(&Point::new([2, 1, 3])).is_none());

            const ROOM: Rectangle<u32,3> = Rectangle::new(Point::new([0, 0, 0]), Point::new([10, 20, 30]));
            const INNER: Rectangle<u32,3> = Rectangle::new(Point::new([2, 2, 2]), Point::new([4, 4, 40])).intersection(&ROOM);

            assert_eq!((ROOM.size(), ROOM.centre(), INNER, INNER.enclosed(&ROOM), ROOM.overlaps(&INNER)), (Point::new([10, 20, 30]), Point::new([5, 10, 15]), Rectangle::new(Point::new([2, 2, 2]), Point::new([4, 4, 30])), true, true));
            assert!(ROOM.contains(&Point::new([9, 19, 29])) && !ROOM.contains(&Point::new([9, 19, 30])));
            assert_eq!((ROOM.clamp_point(&Point::new([50, 5, 50])), ROOM.outward(INNER).nw, ROOM.grown(1).nw, ROOM.hull(Rectangle::new(Point::new([0, 0, 0]), Point::new([1, 1, 99]))).se), (Point::new([9, 5, 29]), Point::new([2, 2, 2]), Point::new([0, 0, 0]), Point::new([10, 20, 99])));

        }

        #[test]
        fn a_circle_and_a_shape_have_as_many_axes_as_their_type_says() {

            const fn read<S: [const] Shape<i32,3> + Copy>(shape: S, parent: &Rectangle<i32,3>) -> (Point<i32,3>, Point<i32,3>, bool, S) {

                return (shape.centre(), shape.size(), shape.contains(&shape.bounds().nw), shape.out_of(parent).within(parent));

            }

            const ROOM: Rectangle<i32,3> = Rectangle::new(Point::new([10, 10, 10]), Point::new([110, 110, 110]));
            const BALL: Circle<i32,3> = Circle::new(Point::new([20, 20, 20]), 10);
            const READ: ((Point<i32,3>, Point<i32,3>, bool, Circle<i32,3>), (Point<i32,3>, Point<i32,3>, bool, Rectangle<i32,3>)) = (read(BALL, &ROOM), read(BALL.bounds(), &ROOM));

            // the corner of its box is in the box and not in the ball
            assert_eq!(READ, ((Point::new([20, 20, 20]), Point::new([20, 20, 20]), false, BALL), (Point::new([20, 20, 20]), Point::new([20, 20, 20]), true, BALL.bounds())));
            assert_eq!((BALL.radius(), BALL.apart(&Point::new([21, 22, 23])), BALL.coarser(10).centre(), BALL.out_of(&ROOM).centre()), (10, 14, Point::new([2, 2, 2]), Point::new([30, 30, 30])));
            assert!(BALL.contains(&Point::new([25, 25, 25])) && !BALL.contains(&Point::new([27, 27, 27])) && BALL.overlaps(&Circle::new(Point::new([35, 20, 20]), 6)));
            // in the room's corner it is in the room and outside the ball the room holds; one at the middle is inside that
            assert!(BALL.bounds().enclosed(&ROOM) && !BALL.enclosed(ROOM.as_circle()) && Circle::new(Point::new([60, 60, 60]), 10).enclosed(ROOM.as_circle()));

            let pulled = BALL.clamp_point(&Point::new([120, 20, 20]));

            assert!(BALL.contains(&pulled) && pulled == Point::new([29, 20, 20]));

            let unsized_shape: &dyn Shape<i32,3> = &BALL;

            assert_eq!((unsized_shape.centre(), Circle::<f64,3>::default().radius(), [Point::new([0.0, 0.0, 3.0]), Point::new([2.0, 4.0, 0.0])].as_math().middle()), (Point::new([20, 20, 20]), 0.0, Some(Point::new([1.0, 2.0, 1.5]))));

        }

        #[test]
        fn a_point_is_saved_as_the_list_of_its_parts() {

            let flat: Point = Point::new([3, 4]);
            let deep: Point<f64,3> = Point::new([1.0, 2.5, -3.0]);

            assert_eq!((serde_json::to_string(&flat).unwrap(), serde_json::to_string(&deep).unwrap()), ("[3,4]".to_string(), "[1.0,2.5,-3.0]".to_string()));
            assert_eq!(serde_json::to_string(&Rectangle::new(flat, Point::new([5, 6]))).unwrap(), r#"{"nw":[3,4],"se":[5,6]}"#);
            assert_eq!((serde_json::from_str::<Point>("[3,4]").unwrap(), serde_json::from_str::<Point<f64,3>>("[1.0,2.5,-3.0]").unwrap()), (flat, deep));
            assert!(serde_json::from_str::<Point<f64,3>>("[1.0,2.5]").is_err() && serde_json::from_str::<Point>(r#"{"x":3,"y":4}"#).is_err());

        }

        #[test]
        fn a_shape_that_gives_only_its_bounds_and_moves_is_read_from_its_bounds() {

            #[derive(Debug, Clone, Copy, PartialEq)]
            struct Tagged {area: Rectangle, tag: u8}

            const impl Shape<u32> for Tagged {

                fn bounds(&self) -> Rectangle {return self.area;}

                fn out_of(self, parent: &(impl [const] Shape<u32> + ?Sized)) -> Self {return Tagged {area: self.area.out_of(parent), ..self};}

                fn within(self, parent: &(impl [const] Shape<u32> + ?Sized)) -> Self {return Tagged {area: self.area.within(parent), ..self};}

            }

            const PARENT: Rectangle = Rectangle::new(Point::new([70, 50]), Point::new([130, 110]));
            const TAGGED: Tagged = Tagged {area: Rectangle::new(Point::new([0, 10]), Point::new([20, 40])), tag: 7};
            const READ: (Point, Point, u32, u32, bool, bool, Tagged) = (

                TAGGED.centre(), TAGGED.size(), TAGGED.width(), TAGGED.height(),
                TAGGED.contains(&Point::new([19, 39])), TAGGED.contains(&Point::new([20, 40])),
                TAGGED.out_of(&PARENT),

            );

            assert_eq!(READ, (Point::new([10, 25]), Point::new([20, 30]), 20, 30, true, false, Tagged {area: Rectangle::new(Point::new([70, 60]), Point::new([90, 90])), tag: 7}));

            // a round shape keeps its own: the corner of its bounds is not in it
            let round = Circle::new(Point::new([10, 10]), 10);
            let unsized_shape: &dyn Shape<u32> = &round;

            assert!(Shape::bounds(&round).contains(&Point::new([1, 1])) && !Shape::contains(&round, &Point::new([1, 1])) && !unsized_shape.contains(&Point::new([1, 1])));

        }

        #[test]
        fn any_shape_is_carried_out_of_a_parent_and_back() {

            fn carried<S: Shape<u32> + Copy + PartialEq + std::fmt::Debug>(shape: S, parent: &(impl Shape<u32> + ?Sized), out: S) {

                assert_eq!((shape.out_of(parent), shape.out_of(parent).within(parent)), (out, shape));

            }

            let parent = Rectangle::new(Point::new([70, 50]), Point::new([130, 110]));
            let unsized_parent: &dyn Shape<u32> = &parent;

            carried(Rectangle::new(Point::new([0, 5]), Point::new([20, 30])), &parent, Rectangle::new(Point::new([70, 55]), Point::new([90, 80])));
            carried(Circle::new(Point::new([10, 10]), 5), &parent, Circle::new(Point::new([80, 60]), 5));
            // a parent of any shape stands for its bounds
            carried(Circle::new(Point::new([10, 10]), 5), parent.as_circle(), Circle::new(Point::new([80, 60]), 5));
            carried(Rectangle::new(Point::new([0, 5]), Point::new([20, 30])), unsized_parent, Rectangle::new(Point::new([70, 55]), Point::new([90, 80])));

            // clamped to the parent first, as the inherent `inward` is
            assert_eq!(Rectangle::new(Point::new([0, 0]), Point::new([80, 60])).within(&parent), Rectangle::new(Point::new([0, 0]), Point::new([10, 10])));

        }

        #[test]
        fn rectangle_measures_with_an_exclusive_se() {
            let r = Rectangle::new(Point::new([10, 20]), Point::new([30, 60]));
            assert_eq!((r.width(), r.height()), (20, 40));
            assert_eq!((r.centre()[0], r.centre()[1]), (20, 40));
            assert!(r.contains(&Point::new([10, 20])) && !r.contains(&Point::new([30, 40])));
            assert!(r.grown(5).contains(&Point::new([32, 40])));
            assert_eq!(Rectangle::<u32>::new(Point::new([2, 2]), Point::new([4, 4])).grown(5), [0, 0, 9, 9].into());
            assert_eq!(r.scaled(0.5), [5, 10, 15, 30].into());
            assert_eq!(r.clamped(25, 50), [10, 20, 25, 50].into());
            assert_eq!(Rectangle::from([10, 20, 30, 60]), r);
        }

        #[test]
        #[should_panic(expected = "past what u32 holds")]
        fn subtracting_past_zero_panics_even_in_release() {let _ = Point::<u32>::new([1, 1]) - Point::new([2, 0]);}

        #[test]
        fn clamp_keeps_a_point_inside_a_rectangle() {
            let r = Rectangle::new(Point::new([10, 20]), Point::new([30, 60]));
            for (p, want) in [((5, 70), (10, 59)), ((30, 60), (29, 59)), ((15, 25), (15, 25))] {
                let got = r.clamp_point(&Point::new([p.0, p.1]));
                assert_eq!((got[0], got[1]), want);
                assert!(r.contains(&got));
            }
        }

        #[test]
        #[should_panic(expected = "min past max")]
        fn clamp_panics_when_min_is_past_max() {let _ = Point::new([1, 1]).clamp(Point::new([5, 0]), Point::new([2, 9]));}

        #[test]
        #[should_panic(expected = "empty rectangle")]
        fn clamp_point_panics_on_an_empty_rectangle() {let _ = Rectangle::new(Point::new([5, 5]), Point::new([5, 9])).clamp_point(&Point::new([1, 1]));}

        #[test]
        fn points_only_order_when_both_axes_agree() {
            let (a, b) = (Point::new([1, 1]), Point::new([2, 2]));
            assert!(a < b && b > a && a <= a && a == Point::new([1, 1]));
            assert!(a <= Point::new([1, 2]));
            assert_eq!(Point::new([5, 100]).partial_cmp(&Point::new([6, 0])), None);
            assert!(!(Point::new([5, 100]) < Point::new([6, 0])) && !(Point::new([5, 100]) > Point::new([6, 0])));
        }

        #[test]
        #[should_panic(expected = "nw past se")]
        fn a_rectangle_cannot_be_inverted() {let _ = Rectangle::new(Point::new([5, 0]), Point::new([2, 9]));}

        #[test]
        fn enclosed_means_wholly_inside() {
            let (outer, inner) = (Rectangle::new(Point::new([0, 0]), Point::new([10, 10])), Rectangle::new(Point::new([2, 2]), Point::new([10, 5])));
            assert!(inner.enclosed(&outer) && outer.enclosed(&outer));
            assert!(!outer.enclosed(&inner));
            assert!(!Rectangle::new(Point::new([5, 5]), Point::new([11, 6])).enclosed(&outer));
        }

        #[test]
        fn overlap_needs_shared_area() {
            let r = Rectangle::new(Point::new([0, 0]), Point::new([10, 10]));
            assert!(r.overlaps(&Rectangle::new(Point::new([9, 9]), Point::new([20, 20]))));
            assert!(!r.overlaps(&Rectangle::new(Point::new([10, 0]), Point::new([20, 10]))));
        }

        #[test]
        fn a_circle_of_moves_goes_either_side_of_the_origin() {

            let round = Circle::new(Point::new([-10, 4]), 5);
            let outward = round.nearest_first();

            assert_eq!((round.centre(), round.radius(), round.size()), (Point::new([-10, 4]), 5, Point::new([10, 10])));
            assert!(round.contains(&Point::new([-14, 4])) && !round.contains(&Point::new([-15, 4])) && !round.contains(&Point::new([-13, 8])));
            assert_eq!(round.clamp_point(&Point::new([-100, 4])), Point::new([-14, 4]));
            // from the centre outward: itself, then its four neighbours, and every point inside once
            assert!(outward[0] == Point::new([-10, 4]) && outward[1..5].iter().all(|p| round.apart(p) == 1) && outward.len() == 69);
            assert!(outward.windows(2).all(|pair| round.apart(&pair[0]) <= round.apart(&pair[1])));
            // on a grid 16 times coarser nothing inside is lost: -10 lies in block -1, and 5 px is under one block, with one to spare
            assert_eq!((round.coarser(16).centre(), round.coarser(16).radius()), (Point::new([-1, 0]), 2));

        }

        #[test]
        fn a_rectangle_reads_as_the_circle_inside_it() {

            let square = Rectangle::new(Point::new([70, 50]), Point::new([130, 110]));
            let circle = square.as_circle();

            assert!(std::ptr::eq(circle.rect(), &square) && std::mem::size_of::<Circle>() == std::mem::size_of::<Rectangle>());
            assert_eq!((circle.radius(), circle.centre(), Shape::width(circle), Shape::height(circle), Shape::bounds(circle)), (30, Point::new([100, 80]), 60, 60, square));
            assert!(circle.contains(&Point::new([100, 80])) && circle.contains(&Point::new([129, 80])));
            assert!(!circle.contains(&Point::new([130, 80])) && !circle.contains(&Point::new([70, 50])) && square.contains(&Point::new([70, 50])));

            for outside in [Point::new([300, 80]), Point::new([100, 0]), Point::new([0, 0]), Point::new([400, 500])] {

                let near = circle.clamp_point(&outside);

                assert!(circle.contains(&near), "{outside:?} clamped to {near:?}");

            }

            assert_eq!(circle.clamp_point(&Point::new([110, 90])), Point::new([110, 90]));

            let (as_square, as_round): (&dyn Shape<u32>, &dyn Shape<u32>) = (&square, square.as_circle());

            assert!(as_square.contains(&Point::new([70, 50])) && !as_round.contains(&Point::new([70, 50])));
            assert_eq!((as_square.centre(), as_round.centre()), (Point::new([100, 80]), Point::new([100, 80])));

            let wide = Rectangle::new(Point::new([0, 0]), Point::new([200, 60]));

            assert_eq!((wide.as_circle().radius(), wide.as_circle().centre(), Shape::bounds(wide.as_circle())), (30, Point::new([100, 30]), Rectangle::new(Point::new([70, 0]), Point::new([130, 60]))));

            let made = Circle::new(Point::new([100, 80]), 30);

            assert_eq!((&made, made.rect(), made.radius(), made.centre(), made.dimensions()), (circle, &square, 30, Point::new([100, 80]), (60, 60)));
            assert_eq!(Circle::from((Point::new([100, 80]), 30)), made);
            assert_eq!((Circle::<u32>::default(), Circle::<u32>::DEFAULT.radius()), (Circle::DEFAULT, 0));

            let grown = made.grown(5);

            assert_eq!((grown.radius(), grown.centre()), (35, Point::new([100, 80])));
            assert!(circle.enclosed(&grown) && !grown.enclosed(circle));
            assert_eq!((made.scaled(0.5), made * 0.5), (Circle::new(Point::new([50, 40]), 15), Circle::new(Point::new([50, 40]), 15)));
            assert_eq!(made.outward(Circle::new(Point::new([10, 10]), 5)), Circle::new(Point::new([80, 60]), 5));
            assert_eq!(made.inward(Circle::new(Point::new([80, 60]), 5)), Circle::new(Point::new([10, 10]), 5));

            let (beside, apart) = (Rectangle::new(Point::new([125, 55]), Point::new([175, 105])), Rectangle::new(Point::new([130, 50]), Point::new([190, 110])));

            assert!(circle.overlaps(beside.as_circle()) && !circle.overlaps(apart.as_circle()));

        }

    }

}