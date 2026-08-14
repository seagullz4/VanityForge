$ErrorActionPreference = "Stop"

$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$dist = Join-Path $root "dist"
$staging = Join-Path $dist "portable"
$gpu = Join-Path $staging "gpu"
$version = "v0.4.1"
$productName = -join ([char[]](0x9753, 0x5740, 0x5DE5, 0x574A))
$guideName = "README-$(-join ([char[]](0x4F7F, 0x7528, 0x8BF4, 0x660E))).txt"
$artifactBase = "$productName-VanityForge-$version-windows-x64"
$exeName = "$artifactBase.exe"
$targetRoot = if ([string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
    Join-Path $root "target"
} else {
    [System.IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)
}

if (Test-Path $dist) {
    Remove-Item -LiteralPath $dist -Recurse -Force
}
New-Item -ItemType Directory -Force $gpu | Out-Null

Copy-Item (Join-Path $targetRoot "release\vanityforge.exe") (Join-Path $staging $exeName)
Copy-Item (Join-Path $root "packaging\$guideName") (Join-Path $staging $guideName)
Copy-Item (Join-Path $root "LICENSE") (Join-Path $staging "LICENSE.txt")

$gpuFiles = @(
    "vanity-gpu-helper.exe",
    "hashes.cl",
    "encoding.cl",
    "keccak.cl",
    "profanity.cl",
    "ed25519_math.cl",
    "ed25519_search.cl",
    "ed25519_precomp.bin"
)
foreach ($file in $gpuFiles) {
    Copy-Item (Join-Path $root "gpu-helper\bin\$file") (Join-Path $gpu $file)
}
Copy-Item (Join-Path $root "gpu-helper\LICENSE-profanity2.txt") (Join-Path $gpu "LICENSE-profanity2.txt")

Copy-Item (Join-Path $staging $exeName) (Join-Path $dist $exeName)
Copy-Item (Join-Path $staging $guideName) (Join-Path $dist $guideName)
Copy-Item (Join-Path $staging "LICENSE.txt") (Join-Path $dist "LICENSE.txt")
Copy-Item $gpu (Join-Path $dist "gpu") -Recurse

$portableZip = Join-Path $dist "$artifactBase-portable.zip"
Compress-Archive -Path (Join-Path $staging "*") -DestinationPath $portableZip -CompressionLevel Optimal

$sourceStage = Join-Path $dist "source"
New-Item -ItemType Directory -Force $sourceStage | Out-Null
$sourceItems = @("src", "assets", "gpu-helper", "packaging", "Cargo.toml", "Cargo.lock", "README.md", "DEVELOPMENT.md", "LICENSE", ".gitignore", ".gitattributes", "upload_github.py")
foreach ($item in $sourceItems) {
    $source = Join-Path $root $item
    if ((Get-Item $source).PSIsContainer) {
        Copy-Item $source (Join-Path $sourceStage $item) -Recurse
    } else {
        Copy-Item $source (Join-Path $sourceStage $item)
    }
}

$sourceGpuBin = Join-Path $sourceStage "gpu-helper\bin"
if (Test-Path $sourceGpuBin) {
    Remove-Item -LiteralPath $sourceGpuBin -Recurse -Force
}
$sourceHeaders = Join-Path $sourceStage "gpu-helper\third_party\OpenCL-Headers"
Get-ChildItem -LiteralPath $sourceHeaders -Force | Where-Object {
    $_.Name -notin @("CL", "LICENSE", "README.md")
} | Remove-Item -Recurse -Force

$sourceZip = Join-Path $dist "$productName-VanityForge-$version-source.zip"
Compress-Archive -Path (Join-Path $sourceStage "*") -DestinationPath $sourceZip -CompressionLevel Optimal

Remove-Item -LiteralPath $staging -Recurse -Force
Remove-Item -LiteralPath $sourceStage -Recurse -Force

$checksumFiles = Get-ChildItem -LiteralPath $dist -File | Sort-Object Name
$checksumLines = foreach ($file in $checksumFiles) {
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $file.FullName).Hash.ToLowerInvariant()
    "$hash  $($file.Name)"
}
$checksumLines | Set-Content -LiteralPath (Join-Path $dist "SHA256SUMS.txt") -Encoding UTF8

Write-Host "Packaged VanityForge $version in $dist"
