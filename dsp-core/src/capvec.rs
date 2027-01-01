//! Минималистичный вектор с фиксированной ёмкостью для `no_std` / `no_alloc`.
//! Память предоставляется извне (например, из C). Структура не владеет буфером,
//! но управляет логической длиной и корректно вызывает деструкторы элементов.

// #![no_std] должен быть в корне крейта (lib.rs / main.rs), а не в модуле.

use core::marker::PhantomData;
use core::ptr::NonNull;

// ─────────────────────────────────────────────
// Ошибки
// ─────────────────────────────────────────────

/// Дешёвый enum без данных. В релизе — просто дискриминант.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Error {
    /// Ёмкость исчерпана, расширение невозможно.
    Full,
    /// Индекс за пределами логической длины.
    IndexOutOfBounds,
    /// Итератор дал меньше элементов, чем ёмкость.
    InsufficientInit,
}

#[cfg(feature = "error-text")]
impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Full => f.write_str("CapVec: capacity exhausted"),
            Self::IndexOutOfBounds => f.write_str("CapVec: index out of bounds"),
            Self::InsufficientInit => {
                f.write_str("CapVec: iterator provided fewer elements than capacity")
            }
        }
    }
}

// ─────────────────────────────────────────────
// Основная структура
// ─────────────────────────────────────────────

/// Вектор с фиксированной ёмкостью на внешнем буфере.
///
/// * `ptr` — сырой указатель на буфер из `cap` элементов (приходит из C).
/// * `len` — логическая длина (сколько элементов «видимо»).
/// * `cap` — максимальная ёмкость, неизменна после создания.
///
/// Память **не освобождается** этой структурой — только дропаются элементы.
#[derive(Debug)]
#[repr(C)]
pub struct CapVec<T> {
    ptr: NonNull<T>,
    len: usize,
    cap: usize,
    _marker: PhantomData<T>,
}

// Безопасно передавать между потоками, если T позволяет.
unsafe impl<T: Send> Send for CapVec<T> {}
unsafe impl<T: Sync> Sync for CapVec<T> {}

impl<T> CapVec<T> {
    // ─── Конструкторы ────────────────────────

    /// Создаёт `CapVec`, инициализируя все `cap` слотов из итератора и выставляя `len = 0`.
    /// Берёт ровно `cap` элементов. Если итератор исчерпан раньше — ошибка.
    ///
    /// Если требуется, чтобы все записанные элементы сразу были видимы (`len == cap`),
    /// используйте [`CapVec::from_iter_full`].
    ///
    /// # Safety
    /// * `ptr` ненулевой и валиден для записи `cap * size_of::<T>()` байт.
    /// * Выравнивание достаточно для `T` (4 байта — рекомендация производительности).
    /// * Буфер живёт не меньше `CapVec` и не имеет конфликтующего алиасинга.
    /// * Освобождение буфера — обязанность вызывающей стороны (`CapVec` дропает элементы, но не память).
    #[inline]
    pub unsafe fn from_iter<I>(ptr: *mut T, cap: usize, iter: I) -> Result<Self, Error>
    where
        I: IntoIterator<Item = T>,
    {
        debug_assert!(!ptr.is_null() && ptr.is_aligned(), "CapVec pointer must be non-null and aligned for T");
        let mut p = ptr;
        let mut count: usize = 0;

        for item in iter {
            if count >= cap {
                break; // взяли достаточно, игнорируем остаток
            }
            unsafe {
                p.write(item);
                p = p.add(1);
            }
            count += 1;
        }

        if count < cap {
            // Откат: дропаем то, что успели инициализировать
            let mut rollback = ptr;
            for _ in 0..count {
                unsafe {
                    rollback.drop_in_place();
                    rollback = rollback.add(1);
                }
            }
            return Err(Error::InsufficientInit);
        }

        Ok(Self {
            ptr: unsafe { NonNull::new_unchecked(ptr) },
            len: 0,
            cap,
            _marker: PhantomData,
        })
    }

    /// Создаёт `CapVec`, заполняя весь буфер из итератора и сразу выставляя `len = cap`.
    ///
    /// # Safety
    /// * `ptr` валиден для записи `cap * size_of::<T>()` байт.
    /// * Выравнивание достаточно для `T`.
    /// * Буфер живёт не меньше `CapVec`.
    /// * Освобождение буфера — обязанность вызывающей стороны.
    #[inline]
    pub unsafe fn from_iter_full<I>(ptr: *mut T, cap: usize, iter: I) -> Result<Self, Error>
    where
        I: IntoIterator<Item = T>,
    {
        let mut v = unsafe { Self::from_iter(ptr, cap, iter)? };
        v.len = cap;
        Ok(v)
    }

    /// Создаёт `CapVec` на уже инициализированном буфере.
    ///
    /// # Safety
    /// * `ptr` валиден для чтения/записи `cap * size_of::<T>()` байт.
    /// * **Все `cap` элементов должны быть инициализированы** (не мусор).
    /// * Выравнивание достаточно для `T`.
    /// * Буфер живёт не меньше `CapVec`.
    /// * На всём времени жизни `CapVec` отсутствует конкурентный доступ к буферу (в том числе
    ///   из вызывающей C-стороны и других потоков) — это обосновывает `Send`/`Sync`.
    /// * Освобождение буфера — обязанность вызывающей стороны.
    #[inline]
    pub unsafe fn from_raw_parts(ptr: *mut T, len: usize, cap: usize) -> Self {
        debug_assert!(!ptr.is_null() && ptr.is_aligned(), "CapVec pointer must be non-null and aligned for T");
        debug_assert!(len <= cap); // только в дебаге, в релизе — доверяем
        Self {
            ptr: unsafe { NonNull::new_unchecked(ptr) },
            len,
            cap,
            _marker: PhantomData,
        }
    }

    /// Разбирает `CapVec` на `(ptr, len, cap)` без вызова `Drop` для элементов.
    ///
    /// Полезно на границе C-ABI, когда владение буфером и инициализированными элементами
    /// возвращается вызывающей стороне.
    #[inline]
    pub fn into_raw_parts(self) -> (*mut T, usize, usize) {
        let me = core::mem::ManuallyDrop::new(self);
        (me.ptr.as_ptr(), me.len, me.cap)
    }

    // ─── Метрики ────────────────────────────

    #[inline]
    /// Возвращает текущее число инициализированных элементов.
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    /// Возвращает максимальную фиксированную ёмкость буфера.
    pub fn capacity(&self) -> usize {
        self.cap
    }

    #[inline]
    /// Возвращает `true`, если вектор не содержит элементов.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    /// Возвращает `true`, если вектор заполнен до `capacity`.
    pub fn is_full(&self) -> bool {
        self.len == self.cap
    }

    #[inline]
    /// Возвращает число свободных слотов (`capacity - len`).
    pub fn remaining(&self) -> usize {
        self.cap - self.len
    }

    // ─── Горячие методы (без проверок) ──────

    /// Добавляет элемент. **Не проверяет** ёмкость.
    ///
    /// # Safety
    /// `self.len < self.cap`
    #[inline]
    pub unsafe fn push_unchecked(&mut self, value: T) {
        unsafe {
            let dst = self.ptr.as_ptr().add(self.len);
            let _old = core::ptr::replace(dst, value);
        }
        self.len += 1;
    }

    /// Увеличивает логическую длину на `n`. Элементы уже инициализированы.
    ///
    /// # Safety
    /// `self.len + n <= self.cap`
    #[inline]
    pub unsafe fn extend_unchecked(&mut self, n: usize) {
        self.len += n;
    }

    /// Устанавливает логическую длину напрямую (полезно после заполнения из C).
    ///
    /// # Safety
    /// * `new_len <= self.cap`
    /// * **Все элементы `0..self.cap` должны быть инициализированы**: `Drop` вызывает
    ///   `drop_in_place` на всём диапазоне `0..self.cap`, а `push_unchecked` использует
    ///   `ptr::replace` по индексу `self.len`.
    #[inline]
    pub unsafe fn set_len(&mut self, new_len: usize) {
        self.len = new_len;
    }

    /// Чтение по индексу без проверки.
    ///
    /// # Safety
    /// `index < self.len`
    #[inline]
    pub unsafe fn get_unchecked(&self, index: usize) -> &T {
        unsafe { &*self.ptr.as_ptr().add(index) }
    }

    /// Мутабельное чтение по индексу без проверки.
    ///
    /// # Safety
    /// `index < self.len`
    #[inline]
    pub unsafe fn get_unchecked_mut(&mut self, index: usize) -> &mut T {
        unsafe { &mut *self.ptr.as_ptr().add(index) }
    }

    /// Запись по индексу без проверки. Дропает старое значение.
    ///
    /// # Safety
    /// `index < self.len`
    #[inline]
    pub unsafe fn set_unchecked(&mut self, index: usize, value: T) {
        unsafe {
            let dst = self.ptr.as_ptr().add(index);
            let _old = core::ptr::replace(dst, value);
        }
    }

    // ─── Холодные методы (безопасные) ───────

    /// Добавляет элемент, проверяя ёмкость.
    #[inline]
    pub fn try_push(&mut self, value: T) -> Result<(), Error> {
        if self.len >= self.cap {
            return Err(Error::Full);
        }
        unsafe { self.push_unchecked(value) }
        Ok(())
    }

    /// Увеличивает логическую длину `len` на `n` поверх уже инициализированных слотов, проверяя ёмкость.
    #[inline]
    pub fn try_extend(&mut self, n: usize) -> Result<(), Error> {
        if n > self.cap - self.len {
            return Err(Error::Full);
        }
        self.len += n;
        Ok(())
    }

    /// Чтение по индексу.
    #[inline]
    pub fn get(&self, index: usize) -> Option<&T> {
        if index >= self.len {
            return None;
        }
        Some(unsafe { self.get_unchecked(index) })
    }

    /// Мутабельное чтение по индексу.
    #[inline]
    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        if index >= self.len {
            return None;
        }
        Some(unsafe { self.get_unchecked_mut(index) })
    }

    /// Запись по индексу. Возвращает `Result`.
    #[inline]
    pub fn set(&mut self, index: usize, value: T) -> Result<(), Error> {
        if index >= self.len {
            return Err(Error::IndexOutOfBounds);
        }
        unsafe { self.set_unchecked(index, value) }
        Ok(())
    }

    /// Сбрасывает логическую длину в 0. Элементы не дропаются здесь —
    /// они остаются инициализированными и будут дропнуты в `Drop`.
    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
    }

    // ─── Слайсы и сырые указатели ───────────

    #[inline]
    /// Возвращает срез всех инициализированных элементов.
    pub fn as_slice(&self) -> &[T] {
        unsafe { core::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }

    #[inline]
    /// Возвращает изменяемый срез всех инициализированных элементов.
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        unsafe { core::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }

    #[inline]
    /// Возвращает сырой неизменяемый указатель на начало буфера.
    pub fn as_ptr(&self) -> *const T {
        self.ptr.as_ptr()
    }

    #[inline]
    /// Возвращает сырой изменяемый указатель на начало буфера.
    pub fn as_mut_ptr(&mut self) -> *mut T {
        self.ptr.as_ptr()
    }

    // ─── Итераторы ──────────────────────────

    #[inline]
    /// Возвращает итератор по неизменяемым ссылкам на элементы.
    pub fn iter(&self) -> Iter<'_, T> {
        self.as_slice().iter()
    }

    #[inline]
    /// Возвращает итератор по изменяемым ссылкам на элементы.
    pub fn iter_mut(&mut self) -> IterMut<'_, T> {
        self.as_mut_slice().iter_mut()
    }
}

impl<T: Clone> CapVec<T> {
    /// Создаёт `CapVec`, заполняя весь буфер клонами `init`.
    ///
    /// # Safety
    /// Те же требования, что для `from_iter`.
    #[inline]
    pub unsafe fn new_filled(ptr: *mut T, cap: usize, init: T) -> Self {
        debug_assert!(!ptr.is_null() && ptr.is_aligned(), "CapVec pointer must be non-null and aligned for T");
        let mut p = ptr;
        for _ in 0..cap {
            unsafe {
                p.write(init.clone());
                p = p.add(1);
            }
        }
        // init дропается при выходе из функции
        Self {
            ptr: unsafe { NonNull::new_unchecked(ptr) },
            len: 0,
            cap,
            _marker: PhantomData,
        }
    }

    /// Создаёт `CapVec`, заполняя все `cap` слотов копиями `val` и устанавливая `len = cap`.
    ///
    /// # Safety
    /// * `ptr` валиден для записи `cap * size_of::<T>()` байт и выровнен для `T`.
    /// * Буфер живёт не меньше `CapVec`; конкурентный доступ извне отсутствует.
    /// * Освобождение буфера — обязанность вызывающей стороны.
    #[inline]
    pub unsafe fn new_filled_full(ptr: *mut T, cap: usize, val: T) -> Self
    where
        T: Clone,
    {
        let mut v = unsafe { Self::new_filled(ptr, cap, val) };
        v.len = cap;
        v
    }
}

// ─────────────────────────────────────────────
// Drop — дропаем все `cap` элементов.
// Память буфера НЕ освобождаем.
// ─────────────────────────────────────────────

impl<T> Drop for CapVec<T> {
    fn drop(&mut self) {
        let mut p = self.ptr.as_ptr();
        for _ in 0..self.cap {
            unsafe {
                p.drop_in_place();
                p = p.add(1);
            }
        }
    }
}

// ─────────────────────────────────────────────
// Index / IndexMut (безопасная проверка границ, A-17)
// Горячий доступ без проверки границ — только через `unsafe fn get_unchecked*`.
// ─────────────────────────────────────────────

impl<T> core::ops::Index<usize> for CapVec<T> {
    type Output = T;

    #[inline]
    fn index(&self, index: usize) -> &Self::Output {
        &self.as_slice()[index]
    }
}

impl<T> core::ops::IndexMut<usize> for CapVec<T> {
    #[inline]
    fn index_mut(&mut self, index: usize) -> &mut Self::Output {
        &mut self.as_mut_slice()[index]
    }
}

// ─────────────────────────────────────────────
// Deref / DerefMut
// ─────────────────────────────────────────────

impl<T> core::ops::Deref for CapVec<T> {
    type Target = [T];

    #[inline]
    fn deref(&self) -> &[T] {
        self.as_slice()
    }
}

impl<T> core::ops::DerefMut for CapVec<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [T] {
        self.as_mut_slice()
    }
}

// ─────────────────────────────────────────────
// IntoIterator
// ─────────────────────────────────────────────

impl<'a, T> IntoIterator for &'a CapVec<T> {
    type Item = &'a T;
    type IntoIter = Iter<'a, T>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut CapVec<T> {
    type Item = &'a mut T;
    type IntoIter = IterMut<'a, T>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

// ─────────────────────────────────────────────
// Итераторы (делегированы core::slice::Iter / IterMut)
// ─────────────────────────────────────────────

/// Иммутабельный итератор по видимой части (`0..len`).
pub type Iter<'a, T> = core::slice::Iter<'a, T>;

/// Мутабельный итератор по видимой части (`0..len`).
pub type IterMut<'a, T> = core::slice::IterMut<'a, T>;

// ─────────────────────────────────────────────
// Тесты
// ─────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    use core::sync::atomic::{AtomicU32, Ordering};

    struct AtomicDropCounter<'a> {
        _value: u32,
        counter: &'a AtomicU32,
    }

    impl Drop for AtomicDropCounter<'_> {
        fn drop(&mut self) {
            self.counter.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn t01_from_iter_success() {
        let mut buf: [u32; 4] = [0; 4];
        let vec =
            unsafe { CapVec::from_iter(buf.as_mut_ptr(), 4, [1, 2, 3, 4].into_iter()).unwrap() };
        assert_eq!(vec.len(), 0);
        assert_eq!(vec.capacity(), 4);
    }

    #[test]
    fn t02_from_iter_insufficient() {
        let mut buf: [u32; 4] = [0; 4];
        let res = unsafe { CapVec::from_iter(buf.as_mut_ptr(), 4, [1, 2].into_iter()) };
        assert!(res.is_err());
        assert_eq!(res.unwrap_err(), Error::InsufficientInit);
    }

    #[test]
    fn t03_from_iter_excess() {
        let mut buf: [u32; 4] = [0; 4];
        let vec = unsafe {
            CapVec::from_iter(buf.as_mut_ptr(), 4, [1, 2, 3, 4, 5, 6].into_iter()).unwrap()
        };
        assert_eq!(vec.len(), 0);
        assert_eq!(vec.capacity(), 4);
    }

    #[test]
    fn t04_from_raw_parts() {
        let mut buf: [u32; 4] = [10, 20, 30, 40];
        let vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 2, 4) };
        assert_eq!(vec.len(), 2);
        assert_eq!(vec.capacity(), 4);
    }

    #[test]
    fn t05_new_filled() {
        let mut buf: [u32; 4] = [0; 4];
        let vec = unsafe { CapVec::new_filled(buf.as_mut_ptr(), 4, 42) };
        assert_eq!(vec.len(), 0);
        assert_eq!(vec.capacity(), 4);
        let slice = unsafe { core::slice::from_raw_parts(buf.as_ptr(), 4) };
        assert_eq!(slice, &[42, 42, 42, 42]);
    }

    #[test]
    fn t06_try_push_full() {
        let mut buf: [u32; 2] = [0; 2];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 0, 2) };
        assert!(vec.try_push(1).is_ok());
        assert!(vec.try_push(2).is_ok());
        assert_eq!(vec.try_push(3).unwrap_err(), Error::Full);
    }

    #[test]
    fn t07_push_unchecked() {
        let mut buf: [u32; 2] = [0; 2];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 0, 2) };
        unsafe {
            vec.push_unchecked(10);
        }
        assert_eq!(vec.len(), 1);
        assert_eq!(vec.as_slice(), &[10]);
    }

    #[test]
    fn t08_get_valid() {
        let mut buf: [u32; 2] = [0; 2];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 1, 2) };
        vec.as_mut_slice()[0] = 99;
        assert_eq!(vec.get(0), Some(&99));
    }

    #[test]
    fn t09_get_invalid() {
        let mut buf: [u32; 2] = [0; 2];
        let vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 1, 2) };
        assert_eq!(vec.get(1), None);
    }

    #[test]
    fn t10_set_valid() {
        let mut buf: [u32; 2] = [0; 2];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 1, 2) };
        assert!(vec.set(0, 55).is_ok());
        assert_eq!(vec.as_slice()[0], 55);
    }

    #[test]
    fn t11_set_invalid() {
        let mut buf: [u32; 2] = [0; 2];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 1, 2) };
        assert_eq!(vec.set(1, 55).unwrap_err(), Error::IndexOutOfBounds);
    }

    #[test]
    fn t12_try_extend_ok() {
        let mut buf: [u32; 4] = [0; 4];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 0, 4) };
        assert!(vec.try_extend(2).is_ok());
        assert_eq!(vec.len(), 2);
    }

    #[test]
    fn t13_try_extend_overflow() {
        let mut buf: [u32; 4] = [0; 4];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 2, 4) };
        assert!(vec.try_extend(usize::MAX).is_err());
        assert_eq!(vec.len(), 2);
    }

    #[test]
    fn t14_try_extend_boundary_ok() {
        let mut buf: [u32; 4] = [0; 4];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 2, 4) };
        assert!(vec.try_extend(2).is_ok());
        assert_eq!(vec.len(), 4);
    }

    #[test]
    fn t15_try_extend_boundary_fail() {
        let mut buf: [u32; 4] = [0; 4];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 2, 4) };
        assert!(vec.try_extend(3).is_err());
        assert_eq!(vec.len(), 2);
    }

    #[test]
    fn t16_clear() {
        let mut buf: [u32; 4] = [0; 4];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 3, 4) };
        vec.clear();
        assert_eq!(vec.len(), 0);
        assert_eq!(vec.capacity(), 4);
    }

    #[test]
    fn t17_index_valid() {
        let mut buf: [u32; 2] = [10, 20];
        let vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 2, 2) };
        assert_eq!(vec[1], 20);
    }

    #[test]
    fn t18_index_mut_valid() {
        let mut buf: [u32; 2] = [10, 20];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 2, 2) };
        vec[1] = 30;
        assert_eq!(vec[1], 30);
    }

    #[test]
    fn t19_deref() {
        let mut buf: [u32; 4] = [1, 2, 3, 4];
        let vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 4, 4) };
        assert_eq!(vec.len(), 4);
        assert!(vec.contains(&3));
    }

    #[test]
    fn t20_iter_forward() {
        let mut buf: [u32; 3] = [10, 20, 30];
        let vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 3, 3) };
        let mut iter = vec.iter();
        assert_eq!(iter.size_hint(), (3, Some(3)));
        assert_eq!(iter.next(), Some(&10));
        assert_eq!(iter.next(), Some(&20));
        assert_eq!(iter.next(), Some(&30));
        assert_eq!(iter.next(), None);
    }

    #[test]
    fn t21_iter_backward() {
        let mut buf: [u32; 3] = [10, 20, 30];
        let vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 3, 3) };
        let mut iter = vec.iter();
        assert_eq!(iter.next_back(), Some(&30));
        assert_eq!(iter.next_back(), Some(&20));
        assert_eq!(iter.next_back(), Some(&10));
        assert_eq!(iter.next_back(), None);
    }

    #[test]
    fn t22_iter_mut_forward() {
        let mut buf: [u32; 2] = [1, 2];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 2, 2) };
        for x in vec.iter_mut() {
            *x *= 10;
        }
        assert_eq!(vec.as_slice(), &[10, 20]);
    }

    #[test]
    fn t23_iter_mut_backward() {
        let mut buf: [u32; 2] = [1, 2];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 2, 2) };
        let mut iter = vec.iter_mut();
        *iter.next_back().unwrap() = 100;
        assert_eq!(vec.as_slice(), &[1, 100]);
    }

    #[test]
    #[should_panic]
    fn t18b_index_oob_panics_safely_a17() {
        let mut buf: [u32; 2] = [10, 20];
        let vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 1, 2) };
        let _ = vec[1];
    }

    #[test]
    #[should_panic]
    fn t18c_index_mut_oob_panics_safely_a17() {
        let mut buf: [u32; 2] = [10, 20];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 1, 2) };
        vec[1] = 99;
    }

    #[test]
    fn t24_drop_all_elements() {
        let drops = AtomicU32::new(0);
        let mut buf: [core::mem::MaybeUninit<AtomicDropCounter<'_>>; 4] = [
            core::mem::MaybeUninit::uninit(),
            core::mem::MaybeUninit::uninit(),
            core::mem::MaybeUninit::uninit(),
            core::mem::MaybeUninit::uninit(),
        ];
        let counters = [
            AtomicDropCounter { _value: 0, counter: &drops },
            AtomicDropCounter { _value: 1, counter: &drops },
            AtomicDropCounter { _value: 2, counter: &drops },
            AtomicDropCounter { _value: 3, counter: &drops },
        ];
        let vec = unsafe {
            CapVec::from_iter(buf.as_mut_ptr().cast(), 4, counters.into_iter()).unwrap()
        };
        assert_eq!(vec.len(), 0);
        drop(vec);
        assert_eq!(drops.load(Ordering::Relaxed), 4);
    }

    #[test]
    fn t25_drop_after_clear() {
        let drops = AtomicU32::new(0);
        let mut buf: [core::mem::MaybeUninit<AtomicDropCounter<'_>>; 2] = [
            core::mem::MaybeUninit::uninit(),
            core::mem::MaybeUninit::uninit(),
        ];
        let counters = [
            AtomicDropCounter { _value: 0, counter: &drops },
            AtomicDropCounter { _value: 1, counter: &drops },
        ];
        let mut vec = unsafe {
            CapVec::from_iter(buf.as_mut_ptr().cast(), 2, counters.into_iter()).unwrap()
        };
        unsafe {
            vec.push_unchecked(AtomicDropCounter { _value: 2, counter: &drops });
        }
        vec.clear();
        drop(vec);
        assert_eq!(drops.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn t26_drop_partial_fill() {
        let drops = AtomicU32::new(0);
        let mut buf: [core::mem::MaybeUninit<AtomicDropCounter<'_>>; 4] = [
            core::mem::MaybeUninit::uninit(),
            core::mem::MaybeUninit::uninit(),
            core::mem::MaybeUninit::uninit(),
            core::mem::MaybeUninit::uninit(),
        ];
        let counters = [
            AtomicDropCounter { _value: 0, counter: &drops },
            AtomicDropCounter { _value: 1, counter: &drops },
            AtomicDropCounter { _value: 2, counter: &drops },
            AtomicDropCounter { _value: 3, counter: &drops },
        ];
        let mut vec = unsafe {
            CapVec::from_iter(buf.as_mut_ptr().cast(), 4, counters.into_iter()).unwrap()
        };
        unsafe {
            vec.push_unchecked(AtomicDropCounter { _value: 100, counter: &drops });
            vec.push_unchecked(AtomicDropCounter { _value: 101, counter: &drops });
        }
        drop(vec);
        assert_eq!(drops.load(Ordering::Relaxed), 6);
    }

    #[test]
    fn t27_cap_zero() {
        let mut buf: [u32; 0] = [];
        let mut vec = unsafe { CapVec::from_raw_parts(buf.as_mut_ptr(), 0, 0) };
        assert!(vec.is_empty());
        assert!(vec.is_full());
        assert_eq!(vec.try_push(1).unwrap_err(), Error::Full);
        drop(vec);
    }

    #[test]
    fn t28_from_iter_cap_zero() {
        let mut buf: [u32; 0] = [];
        let vec = unsafe { CapVec::from_iter(buf.as_mut_ptr(), 0, [1, 2, 3].into_iter()).unwrap() };
        assert_eq!(vec.capacity(), 0);
    }

    #[test]
    fn t29_owning_types() {
        let drops = AtomicU32::new(0);
        let mut buf: [core::mem::MaybeUninit<AtomicDropCounter<'_>>; 2] = [
            core::mem::MaybeUninit::uninit(),
            core::mem::MaybeUninit::uninit(),
        ];
        let counters = [
            AtomicDropCounter { _value: 0, counter: &drops },
            AtomicDropCounter { _value: 1, counter: &drops },
        ];
        let vec = unsafe {
            CapVec::from_iter(buf.as_mut_ptr().cast(), 2, counters.into_iter()).unwrap()
        };
        drop(vec);
        assert_eq!(drops.load(Ordering::Relaxed), 2);
    }
}

// ─────────────────────────────────────────────
// Интеграция с `collections-traits`
// ─────────────────────────────────────────────

impl<T> collections_traits::Collection for CapVec<T> {
    type Item = T;

    #[inline]
    fn fold<'a, B, F>(&'a self, init: B, f: F) -> B
    where
        F: FnMut(B, &'a Self::Item) -> B,
    {
        self.as_slice().iter().fold(init, f)
    }

    #[inline(always)]
    fn len(&self) -> usize {
        self.len
    }

    #[inline(always)]
    fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl<T> collections_traits::Sequence for CapVec<T> {
    #[inline(always)]
    fn get(&self, index: usize) -> Option<&Self::Item> {
        CapVec::get(self, index)
    }
}

impl<T> collections_traits::SequenceMut for CapVec<T> {
    #[inline(always)]
    fn get_mut(&mut self, index: usize) -> Option<&mut Self::Item> {
        CapVec::get_mut(self, index)
    }
}

impl<T> collections_traits::Bounded for CapVec<T> {
    #[inline(always)]
    fn limit(&self) -> usize {
        self.cap
    }
}

impl<T> collections_traits::TryPush for CapVec<T> {
    #[inline]
    fn try_push(&mut self, item: Self::Item) -> Result<(), Self::Item> {
        if self.len >= self.cap {
            return Err(item);
        }
        unsafe { self.push_unchecked(item) };
        Ok(())
    }
}

impl<T> collections_traits::Clear for CapVec<T> {
    #[inline(always)]
    fn clear(&mut self) {
        CapVec::clear(self);
    }
}

#[cfg(test)]
mod collections_traits_tests {
    use super::*;
    use collections_traits::laws::{BoundedLaws, CollectionLaws, SequenceLaws};
    use collections_traits::{Bounded, Clear, Collection, Sequence, SequenceMut, TryPush};
    use verify_core::{CheckConfig, Sample};

    #[derive(Debug)]
    struct OwnedCapVec4 {
        _storage: std::boxed::Box<[i32; 4]>,
        vec: CapVec<i32>,
    }

    impl Sample for OwnedCapVec4 {
        fn sample(count: usize) -> std::vec::Vec<Self> {
            let seeds = [
                ([0, 0, 0, 0], 0usize),
                ([10, 20, 30, 40], 3),
                ([1, 2, 1, 3], 4),
                ([-5, 7, -5, 0], 2),
            ];
            seeds
                .into_iter()
                .take(count)
                .map(|(arr, len)| {
                    let mut storage = std::boxed::Box::new(arr);
                    let ptr = storage.as_mut_ptr();
                    let vec = unsafe { CapVec::from_raw_parts(ptr, len, 4) };
                    Self {
                        _storage: storage,
                        vec,
                    }
                })
                .collect()
        }
    }

    impl Collection for OwnedCapVec4 {
        type Item = i32;
        fn fold<'a, B, F>(&'a self, init: B, f: F) -> B
        where
            F: FnMut(B, &'a i32) -> B,
        {
            self.vec.fold(init, f)
        }
        fn len(&self) -> usize {
            Collection::len(&self.vec)
        }
    }
    impl Sequence for OwnedCapVec4 {
        fn get(&self, index: usize) -> Option<&i32> {
            Sequence::get(&self.vec, index)
        }
    }
    impl Bounded for OwnedCapVec4 {
        fn limit(&self) -> usize {
            Bounded::limit(&self.vec)
        }
    }

    #[test]
    fn t30_capvec_satisfies_collections_traits_laws() {
        let cfg = CheckConfig::default();
        let samples = OwnedCapVec4::sample(4);
        assert!(<OwnedCapVec4 as CollectionLaws>::verify(&cfg, &samples).is_ok());
        assert!(<OwnedCapVec4 as SequenceLaws>::verify(&cfg, &samples).is_ok());
        assert!(<OwnedCapVec4 as BoundedLaws>::verify(&cfg, &samples).is_ok());

        let mut b3 = [0_i32; 2];
        let mut v = unsafe { CapVec::from_raw_parts(b3.as_mut_ptr(), 0, 2) };
        assert_eq!(<CapVec<i32> as Bounded>::limit(&v), 2);
        assert_eq!(<CapVec<i32> as TryPush>::try_push(&mut v, 7), Ok(()));
        assert_eq!(<CapVec<i32> as TryPush>::try_push(&mut v, 9), Ok(()));
        assert_eq!(<CapVec<i32> as TryPush>::try_push(&mut v, 11), Err(11));
        assert_eq!(<CapVec<i32> as Sequence>::get(&v, 1), Some(&9));
        if let Some(slot) = <CapVec<i32> as SequenceMut>::get_mut(&mut v, 0) {
            *slot = 77;
        }
        assert_eq!(<CapVec<i32> as Sequence>::get(&v, 0), Some(&77));
        <CapVec<i32> as Clear>::clear(&mut v);
        assert_eq!(<CapVec<i32> as Collection>::len(&v), 0);
    }
}


impl<T> AsRef<[T]> for CapVec<T> {
    #[inline]
    fn as_ref(&self) -> &[T] {
        self.as_slice()
    }
}

impl<T> AsMut<[T]> for CapVec<T> {
    #[inline]
    fn as_mut(&mut self) -> &mut [T] {
        self.as_mut_slice()
    }
}

/// Лёгкая `#[repr(C)]` ссылка на неизменяемый внешний срез (`const T *` + `len`),
/// реализующая [`AsRef<[T]>`] без привязки к `'static`.
///
/// Предназначена для передачи коэффициентов из C-ABI в [`crate::FirStage`] и
/// [`crate::FilterBankStage`], когда буфер принадлежит вызывающей C-стороне.
///
/// # Параметры шаблона
/// - `T` — тип элемента внешнего среза.
#[repr(C)]
#[derive(Debug)]
pub struct ConstSliceRef<T> {
    ptr: NonNull<T>,
    len: usize,
}

impl<T> Copy for ConstSliceRef<T> {}

impl<T> Clone for ConstSliceRef<T> {
    #[inline(always)]
    fn clone(&self) -> Self {
        *self
    }
}

// SAFETY: ConstSliceRef предоставляет только разделяемый доступ `&[T]`.
unsafe impl<T: Sync> Send for ConstSliceRef<T> {}
unsafe impl<T: Sync> Sync for ConstSliceRef<T> {}

impl<T> ConstSliceRef<T> {
    /// Создаёт ссылку на внешний неизменяемый буфер из сырого указателя и длины.
    ///
    /// При `len == 0` допустимо передавать `core::ptr::null()` (внутри подставляется `NonNull::dangling()`).
    ///
    /// # Safety
    /// * При `len > 0` указатель `ptr` не равен `null`, выровнен для `T` и валиден для чтения
    ///   `len` инициализированных элементов.
    /// * Память не изменяется и не освобождается на всём времени жизни `ConstSliceRef`.
    #[inline(always)]
    pub unsafe fn from_raw_parts(ptr: *const T, len: usize) -> Self {
        let nn = if len == 0 {
            NonNull::dangling()
        } else {
            debug_assert!(!ptr.is_null() && ptr.is_aligned());
            unsafe { NonNull::new_unchecked(ptr as *mut T) }
        };
        Self { ptr: nn, len }
    }

    /// Возвращает длину среза.
    #[inline(always)]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Возвращает `true`, если длина равна нулю.
    #[inline(always)]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Возвращает разделяемый срез `&[T]`.
    #[inline(always)]
    pub fn as_slice(&self) -> &[T] {
        // SAFETY: гарантировано контрактом from_raw_parts.
        unsafe { core::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }
}

impl<T> AsRef<[T]> for ConstSliceRef<T> {
    #[inline(always)]
    fn as_ref(&self) -> &[T] {
        self.as_slice()
    }
}
