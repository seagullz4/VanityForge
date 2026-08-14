#ifndef HPP_BATCH_DISPATCHER
#define HPP_BATCH_DISPATCHER

#if defined(__APPLE__) || defined(__MACOSX)
#include <OpenCL/cl.h>
#else
#include <CL/cl.h>
#endif

#include "Mode.hpp"

int runSecpBatchSession(
    cl_device_id device,
    cl_context context,
    cl_program program,
    const Mode &mode);

#endif
