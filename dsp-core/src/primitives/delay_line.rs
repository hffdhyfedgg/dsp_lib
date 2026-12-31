//! Не поддерживается.
//! В текущей реализации структура бесполезна.
//!  TODO:
//! Необходимо выделить в трейт, сделать универсальной для любой коллекции или кольцевой коллекции.

use crate::operations::{dot_i16f15_reverse_slices, dot_wide_reverse_slices};
use crate::pipeline::{SliceStage, Stage};
use core::marker::PhantomData;
use core::num::NonZeroUsize;
use core::ptr::NonNull;
use fixed::{FixedBits, GradedMul, Square, I16F15, U32F30};
use ring_buf::CBuf2N;

// =============================================================================
// DelayLine (тонкая обёртка над CBuf2N без runtime-проверок)
// =============================================================================

/// Линия задержки поверх `CBuf2N<T>`.
#[repr(C)]
pub struct DelayLine<T> {
    buf: CBuf2N<T>,
    delay: isize,
}

impl<T> DelayLine<T> {
    /// Создаёт линию задержки с фиксированным смещением `delay` (`delay < buf.size()`).
    #[inline]
    pub const fn new(buf: CBuf2N<T>, delay: usize) -> Self {
        Self {
            buf,
            delay: delay as isize,
        }
    }

    #[inline(always)]
    pub fn buffer(&self) -> &CBuf2N<T> {
        &self.buf
    }

    #[inline(always)]
    pub fn buffer_mut(&mut self) -> &mut CBuf2N<T> {
        &mut self.buf
    }
}

impl<T: Copy> Stage<T> for DelayLine<T> {
    type Out = T;

    #[inline(always)]
    fn step(&mut self, input: T) -> T {
        self.buf.push(input);
        *self.buf.get(self.delay)
    }
}
