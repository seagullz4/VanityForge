$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$vcvars = "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
$include = Join-Path $root "third_party\OpenCL-Headers"
$bin = Join-Path $root "bin"

if (-not (Test-Path $vcvars)) {
    throw "Visual Studio 2022 C++ Build Tools not found."
}

New-Item -ItemType Directory -Force $bin | Out-Null

$command = "call `"$vcvars`" >nul && " +
    "lib /nologo /def:`"$root\OpenCL.def`" /machine:x64 /out:`"$bin\OpenCL.lib`" && " +
    "cl /nologo /std:c++20 /EHsc /O2 /DNDEBUG /DNOMINMAX /DCL_TARGET_OPENCL_VERSION=120 /I`"$include`" " +
    "`"$root\src\BatchDispatcher.cpp`" `"$root\src\Dispatcher.cpp`" `"$root\src\Ed25519Dispatcher.cpp`" `"$root\src\Mode.cpp`" `"$root\src\precomp.cpp`" " +
    "`"$root\src\profanity.cpp`" `"$root\src\SpeedSample.cpp`" " +
    "/Fo$bin\ /Fe:`"$bin\vanity-gpu-helper.exe`" /link /LIBPATH:`"$bin`" OpenCL.lib Ws2_32.lib"

cmd.exe /d /s /c $command
if ($LASTEXITCODE -ne 0) {
    throw "GPU helper build failed with exit code $LASTEXITCODE."
}

Copy-Item "$root\kernels\keccak.cl" "$bin\keccak.cl" -Force
Copy-Item "$root\kernels\hashes.cl" "$bin\hashes.cl" -Force
Copy-Item "$root\kernels\encoding.cl" "$bin\encoding.cl" -Force
Copy-Item "$root\kernels\profanity.cl" "$bin\profanity.cl" -Force
Copy-Item "$root\kernels\ed25519_math.cl" "$bin\ed25519_math.cl" -Force
Copy-Item "$root\kernels\ed25519_precomp.bin" "$bin\ed25519_precomp.bin" -Force
Copy-Item "$root\kernels\ed25519_search.cl" "$bin\ed25519_search.cl" -Force
Write-Host "Built $bin\vanity-gpu-helper.exe"
