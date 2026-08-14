// SHA-256 and RIPEMD-160 primitives for fixed-size address payloads.
// All byte arrays are private; callers pass messages no longer than 55 bytes.

__constant uint SHA256_K[64] = {
    0x428a2f98U, 0x71374491U, 0xb5c0fbcfU, 0xe9b5dba5U,
    0x3956c25bU, 0x59f111f1U, 0x923f82a4U, 0xab1c5ed5U,
    0xd807aa98U, 0x12835b01U, 0x243185beU, 0x550c7dc3U,
    0x72be5d74U, 0x80deb1feU, 0x9bdc06a7U, 0xc19bf174U,
    0xe49b69c1U, 0xefbe4786U, 0x0fc19dc6U, 0x240ca1ccU,
    0x2de92c6fU, 0x4a7484aaU, 0x5cb0a9dcU, 0x76f988daU,
    0x983e5152U, 0xa831c66dU, 0xb00327c8U, 0xbf597fc7U,
    0xc6e00bf3U, 0xd5a79147U, 0x06ca6351U, 0x14292967U,
    0x27b70a85U, 0x2e1b2138U, 0x4d2c6dfcU, 0x53380d13U,
    0x650a7354U, 0x766a0abbU, 0x81c2c92eU, 0x92722c85U,
    0xa2bfe8a1U, 0xa81a664bU, 0xc24b8b70U, 0xc76c51a3U,
    0xd192e819U, 0xd6990624U, 0xf40e3585U, 0x106aa070U,
    0x19a4c116U, 0x1e376c08U, 0x2748774cU, 0x34b0bcb5U,
    0x391c0cb3U, 0x4ed8aa4aU, 0x5b9cca4fU, 0x682e6ff3U,
    0x748f82eeU, 0x78a5636fU, 0x84c87814U, 0x8cc70208U,
    0x90befffaU, 0xa4506cebU, 0xbef9a3f7U, 0xc67178f2U
};

static inline uint rotr32(const uint value, const uint bits) {
    return rotate(value, (uint)(32U - bits));
}

static inline void sha256_private(const uchar *input, const uint length, uchar output[32]) {
    uint w[64];
    for (uint word = 0; word < 16; ++word) {
        uint value = 0;
        for (uint byte = 0; byte < 4; ++byte) {
            const uint index = word * 4 + byte;
            const uchar current = index < length ? input[index] : (index == length ? (uchar)0x80 : (uchar)0);
            value = (value << 8) | current;
        }
        w[word] = value;
    }
    w[15] = length * 8U;

    for (uint i = 16; i < 64; ++i) {
        const uint s0 = rotr32(w[i - 15], 7) ^ rotr32(w[i - 15], 18) ^ (w[i - 15] >> 3);
        const uint s1 = rotr32(w[i - 2], 17) ^ rotr32(w[i - 2], 19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }

    uint a = 0x6a09e667U;
    uint b = 0xbb67ae85U;
    uint c = 0x3c6ef372U;
    uint d = 0xa54ff53aU;
    uint e = 0x510e527fU;
    uint f = 0x9b05688cU;
    uint g = 0x1f83d9abU;
    uint h = 0x5be0cd19U;

    for (uint i = 0; i < 64; ++i) {
        const uint s1 = rotr32(e, 6) ^ rotr32(e, 11) ^ rotr32(e, 25);
        const uint choice = (e & f) ^ ((~e) & g);
        const uint temp1 = h + s1 + choice + SHA256_K[i] + w[i];
        const uint s0 = rotr32(a, 2) ^ rotr32(a, 13) ^ rotr32(a, 22);
        const uint majority = (a & b) ^ (a & c) ^ (b & c);
        const uint temp2 = s0 + majority;

        h = g;
        g = f;
        f = e;
        e = d + temp1;
        d = c;
        c = b;
        b = a;
        a = temp1 + temp2;
    }

    const uint state[8] = {
        0x6a09e667U + a, 0xbb67ae85U + b, 0x3c6ef372U + c, 0xa54ff53aU + d,
        0x510e527fU + e, 0x9b05688cU + f, 0x1f83d9abU + g, 0x5be0cd19U + h
    };
    for (uint i = 0; i < 8; ++i) {
        output[i * 4] = (uchar)(state[i] >> 24);
        output[i * 4 + 1] = (uchar)(state[i] >> 16);
        output[i * 4 + 2] = (uchar)(state[i] >> 8);
        output[i * 4 + 3] = (uchar)state[i];
    }
}

__constant uchar RIPEMD_R_LEFT[80] = {
     0, 1, 2, 3, 4, 5, 6, 7, 8, 9,10,11,12,13,14,15,
     7, 4,13, 1,10, 6,15, 3,12, 0, 9, 5, 2,14,11, 8,
     3,10,14, 4, 9,15, 8, 1, 2, 7, 0, 6,13,11, 5,12,
     1, 9,11,10, 0, 8,12, 4,13, 3, 7,15,14, 5, 6, 2,
     4, 0, 5, 9, 7,12, 2,10,14, 1, 3, 8,11, 6,15,13
};

__constant uchar RIPEMD_R_RIGHT[80] = {
     5,14, 7, 0, 9, 2,11, 4,13, 6,15, 8, 1,10, 3,12,
     6,11, 3, 7, 0,13, 5,10,14,15, 8,12, 4, 9, 1, 2,
    15, 5, 1, 3, 7,14, 6, 9,11, 8,12, 2,10, 0, 4,13,
     8, 6, 4, 1, 3,11,15, 0, 5,12, 2,13, 9, 7,10,14,
    12,15,10, 4, 1, 5, 8, 7, 6, 2,13,14, 0, 3, 9,11
};

__constant uchar RIPEMD_S_LEFT[80] = {
    11,14,15,12, 5, 8, 7, 9,11,13,14,15, 6, 7, 9, 8,
     7, 6, 8,13,11, 9, 7,15, 7,12,15, 9,11, 7,13,12,
    11,13, 6, 7,14, 9,13,15,14, 8,13, 6, 5,12, 7, 5,
    11,12,14,15,14,15, 9, 8, 9,14, 5, 6, 8, 6, 5,12,
     9,15, 5,11, 6, 8,13,12, 5,12,13,14,11, 8, 5, 6
};

__constant uchar RIPEMD_S_RIGHT[80] = {
     8, 9, 9,11,13,15,15, 5, 7, 7, 8,11,14,14,12, 6,
     9,13,15, 7,12, 8, 9,11, 7, 7,12, 7, 6,15,13,11,
     9, 7,15,11, 8, 6, 6,14,12,13, 5,14,13,13, 7, 5,
    15, 5, 8,11,14,14, 6,14, 6, 9,12, 9,12, 5,15, 8,
     8, 5,12, 9,12, 5,14, 6, 8,13, 6, 5,15,13,11,11
};

static inline uint ripemd_left_f(const uint round, const uint x, const uint y, const uint z) {
    if (round < 16) return x ^ y ^ z;
    if (round < 32) return (x & y) | ((~x) & z);
    if (round < 48) return (x | (~y)) ^ z;
    if (round < 64) return (x & z) | (y & (~z));
    return x ^ (y | (~z));
}

static inline uint ripemd_right_f(const uint round, const uint x, const uint y, const uint z) {
    if (round < 16) return x ^ (y | (~z));
    if (round < 32) return (x & z) | (y & (~z));
    if (round < 48) return (x | (~y)) ^ z;
    if (round < 64) return (x & y) | ((~x) & z);
    return x ^ y ^ z;
}

static inline uint ripemd_left_k(const uint round) {
    if (round < 16) return 0x00000000U;
    if (round < 32) return 0x5a827999U;
    if (round < 48) return 0x6ed9eba1U;
    if (round < 64) return 0x8f1bbcdcU;
    return 0xa953fd4eU;
}

static inline uint ripemd_right_k(const uint round) {
    if (round < 16) return 0x50a28be6U;
    if (round < 32) return 0x5c4dd124U;
    if (round < 48) return 0x6d703ef3U;
    if (round < 64) return 0x7a6d76e9U;
    return 0x00000000U;
}

static inline void ripemd160_32(const uchar input[32], uchar output[20]) {
    uint x[16];
    for (uint i = 0; i < 8; ++i) {
        x[i] = (uint)input[i * 4]
            | ((uint)input[i * 4 + 1] << 8)
            | ((uint)input[i * 4 + 2] << 16)
            | ((uint)input[i * 4 + 3] << 24);
    }
    x[8] = 0x00000080U;
    for (uint i = 9; i < 14; ++i) x[i] = 0;
    x[14] = 256U;
    x[15] = 0;

    const uint h0 = 0x67452301U;
    const uint h1 = 0xefcdab89U;
    const uint h2 = 0x98badcfeU;
    const uint h3 = 0x10325476U;
    const uint h4 = 0xc3d2e1f0U;
    uint al = h0, bl = h1, cl = h2, dl = h3, el = h4;
    uint ar = h0, br = h1, cr = h2, dr = h3, er = h4;

    for (uint i = 0; i < 80; ++i) {
        uint t = rotate(al + ripemd_left_f(i, bl, cl, dl) + x[RIPEMD_R_LEFT[i]] + ripemd_left_k(i), (uint)RIPEMD_S_LEFT[i]) + el;
        al = el; el = dl; dl = rotate(cl, 10U); cl = bl; bl = t;
        t = rotate(ar + ripemd_right_f(i, br, cr, dr) + x[RIPEMD_R_RIGHT[i]] + ripemd_right_k(i), (uint)RIPEMD_S_RIGHT[i]) + er;
        ar = er; er = dr; dr = rotate(cr, 10U); cr = br; br = t;
    }

    uint state[5];
    state[0] = h1 + cl + dr;
    state[1] = h2 + dl + er;
    state[2] = h3 + el + ar;
    state[3] = h4 + al + br;
    state[4] = h0 + bl + cr;
    for (uint i = 0; i < 5; ++i) {
        output[i * 4] = (uchar)state[i];
        output[i * 4 + 1] = (uchar)(state[i] >> 8);
        output[i * 4 + 2] = (uchar)(state[i] >> 16);
        output[i * 4 + 3] = (uchar)(state[i] >> 24);
    }
}
