use dsp_core::capvec;
use core::marker::PhantomData;
use ring_buf::CBuf2N;

/*======================*\
 *         Ошибки       *
\*======================*/

/*=== Буфер проверок === */
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckBufferErrors {
    CBuf(ring_buf::CBufError),
    CapVec(capvec::Error),
}
impl From<ring_buf::CBufError> for CheckBufferErrors {
    fn from(err: ring_buf::CBufError) -> Self {
        CheckBufferErrors::CBuf(err)
    }
}
impl From<capvec::Error> for CheckBufferErrors {
    fn from(err: capvec::Error) -> Self {
        CheckBufferErrors::CapVec(err)
    }
}
pub type CheckBufferResult<T> = Result<T, CheckBufferErrors>;

/*=== Проверяльщик смены значения по предикату === */
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeCheckerErrors {
    CBuf(ring_buf::CBufError),
    CapVec(capvec::Error),
}
impl From<ring_buf::CBufError> for ChangeCheckerErrors {
    fn from(err: ring_buf::CBufError) -> Self {
        ChangeCheckerErrors::CBuf(err)
    }
}
impl From<capvec::Error> for ChangeCheckerErrors {
    fn from(err: capvec::Error) -> Self {
        ChangeCheckerErrors::CapVec(err)
    }
}
pub type ChangeCheckerResult<T> = Result<T, ChangeCheckerErrors>;

/*======================*\
 * Полезная нагрузка    *
\*======================*/


/*=== Наивное хранилище проверок ===*/

pub struct CheckBuffer<T, P> {
    flags: CBuf2N<bool>,
    predicate: P,
    _item: PhantomData<fn(T)>, // T не встречается в других полях — обязателен
}

impl<T: Copy, P: Fn(T, T) -> bool> CheckBuffer<T, P> {
    /// Создаёт `CheckBuffer` поверх сырого указателя на флаги.
    ///
    /// # Safety
    /// * `flags_ptr` ненулевой, выровнен под `bool` и валиден для записи
    ///   `flags_size` элементов.
    /// * Все `flags_size` элементов инициализированы.
    /// * Память живёт не меньше возвращаемого `CheckBuffer`
    ///   и не имеет конфликтующего алиасинга.
    /// * Освобождение памяти — обязанность вызывающей стороны.
    pub unsafe fn from_raw_parts(
        flags_ptr: *mut bool,
        flags_size: usize,
        predicate: P,
    ) -> CheckBufferResult<Self> {
        Ok(Self {
            // SAFETY: предусловия `from_raw_parts` совпадают с контрактом `CBuf2N::from_raw_parts`.
            flags: unsafe { CBuf2N::<bool>::from_raw_parts(flags_ptr, flags_size)? },
            predicate,
            _item: PhantomData,
        })
    }

    pub fn check(&self, left: T, right: T) -> bool {
        (self.predicate)(left, right)
    }

    pub fn push(&mut self, flag: bool) {
        self.flags.push(flag);
    }

    pub fn check_and_push(&mut self, left: T, right: T) -> bool {
        let flag = self.check(left, right);
        self.push(flag);
        flag
    }
}

/*=== Проверяльщик смены значения по предикату ===*/

pub struct ChangeChecker<T, P> {
    last_value: T,
    predicate: P,
}

impl<T: Copy, P: Fn(T, T) -> bool> ChangeChecker<T, P> {
    /// Создаёт `ChangeChecker` с начальным значением и предикатом (не может завершиться ошибкой).
    pub fn new(init_value: T, predicate: P) -> Self {
        Self { last_value: init_value, predicate }
    }

    /// Вызывает предикат между `value` и `last_value`. Состояние не меняет.
    pub fn check(&self, value: T) -> bool {
        (self.predicate)(value, self.last_value)
    }

    /// Вызывает `check`, меняет состояние.
    pub fn step(&mut self, new_value: T) -> bool {
        let flag = self.check(new_value);
        self.last_value = new_value;
        flag
    }
}
