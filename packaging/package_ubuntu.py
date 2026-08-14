from __future__ import annotations

import hashlib
import os
import shutil
import sys
import tarfile
from pathlib import Path


VERSION = "v0.4.1"
ARCHIVE_NAME = f"VanityForge-{VERSION}-ubuntu-22.04-x64.tar.gz"
GPU_FILES = (
    "vanity-gpu-helper",
    "hashes.cl",
    "encoding.cl",
    "keccak.cl",
    "profanity.cl",
    "ed25519_math.cl",
    "ed25519_search.cl",
    "ed25519_precomp.bin",
)


def add_file(archive: tarfile.TarFile, path: Path, arcname: str, mode: int) -> None:
    info = archive.gettarinfo(str(path), arcname)
    info.mode = mode
    info.uid = 0
    info.gid = 0
    info.uname = "root"
    info.gname = "root"
    with path.open("rb") as source:
        archive.addfile(info, source)


def main() -> None:
    if len(sys.argv) != 3:
        raise SystemExit("usage: package_ubuntu.py <rust-binary> <gpu-helper-directory>")

    root = Path(__file__).resolve().parent.parent
    rust_binary = Path(sys.argv[1]).resolve()
    gpu_directory = Path(sys.argv[2]).resolve()
    dist = root / "dist"
    archive_path = dist / ARCHIVE_NAME
    standalone = dist / f"VanityForge-{VERSION}-ubuntu-22.04-x64"

    if not rust_binary.is_file():
        raise SystemExit(f"missing Rust binary: {rust_binary}")
    missing = [name for name in GPU_FILES if not (gpu_directory / name).is_file()]
    if missing:
        raise SystemExit(f"missing GPU runtime files: {', '.join(missing)}")

    dist.mkdir(parents=True, exist_ok=True)
    shutil.copy2(rust_binary, standalone)

    prefix = f"VanityForge-{VERSION}-ubuntu-22.04-x64"
    with tarfile.open(archive_path, "w:gz", compresslevel=9) as archive:
        add_file(archive, rust_binary, f"{prefix}/vanityforge", 0o755)
        add_file(
            archive,
            root / "packaging" / "README-Ubuntu.txt",
            f"{prefix}/README-Ubuntu.txt",
            0o644,
        )
        add_file(archive, root / "LICENSE", f"{prefix}/LICENSE.txt", 0o644)
        add_file(
            archive,
            root / "gpu-helper" / "LICENSE-profanity2.txt",
            f"{prefix}/gpu/LICENSE-profanity2.txt",
            0o644,
        )
        for name in GPU_FILES:
            mode = 0o755 if name == "vanity-gpu-helper" else 0o644
            add_file(archive, gpu_directory / name, f"{prefix}/gpu/{name}", mode)

    checksum_path = dist / "SHA256SUMS-Ubuntu.txt"
    lines = []
    for path in (standalone, archive_path):
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        lines.append(f"{digest}  {path.name}")
    checksum_path.write_text("\n".join(lines) + "\n", encoding="utf-8")

    if os.name != "nt":
        standalone.chmod(0o755)
    print(f"Packaged {archive_path}")


if __name__ == "__main__":
    main()
