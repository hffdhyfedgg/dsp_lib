//! Кольцевой буфер фиксированной ёмкости на сырых указателях.
//!
//! Ёмкость — ненулевая степень двойки, закольцовывание — одной побитовой маской.
//! Буфер **не владеет памятью**: хранилище предоставляется извне (обычно стороной C),
//! поэтому `Drop` у буфера не реализован, а `into_raw_parts` отдаёт указатель обратно.

use core::iter::FusedIterator;
use core::marker::PhantomData;
use core::ops::{Bound, RangeBounds};
use core::ops::{Index, IndexMut};

use crate::error::{CBufError, CBufResult};
use collections_traits::{bounded_get, Bounded, Circular, Collection, Overwrite, Sequence};

use crate::traits::{Pow2CircularBuffer, CircularBuffer, ValidatedPow2, validate_pow2_capacity};

// =============================================================================
// Итераторы
// =============================================================================

/// Итератор по неизменяемым ссылкам [`CBuf2N`] от нового к старому элементу.
pub struct CBufIter<'a, T> {
    buf: &'a CBuf2N<T>,
    front: usize,
    back: usize,
    remaining: usize,
}

impl<'a, T> CBufIter<'a, T> {
    #[inline(always)]
    fn new(buf: &'a CBuf2N<T>) -> Self {
        let front = buf.head;
        let back = buf.head.wrapping_add(1) & buf.mask;
        let remaining = buf.size();
        Self {
            buf,
            front: front,
            back: back,
            remaining: remaining,
        }
    }
}

impl<'a, T> Iterator for CBufIter<'a, T> {
    type Item = &'a T;

    #[inline(always)]
    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        let phys = self.front;
        self.front = phys.wrapping_sub(1) & self.buf.mask;
        self.remaining -= 1;
        Some(unsafe { &*self.buf.ptr.add(phys) })
    }

    #[inline(always)]
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl<'a, T> DoubleEndedIterator for CBufIter<'a, T> {
    #[inline(always)]
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        let phys = self.back;
        self.back = phys.wrapping_add(1) & self.buf.mask;
        self.remaining -= 1;
        Some(unsafe { &*self.buf.ptr.add(phys) })
    }
}

impl<T> ExactSizeIterator for CBufIter<'_, T> {}
impl<T> FusedIterator for CBufIter<'_, T> {}

/// Итератор по изменяемым ссылкам [`CBuf2N`] от нового к старому элементу.
pub struct CBufIterMut<'a, T> {
    buf: &'a mut CBuf2N<T>,
    front: usize,
    back: usize,
    remaining: usize,
}

impl<'a, T> CBufIterMut<'a, T> {
    #[inline(always)]
    fn new(buf: &'a mut CBuf2N<T>) -> Self {
        let front = buf.head;
        let back = buf.head.wrapping_add(1) & buf.mask;
        let remaining = buf.size();
        Self {
            buf,
            front: front,
            back: back,
            remaining: remaining,
        }
    }
}

impl<'a, T> Iterator for CBufIterMut<'a, T> {
    type Item = &'a mut T;

    #[inline(always)]
    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        let phys = self.front;
        self.front = phys.wrapping_sub(1) & self.buf.mask;
        self.remaining -= 1;
        Some(unsafe { &mut *self.buf.ptr.add(phys) })
    }

    #[inline(always)]
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl<'a, T> DoubleEndedIterator for CBufIterMut<'a, T> {
    #[inline(always)]
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        let phys = self.back;
        self.back = phys.wrapping_add(1) & self.buf.mask;
        self.remaining -= 1;
        Some(unsafe { &mut *self.buf.ptr.add(phys) })
    }
}

impl<T> ExactSizeIterator for CBufIterMut<'_, T> {}
impl<T> FusedIterator for CBufIterMut<'_, T> {}

// =============================================================================
// Новые итераторы для диапазонов
// =============================================================================

/// Итератор по неизменяемому диапазону задержек [`CBuf2N`].
pub struct CBufRangeIter<'a, T> {
    ptr: *const T,
    mask: usize,
    head: usize,
    current: isize,
    end: isize,
    _marker: PhantomData<&'a T>,
}

impl<'a, T> Iterator for CBufRangeIter<'a, T> {
    type Item = &'a T;

    #[inline(always)]
    fn next(&mut self) -> Option<Self::Item> {
        if self.current >= self.end {
            return None;
        }
        let phys = self.head.wrapping_sub(self.current as usize) & self.mask;
        self.current += 1;
        Some(unsafe { &*self.ptr.add(phys) })
    }

    #[inline(always)]
    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.end > self.current {
            let diff = self.end.checked_sub(self.current).unwrap_or(isize::MAX) as usize;
            (diff, Some(diff))
        } else {
            (0, Some(0))
        }
    }
}

impl<'a, T> DoubleEndedIterator for CBufRangeIter<'a, T> {
    #[inline(always)]
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.current >= self.end {
            return None;
        }
        self.end -= 1;
        let phys = self.head.wrapping_sub(self.end as usize) & self.mask;
        Some(unsafe { &*self.ptr.add(phys) })
    }
}

impl<T> ExactSizeIterator for CBufRangeIter<'_, T> {}
impl<T> FusedIterator for CBufRangeIter<'_, T> {}

/// Итератор по изменяемому диапазону задержек [`CBuf2N`].
pub struct CBufRangeIterMut<'a, T> {
    ptr: *mut T,
    mask: usize,
    head: usize,
    current: isize,
    end: isize,
    _marker: PhantomData<&'a mut T>,
}

impl<'a, T> Iterator for CBufRangeIterMut<'a, T> {
    type Item = &'a mut T;

    #[inline(always)]
    fn next(&mut self) -> Option<Self::Item> {
        if self.current >= self.end {
            return None;
        }
        let phys = self.head.wrapping_sub(self.current as usize) & self.mask;
        self.current += 1;
        Some(unsafe { &mut *self.ptr.add(phys) })
    }

    #[inline(always)]
    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.end > self.current {
            let diff = self.end.checked_sub(self.current).unwrap_or(isize::MAX) as usize;
            (diff, Some(diff))
        } else {
            (0, Some(0))
        }
    }
}

impl<'a, T> DoubleEndedIterator for CBufRangeIterMut<'a, T> {
    #[inline(always)]
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.current >= self.end {
            return None;
        }
        self.end -= 1;
        let phys = self.head.wrapping_sub(self.end as usize) & self.mask;
        Some(unsafe { &mut *self.ptr.add(phys) })
    }
}

impl<T> ExactSizeIterator for CBufRangeIterMut<'_, T> {}
impl<T> FusedIterator for CBufRangeIterMut<'_, T> {}

// =============================================================================
// Буфер
// =============================================================================

/// Кольцевой буфер фиксированной ёмкости `2^k` поверх внешней памяти (`#[repr(C)]`).
///
/// Поля структуры инкапсулированы для сохранения инвариантов `mask == size - 1` и
/// `head <= mask` в безопасном API; раскладка памяти остаётся фиксированной для C-ABI.
#[repr(C)]
pub struct CBuf2N<T> {
    ptr: *mut T,
    head: usize,
    mask: usize,
    _marker: PhantomData<T>,
}

// Безопасно передавать между потоками и задачами RTOS, если `T` позволяет.
unsafe impl<T: Send> Send for CBuf2N<T> {}
unsafe impl<T: Sync> Sync for CBuf2N<T> {}

impl<T> CBuf2N<T> {
    // =========================================================================
    // Конструкторы и разборка
    // =========================================================================

    /// Создаёт кольцевой буфер поверх неинициализированной внешней памяти.
    ///
    /// # Errors
    /// Возвращает `CBufError::CapacityZero`, `CBufError::NotPowerOfTwo`,
    /// `CBufError::NullPointer` или `CBufError::Misaligned` при нарушении инвариантов.
    ///
    /// # Safety
    /// * `ptr` валиден для записи `size * size_of::<T>()` байт и выровнен для `T`
    ///   (выравнивание под `T` также проверяется конструктором; 4-байтное выравнивание —
    ///   рекомендация производительности, но не причина отказа, `A-14`).
    /// * Память по `ptr` живёт не меньше `CBuf2N` и не имеет конфликтующего алиасинга.
    /// * Чтение до полного заполнения (`size` вызовов `push`) — неопределённое поведение (UB).
    /// * Для не-`Copy` типов с нетривиальным `Drop` вызов `push` поверх неинициализированного
    ///   слота дропает старое значение; для таких типов используйте `from_elem` / `from_slice`
    ///   или `from_raw_parts` поверх инициализированной памяти.
    #[inline]
    pub unsafe fn from_raw_uninit(ptr: *mut T, size: usize) -> CBufResult<Self> {
        let size = validate_pow2_capacity(size)?.into_inner();
        if ptr.is_null() {
            return Err(CBufError::NullPointer);
        }
        if !ptr.is_aligned() {
            return Err(CBufError::Misaligned);
        }

        Ok(Self {
            ptr,
            head: size.wrapping_sub(1),
            mask: size.wrapping_sub(1),
            _marker: PhantomData,
        })
    }

    /// Создаёт кольцевой буфер поверх уже инициализированной внешней памяти.
    ///
    /// # Errors
    /// Те же ошибки валидации размера/указателя, что у `from_raw_uninit`.
    ///
    /// # Safety
    /// * Все `size` элементов по `ptr` уже инициализированы.
    /// * Память по `ptr` валидна для чтения/записи, живёт не меньше `CBuf2N`
    ///   и не имеет конфликтующего алиасинга.
    #[inline]
    pub unsafe fn from_raw_parts(ptr: *mut T, size: usize) -> CBufResult<Self> {
        unsafe { Self::from_raw_uninit(ptr, size) }
    }

    /// Создаёт кольцевой буфер и заполняет все `size` слотов клонами `val`.
    ///
    /// # Errors
    /// Те же ошибки валидации размера/указателя, что у `from_raw_uninit`.
    ///
    /// # Safety
    /// * `ptr` валиден для записи `size * size_of::<T>()` байт и выровнен для `T`.
    /// * Память по `ptr` живёт не меньше `CBuf2N` и не имеет конфликтующего алиасинга.
    #[inline]
    pub unsafe fn from_elem(ptr: *mut T, size: usize, val: &T) -> CBufResult<Self>
    where
        T: Clone,
    {
        let buf = unsafe { Self::from_raw_uninit(ptr, size)? };
        unsafe {
            (0..size)
                .map(|i| ptr.add(i))
                .for_each(|slot| slot.write(val.clone()));
        }
        Ok(buf)
    }

    /// Создаёт кольцевой буфер и копирует элементы `src` в хронологическом порядке.
    ///
    /// # Errors
    /// Те же ошибки валидации размера (`src.len()`) и указателя, что у `from_raw_uninit`.
    ///
    /// # Safety
    /// * `ptr` валиден для записи `src.len() * size_of::<T>()` байт и выровнен для `T`.
    /// * Память по `ptr` живёт не меньше `CBuf2N` и не пересекается с `src`.
    #[inline]
    pub unsafe fn from_slice(ptr: *mut T, src: &[T]) -> CBufResult<Self>
    where
        T: Clone,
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

    /// Разбирает буфер на `(ptr, size, head)` без освобождения внешней памяти.
    #[inline]
    pub fn into_raw_parts(self) -> (*mut T, usize, usize) {
        (self.ptr, self.size(), self.head)
    }

    // =========================================================================
    // Состояние и сырые указатели
    // =========================================================================

    #[inline(always)]
    /// Возвращает битовую маску `size - 1`.
    pub const fn mask(&self) -> usize {
        self.mask
    }

    #[inline(always)]
    /// Возвращает физический индекс последнего записанного элемента.
    pub const fn head(&self) -> usize {
        self.head
    }

    #[inline(always)]
    /// Возвращает фиксированную ёмкость буфера (`mask + 1`, степень двойки).
    pub const fn size(&self) -> usize {
        self.mask.wrapping_add(1)
    }

    #[inline(always)]
    /// Возвращает число элементов в буфере (совпадает с [`Self::size`]).
    pub const fn len(&self) -> usize {
        self.size()
    }

    #[inline(always)]
    /// Всегда возвращает `false`: `CBuf2N` всегда полностью инициализирован.
    pub const fn is_empty(&self) -> bool {
        false
    }

    #[inline(always)]
    /// Всегда возвращает `true`: `CBuf2N` всегда полностью инициализирован.
    pub const fn is_full(&self) -> bool {
        true
    }

    #[inline(always)]
    /// Возвращает физический индекс самого старого элемента `(head + 1) & mask`.
    pub const fn oldest_index(&self) -> usize {
        self.head.wrapping_add(1) & self.mask
    }

    #[inline(always)]
    /// Преобразует логический индекс задержки `index` в физический индекс слота.
    pub const fn phys_index(&self, index: isize) -> usize {
        self.head.wrapping_sub(index as usize) & self.mask
    }

    #[inline(always)]
    /// Возвращает сырой неизменяемый указатель на начало внешнего буфера.
    pub const fn as_ptr(&self) -> *const T {
        self.ptr
    }

    #[inline(always)]
    /// Возвращает сырой изменяемый указатель на начало внешнего буфера (для DMA/FFI).
    pub fn as_mut_ptr(&mut self) -> *mut T {
        self.ptr
    }

    // =========================================================================
    // Горячие операции и срезы
    // =========================================================================

    #[inline(always)]
    /// Записывает новый отсчёт в голову буфера, вытесняя самый старый элемент.
    pub fn push(&mut self, item: T) {
        self.head = self.head.wrapping_add(1) & self.mask;
        unsafe {
            *self.ptr.add(self.head) = item;
        }
    }

    /// Тотальная запись нового отсчёта с возвратом вытесненного старейшего элемента.
    ///
    /// Выполняется за `O(1)` без ветвлений и без `Option`/`Result`.
    #[inline(always)]
    pub fn overwrite(&mut self, item: T) -> T {
        self.head = self.head.wrapping_add(1) & self.mask;
        unsafe { core::ptr::replace(self.ptr.add(self.head), item) }
    }

    /// Создаёт буфер поверх неинициализированной памяти с уже валидированной ёмкостью `2^k`.
    ///
    /// # Safety
    /// Те же требования безопасности, что у [`CBuf2N::from_raw_uninit`].
    #[inline]
    pub unsafe fn from_validated_uninit(ptr: *mut T, size: ValidatedPow2) -> CBufResult<Self> {
        let size = size.into_inner();
        if ptr.is_null() {
            return Err(CBufError::NullPointer);
        }
        if !ptr.is_aligned() {
            return Err(CBufError::Misaligned);
        }
        Ok(Self {
            ptr,
            head: size.wrapping_sub(1),
            mask: size.wrapping_sub(1),
            _marker: PhantomData,
        })
    }

    #[inline(always)]
    /// Сбрасывает индекс головы в `0` без обнуления и без вызова `Drop` элементов.
    pub fn clear(&mut self) {
        self.head = self.mask;
    }

    #[inline]
    /// Перезаписывает все слоты копиями `val` и сбрасывает голову в `0`.
    pub fn clear_with(&mut self, val: &T)
    where
        T: Clone,
    {
        self.iter_mut().for_each(|slot| *slot = val.clone());
        self.clear();
    }

    /// Возвращает два хронологических среза `(older, newer)` от старых к новым.
    #[inline]
    pub fn as_slices(&self) -> (&[T], &[T]) {
        let start = self.oldest_index();
        let size = self.size();
        let first = size.wrapping_sub(start);
        unsafe {
            (
                core::slice::from_raw_parts(self.ptr.add(start), first),
                core::slice::from_raw_parts(self.ptr, size.wrapping_sub(first)),
            )
        }
    }

    /// Возвращает два хронологических мутабельных среза `(older, newer)` от старых к новым.
    #[inline]
    pub fn as_slices_mut(&mut self) -> (&mut [T], &mut [T]) {
        let start = self.oldest_index();
        let size = self.size();
        let first = size.wrapping_sub(start);
        unsafe {
            (
                core::slice::from_raw_parts_mut(self.ptr.add(start), first),
                core::slice::from_raw_parts_mut(self.ptr, size.wrapping_sub(first)),
            )
        }
    }

    #[inline]
    /// Возвращает двусторонний итератор по элементам от самого свежего (`lag = 0`) к самому старому.
    pub fn iter(&self) -> CBufIter<'_, T> {
        CBufIter::new(self)
    }

    #[inline]
    /// Возвращает двусторонний изменяемый итератор от самого свежего к самому старому.
    pub fn iter_mut(&mut self) -> CBufIterMut<'_, T> {
        CBufIterMut::new(self)
    }

    #[inline(always)]
    /// Тотальный доступ по задержке `index` (`0` — последний записанный, циклически по модулю `size`).
    pub fn get(&self, index: isize) -> &T {
        let phys = self.phys_index(index);
        unsafe { &*self.ptr.add(phys) }
    }

    #[inline(always)]
    /// Тотальный изменяемый доступ по задержке `index` (`0` — последний записанный).
    pub fn get_mut(&mut self, index: isize) -> &mut T {
        let phys = self.phys_index(index);
        unsafe { &mut *self.ptr.add(phys) }
    }

    // =========================================================================
    // Итерация по диапазонам лагов с закольцеванием
    // =========================================================================

    #[inline]
    fn resolve_range<R: RangeBounds<isize>>(&self, range: R) -> (isize, isize) {
        let end_is_negative = match range.end_bound() {
            Bound::Included(&e) => e < 0,
            Bound::Excluded(&e) => e < 0,
            Bound::Unbounded => false,
        };

        let start = match range.start_bound() {
            Bound::Included(&s) => s,
            Bound::Excluded(&s) => s.saturating_add(1),
            Bound::Unbounded => {
                if end_is_negative {
                    -(self.mask as isize + 1)
                } else {
                    0
                }
            }
        };

        let end = match range.end_bound() {
            Bound::Included(&e) => e.saturating_add(1),
            Bound::Excluded(&e) => e,
            Bound::Unbounded => {
                if start < 0 {
                    0
                } else {
                    self.mask as isize + 1
                }
            }
        };

        (start, end)
    }

    /// Итератор по диапазону лагов (допускает закольцовывание при длине > `size()`).
    #[inline]
    pub fn slice<R: RangeBounds<isize>>(&self, range: R) -> CBufRangeIter<'_, T> {
        let (start, end) = self.resolve_range(range);
        CBufRangeIter {
            ptr: self.ptr,
            mask: self.mask,
            head: self.head,
            current: start,
            end,
            _marker: PhantomData,
        }
    }

    /// Мутабельный итератор по диапазону лагов.
    ///
    /// Длина диапазона ограничивается сверху `self.size()`, чтобы каждый физический слот
    /// выдавался не более одного раза (исключает алиасинг `&mut T` без паник и проверок в цикле).
    #[inline]
    pub fn slice_mut<R: RangeBounds<isize>>(&mut self, range: R) -> CBufRangeIterMut<'_, T> {
        let (start, mut end) = self.resolve_range(range);
        let max_len = isize::try_from(self.size()).unwrap_or(isize::MAX);
        if end > start && end.saturating_sub(start) > max_len {
            end = start.saturating_add(max_len);
        }
        CBufRangeIterMut {
            ptr: self.ptr,
            mask: self.mask,
            head: self.head,
            current: start,
            end,
            _marker: PhantomData,
        }
    }
    #[inline]
    /// Применяет замыкание `f` к каждому элементу от нового к старому.
    pub fn for_each<F: FnMut(&T)>(&self, f: F) {
        self.iter().for_each(f);
    }

    #[inline]
    /// Применяет замыкание `f` к каждой изменяемой ссылке от нового к старому.
    pub fn for_each_mut<F: FnMut(&mut T)>(&mut self, f: F) {
        self.iter_mut().for_each(f);
    }

    #[inline]
    /// Возвращает `true`, если предикат `f` выполняется для всех элементов буфера.
    pub fn all<F: FnMut(&T) -> bool>(&self, f: F) -> bool {
        self.iter().all(f)
    }

    #[inline]
    /// Возвращает `true`, если предикат `f` выполняется хотя бы для одного элемента буфера.
    pub fn any<F: FnMut(&T) -> bool>(&self, f: F) -> bool {
        self.iter().any(f)
    }

    #[inline]
    /// Попарно обходит элементы буфера (от нового к старому) и итератора `other`.
    pub fn zip<U, I: IntoIterator<Item = U>, F: FnMut(&T, U)>(&self, other: I, mut f: F) {
        self.iter().zip(other).for_each(|(a, b)| f(a, b));
    }
}

impl<T> Collection for CBuf2N<T> {
    type Item = T;

    #[inline]
    fn fold<'a, B, F>(&'a self, init: B, mut f: F) -> B
    where
        F: FnMut(B, &'a T) -> B,
    {
        let (older, newer) = self.as_slices();
        let acc = older.iter().fold(init, &mut f);
        newer.iter().fold(acc, f)
    }

    #[inline(always)]
    fn len(&self) -> usize {
        self.size()
    }
}

impl<T> Sequence for CBuf2N<T> {
    #[inline(always)]
    fn get(&self, index: usize) -> Option<&T> {
        bounded_get(self, index)
    }
}

impl<T> Bounded for CBuf2N<T> {
    #[inline(always)]
    fn limit(&self) -> usize {
        self.size()
    }
}

impl<T> Circular for CBuf2N<T> {
    #[inline(always)]
    fn circular_get(&self, index: usize) -> &T {
        let phys = self.oldest_index().wrapping_add(index) & self.mask;
        unsafe { &*self.ptr.add(phys) }
    }

    #[inline(always)]
    fn circular_at(&self, index: isize) -> &T {
        let phys = self.oldest_index().wrapping_add(index as usize) & self.mask;
        unsafe { &*self.ptr.add(phys) }
    }
}

impl<T> Overwrite for CBuf2N<T> {
    #[inline(always)]
    fn overwrite(&mut self, item: T) -> T {
        CBuf2N::overwrite(self, item)
    }
}

impl<T> CircularBuffer for CBuf2N<T> {
    #[inline(always)]
    fn sample_lag(&self, lag: usize) -> &T {
        self.get(lag as isize)
    }

    #[inline(always)]
    fn as_slices(&self) -> (&[T], &[T]) {
        CBuf2N::as_slices(self)
    }
}

impl<T> Pow2CircularBuffer for CBuf2N<T> {
    #[inline(always)]
    fn mask(&self) -> usize {
        CBuf2N::mask(self)
    }

    #[inline(always)]
    fn head(&self) -> usize {
        CBuf2N::head(self)
    }
}

impl<T> Index<isize> for CBuf2N<T> {
    type Output = T;

    #[inline(always)]
    fn index(&self, index: isize) -> &T {
        self.get(index)
    }
}

impl<T> IndexMut<isize> for CBuf2N<T> {
    #[inline(always)]
    fn index_mut(&mut self, index: isize) -> &mut T {
        self.get_mut(index)
    }
}

impl<'a, T> IntoIterator for &'a CBuf2N<T> {
    type Item = &'a T;
    type IntoIter = CBufIter<'a, T>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut CBuf2N<T> {
    type Item = &'a mut T;
    type IntoIter = CBufIterMut<'a, T>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl<T> Extend<T> for CBuf2N<T> {
    #[inline]
    fn extend<I: IntoIterator<Item = T>>(&mut self, iter: I) {
        iter.into_iter().for_each(|item| self.push(item));
    }
}

impl<'a, T: Clone> Extend<&'a T> for CBuf2N<T> {
    #[inline]
    fn extend<I: IntoIterator<Item = &'a T>>(&mut self, iter: I) {
        iter.into_iter().for_each(|item| self.push(item.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::MaybeUninit;
    use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::vec::Vec;

    struct Raw<T, const N: usize> {
        cells: [MaybeUninit<T>; N],
    }

    impl<T, const N: usize> Raw<T, N> {
        fn new() -> Self {
            Self {
                cells: unsafe { MaybeUninit::<[MaybeUninit<T>; N]>::uninit().assume_init() },
            }
        }
        fn ptr(&mut self) -> *mut T {
            self.cells.as_mut_ptr().cast::<T>()
        }
    }

    #[derive(Clone)]
    struct Tracker {
        id: usize,
        counter: &'static AtomicUsize,
    }

    impl Tracker {
        fn new(id: usize, counter: &'static AtomicUsize) -> Self {
            Self { id, counter }
        }
    }

    impl Drop for Tracker {
        fn drop(&mut self) {
            self.counter.fetch_add(1, Relaxed);
        }
    }

    static DROPS_PUSH: AtomicUsize = AtomicUsize::new(0);
    static DROPS_CLEAR: AtomicUsize = AtomicUsize::new(0);
    static DROPS_WITH: AtomicUsize = AtomicUsize::new(0);

    fn arr<T, const N: usize>(mut it: impl Iterator<Item = T>) -> [T; N] {
        core::array::from_fn(|_| it.next().expect("итератор короче буфера"))
    }

    fn trackers(counter: &'static AtomicUsize) -> [Tracker; 4] {
        let storage = core::array::from_fn(|_| Tracker::new(0, counter));
        counter.store(0, Relaxed);
        storage
    }

    #[test]
    fn reverse_indexing_from_requirements() {
        let mut storage = Raw::<i32, 4>::new();
        let mut buf = unsafe { CBuf2N::from_elem(storage.ptr(), 4, &1).unwrap() };

        let a = 1;
        buf.push(a);
        assert_eq!(buf[0], a);
    }

    #[test]
    fn positive_negative_and_oversized_indices() {
        let mut storage = Raw::<i32, 4>::new();
        let mut buf = unsafe { CBuf2N::from_elem(storage.ptr(), 4, &0).unwrap() };
        buf.extend([1, 2, 3, 4]);

        assert_eq!(buf[0], 4);
        assert_eq!(buf[1], 3);
        assert_eq!(buf[2], 2);
        assert_eq!(buf[3], 1);

        assert_eq!(buf[-1], 1);
        assert_eq!(buf[-2], 2);
        assert_eq!(buf[-4], 4);

        assert_eq!(buf[4], 4);
        assert_eq!(buf[5], 3);
        assert_eq!(buf[8], 4);
        assert_eq!(buf[-5], 1);

        for i in -12isize..12 {
            assert_eq!(buf[i], buf[i + 4]);
            assert_eq!(buf[i], buf[i - 4]);
        }
    }

    #[test]
    fn any_index_is_defined_before_wraparound() {
        let mut storage = Raw::<i32, 4>::new();
        let mut buf = unsafe { CBuf2N::from_elem(storage.ptr(), 4, &7).unwrap() };
        buf.push(10);
        buf.push(20);

        assert_eq!(buf[0], 20);
        assert_eq!(buf[1], 10);
        assert_eq!(buf[2], 7);
        assert_eq!(buf[3], 7);
        assert_eq!(buf[-1], 7);
        assert_eq!(buf[-2], 7);
        assert_eq!(buf[7], 7);
    }

    #[test]
    fn extreme_indices_never_panic() {
        let mut storage = Raw::<i32, 4>::new();
        let buf = unsafe { CBuf2N::from_elem(storage.ptr(), 4, &5).unwrap() };

        assert_eq!(buf[isize::MIN], 5);
        assert_eq!(buf[isize::MAX], 5);
        assert_eq!(buf[isize::MIN + 1], 5);
    }

    #[test]
    fn index_mut_writes_through() {
        let mut storage = Raw::<i32, 4>::new();
        let mut buf = unsafe { CBuf2N::from_elem(storage.ptr(), 4, &0).unwrap() };
        buf.push(1);
        buf.push(2);

        buf[0] = 10;
        assert_eq!(buf[0], 10);
        assert_eq!(buf[1], 1);

        buf[-1] = 99;
        assert_eq!(buf[3], 99);
    }

    #[test]
    fn size_is_derived_from_mask() {
        let mut storage = Raw::<i32, 8>::new();
        let buf = unsafe { CBuf2N::from_elem(storage.ptr(), 8, &0).unwrap() };

        assert_eq!(buf.mask(), 7);
        assert_eq!(buf.size(), 8);
        assert_eq!(buf.size(), buf.mask() + 1);
        assert_eq!(buf.len(), buf.size());
        assert!(!buf.is_empty());
        assert!(buf.is_full());
        assert_eq!(buf.iter().count(), buf.size());
        assert_eq!(buf.iter().len(), buf.size());
        assert_eq!(buf.iter().size_hint(), (8, Some(8)));
    }

    #[test]
    fn size_validation() {
        let mut storage = Raw::<i32, 8>::new();
        let ptr = storage.ptr();

        assert!(matches!(
            unsafe { CBuf2N::<i32>::from_elem(ptr, 0, &0) },
            Err(CBufError::CapacityZero)
        ));
        assert!(matches!(
            unsafe { CBuf2N::<i32>::from_elem(ptr, 3, &0) },
            Err(CBufError::NotPowerOfTwo)
        ));
        assert!(matches!(
            unsafe { CBuf2N::<i32>::from_elem(ptr, 6, &0) },
            Err(CBufError::NotPowerOfTwo)
        ));
        assert!(matches!(
            unsafe { CBuf2N::<i32>::from_elem(core::ptr::null_mut(), 4, &0) },
            Err(CBufError::NullPointer)
        ));
        assert!(matches!(
            unsafe { CBuf2N::from_slice(ptr, &[1, 2, 3]) },
            Err(CBufError::NotPowerOfTwo)
        ));

        for size in [1usize, 2, 4, 8] {
            assert!(unsafe { CBuf2N::<i32>::from_elem(ptr, size, &0) }.is_ok());
        }

        // Проверка выравнивания под T (A-14, S-2):
        let mut bytes = [0_u8; 32];
        let base = bytes.as_mut_ptr();
        let unaligned_u32 = unsafe { base.add(1) } as *mut u32;
        if !unaligned_u32.is_aligned() {
            assert!(matches!(
                unsafe { CBuf2N::<u32>::from_raw_uninit(unaligned_u32, 4) },
                Err(CBufError::Misaligned)
            ));
        }
        // Выравнивание по 2 байта для i16 допустимо даже без 4-байтного выравнивания:
        let mut i16_buf = [0_i16; 9];
        let odd_i16_ptr = unsafe { i16_buf.as_mut_ptr().add(1) };
        assert!(unsafe { CBuf2N::<i16>::from_raw_parts(odd_i16_ptr, 8) }.is_ok());
    }

    #[test]
    fn from_elem_fills_every_slot() {
        let mut storage = Raw::<i32, 4>::new();
        let buf = unsafe { CBuf2N::from_elem(storage.ptr(), 4, &42).unwrap() };

        assert_eq!(arr::<_, 4>(buf.iter().copied()), [42; 4]);
        assert_eq!(buf.as_ptr(), storage.ptr() as *const i32);
    }

    #[test]
    fn from_slice_copies_chronologically() {
        let mut storage = Raw::<i32, 4>::new();
        let buf = unsafe { CBuf2N::from_slice(storage.ptr(), &[1, 2, 3, 4]).unwrap() };

        assert_eq!(buf[0], 4);
        assert_eq!(buf[-1], 1);
        assert_eq!(arr::<_, 4>(buf.iter().copied()), [4, 3, 2, 1]);
        assert_eq!(arr::<_, 4>(buf.iter().rev().copied()), [1, 2, 3, 4]);
    }

    #[test]
    fn from_raw_parts_adopts_initialized_memory() {
        let mut storage = [9i32, 8, 7, 6];
        let mut buf = unsafe { CBuf2N::from_raw_parts(storage.as_mut_ptr(), 4).unwrap() };

        assert_eq!(arr::<_, 4>(buf.iter().copied()), [6, 7, 8, 9]);
        buf.push(100);
        assert_eq!(buf[0], 100);
        assert_eq!(storage[0], 100);
    }

    #[test]
    fn into_raw_parts_roundtrip() {
        let mut storage = Raw::<i32, 4>::new();
        let ptr = storage.ptr();
        let mut buf = unsafe { CBuf2N::from_elem(ptr, 4, &0).unwrap() };
        buf.push(1);

        let head_before = buf.head();
        let (p, size, head) = buf.into_raw_parts();
        assert_eq!(p, ptr);
        assert_eq!(size, 4);
        assert_eq!(head, head_before);

        assert_eq!(unsafe { *p.add(0) }, 1);
        let buf2 = unsafe { CBuf2N::from_raw_parts(p, size).unwrap() };
        assert_eq!(buf2[3], 1);
        assert_eq!(buf2[0], 0);
    }

    #[test]
    fn push_always_drops_the_evicted_value() {
        let mut storage = trackers(&DROPS_PUSH);
        let mut buf = unsafe { CBuf2N::from_raw_parts(storage.as_mut_ptr(), 4).unwrap() };

        for i in 0..6 {
            buf.push(Tracker::new(i, &DROPS_PUSH));
            assert_eq!(DROPS_PUSH.load(Relaxed), i + 1);
        }

        drop(storage);
        assert_eq!(DROPS_PUSH.load(Relaxed), 6 + 4);
    }

    #[test]
    fn clear_resets_head_without_drops_and_keeps_memory_initialized() {
        let mut storage = trackers(&DROPS_CLEAR);
        let mut buf = unsafe { CBuf2N::from_raw_parts(storage.as_mut_ptr(), 4).unwrap() };

        buf.push(Tracker::new(1, &DROPS_CLEAR));
        assert_eq!(DROPS_CLEAR.load(Relaxed), 1);

        buf.clear();
        assert_eq!(buf.head(), buf.mask());
        assert_eq!(DROPS_CLEAR.load(Relaxed), 1);

        assert_eq!(buf.iter().count(), 4);
        buf.push(Tracker::new(2, &DROPS_CLEAR));
        assert_eq!(DROPS_CLEAR.load(Relaxed), 2);
        assert_eq!(buf[0].id, 2);

        drop(storage);
        assert_eq!(DROPS_CLEAR.load(Relaxed), 2 + 4);
    }

    #[test]
    fn clear_with_drops_everything_and_reinitializes() {
        let mut storage = trackers(&DROPS_WITH);
        let sentinel = Tracker::new(usize::MAX, &DROPS_WITH);
        let mut buf = unsafe { CBuf2N::from_raw_parts(storage.as_mut_ptr(), 4).unwrap() };
        DROPS_WITH.store(0, Relaxed);

        buf.clear_with(&sentinel);

        assert_eq!(DROPS_WITH.load(Relaxed), 4);
        assert!(buf.all(|v| v.id == usize::MAX));
        assert_eq!(buf.head(), buf.mask());

        buf.push(Tracker::new(1, &DROPS_WITH));
        assert_eq!(DROPS_WITH.load(Relaxed), 5);

        drop(sentinel);
        drop(storage);
        assert_eq!(DROPS_WITH.load(Relaxed), 5 + 1 + 4);
    }

    #[test]
    fn iter_newest_first_and_rev_oldest_first() {
        let mut storage = Raw::<i32, 4>::new();
        let mut buf = unsafe { CBuf2N::from_elem(storage.ptr(), 4, &0).unwrap() };
        buf.extend([1, 2, 3, 4, 5]);

        assert_eq!(arr::<_, 4>(buf.iter().copied()), [5, 4, 3, 2]);
        assert_eq!(arr::<_, 4>(buf.iter().rev().copied()), [2, 3, 4, 5]);
        assert_eq!(buf.iter_mut().rev().count(), 4);
    }

    #[test]
    fn double_ended_mixed_traversal() {
        let mut storage = Raw::<i32, 4>::new();
        let buf = unsafe { CBuf2N::from_slice(storage.ptr(), &[1, 2, 3, 4]).unwrap() };

        let mut it = buf.iter();
        assert_eq!(it.len(), 4);
        assert_eq!(it.next(), Some(&4));
        assert_eq!(it.next_back(), Some(&1));
        assert_eq!(it.len(), 2);
        assert_eq!(it.next(), Some(&3));
        assert_eq!(it.next_back(), Some(&2));
        assert_eq!(it.len(), 0);
        assert_eq!(it.next(), None);
        assert_eq!(it.next_back(), None);
        assert_eq!(it.next(), None);
    }

    #[test]
    fn double_ended_mut_traversal() {
        let mut storage = Raw::<i32, 4>::new();
        let mut buf = unsafe { CBuf2N::from_slice(storage.ptr(), &[1, 2, 3, 4]).unwrap() };

        {
            let mut it = buf.iter_mut();
            *it.next().unwrap() += 100;
            *it.next_back().unwrap() += 10;
            assert_eq!(it.len(), 2);
        }

        assert_eq!(arr::<_, 4>(buf.iter().copied()), [104, 3, 2, 11]);
    }

    #[test]
    fn iter_mut_modifies_in_place() {
        let mut storage = Raw::<i32, 4>::new();
        let mut buf = unsafe { CBuf2N::from_elem(storage.ptr(), 4, &0).unwrap() };
        buf.push(1);
        buf.push(2);

        for v in &mut buf {
            *v += 1;
        }
        assert_eq!(buf[0], 3);
        assert_eq!(buf[1], 2);

        buf.iter_mut().for_each(|v| *v *= 10);
        assert_eq!(buf[0], 30);
    }

    #[test]
    fn single_element_buffer_iterates_correctly() {
        let mut storage = Raw::<i32, 1>::new();
        let mut buf = unsafe { CBuf2N::from_elem(storage.ptr(), 1, &7).unwrap() };

        assert_eq!(buf.mask(), 0);
        assert_eq!(buf.size(), 1);
        buf.push(1);
        buf.push(2);
        assert_eq!(buf[0], 2);
        assert_eq!(buf[-1], 2);
        assert_eq!(arr::<_, 1>(buf.iter().copied()), [2]);

        let mut it = buf.iter();
        assert_eq!(it.next(), Some(&2));
        assert_eq!(it.next_back(), None);
        assert_eq!(it.next(), None);
    }

    #[test]
    fn as_slices_without_wraparound() {
        let mut storage = Raw::<i32, 4>::new();
        let buf = unsafe { CBuf2N::from_slice(storage.ptr(), &[1, 2, 3, 4]).unwrap() };

        let (a, b) = buf.as_slices();
        assert_eq!(a, &[1, 2, 3, 4]);
        assert_eq!(b, &[] as &[i32]);
        assert_eq!(a.len() + b.len(), buf.size());
    }

    #[test]
    fn as_slices_with_wraparound() {
        let mut storage = Raw::<i32, 4>::new();
        let mut buf = unsafe { CBuf2N::from_slice(storage.ptr(), &[1, 2, 3, 4]).unwrap() };
        buf.push(10);
        buf.push(20);

        let (a, b) = buf.as_slices();
        assert_eq!(a, &[3, 4]);
        assert_eq!(b, &[10, 20]);

        let (ma, mb) = buf.as_slices_mut();
        ma.iter_mut().for_each(|v| *v += 100);
        mb.iter_mut().for_each(|v| *v += 1000);
        assert_eq!(arr::<_, 4>(buf.iter().copied()), [1020, 1010, 104, 103]);
    }

    #[test]
    fn collection_methods() {
        let mut storage = Raw::<i32, 4>::new();
        let mut buf = unsafe { CBuf2N::from_slice(storage.ptr(), &[1, 2, 3, 4]).unwrap() };

        let mut sum = 0;
        buf.for_each(|v| sum += *v);
        assert_eq!(sum, 10);

        buf.for_each_mut(|v| *v *= 10);
        assert_eq!(arr::<_, 4>(buf.iter().copied()), [40, 30, 20, 10]);

        assert_eq!(buf.fold(0i32, |acc, v| acc + *v), 100);
        assert!(buf.all(|v| *v >= 10));
        assert!(!buf.all(|v| *v > 10));
        assert!(buf.any(|v| *v == 30));
        assert!(!buf.any(|v| *v == 7));

        let mut zipped = [0i32; 4];
        buf.zip([1i32, 2, 3, 4], |a, b| {
            zipped[(40 - *a) as usize / 10] = *a + b
        });
        assert_eq!(zipped, [41, 32, 23, 14]);

        let mut n = 0;
        buf.zip([0i32; 2], |_, _| n += 1);
        assert_eq!(n, 2);

        let evens: [i32; 2] = arr(buf.iter().copied().filter(|v| *v % 20 == 0));
        assert_eq!(evens, [40, 20]);
        let enumerated: [(usize, i32); 4] = arr(buf.iter().copied().enumerate());
        assert_eq!(enumerated, [(0, 40), (1, 30), (2, 20), (3, 10)]);
        let taken: [i32; 2] = arr(buf.iter().copied().take(2));
        assert_eq!(taken, [40, 30]);
        assert_eq!(buf.iter().copied().max(), Some(40));

        let mut counted = 0;
        for v in &buf {
            counted += *v;
        }
        assert_eq!(counted, 100);

        buf.extend([7, 8]);
        assert_eq!(arr::<_, 4>(buf.iter().copied()), [8, 7, 40, 30]);
        buf.extend([&1, &2]);
        assert_eq!(arr::<_, 4>(buf.iter().copied()), [2, 1, 8, 7]);
    }

    #[test]
    fn generic_code_over_the_trait() {
        fn newest_sum<R: CircularBuffer<Item = i32>>(buf: &R, n: usize) -> i32 {
            let take = n.min(buf.len());
            let mut sum = 0;
            for lag in 0..take {
                sum += *buf.sample_lag(lag);
            }
            sum
        }

        let mut storage = Raw::<i32, 4>::new();
        let buf = unsafe { CBuf2N::from_slice(storage.ptr(), &[1, 2, 3, 4]).unwrap() };
        assert_eq!(newest_sum(&buf, 2), 7);
        assert_eq!(newest_sum(&buf, 100), 10);
    }

    fn make_buf(size: usize, count: usize) -> (Vec<u32>, CBuf2N<u32>) {
        assert!(size.is_power_of_two(), "Размер должен быть степенью двойки");
        let mut data: Vec<u32> = vec![0; size];
        let ptr = data.as_mut_ptr();
        let mut buf = unsafe { CBuf2N::from_raw_uninit(ptr, size).unwrap() };
        for i in 0..count {
            buf.push(i as u32);
        }
        (data, buf)
    }

    #[test]
    fn test_slice_basic_ranges() {
        let (_data, buf) = make_buf(8, 8);

        let v: Vec<_> = buf.slice(0_isize..3_isize).collect();
        assert_eq!(v, vec![&7, &6, &5]);

        let v: Vec<_> = buf.slice(..3_isize).collect();
        assert_eq!(v, vec![&7, &6, &5]);

        let v: Vec<_> = buf.slice(2_isize..).collect();
        assert_eq!(v, vec![&5, &4, &3, &2, &1, &0]);

        let v: Vec<_> = buf.slice(..).collect();
        assert_eq!(v, vec![&7, &6, &5, &4, &3, &2, &1, &0]);

        let v: Vec<_> = buf.slice(2_isize..=4_isize).collect();
        assert_eq!(v, vec![&5, &4, &3]);

        let v: Vec<_> = buf.slice(..=2_isize).collect();
        assert_eq!(v, vec![&7, &6, &5]);
    }

    #[test]
    fn test_slice_negative_indices() {
        let (_data, buf) = make_buf(8, 8);

        let v: Vec<_> = buf.slice(-3_isize..).collect();
        assert_eq!(v, vec![&2, &1, &0]);

        let v: Vec<_> = buf.slice(-5_isize..-2_isize).collect();
        assert_eq!(v, vec![&4, &3, &2]);

        let v: Vec<_> = buf.slice(..-5_isize).collect();
        assert_eq!(v, vec![&7, &6, &5]);

        let v: Vec<_> = buf.slice(-10_isize..-5_isize).collect();
        assert_eq!(v, vec![&1, &0, &7, &6, &5]);
    }

    #[test]
    fn test_slice_overflow_and_wrap() {
        let (_data, buf) = make_buf(4, 4);

        let v: Vec<_> = buf.slice(0_isize..10_isize).collect();
        assert_eq!(v, vec![&3, &2, &1, &0, &3, &2, &1, &0, &3, &2]);

        let v: Vec<_> = buf.slice(-2_isize..6_isize).collect();
        assert_eq!(v, vec![&1, &0, &3, &2, &1, &0, &3, &2]);
    }

    #[test]
    fn test_slice_with_shifted_head() {
        let (_data, buf) = make_buf(8, 12);

        let v: Vec<_> = buf.slice(0_isize..8_isize).collect();
        assert_eq!(v, vec![&11, &10, &9, &8, &7, &6, &5, &4]);

        let v: Vec<_> = buf.slice(0_isize..10_isize).collect();
        assert_eq!(v, vec![&11, &10, &9, &8, &7, &6, &5, &4, &11, &10]);

        let v: Vec<_> = buf.slice(-3_isize..).collect();
        assert_eq!(v, vec![&6, &5, &4]);

        let v: Vec<_> = buf.slice(..-5_isize).collect();
        assert_eq!(v, vec![&11, &10, &9]);
    }

    #[test]
    fn test_slice_empty_and_reverse() {
        let (_data, buf) = make_buf(8, 8);

        assert_eq!(buf.slice(5_isize..5_isize).count(), 0);
        assert_eq!(buf.slice(10_isize..5_isize).count(), 0);
        assert_eq!(buf.slice(-10_isize..-15_isize).count(), 0);

        let v: Vec<_> = buf.slice(..).rev().collect();
        assert_eq!(v, vec![&0, &1, &2, &3, &4, &5, &6, &7]);

        let v: Vec<_> = buf.slice(0_isize..3_isize).rev().collect();
        assert_eq!(v, vec![&5, &6, &7]);

        let mut iter = buf.slice(2_isize..6_isize);
        assert_eq!(iter.next_back(), Some(&2));
        assert_eq!(iter.next_back(), Some(&3));
        assert_eq!(iter.next(), Some(&5));
        assert_eq!(iter.next(), Some(&4));
        assert_eq!(iter.next(), None);
        assert_eq!(iter.next_back(), None);
    }

    #[test]
    fn test_slice_iter_traits() {
        let (_data, buf) = make_buf(8, 8);

        let mut iter = buf.slice(0_isize..15_isize);
        assert_eq!(iter.size_hint(), (15, Some(15)));
        assert_eq!(iter.len(), 15);

        iter.next();
        assert_eq!(iter.size_hint(), (14, Some(14)));
        assert_eq!(iter.len(), 14);

        let mut iter = buf.slice(0_isize..2_isize);
        iter.next();
        iter.next();
        assert_eq!(iter.next(), None);
        assert_eq!(iter.next(), None);
        assert_eq!(iter.next_back(), None);
    }

    #[test]
    fn test_slice_mut_modification() {
        let (_data, mut buf) = make_buf(8, 8);

        for item in buf.slice_mut(0_isize..3_isize) {
            *item += 100;
        }

        assert_eq!(buf[0], 107);
        assert_eq!(buf[1], 106);
        assert_eq!(buf[2], 105);
        assert_eq!(buf[3], 4);

        for item in buf.slice_mut(-2_isize..).rev() {
            *item *= 2;
        }

        assert_eq!(buf[-1], 0);
        assert_eq!(buf[-2], 2);
    }

    #[test]
    fn test_slice_mut_clamps_to_size_without_aliasing() {
        let (_data, mut buf) = make_buf(4, 4);
        let refs: Vec<&mut u32> = buf.slice_mut(0_isize..10_isize).collect();
        assert_eq!(refs.len(), 4);
        for item in refs {
            *item += 1;
        }
        assert_eq!(arr::<_, 4>(buf.iter().copied()), [4, 3, 2, 1]);
    }

    #[test]
    fn test_cbuf2n_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<CBuf2N<i16>>();
    }

    #[test]
    fn cbuf2n_satisfies_collections_traits_laws() {
        use collections_traits::laws::{
            BoundedLaws, CollectionLaws, OverwriteLaws, CircularLaws, SequenceLaws,
        };
        use verify_core::{CheckConfig, Sample};

        struct OwnedCBuf4 {
            storage: std::boxed::Box<[i32; 4]>,
            buf: CBuf2N<i32>,
        }

        impl core::fmt::Debug for OwnedCBuf4 {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.debug_list().entries(self.buf.iter()).finish()
            }
        }

        impl Clone for OwnedCBuf4 {
            fn clone(&self) -> Self {
                let mut storage = std::boxed::Box::new([0i32; 4]);
                let (older, newer) = self.buf.as_slices();
                let mut i = 0;
                for &v in older.iter().chain(newer.iter()) {
                    storage[i] = v;
                    i += 1;
                }
                let ptr = storage.as_mut_ptr();
                let buf = unsafe { CBuf2N::from_raw_parts(ptr, 4).unwrap() };
                Self { storage, buf }
            }
        }

        impl Sample for OwnedCBuf4 {
            fn sample(count: usize) -> Vec<Self> {
                let seeds = [
                    [1, 2, 3, 4],
                    [10, 20, 30, 40],
                    [-5, 0, 5, 10],
                    [7, 7, 7, 7],
                ];
                seeds
                    .into_iter()
                    .take(count)
                    .map(|arr| {
                        let mut storage = std::boxed::Box::new(arr);
                        let ptr = storage.as_mut_ptr();
                        let buf = unsafe { CBuf2N::from_raw_parts(ptr, 4).unwrap() };
                        Self { storage, buf }
                    })
                    .collect()
            }
        }

        impl Collection for OwnedCBuf4 {
            type Item = i32;
            fn fold<'a, B, F>(&'a self, init: B, f: F) -> B
            where
                F: FnMut(B, &'a i32) -> B,
            {
                let _ = &self.storage;
                self.buf.fold(init, f)
            }
            fn len(&self) -> usize {
                Collection::len(&self.buf)
            }
        }
        impl Sequence for OwnedCBuf4 {
            fn get(&self, index: usize) -> Option<&i32> {
                Sequence::get(&self.buf, index)
            }
        }
        impl Bounded for OwnedCBuf4 {
            fn limit(&self) -> usize {
                Bounded::limit(&self.buf)
            }
        }
        impl Circular for OwnedCBuf4 {
            fn circular_get(&self, index: usize) -> &i32 {
                self.buf.circular_get(index)
            }
            fn circular_at(&self, index: isize) -> &i32 {
                self.buf.circular_at(index)
            }
        }
        impl Overwrite for OwnedCBuf4 {
            fn overwrite(&mut self, item: i32) -> i32 {
                self.buf.overwrite(item)
            }
        }

        let cfg = CheckConfig::default();
        let samples = OwnedCBuf4::sample(4);
        assert!(<OwnedCBuf4 as CollectionLaws>::verify(&cfg, &samples).is_ok());
        assert!(<OwnedCBuf4 as SequenceLaws>::verify(&cfg, &samples).is_ok());
        assert!(<OwnedCBuf4 as BoundedLaws>::verify(&cfg, &samples).is_ok());
        assert!(<OwnedCBuf4 as CircularLaws>::verify(&cfg, &samples).is_ok());
        assert!(<OwnedCBuf4 as OverwriteLaws>::verify(&cfg, &samples).is_ok());

        // Проверка согласованности sample_lag с хронологическим Ring
        let mut s = OwnedCBuf4::sample(1).pop().unwrap();
        let evicted = s.buf.push_sample(99);
        assert_eq!(evicted, 1);
        assert_eq!(*s.buf.sample_lag(0), 99);
        assert_eq!(*s.buf.sample_lag(1), 4);
        assert_eq!(*s.buf.circular_get(0), 2);
        assert_eq!(*s.buf.circular_get(3), 99);
    }
}
