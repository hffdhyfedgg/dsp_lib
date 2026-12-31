#![allow(dead_code)]
//! Аппаратно-ускоренный бэкенд ARMv7E-M (Cortex-M4/M7: `CLZ`, `SMMUL`, `SMMLA`, `SSAT`, `USAT`, `QADD`, `QSUB`).
//!
//! Гарантирует 0 ULP расхождения с эталоном `backend::basic`.

use core::arch::asm;

/// Число ведущих нулей через инструкцию `CLZ` (1 такт).
#[inline(always)]
pub fn clz_u32(x: u32) -> u32 {
    let out: u32;
    // SAFETY: чистая регистровая инструкция ARMv7-M без побочных эффектов памяти.
    unsafe {
        asm!(
            "clz {out}, {x}",
            out = lateout(reg) out,
            x = in(reg) x,
            options(nomem, nostack, pure)
        );
    }
    out
}

/// Старшие 32 бита знакового произведения `(a * b) >> 32` через `SMMUL` (1–2 такта).
#[inline(always)]
pub fn mul_hi_i32(a: i32, b: i32) -> i32 {
    let out: i32;
    // SAFETY: чистая регистровая инструкция ARMv7E-M (SMMUL) без доступа к памяти.
    unsafe {
        asm!(
            "smmul {out}, {a}, {b}",
            out = lateout(reg) out,
            a = in(reg) a,
            b = in(reg) b,
            options(nomem, nostack, pure)
        );
    }
    out
}

/// Старшие 32 бита `acc + (a * b) >> 32` через `SMMLA` (1–2 такта).
#[inline(always)]
pub fn mla_hi_i32(acc: i32, a: i32, b: i32) -> i32 {
    let out: i32;
    // SAFETY: чистая регистровая инструкция ARMv7E-M (SMMLA) без доступа к памяти.
    unsafe {
        asm!(
            "smmla {out}, {a}, {b}, {acc}",
            out = lateout(reg) out,
            a = in(reg) a,
            b = in(reg) b,
            acc = in(reg) acc,
            options(nomem, nostack, pure)
        );
    }
    out
}

/// Знаковое насыщение в диапазон `[-2^(BITS-1), 2^(BITS-1)-1]` через `SSAT`.
#[inline(always)]
pub fn ssat_i32<const BITS: u32>(x: i32) -> i32 {
    const {
        assert!(BITS >= 1 && BITS <= 32);
    }
    if BITS == 32 {
        return x;
    }
    let out: i32;
    // SAFETY: `BITS` проверен на этапе компиляции в допустимом для `SSAT` диапазоне `1..=31`.
    unsafe {
        asm!(
            "ssat {out}, #{bits}, {x}",
            out = lateout(reg) out,
            bits = const BITS,
            x = in(reg) x,
            options(nomem, nostack)
        );
    }
    out
}

/// Беззнаковое насыщение в диапазон `[0, 2^BITS - 1]` через `USAT`.
#[inline(always)]
pub fn usat_u32<const BITS: u32>(x: i32) -> u32 {
    const {
        assert!(BITS >= 1 && BITS <= 31);
    }
    let out: u32;
    // SAFETY: `BITS` проверен на этапе компиляции в диапазоне `1..=31`.
    unsafe {
        asm!(
            "usat {out}, #{bits}, {x}",
            out = lateout(reg) out,
            bits = const BITS,
            x = in(reg) x,
            options(nomem, nostack)
        );
    }
    out
}

/// Насыщающее сложение `i32` через `QADD` (1 такт).
#[inline(always)]
pub fn qadd_i32(a: i32, b: i32) -> i32 {
    let out: i32;
    // SAFETY: чистая регистровая инструкция ARMv7E-M (QADD); флаг Q не читается.
    unsafe {
        asm!(
            "qadd {out}, {a}, {b}",
            out = lateout(reg) out,
            a = in(reg) a,
            b = in(reg) b,
            options(nomem, nostack)
        );
    }
    out
}

/// Насыщающее вычитание `i32` через `QSUB` (1 такт).
#[inline(always)]
pub fn qsub_i32(a: i32, b: i32) -> i32 {
    let out: i32;
    // SAFETY: чистая регистровая инструкция ARMv7E-M (QSUB); флаг Q не читается.
    unsafe {
        asm!(
            "qsub {out}, {a}, {b}",
            out = lateout(reg) out,
            a = in(reg) a,
            b = in(reg) b,
            options(nomem, nostack)
        );
    }
    out
}
