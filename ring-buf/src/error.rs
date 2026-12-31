//! Ошибки кольцевых буферов.
//!
//! В обычном режиме это дешёвый enum без полей: единица информации — сам
//! дискриминант, ни строк, ни аллокаций. Текстовое описание (`Display`)
//! компилируется только с фичей `error-text`.

#[cfg(feature = "error-text")]
use core::fmt;

/// Ошибки кольцевого буфера. Возникают только в конструкторах: горячие методы
/// (`push`, `get`, итерация) не возвращают ни `Option`, ни `Result`.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CBufError {
    /// Ёмкость должна быть больше нуля.
    CapacityZero,
    /// Ёмкость должна быть степенью двойки.
    NotPowerOfTwo,
    /// Передан нулевой указатель.
    NullPointer,
    /// Базовый указатель не выровнен под `T` (`A-14`, `S-2`).
    Misaligned,
}

/// Вербализация ошибок — только под фичей. Без неё в бинарник не попадает
/// ни одной строки.
#[cfg(feature = "error-text")]
impl fmt::Display for CBufError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl CBufError {
    /// Текстовое описание ошибки. Доступно только с фичей `error-text`.
    #[cfg(feature = "error-text")]
    #[inline]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CapacityZero => "capacity must be greater than zero",
            Self::NotPowerOfTwo => "capacity must be a power of two",
            Self::NullPointer => "null pointer",
            Self::Misaligned => "misaligned pointer",
        }
    }
}

/// Специализированный `Result` для кольцевых буферов.
pub type CBufResult<T> = Result<T, CBufError>;
