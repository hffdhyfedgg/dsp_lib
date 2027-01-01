//! Единый `#![no_std]` набор тестов побитовой идентичности `fixed` для x86, QEMU и STM32.
//!
//! Один и тот же код ([`run_all`] / [`run_and_verify`]) исполняется на всех платформах
//! через реализацию [`TestReporter`]:
//! - на **x86** (`cargo test`, бэкенд `basic`): эталонный прогон, проверка всех контрактов и [`EXPECTED_DIGEST`];
//! - в **QEMU** (отдельный крейт `runners/conformance-qemu` на `cortex-m-rt` + `cortex-m-semihosting`):
//!   прогон бэкенда `fixed-arm-v7em` (и контрольно `basic`) и сверка с [`EXPECTED_DIGEST`] (0 ULP);
//! - на **STM32** (HIL, Эпоха 6): вывод через RTT/`defmt` или UART и сверка с [`EXPECTED_DIGEST`].

#![no_std]
#![warn(missing_docs)]

pub mod suites;

/// Потоковый приёмник результатов тестов (зависит от платформы запуска).
pub trait TestReporter {
    /// Вызывается непосредственно перед началом вычислений кейса (например, для сброса `DWT::CYCCNT`).
    #[inline]
    fn on_start(&mut self, _name: &'static str) {}
    /// Вызывается при успешном прохождении набора с его локальным хешем `digest`.
    fn on_pass(&mut self, name: &'static str, digest: u32);
    /// Вызывается при провале набора (или расхождении общего хеша `EXPECTED_DIGEST`).
    fn on_fail(&mut self, name: &'static str, expected: i64, actual: i64);
}

/// Итоговая сводка прогона всех сьютов.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TestSummary {
    /// Число пройденных тестовых кейсов.
    pub passed: u32,
    /// Число проваленных тестовых кейсов.
    pub failed: u32,
    /// Общий контрольный хеш FNV-1a (32 бита) сырых битов всех проверенных результатов.
    pub digest: u32,
}

/// Эталонный 32-битный хеш FNV-1a полного прогона [`run_all`] на эталонном бэкенде `basic` (x86).
///
/// Любое отклонение в 1 бит (1 ULP) на ARMv7E-M (`fixed-arm-v7em`) меняет `summary.digest`
/// и фиксируется функцией [`run_and_verify`] как провал `"digest_mismatch"`.
pub const EXPECTED_DIGEST: u32 = 0x8273_0F08;

/// Общее число тестовых кейсов в [`run_all`].
pub const EXPECTED_CASES: u32 = 18;

/// Минималистичный 32-битный FNV-1a для побитовой сверки x86 / QEMU / STM32.
#[derive(Debug, Clone, Copy)]
pub struct Fnv1a32(u32);

impl Fnv1a32 {
    /// Начальное смещение FNV-1a 32-bit.
    pub const OFFSET: u32 = 0x811C_9DC5;
    /// Простое число FNV-1a 32-bit.
    pub const PRIME: u32 = 0x0100_0193;

    #[inline(always)]
    /// Создаёт новый хешер с начальным значением [`Self::OFFSET`].
    pub const fn new() -> Self {
        Self(Self::OFFSET)
    }

    #[inline(always)]
    fn push_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u32::from(b);
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
    }

    #[inline(always)]
    /// Добавляет булево значение в дайджест.
    pub fn push_bool(&mut self, v: bool) {
        self.push_u8(u8::from(v));
    }

    #[inline(always)]
    /// Добавляет `u8` в дайджест.
    pub fn push_u8(&mut self, v: u8) {
        self.push_bytes(&[v]);
    }

    #[inline(always)]
    /// Добавляет `i8` в дайджест.
    pub fn push_i8(&mut self, v: i8) {
        self.push_bytes(&v.to_le_bytes());
    }

    #[inline(always)]
    /// Добавляет `u16` (little-endian) в дайджест.
    pub fn push_u16(&mut self, v: u16) {
        self.push_bytes(&v.to_le_bytes());
    }

    #[inline(always)]
    /// Добавляет `i16` (little-endian) в дайджест.
    pub fn push_i16(&mut self, v: i16) {
        self.push_bytes(&v.to_le_bytes());
    }

    #[inline(always)]
    /// Добавляет `u32` (little-endian) в дайджест.
    pub fn push_u32(&mut self, v: u32) {
        self.push_bytes(&v.to_le_bytes());
    }

    #[inline(always)]
    /// Добавляет `i32` (little-endian) в дайджест.
    pub fn push_i32(&mut self, v: i32) {
        self.push_bytes(&v.to_le_bytes());
    }

    #[inline(always)]
    /// Добавляет `u64` (little-endian) в дайджест.
    pub fn push_u64(&mut self, v: u64) {
        self.push_bytes(&v.to_le_bytes());
    }

    #[inline(always)]
    /// Добавляет `i64` (little-endian) в дайджест.
    pub fn push_i64(&mut self, v: i64) {
        self.push_bytes(&v.to_le_bytes());
    }

    #[inline(always)]
    /// Возвращает итоговый 32-битный FNV-1a дайджест.
    pub const fn finish(self) -> u32 {
        self.0
    }
}

impl Default for Fnv1a32 {
    fn default() -> Self {
        Self::new()
    }
}

/// Внутренний контекст прогона сьютов, накапливающий счётчики и общий хеш.
pub struct SuiteContext<'a, R: TestReporter> {
    reporter: &'a mut R,
    passed: u32,
    failed: u32,
    total: Fnv1a32,
}

impl<'a, R: TestReporter> SuiteContext<'a, R> {
    fn new(reporter: &'a mut R) -> Self {
        Self {
            reporter,
            passed: 0,
            failed: 0,
            total: Fnv1a32::new(),
        }
    }

    /// Уведомляет [`TestReporter`] о старте вычислений кейса (для точного замера тактов).
    #[inline]
    pub fn start_case(&mut self, name: &'static str) {
        self.reporter.on_start(name);
    }

    /// Фиксирует завершение одного кейса: подмешивает его `case_digest` в общий хеш
    /// и уведомляет [`TestReporter`].
    pub fn finish_case(&mut self, name: &'static str, ok: bool, case_digest: u32) {
        self.total.push_u32(case_digest);
        if ok {
            self.passed += 1;
            self.reporter.on_pass(name, case_digest);
        } else {
            self.failed += 1;
            self.reporter.on_fail(name, 1, 0);
        }
    }

    fn into_summary(self) -> TestSummary {
        TestSummary {
            passed: self.passed,
            failed: self.failed,
            digest: self.total.finish(),
        }
    }
}

/// Запускает полный набор векторов `fixed-conformance` (арифметика, MAC, элементарные функции,
/// преобразования, `algebras`).
pub fn run_all<R: TestReporter>(reporter: &mut R) -> TestSummary {
    let mut ctx = SuiteContext::new(reporter);
    suites::arith::run(&mut ctx);
    suites::mac::run(&mut ctx);
    suites::elementary::run(&mut ctx);
    suites::conversions::run(&mut ctx);
    suites::algebras::run(&mut ctx);
    ctx.into_summary()
}

/// Запускает [`run_all`] и дополнительно сверяет итоговый `digest` с эталонным [`EXPECTED_DIGEST`].
///
/// Возвращает `TestSummary`, где при несовпадении `digest` инкрементируется `failed`
/// и вызывается `reporter.on_fail("digest_mismatch", EXPECTED_DIGEST, summary.digest)`.
pub fn run_and_verify<R: TestReporter>(reporter: &mut R) -> TestSummary {
    let mut summary = run_all(reporter);
    if summary.digest != EXPECTED_DIGEST {
        summary.failed += 1;
        reporter.on_fail(
            "digest_mismatch",
            i64::from(EXPECTED_DIGEST),
            i64::from(summary.digest),
        );
    }
    summary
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
    fn conformance_suite_passes_on_host() {
        let mut r = NullReporter;
        let summary = run_and_verify(&mut r);
        assert_eq!(summary.failed, 0);
        assert_eq!(summary.passed, EXPECTED_CASES);
        assert_eq!(summary.digest, EXPECTED_DIGEST);
    }
}
