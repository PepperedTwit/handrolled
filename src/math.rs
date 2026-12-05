//! Number traits, unit-typed quantities and 2D geometry. `Number` and its sub-traits make code generic
//! over the primitive numbers, `metric::Metric` is an `f64` tagged with a unit and a magnitude, and
//! `geometry` holds `Point`, `Rectangle`, `Circle` and `Span`.

pub use traits::*;

use super::*;
use std::ops::*;
use serde::*;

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

    pub const trait Shape<T> where T: [const] Number {

        fn centre(&self) -> Point<T>;

        fn bounds(&self) -> Rectangle<T>;

        fn contains(&self, p: &Point<T>) -> bool;

        fn clamp_point(&self, p: &Point<T>) -> Point<T>;

        fn size(&self) -> Point<T>;

        fn width(&self) -> T;

        fn height(&self) -> T;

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

            if const_str_eq(<Self::Scale as Scale>::NAME, <<<Self::Scale as Scale>::Base as Magnitude>::Scale as Scale>::NAME) {

                return <Self::Scale as Scale>::ratio(Self::IDX, <<Self::Scale as Scale>::Base as Magnitude>::IDX);

            }

            let (up, down) = <<Self::Scale as Scale>::Base as Magnitude>::size();

            return (up * Self::MUL, down);

        }
    
    }

    mod implementations {

        use super::*;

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

/// Unit-typed `f64` quantities: `Metric`, the SI and time scales, and their units.
pub mod metric {

    use super::*;

    /// One scale a unit is measured on: the scale's name, what the unit is called there, and the scale's `SYMBOL` and `SIZES`.
    pub type OnScale = (&'static str, &'static str, &'static [&'static str], &'static [(f64, f64)]);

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

    /// An `f64` tagged with a unit `U` and a magnitude `M`: `Metric<Second,Milli>` is milliseconds.
    #[derive(Clone, Copy)]
    pub struct Metric<U: Unit<M::Scale>, M: Magnitude = Base> {
        
        pub value: f64,
        unit: core::marker::PhantomData<U>,
        magnitude: core::marker::PhantomData<M>,
    
    }

    /// A value saved without `scale` is read as SI.
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Wire<'a> {value: f64, #[serde(default)] scale: &'a str, si: &'a str, unit: &'a str}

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

                impl<U: Unit<$Scale>> Metric<U,$Ident> {

                    pub const fn $New(value: f64) -> Self {return Self::new(value);}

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

    mod inner {

        use super::*;

        impl<U: Unit<M::Scale>, M: Magnitude> Metric<U,M> {

            pub const MUL: f64 = M::MUL;
            pub const SYMBOL: &'static str = M::SYMBOL;
            pub const UNIT: &'static str = <U as Unit<M::Scale>>::NAME;
            pub const ZERO: Self = Self::new(0.0);

            pub const fn new(value: f64) -> Self {
                
                return Self {
                    
                    value,
                    magnitude: core::marker::PhantomData,
                    unit: core::marker::PhantomData,
                
                };
            
            }
            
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

        impl<U: Unit<M::Scale>, M: Magnitude> Deref for Metric<U,M> {type Target = f64; fn deref(&self) -> &Self::Target {return &self.value;}}
        impl<U: Unit<M::Scale>, M: Magnitude> DerefMut for Metric<U,M> {fn deref_mut(&mut self) -> &mut Self::Target {return &mut self.value;}}

        impl<U: Unit<M::Scale>, M: Magnitude> core::fmt::Display for Metric<U,M> {

            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {

                // Forward the value to its own Display so `{:.3}`, `{:+}`, width etc.
                // still apply to the number, then append the symbol and unit.
                core::fmt::Display::fmt(&self.value, f)?;

                f.write_str(M::SYMBOL)?;

                return f.write_str(<U as Unit<M::Scale>>::NAME);

            }

        }

        impl<U: Unit<M::Scale>, M: Magnitude> core::fmt::Debug for Metric<U,M> {

            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {

                core::fmt::Debug::fmt(&self.value, f)?;

                f.write_str(M::SYMBOL)?;

                return f.write_str(<U as Unit<M::Scale>>::NAME);

            }

        }

        impl<U: Unit<M::Scale>, M: Magnitude> serde::Serialize for Metric<U,M> {

            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {

                return serde::ser::Serialize::serialize(&Wire {value: self.value, scale: <M::Scale as Scale>::NAME, si: M::SYMBOL, unit: <U as Unit<M::Scale>>::NAME}, serializer);

            }

        }

        /// Reads a value saved on any scale the unit is measured on, and converts it on the way in: a saved
        /// `2 h` may be read into a field of milliseconds.
        impl<'de,U: Unit<M::Scale>,M: Magnitude> serde::Deserialize<'de> for Metric<U,M> {

            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {

                let Wire {value, scale, si, unit} = Wire::deserialize(deserializer)?;

                let scale = if scale.is_empty() {<ScaleSI as Scale>::NAME} else {scale};

                // The unit's own list is the only place the saved scale's name can be turned into its symbols and sizes.
                let Some((_, name, symbols, sizes)) = <U as Unit<M::Scale>>::SCALES.iter().find(|(known, ..)| *known == scale) else {

                    return Result::Err(serde::de::Error::custom(format_args!("scale mismatch: {} is not measured on a scale called {:?}", <U as Unit<M::Scale>>::NAME, scale)));

                };

                if unit != *name {

                    return Result::Err(serde::de::Error::custom(format_args!("unit mismatch: expected {}, got {}", name, unit)));

                }

                let Some(idx) = symbols.iter().position(|symbol| *symbol == si) else {

                    return Result::Err(serde::de::Error::custom(format_args!("unknown symbol {:?} on the {} scale", si, scale)));

                };

                // Both sizes are in the root's base, so their quotient is the saved magnitude in terms of `M`.
                let ((saved_up, saved_down), (up, down)) = (sizes[idx], M::SIZE);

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

    #[cfg(test)]
    mod tests {

        use super::*;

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

/// 2D shapes over any `Number`: `Point`, `Rectangle`, `Circle` and `Span`.
pub mod geometry {

    pub use traits::*;

    use super::*;

    #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Point<T = u32> {pub x: T, pub y: T}

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Rectangle<T = u32> {pub nw: Point<T>, pub se: Point<T>}

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[repr(transparent)]
    pub struct Circle<T = u32>(Rectangle<T>);

    /// From one number to another, both counted in.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Span<T = f64>(pub T, pub T);

    impl<T: PartialOrd> Span<T> {

        pub fn has(&self, value: T) -> bool {return self.0 <= value && value <= self.1;}

    }

    impl Circle<f64> {

        /// Every pixel the circle covers, a row at a time: of each row, the pixels its chord crosses. A circle that runs past the origin gives only what lies on the page.
        pub fn points(&self) -> impl Iterator<Item = Point<u32>> {

            let (centre, radius) = (self.centre(), self.radius());

            return ((centre.y - radius).max(0.0) as u32..(centre.y + radius).ceil().max(0.0) as u32).flat_map(move |y| {

                let half = (radius * radius - (y as f64 + 0.5 - centre.y).powi(2)).max(0.0).sqrt();

                return ((centre.x - half).max(0.0) as u32..(centre.x + half).ceil().max(0.0) as u32).map(move |x| Point::new(x, y));

            });

        }

    }

    impl Span<f64> {

        /// Every number from nothing up.
        pub const ANY: Span<f64> = Span(0.0, f64::INFINITY);

    }

    macro_rules! Shape {

        ($Type:ty) => {

            impl<T: Number> Default for $Type {fn default() -> Self {return Self::DEFAULT;}}

            impl<T: Number> Mul<f64> for $Type {type Output = $Type; fn mul(self, rhs: f64) -> Self::Output {return self.scaled(rhs);}}

            impl<T: Number> Shape<T> for $Type {

                fn centre(&self) -> Point<T> {return <$Type>::centre(self);}

                fn bounds(&self) -> Rectangle<T> {return <$Type>::bounds(self);}

                fn contains(&self, p: &Point<T>) -> bool {return <$Type>::contains(self, p);}

                fn clamp_point(&self, p: &Point<T>) -> Point<T> {return <$Type>::clamp_point(self, p);}

                fn size(&self) -> Point<T> {return <$Type>::size(self);}

                fn width(&self) -> T {return <$Type>::width(self);}

                fn height(&self) -> T {return <$Type>::height(self);}

            }

        };

    }

    mod point {

        use super::*;

        impl<T> Point<T> {

            pub const fn new(x: T, y: T) -> Self {return Point {x, y};}

        }

        impl Point<f64> {

            pub fn rounded(self) -> Option<Point> {return (self.x >= 0.0 && self.y >= 0.0).then(|| Point::new(self.x.round() as u32, self.y.round() as u32));}

        }

        impl<T: Number> Point<T> {

            pub const ORIGIN: Self = Point {x: T::ZERO, y: T::ZERO};

            pub const fn max(&self, other: Self) -> Self where T: [const] Number {

                return Point {x: if self.x > other.x {self.x} else {other.x}, y: if self.y > other.y {self.y} else {other.y}};

            }

            pub const fn min(&self, other: Self) -> Self where T: [const] Number {

                return Point {x: if self.x < other.x {self.x} else {other.x}, y: if self.y < other.y {self.y} else {other.y}};

            }

            pub const fn clamp(self, min: Self, max: Self) -> Self where T: [const] Number {

                assert!(min.x <= max.x && min.y <= max.y, "Point::clamp: min past max");

                return Point::new(

                    if self.x < min.x {min.x} else if self.x > max.x {max.x} else {self.x},
                    if self.y < min.y {min.y} else if self.y > max.y {max.y} else {self.y}

                );

            }

            /// A point past the other is a bug and panics for a number that can't go under zero; plain `-` would wrap in release, which has no overflow checks.
            pub const fn sub(self, other: Self) -> Self where T: [const] Number {return Point::new(self.x.subtract(other.x), self.y.subtract(other.y));}

            /// Each axis times `by`, to the nearest whole; a panic when that is past what the number holds.
            pub const fn scaled(self, by: f64) -> Self where T: [const] Number {

                const fn nearest<T: [const] Number>(value: T, by: f64) -> T {

                    return match T::from_f64((value.into_f64() * by).round()) {Ok(scaled) => scaled, Err(_) => panic!("Point::scaled: past what the number holds")};

                }

                return Point::new(nearest(self.x, by), nearest(self.y, by));

            }

            pub fn distance(self, other: Self) -> f64 where T: Number {return (self.x.into_f64() - other.x.into_f64()).hypot(self.y.into_f64() - other.y.into_f64());}

            pub fn length(self) -> f64 where T: Number {return self.x.into_f64().hypot(self.y.into_f64());}

        }

        impl<T: Copy> Copy for Point<T> {}
        impl<T: Clone> Clone for Point<T> {fn clone(&self) -> Self {return Point::new(self.x.clone(), self.y.clone());}}

        impl<T: Default> Default for Point<T> {fn default() -> Self {return Point::new(T::default(), T::default());}}

        impl<T: Add<Output = T>> Add for Point<T> {type Output = Point<T>; fn add(self, other: Point<T>) -> Point<T> {return Point::new(self.x + other.x, self.y + other.y);}}

        impl<T: Number> Sub for Point<T> {type Output = Point<T>; fn sub(self, other: Point<T>) -> Point<T> {return Point::sub(self, other);}}

        /// Each axis on its own, not x then y as a derive would: (5, 100) and (6, 0) are neither before nor after each other.
        impl<T: PartialOrd> PartialOrd for Point<T> {

            fn partial_cmp(&self, other: &Point<T>) -> Option<std::cmp::Ordering> {

                use std::cmp::Ordering::*;

                return match (self.x.partial_cmp(&other.x)?, self.y.partial_cmp(&other.y)?) {

                    (Equal, Equal) => Some(Equal),
                    (Less | Equal, Less | Equal) => Some(Less),
                    (Greater | Equal, Greater | Equal) => Some(Greater),
                    _ => None,

                };

            }

        }

        // What differs by the kind of number: a whole point times a factor is rounded, a real one is not, and only whole points are made real.
        impl Mul<f64> for Point<u32> {type Output = Self; fn mul(self, by: f64) -> Self {return self.scaled(by);}}
        impl Mul<f64> for Point<i32> {type Output = Self; fn mul(self, by: f64) -> Self {return self.scaled(by);}}
        impl Mul<f64> for Point<f64> {type Output = Self; fn mul(self, by: f64) -> Self {return Point::new(self.x * by, self.y * by);}}
        impl Div<f64> for Point<f64> {type Output = Self; fn div(self, by: f64) -> Self {return Point::new(self.x / by, self.y / by);}}

        const impl<T: Copy> From<(T, T)> for Point<T> {fn from((x, y): (T, T)) -> Self {return Point::new(x, y);}}
        const impl<T: Copy> From<[T; 2]> for Point<T> {fn from([x, y]: [T; 2]) -> Self {return Point::new(x, y);}}
        const impl<T: Copy> From<&[T; 2]> for Point<T> {fn from(&[x, y]: &[T; 2]) -> Self {return Point::new(x, y);}}

        const impl<T: Copy> From<Point<T>> for (T, T) {fn from(p: Point<T>) -> (T, T) {return (p.x, p.y);}}
        const impl<T: Copy> From<Point<T>> for [T; 2] {fn from(p: Point<T>) -> [T; 2] {return [p.x, p.y];}}

        const impl From<Point<u32>> for Point<f64> {fn from(p: Point<u32>) -> Self {return Point::new(p.x as f64, p.y as f64);}}
        const impl From<Point<i32>> for Point<f64> {fn from(p: Point<i32>) -> Self {return Point::new(p.x as f64, p.y as f64);}}

    }

    mod rectangle {

        use super::*;

        /// `se` is exclusive, the first point outside.
        impl<T: Number> Rectangle<T> {

            pub const DEFAULT: Self = Rectangle {nw: Point::<T>::ORIGIN, se: Point::<T>::ORIGIN};

            pub const fn new(nw: Point<T>, se: Point<T>) -> Self where T: [const] Number {

                assert!(nw.x <= se.x && nw.y <= se.y, "Rectangle::new: nw past se");

                return Rectangle {nw, se};

            }

            pub const fn bounds(&self) -> Rectangle<T> {return *self;}

            pub const fn as_circle(&self) -> &Circle<T> {

                // sound because Circle is repr(transparent) over Rectangle: same size, alignment and layout, and it adds no rule a rectangle could break
                return unsafe {std::mem::transmute(self)};

            }

            pub const fn size(&self) -> Point<T> where T: [const] Number {return self.se.sub(self.nw);}

            pub const fn width(&self) -> T where T: [const] Number {return self.size().x;}

            pub const fn height(&self) -> T where T: [const] Number {return self.size().y;}

            pub const fn dimensions(&self) -> (T, T) where T: [const] Number {return (self.width(), self.height());}

            pub const fn centre(&self) -> Point<T> where T: [const] Number {
                
                return Point::new(
                    
                    self.nw.x.addition(self.width().divide(T::TWO)),
                    self.nw.y.addition(self.height().divide(T::TWO))
                
                );

            }

            pub const fn contains(&self, p: &Point<T>) -> bool where T: [const] Number {
                
                return p.x >= self.nw.x && p.y >= self.nw.y && p.x < self.se.x && p.y < self.se.y;
            
            }

            /// `by` wider on every side; a corner that would go under what the number holds stops at zero.
            pub const fn grown(&self, by: T) -> Self where T: [const] Number {

                const fn less<T: [const] Number>(value: T, by: T) -> T {

                    return match T::from_f64(value.into_f64() - by.into_f64()) {Ok(less) => less, Err(_) => T::ZERO};

                }

                return Rectangle {nw: Point::new(less(self.nw.x, by), less(self.nw.y, by)), se: Point::new(self.se.x.addition(by), self.se.y.addition(by))};

            }

            pub const fn intersection(&self, other: &Self) -> Self where T: [const] Number {

                let (nw, se) = (self.nw.max(other.nw), self.se.min(other.se));

                return if nw.x < se.x && nw.y < se.y {Rectangle {nw, se}} else {Rectangle {nw: self.nw, se: self.nw}};

            }

            pub const fn outward(&self, inner: Self) -> Self where T: [const] Number {return Rectangle::new(self.outward_point(inner.nw), self.outward_point(inner.se));}

            pub const fn inward(&self, outer: Self) -> Self where T: [const] Number {return Rectangle::new(self.inward_point(outer.nw), self.inward_point(outer.se));}

            pub const fn outward_point(&self, inner: Point<T>) -> Point<T> where T: [const] Number {return Point::new(inner.x.addition(self.nw.x), inner.y.addition(self.nw.y));}

            pub const fn inward_point(&self, outer: Point<T>) -> Point<T> where T: [const] Number {return outer.clamp(self.nw, self.se).sub(self.nw);}

            pub const fn clamped(&self, w: T, h: T) -> Self where T: [const] Number {

                let (min, max) = (Point::<T>::ORIGIN, Point::new(w, h));

                return Rectangle {nw: self.nw.clamp(min, max), se: self.se.clamp(min, max)};

            }

            pub const fn clamp_point(&self, p: &Point<T>) -> Point<T> where T: [const] Number {
                
                assert!(self.nw.x < self.se.x && self.nw.y < self.se.y, "Rectangle::clamp_point: empty rectangle");

                return p.clamp(self.nw, Point::new(self.se.x.subtract(T::ONE), self.se.y.subtract(T::ONE)));
            
            }

            pub const fn scaled(self, by: f64) -> Self where T: [const] Number {return Rectangle {nw: self.nw.scaled(by), se: self.se.scaled(by)};}

            pub const fn enclosed(&self, by: &Self) -> bool where T: [const] Number {

                return by.nw.x <= self.nw.x && by.nw.y <= self.nw.y && self.se.x <= by.se.x && self.se.y <= by.se.y;

            }

            pub const fn overlaps(&self, other: &Self) -> bool where T: [const] Number {

                return self.nw.x < other.se.x && other.nw.x < self.se.x && self.nw.y < other.se.y && other.nw.y < self.se.y;

            }

        }

        Shape!(Rectangle<T>);

        impl<T: Number> From<[T; 4]> for Rectangle<T> {

            fn from([a1, a2, a3, a4]: [T; 4]) -> Rectangle<T> {return Rectangle::new(Point::new(a1, a2), Point::new(a3, a4));}

        }

        impl<T: Number, NW: Into<Point<T>>, SE: Into<Point<T>>> From<(NW, SE)> for Rectangle<T> {

            fn from((nw, se): (NW, SE)) -> Rectangle<T> {return Rectangle::new(nw.into(), se.into());}

        }

    }

    mod circle {

        use super::*;

        impl<T: Number> Circle<T> {

            pub const DEFAULT: Self = Circle(Rectangle::<T>::DEFAULT);

            /// The square around the circle itself, which is narrower than `rect` when that isn't square.
            pub const fn bounds(&self) -> Rectangle<T> where T: [const] Number {

                let (centre, radius) = (self.centre(), self.radius());

                return Rectangle::new(

                    Point::new(centre.x.subtract(radius), centre.y.subtract(radius)),
                    Point::new(centre.x.addition(radius), centre.y.addition(radius)),

                );

            }

        }

        /// The circle inside a square, held as that square. For a number that can't go under zero, one that would run past the origin is a panic.
        impl<T> Circle<T> {

            pub const fn new(center: Point<T>, radius: T) -> Self where T: [const] Number {

                return Circle(Rectangle::new(Point::new(center.x.subtract(radius), center.y.subtract(radius)), Point::new(center.x.addition(radius), center.y.addition(radius))));

            }

            pub const fn rect(&self) -> &Rectangle<T> {return &self.0;}

            pub const fn size(&self) -> Point<T> where T: [const] Number {return Point::new(self.radius().addition(self.radius()), self.radius().addition(self.radius()));}

            pub const fn width(&self) -> T where T: [const] Number {return self.size().x;}

            pub const fn height(&self) -> T where T: [const] Number {return self.size().y;}

            pub const fn dimensions(&self) -> (T, T) where T: [const] Number {return (self.width(), self.height());}

            pub const fn grown(&self, by: T) -> Self where T: [const] Number {return Circle(self.0.grown(by));}

            pub const fn scaled(self, by: f64) -> Self where T: [const] Number {return Circle(self.0.scaled(by));}

            pub const fn outward(&self, inner: Self) -> Self where T: [const] Number {return Circle(self.0.outward(inner.0));}

            pub const fn inward(&self, outer: Self) -> Self where T: [const] Number {return Circle(self.0.inward(outer.0));}

            pub const fn outward_point(&self, inner: Point<T>) -> Point<T> where T: [const] Number {return self.0.outward_point(inner);}

            pub const fn inward_point(&self, outer: Point<T>) -> Point<T> where T: [const] Number {return self.0.inward_point(outer);}

            pub const fn radius(&self) -> T where T: [const] Number {

                let (w, h, two) = (self.0.width(), self.0.height(), T::ONE.addition(T::ONE));

                return if w < h {w.divide(two)} else {h.divide(two)};

            }

            pub const fn centre(&self) -> Point<T> where T: [const] Number {return self.0.centre();}

            pub const fn contains(&self, p: &Point<T>) -> bool where T: [const] Number {

                let (centre, r) = (self.centre(), self.radius().into_f64());
                let (dx, dy) = (centre.x.into_f64() - p.x.into_f64(), centre.y.into_f64() - p.y.into_f64());

                return dx * dx + dy * dy < r * r;

            }

            pub fn clamp_point(&self, p: &Point<T>) -> Point<T> where T: Number {

                assert!(self.radius() > T::ZERO, "Circle::clamp_point: empty circle");

                if self.contains(p) {return *p;}

                let centre = self.centre();
                let (dx, dy) = (p.x.into_f64() - centre.x.into_f64(), p.y.into_f64() - centre.y.into_f64());
                let reach = (self.radius().into_f64() - 1.0) / dx.hypot(dy);
                // towards zero, so rounding can't carry the point back out over the edge
                let along = |from: T, by: f64| match T::from_f64(from.into_f64() + (by * reach).trunc()) {Ok(at) => at, Err(e) => panic!("Circle::clamp_point: {}", e.msg().trim())};

                return Point::new(along(centre.x, dx), along(centre.y, dy));

            }

            pub fn enclosed(&self, by: &Self) -> bool where T: Number {return self.centre().distance(by.centre()) + self.radius().into_f64() <= by.radius().into_f64();}

            pub fn overlaps(&self, other: &Self) -> bool where T: Number {return self.centre().distance(other.centre()) < self.radius().into_f64() + other.radius().into_f64();}

        }

        /// Circles of moves, on a grid of whole steps either side of the origin.
        impl Circle<i32> {

            /// The square of how far `p` is from the centre: what orders the points of a circle from its centre outward.
            pub const fn apart(&self, p: &Point<i32>) -> u64 {

                let centre = self.centre();
                let (dx, dy) = (centre.x.abs_diff(p.x) as u64, centre.y.abs_diff(p.y) as u64);

                return dx * dx + dy * dy;

            }

            /// The circle on a grid `by` times coarser: its centre and radius divided, the radius rounded up with one to spare so nothing inside is lost.
            pub const fn coarser(&self, by: u32) -> Self {

                let centre = self.centre();

                return Circle::new(Point::new(centre.x.div_euclid(by as i32), centre.y.div_euclid(by as i32)), (self.radius() as u32).div_ceil(by) as i32 + 1);

            }

            /// Every whole point inside, the nearest the centre first.
            pub fn nearest_first(&self) -> Vec<Point<i32>> {

                let (centre, r) = (self.centre(), self.radius());
                let mut points: Vec<Point<i32>> = (centre.y - r..=centre.y + r).flat_map(|y| (centre.x - r..=centre.x + r).map(move |x| Point::new(x, y))).filter(|p| self.contains(p)).collect();

                points.sort_by_key(|p| self.apart(p));

                return points;

            }

        }

        Shape!(Circle<T>);

        impl<T: Number, C: Into<Point<T>>> From<(C, T)> for Circle<T> {

            fn from((center, radius): (C, T)) -> Circle<T> {return Circle::new(center.into(), radius);}

        }

    }

    #[cfg(test)]
    mod tests {

        use super::*;

        #[test]
        fn points_add_subtract_and_scale() {
            let (a, b): (Point, Point) = (Point::new(10, 20), Point::new(4, 8));
            assert_eq!((a - b).x, 6);
            assert_eq!((a + b).y, 28);
            assert_eq!((a * 0.5).y, 10);
            assert_eq!(Point::new(3, 4).length(), 5.0);
            assert_eq!(a.distance(a), 0.0);
                    }

        #[test]
        fn rectangle_measures_with_an_exclusive_se() {
            let r = Rectangle::new(Point::new(10, 20), Point::new(30, 60));
            assert_eq!((r.width(), r.height()), (20, 40));
            assert_eq!((r.centre().x, r.centre().y), (20, 40));
            assert!(r.contains(&Point::new(10, 20)) && !r.contains(&Point::new(30, 40)));
            assert!(r.grown(5).contains(&Point::new(32, 40)));
            assert_eq!(Rectangle::<u32>::new(Point::new(2, 2), Point::new(4, 4)).grown(5), [0, 0, 9, 9].into());
            assert_eq!(r.scaled(0.5), [5, 10, 15, 30].into());
            assert_eq!(r.clamped(25, 50), [10, 20, 25, 50].into());
            assert_eq!(Rectangle::from([10, 20, 30, 60]), r);
        }

        #[test]
        #[should_panic(expected = "past what u32 holds")]
        fn subtracting_past_zero_panics_even_in_release() {let _ = Point::<u32>::new(1, 1) - Point::new(2, 0);}

        #[test]
        fn clamp_keeps_a_point_inside_a_rectangle() {
            let r = Rectangle::new(Point::new(10, 20), Point::new(30, 60));
            for (p, want) in [((5, 70), (10, 59)), ((30, 60), (29, 59)), ((15, 25), (15, 25))] {
                let got = r.clamp_point(&Point::new(p.0, p.1));
                assert_eq!((got.x, got.y), want);
                assert!(r.contains(&got));
            }
        }

        #[test]
        #[should_panic(expected = "min past max")]
        fn clamp_panics_when_min_is_past_max() {let _ = Point::new(1, 1).clamp(Point::new(5, 0), Point::new(2, 9));}

        #[test]
        #[should_panic(expected = "empty rectangle")]
        fn clamp_point_panics_on_an_empty_rectangle() {let _ = Rectangle::new(Point::new(5, 5), Point::new(5, 9)).clamp_point(&Point::new(1, 1));}

        #[test]
        fn points_only_order_when_both_axes_agree() {
            let (a, b) = (Point::new(1, 1), Point::new(2, 2));
            assert!(a < b && b > a && a <= a && a == Point::new(1, 1));
            assert!(a <= Point::new(1, 2));
            assert_eq!(Point::new(5, 100).partial_cmp(&Point::new(6, 0)), None);
            assert!(!(Point::new(5, 100) < Point::new(6, 0)) && !(Point::new(5, 100) > Point::new(6, 0)));
        }

        #[test]
        #[should_panic(expected = "nw past se")]
        fn a_rectangle_cannot_be_inverted() {let _ = Rectangle::new(Point::new(5, 0), Point::new(2, 9));}

        #[test]
        fn enclosed_means_wholly_inside() {
            let (outer, inner) = (Rectangle::new(Point::new(0, 0), Point::new(10, 10)), Rectangle::new(Point::new(2, 2), Point::new(10, 5)));
            assert!(inner.enclosed(&outer) && outer.enclosed(&outer));
            assert!(!outer.enclosed(&inner));
            assert!(!Rectangle::new(Point::new(5, 5), Point::new(11, 6)).enclosed(&outer));
        }

        #[test]
        fn overlap_needs_shared_area() {
            let r = Rectangle::new(Point::new(0, 0), Point::new(10, 10));
            assert!(r.overlaps(&Rectangle::new(Point::new(9, 9), Point::new(20, 20))));
            assert!(!r.overlaps(&Rectangle::new(Point::new(10, 0), Point::new(20, 10))));
        }

        #[test]
        fn a_circle_of_moves_goes_either_side_of_the_origin() {

            let round = Circle::new(Point::new(-10, 4), 5);
            let outward = round.nearest_first();

            assert_eq!((round.centre(), round.radius(), round.size()), (Point::new(-10, 4), 5, Point::new(10, 10)));
            assert!(round.contains(&Point::new(-14, 4)) && !round.contains(&Point::new(-15, 4)) && !round.contains(&Point::new(-13, 8)));
            assert_eq!(round.clamp_point(&Point::new(-100, 4)), Point::new(-14, 4));
            // from the centre outward: itself, then its four neighbours, and every point inside once
            assert!(outward[0] == Point::new(-10, 4) && outward[1..5].iter().all(|p| round.apart(p) == 1) && outward.len() == 69);
            assert!(outward.windows(2).all(|pair| round.apart(&pair[0]) <= round.apart(&pair[1])));
            // on a grid 16 times coarser nothing inside is lost: -10 lies in block -1, and 5 px is under one block, with one to spare
            assert_eq!((round.coarser(16).centre(), round.coarser(16).radius()), (Point::new(-1, 0), 2));

        }

        #[test]
        fn a_rectangle_reads_as_the_circle_inside_it() {

            let square = Rectangle::new(Point::new(70, 50), Point::new(130, 110));
            let circle = square.as_circle();

            assert!(std::ptr::eq(circle.rect(), &square) && std::mem::size_of::<Circle>() == std::mem::size_of::<Rectangle>());
            assert_eq!((circle.radius(), circle.centre(), Shape::width(circle), Shape::height(circle), Shape::bounds(circle)), (30, Point::new(100, 80), 60, 60, square));
            assert!(circle.contains(&Point::new(100, 80)) && circle.contains(&Point::new(129, 80)));
            assert!(!circle.contains(&Point::new(130, 80)) && !circle.contains(&Point::new(70, 50)) && square.contains(&Point::new(70, 50)));

            for outside in [Point::new(300, 80), Point::new(100, 0), Point::new(0, 0), Point::new(400, 500)] {

                let near = circle.clamp_point(&outside);

                assert!(circle.contains(&near), "{outside:?} clamped to {near:?}");

            }

            assert_eq!(circle.clamp_point(&Point::new(110, 90)), Point::new(110, 90));

            let (as_square, as_round): (&dyn Shape<u32>, &dyn Shape<u32>) = (&square, square.as_circle());

            assert!(as_square.contains(&Point::new(70, 50)) && !as_round.contains(&Point::new(70, 50)));
            assert_eq!((as_square.centre(), as_round.centre()), (Point::new(100, 80), Point::new(100, 80)));

            let wide = Rectangle::new(Point::new(0, 0), Point::new(200, 60));

            assert_eq!((wide.as_circle().radius(), wide.as_circle().centre(), Shape::bounds(wide.as_circle())), (30, Point::new(100, 30), Rectangle::new(Point::new(70, 0), Point::new(130, 60))));

            let made = Circle::new(Point::new(100, 80), 30);

            assert_eq!((&made, made.rect(), made.radius(), made.centre(), made.dimensions()), (circle, &square, 30, Point::new(100, 80), (60, 60)));
            assert_eq!(Circle::from((Point::new(100, 80), 30)), made);
            assert_eq!((Circle::<u32>::default(), Circle::<u32>::DEFAULT.radius()), (Circle::DEFAULT, 0));

            let grown = made.grown(5);

            assert_eq!((grown.radius(), grown.centre()), (35, Point::new(100, 80)));
            assert!(circle.enclosed(&grown) && !grown.enclosed(circle));
            assert_eq!((made.scaled(0.5), made * 0.5), (Circle::new(Point::new(50, 40), 15), Circle::new(Point::new(50, 40), 15)));
            assert_eq!(made.outward(Circle::new(Point::new(10, 10), 5)), Circle::new(Point::new(80, 60), 5));
            assert_eq!(made.inward(Circle::new(Point::new(80, 60), 5)), Circle::new(Point::new(10, 10), 5));

            let (beside, apart) = (Rectangle::new(Point::new(125, 55), Point::new(175, 105)), Rectangle::new(Point::new(130, 50), Point::new(190, 110)));

            assert!(circle.overlaps(beside.as_circle()) && !circle.overlaps(apart.as_circle()));

        }

    }

}