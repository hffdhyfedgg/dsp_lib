//! Кольцевые буферы фиксированной ёмкости для `no_std` без аллокатора.
//!
//! # Архитектура поверх `collections-traits` и `basic-abstracts`
//! - Универсальный трейт [`CircularBuffer`] построен на комбинации
//!   `collections_traits::{Circular, Bounded, Overwrite}` — тотальный доступ и перезапись
//!   без `Option`/`Result` и без паник на горячем пути.
//! - [`Pow2CircularBuffer`] — частный случай с ёмкостью $2^k$ (валидация [`ValidatedPow2`]
//!   через `basic_abstracts::Validated`) и индексацией битовой маской `& mask`.
//! - [`CBuf2N`] — C-ABI-совместимая (`#[repr(C)]`) реализация [`Pow2CircularBuffer`]
//!   поверх внешней памяти.
//!
//! # Пример
//! ```
//! use ring_buf::{CBuf2N, CircularBuffer};
//!
//! let mut storage = [0_i32; 4];
//! let mut buf = unsafe { CBuf2N::from_raw_parts(storage.as_mut_ptr(), 4).unwrap() };
//! buf.push_sample(10);
//! buf.push_sample(20);
//! assert_eq!(*buf.sample_lag(0), 20);
//! assert_eq!(*buf.sample_lag(1), 10);
//! ```

// Тестам нужен std (харнесс, assert!, атомики), продукту — нет.
#![cfg_attr(not(test), no_std)]
#![warn(missing_docs)]

// Сейчас работаем без Verus.
// Модуль с доказательствами и леммами нужен только верификатору.
// При обычном cargo build он полностью вырезается.
#[cfg(any(verus_only, feature = "verus"))]
pub mod verify;

pub mod cbuf2n;
pub mod error;
pub mod ffi;
pub mod traits;

pub use cbuf2n::{CBuf2N, CBufIter, CBufIterMut, CBufRangeIter, CBufRangeIterMut};
pub use error::{CBufError, CBufResult};
pub use ffi::FfiError;
pub use traits::{
    Pow2CircularBuffer, PowerOfTwoCapacity, CircularBuffer, ValidatedPow2, validate_pow2_capacity,
};
