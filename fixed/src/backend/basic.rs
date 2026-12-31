#![allow(dead_code)]
//! Переносимый эталонный бэкенд (x86 / любая цель без `fixed-arm-v7em`).

/// Число ведущих нулей в 32-битном числе (`CLZ`).
#[inline(always)]
pub const fn clz_u32(x: u32) -> u32 {
    x.leading_zeros()
}

/// Старшие 32 бита знакового произведения `(a * b) >> 32` (эквивалент `SMMUL`).
#[inline(always)]
pub const fn mul_hi_i32(a: i32, b: i32) -> i32 {
    (((a as i64) * (b as i64)) >> 32) as i32
}

/// Старшие 32 бита `acc + (a * b) >> 32` (эквивалент `SMMLA`).
#[inline(always)]
pub const fn mla_hi_i32(acc: i32, a: i32, b: i32) -> i32 {
    let prod_hi = (((a as i64) * (b as i64)) >> 32) as i32;
    acc.wrapping_add(prod_hi)
}

/// Знаковое насыщение в диапазон `[-2^(BITS-1), 2^(BITS-1)-1]` (эквивалент `SSAT`).
#[inline(always)]
pub const fn ssat_i32<const BITS: u32>(x: i32) -> i32 {
    const {
        assert!(BITS >= 1 && BITS <= 32);
    }
    if BITS == 32 {
        return x;
    }
    let max = (1_i32 << (BITS - 1)) - 1;
    let min = -(1_i32 << (BITS - 1));
    if x > max {
        max
    } else if x < min {
        min
    } else {
        x
    }
}

/// Беззнаковое насыщение в диапазон `[0, 2^BITS - 1]` (эквивалент `USAT`).
#[inline(always)]
pub const fn usat_u32<const BITS: u32>(x: i32) -> u32 {
    const {
        assert!(BITS >= 1 && BITS <= 31);
    }
    let max = (1_i32 << BITS) - 1;
    if x <= 0 {
        0
    } else if x > max {
        max as u32
    } else {
        x as u32
    }
}

/// Насыщающее сложение `i32` (эквивалент `QADD`).
#[inline(always)]
pub const fn qadd_i32(a: i32, b: i32) -> i32 {
    a.saturating_add(b)
}

/// Насыщающее вычитание `i32` (эквивалент `QSUB`).
#[inline(always)]
pub const fn qsub_i32(a: i32, b: i32) -> i32 {
    a.saturating_sub(b)
}
