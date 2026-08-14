typedef struct { ushort v[16]; } ed_fe;
typedef struct { ed_fe x; ed_fe y; ed_fe z; ed_fe t; } ed_point;
typedef struct {
    volatile uint found;
    uint padding;
    ulong index;
    uchar publicKey[32];
} ed_result;

#define ED_NOINLINE __attribute__((noinline))

static inline void ed_fe_normalize_words(ulong words[16]) {
    for (uint pass = 0; pass < 6; ++pass) {
        for (uint i = 0; i < 15; ++i) {
            const ulong carry = words[i] >> 16;
            words[i] &= 0xffffUL;
            words[i + 1] += carry;
        }
        const ulong high = words[15] >> 15;
        words[15] &= 0x7fffUL;
        words[0] += high * 19UL;
    }
}

static inline void ed_fe_conditional_sub_p(ed_fe *value) {
    ushort reduced[16];
    uint borrow = 0;
    for (uint i = 0; i < 16; ++i) {
        const uint modulus = i == 0 ? 0xffedU : (i == 15 ? 0x7fffU : 0xffffU);
        const uint subtrahend = modulus + borrow;
        const uint current = value->v[i];
        reduced[i] = (ushort)(current - subtrahend);
        borrow = current < subtrahend;
    }
    if (borrow == 0) {
        for (uint i = 0; i < 16; ++i) value->v[i] = reduced[i];
    }
}

static inline void ed_fe_from_words(ed_fe *output, ulong words[16]) {
    ed_fe_normalize_words(words);
    for (uint i = 0; i < 16; ++i) output->v[i] = (ushort)words[i];
    ed_fe_conditional_sub_p(output);
    ed_fe_conditional_sub_p(output);
}

static inline void ed_fe_zero(ed_fe *output) {
    for (uint i = 0; i < 16; ++i) output->v[i] = 0;
}

static inline void ed_fe_one(ed_fe *output) {
    ed_fe_zero(output);
    output->v[0] = 1;
}

static inline void ed_fe_add(ed_fe *output, const ed_fe *left, const ed_fe *right) {
    ulong words[16];
    for (uint i = 0; i < 16; ++i) words[i] = (ulong)left->v[i] + right->v[i];
    ed_fe_from_words(output, words);
}

static inline void ed_fe_sub(ed_fe *output, const ed_fe *left, const ed_fe *right) {
    ulong words[16];
    for (uint i = 0; i < 16; ++i) {
        const ulong modulus = i == 0 ? 0xffedUL : (i == 15 ? 0x7fffUL : 0xffffUL);
        words[i] = (ulong)left->v[i] + modulus * 4UL - right->v[i];
    }
    ed_fe_from_words(output, words);
}

ED_NOINLINE void ed_fe_mul(ed_fe *output, const ed_fe *left, const ed_fe *right) {
    ulong product[32];
    for (uint i = 0; i < 32; ++i) product[i] = 0;
    for (uint i = 0; i < 16; ++i) {
        for (uint j = 0; j < 16; ++j) {
            product[i + j] += (ulong)left->v[i] * right->v[j];
        }
    }
    for (int i = 31; i >= 16; --i) product[i - 16] += product[i] * 38UL;
    ulong words[16];
    for (uint i = 0; i < 16; ++i) words[i] = product[i];
    ed_fe_from_words(output, words);
}

static inline void ed_fe_square(ed_fe *output, const ed_fe *value) {
    ed_fe_mul(output, value, value);
}

static inline void ed_fe_square_n(ed_fe *output, const ed_fe *value, const uint count) {
    ed_fe current = *value;
    for (uint i = 0; i < count; ++i) ed_fe_square(&current, &current);
    *output = current;
}

ED_NOINLINE void ed_fe_invert(ed_fe *output, const ed_fe *value) {
    ed_fe t0, t1, t2, t3;
    ed_fe_square(&t0, value);
    ed_fe_square(&t1, &t0);
    ed_fe_square(&t1, &t1);
    ed_fe_mul(&t1, value, &t1);
    ed_fe_mul(&t0, &t0, &t1);
    ed_fe_square(&t2, &t0);
    ed_fe_mul(&t1, &t1, &t2);
    ed_fe_square_n(&t2, &t1, 5);
    ed_fe_mul(&t1, &t2, &t1);
    ed_fe_square_n(&t2, &t1, 10);
    ed_fe_mul(&t2, &t2, &t1);
    ed_fe_square_n(&t3, &t2, 20);
    ed_fe_mul(&t2, &t3, &t2);
    ed_fe_square_n(&t2, &t2, 10);
    ed_fe_mul(&t1, &t2, &t1);
    ed_fe_square_n(&t2, &t1, 50);
    ed_fe_mul(&t2, &t2, &t1);
    ed_fe_square_n(&t3, &t2, 100);
    ed_fe_mul(&t2, &t3, &t2);
    ed_fe_square_n(&t2, &t2, 50);
    ed_fe_mul(&t1, &t2, &t1);
    ed_fe_square_n(&t1, &t1, 5);
    ed_fe_mul(output, &t1, &t0);
}

static inline void ed_point_identity(ed_point *point) {
    ed_fe_zero(&point->x);
    ed_fe_one(&point->y);
    ed_fe_one(&point->z);
    ed_fe_zero(&point->t);
}

ED_NOINLINE void ed_point_add(ed_point *output, const ed_point *left, const ed_point *right, const ed_fe *twoD) {
    ed_fe a, b, c, d, e, f, g, h, t0, t1;
    ed_fe_sub(&t0, &left->y, &left->x);
    ed_fe_sub(&t1, &right->y, &right->x);
    ed_fe_mul(&a, &t0, &t1);
    ed_fe_add(&t0, &left->y, &left->x);
    ed_fe_add(&t1, &right->y, &right->x);
    ed_fe_mul(&b, &t0, &t1);
    ed_fe_mul(&t0, &left->t, &right->t);
    ed_fe_mul(&c, &t0, twoD);
    ed_fe_mul(&d, &left->z, &right->z);
    ed_fe_add(&d, &d, &d);
    ed_fe_sub(&e, &b, &a);
    ed_fe_sub(&f, &d, &c);
    ed_fe_add(&g, &d, &c);
    ed_fe_add(&h, &b, &a);
    ed_fe_mul(&output->x, &e, &f);
    ed_fe_mul(&output->y, &g, &h);
    ed_fe_mul(&output->t, &e, &h);
    ed_fe_mul(&output->z, &f, &g);
}

ED_NOINLINE void ed_point_encode(const ed_point *point, uchar output[32]) {
    ed_fe inverse, x, y;
    ed_fe_invert(&inverse, &point->z);
    ed_fe_mul(&x, &point->x, &inverse);
    ed_fe_mul(&y, &point->y, &inverse);
    for (uint i = 0; i < 16; ++i) {
        output[i * 2] = (uchar)y.v[i];
        output[i * 2 + 1] = (uchar)(y.v[i] >> 8);
    }
    output[31] = (uchar)((output[31] & 0x7fU) | ((x.v[0] & 1U) << 7));
}

__constant ulong ED_SHA512_K[80] = {
    0x428a2f98d728ae22UL,0x7137449123ef65cdUL,0xb5c0fbcfec4d3b2fUL,0xe9b5dba58189dbbcUL,
    0x3956c25bf348b538UL,0x59f111f1b605d019UL,0x923f82a4af194f9bUL,0xab1c5ed5da6d8118UL,
    0xd807aa98a3030242UL,0x12835b0145706fbeUL,0x243185be4ee4b28cUL,0x550c7dc3d5ffb4e2UL,
    0x72be5d74f27b896fUL,0x80deb1fe3b1696b1UL,0x9bdc06a725c71235UL,0xc19bf174cf692694UL,
    0xe49b69c19ef14ad2UL,0xefbe4786384f25e3UL,0x0fc19dc68b8cd5b5UL,0x240ca1cc77ac9c65UL,
    0x2de92c6f592b0275UL,0x4a7484aa6ea6e483UL,0x5cb0a9dcbd41fbd4UL,0x76f988da831153b5UL,
    0x983e5152ee66dfabUL,0xa831c66d2db43210UL,0xb00327c898fb213fUL,0xbf597fc7beef0ee4UL,
    0xc6e00bf33da88fc2UL,0xd5a79147930aa725UL,0x06ca6351e003826fUL,0x142929670a0e6e70UL,
    0x27b70a8546d22ffcUL,0x2e1b21385c26c926UL,0x4d2c6dfc5ac42aedUL,0x53380d139d95b3dfUL,
    0x650a73548baf63deUL,0x766a0abb3c77b2a8UL,0x81c2c92e47edaee6UL,0x92722c851482353bUL,
    0xa2bfe8a14cf10364UL,0xa81a664bbc423001UL,0xc24b8b70d0f89791UL,0xc76c51a30654be30UL,
    0xd192e819d6ef5218UL,0xd69906245565a910UL,0xf40e35855771202aUL,0x106aa07032bbd1b8UL,
    0x19a4c116b8d2d0c8UL,0x1e376c085141ab53UL,0x2748774cdf8eeb99UL,0x34b0bcb5e19b48a8UL,
    0x391c0cb3c5c95a63UL,0x4ed8aa4ae3418acbUL,0x5b9cca4f7763e373UL,0x682e6ff3d6b2b8a3UL,
    0x748f82ee5defb2fcUL,0x78a5636f43172f60UL,0x84c87814a1f0ab72UL,0x8cc702081a6439ecUL,
    0x90befffa23631e28UL,0xa4506cebde82bde9UL,0xbef9a3f7b2c67915UL,0xc67178f2e372532bUL,
    0xca273eceea26619cUL,0xd186b8c721c0c207UL,0xeada7dd6cde0eb1eUL,0xf57d4f7fee6ed178UL,
    0x06f067aa72176fbaUL,0x0a637dc5a2c898a6UL,0x113f9804bef90daeUL,0x1b710b35131c471bUL,
    0x28db77f523047d84UL,0x32caab7b40c72493UL,0x3c9ebe0a15c9bebcUL,0x431d67c49c100d4cUL,
    0x4cc5d4becb3e42b6UL,0x597f299cfc657e2aUL,0x5fcb6fab3ad6faecUL,0x6c44198c4a475817UL
};

static inline ulong ed_rotr64(const ulong value, const uint bits) {
    return (value >> bits) | (value << (64U - bits));
}

ED_NOINLINE void ed_sha512_32(const uchar input[32], uchar output[64]) {
    ulong w[80];
    for (uint i = 0; i < 4; ++i) {
        ulong value = 0;
        for (uint j = 0; j < 8; ++j) value = (value << 8) | input[i * 8 + j];
        w[i] = value;
    }
    w[4] = 0x8000000000000000UL;
    for (uint i = 5; i < 15; ++i) w[i] = 0;
    w[15] = 256UL;
    for (uint i = 16; i < 80; ++i) {
        const ulong s0 = ed_rotr64(w[i - 15], 1) ^ ed_rotr64(w[i - 15], 8) ^ (w[i - 15] >> 7);
        const ulong s1 = ed_rotr64(w[i - 2], 19) ^ ed_rotr64(w[i - 2], 61) ^ (w[i - 2] >> 6);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    ulong state[8] = {
        0x6a09e667f3bcc908UL,0xbb67ae8584caa73bUL,0x3c6ef372fe94f82bUL,0xa54ff53a5f1d36f1UL,
        0x510e527fade682d1UL,0x9b05688c2b3e6c1fUL,0x1f83d9abfb41bd6bUL,0x5be0cd19137e2179UL
    };
    ulong a=state[0],b=state[1],c=state[2],d=state[3],e=state[4],f=state[5],g=state[6],h=state[7];
    for (uint i = 0; i < 80; ++i) {
        const ulong s1 = ed_rotr64(e,14) ^ ed_rotr64(e,18) ^ ed_rotr64(e,41);
        const ulong choice = (e & f) ^ ((~e) & g);
        const ulong t1 = h + s1 + choice + ED_SHA512_K[i] + w[i];
        const ulong s0 = ed_rotr64(a,28) ^ ed_rotr64(a,34) ^ ed_rotr64(a,39);
        const ulong majority = (a & b) ^ (a & c) ^ (b & c);
        const ulong t2 = s0 + majority;
        h=g;g=f;f=e;e=d+t1;d=c;c=b;b=a;a=t1+t2;
    }
    state[0]+=a;state[1]+=b;state[2]+=c;state[3]+=d;state[4]+=e;state[5]+=f;state[6]+=g;state[7]+=h;
    for (uint i = 0; i < 8; ++i) {
        for (uint j = 0; j < 8; ++j) output[i * 8 + j] = (uchar)(state[i] >> (56U - j * 8U));
    }
}

ED_NOINLINE int ed_base58_pattern_matches(
        const uchar input[32],
        __constant const uchar *target,
        const uint prefixLength,
        const uint suffixLength) {
    uchar digits[45];
    for (uint i = 0; i < 45; ++i) digits[i] = 0;
    for (uint i = 0; i < 32; ++i) {
        uint carry = input[i];
        for (int j = 44; j >= 0; --j) {
            const uint value = ((uint)digits[j] << 8) + carry;
            digits[j] = (uchar)(value % 58U);
            carry = value / 58U;
        }
    }
    uint leadingZeroBytes = 0;
    while (leadingZeroBytes < 32 && input[leadingZeroBytes] == 0) ++leadingZeroBytes;
    uint numericStart = 0;
    while (numericStart < 45 && digits[numericStart] == 0) ++numericStart;
    const uint numericLength = 45U - numericStart;
    const uint addressLength = leadingZeroBytes + numericLength;
    if (prefixLength + suffixLength == 0 || prefixLength > addressLength || suffixLength > addressLength) return 0;
    for (uint i = 0; i < prefixLength; ++i) {
        const uchar actual = i < leadingZeroBytes ? 0 : digits[numericStart + i - leadingZeroBytes];
        if (actual != target[i]) return 0;
    }
    for (uint i = 0; i < suffixLength; ++i) {
        const uint position = addressLength - suffixLength + i;
        const uchar actual = position < leadingZeroBytes ? 0 : digits[numericStart + position - leadingZeroBytes];
        if (actual != target[12U + i]) return 0;
    }
    return 1;
}
