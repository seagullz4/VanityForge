static inline int base58_pattern_matches_25(
        const uchar input[25],
        __constant const uchar *target,
        const uint prefixLength,
        const uint suffixLength,
        const uint addressLength) {
    uchar digits[36];
    for (uint i = 0; i < 36; ++i) digits[i] = 0;

    for (uint i = 0; i < 25; ++i) {
        uint carry = input[i];
        for (int j = 35; j >= 0; --j) {
            const uint value = ((uint)digits[j] << 8) + carry;
            digits[j] = (uchar)(value % 58U);
            carry = value / 58U;
        }
    }

    const uint variableStart = 36U - addressLength + 1U;
    for (uint i = 0; i < prefixLength; ++i) {
        if (digits[variableStart + i] != target[i]) return 0;
    }
    for (uint i = 0; i < suffixLength; ++i) {
        if (digits[36U - suffixLength + i] != target[12U + i]) return 0;
    }
    return prefixLength + suffixLength > 0;
}

static inline uint bech32_polymod_step(uint checksum, const uchar value) {
    const uint top = checksum >> 25;
    checksum = ((checksum & 0x01ffffffU) << 5) ^ value;
    if (top & 1U) checksum ^= 0x3b6a57b2U;
    if (top & 2U) checksum ^= 0x26508e6dU;
    if (top & 4U) checksum ^= 0x1ea119faU;
    if (top & 8U) checksum ^= 0x3d4233ddU;
    if (top & 16U) checksum ^= 0x2a1462b3U;
    return checksum;
}

static inline int bitcoin_bech32_pattern_matches(
        const uchar hash160[20],
        __constant const uchar *target,
        const uint prefixLength,
        const uint suffixLength) {
    uchar symbols[39];
    symbols[0] = 0;
    uint accumulator = 0;
    uint bits = 0;
    uint position = 1;
    for (uint i = 0; i < 20; ++i) {
        accumulator = (accumulator << 8) | hash160[i];
        bits += 8;
        while (bits >= 5) {
            bits -= 5;
            symbols[position++] = (uchar)((accumulator >> bits) & 31U);
        }
        accumulator &= bits == 0 ? 0U : ((1U << bits) - 1U);
    }

    uint checksum = 1;
    checksum = bech32_polymod_step(checksum, 3);
    checksum = bech32_polymod_step(checksum, 3);
    checksum = bech32_polymod_step(checksum, 0);
    checksum = bech32_polymod_step(checksum, 2);
    checksum = bech32_polymod_step(checksum, 3);
    for (uint i = 0; i < 33; ++i) checksum = bech32_polymod_step(checksum, symbols[i]);
    for (uint i = 0; i < 6; ++i) checksum = bech32_polymod_step(checksum, 0);
    checksum ^= 1U;
    for (uint i = 0; i < 6; ++i) {
        symbols[33 + i] = (uchar)((checksum >> (5U * (5U - i))) & 31U);
    }

    for (uint i = 0; i < prefixLength; ++i) {
        if (symbols[1U + i] != target[i]) return 0;
    }
    for (uint i = 0; i < suffixLength; ++i) {
        if (symbols[39U - suffixLength + i] != target[12U + i]) return 0;
    }
    return prefixLength + suffixLength > 0;
}
