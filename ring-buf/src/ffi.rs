//! Соответствие кодов ошибок для привязок к C (`dema_err.h`).

use crate::error::CBufError;

/// FFI-коды ошибок.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiError {
    /// Успех (0).
    Ok = 0,
    /// Нулевой указатель (-1).
    NullPointer = -1,
    /// Неверный аргумент/размеры (-2).
    InvalidArg = -2,
    /// Ошибка выделения памяти (-3).
    MemAlloc = -3,
    /// Не найдено (-4).
    NotFound = -4,
    /// Операция не поддерживается (-7).
    NotSupported = -7,
    /// Буфер пуст (-10).
    ///
    /// Код сохранён, потому что перечисление зеркалит `dema_err.h`: C-сторона
    /// вправе его вернуть. В `CBufError` такого варианта больше нет — буфер
    /// всегда полон, поэтому из Rust он не возникает.
    BufferEmpty = -10,
}

impl From<FfiError> for i32 {
    #[inline]
    fn from(err: FfiError) -> Self {
        err as i32
    }
}

impl From<CBufError> for FfiError {
    #[inline]
    fn from(err: CBufError) -> Self {
        match err {
            CBufError::NullPointer => FfiError::NullPointer,
            CBufError::CapacityZero | CBufError::NotPowerOfTwo | CBufError::Misaligned => FfiError::InvalidArg,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_codes() {
        assert_eq!(i32::from(FfiError::Ok), 0);
        assert_eq!(i32::from(FfiError::NullPointer), -1);
        assert_eq!(i32::from(FfiError::InvalidArg), -2);
        assert_eq!(i32::from(FfiError::MemAlloc), -3);
        assert_eq!(i32::from(FfiError::NotFound), -4);
        assert_eq!(i32::from(FfiError::NotSupported), -7);
        assert_eq!(i32::from(FfiError::BufferEmpty), -10);
    }

    #[test]
    fn cbuf_error_to_ffi() {
        assert_eq!(FfiError::from(CBufError::NullPointer), FfiError::NullPointer);
        assert_eq!(FfiError::from(CBufError::CapacityZero), FfiError::InvalidArg);
        assert_eq!(FfiError::from(CBufError::NotPowerOfTwo), FfiError::InvalidArg);
        assert_eq!(FfiError::from(CBufError::Misaligned), FfiError::InvalidArg);
    }
}
