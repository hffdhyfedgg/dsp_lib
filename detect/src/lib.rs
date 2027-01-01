//! Прикладной слой ЦОС поверх `dsp-core`: CA-CFAR детектор, плоская C-ABI-обёртка и примеры конвейеров.
//!
//! # Пример
//! ```
//! use detect::examples::pipelines::{make_envelope_pipeline, run_envelope_threshold_step};
//!
//! let mut pipe = make_envelope_pipeline(2.0_f32, 1.0_f32);
//! assert!(!run_envelope_threshold_step(&mut pipe, 1.0_f32)); // задержка на 1 отсчёт
//! assert!(run_envelope_threshold_step(&mut pipe, 0.0_f32));  // (2.0 * 1.0)^2 = 4.0 >= 1.0
//! ```

#![cfg_attr(not(test), no_std)]
#![warn(missing_docs)]

pub mod cfar;
pub mod cfar_ffi;
/// Эталонные прикладные конвейеры ЦОС поверх `dsp-core`, `fixed` и `algebras`.
pub mod examples;

pub use cfar::{
    CaCfarDetector, CfarDecision, CfarError, CFAR_FLAG_ALARM, CFAR_FLAG_WARMING_UP, MAX_ALPHA_RAW,
    MAX_FILTER_L1_RAW,
};
pub use cfar_ffi::CfarDetectorC;
