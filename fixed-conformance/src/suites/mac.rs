//! Сьют MAC-ядер `fixed::mac` (`SMLALD` / `SMLALDX` / `SSAT #16` на ARMv7E-M vs скалярный эталон).

use crate::{Fnv1a32, SuiteContext};
use fixed::mac::{mac_i16_dual_forward, mac_i16_dual_reverse, ssat_i16};

fn ref_forward(mut acc: i64, x: &[i16], h: &[i16]) -> i64 {
    let n = x.len().min(h.len());
    let mut i = 0;
    while i < n {
        acc += i64::from(x[i]) * i64::from(h[i]);
        i += 1;
    }
    acc
}

fn ref_reverse(mut acc: i64, x: &[i16], h: &[i16]) -> i64 {
    let n = x.len().min(h.len());
    let mut i = 0;
    while i < n {
        acc += i64::from(x[x.len() - 1 - i]) * i64::from(h[i]);
        i += 1;
    }
    acc
}

fn ref_ssat_i16(acc: i64, shift: u32) -> i16 {
    let shifted = if shift >= 64 {
        if acc < 0 { -1 } else { 0 }
    } else {
        acc >> shift
    };
    if shifted > i64::from(i16::MAX) {
        i16::MAX
    } else if shifted < i64::from(i16::MIN) {
        i16::MIN
    } else {
        i16::try_from(shifted).unwrap_or(0)
    }
}

/// Запускает набор проверок MAC-ядер (`mac_i16_dual_*`, `ssat_i16`) и паритета ARMv7E-M.
pub fn run<R: crate::TestReporter>(ctx: &mut SuiteContext<'_, R>) {
    let x_buf: [i16; 11] = [
        i16::MIN,
        -16384,
        -1234,
        -1,
        0,
        1,
        777,
        16384,
        i16::MAX,
        -32767,
        2048,
    ];
    let h_buf: [i16; 11] = [
        i16::MIN,
        32767,
        -555,
        1024,
        -1,
        0,
        12345,
        -32768,
        16383,
        -2,
        4096,
    ];
    let init_accs: [i64; 4] = [0, 123_456_789, -987_654_321, 1_i64 << 40];

    // 1. Прямое парное накопление (чётные/нечётные длины и невыровненные смещения)
    ctx.start_case("mac_dual_forward");
    let mut h_fwd = Fnv1a32::new();
    let mut ok_fwd = true;
    for &acc0 in &init_accs {
        for x_off in 0..3 {
            for h_off in 0..3 {
                for len in 0..=8 {
                    let xs = &x_buf[x_off..x_off + len];
                    let hs = &h_buf[h_off..h_off + len];
                    let got = mac_i16_dual_forward(acc0, xs, hs);
                    let exp = ref_forward(acc0, xs, hs);
                    h_fwd.push_i64(got);
                    if got != exp {
                        ok_fwd = false;
                    }
                }
            }
        }
    }
    ctx.finish_case("mac_dual_forward", ok_fwd, h_fwd.finish());

    // 2. Обратное парное накопление (SMLALDX на ARMv7E-M)
    ctx.start_case("mac_dual_reverse");
    let mut h_rev = Fnv1a32::new();
    let mut ok_rev = true;
    for &acc0 in &init_accs {
        for x_off in 0..3 {
            for h_off in 0..3 {
                for len in 0..=8 {
                    let xs = &x_buf[x_off..x_off + len];
                    let hs = &h_buf[h_off..h_off + len];
                    let got = mac_i16_dual_reverse(acc0, xs, hs);
                    let exp = ref_reverse(acc0, xs, hs);
                    h_rev.push_i64(got);
                    if got != exp {
                        ok_rev = false;
                    }
                }
            }
        }
    }
    ctx.finish_case("mac_dual_reverse", ok_rev, h_rev.finish());

    // 3. Эпилог ssat_i16 (SSAT #16 на ARMv7E-M)
    ctx.start_case("mac_ssat_i16");
    let mut h_sat = Fnv1a32::new();
    let mut ok_sat = true;
    let test_accs: [i64; 11] = [
        i64::MIN,
        -(1_i64 << 40),
        -(32769_i64 << 15),
        -(32768_i64 << 15),
        -1,
        0,
        1,
        32767_i64 << 15,
        32768_i64 << 15,
        1_i64 << 40,
        i64::MAX,
    ];
    for &acc in &test_accs {
        for shift in [0_u32, 1, 8, 15, 30, 63, 64, 100] {
            let got = ssat_i16(acc, shift);
            let exp = ref_ssat_i16(acc, shift);
            h_sat.push_i16(got);
            if got != exp {
                ok_sat = false;
            }
        }
    }
    ctx.finish_case("mac_ssat_i16", ok_sat, h_sat.finish());
}
