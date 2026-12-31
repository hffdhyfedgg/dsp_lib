//! Общий интерфейс кольцевых буферов.
//!
//! Весь интерфейс вынесен сюда, чтобы его можно было переиспользовать для других
//! реализаций. Трейт рассчитан **только на статическую диспетчеризацию**.

use core::iter::FusedIterator;
use core::slice;

use crate::error::{CBufError, CBufResult};

// !!!!
// ВАЖНО: мы отказались от verus сейчас -- verus это не используемый код. Я его оставляю на будущее, когда мы снова вернёмся к формальной верификации кода!
// !!!!
// Ghost-импорты для контрактов трейта.
#[cfg(any(verus_only, feature = "verus"))]
use crate::verify::{is_power_of_two, phys_index_math};

#[cfg(any(verus_only, feature = "verus"))]
use vstd::prelude::*;

#[cfg(any(verus_only, feature = "verus"))]
verus! {

pub trait RingBuffer {
    type Item;
    type Iter<'a>: Iterator<Item = &'a Self::Item>
        + DoubleEndedIterator
        + ExactSizeIterator
        + FusedIterator
    where
        Self: 'a;
    type IterMut<'a>: Iterator<Item = &'a mut Self::Item>
        + DoubleEndedIterator
        + ExactSizeIterator
        + FusedIterator
    where
        Self: 'a;

    // =========================================================================
    // Примитивы, которые обязана определить конкретная реализация
    // =========================================================================

    /// Создаёт кольцевой буфер поверх неинициализированной внешней памяти.
    ///
    /// # Safety
    /// * `ptr` валиден для записи `size * size_of::<T>()` байт и выровнен для `T`.
    /// * Чтение до полного заполнения (`size` вызовов `push`) — неопределённое поведение (UB).
    unsafe fn from_raw_uninit(ptr: *mut Self::Item, size: usize) -> CBufResult<Self>
    where
        Self: Sized;

    fn into_raw_parts(self) -> (*mut Self::Item, usize, usize)
    where
        Self: Sized;

    fn mask(&self) -> (m: usize)
        ensures
            m < usize::MAX,
            is_power_of_two(m as int + 1);

    fn head(&self) -> (h: usize)
        ensures
            h <= self.mask();

    fn as_ptr(&self) -> *const Self::Item;
    fn as_mut_ptr(&mut self) -> *mut Self::Item;

    fn push(&mut self, item: Self::Item);
    fn clear(&mut self);
    fn iter(&self) -> Self::Iter<'_>;
    fn iter_mut(&mut self) -> Self::IterMut<'_>;

    // =========================================================================
    // Размер и состояние
    // =========================================================================

    #[inline(always)]
    fn size(&self) -> (s: usize)
        ensures
            s as int == self.mask() as int + 1,
    {
        self.mask().wrapping_add(1)
    }

    #[inline(always)]
    fn len(&self) -> usize {
        self.size()
    }

    #[inline(always)]
    fn is_empty(&self) -> bool {
        false
    }

    #[inline(always)]
    fn is_full(&self) -> bool {
        true
    }

    #[inline(always)]
    fn oldest_index(&self) -> (idx: usize)
        ensures
            idx == (self.head().wrapping_add(1) & self.mask()),
    {
        self.head().wrapping_add(1) & self.mask()
    }

    // =========================================================================
    // Индексация
    // =========================================================================

    #[inline(always)]
    fn phys_index(&self, index: isize) -> (p: usize)
        ensures
            p as int == phys_index_math(self.head() as int, self.mask() as int, index as int),
    {
        self.head().wrapping_sub(index as usize) & self.mask()
    }

    // =========================================================================
    // Срезы
    // =========================================================================

    #[inline]
    #[cfg_attr(verus_only, verifier::external_body)]
    fn as_slices(&self) -> (&[Self::Item], &[Self::Item]) {
        let start = self.oldest_index();
        let size = self.size();
        let first = size.wrapping_sub(start);
        unsafe {
            (
                slice::from_raw_parts(self.as_ptr().add(start), first),
                slice::from_raw_parts(self.as_ptr(), size.wrapping_sub(first)),
            )
        }
    }

    #[inline]
    #[cfg_attr(verus_only, verifier::external_body)]
    fn as_slices_mut(&mut self) -> (&mut [Self::Item], &mut [Self::Item]) {
        let start = self.oldest_index();
        let size = self.size();
        let first = size.wrapping_sub(start);
        unsafe {
            (
                slice::from_raw_parts_mut(self.as_mut_ptr().add(start), first),
                slice::from_raw_parts_mut(self.as_mut_ptr(), size.wrapping_sub(first)),
            )
        }
    }

    // =========================================================================
    // Конструкторы
    // =========================================================================

    #[inline]
    unsafe fn from_raw_parts(ptr: *mut Self::Item, size: usize) -> CBufResult<Self>
    where
        Self: Sized,
    {
        unsafe { Self::from_raw_uninit(ptr, size) }
    }

    #[inline]
    unsafe fn from_elem(ptr: *mut Self::Item, size: usize, val: &Self::Item) -> CBufResult<Self>
    where
        Self: Sized,
        Self::Item: Clone,
    {
        let buf = unsafe { Self::from_raw_uninit(ptr, size)? };
        unsafe {
            (0..size)
                .map(|i| ptr.add(i))
                .for_each(|slot| slot.write(val.clone()));
        }
        Ok(buf)
    }

    #[inline]
    unsafe fn from_slice(ptr: *mut Self::Item, src: &[Self::Item]) -> CBufResult<Self>
    where
        Self: Sized,
        Self::Item: Clone,
    {
        let size = src.len();
        let buf = unsafe { Self::from_raw_uninit(ptr, size)? };
        unsafe {
            (0..size)
                .map(|i| ptr.add(i))
                .zip(src.iter())
                .for_each(|(slot, v)| slot.write(v.clone()));
        }
        Ok(buf)
    }

    // =========================================================================
    // Методы коллекций
    // =========================================================================

    #[inline]
    fn for_each<F>(&self, f: F)
    where
        F: FnMut(&Self::Item),
    {
        self.iter().for_each(f)
    }

    #[inline]
    fn for_each_mut<F>(&mut self, f: F)
    where
        F: FnMut(&mut Self::Item),
    {
        self.iter_mut().for_each(f)
    }

    #[inline]
    fn zip<U, I, F>(&self, other: I, mut f: F)
    where
        I: IntoIterator<Item = U>,
        F: FnMut(&Self::Item, U),
    {
        self.iter().zip(other).for_each(|(a, b)| f(a, b))
    }

    #[inline]
    fn fold<B, F>(&self, init: B, f: F) -> B
    where
        F: FnMut(B, &Self::Item) -> B,
    {
        self.iter().fold(init, f)
    }

    #[inline]
    fn all<F>(&self, f: F) -> bool
    where
        F: FnMut(&Self::Item) -> bool,
    {
        self.iter().all(f)
    }

    #[inline]
    fn any<F>(&self, f: F) -> bool
    where
        F: FnMut(&Self::Item) -> bool,
    {
        self.iter().any(f)
    }

    #[inline]
    fn clear_with(&mut self, val: &Self::Item)
    where
        Self::Item: Clone,
    {
        self.iter_mut().for_each(|slot| *slot = val.clone());
        self.clear();
    }

    #[inline]
    fn check_size(size: usize) -> CBufResult<()> {
        if size == 0 {
            return Err(CBufError::CapacityZero);
        }
        if !size.is_power_of_two() {
            return Err(CBufError::NotPowerOfTwo);
        }
        Ok(())
    }
}

} // verus!

pub trait Ring {}

#[cfg(not(any(verus_only, feature = "verus")))]
pub trait RingBuffer {
    type Item;
    type Iter<'a>: Iterator<Item = &'a Self::Item>
        + DoubleEndedIterator
        + ExactSizeIterator
        + FusedIterator
    where
        Self: 'a;
    type IterMut<'a>: Iterator<Item = &'a mut Self::Item>
        + DoubleEndedIterator
        + ExactSizeIterator
        + FusedIterator
    where
        Self: 'a;

    // =========================================================================
    // Примитивы, которые обязана определить конкретная реализация
    // =========================================================================

    /// Создаёт кольцевой буфер поверх неинициализированной внешней памяти.
    ///
    /// # Safety
    /// * `ptr` валиден для записи `size * size_of::<T>()` байт и выровнен для `T`.
    /// * Чтение до полного заполнения (`size` вызовов `push`) — неопределённое поведение (UB).
    unsafe fn from_raw_uninit(ptr: *mut Self::Item, size: usize) -> CBufResult<Self>
    where
        Self: Sized;

    fn into_raw_parts(self) -> (*mut Self::Item, usize, usize)
    where
        Self: Sized;

    fn mask(&self) -> usize;

    fn head(&self) -> usize;

    fn as_ptr(&self) -> *const Self::Item;
    fn as_mut_ptr(&mut self) -> *mut Self::Item;

    fn push(&mut self, item: Self::Item);
    fn clear(&mut self);
    fn iter(&self) -> Self::Iter<'_>;
    fn iter_mut(&mut self) -> Self::IterMut<'_>;

    // =========================================================================
    // Размер и состояние
    // =========================================================================

    #[inline(always)]
    fn size(&self) -> usize {
        self.mask().wrapping_add(1)
    }

    #[inline(always)]
    fn len(&self) -> usize {
        self.size()
    }

    #[inline(always)]
    fn is_empty(&self) -> bool {
        false
    }

    #[inline(always)]
    fn is_full(&self) -> bool {
        true
    }

    #[inline(always)]
    fn oldest_index(&self) -> usize {
        self.head().wrapping_add(1) & self.mask()
    }

    // =========================================================================
    // Индексация
    // =========================================================================

    #[inline(always)]
    fn phys_index(&self, index: isize) -> usize {
        self.head().wrapping_sub(index as usize) & self.mask()
    }

    // =========================================================================
    // Срезы
    // =========================================================================

    #[inline]
    fn as_slices(&self) -> (&[Self::Item], &[Self::Item]) {
        let start = self.oldest_index();
        let size = self.size();
        let first = size.wrapping_sub(start);
        unsafe {
            (
                slice::from_raw_parts(self.as_ptr().add(start), first),
                slice::from_raw_parts(self.as_ptr(), size.wrapping_sub(first)),
            )
        }
    }

    #[inline]
    fn as_slices_mut(&mut self) -> (&mut [Self::Item], &mut [Self::Item]) {
        let start = self.oldest_index();
        let size = self.size();
        let first = size.wrapping_sub(start);
        unsafe {
            (
                slice::from_raw_parts_mut(self.as_mut_ptr().add(start), first),
                slice::from_raw_parts_mut(self.as_mut_ptr(), size.wrapping_sub(first)),
            )
        }
    }

    // =========================================================================
    // Конструкторы
    // =========================================================================

    #[inline]
    unsafe fn from_raw_parts(ptr: *mut Self::Item, size: usize) -> CBufResult<Self>
    where
        Self: Sized,
    {
        unsafe { Self::from_raw_uninit(ptr, size) }
    }

    #[inline]
    unsafe fn from_elem(ptr: *mut Self::Item, size: usize, val: &Self::Item) -> CBufResult<Self>
    where
        Self: Sized,
        Self::Item: Clone,
    {
        let buf = unsafe { Self::from_raw_uninit(ptr, size)? };
        unsafe {
            (0..size)
                .map(|i| ptr.add(i))
                .for_each(|slot| slot.write(val.clone()));
        }
        Ok(buf)
    }

    #[inline]
    unsafe fn from_slice(ptr: *mut Self::Item, src: &[Self::Item]) -> CBufResult<Self>
    where
        Self: Sized,
        Self::Item: Clone,
    {
        let size = src.len();
        let buf = unsafe { Self::from_raw_uninit(ptr, size)? };
        unsafe {
            (0..size)
                .map(|i| ptr.add(i))
                .zip(src.iter())
                .for_each(|(slot, v)| slot.write(v.clone()));
        }
        Ok(buf)
    }

    // =========================================================================
    // Методы коллекций
    // =========================================================================

    #[inline]
    fn for_each<F>(&self, f: F)
    where
        F: FnMut(&Self::Item),
    {
        self.iter().for_each(f)
    }

    #[inline]
    fn for_each_mut<F>(&mut self, f: F)
    where
        F: FnMut(&mut Self::Item),
    {
        self.iter_mut().for_each(f)
    }

    #[inline]
    fn zip<U, I, F>(&self, other: I, mut f: F)
    where
        I: IntoIterator<Item = U>,
        F: FnMut(&Self::Item, U),
    {
        self.iter().zip(other).for_each(|(a, b)| f(a, b))
    }

    #[inline]
    fn fold<B, F>(&self, init: B, f: F) -> B
    where
        F: FnMut(B, &Self::Item) -> B,
    {
        self.iter().fold(init, f)
    }

    #[inline]
    fn all<F>(&self, f: F) -> bool
    where
        F: FnMut(&Self::Item) -> bool,
    {
        self.iter().all(f)
    }

    #[inline]
    fn any<F>(&self, f: F) -> bool
    where
        F: FnMut(&Self::Item) -> bool,
    {
        self.iter().any(f)
    }

    #[inline]
    fn clear_with(&mut self, val: &Self::Item)
    where
        Self::Item: Clone,
    {
        self.iter_mut().for_each(|slot| *slot = val.clone());
        self.clear();
    }

    #[inline]
    fn check_size(size: usize) -> CBufResult<()> {
        if size == 0 {
            return Err(CBufError::CapacityZero);
        }
        if !size.is_power_of_two() {
            return Err(CBufError::NotPowerOfTwo);
        }
        Ok(())
    }
}
