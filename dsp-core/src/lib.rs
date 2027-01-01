//! Универсальное `no_std`-ядро цифровой обработки сигналов (ЦОС).
//!
//! Построено строго по денотации `DSP_structs_denot` поверх `basic-abstracts`,
//! `algebras`, `collections-traits` и `ring-buf`:
//! 1. **Сигналы** ([`signal`], Главы 1–3) — конечные сигналы $V^I$, переиндексация $s \circ \varphi$,
//!    преобразование значений $f \circ s$, окна $\omega_a$, скользящее окно $W_L$, продолжение
//!    нулём $z$, циклический сдвиг $\tau_k$, $\Sigma_I$, $\langle s, t \rangle_I$, энергия $E(s)$
//!    и индикатор порога $\mathbf{1}_>(s, \theta)$.
//! 2. **Алгебра стадий и конвейеров** ([`pipeline`], Главы 4–5) — `Stage`, `PureStage`, `IntoState`,
//!    `Feedback`, `Id`, `Chain`, `Parallel`, `Fork`, `Swap`, `Fst`, `Snd`, `Pipeline`, прогрев и
//!    атомарная реконфигурация.
//! 3. **Примитивы** ([`primitives`]) — хранилище-независимые задержки (`Delay1`, `DelayFull`,
//!    `DelayLine`), скользящие суммы (`SlidingSum`, `CircularSlidingSum`), фильтры и банки
//!    фильтров (`FirStage`, `FilterBankStage`), `ArgMax`, пороговые и поточечные стадии.
//!
//! # Пример
//!
//! ```
//! use dsp_core::{ApproxEnergy, ConstThreshold, Id, Pipeline, SignalGain, Stage};
//!
//! let mut pipe = Pipeline::new(Id)
//!     .then(SignalGain::new(2.0_f32))
//!     .then(ApproxEnergy)
//!     .then(ConstThreshold::new(15.0_f32));
//! assert!(!pipe.step(1.5_f32));
//! assert!(pipe.step(2.0_f32));
//! ```

#![cfg_attr(not(test), no_std)]
#![warn(missing_docs)]

pub mod capvec;
pub mod operations;
pub mod pipeline;
/// Хранилище-независимые примитивы ЦОС (задержки, скользящие суммы, фильтры, пороги, argmax).
pub mod primitives;
pub mod signal;

pub use capvec::{CapVec, Error as CapVecError};

#[cfg(feature = "fixed")]
pub use operations::{
    dot_i16_reverse_slices, dot_i16f15_reverse_slices, dot_wide, dot_wide_reverse_slices,
};

pub use pipeline::{
    reconfigure_atomic, Chain, Configurable, Feedback, FeedbackBody, Fork, Fst, Id, IntoState,
    MapStage, Parallel, Pipeline, PureStage, SliceStage, Snd, Stage, StageFactory, Swap,
};

pub use signal::{
    argmax_signal, energy, inner_product, max_signal, min_signal, signal_eq, sum_signal,
    CircularSignal, ConstSignal, CyclicShift, LagSignal, Mapped, Reindexed, SeqSignal, Signal,
    SignalAddView, SignalError, SignalExt, SignalMulView, SignalNegView, SignalScaleView,
    SignalSubView, SlidingWindows, ThresholdIndicator, Window, ZeroPadded,
};

pub use primitives::{
    argmax::{argmax_slice, max_reduce_op_generic, ArgMax},
    delay_line::{Delay1, DelayError, DelayFull, DelayLine},
    signals::{
        dot_circular_slices, max_sequence, min_sequence, sum_sequence, AdaptiveThreshold,
        ConstThreshold, FilterBankStage, FilterError, FirStage, SignalAbs, SignalAdd, SignalGain,
        SignalMeadowDiv, SignalMul, SignalSub, ThresholdIndicatorStage,
    },
    sliding::{
        ApproxEnergy, ApproxEnergyBank, CircularSlidingSum, ModI32, ModI64, ModU32, ModU64,
        SlidingSum, SlidingWindowSum,
    },
};

#[cfg(feature = "fixed")]
pub use primitives::{
    argmax::{max_reduce_op, MAX_REDUCE_IDENTITY},
    sliding::{Energy, EnergyBank},
};
