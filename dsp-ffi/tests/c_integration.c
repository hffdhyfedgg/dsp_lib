#include <stdlib.h>
#include <assert.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include "dsp_ffi.h"

static int16_t q15_from_float(float x) {
    float scaled = x * 32768.0f;
    if (scaled >= 32767.0f) return 32767;
    if (scaled <= -32768.0f) return -32768;
    return (int16_t)scaled;
}

static void test_fir(void) {
    /* Impulse-response check: h = [0.5, 0.25, 0, 0] */
    const int16_t coeffs[4] = { 16384, 8192, 0, 0 };
    int16_t state[4] = { 0 };
    DspFirI16F15 fir;

    assert(dsp_fir_i16f15_init(&fir, coeffs, 4, state, 4) == DSP_STATUS_OK);
    assert(dsp_fir_i16f15_init(NULL, coeffs, 4, state, 4) == DSP_STATUS_NULL_POINTER);
    assert(dsp_fir_i16f15_init(&fir, coeffs, 4, state, 3) == DSP_STATUS_INVALID_SIZE);

    int16_t y0 = dsp_fir_i16f15_step(&fir, 16384); /* 0.5 * 0.5 = 0.25 (8192) */
    int16_t y1 = dsp_fir_i16f15_step(&fir, 0);     /* 0.25 * 0.5 = 0.125 (4096) */
    int16_t y2 = dsp_fir_i16f15_step(&fir, 0);     /* 0 */
    assert(y0 == 8192);
    assert(y1 == 4096);
    assert(y2 == 0);

    dsp_fir_i16f15_reset(&fir);
    assert(dsp_fir_i16f15_step(&fir, 0) == 0);
}

static void test_envelope(void) {
    DspEnvelopeF32 env;
    assert(dsp_envelope_f32_init(&env, 2.0f, 1.0f) == DSP_STATUS_OK);

    /* Delay1 outputs 0 on first sample, then previous sample */
    assert(!dsp_envelope_f32_step(&env, 1.0f));
    /* Second step sees 1.0 -> *2 = 2.0 -> energy 4.0 >= 1.0 */
    assert(dsp_envelope_f32_step(&env, 0.0f));
    /* Third step sees 0.0 -> energy 0.0 < 1.0 */
    assert(!dsp_envelope_f32_step(&env, 0.0f));

    dsp_envelope_f32_reset(&env);
    assert(!dsp_envelope_f32_step(&env, 0.0f));
}

static void test_cfar(void) {
    /* K=4 filters, L=8 taps each = 32 coeffs, L1 <= 1.0 */
    int16_t coeffs[32] = { 0 };
    coeffs[0 * 8 + 0] = 4096;   /* k=0: 0.125 */
    coeffs[1 * 8 + 0] = 16384;  /* k=1: 0.5 */
    coeffs[2 * 8 + 0] = -16384; /* k=2: -0.5 (same energy as k=1, tie-breaks to k=1) */
    coeffs[3 * 8 + 0] = 8192;   /* k=3: 0.25 */

    int16_t sig_buf[8] = { 0 };
    uint32_t hist_buf[16] = { 0 };
    DspCfar4x8 det;
    const uint32_t alpha_3_0 = 3u << 16; /* U32F16 */

    assert(dsp_cfar_4x8_init(&det, coeffs, 32, sig_buf, 8, hist_buf, 16, alpha_3_0) == DSP_STATUS_OK);

    /* Warmup: W + N = 2 + 8 = 10 samples */
    for (int i = 0; i < 10; i++) {
        DspCfarDecision d = dsp_cfar_4x8_step(&det, 0);
        assert((d.flags & DSP_CFAR_FLAG_WARMING_UP) != 0);
        assert((d.flags & DSP_CFAR_FLAG_ALARM) == 0);
    }

    /* Post-warmup silence: never triggers alarm */
    for (int i = 0; i < 12; i++) {
        DspCfarDecision d = dsp_cfar_4x8_step(&det, 0);
        assert((d.flags & DSP_CFAR_FLAG_WARMING_UP) == 0);
        assert((d.flags & DSP_CFAR_FLAG_ALARM) == 0);
        assert(d.energy == 0);
    }

    /* Strong impulse triggers alarm on filter k=1 (tie-break over k=2) */
    DspCfarDecision hit = dsp_cfar_4x8_step(&det, q15_from_float(0.6f));
    assert((hit.flags & DSP_CFAR_FLAG_WARMING_UP) == 0);
    assert((hit.flags & DSP_CFAR_FLAG_ALARM) != 0);
    assert(hit.filter_idx == 1);
    assert(hit.energy > 0);

    dsp_cfar_4x8_reset(&det);
    assert(dsp_cfar_4x8_noise_sum(&det) == 0);
}

static void test_elementary_math(void) {
    /* I32F16: 1.0 == 65536 */
    const int32_t one = 1 << 16;
    const int32_t four = 4 << 16;
    const int32_t ten = 10 << 16;

    int32_t s = dsp_i32f16_sqrt_fast(four);
    assert(abs(s - (2 << 16)) < 256);

    int32_t l = dsp_i32f16_log2(four);
    assert(abs(l - (2 << 16)) < 256);

    int32_t e = dsp_i32f16_exp2(2 << 16);
    assert(abs(e - four) < 256);

    int32_t p = dsp_i32f16_powi(2 << 16, 3);
    assert(p == (8 << 16));

    int32_t db1 = dsp_i32f16_power_to_db(one);
    assert(abs(db1) < 256);

    int32_t db10 = dsp_i32f16_power_to_db(ten);
    assert(abs(db10 - (10 << 16)) < 1024);
}

int main(void) {
    test_fir();
    test_envelope();
    test_cfar();
    test_elementary_math();
    printf("dsp-ffi C11 integration test PASSED\n");
    return 0;
}
