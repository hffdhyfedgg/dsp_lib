//! Смешанные реализации скалярного произведения (`CapVec` ↔ `CBuf2N`) поверх `FixedBits` и `GradedMul`.

use crate::capvec::CapVec;
use crate::operations::mac::{dot_wide_reverse_slices, finish_wide_mac};
use crate::operations::traits::DotProduct;
use fixed::{FixedBits, GradedMul};
use ring_buf::CBuf2N;

impl<T, U> DotProduct<CBuf2N<U>> for CapVec<T>
where
    T: FixedBits + GradedMul<U, Acc = i64>,
    U: FixedBits,
{
    type Output = T;

    #[inline]
    fn dot(&self, other: &CBuf2N<U>) -> T {
        let mut acc: i64 = 0;
        for (&a, &b) in self.iter().zip(other.iter()) {
            acc += a.mul_wide(b);
        }
        finish_wide_mac::<T, U>(acc)
    }
}

impl<T, U> DotProduct<CapVec<U>> for CBuf2N<T>
where
    T: FixedBits + GradedMul<U, Acc = i64>,
    U: FixedBits,
{
    type Output = T;

    #[inline]
    fn dot(&self, other: &CapVec<U>) -> T {
        let (older, newer) = self.as_slices();
        dot_wide_reverse_slices(older, newer, other.as_slice())
    }
}

#[cfg(test)]
mod mixed_tests {
    use super::*;
    use fixed::{FixedI32, I16F12, I16F15};

    fn f(n: i32) -> FixedI32<16> {
        FixedI32::from_int(n)
    }
    fn cap<T>(storage: &mut [T], len: usize) -> CapVec<T> {
        unsafe { CapVec::from_raw_parts(storage.as_mut_ptr(), len, storage.len()) }
    }

    #[test]
    fn test_dot_capvec_cbuf2n_and_reverse() {
        let mut cv = [f(1), f(2), f(3)];
        let mut storage = [f(0); 4];
        let chronology = [f(3), f(4), f(5), f(6)];
        let ring = unsafe { CBuf2N::from_slice(storage.as_mut_ptr(), &chronology).unwrap() };
        assert_eq!(cap(&mut cv, 3).dot(&ring), f(28));
        assert_eq!(ring.dot(&cap(&mut cv, 3)), f(28));
    }

    #[test]
    fn test_dot_registered_catalog_pairs() {
        // I16F15 x I16F15 (зарегистрированная пара каталога GradedMul, N-01)
        let mut cv15 = [I16F15::from_bits(1 << 14)]; // 0.5
        let mut storage15 = [I16F15::ZERO; 1];
        let ring15 =
            unsafe { CBuf2N::from_slice(storage15.as_mut_ptr(), &[I16F15::from_bits(1 << 14)]).unwrap() };
        assert_eq!(cap(&mut cv15, 1).dot(&ring15), I16F15::from_bits(1 << 13)); // 0.25

        // I16F12 x I16F12
        let mut cv12 = [I16F12::from_int(2)];
        let mut storage12 = [I16F12::ZERO; 1];
        let ring12 =
            unsafe { CBuf2N::from_slice(storage12.as_mut_ptr(), &[I16F12::from_int(3)]).unwrap() };
        assert_eq!(cap(&mut cv12, 1).dot(&ring12), I16F12::from_int(6));
    }
}
