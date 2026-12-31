#![cfg(feature = "fixed")]

//! Кросс-контейнерная интеграционная проверка `dsp-core`:
//! - `Signal` / `LagSignal` / `dot_wide_reverse_slices` на `CBuf2N` и `CapVec`;
//! - эквивалентность потокового `FilterBankStage::fold_outputs_fixed` и пошагового `EnergyBank + ArgMax`.

use dsp_core::{
    dot_wide, dot_wide_reverse_slices, max_reduce_op, ArgMax, CapVec, EnergyBank, FilterBankStage,
    Stage, MAX_REDUCE_IDENTITY,
};
use fixed::{Square, I16F15, I32F16, U32F30};
use ring_buf::CBuf2N;

#[test]
fn cross_containers_asymmetric_convolution_and_dot() {
    let mut ring_mem = [I32F16::ZERO; 8];
    let mut ring = unsafe { CBuf2N::from_raw_parts(ring_mem.as_mut_ptr(), 8).unwrap() };
    for v in 1..=6_i32 {
        ring.push(I32F16::from_int(v));
    }

    let filter_arr = [
        I32F16::from_int(1),
        I32F16::from_int(2),
        I32F16::from_int(3),
        I32F16::from_int(4),
    ];

    // Контракт N-10: h[0]=1 на x[n]=6, h[1]=2 на x[n-1]=5, h[2]=3 на x[n-2]=4, h[3]=4 на x[n-3]=3
    let expected = I32F16::from_int(40);
    let (older, newer) = ring.as_slices();
    assert_eq!(dot_wide_reverse_slices(older, newer, &filter_arr), expected);

    // Прямое скалярное произведение через CapVec в порядке задержек [6, 5, 4, 3]
    let mut rev_mem = [I32F16::ZERO; 4];
    let rev_sig = unsafe {
        CapVec::from_iter_full(
            rev_mem.as_mut_ptr(),
            4,
            [6, 5, 4, 3].into_iter().map(I32F16::from_int),
        )
        .unwrap()
    };
    assert_eq!(dot_wide(rev_sig.as_slice(), &filter_arr), expected);
}

#[test]
fn fold_outputs_matches_array_energy_argmax_including_ties_and_zeros() {
    const K: usize = 4;
    const L: usize = 3;
    static COEFFS: [I16F15; K * L] = [
        I16F15::from_bits(8192), I16F15::ZERO, I16F15::ZERO,
        I16F15::from_bits(16384), I16F15::ZERO, I16F15::ZERO,
        I16F15::from_bits(-16384), I16F15::ZERO, I16F15::ZERO,
        I16F15::ZERO, I16F15::from_bits(12000), I16F15::ZERO,
    ];

    let mut sig_mem_a = [I16F15::ZERO; 4];
    let mut sig_mem_b = [I16F15::ZERO; 4];
    let mut bank_a = FilterBankStage::<I16F15, _, _, K, L>::try_new(
        &COEFFS[..],
        unsafe { CBuf2N::from_raw_parts(sig_mem_a.as_mut_ptr(), 4).unwrap() },
    )
    .unwrap();
    let mut bank_b = FilterBankStage::<I16F15, _, _, K, L>::try_new(
        &COEFFS[..],
        unsafe { CBuf2N::from_raw_parts(sig_mem_b.as_mut_ptr(), 4).unwrap() },
    )
    .unwrap();

    let mut eb = EnergyBank;
    let mut am = ArgMax;

    let stream = [
        I16F15::ZERO,
        I16F15::from_bits(20000),
        I16F15::from_bits(-15000),
        I16F15::ZERO,
        I16F15::from_bits(i16::MIN),
    ];

    for &x in &stream {
        let mut arr = [I16F15::ZERO; K];
        let _ = bank_a.fold_outputs_fixed(x, (), |(), k, y| {
            arr[k] = y;
        });
        let expected: (usize, U32F30) = am.step(eb.step(arr));
        let folded = bank_b.fold_outputs_fixed(x, MAX_REDUCE_IDENTITY, |acc, k, y| {
            max_reduce_op(acc, (k, y.square()))
        });
        assert_eq!(folded, expected);
    }
}
