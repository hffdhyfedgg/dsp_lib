//! Независимый двухуровневый оракул CA-CFAR, детерминированный генератор входов
//! и самопроверка `argmax(a) == argmin(-a)` (`T-05`, `T-06`, `S-6`).
//!
//! Проверяет побитовую эквивалентность как обобщённого [`CaCfarDetector`],
//! так и плоской C-ABI-обёртки [`CfarDetectorC`].

use detect::{CaCfarDetector, CfarDecision, CfarDetectorC, CFAR_FLAG_ALARM, CFAR_FLAG_WARMING_UP};
use dsp_core::FilterBankStage;
use fixed::{I16F15, U32F16, U32F30};
use ring_buf::CBuf2N;

// =============================================================================
// Детерминированный генератор входов (T-05)
// =============================================================================

struct Xorshift32(u32);

impl Xorshift32 {
    fn new(seed: u32) -> Self {
        Self(if seed == 0 { 0xDEAD_BEEF } else { seed })
    }

    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    fn next_i16(&mut self) -> i16 {
        (self.next_u32() & 0xFFFF) as i16
    }
}

fn gen_impulse(len: usize, pos: usize, amp: i16, bg: i16) -> Vec<i16> {
    (0..len).map(|i| if i == pos { amp } else { bg }).collect()
}

fn gen_step(len: usize, step_pos: usize, lo: i16, hi: i16) -> Vec<i16> {
    (0..len).map(|i| if i < step_pos { lo } else { hi }).collect()
}

fn gen_xorshift_noise(len: usize, seed: u32) -> Vec<i16> {
    let mut rng = Xorshift32::new(seed);
    (0..len).map(|_| rng.next_i16()).collect()
}

fn gen_boundaries(len: usize) -> Vec<i16> {
    let pattern = [i16::MIN, i16::MAX, 0, -1, 1, i16::MIN, i16::MAX, 16384, -16384];
    (0..len).map(|i| pattern[i % pattern.len()]).collect()
}

// =============================================================================
// Уровень 1: точный целочисленный оракул (побитовый, i128 разрешён в тестах)
// =============================================================================

struct ExactIntOracle {
    k: usize,
    l: usize,
    w: usize,
    n: usize,
    coeffs: Vec<i16>,
    alpha_raw: u32,
    signal_hist: Vec<i16>,
    energy_hist: Vec<u32>,
    samples_seen: usize,
}

impl ExactIntOracle {
    fn new(k: usize, l: usize, w: usize, n: usize, coeffs: &[I16F15], alpha: U32F16) -> Self {
        Self {
            k,
            l,
            w,
            n,
            coeffs: coeffs.iter().map(|c| c.to_bits()).collect(),
            alpha_raw: alpha.to_bits(),
            signal_hist: vec![0_i16; l],
            energy_hist: vec![0_u32; w + n + 1],
            samples_seen: 0,
        }
    }

    fn step(&mut self, sample: i16) -> CfarDecision {
        self.signal_hist.insert(0, sample);
        self.signal_hist.truncate(self.l);

        let mut best_idx: usize = usize::MAX;
        let mut best_e2: u32 = 0;

        for ch in 0..self.k {
            let mut acc: i128 = 0;
            for tap in 0..self.l {
                let h = self.coeffs[ch * self.l + tap] as i128;
                let x = self.signal_hist[tap] as i128;
                acc += h * x;
            }
            let shifted = acc >> 15;
            let y_i16 = shifted.clamp(i16::MIN as i128, i16::MAX as i128) as i16;
            let e2 = ((y_i16 as i32) * (y_i16 as i32)) as u32;
            if e2 > best_e2 || (e2 == best_e2 && ch < best_idx) {
                best_e2 = e2;
                best_idx = ch;
            }
        }

        self.energy_hist.insert(0, best_e2);
        self.energy_hist.truncate(self.w + self.n + 1);

        let s_i: u128 = (self.w..self.w + self.n)
            .map(|lag| self.energy_hist[lag] as u128)
            .sum();

        let lhs: u128 = ((best_e2 as u128) * (self.n as u128)) << 16;
        let rhs: u128 = (self.alpha_raw as u128) * s_i;

        let warmed = self.samples_seen >= self.w + self.n;
        self.samples_seen += 1;

        let alarm = warmed && best_e2 > 0 && lhs >= rhs;
        let mut flags = 0_u16;
        if alarm {
            flags |= CFAR_FLAG_ALARM;
        }
        if !warmed {
            flags |= CFAR_FLAG_WARMING_UP;
        }

        CfarDecision {
            energy: U32F30::from_bits(best_e2),
            filter_idx: best_idx as u16,
            flags,
        }
    }
}

// =============================================================================
// Уровень 2: непрерывный оракул на f64 с явным допуском (валидация формулы)
// =============================================================================

fn f64_cfar_formula(energies: &[f64], i: usize, w: usize, n: usize, alpha: f64) -> (bool, f64, f64) {
    if i < w + n {
        return (false, energies[i], 0.0);
    }
    let avg: f64 = ((i - w - n + 1)..=(i - w)).map(|j| energies[j]).sum::<f64>() / (n as f64);
    let threshold = alpha * avg;
    let alarm = energies[i] > 0.0 && energies[i] >= threshold;
    (alarm, energies[i], threshold)
}

fn oracle_argmax(a: &[i64]) -> usize {
    let mut best_i = 0;
    let mut best_v = a[0];
    for (i, &v) in a.iter().enumerate().skip(1) {
        if v > best_v {
            best_v = v;
            best_i = i;
        }
    }
    best_i
}

fn oracle_argmin(a: &[i64]) -> usize {
    let mut best_i = 0;
    let mut best_v = a[0];
    for (i, &v) in a.iter().enumerate().skip(1) {
        if v < best_v {
            best_v = v;
            best_i = i;
        }
    }
    best_i
}

#[test]
fn oracle_self_check_argmax_equals_argmin_negated_t06() {
    let mut rng = Xorshift32::new(0x1234_5678);
    for _ in 0..200 {
        let mut v: Vec<i64> = (0..16)
            .map(|idx| ((rng.next_i16() as i64) * 16) + (idx as i64))
            .collect();
        if rng.next_u32() & 1 == 0 {
            for (idx, x) in v.iter_mut().enumerate() {
                *x = -(x.abs() * 16 + (idx as i64)) - 1;
            }
        }
        let max_val = *v.iter().max().unwrap();
        assert_eq!(
            v.iter().filter(|&&x| x == max_val).count(),
            1,
            "self-check requires unique maximum"
        );
        let neg_v: Vec<i64> = v.iter().map(|&x| -x).collect();
        assert_eq!(oracle_argmax(&v), oracle_argmin(&neg_v));
    }
}

#[test]
fn cfar_bit_exact_against_int_oracle_on_all_generators() {
    let coeffs: [I16F15; 15] = [
        // k = 0: импульс 0.5
        I16F15::from_bits(16384),
        I16F15::ZERO,
        I16F15::ZERO,
        I16F15::ZERO,
        I16F15::ZERO,
        // k = 1: несимметричный ФНЧ (sum |raw| = 24576 <= 32768)
        I16F15::from_bits(8192),
        I16F15::from_bits(6144),
        I16F15::from_bits(4096),
        I16F15::from_bits(4096),
        I16F15::from_bits(2048),
        // k = 2: знакопеременный фильтр (sum |raw| = 28672 <= 32768)
        I16F15::from_bits(8192),
        I16F15::from_bits(-8192),
        I16F15::from_bits(6144),
        I16F15::from_bits(-4096),
        I16F15::from_bits(2048),
    ];

    let alpha = U32F16::from_bits((3_u32 << 16) + (1 << 15)); // alpha = 3.5

    let sequences = [
        gen_impulse(64, 25, 28000, 1200),
        gen_step(64, 20, 500, 18000),
        gen_xorshift_noise(128, 0xCAFE_BABE),
        gen_boundaries(64),
    ];

    for (seq_id, seq) in sequences.iter().enumerate() {
        let mut sig_mem = [I16F15::ZERO; 8];
        let mut hist_mem = [U32F30::ZERO; 16];
        let mut sig_mem_c = [I16F15::ZERO; 8];
        let mut hist_mem_c = [U32F30::ZERO; 16];

        let bank = FilterBankStage::<I16F15, &[I16F15], CBuf2N<I16F15>, 3, 5>::try_new(
            &coeffs[..],
            unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 8).unwrap() },
        )
        .unwrap();
        let hist = unsafe { CBuf2N::from_raw_parts(hist_mem.as_mut_ptr(), 16).unwrap() };
        let mut det =
            CaCfarDetector::<&[I16F15], CBuf2N<I16F15>, CBuf2N<U32F30>, 3, 5, 3, 6>::new(
                bank, hist, alpha,
            )
            .unwrap();
        let mut det_c = unsafe {
            CfarDetectorC::<3, 5, 3, 6>::from_raw_parts(
                coeffs.as_ptr(),
                coeffs.len(),
                sig_mem_c.as_mut_ptr(),
                sig_mem_c.len(),
                hist_mem_c.as_mut_ptr(),
                hist_mem_c.len(),
                alpha,
            )
            .unwrap()
        };
        let mut oracle = ExactIntOracle::new(3, 5, 3, 6, &coeffs, alpha);

        for (t, &raw) in seq.iter().enumerate() {
            let sample = I16F15::from_bits(raw);
            let got = det.step_sample(sample);
            let got_c = det_c.step_sample(sample);
            let expected = oracle.step(raw);
            assert_eq!(got, expected, "generic mismatch in seq {} at step {}", seq_id, t);
            assert_eq!(got_c, expected, "C-ABI mismatch in seq {} at step {}", seq_id, t);
        }
    }
}

#[test]
fn cfar_formula_validated_against_f64_oracle_with_tolerance() {
    let coeffs: [I16F15; 2] = [I16F15::from_bits(16384), I16F15::ZERO];
    let mut sig_mem = [I16F15::ZERO; 4];
    let mut hist_mem = [U32F30::ZERO; 16];
    let bank = FilterBankStage::<I16F15, &[I16F15], CBuf2N<I16F15>, 1, 2>::try_new(
        &coeffs[..],
        unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() },
    )
    .unwrap();
    let hist = unsafe { CBuf2N::from_raw_parts(hist_mem.as_mut_ptr(), 16).unwrap() };
    let alpha = U32F16::from_int(4);
    let mut det =
        CaCfarDetector::<&[I16F15], CBuf2N<I16F15>, CBuf2N<U32F30>, 1, 2, 2, 4>::new(
            bank, hist, alpha,
        )
        .unwrap();

    let seq = gen_impulse(32, 15, 24000, 1000);
    let mut energies_f64 = Vec::with_capacity(seq.len());
    let scale = (1_u64 << 30) as f64;
    let eps = 1e-6_f64;

    for (i, &raw) in seq.iter().enumerate() {
        let dec = det.step_sample(I16F15::from_bits(raw));
        let e_f64 = (dec.energy.to_bits() as f64) / scale;
        energies_f64.push(e_f64);

        let (exp_alarm, e_val, th_val) = f64_cfar_formula(&energies_f64, i, 2, 4, 4.0);
        if (e_val - th_val).abs() > eps {
            assert_eq!(dec.is_alarm(), exp_alarm, "f64 formula mismatch at step {}", i);
        }
    }
}
