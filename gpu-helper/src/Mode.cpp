#include "Mode.hpp"
#include <algorithm>
#include <stdexcept>

Mode::Mode() : target(ADDRESS), score(0) {
	std::fill(data1, data1 + sizeof(data1), cl_uchar(0));
	std::fill(data2, data2 + sizeof(data2), cl_uchar(0));
}

Mode Mode::benchmark() {
	Mode r;
	r.name = "benchmark";
	r.kernel = "profanity_iterate_score_benchmark";
	return r;
}

Mode Mode::zeros() {
	Mode r = range(0, 0);
	r.name = "zeros";
	return r;
}

static std::string::size_type hexValueNoException(char c) {
	if (c >= 'A' && c <= 'F') {
		c -= 'A' - 'a';
	}

	const std::string hex = "0123456789abcdef";
	const std::string::size_type ret = hex.find(c);
	return ret;
}

static std::string::size_type hexValue(char c) {
	const std::string::size_type ret = hexValueNoException(c);
	if(ret == std::string::npos) {
		throw std::runtime_error("bad hex value");
	}

	return ret;
}

Mode Mode::matching(const std::string strHex) {
	Mode r;
	r.name = "matching";
	r.kernel = "profanity_iterate_score_matching";

	if (strHex.size() > 40) {
		throw std::runtime_error("hex mask must be at most 40 characters, got " + std::to_string(strHex.size()));
	}

	std::fill( r.data1, r.data1 + sizeof(r.data1), cl_uchar(0) );
	std::fill( r.data2, r.data2 + sizeof(r.data2), cl_uchar(0) );

	auto index = 0;
	
	for( size_t i = 0; i < strHex.size(); i += 2 ) {
		const auto indexHi = hexValueNoException(strHex[i]);
		const auto indexLo = i + 1 < strHex.size() ? hexValueNoException(strHex[i+1]) : std::string::npos;

		const auto valHi = (indexHi == std::string::npos) ? 0 : indexHi << 4;
		const auto valLo = (indexLo == std::string::npos) ? 0 : indexLo;

		const auto maskHi = (indexHi == std::string::npos) ? 0 : 0xF << 4;
		const auto maskLo = (indexLo == std::string::npos) ? 0 : 0xF;

		r.data1[index] = maskHi | maskLo;
		r.data2[index] = valHi | valLo;

		++index;
	}

	return r;
}

Mode Mode::exact(const std::string strHex) {
	Mode r = matching(strHex);
	r.name = "exact";
	r.kernel = "profanity_iterate_exact_match";
	return r;
}

static cl_uchar alphabetIndex(const std::string & alphabet, const char value, const std::string & label) {
	const auto index = alphabet.find(value);
	if (index == std::string::npos) {
		throw std::runtime_error("invalid " + label + " character: " + std::string(1, value));
	}
	return static_cast<cl_uchar>(index);
}

Mode Mode::chainExact(const std::string & network, const std::string & prefix, const std::string & suffix) {
	if (prefix.size() > 12 || suffix.size() > 12) {
		throw std::runtime_error("prefix and suffix must each be at most 12 characters");
	}

	if (network == "evm") {
		if (prefix.size() + suffix.size() > 40) {
			throw std::runtime_error("EVM prefix and suffix overlap");
		}
		std::string mask(40, 'X');
		mask.replace(0, prefix.size(), prefix);
		mask.replace(40 - suffix.size(), suffix.size(), suffix);
		return exact(mask);
	}

	Mode mode;
	mode.name = "exact";
	mode.data1[0] = static_cast<cl_uchar>(prefix.size());
	mode.data1[1] = static_cast<cl_uchar>(suffix.size());
	const std::string base58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
	const std::string bech32 = "qpzry9x8gf2tvdw0s3jn54khce6mua7l";
	const std::string & alphabet = network == "bitcoin" ? bech32 : base58;
	for (size_t i = 0; i < prefix.size(); ++i) {
		mode.data2[i] = alphabetIndex(alphabet, prefix[i], "prefix");
	}
	for (size_t i = 0; i < suffix.size(); ++i) {
		mode.data2[12 + i] = alphabetIndex(alphabet, suffix[i], "suffix");
	}

	if (network == "tron") {
		mode.kernel = "profanity_iterate_tron_exact";
		mode.data1[3] = 34;
	} else if (network == "litecoin") {
		mode.kernel = "profanity_iterate_p2pkh_exact";
		mode.data1[2] = 0x30;
		mode.data1[3] = 34;
	} else if (network == "dogecoin") {
		mode.kernel = "profanity_iterate_p2pkh_exact";
		mode.data1[2] = 0x1e;
		mode.data1[3] = 34;
	} else if (network == "bitcoin") {
		mode.kernel = "profanity_iterate_bitcoin_exact";
	} else {
		throw std::runtime_error("unsupported GPU network: " + network);
	}
	return mode;
}

Mode Mode::chainBenchmark(const std::string & network) {
	if (network == "evm") {
		return benchmark();
	}
	Mode mode = chainExact(network, "", "");
	mode.name = "benchmark";
	return mode;
}

Mode Mode::leading(const char charLeading) {

	Mode r;
	r.name = "leading";
	r.kernel = "profanity_iterate_score_leading";
	r.data1[0] = static_cast<cl_uchar>(hexValue(charLeading));
	return r;
}

Mode Mode::range(const cl_uchar min, const cl_uchar max) {
	Mode r;
	r.name = "range";
	r.kernel = "profanity_iterate_score_range";
	r.data1[0] = min;
	r.data2[0] = max;
	return r;
}

Mode Mode::zeroBytes() {
	Mode r;
	r.name = "zeroBytes";
	r.kernel = "profanity_iterate_score_zerobytes";
	return r;
}

Mode Mode::letters() {
	Mode r = range(10, 15);
	r.name = "letters";
	return r;
}

Mode Mode::numbers() {
	Mode r = range(0, 9);
	r.name = "numbers";
	return r;
}

std::string Mode::transformName() const {
	switch (this->target) {
		case ADDRESS:
			return "Address";
		case CONTRACT:
			return "Contract";
		default:
			throw "No name for target";
	}
}

Mode Mode::leadingRange(const cl_uchar min, const cl_uchar max) {
	Mode r;
	r.name = "leadingrange";
	r.kernel = "profanity_iterate_score_leadingrange";
	r.data1[0] = min;
	r.data2[0] = max;
	return r;
}

Mode Mode::mirror() {
	Mode r;
	r.name = "mirror";
	r.kernel = "profanity_iterate_score_mirror";
	return r;
}

Mode Mode::doubles() {
	Mode r;
	r.name = "doubles";
	r.kernel = "profanity_iterate_score_doubles";
	return r;
}
