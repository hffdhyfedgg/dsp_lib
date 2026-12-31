//! Прикладной слой ЦОС поверх `dsp-core`: CA-CFAR детектор, плоская C-ABI-обёртка и примеры конвейеров.

#![cfg_attr(not(test), no_std)]

pub mod cfar;
pub mod cfar_ffi;
pub mod examples;

pub use cfar::{
    CaCfarDetector, CfarDecision, CfarError, CFAR_FLAG_ALARM, CFAR_FLAG_WARMING_UP, MAX_ALPHA_RAW,
    MAX_FILTER_L1_RAW,
};
pub use cfar_ffi::CfarDetectorC;
