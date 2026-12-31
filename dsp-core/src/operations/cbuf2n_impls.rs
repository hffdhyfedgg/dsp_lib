//! Реализации алгебраических операций для `CBuf2N` поверх `FixedBits`, `GradedMul` и `as_slices()`.

use crate::capvec::CapVec;
use crate::operations::mac::{average_raw_div, dot_wide_reverse_slices, finish_wide_mac};
use crate::operations::traits::{Convolution, DotProduct, MovingAverage, Projections, SampleWindow};
use core::num::NonZeroUsize;
use fixed::{FixedBits, GradedMul};
use ring_buf::CBuf2N;

impl<T> SampleWindow<T> for CBuf2N<T> {
    #[inline]
    fn window_len(&self) -> usize {
        self.size()
    }

    #[inline]
    fn sample_at(&self, lag: usize) -> Option<&T> {
        if lag >= self.size() {
            None
        } else {
            Some(self.get(lag as isize))
        }
    }
}

impl<T, U> DotProduct<CBuf2N<U>> for CBuf2N<T>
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

impl<T, Basis, OutType> Projections<Basis, CapVec<OutType>> for CBuf2N<T>
where
    CBuf2N<T>: DotProduct<Basis, Output = OutType>,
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

impl<T> Convolution<[T], CBuf2N<T>> for CBuf2N<T>
where
    T: FixedBits + GradedMul<T, Acc = i64>,
{
    /// Свёртка по срезу коэффициентов: `filter[0]` соответствует самому свежему отсчёту.
    #[inline]
    fn convolve(&self, filter: &[T], output: &mut CBuf2N<T>) {
        let (older, newer) = self.as_slices();
        let y = dot_wide_reverse_slices(older, newer, filter);
        output.push(y);
    }
}

impl<T> Convolution<CapVec<T>, CBuf2N<T>> for CBuf2N<T>
where
    T: FixedBits + GradedMul<T, Acc = i64>,
{
    /// Свёртка по фильтру в `CapVec`: `filter[0]` соответствует самому свежему отсчёту.
    #[inline]
    fn convolve(&self, filter: &CapVec<T>, output: &mut CBuf2N<T>) {
        let (older, newer) = self.as_slices();
        let y = dot_wide_reverse_slices(older, newer, filter.as_slice());
        output.push(y);
    }
}

impl<T: FixedBits> MovingAverage for CBuf2N<T> {
    type Output = T;

    #[inline]
    fn moving_average(&self, window_size: NonZeroUsize) -> T {
        let mut acc: i64 = 0;
        let mut count: usize = 0;
        for value in self.iter().take(window_size.get()) {
            acc += value.to_i64();
            count += 1;
        }
        average_raw_div(acc, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixed::FixedI32;

    fn f(n: i32) -> FixedI32<16> {
        FixedI32::from_int(n)
    }

    #[test]
    fn test_cbuf2n_convolve_asymmetric_with_wrap() {
        let mut sig_storage = [f(0); 4];
        let mut signal = unsafe {
            CBuf2N::from_slice(sig_storage.as_mut_ptr(), &[f(1), f(2), f(3), f(4)]).unwrap()
        };
        signal.push(f(5));
        signal.push(f(6));

        let mut filter_storage = [f(1), f(2), f(3), f(0)];
        let filter = unsafe { CapVec::from_raw_parts(filter_storage.as_mut_ptr(), 3, 4) };
        let mut out_storage = [f(0); 4];
        let mut output = unsafe { CBuf2N::from_raw_parts(out_storage.as_mut_ptr(), 4).unwrap() };

        signal.convolve(&filter, &mut output);
        assert_eq!(output[0], f(28));
    }

    #[test]
    fn test_cbuf2n_moving_average() {
        let mut storage = [f(0); 4];
        let mut buf = unsafe {
            CBuf2N::from_slice(storage.as_mut_ptr(), &[f(10), f(20), f(30), f(40)]).unwrap()
        };
        buf.push(f(50));
        assert_eq!(buf.moving_average(NonZeroUsize::new(3).unwrap()), f(40));
        assert_eq!(buf.moving_average(NonZeroUsize::new(4).unwrap()), f(35));
    }
}
