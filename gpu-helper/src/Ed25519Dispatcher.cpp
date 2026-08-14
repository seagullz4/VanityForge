#include "Ed25519Dispatcher.hpp"

#include <algorithm>
#include <chrono>
#include <fstream>
#include <iomanip>
#include <iostream>
#include <sstream>
#include <stdexcept>
#include <vector>

namespace {

struct EdResult {
    cl_uint found;
    cl_uint padding;
    cl_ulong index;
    cl_uchar publicKey[32];
};

std::string readTextFile(const std::string & path) {
    std::ifstream stream(path, std::ios::binary);
    if (!stream.is_open()) {
        throw std::runtime_error("could not open " + path);
    }
    return std::string(std::istreambuf_iterator<char>(stream), std::istreambuf_iterator<char>());
}

std::vector<char> readBinaryFile(const std::string & path) {
    std::ifstream stream(path, std::ios::binary);
    if (!stream.is_open()) throw std::runtime_error("could not open " + path);
    return std::vector<char>(std::istreambuf_iterator<char>(stream), std::istreambuf_iterator<char>());
}

std::vector<cl_uchar> parseHex32(const std::string & value) {
    if (value.size() != 64) {
        throw std::runtime_error("Solana seed must be 64 hexadecimal characters");
    }
    std::vector<cl_uchar> output(32);
    for (size_t i = 0; i < output.size(); ++i) {
        const std::string byte = value.substr(i * 2, 2);
        size_t consumed = 0;
        const auto parsed = std::stoul(byte, &consumed, 16);
        if (consumed != 2) {
            throw std::runtime_error("invalid Solana seed hexadecimal value");
        }
        output[i] = static_cast<cl_uchar>(parsed);
    }
    return output;
}

std::vector<cl_uchar> encodePattern(const std::string & prefix, const std::string & suffix) {
    if (prefix.size() > 12 || suffix.size() > 12) {
        throw std::runtime_error("Solana prefix and suffix must each be at most 12 characters");
    }
    const std::string alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    std::vector<cl_uchar> output(24, 0);
    for (size_t i = 0; i < prefix.size(); ++i) {
        const auto index = alphabet.find(prefix[i]);
        if (index == std::string::npos) throw std::runtime_error("invalid Solana prefix character");
        output[i] = static_cast<cl_uchar>(index);
    }
    for (size_t i = 0; i < suffix.size(); ++i) {
        const auto index = alphabet.find(suffix[i]);
        if (index == std::string::npos) throw std::runtime_error("invalid Solana suffix character");
        output[12 + i] = static_cast<cl_uchar>(index);
    }
    return output;
}

bool readSeedBatch(std::vector<cl_uchar> &seeds, size_t &candidateCount) {
    std::string header;
    while (std::getline(std::cin, header)) {
        if (header.empty()) continue;
        const std::string prefix = "VANITY_BATCH ";
        if (header.rfind(prefix, 0) != 0) {
            throw std::runtime_error("invalid Ed25519 batch header");
        }
        candidateCount = std::stoull(header.substr(prefix.size()));
        if (candidateCount == 0 || candidateCount > 16384) {
            throw std::runtime_error("Ed25519 batch candidate count must be between 1 and 16384");
        }
        seeds.clear();
        seeds.reserve(candidateCount * 32);
        for (size_t i = 0; i < candidateCount; ++i) {
            std::string line;
            if (!std::getline(std::cin, line)) {
                throw std::runtime_error("Ed25519 batch ended before all seeds were received");
            }
            const auto seed = parseHex32(line);
            seeds.insert(seeds.end(), seed.begin(), seed.end());
        }
        return true;
    }
    return false;
}

std::string toHex(const cl_uchar * bytes, size_t length) {
    std::ostringstream stream;
    stream << std::hex << std::setfill('0');
    for (size_t i = 0; i < length; ++i) stream << std::setw(2) << static_cast<unsigned int>(bytes[i]);
    return stream.str();
}

void throwOnError(const std::string & operation, cl_int error) {
    if (error != CL_SUCCESS) {
        throw std::runtime_error(operation + " failed with OpenCL error " + std::to_string(error));
    }
}

} // namespace

int runEd25519Search(
        cl_device_id device,
        const std::string & executableDirectory,
        const std::string & prefix,
        const std::string & suffix,
        const std::string & seedHex,
        double maxSeconds,
        bool benchmark) {
    auto seed = parseHex32(seedHex);
    const auto pattern = encodePattern(prefix, suffix);
    cl_int error = CL_SUCCESS;
    cl_context context = clCreateContext(nullptr, 1, &device, nullptr, nullptr, &error);
    throwOnError("creating Ed25519 context", error);
    cl_command_queue queue = clCreateCommandQueue(context, device, 0, &error);
    throwOnError("creating Ed25519 queue", error);

    const std::string math = readTextFile(executableDirectory + "ed25519_math.cl");
    const std::string search = readTextFile(executableDirectory + "ed25519_search.cl");
    const char * sources[] = { math.c_str(), search.c_str() };
    cl_program program = clCreateProgramWithSource(context, 2, sources, nullptr, &error);
    throwOnError("creating Ed25519 program", error);
    error = clBuildProgram(program, 1, &device, "", nullptr, nullptr);
    if (error != CL_SUCCESS) {
        size_t logSize = 0;
        clGetProgramBuildInfo(program, device, CL_PROGRAM_BUILD_LOG, 0, nullptr, &logSize);
        std::vector<char> log(logSize + 1, 0);
        clGetProgramBuildInfo(program, device, CL_PROGRAM_BUILD_LOG, logSize, log.data(), nullptr);
        throw std::runtime_error("building Ed25519 program failed: " + std::string(log.data()));
    }
    cl_kernel kernel = clCreateKernel(program, "vanity_ed25519_search", &error);
    throwOnError("creating Ed25519 kernel", error);

    cl_mem seedBuffer = clCreateBuffer(context, CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR, seed.size(), const_cast<cl_uchar *>(seed.data()), &error);
    throwOnError("creating Ed25519 seed buffer", error);
    cl_mem patternBuffer = clCreateBuffer(context, CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR, pattern.size(), const_cast<cl_uchar *>(pattern.data()), &error);
    throwOnError("creating Ed25519 pattern buffer", error);
    const auto precomputed = readBinaryFile(executableDirectory + "ed25519_precomp.bin");
    cl_mem precomputedBuffer = clCreateBuffer(context, CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR, precomputed.size(), const_cast<char *>(precomputed.data()), &error);
    throwOnError("creating Ed25519 precomputed buffer", error);
    EdResult result = {};
    cl_mem resultBuffer = clCreateBuffer(context, CL_MEM_READ_WRITE | CL_MEM_COPY_HOST_PTR, sizeof(result), &result, &error);
    throwOnError("creating Ed25519 result buffer", error);

    const cl_uchar prefixLength = static_cast<cl_uchar>(prefix.size());
    const cl_uchar suffixLength = static_cast<cl_uchar>(suffix.size());
    throwOnError("setting Ed25519 seed argument", clSetKernelArg(kernel, 0, sizeof(seedBuffer), &seedBuffer));
    throwOnError("setting Ed25519 pattern argument", clSetKernelArg(kernel, 2, sizeof(patternBuffer), &patternBuffer));
    throwOnError("setting Ed25519 prefix argument", clSetKernelArg(kernel, 3, sizeof(prefixLength), &prefixLength));
    throwOnError("setting Ed25519 suffix argument", clSetKernelArg(kernel, 4, sizeof(suffixLength), &suffixLength));
    throwOnError("setting Ed25519 precomputed argument", clSetKernelArg(kernel, 5, sizeof(precomputedBuffer), &precomputedBuffer));
    throwOnError("setting Ed25519 result argument", clSetKernelArg(kernel, 6, sizeof(resultBuffer), &resultBuffer));

    const size_t globalSize = 1024;
    const size_t localSize = 64;
    cl_ulong batchStart = 0;
    unsigned long long attempts = 0;
    const auto started = std::chrono::steady_clock::now();
    auto lastReport = started;

    while (true) {
        result = {};
        throwOnError("resetting Ed25519 result", clEnqueueWriteBuffer(queue, resultBuffer, CL_TRUE, 0, sizeof(result), &result, 0, nullptr, nullptr));
        throwOnError("setting Ed25519 batch argument", clSetKernelArg(kernel, 1, sizeof(batchStart), &batchStart));
        error = clEnqueueNDRangeKernel(queue, kernel, 1, nullptr, &globalSize, &localSize, 0, nullptr, nullptr);
        if (error == CL_INVALID_WORK_GROUP_SIZE || error == CL_INVALID_WORK_ITEM_SIZE) {
            throwOnError("running Ed25519 kernel", clEnqueueNDRangeKernel(queue, kernel, 1, nullptr, &globalSize, nullptr, 0, nullptr, nullptr));
        } else {
            throwOnError("running Ed25519 kernel", error);
        }
        throwOnError("reading Ed25519 result", clEnqueueReadBuffer(queue, resultBuffer, CL_TRUE, 0, sizeof(result), &result, 0, nullptr, nullptr));
        attempts += globalSize;
        batchStart += globalSize;

        const auto now = std::chrono::steady_clock::now();
        const double elapsed = std::chrono::duration<double>(now - started).count();
        if (std::chrono::duration_cast<std::chrono::milliseconds>(now - lastReport).count() >= 250) {
            const double rate = static_cast<double>(attempts) / std::max(elapsed, 0.001);
            std::cout << "VANITY_SPEED rate=" << rate << " attempts=" << attempts << std::endl;
            lastReport = now;
        }
        if (result.found != 0) {
            std::cout << "VANITY_MATCH_ATTEMPTS value=" << attempts << std::endl;
            std::cout << "VANITY_ED25519_RESULT index=" << result.index
                      << " public=" << toHex(result.publicKey, 32) << std::endl;
            break;
        }
        if (benchmark && maxSeconds > 0.0 && elapsed >= maxSeconds) {
            const double rate = static_cast<double>(attempts) / std::max(elapsed, 0.001);
            std::cout << "VANITY_BENCHMARK attempts=" << attempts
                      << " elapsed=" << elapsed << " rate=" << rate << std::endl;
            break;
        }
    }

    clReleaseMemObject(resultBuffer);
    clReleaseMemObject(precomputedBuffer);
    clReleaseMemObject(patternBuffer);
    clReleaseMemObject(seedBuffer);
    clReleaseKernel(kernel);
    clReleaseProgram(program);
    clReleaseCommandQueue(queue);
    clReleaseContext(context);
    std::fill(seed.begin(), seed.end(), 0);
    return 0;
}

int runEd25519BatchSession(
        cl_device_id device,
        const std::string & executableDirectory,
        const std::string & prefix,
        const std::string & suffix) {
    const auto pattern = encodePattern(prefix, suffix);
    cl_int error = CL_SUCCESS;
    cl_context context = clCreateContext(nullptr, 1, &device, nullptr, nullptr, &error);
    throwOnError("creating Ed25519 batch context", error);
    cl_command_queue queue = clCreateCommandQueue(context, device, 0, &error);
    throwOnError("creating Ed25519 batch queue", error);

    const std::string math = readTextFile(executableDirectory + "ed25519_math.cl");
    const std::string search = readTextFile(executableDirectory + "ed25519_search.cl");
    const char *sources[] = { math.c_str(), search.c_str() };
    cl_program program = clCreateProgramWithSource(context, 2, sources, nullptr, &error);
    throwOnError("creating Ed25519 batch program", error);
    error = clBuildProgram(program, 1, &device, "", nullptr, nullptr);
    if (error != CL_SUCCESS) {
        size_t logSize = 0;
        clGetProgramBuildInfo(program, device, CL_PROGRAM_BUILD_LOG, 0, nullptr, &logSize);
        std::vector<char> log(logSize + 1, 0);
        clGetProgramBuildInfo(program, device, CL_PROGRAM_BUILD_LOG, logSize, log.data(), nullptr);
        throw std::runtime_error("building Ed25519 batch program failed: " + std::string(log.data()));
    }
    cl_kernel kernel = clCreateKernel(program, "vanity_ed25519_batch_search", &error);
    throwOnError("creating Ed25519 batch kernel", error);
    cl_mem patternBuffer = clCreateBuffer(
        context,
        CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR,
        pattern.size(),
        const_cast<cl_uchar *>(pattern.data()),
        &error);
    throwOnError("creating Ed25519 batch pattern buffer", error);
    const auto precomputed = readBinaryFile(executableDirectory + "ed25519_precomp.bin");
    cl_mem precomputedBuffer = clCreateBuffer(
        context,
        CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR,
        precomputed.size(),
        const_cast<char *>(precomputed.data()),
        &error);
    throwOnError("creating Ed25519 batch precomputed buffer", error);
    const cl_uchar prefixLength = static_cast<cl_uchar>(prefix.size());
    const cl_uchar suffixLength = static_cast<cl_uchar>(suffix.size());
    throwOnError("setting Ed25519 batch pattern argument", clSetKernelArg(kernel, 2, sizeof(patternBuffer), &patternBuffer));
    throwOnError("setting Ed25519 batch prefix argument", clSetKernelArg(kernel, 3, sizeof(prefixLength), &prefixLength));
    throwOnError("setting Ed25519 batch suffix argument", clSetKernelArg(kernel, 4, sizeof(suffixLength), &suffixLength));
    throwOnError("setting Ed25519 batch precomputed argument", clSetKernelArg(kernel, 5, sizeof(precomputedBuffer), &precomputedBuffer));

    std::vector<cl_uchar> seeds;
    size_t candidateCount = 0;
    while (readSeedBatch(seeds, candidateCount)) {
        EdResult result = {};
        cl_mem seedBuffer = clCreateBuffer(
            context,
            CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR,
            seeds.size(),
            seeds.data(),
            &error);
        throwOnError("creating Ed25519 batch seed buffer", error);
        cl_mem resultBuffer = clCreateBuffer(
            context,
            CL_MEM_READ_WRITE | CL_MEM_COPY_HOST_PTR,
            sizeof(result),
            &result,
            &error);
        throwOnError("creating Ed25519 batch result buffer", error);
        const cl_ulong count = static_cast<cl_ulong>(candidateCount);
        throwOnError("setting Ed25519 batch seed argument", clSetKernelArg(kernel, 0, sizeof(seedBuffer), &seedBuffer));
        throwOnError("setting Ed25519 batch count argument", clSetKernelArg(kernel, 1, sizeof(count), &count));
        throwOnError("setting Ed25519 batch result argument", clSetKernelArg(kernel, 6, sizeof(resultBuffer), &resultBuffer));
        const size_t globalSize = candidateCount;
        throwOnError(
            "running Ed25519 batch kernel",
            clEnqueueNDRangeKernel(queue, kernel, 1, nullptr, &globalSize, nullptr, 0, nullptr, nullptr));
        throwOnError(
            "reading Ed25519 batch result",
            clEnqueueReadBuffer(queue, resultBuffer, CL_TRUE, 0, sizeof(result), &result, 0, nullptr, nullptr));
        const long long matchIndex = result.found == 0
            ? -1
            : static_cast<long long>(result.index);
        std::cout << "VANITY_BATCH_RESULT attempts=" << candidateCount
                  << " index=" << matchIndex << std::endl;
        std::fill(seeds.begin(), seeds.end(), 0);
        throwOnError(
            "clearing Ed25519 batch seed buffer",
            clEnqueueWriteBuffer(
                queue,
                seedBuffer,
                CL_TRUE,
                0,
                seeds.size(),
                seeds.data(),
                0,
                nullptr,
                nullptr));
        clReleaseMemObject(resultBuffer);
        clReleaseMemObject(seedBuffer);
    }

    std::fill(seeds.begin(), seeds.end(), 0);
    clReleaseMemObject(precomputedBuffer);
    clReleaseMemObject(patternBuffer);
    clReleaseKernel(kernel);
    clReleaseProgram(program);
    clReleaseCommandQueue(queue);
    clReleaseContext(context);
    return 0;
}
