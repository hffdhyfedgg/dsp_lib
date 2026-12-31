//! Широкое MAC-ядро (Multiply-Accumulate) поверх каталога `fixed::GradedMul` и `fixed::mac`.
//!
//! Горячие ядра работают строго в 64-битном накопителе (`i64`, без 128-битной арифметики, `N-05`):
//! `y = sat( (sum_k lhs[k].mul_wide(rhs[k])) >> SHIFT )`,
//! где `SHIFT` свёрнут в локальную константу (`N-02`), а сдвиг и насыщение выполняются
//! ровно один раз в эпилоге (`A-09`, `A-11`).

use fixed::{mac, FixedBits, GradedMul, I16F15};

/// Единый эпилог 64-битного MAC-ядра (`A-09`, `A-11`, `N-03`):
/// однократный арифметический сдвиг вправо к `-infinity` и однократное насыщение в `Lhs`.
#[inline(always)]
pub(crate) fn finish_wide_mac<Lhs, Rhs>(acc: i64) -> Lhs
where
    Lhs: FixedBits + GradedMul<Rhs, Acc = i64>,
    Rhs: FixedBits,
{
    let shift: u32 = const {
        assert!(<Lhs as GradedMul<Rhs>>::PRODUCT_FRAC >= Lhs::FRAC);
        <Lhs as GradedMul<Rhs>>::PRODUCT_FRAC - Lhs::FRAC
    };
    let shifted = if shift >= 64 {
        if acc < 0 { -1 } else { 0 }
    } else {
        acc >> shift
    };
    Lhs::from_i64_saturating(shifted)
}

/// Скалярное произведение двух прямых срезов (индекс `0` к индексу `0`) поверх `GradedMul`.
#[inline]
pub fn dot_wide<Lhs, Rhs>(lhs: &[Lhs], rhs: &[Rhs]) -> Lhs
where
    Lhs: FixedBits + GradedMul<Rhs, Acc = i64>,
    Rhs: FixedBits,
{
    let n = lhs.len().min(rhs.len());
    let mut acc: i64 = 0;
    let mut i = 0;
    while i < n {
        acc += lhs[i].mul_wide(rhs[i]);
        i += 1;
    }
    finish_wide_mac::<Lhs, Rhs>(acc)
}

/// Скалярное произведение кольцевого буфера (два хронологических сегмента `older`, `newer`
/// из `CBuf2N::as_slices()`) и фильтра `filter`, где `filter[0]` соответствует
/// **самому свежему** отсчёту (`newer.last()`).
#[inline]
pub fn dot_wide_reverse_slices<Lhs, Rhs>(older: &[Lhs], newer: &[Lhs], filter: &[Rhs]) -> Lhs
where
    Lhs: FixedBits + GradedMul<Rhs, Acc = i64>,
    Rhs: FixedBits,
{
    let mut acc: i64 = 0;
    let mut f_idx = 0usize;
    let f_len = filter.len();

    let mut i = newer.len();
    while i > 0 && f_idx < f_len {
        i -= 1;
        acc += newer[i].mul_wide(filter[f_idx]);
        f_idx += 1;
    }

    let mut j = older.len();
    while j > 0 && f_idx < f_len {
        j -= 1;
        acc += older[j].mul_wide(filter[f_idx]);
        f_idx += 1;
    }

    finish_wide_mac::<Lhs, Rhs>(acc)
}

/// Специализированный быстрый путь для `i16` поверх `fixed::mac::mac_i16_dual_reverse` (`SMLALDX` на ARMv7E-M).
///
/// Декомпозиция кольца в переносимом коде (`N-08`, `A-14`): сначала `newer` с конца,
/// затем `older` с конца; скалярный хвост <= 1 элемента на сегмент, пролог отменён;
/// сдвиг и насыщение — ровно один раз в эпилоге `ssat_i16`.
#[inline]
pub fn dot_i16_reverse_slices(older: &[i16], newer: &[i16], filter: &[i16], shift: u32) -> i16 {
    let mut acc: i64 = 0;
    let used_newer = newer.len().min(filter.len());
    acc = mac::mac_i16_dual_reverse(acc, newer, &filter[..used_newer]);
    let rem_filter = &filter[used_newer..];
    if !rem_filter.is_empty() {
        acc = mac::mac_i16_dual_reverse(acc, older, rem_filter);
    }
    mac::ssat_i16(acc, shift)
}

/// Специализированная свёртка двух сегментов кольца для `I16F15` через `dot_i16_reverse_slices`.
///
/// Опирается на `#[repr(transparent)]` для `I16F15` поверх `i16` (`A-13`, `S-10`).
#[inline]
pub fn dot_i16f15_reverse_slices(older: &[I16F15], newer: &[I16F15], filter: &[I16F15]) -> I16F15 {
    const {
        assert!(core::mem::size_of::<I16F15>() == core::mem::size_of::<i16>());
        assert!(core::mem::align_of::<I16F15>() == core::mem::align_of::<i16>());
    }
    // SAFETY: I16F15 помечен #[repr(transparent)] над i16, раскладка и выравнивание идентичны.
    let (older_raw, newer_raw, filter_raw) = unsafe {
        (
            core::slice::from_raw_parts(older.as_ptr().cast::<i16>(), older.len()),
            core::slice::from_raw_parts(newer.as_ptr().cast::<i16>(), newer.len()),
            core::slice::from_raw_parts(filter.as_ptr().cast::<i16>(), filter.len()),
        )
    };
    I16F15::from_bits(dot_i16_reverse_slices(
        older_raw,
        newer_raw,
        filter_raw,
        I16F15::FRAC,
    ))
}

/// Целочисленное усреднение 64-битного аккумулятора по ненулевому количеству элементов `count`
/// (сдвиг для степеней двойки, холодное целочисленное деление для остальных значений, `N-05`).
#[inline]
pub fn average_raw_div<T: FixedBits>(acc: i64, count: usize) -> T {
    if count == 0 {
        return T::default();
    }
    let avg = if count.is_power_of_two() {
        acc >> count.trailing_zeros()
    } else {
        acc / (count as i64)
    };
    T::from_i64_saturating(avg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixed::I16F15;
    use ring_buf::CBuf2N;

    #[test]
    fn test_diff_smlaldx_ring_split_odd_asymmetric() {
        let mut storage = [0_i16; 8];
        let mut ring = unsafe {
            CBuf2N::from_slice(storage.as_mut_ptr(), &[10, 20, 30, 40, 50, 60, 70, 80]).unwrap()
        };
        ring.push(90);
        ring.push(100);
        ring.push(110);

        let filter: [i16; 5] = [1, -2, 3, -5, 7];
        let (older, newer) = ring.as_slices();
        let got = dot_i16_reverse_slices(older, newer, &filter, 0);

        let mut expected: i64 = 0;
        for (k, &h) in filter.iter().enumerate() {
            expected += (*ring.get(k as isize) as i64) * (h as i64);
        }
        assert_eq!(got as i64, expected);

        let mut f_storage = [I16F15::ZERO; 8];
        let mut f_ring = unsafe { CBuf2N::from_raw_parts(f_storage.as_mut_ptr(), 8).unwrap() };
        for v in [10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110] {
            f_ring.push(I16F15::from_bits(v));
        }
        let f_filter = [
            I16F15::from_bits(1),
            I16F15::from_bits(-2),
            I16F15::from_bits(3),
            I16F15::from_bits(-5),
            I16F15::from_bits(7),
        ];
        let (fo, fn_) = f_ring.as_slices();
        let got_fixed = dot_wide_reverse_slices(fo, fn_, &f_filter);
        let got_fast = dot_i16f15_reverse_slices(fo, fn_, &f_filter);
        let expected_fixed = I16F15::from_bits((expected >> 15) as i16);
        assert_eq!(got_fixed, expected_fixed);
        assert_eq!(got_fast, expected_fixed);
    }
}
