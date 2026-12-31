//! Реализации алгебраических операций для `CapVec` поверх `FixedBits` и `GradedMul` (`N-05`).

use crate::capvec::CapVec;
use crate::operations::mac::{average_raw_div, dot_wide, finish_wide_mac};
use crate::operations::traits::{Convolution, DotProduct, MovingAverage, Projections, SampleWindow};
use core::num::NonZeroUsize;
use fixed::{FixedBits, GradedMul};

impl<T> SampleWindow<T> for CapVec<T> {
    #[inline]
    fn window_len(&self) -> usize {
        self.len()
    }

    #[inline]
    fn sample_at(&self, lag: usize) -> Option<&T> {
        let len = self.len();
        if lag >= len {
            None
        } else {
            self.get(len - 1 - lag)
        }
    }
}

impl<T, U> DotProduct<CapVec<U>> for CapVec<T>
where
    T: FixedBits + GradedMul<U, Acc = i64>,
    U: FixedBits,
{
    type Output = T;

    #[inline]
    fn dot(&self, other: &CapVec<U>) -> T {
        dot_wide(self.as_slice(), other.as_slice())
    }
}

impl<T, Basis, OutType> Projections<Basis, CapVec<OutType>> for CapVec<T>
where
    CapVec<T>: DotProduct<Basis, Output = OutType>,
    OutType: Copy,
{
    #[inline]
    fn projections(&self, bases: &[Basis], output: &mut CapVec<OutType>) {
        output.clear();
        for basis in bases {
            if output.try_push(self.dot(basis)).is_err() {
                break;
            }
        }
    }
}

impl<T, Filter> Convolution<Filter, CapVec<T>> for CapVec<T>
where
    for<'a> &'a Filter: IntoIterator<Item = &'a T>,
    T: FixedBits + GradedMul<T, Acc = i64>,
{
    /// Свёртка `CapVec`: `h[0]` соответствует самому свежему элементу (`self[len - 1]`).
    #[inline]
    fn convolve(&self, filter: &Filter, output: &mut CapVec<T>) {
        let mut acc: i64 = 0;
        for (&x, &h) in self.iter().rev().zip(filter.into_iter()) {
            acc += x.mul_wide(h);
        }
        let _ = output.try_push(finish_wide_mac::<T, T>(acc));
    }
}

impl<T: FixedBits> MovingAverage for CapVec<T> {
    type Output = T;

    #[inline]
    fn moving_average(&self, window_size: NonZeroUsize) -> T {
        let mut acc: i64 = 0;
        let mut count: usize = 0;
        for value in self.iter().rev().take(window_size.get()) {
            acc += value.to_i64();
            count += 1;
        }
        average_raw_div(acc, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixed::{FixedI32, FixedI64, I16F15};

    fn vec<T>(storage: &mut [T], len: usize) -> CapVec<T> {
        unsafe { CapVec::from_raw_parts(storage.as_mut_ptr(), len, storage.len()) }
    }
    fn f(n: i32) -> FixedI32<16> {
        FixedI32::from_int(n)
    }

    #[test]
    fn test_dot_empty_and_equal() {
        let mut a = [f(0); 2];
        let mut b = [f(0); 2];
        assert_eq!(vec(&mut a, 0).dot(&vec(&mut b, 0)), FixedI32::<16>::ZERO);

        let mut c = [f(1), f(2), f(3)];
        let mut d = [f(4), f(5), f(6)];
        assert_eq!(vec(&mut c, 3).dot(&vec(&mut d, 3)), f(32));
    }

    #[test]
    fn test_dot_wide_no_intermediate_saturation() {
        let three_quarters = I16F15::from_bits(24576);
        let neg_three_quarters = I16F15::from_bits(-24576);
        let half = I16F15::from_bits(16384);
        let mut a = [three_quarters, three_quarters, neg_three_quarters];
        let mut b = [half, half, half];
        let res = vec(&mut a, 3).dot(&vec(&mut b, 3));
        assert_eq!(res, I16F15::from_bits(12288));
    }

    #[test]
    fn test_convolve_asymmetric_newest_first() {
        let mut s = [f(10), f(20), f(30), f(40)];
        let h = [f(1), f(2), f(3)];
        let mut o = [f(0); 1];
        vec(&mut s, 4).convolve(&h, &mut vec(&mut o, 0));
        assert_eq!(o[0], f(160));
    }

    #[test]
    fn test_moving_average_large_window_and_nonzero() {
        let mut a = [f(10), f(20), f(30), f(40)];
        let v = vec(&mut a, 4);
        assert_eq!(v.moving_average(NonZeroUsize::new(1).unwrap()), f(40));
        assert_eq!(v.moving_average(NonZeroUsize::new(4).unwrap()), f(25));
        assert_eq!(v.moving_average(NonZeroUsize::new(1024).unwrap()), f(25));
    }

    #[test]
    fn test_accumulator_bitwidth_rules() {
        let n = 16usize;
        let sample = I16F15::MAX;
        let mut sum: i64 = 0;
        for _ in 0..n {
            sum += sample.to_i64();
        }
        assert_eq!(sum, 16 * (i16::MAX as i64));

        let mut energy: i64 = 0;
        for _ in 0..n {
            let s = i16::MIN as i64;
            energy += s * s;
        }
        assert_eq!(energy, 16_i64 * 32768_i64 * 32768_i64);
        let _acc_ok = FixedI64::<30>::from_bits(energy);
    }
}
