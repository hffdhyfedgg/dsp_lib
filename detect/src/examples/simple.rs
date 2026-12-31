//! Примеры цифровой обработки сигналов (ЦОС) с использованием `ring-buf`, `dsp-core` и `fixed`.

#![allow(dead_code)]

use core::num::NonZeroUsize;
use dsp_core::CapVec;
use fixed::{FixedBitConversion, FixedI32, I16F15};
use ring_buf::CBuf2N;

// =============================================================================
// 1. Экспоненциальная фильтрация
// =============================================================================

/// Экспоненциальный фильтр: `y[n] = alpha * x[n] + (1 - alpha) * y[n-1]`.
pub fn exp_filter(
    input: &CBuf2N<I16F15>,
    output: &mut CBuf2N<I16F15>,
    alpha: I16F15,
    initial_state: I16F15,
) {
    let one_minus_alpha = I16F15::ONE - alpha;
    let mut state = initial_state;

    for &x in input.iter().rev() {
        state = alpha * x + one_minus_alpha * state;
        output.push(state);
    }
}

// =============================================================================
// 2. Фильтрация нескольких сигналов (FIR)
// =============================================================================

/// Применяет КИХ (FIR) фильтр к стеку сигналов.
pub fn filter_stack(
    inputs: &[CBuf2N<I16F15>],
    coeffs: &CapVec<I16F15>,
    outputs: &mut [CBuf2N<I16F15>],
) {
    assert_eq!(inputs.len(), outputs.len());

    for (inp, out) in inputs.iter().zip(outputs.iter_mut()) {
        let mut y = I16F15::ZERO;
        for (&x, &h) in inp.iter().zip(coeffs.iter()) {
            y = y + h * x;
        }
        out.push(y);
    }
}

// =============================================================================
// 3. Скользящее среднее (по окну `NonZeroUsize` через `i64`-аккумулятор)
// =============================================================================

/// Скользящее среднее по ненулевому окну `window_size`.
pub fn moving_average_fixed_window(
    input: &mut CBuf2N<I16F15>,
    output: &mut CBuf2N<I16F15>,
    window_size: NonZeroUsize,
    new_sample: I16F15,
) {
    input.push(new_sample);
    let n = window_size.get().min(input.size());
    let mut acc: i64 = 0;
    let mut i = 0usize;
    while i < n {
        acc += i64::from(input[i as isize].to_bits());
        i += 1;
    }
    let avg_bits = (acc / (n as i64)).clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16;
    let avg = I16F15::from_bits(avg_bits);
    output.push(avg);
}

// =============================================================================
// 4. Скалярное произведение и проекции
// =============================================================================

/// Вычисляет скалярное произведение базисной функции и сигнала в заданном диапазоне.
pub fn dot_product(
    signal: &CBuf2N<FixedI32<16>>,
    basis: &CapVec<FixedI32<16>>,
    start_index: isize,
    use_natural_wrap: bool,
) -> FixedI32<16> {
    let mut sum = FixedI32::<16>::ZERO;
    let size = isize::try_from(signal.size()).unwrap_or(isize::MAX);

    for (k, &b) in basis.iter().enumerate() {
        let k_isize = isize::try_from(k).unwrap_or(isize::MAX);
        let idx = start_index.saturating_add(k_isize);

        let x = if use_natural_wrap || (0..size).contains(&idx) {
            signal[idx]
        } else {
            FixedI32::<16>::ZERO
        };

        sum = sum + b * x;
    }

    sum
}

/// Вычисляет проекции сигнала на K базисных функций.
pub fn compute_projections(
    signal: &CBuf2N<FixedI32<16>>,
    basis_functions: &[CapVec<FixedI32<16>>],
    start_index: isize,
    use_natural_wrap: bool,
    output: &mut CapVec<FixedI32<16>>,
) {
    output.clear();
    for basis in basis_functions {
        let proj = dot_product(signal, basis, start_index, use_natural_wrap);
        let _ = output.try_push(proj);
    }
}

/// Пример явного расширения/сужения форматов через `up()`/`down()` (`N-06`).
pub fn widen_and_narrow_sample(x: I16F15) -> I16F15 {
    let wide: FixedI32<15> = x.up();
    wide.down()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::MaybeUninit;

    fn make_cbuf<T, const N: usize>(storage: &mut [MaybeUninit<T>; N]) -> CBuf2N<T> {
        let ptr = storage.as_mut_ptr().cast::<T>();
        unsafe { CBuf2N::from_raw_uninit(ptr, N).unwrap() }
    }

    #[test]
    fn test_exp_filter() {
        let mut in_storage = [MaybeUninit::<I16F15>::uninit(); 8];
        let mut out_storage = [MaybeUninit::<I16F15>::uninit(); 8];

        let mut input = make_cbuf(&mut in_storage);
        let mut output = make_cbuf(&mut out_storage);

        for _ in 0..8 {
            input.push(I16F15::ONE);
        }

        let alpha = I16F15::from_bits(16384); // 0.5
        exp_filter(&input, &mut output, alpha, I16F15::ZERO);

        assert_eq!(output.size(), 8);
        assert!(output[0] > I16F15::ZERO);
    }

    #[test]
    fn test_fir_filter_stack() {
        let mut storage1 = [MaybeUninit::<I16F15>::uninit(); 4];
        let mut storage2 = [MaybeUninit::<I16F15>::uninit(); 4];
        let mut out_storage1 = [MaybeUninit::<I16F15>::uninit(); 4];
        let mut out_storage2 = [MaybeUninit::<I16F15>::uninit(); 4];

        let mut in1 = make_cbuf(&mut storage1);
        let mut in2 = make_cbuf(&mut storage2);
        let out1 = make_cbuf(&mut out_storage1);
        let out2 = make_cbuf(&mut out_storage2);

        in1.extend([I16F15::ONE, I16F15::ONE, I16F15::ONE, I16F15::ONE]);
        in2.extend([I16F15::from_bits(16384); 4]);

        let mut coeffs_storage = [MaybeUninit::<I16F15>::uninit(); 4];
        let coeffs_ptr = coeffs_storage.as_mut_ptr().cast::<I16F15>();
        let mut coeffs = unsafe {
            CapVec::from_iter(
                coeffs_ptr,
                4,
                [I16F15::ONE, I16F15::ZERO, I16F15::ZERO, I16F15::ZERO],
            )
            .unwrap()
        };
        unsafe {
            coeffs.set_len(4);
        }

        let inputs = [in1, in2];
        let mut outputs = [out1, out2];

        filter_stack(&inputs, &coeffs, &mut outputs);

        assert!(outputs[0][0].to_bits() > 32760);
        assert!((i32::from(outputs[1][0].to_bits()) - 16384).abs() < 2);
    }

    #[test]
    fn test_moving_average() {
        let mut in_storage = [MaybeUninit::<I16F15>::uninit(); 8];
        let mut out_storage = [MaybeUninit::<I16F15>::uninit(); 8];

        let mut input = make_cbuf(&mut in_storage);
        let mut output = make_cbuf(&mut out_storage);

        for _ in 0..8 {
            input.push(I16F15::ZERO);
        }

        let w4 = NonZeroUsize::new(4).unwrap();
        moving_average_fixed_window(&mut input, &mut output, w4, I16F15::ONE);

        let expected = I16F15::from_bits(8192); // 0.25
        assert!((i32::from(output[0].to_bits()) - i32::from(expected.to_bits())).abs() < 2);

        moving_average_fixed_window(&mut input, &mut output, w4, I16F15::ONE);
        moving_average_fixed_window(&mut input, &mut output, w4, I16F15::ONE);
        moving_average_fixed_window(&mut input, &mut output, w4, I16F15::ONE);

        assert!((i32::from(output[0].to_bits()) - i32::from(I16F15::ONE.to_bits())).abs() < 2);
        assert_eq!(widen_and_narrow_sample(expected), expected);
    }

    #[test]
    fn test_dot_product() {
        let mut sig_storage = [MaybeUninit::<FixedI32<16>>::uninit(); 8];
        let mut signal = make_cbuf(&mut sig_storage);

        for i in 1..=8_i32 {
            signal.push(FixedI32::<16>::from_int(i));
        }

        let mut basis_storage = [MaybeUninit::<FixedI32<16>>::uninit(); 4];
        let basis_ptr = basis_storage.as_mut_ptr().cast::<FixedI32<16>>();
        let mut basis = unsafe {
            CapVec::from_iter(
                basis_ptr,
                4,
                [
                    FixedI32::<16>::ONE,
                    FixedI32::<16>::ONE,
                    FixedI32::<16>::ONE,
                    FixedI32::<16>::ONE,
                ],
            )
            .unwrap()
        };
        unsafe {
            basis.set_len(4);
        }

        assert_eq!(dot_product(&signal, &basis, 0, true), FixedI32::<16>::from_int(26));
        assert_eq!(dot_product(&signal, &basis, 2, true), FixedI32::<16>::from_int(18));
    }
}
