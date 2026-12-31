//! Переносимые, независимые от архитектуры реализации арифметических операций.

macro_rules! impl_add {
    ($name:ident, $inner:ty, $wide:ty, $signed:ident) => {
        impl<const A: u32, const B: u32> Add<$name<B>> for $name<A> {
            type Output = $name<A>;

            #[inline]
            fn add(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = convert_raw_expr!($inner, $wide, rhs.bits, B, A, $signed);
                let sum = (self.bits as $wide) + (rhs_bits as $wide);
                Self::from_wide_saturating(sum)
            }
        }
    };
}

/// Насыщающее вычитание для знаковых и беззнаковых типов работает по-разному.
macro_rules! impl_sub {
    ($name:ident, $inner:ty, $wide:ty, Signed) => {
        impl<const A: u32, const B: u32> Sub<$name<B>> for $name<A> {
            type Output = $name<A>;

            #[inline]
            fn sub(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = convert_raw_expr!($inner, $wide, rhs.bits, B, A, Signed);
                let diff = (self.bits as $wide) - (rhs_bits as $wide);
                Self::from_wide_saturating(diff)
            }
        }
    };

    ($name:ident, $inner:ty, $wide:ty, Unsigned) => {
        impl<const A: u32, const B: u32> Sub<$name<B>> for $name<A> {
            type Output = $name<A>;

            #[inline]
            fn sub(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = convert_raw_expr!($inner, $wide, rhs.bits, B, A, Unsigned);
                if self.bits >= rhs_bits {
                    Self::from_bits(self.bits - rhs_bits)
                } else {
                    Self::ZERO
                }
            }
        }
    };
}

macro_rules! impl_mul {
    ($name:ident, $inner:ty, $wide:ty, $signed:ident) => {
        impl<const A: u32, const B: u32> Mul<$name<B>> for $name<A> {
            type Output = $name<A>;

            #[inline]
            fn mul(self, rhs: $name<B>) -> Self::Output {
                // Перед умножением расширяем промежуточный тип: 8 -> 16, 16 -> 32, 32 -> 64, 64 -> 128 бит.
                let product = (self.bits as $wide) * (rhs.bits as $wide);
                // Произведение имеет A + B дробных битов; сдвиг на B оставляет A дробных битов.
                let shifted = product >> B;
                Self::from_wide_saturating(shifted)
            }
        }
    };
}

macro_rules! impl_div {
    ($name:ident, $inner:ty, $wide:ty, Signed) => {
        impl<const A: u32, const B: u32> Div<$name<B>> for $name<A> {
            type Output = $name<A>;

            #[inline]
            fn div(self, rhs: $name<B>) -> Self::Output {
                // Division by zero is defined as ZERO.
                if rhs.bits == 0 {
                    return Self::ZERO;
                }

                // Preserve the portable wide divide, but handle MIN / -1 before
                // the intermediate signed type itself overflows. The saturated
                // result is the documented contract for this edge case.
                let wide_lhs = (self.bits as $wide) << B;
                let wide_rhs = rhs.bits as $wide;
                if wide_lhs == <$wide>::MIN && wide_rhs == -1 {
                    return Self::MAX;
                }
                let result = wide_lhs / wide_rhs;
                Self::from_wide_saturating(result)
            }
        }
    };

    ($name:ident, $inner:ty, $wide:ty, Unsigned) => {
        impl<const A: u32, const B: u32> Div<$name<B>> for $name<A> {
            type Output = $name<A>;

            #[inline]
            fn div(self, rhs: $name<B>) -> Self::Output {
                if rhs.bits == 0 {
                    return Self::ZERO;
                }
                let wide_lhs = (self.bits as $wide) << B;
                let wide_rhs = rhs.bits as $wide;
                let result = wide_lhs / wide_rhs;
                Self::from_wide_saturating(result)
            }
        }
    };
}

macro_rules! impl_add_assign {
    ($name:ident) => {
        impl<const A: u32, const B: u32> AddAssign<$name<B>> for $name<A> {
            #[inline]
            fn add_assign(&mut self, rhs: $name<B>) {
                *self = *self + rhs;
            }
        }
    };
}

macro_rules! impl_sub_assign {
    ($name:ident) => {
        impl<const A: u32, const B: u32> SubAssign<$name<B>> for $name<A> {
            #[inline]
            fn sub_assign(&mut self, rhs: $name<B>) {
                *self = *self - rhs;
            }
        }
    };
}

macro_rules! impl_mul_assign {
    ($name:ident) => {
        impl<const A: u32, const B: u32> MulAssign<$name<B>> for $name<A> {
            #[inline]
            fn mul_assign(&mut self, rhs: $name<B>) {
                *self = *self * rhs;
            }
        }
    };
}

macro_rules! impl_div_assign {
    ($name:ident) => {
        impl<const A: u32, const B: u32> DivAssign<$name<B>> for $name<A> {
            #[inline]
            fn div_assign(&mut self, rhs: $name<B>) {
                *self = *self / rhs;
            }
        }
    };
}

/// Унарный минус доступен только для знаковых типов с фиксированной точкой.
macro_rules! impl_neg {
    ($name:ident, Signed) => {
        impl<const FRAC: u32> Neg for $name<FRAC> {
            type Output = Self;

            #[inline]
            fn neg(self) -> Self::Output {
                Self::from_bits(self.bits.saturating_neg())
            }
        }
    };

    ($name:ident, Unsigned) => {};
}

macro_rules! impl_from_primitives {
    ($name:ident, $inner:ty, $($prim:ty),+) => {
        $(
            impl<const FRAC: u32> From<$prim> for $name<FRAC> {
                #[inline]
                fn from(value: $prim) -> Self {
                    Self::from_int(value as $inner)
                }
            }
        )+
    };
}
