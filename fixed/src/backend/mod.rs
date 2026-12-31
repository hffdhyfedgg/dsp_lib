//! Низкоуровневые примитивы бэкенда для итеративных и полиномиальных ядер.
//!
//! Оба бэкенда (`basic` и `fixed-arm-v7em`) реализуют строго эквивалентную
//! целочисленную семантику (0 ULP расхождения между x86 и ARMv7E-M).

#[cfg(feature = "fixed-arm-v7em")]
mod arm_v7em;
#[cfg(not(feature = "fixed-arm-v7em"))]
mod basic;

#[cfg(feature = "fixed-arm-v7em")]
#[allow(unused_imports)]
pub use arm_v7em::{clz_u32, mla_hi_i32, mul_hi_i32, qadd_i32, qsub_i32, ssat_i32, usat_u32};
#[cfg(not(feature = "fixed-arm-v7em"))]
#[allow(unused_imports)]
pub use basic::{clz_u32, mla_hi_i32, mul_hi_i32, qadd_i32, qsub_i32, ssat_i32, usat_u32};
