//! Заготовка единого `#![no_std]` раннера тестов идентичности `fixed` между x86, QEMU и STM32.
//!
//! Один и тот же код (`run_all`) подключается на всех платформах через реализацию [`TestReporter`]:
//! - на **x86** (`cargo test`): проверка `summary.failed == 0` и эталонного хеша `digest`;
//! - на **QEMU** (`cortex-m-rt` + `semihosting`): вывод результатов и код возврата;
//! - на **STM32** (HIL): вывод через RTT/`defmt` или UART.

#![no_std]

use fixed::{FixedI32, I16F15, I32F16};

/// Потоковый приёмник результатов тестов (зависит от платформы запуска).
pub trait TestReporter {
    fn on_pass(&mut self, name: &'static str, digest: u32);
    fn on_fail(&mut self, name: &'static str, expected: i64, actual: i64);
}

/// Итоговая сводка прогона.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TestSummary {
    pub passed: u32,
    pub failed: u32,
    /// Общий контрольный хеш FNV-1a (32 бита) сырых битов всех проверенных результатов.
    pub digest: u32,
}

/// Минималистичный 32-битный FNV-1a для побитовой сверки x86 / QEMU / STM32.
#[derive(Debug, Clone, Copy)]
pub struct Fnv1a32(u32);

impl Fnv1a32 {
    pub const OFFSET: u32 = 0x811C_9DC5;
    pub const PRIME: u32 = 0x0100_0193;

    #[inline(always)]
    pub const fn new() -> Self {
        Self(Self::OFFSET)
    }

    #[inline(always)]
    pub fn push_i32(&mut self, v: i32) {
        for b in v.to_le_bytes() {
            self.0 ^= b as u32;
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
    }

    #[inline(always)]
    pub const fn finish(self) -> u32 {
        self.0
    }
}

impl Default for Fnv1a32 {
    fn default() -> Self {
        Self::new()
    }
}

/// Запускает базовый набор smoke-проверок идентичности `fixed`.
///
/// Полный набор векторов и раннеры под QEMU / STM32 будут добавлены в отдельной эпохе.
pub fn run_all<R: TestReporter>(reporter: &mut R) -> TestSummary {
    let mut passed = 0_u32;
    let mut failed = 0_u32;
    let mut total = Fnv1a32::new();

    // 1. Луговое деление на ноль
    let mut h = Fnv1a32::new();
    let d0 = I16F15::ONE / I16F15::ZERO;
    h.push_i32(d0.to_bits() as i32);
    total.push_i32(d0.to_bits() as i32);
    if d0 == I16F15::ZERO {
        passed += 1;
        reporter.on_pass("meadow_div_zero", h.finish());
    } else {
        failed += 1;
        reporter.on_fail("meadow_div_zero", 0, d0.to_bits() as i64);
    }

    // 2. Быстрый корень и элементарные функции (sqrt_fast, log2, exp2, powi)
    let mut h2 = Fnv1a32::new();
    let four = I32F16::from_int(4);
    let r_sqrt = four.sqrt_fast();
    let r_log2 = FixedI32::<16>::from_int(8).log2();
    let r_exp2 = FixedI32::<16>::from_int(3).exp2();
    let r_powi = FixedI32::<16>::from_int(2).powi(-1);
    for v in [r_sqrt, r_log2, r_exp2, r_powi] {
        let bits = v.to_bits();
        h2.push_i32(bits);
        total.push_i32(bits);
    }
    let ok = (r_sqrt.to_bits() - I32F16::from_int(2).to_bits()).abs() <= 4
        && (r_log2.to_bits() - I32F16::from_int(3).to_bits()).abs() <= 8
        && (r_exp2.to_bits() - I32F16::from_int(8).to_bits()).abs() <= 16
        && (r_powi.to_bits() - (I32F16::ONE / I32F16::from_int(2)).to_bits()).abs() <= 8;
    if ok {
        passed += 1;
        reporter.on_pass("elementary_smoke", h2.finish());
    } else {
        failed += 1;
        reporter.on_fail("elementary_smoke", 0, r_sqrt.to_bits() as i64);
    }

    TestSummary {
        passed,
        failed,
        digest: total.finish(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NullReporter;

    impl TestReporter for NullReporter {
        fn on_pass(&mut self, _name: &'static str, _digest: u32) {}
        fn on_fail(&mut self, _name: &'static str, _expected: i64, _actual: i64) {}
    }

    #[test]
    fn conformance_stub_passes_on_host() {
        let mut r = NullReporter;
        let summary = run_all(&mut r);
        assert_eq!(summary.failed, 0);
        assert_eq!(summary.passed, 2);
        assert_ne!(summary.digest, 0);
    }
}
