/* A fixed amount of encoder-like SIMD and memory work on one thread (bench/profile/smt.py):
 * per 16x16 block of a 1280x720 picture, eight unaligned SADs against a reference picture and
 * 16-bit add/subtract butterflies with a multiply on the residual. Two pictures, 1.8 MB. */
#include <immintrin.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

enum { W = 1280, H = 720, PAD = 16, STRIDE = W + 2 * PAD, SIZE = STRIDE * (H + 2 * PAD) };

static uint64_t sad16(const uint8_t *a, const uint8_t *b) {
    __m256i sum = _mm256_setzero_si256();
    for (int y = 0; y < 16; y += 2) {
        __m256i p = _mm256_inserti128_si256(_mm256_castsi128_si256(_mm_loadu_si128((const __m128i *)(a + y * STRIDE))),
                                            _mm_loadu_si128((const __m128i *)(a + (y + 1) * STRIDE)), 1);
        __m256i q = _mm256_inserti128_si256(_mm256_castsi128_si256(_mm_loadu_si128((const __m128i *)(b + y * STRIDE))),
                                            _mm_loadu_si128((const __m128i *)(b + (y + 1) * STRIDE)), 1);
        sum = _mm256_add_epi64(sum, _mm256_sad_epu8(p, q));
    }
    __m128i s = _mm_add_epi64(_mm256_castsi256_si128(sum), _mm256_extracti128_si256(sum, 1));
    return (uint64_t)_mm_cvtsi128_si64(s) + (uint64_t)_mm_extract_epi64(s, 1);
}

static uint64_t residual(const uint8_t *a, const uint8_t *b) {
    const __m256i mf = _mm256_set1_epi16(5243);
    __m256i acc = _mm256_setzero_si256();
    for (int y = 0; y < 16; y += 4) {
        __m256i r[4];
        for (int i = 0; i < 4; i++)
            r[i] = _mm256_sub_epi16(_mm256_cvtepu8_epi16(_mm_loadu_si128((const __m128i *)(a + (y + i) * STRIDE))),
                                    _mm256_cvtepu8_epi16(_mm_loadu_si128((const __m128i *)(b + (y + i) * STRIDE))));
        __m256i s0 = _mm256_add_epi16(r[0], r[3]), d0 = _mm256_sub_epi16(r[0], r[3]);
        __m256i s1 = _mm256_add_epi16(r[1], r[2]), d1 = _mm256_sub_epi16(r[1], r[2]);
        __m256i t[4] = {_mm256_add_epi16(s0, s1), _mm256_add_epi16(_mm256_slli_epi16(d0, 1), d1),
                        _mm256_sub_epi16(s0, s1), _mm256_sub_epi16(d0, _mm256_slli_epi16(d1, 1))};
        for (int i = 0; i < 4; i++) acc = _mm256_add_epi16(acc, _mm256_mulhi_epi16(_mm256_abs_epi16(t[i]), mf));
    }
    __m128i s = _mm_add_epi16(_mm256_castsi256_si128(acc), _mm256_extracti128_si256(acc, 1));
    return (uint64_t)_mm_cvtsi128_si64(s);
}

int main(int argc, char **argv) {
    if (argc != 2) { fprintf(stderr, "usage: smt_loop <pictures>\n"); return 2; }
    uint8_t *cur = malloc(SIZE), *ref = malloc(SIZE);
    if (!cur || !ref) return 1;
    uint32_t x = 1;
    for (int i = 0; i < SIZE; i++) { x = x * 1664525u + 1013904223u; cur[i] = x >> 24; ref[i] = x >> 16; }
    static const int at[8] = {-STRIDE - 3, -STRIDE, -STRIDE + 5, -7, 1, STRIDE - 2, STRIDE + 3, 2 * STRIDE};
    uint64_t total = 0;
    for (long n = atol(argv[1]); n > 0; n--)
        for (int by = PAD; by < PAD + H; by += 16)
            for (int bx = PAD; bx < PAD + W; bx += 16) {
                const uint8_t *a = cur + by * STRIDE + bx, *b = ref + by * STRIDE + bx;
                uint64_t best = UINT64_MAX;
                int pick = 0;
                for (int k = 0; k < 8; k++) {
                    uint64_t s = sad16(a, b + at[k]);
                    if (s < best) { best = s; pick = k; }
                }
                total += best + residual(a, b + at[pick]);
            }
    printf("%llu\n", (unsigned long long)total);
    return 0;
}
