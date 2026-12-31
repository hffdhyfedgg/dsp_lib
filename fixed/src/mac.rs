//! Низкоуровневые MAC-ядра (`i16 × i16 -> i64 -> sat i16`) для ARMv7E-M и хоста.
//!
//! Вся `asm!`-логика изолирована здесь, внутри крейта `fixed`, под его `cfg`-гейтом
//! `fixed-arm-v7em` и проверенными целями `thumbv7em-none-eabi` / `thumbv7em-none-eabihf` (`N-08`).
//! `dsp-core` вызывает эти примитивы без собственного `asm!` и `build.rs`.
//!
//! # Модель выравнивания и безопасности (`A-14`, `S-2`, `S-14`)
//! - Листовые функции принимают срезы `&[i16]` и являются безопасными (`safe fn`).
//! - Длины согласуются через `x.len().min(h.len())` без `assert_eq!` и паник.
//! - Скалярный пролог отменён: пары берутся через `chunks_exact(2)` / `rchunks_exact(2)`,
//!   остаток (скалярный хвост) имеет длину не более 1 элемента.
//! - Все парные 32-битные чтения выполняются **только** через `core::ptr::read_unaligned::<u32>`
//!   без проверок выравнивания в горячем пути и без выровненного разыменования `*const u32`.
//!
//! # Таблица соответствия ARMv7E-M (ARM ARM)
//! | Инструкция | Семантика | Влияние на `APSR`/`Q` |
//! |---|---|---|
//! | `SMLALD RdLo, RdHi, Rn, Rm` | `Rd64 += S16(Rn[15:0])*S16(Rm[15:0]) + S16(Rn[31:16])*S16(Rm[31:16])` | **Не модифицирует** `APSR`/`Q` |
//! | `SMLALDX RdLo, RdHi, Rn, Rm` | `Rd64 += S16(Rn[15:0])*S16(Rm[31:16]) + S16(Rn[31:16])*S16(Rm[15:0])` | **Не модифицирует** `APSR`/`Q` |
//! | `SSAT Rd, #16, Rn` | Знаковое насыщение `Rn` в диапазон `[-32768, 32767]` | **Модифицирует** флаг `Q` |
//! | `USAT Rd, #N, Rn` | Беззнаковое насыщение `Rn` в `[0, 2^N - 1]` | **Модифицирует** флаг `Q` |
//! | `SMLAD`, `QADD`, `QSUB` | Насыщающие 32-битные операции | **Модифицирует** флаг `Q` |
//!
//! # Остаточный риск
//! Верификация `asm!`-пути на реальном железе Cortex-M4/M7 или в QEMU вынесена за рамки текущего этапа.
//! В блоках `asm!` намеренно не используются `options(pure)` и `preserves_flags`.

/// Прямое парное накопление `acc + sum_{k=0}^{n-1} x[k] * h[k]` (`i16 × i16 -> i64`),
/// где `n = x.len().min(h.len())`.
///
/// На ARMv7E-M использует `SMLALD` для пар и скалярное накопление для хвоста (<= 1 элемента).
/// Все парные 32-битные загрузки выполняются через `core::ptr::read_unaligned::<u32>` (`A-14`).
#[inline]
pub fn mac_i16_dual_forward(mut acc: i64, x: &[i16], h: &[i16]) -> i64 {
    let n = x.len().min(h.len());
    let x_chunks = x[..n].chunks_exact(2);
    let h_chunks = h[..n].chunks_exact(2);
    let x_rem = x_chunks.remainder();
    let h_rem = h_chunks.remainder();

    #[cfg(all(feature = "fixed-arm-v7em", fixed_arm_v7em_supported))]
    {
        let mut lo: u32 = acc as u32;
        let mut hi: u32 = (acc >> 32) as u32;
        for (xp, hp) in x_chunks.zip(h_chunks) {
            // SAFETY: chunks_exact(2) гарантирует 2 элемента i16 (4 байта);
            // read_unaligned допускает любое выравнивание указателя (A-14, S-2).
            let a_pair = unsafe { core::ptr::read_unaligned(xp.as_ptr().cast::<u32>()) };
            let b_pair = unsafe { core::ptr::read_unaligned(hp.as_ptr().cast::<u32>()) };
            unsafe {
                core::arch::asm!(
                    "smlald {lo}, {hi}, {a}, {b}",
                    lo = inout(reg) lo,
                    hi = inout(reg) hi,
                    a = in(reg) a_pair,
                    b = in(reg) b_pair,
                    options(nomem, nostack)
                );
            }
        }
        acc = ((hi as i64) << 32) | (lo as i64);
    }

    #[cfg(not(all(feature = "fixed-arm-v7em", fixed_arm_v7em_supported)))]
    {
        for (xp, hp) in x_chunks.zip(h_chunks) {
            // SAFETY: chunks_exact(2) гарантирует 2 элемента i16 (4 байта);
            // read_unaligned проверяется на хосте и под Miri при любых чётностях баз.
            let a_pair = unsafe { core::ptr::read_unaligned(xp.as_ptr().cast::<u32>()) }.to_le();
            let b_pair = unsafe { core::ptr::read_unaligned(hp.as_ptr().cast::<u32>()) }.to_le();
            let a0 = (a_pair as u16) as i16 as i64;
            let a1 = ((a_pair >> 16) as u16) as i16 as i64;
            let b0 = (b_pair as u16) as i16 as i64;
            let b1 = ((b_pair >> 16) as u16) as i16 as i64;
            acc += a0 * b0 + a1 * b1;
        }
    }

    if let (Some(&xt), Some(&ht)) = (x_rem.first(), h_rem.first()) {
        acc += (xt as i64) * (ht as i64);
    }
    acc
}

/// Обратное парное накопление `acc + sum_{k=0}^{n-1} x[x.len() - 1 - k] * h[k]` (`i16 × i16 -> i64`),
/// где `n = x.len().min(h.len())`.
///
/// `rchunks_exact(2)` обходит `x` от свежих отсчётов к старым; младшее полуслово
/// загруженного слова `[x_old, x_new]` содержит более старый элемент, поэтому на ARMv7E-M
/// используется `SMLALDX` (перестановка полуслов). Скалярный хвост (<= 1 элемента) —
/// самый старый элемент сегмента — сопоставляется с `h[n - 1]`.
#[inline]
pub fn mac_i16_dual_reverse(mut acc: i64, x: &[i16], h: &[i16]) -> i64 {
    let n = x.len().min(h.len());
    let x_tail = &x[x.len() - n..];
    let h_head = &h[..n];
    let x_chunks = x_tail.rchunks_exact(2);
    let h_chunks = h_head.chunks_exact(2);
    let x_rem = x_chunks.remainder();
    let h_rem = h_chunks.remainder();

    #[cfg(all(feature = "fixed-arm-v7em", fixed_arm_v7em_supported))]
    {
        let mut lo: u32 = acc as u32;
        let mut hi: u32 = (acc >> 32) as u32;
        for (xp, hp) in x_chunks.zip(h_chunks) {
            // SAFETY: rchunks_exact(2)/chunks_exact(2) гарантируют 2 элемента i16 (4 байта);
            // read_unaligned допускает любое выравнивание указателя (A-14, S-2).
            let a_pair = unsafe { core::ptr::read_unaligned(xp.as_ptr().cast::<u32>()) };
            let b_pair = unsafe { core::ptr::read_unaligned(hp.as_ptr().cast::<u32>()) };
            unsafe {
                core::arch::asm!(
                    "smlaldx {lo}, {hi}, {a}, {b}",
                    lo = inout(reg) lo,
                    hi = inout(reg) hi,
                    a = in(reg) a_pair,
                    b = in(reg) b_pair,
                    options(nomem, nostack)
                );
            }
        }
        acc = ((hi as i64) << 32) | (lo as i64);
    }

    #[cfg(not(all(feature = "fixed-arm-v7em", fixed_arm_v7em_supported)))]
    {
        for (xp, hp) in x_chunks.zip(h_chunks) {
            // SAFETY: rchunks_exact(2)/chunks_exact(2) гарантируют 2 элемента i16 (4 байта);
            // read_unaligned проверяется на хосте и под Miri при любых чётностях баз.
            let a_pair = unsafe { core::ptr::read_unaligned(xp.as_ptr().cast::<u32>()) }.to_le();
            let b_pair = unsafe { core::ptr::read_unaligned(hp.as_ptr().cast::<u32>()) }.to_le();
            // a0 (младшее полуслово) — более старый элемент, a1 (старшее) — более новый.
            let a0 = (a_pair as u16) as i16 as i64;
            let a1 = ((a_pair >> 16) as u16) as i16 as i64;
            let b0 = (b_pair as u16) as i16 as i64;
            let b1 = ((b_pair >> 16) as u16) as i16 as i64;
            acc += a1 * b0 + a0 * b1;
        }
    }

    if let (Some(&xt), Some(&ht)) = (x_rem.first(), h_rem.first()) {
        acc += (xt as i64) * (ht as i64);
    }
    acc
}

/// Эпилог ядра (`A-09`, `A-11`, `N-03`): однократный арифметический сдвиг вправо
/// к `-infinity` и однократное насыщение 64-битного аккумулятора в `i16` (`SSAT #16` на ARMv7E-M).
#[inline]
pub fn ssat_i16(acc: i64, shift: u32) -> i16 {
    // Защитная ветка shift >= 64 приведена к N-03 (арифметический сдвиг к -infinity).
    let shifted = if shift >= 64 {
        if acc < 0 { -1 } else { 0 }
    } else {
        acc >> shift
    };

    #[cfg(all(feature = "fixed-arm-v7em", fixed_arm_v7em_supported))]
    {
        let clamped_i32 = if shifted > (i32::MAX as i64) {
            i32::MAX
        } else if shifted < (i32::MIN as i64) {
            i32::MIN
        } else {
            shifted as i32
        };
        let out: i32;
        unsafe {
            core::arch::asm!(
                "ssat {out}, #16, {val}",
                out = out(reg) out,
                val = in(reg) clamped_i32,
                options(nomem, nostack)
            );
        }
        out as i16
    }

    #[cfg(not(all(feature = "fixed-arm-v7em", fixed_arm_v7em_supported)))]
    {
        if shifted > (i16::MAX as i64) {
            i16::MAX
        } else if shifted < (i16::MIN as i64) {
            i16::MIN
        } else {
            shifted as i16
        }
    }
}
