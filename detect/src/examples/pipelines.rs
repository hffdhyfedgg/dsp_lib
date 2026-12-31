//! Эталонные примеры ЦОС-конвейеров поверх примитивов `dsp-core`, `fixed` и `algebras`.
//!
//! 1. Линейный конвейер огибающей/энергии (`Delay1 -> SignalGain -> ApproxEnergy -> ConstThreshold`).
//! 2. Банк согласованных фильтров с потоковым `argmax` ($O(1)$ по стеку через `fold_outputs_i16f15`).
//! 3. Логарифмический детектор мощности в дБ (`Square` + `fixed::log10` через `algebras::approx_log10`).
//! 4. Работа с `Signal`-представлениями (`LagSignal`, `Window`, `inner_product`, `energy`).

use algebras::approx_log10;
use dsp_core::{
    energy, inner_product, max_reduce_op, ApproxEnergy, Chain, ConstThreshold, Delay1,
    FilterBankStage, LagSignal, Pipeline, SignalError, SignalGain, Stage, Window, MAX_REDUCE_IDENTITY,
};
use fixed::{I16F15, I32F16, Square, U32F30};
use ring_buf::CircularBuffer;

/// Тип типового конвейера огибающей `Delay1 -> SignalGain -> ApproxEnergy -> ConstThreshold`.
pub type EnvelopePipeline =
    Pipeline<Chain<Chain<Chain<Delay1<f32>, SignalGain<f32>>, ApproxEnergy>, ConstThreshold<f32>>>;

/// Конвейер 1: задержка на 1 отсчёт, усиление, вычисление энергии и сравнение с порогом.
pub fn run_envelope_threshold_step(pipe: &mut EnvelopePipeline, sample: f32) -> bool {
    pipe.step(sample)
}

/// Собирает типовой конвейер огибающей `Delay1 -> SignalGain -> ApproxEnergy -> ConstThreshold`.
pub fn make_envelope_pipeline(gain: f32, threshold: f32) -> EnvelopePipeline {
    Pipeline::new(Delay1::new(0.0_f32))
        .then(SignalGain::new(gain))
        .then(ApproxEnergy)
        .then(ConstThreshold::new(threshold))
}

/// Конвейер 2: потоковый `argmax` по выходу банка согласованных фильтров (`I16F15 -> U32F30`).
pub fn matched_filter_bank_peak<C, B, const K: usize, const L: usize>(
    bank: &mut FilterBankStage<I16F15, C, B, K, L>,
    sample: I16F15,
) -> (usize, U32F30)
where
    C: AsRef<[I16F15]>,
    B: CircularBuffer<Item = I16F15>,
{
    bank.fold_outputs_i16f15(sample, MAX_REDUCE_IDENTITY, |acc, k, y| {
        max_reduce_op(acc, (k, y.square()))
    })
}

/// Конвейер 3: логарифмическая мощность в дБ (`10 * log10(power)` через `algebras::approx_log10`).
#[inline]
pub fn power_to_db_i32f16(power: I32F16) -> I32F16 {
    let ten = I32F16::from_int(10);
    ten * approx_log10(power)
}

/// Конвейер 4: скалярное произведение и энергия окна задержек поверх `LagSignal` и `Window`.
pub fn windowed_lag_correlation<B>(
    buf: &B,
    weights: &[I32F16],
    window_start: usize,
) -> Result<(I32F16, I32F16), SignalError>
where
    B: CircularBuffer<Item = I32F16>,
{
    let sig = LagSignal(buf);
    let win = Window::try_new(&sig, window_start, weights.len())?;
    let dot = inner_product(&win, &weights);
    let e = energy(&win);
    Ok((dot, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring_buf::CBuf2N;

    #[test]
    fn test_envelope_pipeline_example() {
        let mut pipe = make_envelope_pipeline(2.0, 15.0);
        assert!(!run_envelope_threshold_step(&mut pipe, 2.0));
        assert!(run_envelope_threshold_step(&mut pipe, 0.0));
    }

    #[test]
    fn test_matched_filter_bank_peak_example() {
        let coeffs = [
            I16F15::from_bits(8192),
            I16F15::ZERO,
            I16F15::from_bits(16384),
            I16F15::ZERO,
        ];
        let mut sig_mem = [I16F15::ZERO; 4];
        let mut bank = FilterBankStage::<I16F15, [I16F15; 4], CBuf2N<I16F15>, 2, 2>::try_new(
            coeffs,
            unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() },
        )
        .unwrap();
        let (idx, e) = matched_filter_bank_peak(&mut bank, I16F15::from_bits(16384));
        assert_eq!(idx, 1);
        assert!(e.to_bits() > 0);
    }

    #[test]
    fn test_power_to_db_example() {
        let p = I32F16::from_int(100);
        let db = power_to_db_i32f16(p);
        let db_f64 = (db.to_bits() as f64) / 65536.0;
        assert!((db_f64 - 20.0).abs() < 0.1, "got {db_f64} dB");
    }

    #[test]
    fn test_windowed_lag_correlation_example() {
        let mut mem = [I32F16::ZERO; 8];
        let mut buf = unsafe { CBuf2N::from_raw_parts(mem.as_mut_ptr(), 8).unwrap() };
        for i in 1..=4_i32 {
            buf.push(I32F16::from_int(i));
        }
        let weights = [I32F16::ONE, I32F16::ONE, I32F16::ONE, I32F16::ONE];
        let (dot, e) = windowed_lag_correlation(&buf, &weights, 0).unwrap();
        assert_eq!(dot, I32F16::from_int(10));
        assert_eq!(e, I32F16::from_int(30));
    }
}
