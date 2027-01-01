//! Регрессионные тесты Эпохи 8 по результатам независимого аудита `dsp-core`.

use core::num::Wrapping;
use dsp_core::{
    argmax_signal, argmax_slice, max_signal, min_signal, reconfigure_atomic, ArgMax, CapVec,
    CircularSlidingSum, Configurable, ConstSliceRef, ConstThreshold, CyclicShift, Delay1,
    DelayFull, DelayLine, FilterBankStage, FilterError, FirStage, IntoState, Pipeline, Reset,
    Signal, SignalGain, SliceStage, SlidingSum, Stage, StageFactory,
};
use ring_buf::CBuf2N;

#[test]
fn test_filter_bank_rejects_zero_geometry() {
    let mut mem = [0_f32; 4];
    let buf = unsafe { CBuf2N::from_raw_parts(mem.as_mut_ptr(), 4).unwrap() };
    let res = FilterBankStage::<f32, [f32; 0], CBuf2N<f32>, 0, 2>::try_new([], buf);
    assert!(matches!(res, Err(FilterError::InvalidGeometry)));

    let mut mem2 = [0_f32; 4];
    let buf2 = unsafe { CBuf2N::from_raw_parts(mem2.as_mut_ptr(), 4).unwrap() };
    let res2 = FilterBankStage::<f32, [f32; 0], CBuf2N<f32>, 2, 0>::try_new([], buf2);
    assert!(matches!(res2, Err(FilterError::InvalidGeometry)));
}

#[cfg(feature = "fixed")]
#[test]
fn test_fir_and_filter_bank_wide_mac_i16f15() {
    use fixed::I16F15;

    // 1. Ложное клиппирование: h = [0.75, 0.75, -0.75], x = [0.8, 0.8, 0.8] -> ~0.6 (19660)
    let h = [
        I16F15::from_bits(24576),
        I16F15::from_bits(24576),
        I16F15::from_bits(-24576),
    ];
    let x = I16F15::from_bits(26214); // ~0.8
    let mut mem = [I16F15::ZERO; 4];
    let buf = unsafe { CBuf2N::from_raw_parts(mem.as_mut_ptr(), 4).unwrap() };
    let mut fir = FirStage::try_new(h, buf).unwrap();
    let _ = fir.step(x);
    let _ = fir.step(x);
    let y = fir.step(x);
    assert!(
        (y.to_bits() - 19660).abs() <= 2,
        "expected ~19660, got {}",
        y.to_bits()
    );

    // 2. Обнуление малых сигналов: 16-таповое среднее (1/16) на x = 15 -> 15
    let ma_h = [I16F15::from_bits(2048); 16];
    let small_x = I16F15::from_bits(15);
    let mut ma_mem = [I16F15::ZERO; 16];
    let ma_buf = unsafe { CBuf2N::from_raw_parts(ma_mem.as_mut_ptr(), 16).unwrap() };
    let mut ma_fir = FirStage::try_new(ma_h, ma_buf).unwrap();
    let mut last = I16F15::ZERO;
    for _ in 0..16 {
        last = ma_fir.step(small_x);
    }
    assert_eq!(last.to_bits(), 15);

    // 3. Согласованность FilterBankStage::step, step_into и fold_outputs_i16f15
    let mut mem_a = [I16F15::ZERO; 4];
    let mut mem_b = [I16F15::ZERO; 4];
    let mut bank_a = FilterBankStage::<I16F15, [I16F15; 3], CBuf2N<I16F15>, 1, 3>::try_new(
        h,
        unsafe { CBuf2N::from_raw_parts(mem_a.as_mut_ptr(), 4).unwrap() },
    )
    .unwrap();
    let mut bank_b = FilterBankStage::<I16F15, [I16F15; 3], CBuf2N<I16F15>, 1, 3>::try_new(
        h,
        unsafe { CBuf2N::from_raw_parts(mem_b.as_mut_ptr(), 4).unwrap() },
    )
    .unwrap();
    for _ in 0..3 {
        let s = bank_a.step(x)[0];
        let f = bank_b.fold_outputs_i16f15(x, I16F15::ZERO, |_, _, v| v);
        assert_eq!(s, f);
    }
    let mut out = [I16F15::ZERO; 4];
    let written = bank_a.step_into(x, &mut out);
    assert_eq!(written, 1);
}

#[test]
fn test_nan_and_inf_in_signal_and_argmax() {
    let s = [f32::NAN, 10.0, 100.0];
    assert_eq!(argmax_signal(&s), 2);
    assert_eq!(argmax_slice(&s), 2);
    let mut am = ArgMax;
    assert_eq!(am.step(s), (2, 100.0));

    let neg_inf = [f32::NEG_INFINITY];
    assert_eq!(max_signal(&neg_inf), f32::NEG_INFINITY);
    let pos_inf = [f32::INFINITY];
    assert_eq!(min_signal(&pos_inf), f32::INFINITY);

    let all_nan = [f32::NAN, f32::NAN];
    assert_eq!(argmax_signal(&all_nan), 0);
    assert_eq!(argmax_slice(&all_nan), 0);
}

#[test]
fn test_sliding_sum_warmup_and_circular_reset_and_from_parts() {
    let s = SlidingSum::<Wrapping<i64>>::new(core::num::NonZeroUsize::new(4).unwrap());
    assert_eq!(s.warmup(), 0);

    let mut mem = [Wrapping(0_i64); 4];
    let buf = unsafe { CBuf2N::from_raw_parts(mem.as_mut_ptr(), 4).unwrap() };
    let mut cs = CircularSlidingSum::new(buf);
    assert_eq!(cs.step(Wrapping(10)), Wrapping(10));
    assert_eq!(cs.step(Wrapping(20)), Wrapping(30));
    cs.reset();
    assert_eq!(cs.sum(), Wrapping(0));
    assert_eq!(cs.step(Wrapping(5)), Wrapping(5));

    let buf_back = cs.into_state();
    let cs2 = unsafe { CircularSlidingSum::from_parts(buf_back, Wrapping(5)) };
    assert_eq!(cs2.sum(), Wrapping(5));
}

#[test]
fn test_pipeline_into_state_and_reset_with_pure_stages() {
    let mut pipe = Pipeline::new(Delay1::new(0_f32))
        .then(SignalGain::new(2.0_f32))
        .then(dsp_core::ApproxEnergy)
        .then(ConstThreshold::new(15.0_f32));
    assert!(!pipe.step(2.0_f32));
    assert!(pipe.step(3.0_f32));
    pipe.reset();
    assert!(!pipe.step(0.0_f32));
    let (((d, ()), ()), ()) = pipe.into_state();
    assert_eq!(d, 0.0_f32);
}

#[test]
fn test_capvec_as_ref_and_const_slice_ref_with_fir() {
    let mut coeff_mem = [1_f32, 2.0, 3.0];
    let coeffs = unsafe { CapVec::new_filled_full(coeff_mem.as_mut_ptr(), 3, 0.5_f32) };
    assert_eq!(coeffs.len(), 3);
    let mut sig_mem = [0_f32; 4];
    let sig = unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() };
    let mut fir = FirStage::try_new(coeffs, sig).unwrap();
    assert_eq!(fir.step(2.0_f32), 1.0_f32);

    let raw_coeffs = [0.25_f32, 0.75_f32];
    let cref = unsafe { ConstSliceRef::from_raw_parts(raw_coeffs.as_ptr(), raw_coeffs.len()) };
    let mut sig_mem2 = [0_f32; 4];
    let sig2 = unsafe { CBuf2N::from_raw_parts(sig_mem2.as_mut_ptr(), 4).unwrap() };
    let mut fir2 = FirStage::try_new(cref, sig2).unwrap();
    assert_eq!(fir2.step(4.0_f32), 1.0_f32);
}

#[test]
fn test_delay_line_and_cyclic_shift_and_average_raw_div() {
    let mut mem = [0_i32; 4];
    let buf = unsafe { CBuf2N::from_raw_parts(mem.as_mut_ptr(), 4).unwrap() };
    let mut df = DelayFull::new(buf);
    assert_eq!(df.step(7), 0);
    df.reset();
    assert_eq!(df.step(1), 0);

    let mut mem2 = [0_i32; 4];
    let buf2 = unsafe { CBuf2N::from_raw_parts(mem2.as_mut_ptr(), 4).unwrap() };
    assert!(DelayLine::try_new(buf2, 4).is_err());

    let cs = CyclicShift::new([10_i32, 20, 30], isize::MIN);
    let _ = cs.sample(0);

    #[cfg(feature = "fixed")]
    {
        use dsp_core::average_raw_div;
        use fixed::I16F15;
        assert_eq!(average_raw_div::<I16F15>(-1, 2).to_bits(), 0);
        assert_eq!(average_raw_div::<I16F15>(-1, 3).to_bits(), 0);
        assert_eq!(average_raw_div::<I16F15>(i64::MIN, usize::MAX).to_bits(), 0);
    }
}

#[test]
fn test_reconfigure_atomic_infallible_build() {
    use basic_abstracts::predicate::{Predicate, Validated};
    struct Pos;
    impl Predicate<i32> for Pos {
        fn check(&self, x: &i32) -> bool {
            *x > 0
        }
    }
    #[derive(Debug)]
    struct S(i32);
    impl IntoState for S {
        type State = ();
        fn into_state(self) {}
    }
    struct F;
    impl Configurable for F {
        type RawConfig = i32;
        type Pred = Pos;
        type Error = &'static str;
        fn validate(raw: i32) -> Result<Validated<i32, Pos>, &'static str> {
            Validated::try_new_with(raw, &Pos, |_| "must be positive")
        }
    }
    impl StageFactory<()> for F {
        type Built = S;
        fn build(cfg: &Validated<i32, Pos>, _state: ()) -> S {
            S(*cfg.as_ref())
        }
    }
    let s = S(1);
    let (s, err) = reconfigure_atomic::<F, ()>(s, -1, |_| &()).unwrap_err();
    assert_eq!(err, "must be positive");
    assert_eq!(s.0, 1);
    let s2 = reconfigure_atomic::<F, ()>(s, 5, |_| &()).unwrap();
    assert_eq!(s2.0, 5);
}

#[cfg(feature = "fixed")]
#[test]
fn test_epoch8_1_fir_dot_all_fixed_types_and_fold_outputs() {
    use fixed::{FixedI16, FixedI32, FixedI64, FixedI8, FixedU16, FixedU32, FixedU64, FixedU8, I16F15};

    // 1. Все остальные fixed-типы должны компилироваться и работать в FirStage.
    macro_rules! check_fixed_fir {
        ($ty:ty, $val:expr) => {{
            let mut mem = [<$ty>::ZERO; 4];
            let buf = unsafe { CBuf2N::from_raw_parts(mem.as_mut_ptr(), 4).unwrap() };
            let mut fir = FirStage::try_new([<$ty>::from_bits($val); 2], buf).unwrap();
            let _ = fir.step(<$ty>::from_bits($val));
        }};
    }
    check_fixed_fir!(FixedI8<4>, 1);
    check_fixed_fir!(FixedU8<4>, 1);
    check_fixed_fir!(FixedI16<14>, 1);
    check_fixed_fir!(FixedU16<8>, 1);
    check_fixed_fir!(FixedI32<16>, 1);
    check_fixed_fir!(FixedU32<16>, 1);
    check_fixed_fir!(FixedI64<32>, 1);
    check_fixed_fir!(FixedU64<32>, 1);

    // 2. FilterBankStage::fold_outputs совпадает с step и fold_outputs_i16f15 на I16F15
    //    (случай из повторного аудита: [0.75, 0.75, -0.75, -0.75], вход 0.75 -> 0).
    let h = [
        I16F15::from_bits(24576),
        I16F15::from_bits(24576),
        I16F15::from_bits(-24576),
        I16F15::from_bits(-24576),
    ];
    let x = I16F15::from_bits(24576);
    let mut mem_a = [I16F15::ZERO; 4];
    let mut mem_b = [I16F15::ZERO; 4];
    let mut mem_c = [I16F15::ZERO; 4];
    let mut bank_a = unsafe {
        FilterBankStage::<I16F15, [I16F15; 4], CBuf2N<I16F15>, 1, 4>::new_unchecked(
            h,
            CBuf2N::from_raw_parts(mem_a.as_mut_ptr(), 4).unwrap(),
        )
    };
    let mut bank_b = unsafe {
        FilterBankStage::<I16F15, [I16F15; 4], CBuf2N<I16F15>, 1, 4>::new_unchecked(
            h,
            CBuf2N::from_raw_parts(mem_b.as_mut_ptr(), 4).unwrap(),
        )
    };
    let mut bank_c = unsafe {
        FilterBankStage::<I16F15, [I16F15; 4], CBuf2N<I16F15>, 1, 4>::new_unchecked(
            h,
            CBuf2N::from_raw_parts(mem_c.as_mut_ptr(), 4).unwrap(),
        )
    };
    for _ in 0..4 {
        let s = bank_a.step(x)[0];
        let fg = bank_b.fold_outputs(x, I16F15::ZERO, |_, _, v| v);
        let fi = bank_c.fold_outputs_i16f15(x, I16F15::ZERO, |_, _, v| v);
        assert_eq!(s, fg);
        assert_eq!(s, fi);
    }
    assert_eq!(bank_a.step(x)[0].to_bits(), 0);
}

#[test]
fn test_epoch8_1_max_min_sequence_inf_and_cyclic_shift_overflow() {
    use dsp_core::{max_sequence, min_sequence, ConstSignal};

    assert_eq!(max_sequence(&[f32::NEG_INFINITY]), f32::NEG_INFINITY);
    assert_eq!(min_sequence(&[f32::INFINITY]), f32::INFINITY);

    let sig = CyclicShift::new(ConstSignal::new(7_i32, usize::MAX), -1);
    assert_eq!(sig.sample(2), 7);
    assert_eq!(sig.sample(0), 7);
}

#[test]
fn test_epoch8_1_const_slice_ref_null_zero_and_capvec_clone() {
    // (NULL, 0) безопасен и даёт пустой срез
    let empty = unsafe { ConstSliceRef::<f32>::from_raw_parts(core::ptr::null(), 0) };
    assert!(empty.is_empty());
    assert_eq!(empty.as_slice(), &[]);

    // CapVec::new_filled_full работает с Clone-типом без Copy
    #[derive(Clone, Debug, PartialEq)]
    struct NotCopy(i32);
    let mut mem = [NotCopy(0), NotCopy(0)];
    let v = unsafe { CapVec::new_filled_full(mem.as_mut_ptr(), 2, NotCopy(42)) };
    assert_eq!(v.len(), 2);
    assert_eq!(v.as_slice(), &[NotCopy(42), NotCopy(42)]);
}
