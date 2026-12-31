//! Перекрёстная дифференциальная сверка всех пар контейнеров на несимметричных данных (`N-10`)
//! и сверка потоковой редукции `fold_outputs` с массивным `ArgMax` (`C-04`).

use dsp_core::{
    dot_wide, dot_wide_reverse_slices, max_reduce_op, ArgMax, CapVec, Convolution, DotProduct,
    EnergyBank, FilterBankSoA, Stage, MAX_REDUCE_IDENTITY,
};
use fixed::{Square, I16F15, I32F16, U32F30};
use ring_buf::CBuf2N;

#[test]
fn cross_containers_asymmetric_convolution_and_dot() {
    let f = I32F16::from_int;
    // Несимметричный сигнал [1, -2, 5, 11, -7, 13, 19, -3] (последний — самый свежий)
    let chrono = [f(1), f(-2), f(5), f(11), f(-7), f(13), f(19), f(-3)];
    // Несимметричный фильтр длины 5: h[0] <-> самый свежий (-3), h[4] <-> 11
    let filter_arr = [f(2), f(-3), f(5), f(-7), f(11)];

    // 1. CBuf2N с разрывом кольца (делаем дополнительные push)
    let mut ring_mem = [I32F16::ZERO; 8];
    let mut ring = unsafe { CBuf2N::from_raw_parts(ring_mem.as_mut_ptr(), 8).unwrap() };
    ring.push(f(99));
    ring.push(f(-99));
    ring.push(f(77));
    for &x in &chrono {
        ring.push(x);
    }

    // 2. CapVec сигнала (хронологический порядок: самый свежий — в конце)
    let mut cv_sig_mem = chrono;
    let cv_sig = unsafe { CapVec::from_raw_parts(cv_sig_mem.as_mut_ptr(), 8, 8) };

    // 3. CapVec фильтра
    let mut cv_flt_mem = filter_arr;
    let cv_flt = unsafe { CapVec::from_raw_parts(cv_flt_mem.as_mut_ptr(), 5, 5) };

    // Сверяем CBuf2N.convolve(&[T]) == CBuf2N.convolve(&CapVec) == CapVec.convolve(&[T]) == dot_wide_reverse_slices
    let mut out_ring_slice_mem = [I32F16::ZERO; 2];
    let mut out_ring_slice =
        unsafe { CBuf2N::from_raw_parts(out_ring_slice_mem.as_mut_ptr(), 2).unwrap() };
    ring.convolve(filter_arr.as_slice(), &mut out_ring_slice);

    let mut out_ring_cv_mem = [I32F16::ZERO; 2];
    let mut out_ring_cv =
        unsafe { CBuf2N::from_raw_parts(out_ring_cv_mem.as_mut_ptr(), 2).unwrap() };
    ring.convolve(&cv_flt, &mut out_ring_cv);

    let mut out_cv_mem = [I32F16::ZERO; 2];
    let mut out_cv = unsafe { CapVec::from_raw_parts(out_cv_mem.as_mut_ptr(), 0, 2) };
    cv_sig.convolve(&filter_arr, &mut out_cv);

    let (older, newer) = ring.as_slices();
    let via_slices = dot_wide_reverse_slices(older, newer, &filter_arr);

    // Прямой эталон: 2*(-3) + (-3)*19 + 5*13 + (-7)*(-7) + 11*11 = -6 - 57 + 65 + 49 + 121 = 172
    let expected = f(172);
    assert_eq!(out_ring_slice[0], expected);
    assert_eq!(out_ring_cv[0], expected);
    assert_eq!(out_cv[0], expected);
    assert_eq!(via_slices, expected);

    // Сверяем DotProduct для всех пар: (CBuf2N, CapVec), (CapVec, CBuf2N), (CBuf2N, CBuf2N), (CapVec, CapVec)
    assert_eq!(ring.dot(&cv_flt), expected);
    assert_eq!(cv_flt.dot(&ring), expected);

    // Прямое скалярное произведение двух CapVec и срезов
    let mut rev_sig_mem = [f(-3), f(19), f(13), f(-7), f(11)];
    let rev_sig = unsafe { CapVec::from_raw_parts(rev_sig_mem.as_mut_ptr(), 5, 5) };
    assert_eq!(rev_sig.dot(&cv_flt), expected);
    assert_eq!(dot_wide(rev_sig.as_slice(), cv_flt.as_slice()), expected);

    // CBuf2N x CBuf2N (одинаковой длины 8, где второй буфер хранит фильтр с нулевым дополнением)
    let mut flt_ring_mem = [I32F16::ZERO; 8];
    let mut flt_ring = unsafe { CBuf2N::from_raw_parts(flt_ring_mem.as_mut_ptr(), 8).unwrap() };
    // Чтобы flt_ring.iter() (от свежего к старому) совпал с filter_arr = [h0, h1, h2, h3, h4, 0, 0, 0]:
    for &h in [f(0), f(0), f(0), f(11), f(-7), f(5), f(-3), f(2)].iter() {
        flt_ring.push(h);
    }
    assert_eq!(ring.dot(&flt_ring), expected);
}

#[test]
fn fold_outputs_matches_array_energy_argmax_including_ties_and_zeros() {
    // 4 канала длины 5, каналы 1 и 3 идентичны (проверка равенства максимумов -> побеждает индекс 1)
    static COEFFS: [I16F15; 20] = [
        // k = 0: малый коэффициент
        I16F15::from_bits(2048), I16F15::from_bits(0), I16F15::from_bits(0), I16F15::from_bits(0), I16F15::from_bits(0),
        // k = 1: несимметричный фильтр
        I16F15::from_bits(8192), I16F15::from_bits(-4096), I16F15::from_bits(2048), I16F15::from_bits(-1024), I16F15::from_bits(512),
        // k = 2: противоположный знак к каналу 1 -> та же энергия при равном квадрате
        I16F15::from_bits(-8192), I16F15::from_bits(4096), I16F15::from_bits(-2048), I16F15::from_bits(1024), I16F15::from_bits(-512),
        // k = 3: копия канала 1
        I16F15::from_bits(8192), I16F15::from_bits(-4096), I16F15::from_bits(2048), I16F15::from_bits(-1024), I16F15::from_bits(512),
    ];

    let mut mem_arr = [I16F15::ZERO; 8];
    let mut mem_fold = [I16F15::ZERO; 8];
    let mut mem_fast = [I16F15::ZERO; 8];

    let mut fb_arr = FilterBankSoA::<I16F15, 4, 5>::from_static(
        &COEFFS,
        unsafe { CBuf2N::from_raw_parts(mem_arr.as_mut_ptr(), 8).unwrap() },
    )
    .unwrap();
    let mut fb_fold = FilterBankSoA::<I16F15, 4, 5>::from_static(
        &COEFFS,
        unsafe { CBuf2N::from_raw_parts(mem_fold.as_mut_ptr(), 8).unwrap() },
    )
    .unwrap();
    let mut fb_fast = FilterBankSoA::<I16F15, 4, 5>::from_static(
        &COEFFS,
        unsafe { CBuf2N::from_raw_parts(mem_fast.as_mut_ptr(), 8).unwrap() },
    )
    .unwrap();

    let mut energy_bank = EnergyBank;
    let mut argmax = ArgMax;

    let samples = [
        I16F15::ZERO,
        I16F15::ZERO,
        I16F15::from_bits(16384),
        I16F15::from_bits(-20000),
        I16F15::from_bits(32767),
        I16F15::from_bits(-32768),
        I16F15::from_bits(1234),
        I16F15::from_bits(-5678),
        I16F15::from_bits(9000),
        I16F15::from_bits(0),
    ];

    for (step, &s) in samples.iter().enumerate() {
        let arr_out = fb_arr.step(s);
        let energies: [U32F30; 4] = energy_bank.step(arr_out);
        let expected = argmax.step(energies);

        let got_fold = fb_fold.fold_outputs(s, MAX_REDUCE_IDENTITY, |acc, k, y| {
            max_reduce_op(acc, (k, y.square()))
        });
        let got_fast = fb_fast.fold_outputs_i16f15(s, MAX_REDUCE_IDENTITY, |acc, k, y| {
            max_reduce_op(acc, (k, y.square()))
        });

        assert_eq!(got_fold, expected, "mismatch at step {}", step);
        assert_eq!(got_fast, expected, "fast path mismatch at step {}", step);

        if step < 2 {
            // Все нули -> индекс 0, энергия ZERO
            assert_eq!(got_fold, (0, U32F30::ZERO));
        }
    }
}
