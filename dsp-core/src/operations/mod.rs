//! Алгебраические операции над буферами и окнами для ЦОС.
//!
//! # Слои абстракций
//! 1. **Числовой тип (`fixed::FixedBits`, `fixed::GradedMul`)** — сырые биты, дробная разрядность `FRAC` и каталог умножений в 64-битном накопителе.
//! 2. **Хранилище / окно (`SampleWindow`)** — абстрактный доступ к отсчётам (`CapVec`, `CBuf2N`).
//! 3. **Алгебраические операции (`DotProduct`, `Projections`, `Convolution`, `MovingAverage`)** —
//!    обобщённые операции с 64-битным целочисленным аккумулятором (`i64`) и одним насыщением в эпилоге (`A-09`, `A-11`, `N-05`).
//!
//! # Контракт порядка свёртки (`N-10`)
//! Во всех реализациях `Convolution` коэффициент `h[0]` соответствует **самому свежему** отсчёту `x[n]`,
//! `h[1]` — отсчёту `x[n-1]` и т.д.: `y[n] = sum_k h[k] * x[n-k]`.

pub mod capvec_impls;
pub mod cbuf2n_impls;
pub mod mac;
pub mod mixed_impls;
pub mod traits;

pub use mac::{dot_i16_reverse_slices, dot_i16f15_reverse_slices, dot_wide, dot_wide_reverse_slices};
pub use traits::{Convolution, DotProduct, MovingAverage, Projections, SampleWindow};
