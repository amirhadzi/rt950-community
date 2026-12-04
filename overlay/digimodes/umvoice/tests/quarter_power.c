/* Standalone exceptional-input and rounding regression; generated values only.
 * Include the implementation so the private helper needs no production export. */
#include <assert.h>
#include <errno.h>
#include <fenv.h>
#include <stdio.h>
#include "../vendor/mbelib/synthesis.c"

/* Opaque calls keep -fno-math-errno from optimizing away errno observations. */
static float (*volatile reference_pow)(float, float) = powf;
static float (*volatile candidate_power)(float) = quarter_power;

static uint32_t bits_of(float value) {
    uint32_t bits;
    memcpy(&bits, &value, sizeof(bits));
    return bits;
}

static float from_bits(uint32_t bits) {
    float value;
    memcpy(&value, &bits, sizeof(value));
    return value;
}

static void retained_case(uint32_t input) {
    volatile float x = from_bits(input);
    assert(feclearexcept(FE_ALL_EXCEPT) == 0);
    errno = 0;
    float before = reference_pow(x, 0.25f);
    int before_errno = errno;
    int before_flags = fetestexcept(FE_ALL_EXCEPT);
    assert(feclearexcept(FE_ALL_EXCEPT) == 0);
    errno = 0;
    float after = candidate_power(x);
    int after_errno = errno;
    int after_flags = fetestexcept(FE_ALL_EXCEPT);
    assert(bits_of(before) == bits_of(after));
    assert(before_errno == after_errno);
    assert(before_flags == after_flags);
}

int main(void) {
    const uint32_t retained[] = {
        0, 0x80000000, 1, 0x007fffff, 0x80000001, 0x807fffff,
        0xbf800000, 0xff7fffff, 0x80800000,
        0x7f800000, 0xff800000,
        0x7fc00000, 0x7fffffff, 0xffc12345,
        0x7f800001, 0x7fa12345, 0xff800001, 0xffa54321,
    };
    const int rounding[] = {FE_TONEAREST, FE_DOWNWARD, FE_UPWARD, FE_TOWARDZERO};
    for (unsigned mode = 0; mode < sizeof(rounding)/sizeof(rounding[0]); ++mode) {
        assert(fesetround(rounding[mode]) == 0);
        for (unsigned i = 0; i < sizeof(retained)/sizeof(retained[0]); ++i)
            retained_case(retained[i]);
    }
    assert(fesetround(FE_TONEAREST) == 0);
    uint32_t random = UINT32_C(0x950c4f);
    unsigned maximum_ulp = 0;
    /* Cover both endpoints and every normal exponent, including fourth powers. */
    for (unsigned i = 0; i < 1000000; ++i) {
        random ^= random << 13; random ^= random >> 17; random ^= random << 5;
        uint32_t bits = UINT32_C(0x00800000) + random % UINT32_C(0x7f000000);
        if (i < 254) bits = (i + 1) << 23;
        if (i == 254) bits = UINT32_C(0x7f7fffff);
        float x = from_bits(bits);
        float before = reference_pow(x, 0.25f), after = quarter_power(x);
        uint32_t a = bits_of(before), b = bits_of(after);
        unsigned delta = a > b ? a - b : b - a;
        assert(isfinite(after) && after > 0);
        assert(delta <= 1);
        if (delta > maximum_ulp) maximum_ulp = delta;
    }
    printf("72 exceptional/rounding cases preserve bits, errno and flags; "
           "1000000 positive normal cases max %u ULP\n", maximum_ulp);
    return 0;
}
