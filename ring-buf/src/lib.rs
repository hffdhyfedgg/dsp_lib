//! Кольцевые буферы фиксированной ёмкости для `no_std` без аллокатора.
//!
//! # Ментальная модель
//! - Память предоставляется извне (сырые указатели) — готова к интеграции с C по ABI (`#[repr(C)]`).
//! - Ёмкость — ненулевая степень двойки (`size > 0 && size.is_power_of_two()`), закольцовывание одной побитовой маской (`& self.mask`).
//! - Хранилище всегда полностью инициализировано после конструктора, буфер всегда полон.
//! - Горячие методы (`push`, `get`, `iter`, `as_slices`) не возвращают `Option`/`Result` и не паникуют.

// Тестам нужен std (харнесс, assert!, атомики), продукту — нет.
#![cfg_attr(not(test), no_std)]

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
pub use traits::RingBuffer;
