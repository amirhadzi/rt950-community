/* RT-950 host-side C4FM V/D2 speech bridge. PolyForm Noncommercial 1.0.0.
 * The separately licensed mbelib sources retain their original ISC notices. */
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "mbelib.h"

#if defined(_WIN32)
#define EXPORT __declspec(dllexport)
#else
#define EXPORT __attribute__((visibility("default")))
#endif

struct voice_state {
    mbe_parms current, previous, enhanced;
};

EXPORT unsigned rt950_voice_abi(void) { return 1; }
EXPORT size_t rt950_voice_state_bytes(void) { return sizeof(struct voice_state); }

EXPORT int rt950_voice_reset(void *memory, size_t bytes) {
    if (!memory || bytes != sizeof(struct voice_state)
        || (uintptr_t)memory % _Alignof(struct voice_state)) return -1;
    struct voice_state *state = memory;
    memset(state, 0, sizeof(*state));
    mbe_initMbeParms(&state->current, &state->previous, &state->enhanced);
    return 0;
}

/* One 20 ms unit. Output is unscaled float PCM; the caller controls gain.
 * -1: invalid input, 0: decoded, 1: codec reported an erasure/tone condition,
 * 2: nonfinite output was suppressed and prediction state reset. */
EXPORT int rt950_voice_decode(void *memory, size_t bytes, const uint8_t *input,
                             size_t bit_count, float *output, size_t samples) {
    if (!memory || bytes != sizeof(struct voice_state) || !input || !output
        || bit_count != 49 || samples != 160
        || (uintptr_t)memory % _Alignof(struct voice_state)) return -1;
    char bits[49], message[256] = {0};
    for (size_t i = 0; i < 49; ++i) {
        if (input[i] > 1) return -1;
        bits[i] = (char)input[i];
    }
    struct voice_state *state = memory;
    int errors = 0, total = 0;
    mbe_processAmbe2450Dataf(output, &errors, &total, message, bits,
                            &state->current, &state->previous, &state->enhanced, 3);
    for (size_t i = 0; i < 160; ++i) {
        if (!isfinite(output[i])) {
            memset(output, 0, 160 * sizeof(float));
            rt950_voice_reset(memory, bytes);
            return 2;
        }
    }
    return message[0] ? 1 : 0;
}
