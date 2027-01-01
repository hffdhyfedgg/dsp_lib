//! Специализированные MAC-ускорители поверх срезов (под `feature = "fixed"`).
//!
//! Обобщённые операции над сигналами и окнами находятся в [`crate::signal`] и
//! [`crate::primitives::signals`].

#[cfg(feature = "fixed")]
pub mod mac;

#[cfg(feature = "fixed")]
pub use mac::{
    average_raw_div, dot_i16_reverse_slices, dot_i16f15_reverse_slices, dot_wide,
    dot_wide_reverse_slices,
};
