//! Reference implementations for differential tests. This module is deliberately
 //! hidden from normal API documentation and is only built with `test-support`.
 use super::*;
 macro_rules! reference_signed {
     ($add:ident, $sub:ident, $mul:ident, $div:ident, $neg:ident,
      $ty:ident, $inner:ty, $wide:ty) => {
         pub fn $add<const A: u32, const B: u32>(lhs: $ty<A>, rhs: $ty<B>) -> $ty<A> {
             let rhs_bits = rhs.convert::<A>().bits;
             let value = (lhs.bits as $wide) + (rhs_bits as $wide);
             $ty::<A>::from_wide_saturating(value)
         }
         pub fn $sub<const A: u32, const B: u32>(lhs: $ty<A>, rhs: $ty<B>) -> $ty<A> {
             let rhs_bits = rhs.convert::<A>().bits;
             let value = (lhs.bits as $wide) - (rhs_bits as $wide);
             $ty::<A>::from_wide_saturating(value)
         }
         pub fn $mul<const A: u32, const B: u32>(lhs: $ty<A>, rhs: $ty<B>) -> $ty<A> {
             let product = (lhs.bits as $wide) * (rhs.bits as $wide);
             $ty::<A>::from_wide_saturating(product >> B)
         }
         pub fn $div<const A: u32, const B: u32>(lhs: $ty<A>, rhs: $ty<B>) -> $ty<A> {
             if rhs.bits == 0 {
                 return $ty::<A>::ZERO;
             }
             let wide_lhs = (lhs.bits as $wide) << B;
             let wide_rhs = rhs.bits as $wide;
             if wide_lhs == <$wide>::MIN && wide_rhs == -1 {
                 return $ty::<A>::MAX;
             }
             let result = wide_lhs / wide_rhs;
             $ty::<A>::from_wide_saturating(result)
         }
         pub fn $neg<const FRAC: u32>(value: $ty<FRAC>) -> $ty<FRAC> {
             $ty::<FRAC>::from_bits(value.bits.saturating_neg())
         }
     };
 }
 macro_rules! reference_unsigned {
     ($add:ident, $sub:ident, $mul:ident, $div:ident,
      $ty:ident, $inner:ty, $wide:ty) => {
         pub fn $add<const A: u32, const B: u32>(lhs: $ty<A>, rhs: $ty<B>) -> $ty<A> {
             let rhs_bits = rhs.convert::<A>().bits;
             let value = (lhs.bits as $wide) + (rhs_bits as $wide);
             $ty::<A>::from_wide_saturating(value)
         }
         pub fn $sub<const A: u32, const B: u32>(lhs: $ty<A>, rhs: $ty<B>) -> $ty<A> {
             let rhs_bits = rhs.convert::<A>().bits;
             if lhs.bits >= rhs_bits {
                 $ty::<A>::from_bits(lhs.bits - rhs_bits)
             } else {
                 $ty::<A>::ZERO
             }
         }
         pub fn $mul<const A: u32, const B: u32>(lhs: $ty<A>, rhs: $ty<B>) -> $ty<A> {
             let product = (lhs.bits as $wide) * (rhs.bits as $wide);
             $ty::<A>::from_wide_saturating(product >> B)
         }
         pub fn $div<const A: u32, const B: u32>(lhs: $ty<A>, rhs: $ty<B>) -> $ty<A> {
             if rhs.bits == 0 {
                 return $ty::<A>::ZERO;
             }
             let wide_lhs = (lhs.bits as $wide) << B;
             let result = wide_lhs / (rhs.bits as $wide);
             $ty::<A>::from_wide_saturating(result)
         }
     };
 }
 reference_signed!(add_i8, sub_i8, mul_i8, div_i8, neg_i8, FixedI8, i8, i16);
 reference_unsigned!(add_u8, sub_u8, mul_u8, div_u8, FixedU8, u8, u16);
 reference_signed!(add_i16, sub_i16, mul_i16, div_i16, neg_i16, FixedI16, i16, i32);
 reference_unsigned!(add_u16, sub_u16, mul_u16, div_u16, FixedU16, u16, u32);
 reference_signed!(add_i32, sub_i32, mul_i32, div_i32, neg_i32, FixedI32, i32, i64);
 reference_unsigned!(add_u32, sub_u32, mul_u32, div_u32, FixedU32, u32, u64);
 reference_signed!(add_i64, sub_i64, mul_i64, div_i64, neg_i64, FixedI64, i64, i128);
 reference_unsigned!(add_u64, sub_u64, mul_u64, div_u64, FixedU64, u64, u128);
 // =============================================================================
 // Точные хостовые модели инструкций ARMv7E-M (N-09) по ARMv7-M Architecture Reference Manual
 // =============================================================================
 /// Модель `SMLALD RdLo, RdHi, Rn, Rm`:
 /// `Rd64 = Rd64 + S16(Rn[15:0]) * S16(Rm[15:0]) + S16(Rn[31:16]) * S16(Rm[31:16])` (mod 2^64).
 /// Не модифицирует `APSR`/`Q`.
 #[inline]
 pub fn model_smlald(acc: i64, rn: u32, rm: u32) -> i64 {
     let rn_lo = (rn as u16) as i16 as i64;
     let rn_hi = ((rn >> 16) as u16) as i16 as i64;
     let rm_lo = (rm as u16) as i16 as i64;
     let rm_hi = ((rm >> 16) as u16) as i16 as i64;
     acc.wrapping_add(rn_lo * rm_lo + rn_hi * rm_hi)
 }
 /// Модель `SMLALDX RdLo, RdHi, Rn, Rm`:
 /// `Rd64 = Rd64 + S16(Rn[15:0]) * S16(Rm[31:16]) + S16(Rn[31:16]) * S16(Rm[15:0])` (mod 2^64).
 /// Не модифицирует `APSR`/`Q`.
 #[inline]
 pub fn model_smlaldx(acc: i64, rn: u32, rm: u32) -> i64 {
     let rn_lo = (rn as u16) as i16 as i64;
     let rn_hi = ((rn >> 16) as u16) as i16 as i64;
     let rm_lo = (rm as u16) as i16 as i64;
     let rm_hi = ((rm >> 16) as u16) as i16 as i64;
     acc.wrapping_add(rn_lo * rm_hi + rn_hi * rm_lo)
 }
 /// Модель `SSAT Rd, #sat_bits, Rn` (`1 <= sat_bits <= 32`).
 /// Возвращает `(результат, q_saturated)`. Модифицирует флаг `Q` при насыщении.
 #[inline]
 pub fn model_ssat(val: i32, sat_bits: u32) -> (i32, bool) {
     assert!((1..=32).contains(&sat_bits));
     let min = -(1_i64 << (sat_bits - 1));
     let max = (1_i64 << (sat_bits - 1)) - 1;
     let v = val as i64;
     if v > max {
         (max as i32, true)
     } else if v < min {
         (min as i32, true)
     } else {
         (val, false)
     }
 }
 /// Модель `QADD Rd, Rn, Rm`: знаковое 32-битное сложение с насыщением.
 /// Возвращает `(результат, q_saturated)`. Модифицирует флаг `Q` при насыщении.
 #[inline]
 pub fn model_qadd(rn: i32, rm: i32) -> (i32, bool) {
     let sum = (rn as i64) + (rm as i64);
     if sum > (i32::MAX as i64) {
         (i32::MAX, true)
     } else if sum < (i32::MIN as i64) {
         (i32::MIN, true)
     } else {
         (sum as i32, false)
     }
 }
 /// Хостовая модель прямого MAC поверх `model_smlald` и `read_unaligned::<u32>`.
 #[inline]
 pub fn model_mac_i16_dual_forward(mut acc: i64, x: &[i16], h: &[i16]) -> i64 {
     let n = x.len().min(h.len());
     let x_chunks = x[..n].chunks_exact(2);
     let h_chunks = h[..n].chunks_exact(2);
     let x_rem = x_chunks.remainder();
     let h_rem = h_chunks.remainder();
     for (xp, hp) in x_chunks.zip(h_chunks) {
         let rn = unsafe { core::ptr::read_unaligned(xp.as_ptr().cast::<u32>()) }.to_le();
         let rm = unsafe { core::ptr::read_unaligned(hp.as_ptr().cast::<u32>()) }.to_le();
         acc = model_smlald(acc, rn, rm);
     }
     if let (Some(&xt), Some(&ht)) = (x_rem.first(), h_rem.first()) {
         acc = acc.wrapping_add((xt as i64) * (ht as i64));
     }
     acc
 }
 /// Хостовая модель обратного MAC поверх `model_smlaldx` и `read_unaligned::<u32>`.
 #[inline]
 pub fn model_mac_i16_dual_reverse(mut acc: i64, x: &[i16], h: &[i16]) -> i64 {
     let n = x.len().min(h.len());
     let x_tail = &x[x.len() - n..];
     let h_head = &h[..n];
     let x_chunks = x_tail.rchunks_exact(2);
     let h_chunks = h_head.chunks_exact(2);
     let x_rem = x_chunks.remainder();
     let h_rem = h_chunks.remainder();
     for (xp, hp) in x_chunks.zip(h_chunks) {
         let rn = unsafe { core::ptr::read_unaligned(xp.as_ptr().cast::<u32>()) }.to_le();
         let rm = unsafe { core::ptr::read_unaligned(hp.as_ptr().cast::<u32>()) }.to_le();
         acc = model_smlaldx(acc, rn, rm);
     }
     if let (Some(&xt), Some(&ht)) = (x_rem.first(), h_rem.first()) {
         acc = acc.wrapping_add((xt as i64) * (ht as i64));
     }
     acc
 }
 /// Хостовая модель эпилога `ssat_i16` поверх `model_ssat(..., 16)`.
 #[inline]
 pub fn model_ssat_i16(acc: i64, shift: u32) -> (i16, bool) {
     let shifted = if shift >= 64 {
         if acc < 0 { -1 } else { 0 }
     } else {
         acc >> shift
     };
     let clamped_i32 = if shifted > (i32::MAX as i64) {
         i32::MAX
     } else if shifted < (i32::MIN as i64) {
         i32::MIN
     } else {
         shifted as i32
     };
     let (sat, q) = model_ssat(clamped_i32, 16);
     (sat as i16, q || shifted != (clamped_i32 as i64))
 }
 // =============================================================================
 // Независимые точные эталоны степени и корня для дифференциальных тестов.
 // Вычисляют результат прямо в u128, без обращения к ядрам `power`.
 // =============================================================================
 fn ref_ceiling(bits: u32, signed: bool, negative: bool) -> u128 {
     if signed {
         if negative { 1u128 << (bits - 1) } else { (1u128 << (bits - 1)) - 1 }
     } else if bits >= 128 {
         u128::MAX
     } else {
         (1u128 << bits) - 1
     }
 }
 fn ref_one(bits: u32, signed: bool, frac: u32) -> i128 {
     if frac >= bits || (signed && frac == bits - 1) {
         ref_ceiling(bits, signed, false) as i128
     } else {
         1i128 << frac
     }
 }
 /// Точный эталон `pow`: `mag^exp` в `u128` при `exp * bits <= 128`, иначе `None`.
 ///
 /// Возвращает пол точного результата с насыщением по границам формата. Знак
 /// выделяется отдельно, поэтому усечение модуля совпадает с семантикой ядра.
 pub fn ref_pow_exact(raw: i128, frac: u32, exp: u32, bits: u32, signed: bool) -> Option<i128> {
     if exp == 0 {
         return Some(ref_one(bits, signed, frac));
     }
     if exp == 1 || raw == 0 {
         return Some(raw);
     }
     if (exp as u64) * (bits as u64) > 128 {
         return None;
     }
     let negative = raw < 0 && (exp & 1 == 1);
     let mag = if raw < 0 { (-raw) as u128 } else { raw as u128 };
     let mut p = 1u128;
     for _ in 0..exp {
         p *= mag;
     }
     let shifted = p >> ((exp - 1) * frac);
     let ceiling = ref_ceiling(bits, signed, negative);
     let m = if shifted > ceiling { ceiling } else { shifted };
     Some(if negative { -(m as i128) } else { m as i128 })
 }
 /// Точный эталон `root`: двоичный поиск по целевой сетке, когда радикал `R` и
 /// `r^n` помещаются в `u128` (`frac*(n-1)+bits <= 128` и `n*bits <= 128`).
 pub fn ref_root_exact(raw: i128, frac: u32, n: u32, bits: u32, signed: bool) -> Option<i128> {
     if n == 0 {
         return Some(0);
     }
     if n == 1 {
         return Some(raw);
     }
     if raw <= 0 {
         return Some(0);
     }
     let e = (frac as u64) * ((n - 1) as u64);
     if e + (bits as u64) > 128 || (n as u64) * (bits as u64) > 128 {
         return None;
     }
     let radix = (raw as u128) << e;
     let max = ref_ceiling(bits, signed, false);
     let mut lo = 0u128;
     let mut hi = max + 1;
     while lo + 1 < hi {
         let mid = (lo + hi) / 2;
         let mut p = 1u128;
         for _ in 0..n {
             p *= mid;
         }
         if p <= radix {
             lo = mid;
         } else {
             hi = mid;
         }
     }
     Some(lo as i128)
 }
 /// Полное условие точного квадратного корня: `r^2 <= raw<<frac < (r+1)^2`.
 ///
 /// При `r == max_pos` верхняя граница не проверяется: большее значение уже
 /// непредставимо (насыщение корня до `MAX`).
 pub fn sqrt_condition_holds(raw: i128, frac: u32, r: u128, max_pos: u128) -> bool {
     if raw < 0 {
         return r == 0;
     }
     let radix = (raw as u128) << frac;
     let lower_ok = match r.checked_mul(r) {
         Some(v) => v <= radix,
         None => false,
     };
     let upper_ok = if r >= max_pos {
         true
     } else {
         match (r + 1).checked_mul(r + 1) {
             Some(v) => v > radix,
             None => true,
         }
     };
     lower_ok && upper_ok
 }
