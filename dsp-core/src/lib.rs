//! Универсальное `no_std`-ядро цифровой обработки сигналов (ЦОС).
//!
//! Слой располагается над `fixed` и `ring-buf`, не содержит собственного `asm!`
//! и `build.rs` (все ARMv7E-M ядра инкапсулированы в `fixed`), и полностью
//! агностичен к прикладным детекторам и порогам.
//!
//! # Пример линейного конвейера (`README.md`)
//!
//! ```
//! use dsp_core::{Energy, Id, Pipeline, Stage};
//! use fixed::{I16F15, U32F30};
//!
//! let mut pipe = Pipeline::new(Id).then(Energy);
//! let energy: U32F30 = pipe.step(I16F15::from_bits(16384)); // 0.5^2 = 0.25 в U32F30
//! assert_eq!(energy, U32F30::from_bits(1_u32 << 28));
//! ```

#![cfg_attr(not(test), no_std)]

pub mod capvec;
pub mod operations;
pub mod pipeline;
pub mod primitives;

pub use capvec::{CapVec, Error as CapVecError};
pub use operations::{
    dot_i16_reverse_slices, dot_i16f15_reverse_slices, dot_wide, dot_wide_reverse_slices,
    Convolution, DotProduct, MovingAverage, Projections, SampleWindow,
};

pub use pipeline::{Chain, Id, Pipeline, SliceStage, Stage};
pub use primitives::{
    argmax::{argmax_slice, max_reduce_op, ArgMax, MAX_REDUCE_IDENTITY},
    delay_line::DelayLine,
    filter_bank_generic, filter_coeffs, filter_coeffs_generic,
    sliding::SlidingAcc,
    sliding::SlidingSum,
    sliding::SlidingWindowSum,
};
