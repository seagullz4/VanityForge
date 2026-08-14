__kernel void vanity_ed25519_search(
        __global const uchar *baseSeed,
        const ulong batchStart,
        __constant const uchar *pattern,
        const uchar prefixLength,
        const uchar suffixLength,
        __global const ed_fe *precomputed,
        __global ed_result *result) {
    const ulong index = batchStart + get_global_id(0);
    uchar seed[32];
    for (uint i = 0; i < 32; ++i) seed[i] = baseSeed[i];
    ulong carry = index;
    for (int i = 31; i >= 0 && carry != 0; --i) {
        const ulong sum = seed[i] + (carry & 0xffUL);
        seed[i] = (uchar)sum;
        carry = (carry >> 8) + (sum >> 8);
    }

    uchar digest[64];
    ed_sha512_32(seed, digest);
    digest[0] &= 248U;
    digest[31] &= 63U;
    digest[31] |= 64U;

    ed_point point;
    ed_point_identity(&point);
    for (uint bit = 0; bit < 256; ++bit) {
        if ((digest[bit >> 3] >> (bit & 7U)) & 1U) {
            ed_point next;
            ed_point tablePoint;
            const uint offset = 1U + bit * 4U;
            tablePoint.x = precomputed[offset];
            tablePoint.y = precomputed[offset + 1U];
            tablePoint.z = precomputed[offset + 2U];
            tablePoint.t = precomputed[offset + 3U];
            ed_fe twoD = precomputed[0];
            ed_point_add(&next, &point, &tablePoint, &twoD);
            point = next;
        }
    }

    uchar publicKey[32];
    ed_point_encode(&point, publicKey);
    if (!ed_base58_pattern_matches(publicKey, pattern, prefixLength, suffixLength)) return;

    if (atomic_cmpxchg(&result->found, 0U, 1U) == 0U) {
        result->index = index;
        for (uint i = 0; i < 32; ++i) result->publicKey[i] = publicKey[i];
    }
}
