//! QEMU-раннер `fixed-conformance` под Cortex-M4F (`thumbv7em-none-eabihf` / `thumbv7em-none-eabi`).
//!
//! Запускает ровно тот же `#![no_std]`-код [`fixed_conformance::run_and_verify`], что и хостовой
//! `cargo test`, и сверяет контрольный хеш `summary.digest` с эталонным
//! [`fixed_conformance::EXPECTED_DIGEST`] (0 ULP между x86 `basic` и ARMv7E-M `fixed-arm-v7em`).

#![no_std]
#![no_main]

use cortex_m_rt::entry;
use cortex_m_semihosting::{debug, hprintln};
use fixed_conformance::{EXPECTED_CASES, EXPECTED_DIGEST, TestReporter, run_and_verify};
use panic_halt as _;

struct SemihostingReporter;

impl TestReporter for SemihostingReporter {
    fn on_pass(&mut self, name: &'static str, digest: u32) {
        let _ = hprintln!("[PASS] {:<24} digest=0x{:08X}", name, digest);
    }

    fn on_fail(&mut self, name: &'static str, expected: i64, actual: i64) {
        let _ = hprintln!(
            "[FAIL] {:<24} expected={} actual={}",
            name,
            expected,
            actual
        );
    }
}

#[entry]
fn main() -> ! {
    let backend = if cfg!(feature = "fixed-arm-v7em") {
        "fixed-arm-v7em"
    } else {
        "basic"
    };
    let _ = hprintln!(
        "=== fixed-conformance QEMU Cortex-M4F (backend={}) ===",
        backend
    );

    let mut reporter = SemihostingReporter;
    let summary = run_and_verify(&mut reporter);

    let _ = hprintln!(
        "SUMMARY: passed={}/{} failed={} digest=0x{:08X} expected=0x{:08X}",
        summary.passed,
        EXPECTED_CASES,
        summary.failed,
        summary.digest,
        EXPECTED_DIGEST
    );

    if summary.failed == 0 && summary.passed == EXPECTED_CASES && summary.digest == EXPECTED_DIGEST
    {
        debug::exit(debug::EXIT_SUCCESS);
    } else {
        debug::exit(debug::EXIT_FAILURE);
    }

    loop {
        cortex_m::asm::nop();
    }
}
