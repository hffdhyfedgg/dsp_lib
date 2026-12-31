//! HIL-раннер `fixed-conformance` для реального STM32 (ARMv7E-M: Cortex-M4F / Cortex-M7).
//!
//! Запускает ровно тот же `#![no_std]`-код [`fixed_conformance::run_and_verify`], что и хост
//! (`cargo test`) и QEMU (`runners/conformance-qemu`), выводит результаты и замеры тактов
//! (`DWT::CYCCNT`) через `defmt-rtt` (`probe-rs`) и сверяет контрольный хеш `summary.digest`
//! с эталонным [`fixed_conformance::EXPECTED_DIGEST`] (0 ULP).

#![no_std]
#![no_main]

use cortex_m::peripheral::{DWT, Peripherals};
use cortex_m_rt::entry;
use defmt_rtt as _;
use fixed_conformance::{EXPECTED_CASES, EXPECTED_DIGEST, TestReporter, run_and_verify};
use panic_probe as _;

struct DefmtReporter {
    start_cyc: u32,
    total_cycles: u64,
}

impl DefmtReporter {
    const fn new() -> Self {
        Self {
            start_cyc: 0,
            total_cycles: 0,
        }
    }
}

impl TestReporter for DefmtReporter {
    fn on_start(&mut self, _name: &'static str) {
        self.start_cyc = DWT::cycle_count();
    }

    fn on_pass(&mut self, name: &'static str, digest: u32) {
        let cycles = DWT::cycle_count().wrapping_sub(self.start_cyc);
        self.total_cycles = self.total_cycles.wrapping_add(u64::from(cycles));
        defmt::info!(
            "[PASS] {=str} digest=0x{=u32:08X} cycles={=u32}",
            name,
            digest,
            cycles
        );
    }

    fn on_fail(&mut self, name: &'static str, expected: i64, actual: i64) {
        let cycles = DWT::cycle_count().wrapping_sub(self.start_cyc);
        self.total_cycles = self.total_cycles.wrapping_add(u64::from(cycles));
        defmt::error!(
            "[FAIL] {=str} expected={=i64} actual={=i64} cycles={=u32}",
            name,
            expected,
            actual,
            cycles
        );
    }
}

fn init_dwt() {
    if let Some(mut cp) = Peripherals::take() {
        cp.DCB.enable_trace();
        #[cfg(feature = "cortex-m7")]
        unsafe {
            // ARMv7-M Architecture Reference Manual: DWT Lock Access Register (LAR).
            // На Cortex-M7 без разблокировки ключом 0xC5AC_CE55 счётчик CYCCNT остаётся в 0.
            const DWT_LAR: *mut u32 = 0xE000_1FB0 as *mut u32;
            core::ptr::write_volatile(DWT_LAR, 0xC5AC_CE55);
        }
        cp.DWT.set_cycle_count(0);
        cp.DWT.enable_cycle_counter();
    }
}

#[entry]
fn main() -> ! {
    init_dwt();

    let backend = if cfg!(feature = "fixed-arm-v7em") {
        "fixed-arm-v7em"
    } else {
        "basic"
    };
    defmt::info!("=== fixed-conformance STM32 HIL (backend={=str}) ===", backend);

    let mut reporter = DefmtReporter::new();
    let summary = run_and_verify(&mut reporter);

    defmt::info!(
        "SUMMARY: passed={=u32}/{=u32} failed={=u32} digest=0x{=u32:08X} expected=0x{=u32:08X} total_cycles={=u64}",
        summary.passed,
        EXPECTED_CASES,
        summary.failed,
        summary.digest,
        EXPECTED_DIGEST,
        reporter.total_cycles
    );

    if summary.failed == 0 && summary.passed == EXPECTED_CASES && summary.digest == EXPECTED_DIGEST
    {
        defmt::info!("=== HIL RESULT: PASS (0 ULP) ===");
    } else {
        defmt::panic!(
            "HIL RESULT: FAIL (failed={=u32}, digest=0x{=u32:08X}, expected=0x{=u32:08X})",
            summary.failed,
            summary.digest,
            EXPECTED_DIGEST
        );
    }

    // Безопасный останов без HardFault при автономном сбросе платы без отладчика.
    loop {
        cortex_m::asm::wfi();
    }
}
