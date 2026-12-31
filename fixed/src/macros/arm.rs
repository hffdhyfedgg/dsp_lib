//! ARMv7-M/ARMv7E-M arithmetic specializations.
//!
//! Inline assembly deliberately does not use `options(pure)`: QADD/QSUB/SSAT/USAT
//! update the sticky architectural Q flag, and the carry-based unsigned kernels
//! also consume/update APSR flags. Only targets checked by build.rs compile this
//! module.

/// Runtime-only operand conversion for arithmetic operators. Keep the public
/// `convert()` implementation on `convert_raw_expr!` so it remains const-evaluable.
/// This mirrors the portable conversion semantics; const generic FRAC values let
/// LLVM fold the direction/equality checks in monomorphized operator instances.
macro_rules! arm_convert_raw_expr {
    ($inner:ty, $wide:ty, $bits:expr, $from:expr, $to:expr, Signed) => {{
        if $from == $to {
            $bits
        } else {
            let wide = $bits as $wide;
            let shifted = if $from > $to {
                wide >> ($from - $to)
            } else {
                wide << ($to - $from)
            };
            if shifted > (<$inner>::MAX as $wide) {
                <$inner>::MAX
            } else if shifted < (<$inner>::MIN as $wide) {
                <$inner>::MIN
            } else {
                shifted as $inner
            }
        }
    }};

    ($inner:ty, $wide:ty, $bits:expr, $from:expr, $to:expr, Unsigned) => {{
        if $from == $to {
            $bits
        } else {
            let wide = $bits as $wide;
            let shifted = if $from > $to {
                wide >> ($from - $to)
            } else {
                wide << ($to - $from)
            };
            if shifted > (<$inner>::MAX as $wide) {
                <$inner>::MAX
            } else {
                shifted as $inner
            }
        }
    }};
}

macro_rules! impl_add {
    // i32 saturating addition maps directly to QADD.
    ($name:ident, i32, i64, Signed) => {
        impl<const A: u32, const B: u32> Add<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn add(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!(i32, i64, rhs.bits, B, A, Signed);
                let result: i32;
                unsafe {
                    core::arch::asm!(
                        "qadd {result}, {lhs}, {rhs}",
                        result = out(reg) result,
                        lhs = in(reg) self.bits,
                        rhs = in(reg) rhs_bits,
                        options(nomem, nostack)
                    );
                }
                Self::from_bits(result)
            }
        }
    };
    ($name:ident, i8, i16, Signed) => {
        impl<const A: u32, const B: u32> Add<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn add(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!(i8, i16, rhs.bits, B, A, Signed);
                let sum = (self.bits as i32) + (rhs_bits as i32);
                let result: i32;
                unsafe {
                    core::arch::asm!(
                        "ssat {result}, #8, {sum}",
                        result = out(reg) result,
                        sum = in(reg) sum,
                        options(nomem, nostack)
                    );
                }
                Self::from_bits(result as i8)
            }
        }
    };
    ($name:ident, i16, i32, Signed) => {
        impl<const A: u32, const B: u32> Add<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn add(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!(i16, i32, rhs.bits, B, A, Signed);
                let sum = (self.bits as i32) + (rhs_bits as i32);
                let result: i32;
                unsafe {
                    core::arch::asm!(
                        "ssat {result}, #16, {sum}",
                        result = out(reg) result,
                        sum = in(reg) sum,
                        options(nomem, nostack)
                    );
                }
                Self::from_bits(result as i16)
            }
        }
    };
    ($name:ident, $inner:ty, $wide:ty, Signed) => {
        impl<const A: u32, const B: u32> Add<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn add(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!($inner, $wide, rhs.bits, B, A, Signed);
                let sum = (self.bits as $wide) + (rhs_bits as $wide);
                Self::from_wide_saturating(sum)
            }
        }
    };
    ($name:ident, u8, u16, Unsigned) => {
        impl<const A: u32, const B: u32> Add<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn add(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!(u8, u16, rhs.bits, B, A, Unsigned);
                let sum = (self.bits as u32) + (rhs_bits as u32);
                // sum is in [0, 510], hence a valid non-negative signed USAT input.
                let result: u32;
                unsafe {
                    core::arch::asm!(
                        "usat {result}, #8, {sum}",
                        result = out(reg) result,
                        sum = in(reg) sum,
                        options(nomem, nostack)
                    );
                }
                Self::from_bits(result as u8)
            }
        }
    };
    ($name:ident, u16, u32, Unsigned) => {
        impl<const A: u32, const B: u32> Add<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn add(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!(u16, u32, rhs.bits, B, A, Unsigned);
                let sum = (self.bits as u32) + (rhs_bits as u32);
                // max(sum) = 131070 < i32::MAX, so USAT sees a non-negative value.
                let result: u32;
                unsafe {
                    core::arch::asm!(
                        "usat {result}, #16, {sum}",
                        result = out(reg) result,
                        sum = in(reg) sum,
                        options(nomem, nostack)
                    );
                }
                Self::from_bits(result as u16)
            }
        }
    };
    ($name:ident, u32, u64, Unsigned) => {
        impl<const A: u32, const B: u32> Add<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn add(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!(u32, u64, rhs.bits, B, A, Unsigned);
                let result: u32;
                let mask: u32;
                unsafe {
                    core::arch::asm!(
                        "adds {result}, {lhs}, {rhs}",
                        "mov {mask}, #0",
                        "sbc {mask}, {mask}, {mask}",
                        "mvn {mask}, {mask}",
                        "orr {result}, {result}, {mask}",
                        result = out(reg) result,
                        mask = out(reg) mask,
                        lhs = in(reg) self.bits,
                        rhs = in(reg) rhs_bits,
                        options(nomem, nostack)
                    );
                }
                Self::from_bits(result)
            }
        }
    };
    ($name:ident, $inner:ty, $wide:ty, Unsigned) => {
        impl<const A: u32, const B: u32> Add<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn add(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!($inner, $wide, rhs.bits, B, A, Unsigned);
                let sum = (self.bits as $wide) + (rhs_bits as $wide);
                Self::from_wide_saturating(sum)
            }
        }
    };
}

macro_rules! impl_sub_unsigned_branchless {
    ($name:ident, $inner:ty, $wide:ty) => {
        impl<const A: u32, const B: u32> Sub<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn sub(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!($inner, $wide, rhs.bits, B, A, Unsigned);
                let lhs = self.bits as u32;
                let rhs_value = rhs_bits as u32;
                let difference: u32;
                let mask: u32;
                unsafe {
                    core::arch::asm!(
                        "subs {difference}, {lhs}, {rhs}",
                        "mov {mask}, #0",
                        "sbc {mask}, {mask}, {mask}",
                        "mvn {mask}, {mask}",
                        "and {difference}, {difference}, {mask}",
                        difference = out(reg) difference,
                        mask = out(reg) mask,
                        lhs = in(reg) lhs,
                        rhs = in(reg) rhs_value,
                        options(nomem, nostack)
                    );
                }
                Self::from_bits(difference as $inner)
            }
        }
    };
}

macro_rules! impl_sub {
    ($name:ident, i32, i64, Signed) => {
        impl<const A: u32, const B: u32> Sub<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn sub(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!(i32, i64, rhs.bits, B, A, Signed);
                let result: i32;
                unsafe {
                    core::arch::asm!(
                        "qsub {result}, {lhs}, {rhs}",
                        result = out(reg) result,
                        lhs = in(reg) self.bits,
                        rhs = in(reg) rhs_bits,
                        options(nomem, nostack)
                    );
                }
                Self::from_bits(result)
            }
        }
    };
    ($name:ident, i8, i16, Signed) => {
        impl<const A: u32, const B: u32> Sub<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn sub(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!(i8, i16, rhs.bits, B, A, Signed);
                let difference = (self.bits as i32) - (rhs_bits as i32);
                let result: i32;
                unsafe {
                    core::arch::asm!(
                        "ssat {result}, #8, {difference}",
                        result = out(reg) result,
                        difference = in(reg) difference,
                        options(nomem, nostack)
                    );
                }
                Self::from_bits(result as i8)
            }
        }
    };
    ($name:ident, i16, i32, Signed) => {
        impl<const A: u32, const B: u32> Sub<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn sub(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!(i16, i32, rhs.bits, B, A, Signed);
                let difference = (self.bits as i32) - (rhs_bits as i32);
                let result: i32;
                unsafe {
                    core::arch::asm!(
                        "ssat {result}, #16, {difference}",
                        result = out(reg) result,
                        difference = in(reg) difference,
                        options(nomem, nostack)
                    );
                }
                Self::from_bits(result as i16)
            }
        }
    };
    ($name:ident, $inner:ty, $wide:ty, Signed) => {
        impl<const A: u32, const B: u32> Sub<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn sub(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!($inner, $wide, rhs.bits, B, A, Signed);
                let difference = (self.bits as $wide) - (rhs_bits as $wide);
                Self::from_wide_saturating(difference)
            }
        }
    };
    ($name:ident, u8, u16, Unsigned) => {
        impl_sub_unsigned_branchless!($name, u8, u16);
    };
    ($name:ident, u16, u32, Unsigned) => {
        impl_sub_unsigned_branchless!($name, u16, u32);
    };
    ($name:ident, u32, u64, Unsigned) => {
        impl_sub_unsigned_branchless!($name, u32, u64);
    };
    ($name:ident, $inner:ty, $wide:ty, Unsigned) => {
        impl<const A: u32, const B: u32> Sub<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn sub(self, rhs: $name<B>) -> Self::Output {
                let rhs_bits = arm_convert_raw_expr!($inner, $wide, rhs.bits, B, A, Unsigned);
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
    ($name:ident, i8, i16, Signed) => {
        impl<const A: u32, const B: u32> Mul<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn mul(self, rhs: $name<B>) -> Self::Output {
                let product = (self.bits as i16) * (rhs.bits as i16);
                let shifted = product >> B;
                let result: i32;
                unsafe {
                    core::arch::asm!(
                        "ssat {result}, #8, {value}",
                        result = out(reg) result,
                        value = in(reg) shifted as i32,
                        options(nomem, nostack)
                    );
                }
                Self::from_bits(result as i8)
            }
        }
    };
    ($name:ident, i16, i32, Signed) => {
        impl<const A: u32, const B: u32> Mul<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn mul(self, rhs: $name<B>) -> Self::Output {
                let product = (self.bits as i32) * (rhs.bits as i32);
                let shifted = product >> B;
                let result: i32;
                unsafe {
                    core::arch::asm!(
                        "ssat {result}, #16, {value}",
                        result = out(reg) result,
                        value = in(reg) shifted,
                        options(nomem, nostack)
                    );
                }
                Self::from_bits(result as i16)
            }
        }
    };
    ($name:ident, u8, u16, Unsigned) => {
        impl<const A: u32, const B: u32> Mul<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn mul(self, rhs: $name<B>) -> Self::Output {
                let product = (self.bits as u16) * (rhs.bits as u16);
                let shifted = product >> B;
                // u8*u8 <= 65025 < i32::MAX, so USAT's signed input interpretation is safe.
                let result: u32;
                unsafe {
                    core::arch::asm!(
                        "usat {result}, #8, {value}",
                        result = out(reg) result,
                        value = in(reg) shifted as u32,
                        options(nomem, nostack)
                    );
                }
                Self::from_bits(result as u8)
            }
        }
    };
    // i32/u32 and all 64-bit multiplication remain on the proven wide path.
    ($name:ident, $inner:ty, $wide:ty, $signed:ident) => {
        impl<const A: u32, const B: u32> Mul<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn mul(self, rhs: $name<B>) -> Self::Output {
                let product = (self.bits as $wide) * (rhs.bits as $wide);
                let shifted = product >> B;
                Self::from_wide_saturating(shifted)
            }
        }
    };
}

// Division stays on the portable wide path (zero -> ZERO). The explicit MIN/-1
// guard defines saturation when the signed intermediate itself would overflow.
macro_rules! impl_div {
    ($name:ident, $inner:ty, $wide:ty, Signed) => {
        impl<const A: u32, const B: u32> Div<$name<B>> for $name<A> {
            type Output = $name<A>;
            #[inline]
            fn div(self, rhs: $name<B>) -> Self::Output {
                if rhs.bits == 0 {
                    return Self::ZERO;
                }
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
            fn add_assign(&mut self, rhs: $name<B>) { *self = *self + rhs; }
        }
    };
}
macro_rules! impl_sub_assign {
    ($name:ident) => {
        impl<const A: u32, const B: u32> SubAssign<$name<B>> for $name<A> {
            #[inline]
            fn sub_assign(&mut self, rhs: $name<B>) { *self = *self - rhs; }
        }
    };
}
macro_rules! impl_mul_assign {
    ($name:ident) => {
        impl<const A: u32, const B: u32> MulAssign<$name<B>> for $name<A> {
            #[inline]
            fn mul_assign(&mut self, rhs: $name<B>) { *self = *self * rhs; }
        }
    };
}
macro_rules! impl_div_assign {
    ($name:ident) => {
        impl<const A: u32, const B: u32> DivAssign<$name<B>> for $name<A> {
            #[inline]
            fn div_assign(&mut self, rhs: $name<B>) { *self = *self / rhs; }
        }
    };
}

macro_rules! impl_neg {
    ($name:ident, Signed) => {
        impl<const FRAC: u32> Neg for $name<FRAC> {
            type Output = Self;
            #[inline]
            fn neg(self) -> Self::Output { Self::from_bits(self.bits.saturating_neg()) }
        }
    };
    ($name:ident, Unsigned) => {};
}

macro_rules! impl_from_primitives {
    ($name:ident, $inner:ty, $($prim:ty),+) => {
        $(
            impl<const FRAC: u32> From<$prim> for $name<FRAC> {
                #[inline]
                fn from(value: $prim) -> Self { Self::from_int(value as $inner) }
            }
        )+
    };
}
