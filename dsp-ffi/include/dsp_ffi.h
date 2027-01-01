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

typedef enum DspStatus {
    DSP_STATUS_OK = 0,
    DSP_STATUS_NULL_POINTER = 1,
    DSP_STATUS_UNALIGNED = 2,
    DSP_STATUS_INVALID_SIZE = 3,
    DSP_STATUS_INVALID_PARAMS = 4
} DspStatus;

#define DSP_CFAR_FLAG_ALARM      ((uint16_t)(1u << 0))
#define DSP_CFAR_FLAG_WARMING_UP ((uint16_t)(1u << 1))

/* ============================================================================
 * Flat C-ABI structs (exact layout match for x86_64 and ARMv7E-M)
 * ============================================================================ */

typedef struct DspCBuf2N {
    void  *ptr;
    size_t head;
    size_t mask;
} DspCBuf2N;

typedef struct DspCfarDecision {
    uint32_t energy;     /* U32F30 raw */
    uint16_t filter_idx; /* winning filter index */
    uint16_t flags;      /* DSP_CFAR_FLAG_* */
} DspCfarDecision;

typedef struct DspFirI16F15 {
    const int16_t *coeffs_ptr;
    size_t         coeffs_len;
    DspCBuf2N      state;
} DspFirI16F15;

typedef struct DspEnvelopeF32 {
    float delay_state;
    float gain;
    float threshold;
} DspEnvelopeF32;

typedef struct DspCfar4x8 {
    void     *coeffs_ptr;
    DspCBuf2N signal;
    DspCBuf2N history;
    uint64_t  noise_sum;
    size_t    samples_seen;
    uint32_t  alpha; /* U32F16 raw */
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

DspStatus dsp_fir_i16f15_init(
    DspFirI16F15 *out,
    const int16_t *coeffs,
    size_t coeffs_len,
    int16_t *state_buf,
    size_t state_size
);

int16_t dsp_fir_i16f15_step(DspFirI16F15 *fir, int16_t sample_raw);
void    dsp_fir_i16f15_reset(DspFirI16F15 *fir);

/* ============================================================================
 * Envelope pipeline (f32: Delay1 -> SignalGain -> ApproxEnergy -> ConstThreshold)
 * ============================================================================ */

DspStatus dsp_envelope_f32_init(DspEnvelopeF32 *out, float gain, float threshold);
bool      dsp_envelope_f32_step(DspEnvelopeF32 *env, float sample);
void      dsp_envelope_f32_reset(DspEnvelopeF32 *env);

/* ============================================================================
 * CA-CFAR detector (K=4, L=8, W=2, N=8)
 * ============================================================================ */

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

DspCfarDecision dsp_cfar_4x8_step(DspCfar4x8 *det, int16_t sample_raw);
void            dsp_cfar_4x8_reset(DspCfar4x8 *det);
uint64_t        dsp_cfar_4x8_noise_sum(const DspCfar4x8 *det);

/* ============================================================================
 * Fixed-point elementary math (I32F16 raw)
 * ============================================================================ */

int32_t dsp_i32f16_sqrt_fast(int32_t x_raw);
int32_t dsp_i32f16_log2(int32_t x_raw);
int32_t dsp_i32f16_exp2(int32_t x_raw);
int32_t dsp_i32f16_powi(int32_t base_raw, int32_t exp);
int32_t dsp_i32f16_power_to_db(int32_t power_raw);

#ifdef __cplusplus
}
#endif

#endif /* DSP_FFI_H */
