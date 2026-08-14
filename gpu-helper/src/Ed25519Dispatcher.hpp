#ifndef HPP_ED25519_DISPATCHER
#define HPP_ED25519_DISPATCHER

#include <string>

#if defined(__APPLE__) || defined(__MACOSX)
#include <OpenCL/cl.h>
#else
#include <CL/cl.h>
#endif

int runEd25519Search(
    cl_device_id device,
    const std::string & executableDirectory,
    const std::string & prefix,
    const std::string & suffix,
    const std::string & seedHex,
    double maxSeconds,
    bool benchmark);

int runEd25519BatchSession(
    cl_device_id device,
    const std::string & executableDirectory,
    const std::string & prefix,
    const std::string & suffix);

#endif
