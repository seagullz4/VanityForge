#include "BatchDispatcher.hpp"

#include <algorithm>
#include <iostream>
#include <stdexcept>
#include <string>
#include <vector>

#include "Dispatcher.hpp"
#include "precomp.hpp"
#include "types.hpp"

namespace {

void throwOnError(const std::string &operation, cl_int error) {
    if (error != CL_SUCCESS) {
        throw std::runtime_error(operation + " failed with OpenCL error " + std::to_string(error));
    }
}

cl_ulong parseHex64(const std::string &value, size_t offset) {
    cl_ulong output = 0;
    for (size_t i = 0; i < 16; ++i) {
        const char character = value[offset + i];
        cl_ulong nibble = 0;
        if (character >= '0' && character <= '9') {
            nibble = static_cast<cl_ulong>(character - '0');
        } else if (character >= 'a' && character <= 'f') {
            nibble = static_cast<cl_ulong>(character - 'a' + 10);
        } else if (character >= 'A' && character <= 'F') {
            nibble = static_cast<cl_ulong>(character - 'A' + 10);
        } else {
            throw std::runtime_error("batch secret contains a non-hexadecimal character");
        }
        output = (output << 4U) | nibble;
    }
    return output;
}

cl_ulong4 parseSecret(const std::string &value) {
    if (value.size() != 64) {
        throw std::runtime_error("batch secret must be 64 hexadecimal characters");
    }
    cl_ulong4 output = {};
    output.s[0] = parseHex64(value, 48);
    output.s[1] = parseHex64(value, 32);
    output.s[2] = parseHex64(value, 16);
    output.s[3] = parseHex64(value, 0);
    return output;
}

bool readBatch(std::vector<cl_ulong4> &secrets) {
    std::string header;
    while (std::getline(std::cin, header)) {
        if (header.empty()) continue;
        const std::string prefix = "VANITY_BATCH ";
        if (header.rfind(prefix, 0) != 0) {
            throw std::runtime_error("invalid batch header");
        }
        const size_t count = std::stoull(header.substr(prefix.size()));
        if (count == 0 || count > 16384) {
            throw std::runtime_error("batch candidate count must be between 1 and 16384");
        }
        secrets.clear();
        secrets.reserve(count);
        for (size_t i = 0; i < count; ++i) {
            std::string line;
            if (!std::getline(std::cin, line)) {
                throw std::runtime_error("batch ended before all secrets were received");
            }
            secrets.push_back(parseSecret(line));
        }
        return true;
    }
    return false;
}

std::string batchKernelName(const std::string &iterateKernel) {
    const std::string marker = "profanity_iterate_";
    if (iterateKernel.rfind(marker, 0) != 0) {
        throw std::runtime_error("unsupported batch kernel mode: " + iterateKernel);
    }
    return "profanity_batch_" + iterateKernel.substr(marker.size());
}

void wipeSecrets(std::vector<cl_ulong4> &secrets) {
    for (auto &secret : secrets) {
        secret.s[0] = 0;
        secret.s[1] = 0;
        secret.s[2] = 0;
        secret.s[3] = 0;
    }
}

} // namespace

int runSecpBatchSession(
        cl_device_id device,
        cl_context context,
        cl_program program,
        const Mode &mode) {
    cl_int error = CL_SUCCESS;
    cl_command_queue queue = clCreateCommandQueue(context, device, 0, &error);
    throwOnError("creating secp256k1 batch queue", error);
    const std::string kernelName = batchKernelName(mode.kernel);
    cl_kernel kernel = clCreateKernel(program, kernelName.c_str(), &error);
    throwOnError("creating secp256k1 batch kernel", error);
    cl_mem precompBuffer = clCreateBuffer(
        context,
        CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR,
        sizeof(g_precomp),
        g_precomp,
        &error);
    throwOnError("creating secp256k1 precompute buffer", error);
    cl_mem data1Buffer = clCreateBuffer(
        context,
        CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR,
        PROFANITY_PATTERN_BYTES,
        const_cast<cl_uchar *>(mode.data1),
        &error);
    throwOnError("creating secp256k1 batch pattern metadata", error);
    cl_mem data2Buffer = clCreateBuffer(
        context,
        CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR,
        PROFANITY_PATTERN_BYTES,
        const_cast<cl_uchar *>(mode.data2),
        &error);
    throwOnError("creating secp256k1 batch pattern", error);

    throwOnError("setting secp256k1 precompute argument", clSetKernelArg(kernel, 0, sizeof(precompBuffer), &precompBuffer));
    throwOnError("setting secp256k1 pattern metadata argument", clSetKernelArg(kernel, 3, sizeof(data1Buffer), &data1Buffer));
    throwOnError("setting secp256k1 pattern argument", clSetKernelArg(kernel, 4, sizeof(data2Buffer), &data2Buffer));

    std::vector<cl_ulong4> secrets;
    while (readBatch(secrets)) {
        std::vector<result> results(PROFANITY_MAX_SCORE + 1);
        cl_mem secretBuffer = clCreateBuffer(
            context,
            CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR,
            secrets.size() * sizeof(cl_ulong4),
            secrets.data(),
            &error);
        throwOnError("creating secp256k1 batch secret buffer", error);
        cl_mem resultBuffer = clCreateBuffer(
            context,
            CL_MEM_READ_WRITE | CL_MEM_COPY_HOST_PTR,
            results.size() * sizeof(result),
            results.data(),
            &error);
        throwOnError("creating secp256k1 batch result buffer", error);
        const cl_ulong candidateCount = static_cast<cl_ulong>(secrets.size());
        throwOnError("setting secp256k1 secret argument", clSetKernelArg(kernel, 1, sizeof(secretBuffer), &secretBuffer));
        throwOnError("setting secp256k1 result argument", clSetKernelArg(kernel, 2, sizeof(resultBuffer), &resultBuffer));
        throwOnError("setting secp256k1 count argument", clSetKernelArg(kernel, 5, sizeof(candidateCount), &candidateCount));
        const size_t globalSize = secrets.size();
        throwOnError(
            "running secp256k1 batch kernel",
            clEnqueueNDRangeKernel(queue, kernel, 1, nullptr, &globalSize, nullptr, 0, nullptr, nullptr));
        throwOnError(
            "reading secp256k1 batch result",
            clEnqueueReadBuffer(
                queue,
                resultBuffer,
                CL_TRUE,
                0,
                results.size() * sizeof(result),
                results.data(),
                0,
                nullptr,
                nullptr));
        const long long matchIndex = results[0].found == 0
            ? -1
            : static_cast<long long>(results[1].foundId);
        std::cout << "VANITY_BATCH_RESULT attempts=" << secrets.size()
                  << " index=" << matchIndex << std::endl;
        std::vector<cl_ulong4> zeroSecrets(secrets.size());
        throwOnError(
            "clearing secp256k1 batch secret buffer",
            clEnqueueWriteBuffer(
                queue,
                secretBuffer,
                CL_TRUE,
                0,
                zeroSecrets.size() * sizeof(cl_ulong4),
                zeroSecrets.data(),
                0,
                nullptr,
                nullptr));
        clReleaseMemObject(resultBuffer);
        clReleaseMemObject(secretBuffer);
        wipeSecrets(secrets);
    }

    wipeSecrets(secrets);
    clReleaseMemObject(data2Buffer);
    clReleaseMemObject(data1Buffer);
    clReleaseMemObject(precompBuffer);
    clReleaseKernel(kernel);
    clReleaseCommandQueue(queue);
    return 0;
}
