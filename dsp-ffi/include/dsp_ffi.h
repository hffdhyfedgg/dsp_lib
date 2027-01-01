/**
 * @file dsp_ffi.h
 * @brief C11 FFI interface to the no_std / no_alloc Rust DSP library (dsp-ffi).
 *
 * General contracts:
 * - Memory ownership: Rust never allocates or frees memory. All state structs
 *   and backing arrays (coeffs, signal_buf, history_buf) are owned by the C
 *   caller and must outlive the initialized DSP struct.
 * - Alignment & aliasing: pointers must be non-null, naturally aligned for
 *   their element type, and non-overlapping.
 * - Non-copyable handles: do NOT copy structs containing DspCBuf2N / caller-owned
 *   pointers (DspCBuf2N, DspFirI16F15, DspCfar4x8) by value or memcpy while active;
 *   doing so creates overlapping mutable aliases to the same backing buffer (UB).
 * - Fixed-point formats:
 *   - I16F15 (Q15): int16_t raw value = round(x * 2^15), range [-1.0, ~1.0).
 *   - I32F16 (Q16): int32_t raw value = round(x * 2^16).
 *   - U32F16:       uint32_t raw value = round(x * 2^16).
 *   - U32F30:       uint32_t raw value = round(x * 2^30) (energy of I16F15).
 * - Thread safety: distinct instances may be stepped concurrently from
 *   different threads; a single instance requires external synchronization.
 */

#ifndef DSP_FFI_H
#define DSP_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ============================================================================
 * Status codes and flags
 * ============================================================================ */

/** Return status for cold-path initialization functions. */
typedef enum DspStatus {
    DSP_STATUS_OK             = 0, /**< Initialization succeeded. */
    DSP_STATUS_NULL_POINTER   = 1, /**< One or more pointer arguments were NULL. */
    DSP_STATUS_UNALIGNED      = 2, /**< Pointer alignment requirement not met. */
    DSP_STATUS_INVALID_SIZE   = 3, /**< Buffer size is 0, not power-of-two, or too small. */
    DSP_STATUS_INVALID_PARAMS = 4  /**< Numerical constraint violated (L1 > 1.0, alpha > 16.0, etc.). */
} DspStatus;

/** Bit 0 of DspCfarDecision::flags — target alarm triggered. */
#define DSP_CFAR_FLAG_ALARM      ((uint16_t)(1u << 0))
/** Bit 1 of DspCfarDecision::flags — warmup (first W + N samples) still active. */
#define DSP_CFAR_FLAG_WARMING_UP ((uint16_t)(1u << 1))

/* ============================================================================
 * Flat C-ABI structs (exact layout match for x86_64 and ARMv7E-M)
 * ============================================================================ */

/** Power-of-two circular buffer descriptor over caller-owned memory. */
typedef struct DspCBuf2N {
    void  *ptr;  /**< Backing element array (length = mask + 1). */
    size_t head; /**< Physical index of most recently written element. */
    size_t mask; /**< Bitmask (size - 1), where size is a power of two. */
} DspCBuf2N;

/** CA-CFAR step output (8 bytes, 4-byte aligned). */
typedef struct DspCfarDecision {
    uint32_t energy;     /**< Winning filter energy in U32F30 raw format. */
    uint16_t filter_idx; /**< Index of winning filter [0..K-1] (ties go to smaller index). */
    uint16_t flags;      /**< Bitmask of DSP_CFAR_FLAG_ALARM / DSP_CFAR_FLAG_WARMING_UP. */
} DspCfarDecision;

/** Flat state of an I16F15 FIR filter. */
typedef struct DspFirI16F15 {
    const int16_t *coeffs_ptr; /**< Filter taps h[0..coeffs_len-1] in I16F15 (h[0] multiplies newest x[n]). */
    size_t         coeffs_len; /**< Number of taps L >= 1. */
    DspCBuf2N      state;      /**< Circular delay line (size = 2^k >= coeffs_len). */
} DspFirI16F15;

/** Flat state of the f32 envelope detector: Delay1 -> SignalGain -> ApproxEnergy -> ConstThreshold. */
typedef struct DspEnvelopeF32 {
    float delay_state; /**< Previous input sample (1-sample delay state). */
    float gain;        /**< Linear gain multiplier. */
    float threshold;   /**< Energy comparison threshold. */
} DspEnvelopeF32;

/** Flat state of the CA-CFAR detector with fixed geometry K=4, L=8, W=2, N=8. */
typedef struct DspCfar4x8 {
    void     *coeffs_ptr;   /**< SoA filter bank coeffs[K * L] (32 int16_t values, L1 <= 1.0 per filter). */
    DspCBuf2N signal;       /**< Signal circular buffer (power-of-two size >= 8). */
    DspCBuf2N history;      /**< Energy history circular buffer (power-of-two size >= 16). */
    uint64_t  noise_sum;    /**< Running sliding sum of reference window energies (grade 30). */
    size_t    samples_seen; /**< Processed sample counter (saturated). */
    uint32_t  alpha;        /**< Threshold multiplier in U32F16 raw format (<= 16.0). */
} DspCfar4x8;

#if defined(__STDC_VERSION__) && __STDC_VERSION__ >= 201112L
_Static_assert(sizeof(DspCfarDecision) == 8, "DspCfarDecision must be 8 bytes");
_Static_assert(_Alignof(DspCfarDecision) == 4, "DspCfarDecision must be 4-byte aligned");
_Static_assert(sizeof(DspEnvelopeF32) == 12, "DspEnvelopeF32 must be 12 bytes");
_Static_assert(sizeof(DspCBuf2N) == sizeof(void *) + 2 * sizeof(size_t), "DspCBuf2N layout mismatch");
_Static_assert(sizeof(DspFirI16F15) == 2 * sizeof(void *) + 3 * sizeof(size_t), "DspFirI16F15 layout mismatch");
_Static_assert(offsetof(DspFirI16F15, state) == sizeof(void *) + sizeof(size_t), "DspFirI16F15.state offset mismatch");
_Static_assert(sizeof(DspCfar4x8) >= sizeof(void *) + 2 * sizeof(DspCBuf2N) + sizeof(uint64_t) + sizeof(size_t) + sizeof(uint32_t), "DspCfar4x8 layout mismatch");
#endif

/* ============================================================================
 * FIR filter (I16F15)
 * ============================================================================ */

/**
 * Initialize an I16F15 FIR filter over caller-owned buffers (zeroes state_buf).
 *
 * @param out        Destination struct (non-null, aligned).
 * @param coeffs     Tap array h[0..coeffs_len-1] in I16F15 (h[0] = newest sample).
 * @param coeffs_len Number of taps (>= 1).
 * @param state_buf  Caller-owned delay buffer (length = state_size).
 * @param state_size Power-of-two capacity >= coeffs_len.
 * @return DSP_STATUS_OK on success, or NULL_POINTER / UNALIGNED / INVALID_SIZE.
 */
DspStatus dsp_fir_i16f15_init(
    DspFirI16F15 *out,
    const int16_t *coeffs,
    size_t coeffs_len,
    int16_t *state_buf,
    size_t state_size
);

/** Push one I16F15 sample and return the filtered I16F15 output (hot path, no panics). */
int16_t dsp_fir_i16f15_step(DspFirI16F15 *fir, int16_t sample_raw);

/** Zero the internal delay line without freeing caller memory. */
void dsp_fir_i16f15_reset(DspFirI16F15 *fir);

/* ============================================================================
 * Envelope pipeline (f32: Delay1 -> SignalGain -> ApproxEnergy -> ConstThreshold)
 * ============================================================================ */

/**
 * Initialize an f32 envelope threshold pipeline with delay_state = 0.0f.
 * @return DSP_STATUS_OK on success, or NULL_POINTER / UNALIGNED.
 */
DspStatus dsp_envelope_f32_init(DspEnvelopeF32 *out, float gain, float threshold);

/** Process one f32 sample; returns true if (gain * prev_sample)^2 > threshold. */
bool dsp_envelope_f32_step(DspEnvelopeF32 *env, float sample);

/** Reset delay_state to 0.0f. */
void dsp_envelope_f32_reset(DspEnvelopeF32 *env);

/* ============================================================================
 * CA-CFAR detector (K=4, L=8, W=2, N=8)
 * ============================================================================ */

/**
 * Initialize the 4x8 CA-CFAR detector over caller-owned buffers (zeroes signal & history).
 *
 * @param out          Destination struct (non-null, aligned).
 * @param coeffs       SoA filter bank array (coeffs_len >= 32, L1 <= 1.0 per filter).
 * @param coeffs_len   Length of coeffs array (>= 32).
 * @param signal_buf   Signal delay buffer (power-of-two signal_size >= 8).
 * @param signal_size  Capacity of signal_buf (power of two >= 8).
 * @param history_buf  Energy history buffer (power-of-two history_size >= 16).
 * @param history_size Capacity of history_buf (power of two >= 16).
 * @param alpha_raw    CFAR threshold multiplier in U32F16 (<= 16 << 16).
 * @return DSP_STATUS_OK on success, or NULL_POINTER / UNALIGNED / INVALID_PARAMS.
 */
DspStatus dsp_cfar_4x8_init(
    DspCfar4x8 *out,
    const int16_t *coeffs,
    size_t coeffs_len,
    int16_t *signal_buf,
    size_t signal_size,
    uint32_t *history_buf,
    size_t history_size,
    uint32_t alpha_raw
);

/** Process one I16F15 sample and return winning energy, filter index, and alarm/warmup flags. */
DspCfarDecision dsp_cfar_4x8_step(DspCfar4x8 *det, int16_t sample_raw);

/** Reset signal buffer, history buffer, noise_sum, and warmup counter without freeing memory. */
void dsp_cfar_4x8_reset(DspCfar4x8 *det);

/** Return current sliding reference-window noise sum (U64F30 raw). */
uint64_t dsp_cfar_4x8_noise_sum(const DspCfar4x8 *det);

/* ============================================================================
 * Fixed-point elementary math (I32F16 raw, pure value functions)
 * ============================================================================ */

/** Fast square root of I32F16 raw value (returns 0 for x_raw <= 0). */
int32_t dsp_i32f16_sqrt_fast(int32_t x_raw);

/** Base-2 logarithm of I32F16 raw value (returns INT32_MIN for x_raw <= 0). */
int32_t dsp_i32f16_log2(int32_t x_raw);

/** Base-2 exponential 2^x of I32F16 raw value (saturating). */
int32_t dsp_i32f16_exp2(int32_t x_raw);

/** Integer power base^exp for I32F16 raw value (saturating). */
int32_t dsp_i32f16_powi(int32_t base_raw, int32_t exp);

/** Convert linear power (I32F16) to decibels: 10 * log10(power) in I32F16. */
int32_t dsp_i32f16_power_to_db(int32_t power_raw);

#ifdef __cplusplus
}
#endif

#endif /* DSP_FFI_H */
