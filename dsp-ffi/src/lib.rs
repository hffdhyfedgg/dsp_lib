//! C-ABI FFI-слой поверх `fixed`, `ring-buf`, `dsp-core` и `detect` (`#![no_std]`, `no_alloc`).
//!
//! Все экспортируемые структуры плоские (`#[repr(C)]`, без `'a`, срезов, `Option`, `Result`
//! и `repr(Rust)`-полей). Вся память принадлежит вызывающей стороне C: Rust память не освобождает.
//! Каждая `extern "C"` функция, принимающая сырые указатели, помечена `unsafe`
//! и использует `#[unsafe(no_mangle)]` (edition 2024).

//! # Пример (вызов C-ABI функции из Rust)
//! ```
//! use dsp_ffi::dsp_i32f16_powi;
//!
//! let two = 2_i32 << 16; // 2.0 в I32F16
//! assert_eq!(dsp_i32f16_powi(two, 3), 8_i32 << 16);
//! ```

#![cfg_attr(not(test), no_std)]
#![warn(missing_docs)]

use core::ptr;
use detect::cfar::{CfarDecision, CFAR_FLAG_ALARM, CFAR_FLAG_WARMING_UP};
use detect::cfar_ffi::CfarDetectorC;
use detect::examples::pipelines::{power_to_db_i32f16, run_envelope_threshold_step};
use dsp_core::{
    IntoState,dot_i16f15_reverse_slices, ApproxEnergy, ConstThreshold, Delay1, Pipeline, SignalGain};
use fixed::{I16F15, I32F16, U32F16, U32F30};
use ring_buf::CBuf2N;

/// Код статуса для функций инициализации C-ABI.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DspStatus {
    /// Успешное выполнение.
    Ok = 0,
    /// Передан нулевой указатель.
    NullPointer = 1,
    /// Указатель не выровнен под требуемый тип.
    Unaligned = 2,
    /// Некорректный размер буфера (не степень двойки, 0 или меньше длины фильтра).
    InvalidSize = 3,
    /// Нарушены численные ограничения параметров (L1-норма, порог `alpha`, размер истории).
    InvalidParams = 4,
}

/// Бит 0 поля `DspCfarDecision::flags`: срабатывание тревоги.
pub const DSP_CFAR_FLAG_ALARM: u16 = CFAR_FLAG_ALARM;
/// Бит 1 поля `DspCfarDecision::flags`: прогрев не завершён.
pub const DSP_CFAR_FLAG_WARMING_UP: u16 = CFAR_FLAG_WARMING_UP;

/// Плоский результат шага CA-CFAR (`sizeof == 8`, `alignof == 4`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DspCfarDecision {
    /// Энергия победившего фильтра (`U32F30`, raw).
    pub energy: u32,
    /// Индекс победившего фильтра.
    pub filter_idx: u16,
    /// Флаги: бит 0 — тревога, бит 1 — прогрев.
    pub flags: u16,
}

impl From<CfarDecision> for DspCfarDecision {
    #[inline]
    fn from(d: CfarDecision) -> Self {
        Self {
            energy: d.energy.to_bits(),
            filter_idx: d.filter_idx,
            flags: d.flags,
        }
    }
}

/// Плоское состояние КИХ-фильтра `I16F15` поверх внешнего `CBuf2N<I16F15>`.
#[repr(C)]
pub struct DspFirI16F15 {
    coeffs_ptr: *const i16,
    coeffs_len: usize,
    state: CBuf2N<I16F15>,
}

/// Плоское состояние конвейера огибающей `Delay1 -> SignalGain -> ApproxEnergy -> ConstThreshold`.
///
/// На горячем шаге собирается zero-cost `Pipeline` на стеке и обновляется `delay_state`
/// (сам `Pipeline`/`Chain`/`Delay1` не помечается `#[repr(C)]`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DspEnvelopeF32 {
    /// Состояние линии задержки `Delay1`.
    pub delay_state: f32,
    /// Коэффициент усиления `SignalGain`.
    pub gain: f32,
    /// Порог `ConstThreshold`.
    pub threshold: f32,
}

/// Плоское состояние CA-CFAR детектора с фиксированной конфигурацией `K=4, L=8, W=2, N=8`.
#[repr(C)]
pub struct DspCfar4x8 {
    inner: CfarDetectorC<4, 8, 2, 8>,
}

// ============================================================================
// FIR (I16F15)
// ============================================================================

/// Инициализирует `DspFirI16F15` поверх памяти, выделенной вызывающей C-стороной.
///
/// # Safety
/// * `out` ненулевой и валиден для записи `DspFirI16F15`.
/// * `coeffs` ненулевой, выровнен под `i16`, валиден для чтения `coeffs_len` элементов
///   и живёт не меньше `out`.
/// * `state_buf` ненулевой, выровнен под `i16`, валиден для записи `state_size` элементов
///   (степень двойки, `>= coeffs_len`) и живёт не меньше `out`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dsp_fir_i16f15_init(
    out: *mut DspFirI16F15,
    coeffs: *const i16,
    coeffs_len: usize,
    state_buf: *mut i16,
    state_size: usize,
) -> DspStatus {
    if out.is_null() || coeffs.is_null() || state_buf.is_null() {
        return DspStatus::NullPointer;
    }
    if !out.is_aligned() || !coeffs.is_aligned() || !state_buf.is_aligned() {
        return DspStatus::Unaligned;
    }
    if coeffs_len == 0 || state_size == 0 || !state_size.is_power_of_two() || state_size < coeffs_len
    {
        return DspStatus::InvalidSize;
    }

    let state = match unsafe { CBuf2N::from_elem(state_buf.cast::<I16F15>(), state_size, &I16F15::ZERO) } {
        Ok(b) => b,
        Err(_) => return DspStatus::InvalidSize,
    };

    unsafe {
        ptr::write(
            out,
            DspFirI16F15 {
                coeffs_ptr: coeffs,
                coeffs_len,
                state,
            },
        );
    }
    DspStatus::Ok
}

/// Выполняет один шаг КИХ-фильтра `I16F15` и возвращает отсчёт в raw-формате Q15.
///
/// # Safety
/// * `fir` должен указывать на валидный инициализированный экземпляр `DspFirI16F15`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dsp_fir_i16f15_step(fir: *mut DspFirI16F15, sample_raw: i16) -> i16 {
    let fir = unsafe { &mut *fir };
    fir.state.push(I16F15::from_bits(sample_raw));
    let (older, newer) = fir.state.as_slices();
    let coeffs = unsafe { core::slice::from_raw_parts(fir.coeffs_ptr.cast::<I16F15>(), fir.coeffs_len) };
    dot_i16f15_reverse_slices(older, newer, coeffs).to_bits()
}

/// Сбрасывает состояние линии задержки КИХ-фильтра нулями.
///
/// # Safety
/// * `fir` должен указывать на валидный инициализированный экземпляр `DspFirI16F15`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dsp_fir_i16f15_reset(fir: *mut DspFirI16F15) {
    let fir = unsafe { &mut *fir };
    fir.state.clear_with(&I16F15::ZERO);
}

// ============================================================================
// Envelope pipeline (f32)
// ============================================================================

/// Инициализирует плоский конвейер огибающей `DspEnvelopeF32`.
///
/// # Safety
/// * `out` ненулевой, выровнен и валиден для записи `DspEnvelopeF32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dsp_envelope_f32_init(
    out: *mut DspEnvelopeF32,
    gain: f32,
    threshold: f32,
) -> DspStatus {
    if out.is_null() {
        return DspStatus::NullPointer;
    }
    if !out.is_aligned() {
        return DspStatus::Unaligned;
    }
    unsafe {
        ptr::write(
            out,
            DspEnvelopeF32 {
                delay_state: 0.0_f32,
                gain,
                threshold,
            },
        );
    }
    DspStatus::Ok
}

/// Выполняет один шаг конвейера `Delay1 -> SignalGain -> ApproxEnergy -> ConstThreshold`.
///
/// # Safety
/// * `env` должен указывать на валидный инициализированный экземпляр `DspEnvelopeF32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dsp_envelope_f32_step(env: *mut DspEnvelopeF32, sample: f32) -> bool {
    let env = unsafe { &mut *env };
    let mut pipe = Pipeline::new(Delay1::new(env.delay_state))
        .then(SignalGain::new(env.gain))
        .then(ApproxEnergy)
        .then(ConstThreshold::new(env.threshold));
    let triggered = run_envelope_threshold_step(&mut pipe, sample);
    let (((delay_state, ()), ()), ()) = pipe.into_state();
    env.delay_state = delay_state;
    triggered
}

/// Сбрасывает состояние задержки конвейера огибающей в `0.0`.
///
/// # Safety
/// * `env` должен указывать на валидный инициализированный экземпляр `DspEnvelopeF32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dsp_envelope_f32_reset(env: *mut DspEnvelopeF32) {
    let env = unsafe { &mut *env };
    env.delay_state = 0.0_f32;
}

// ============================================================================
// CA-CFAR detector (K=4, L=8, W=2, N=8)
// ============================================================================

/// Инициализирует `DspCfar4x8` поверх внешних буферов вызывающей C-стороны.
///
/// # Safety
/// * `out` ненулевой, выровнен и валиден для записи `DspCfar4x8`.
/// * `coeffs` ненулевой, выровнен под `i16`, валиден для чтения `coeffs_len` (`>= 32`) элементов.
/// * `signal_buf` ненулевой, выровнен под `i16`, валиден для записи `signal_size` (степень двойки, `>= 8`).
/// * `history_buf` ненулевой, выровнен под `u32`, валиден для записи `history_size` (степень двойки, `>= 16`).
/// * Области памяти не пересекаются и живут не меньше `out`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dsp_cfar_4x8_init(
    out: *mut DspCfar4x8,
    coeffs: *const i16,
    coeffs_len: usize,
    signal_buf: *mut i16,
    signal_size: usize,
    history_buf: *mut u32,
    history_size: usize,
    alpha_raw: u32,
) -> DspStatus {
    if out.is_null() || coeffs.is_null() || signal_buf.is_null() || history_buf.is_null() {
        return DspStatus::NullPointer;
    }
    if !out.is_aligned() || !coeffs.is_aligned() || !signal_buf.is_aligned() || !history_buf.is_aligned() {
        return DspStatus::Unaligned;
    }

    let det = unsafe {
        CfarDetectorC::<4, 8, 2, 8>::from_raw_parts(
            coeffs.cast::<I16F15>(),
            coeffs_len,
            signal_buf.cast::<I16F15>(),
            signal_size,
            history_buf.cast::<U32F30>(),
            history_size,
            U32F16::from_bits(alpha_raw),
        )
    };

    match det {
        Ok(inner) => {
            unsafe { ptr::write(out, DspCfar4x8 { inner }) };
            DspStatus::Ok
        }
        Err(_) => DspStatus::InvalidParams,
    }
}

/// Выполняет один шаг CA-CFAR детектора и возвращает `DspCfarDecision`.
///
/// # Safety
/// * `det` должен указывать на валидный инициализированный экземпляр `DspCfar4x8`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dsp_cfar_4x8_step(det: *mut DspCfar4x8, sample_raw: i16) -> DspCfarDecision {
    let det = unsafe { &mut *det };
    det.inner.step_sample(I16F15::from_bits(sample_raw)).into()
}

/// Сбрасывает состояние CA-CFAR детектора без освобождения внешней памяти.
///
/// # Safety
/// * `det` должен указывать на валидный инициализированный экземпляр `DspCfar4x8`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dsp_cfar_4x8_reset(det: *mut DspCfar4x8) {
    let det = unsafe { &mut *det };
    det.inner.reset();
}

/// Возвращает текущую скользящую сумму шумового окна (грейд 30).
///
/// # Safety
/// * `det` должен указывать на валидный инициализированный экземпляр `DspCfar4x8`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dsp_cfar_4x8_noise_sum(det: *const DspCfar4x8) -> u64 {
    let det = unsafe { &*det };
    det.inner.noise_sum()
}

// ============================================================================
// Fixed-point elementary math (I32F16, pure value functions)
// ============================================================================

/// Быстрый квадратный корень `sqrt_fast` для `I32F16` (raw).
#[unsafe(no_mangle)]
pub extern "C" fn dsp_i32f16_sqrt_fast(x_raw: i32) -> i32 {
    I32F16::from_bits(x_raw).sqrt_fast().to_bits()
}

/// Двоичный логарифм `log2` для `I32F16` (raw).
#[unsafe(no_mangle)]
pub extern "C" fn dsp_i32f16_log2(x_raw: i32) -> i32 {
    I32F16::from_bits(x_raw).log2().to_bits()
}

/// Двоичная экспонента `exp2` для `I32F16` (raw).
#[unsafe(no_mangle)]
pub extern "C" fn dsp_i32f16_exp2(x_raw: i32) -> i32 {
    I32F16::from_bits(x_raw).exp2().to_bits()
}

/// Возведение `I32F16` в целую степень `exp`.
#[unsafe(no_mangle)]
pub extern "C" fn dsp_i32f16_powi(base_raw: i32, exp: i32) -> i32 {
    I32F16::from_bits(base_raw).powi(exp).to_bits()
}

/// Перевод мощности `I32F16` в децибелы (`10 * log10(power)`).
#[unsafe(no_mangle)]
pub extern "C" fn dsp_i32f16_power_to_db(power_raw: i32) -> i32 {
    power_to_db_i32f16(I32F16::from_bits(power_raw)).to_bits()
}

#[cfg(all(not(test), any(target_os = "none", feature = "panic-handler")))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{align_of, offset_of, size_of};

    #[test]
    fn abi_layout_invariants() {
        assert_eq!(size_of::<DspCfarDecision>(), 8);
        assert_eq!(align_of::<DspCfarDecision>(), 4);
        assert_eq!(offset_of!(DspCfarDecision, energy), 0);
        assert_eq!(offset_of!(DspCfarDecision, filter_idx), 4);
        assert_eq!(offset_of!(DspCfarDecision, flags), 6);

        assert_eq!(size_of::<DspEnvelopeF32>(), 12);
        assert_eq!(align_of::<DspEnvelopeF32>(), 4);

        assert_eq!(size_of::<CBuf2N<I16F15>>(), size_of::<*mut ()>() + 2 * size_of::<usize>());

        assert_eq!(offset_of!(DspFirI16F15, coeffs_ptr), 0);
        assert_eq!(offset_of!(DspFirI16F15, coeffs_len), size_of::<*const i16>());
        assert_eq!(offset_of!(DspFirI16F15, state), size_of::<*const i16>() + size_of::<usize>());
        assert_eq!(size_of::<DspFirI16F15>(), 2 * size_of::<*const ()>() + 3 * size_of::<usize>());
        assert_eq!(align_of::<DspFirI16F15>(), align_of::<usize>());

        assert_eq!(size_of::<DspCfar4x8>(), size_of::<CfarDetectorC<4, 8, 2, 8>>());
        assert_eq!(align_of::<DspCfar4x8>(), align_of::<CfarDetectorC<4, 8, 2, 8>>());
    }

    #[test]
    fn ffi_fir_and_cfar_smoke() {
        let coeffs = [16384_i16, 0, 0, 0];
        let mut state = [0_i16; 4];
        let mut fir = core::mem::MaybeUninit::<DspFirI16F15>::uninit();
        let st = unsafe { dsp_fir_i16f15_init(fir.as_mut_ptr(), coeffs.as_ptr(), 4, state.as_mut_ptr(), 4) };
        assert_eq!(st, DspStatus::Ok);
        let fir = fir.as_mut_ptr();
        let y = unsafe { dsp_fir_i16f15_step(fir, 16384) };
        assert_eq!(y, 8192);
        unsafe { dsp_fir_i16f15_reset(fir) };
        assert_eq!(unsafe { dsp_fir_i16f15_step(fir, 0) }, 0);
    }
}
