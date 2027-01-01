//! Измерительный `no_std` staticlib-крейт (`T-04`, `A-16`) для снятия дизассемблера
//! и размеров секций `.text`/`.rodata` на целях `thumbv7em-none-eabi` и `thumbv7em-none-eabihf`.
//!
//! Экспортирует плоские C-ABI-обёртки для кольцевых буферов, MAC-ядра, скользящей суммы,
//! банка фильтров, [`CfarDetectorC`] и элементарных функций `fixed` (`sqrt_fast`, `log2`, `exp2`).
//! Все обёртки без паник, `unwrap`, `assert` и форматирования.

#![no_std]
#![warn(missing_docs)]

use detect::{CfarDecision, CfarDetectorC};
use dsp_core::{
    dot_i16_reverse_slices, max_reduce_op, FilterBankStage, SlidingSum, MAX_REDUCE_IDENTITY,
};
use fixed::{Square, I16F15, I32F16};
use ring_buf::CBuf2N;

/// # Safety
/// `buf` должен быть ненулевым, выровненным и указывать на инициализированный `CBuf2N<i16>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn probe_ring_push(buf: *mut CBuf2N<i16>, value: i16) {
    let buf = unsafe { &mut *buf };
    buf.push(value);
}

/// # Safety
/// `buf` должен быть ненулевым, выровненным и указывать на инициализированный `CBuf2N<i16>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn probe_ring_get(buf: *const CBuf2N<i16>, lag: isize) -> i16 {
    let buf = unsafe { &*buf };
    *buf.get(lag)
}

/// # Safety
/// - `buf` должен быть ненулевым, выровненным и указывать на инициализированный `CBuf2N<i16>`.
/// - `filter` должен быть валиден для чтения `filter_len` элементов `i16`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn probe_dot_i16_reverse(
    buf: *const CBuf2N<i16>,
    filter: *const i16,
    filter_len: usize,
    shift: u32,
) -> i16 {
    let buf = unsafe { &*buf };
    let filter = unsafe { core::slice::from_raw_parts(filter, filter_len) };
    let (older, newer) = buf.as_slices();
    dot_i16_reverse_slices(older, newer, filter, shift)
}

/// # Safety
/// `sum` должен быть ненулевым, выровненным и указывать на инициализированный `SlidingSum`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn probe_sliding_update(
    sum: *mut SlidingSum,
    incoming: u64,
    outgoing: u64,
) -> u64 {
    let sum = unsafe { &mut *sum };
    sum.update(core::num::Wrapping(incoming), core::num::Wrapping(outgoing)).0
}

/// # Safety
/// `bank` должен быть ненулевым, выровненным и указывать на инициализированный `FilterBankStage<I16F15, &'static [I16F15], CBuf2N<I16F15>, 4, 8>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn probe_filter_bank_fold_i16f15(
    bank: *mut FilterBankStage<I16F15, &'static [I16F15], CBuf2N<I16F15>, 4, 8>,
    sample_raw: i16,
) -> u32 {
    let bank = unsafe { &mut *bank };
    let (_, best_energy) =
        bank.fold_outputs_i16f15(I16F15::from_bits(sample_raw), MAX_REDUCE_IDENTITY, |acc, k, y| {
            max_reduce_op(acc, (k, y.square()))
        });
    best_energy.to_bits()
}

/// # Safety
/// `det` должен быть ненулевым, выровненным и указывать на инициализированный `CfarDetectorC<4, 8, 2, 8>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn probe_cfar_step(
    det: *mut CfarDetectorC<4, 8, 2, 8>,
    sample_raw: i16,
) -> CfarDecision {
    let det = unsafe { &mut *det };
    det.step_sample(I16F15::from_bits(sample_raw))
}

#[unsafe(no_mangle)]
/// Измерительная точка `I32F16::sqrt_fast`.
pub extern "C" fn probe_fixed_sqrt_fast(x_raw: i32) -> i32 {
    I32F16::from_bits(x_raw).sqrt_fast().to_bits()
}

#[unsafe(no_mangle)]
/// Измерительная точка `I32F16::log2`.
pub extern "C" fn probe_fixed_log2(x_raw: i32) -> i32 {
    I32F16::from_bits(x_raw).log2().to_bits()
}

#[unsafe(no_mangle)]
/// Измерительная точка `I32F16::exp2`.
pub extern "C" fn probe_fixed_exp2(x_raw: i32) -> i32 {
    I32F16::from_bits(x_raw).exp2().to_bits()
}

#[cfg(all(not(test), any(target_os = "none", feature = "panic-handler")))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
