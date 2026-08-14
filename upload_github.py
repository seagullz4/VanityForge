#!/usr/bin/env python3
"""Safely mirror VanityForge source files to the configured GitHub repository."""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime
from pathlib import Path, PurePosixPath


REMOTE_URL = "https://github.com/seagullz4/VanityForge.git"
REMOTE_BRANCH = "main"
MAX_FILE_SIZE = 95 * 1024 * 1024

EXCLUDED_DIRECTORY_NAMES = {
    ".git",
    ".codegraph",
    ".idea",
    ".vscode",
    ".vs",
    ".codex",
    ".cache",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    ".venv",
    "__pycache__",
    "build",
    "dist",
    "generated-wallets",
    "node_modules",
    "out",
    "target",
    "temp",
    "tmp",
    "venv",
}

EXCLUDED_RELATIVE_DIRECTORIES = {
    "gpu-helper/bin",
}

EXCLUDED_FILE_NAMES = {
    ".ds_store",
    ".env",
    "thumbs.db",
}

EXCLUDED_SUFFIXES = {
    ".7z",
    ".bak",
    ".class",
    ".dll",
    ".dylib",
    ".exe",
    ".exp",
    ".gz",
    ".ilk",
    ".key",
    ".lib",
    ".log",
    ".o",
    ".obj",
    ".pdb",
    ".pem",
    ".pyc",
    ".pyo",
    ".rar",
    ".so",
    ".suo",
    ".swp",
    ".swo",
    ".tar",
    ".temp",
    ".tmp",
    ".user",
    ".zip",
}

ALLOWED_BINARY_FILES = {
    "assets/vanityforge.png",
    "gpu-helper/kernels/ed25519_precomp.bin",
}


class UploadError(RuntimeError):
    pass


def run(
    args: list[str],
    *,
    cwd: Path | None = None,
    capture: bool = False,
    check: bool = True,
) -> subprocess.CompletedProcess[str]:
    command = [str(part) for part in args]
    print(f"> {subprocess.list2cmdline(command)}")
    result = subprocess.run(
        command,
        cwd=cwd,
        text=True,
        encoding="utf-8",
        errors="replace",
        capture_output=capture,
        check=False,
    )
    if capture and result.stdout:
        print(result.stdout.rstrip())
    if capture and result.stderr:
        print(result.stderr.rstrip(), file=sys.stderr)
    if check and result.returncode != 0:
        raise UploadError(
            f"?????????? {result.returncode}??{subprocess.list2cmdline(command)}"
        )
    return result


def relative_posix(path: Path, root: Path) -> str:
    return path.relative_to(root).as_posix()


def is_excluded(relative_path: str, *, is_directory: bool) -> bool:
    normalized = PurePosixPath(relative_path).as_posix().strip("/")
    if not normalized:
        return False

    parts = PurePosixPath(normalized).parts
    lower_parts = tuple(part.lower() for part in parts)
    if any(part in EXCLUDED_DIRECTORY_NAMES for part in lower_parts[:-1]):
        return True
    if is_directory and lower_parts[-1] in EXCLUDED_DIRECTORY_NAMES:
        return True

    lower_path = normalized.lower()
    if any(
        lower_path == directory or lower_path.startswith(f"{directory}/")
        for directory in EXCLUDED_RELATIVE_DIRECTORIES
    ):
        return True

    if is_directory:
        return False

    name = lower_parts[-1]
    if name in EXCLUDED_FILE_NAMES or name.startswith("cache-opencl."):
        return True
    if name.startswith(".env.") or name.startswith("credentials"):
        return True

    if lower_path in ALLOWED_BINARY_FILES:
        return False
    return PurePosixPath(name).suffix.lower() in EXCLUDED_SUFFIXES or name.endswith(".bin")


def iter_upload_files(source_root: Path) -> list[Path]:
    files: list[Path] = []
    for current_root, directory_names, file_names in os.walk(source_root):
        current = Path(current_root)
        kept_directories: list[str] = []
        for directory_name in directory_names:
            candidate = current / directory_name
            relative = relative_posix(candidate, source_root)
            if not is_excluded(relative, is_directory=True) and not candidate.is_symlink():
                kept_directories.append(directory_name)
        directory_names[:] = kept_directories

        for file_name in file_names:
            candidate = current / file_name
            relative = relative_posix(candidate, source_root)
            if candidate.is_symlink() or is_excluded(relative, is_directory=False):
                continue
            files.append(candidate)
    return sorted(files, key=lambda path: relative_posix(path, source_root).lower())


def clear_remote_worktree(clone_root: Path) -> None:
    for child in clone_root.iterdir():
        if child.name in {".git", ".github"}:
            continue
        if child.is_dir() and not child.is_symlink():
            shutil.rmtree(child)
        else:
            child.unlink()


def copy_project(source_root: Path, clone_root: Path) -> tuple[int, int]:
    files = iter_upload_files(source_root)
    total_bytes = 0
    for source in files:
        relative = source.relative_to(source_root)
        destination = clone_root / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, destination)
        total_bytes += source.stat().st_size
    return len(files), total_bytes


def git_output(clone_root: Path, *args: str, check: bool = True) -> str:
    result = run(["git", *args], cwd=clone_root, capture=True, check=check)
    return result.stdout.strip()


def staged_paths(clone_root: Path) -> list[str]:
    result = subprocess.run(
        ["git", "diff", "--cached", "--name-only", "-z"],
        cwd=clone_root,
        capture_output=True,
        check=False,
    )
    if result.returncode != 0:
        raise UploadError("???? Git ??????")
    return [
        item.decode("utf-8", errors="replace")
        for item in result.stdout.split(b"\x00")
        if item
    ]


def audit_staged_files(clone_root: Path) -> list[str]:
    paths = staged_paths(clone_root)
    rejected: list[str] = []
    for relative in paths:
        candidate = clone_root / Path(relative)
        if not candidate.exists():
            continue
        if is_excluded(PurePosixPath(relative).as_posix(), is_directory=False):
            rejected.append(f"????????{relative}")
            continue
        size = candidate.stat().st_size
        if size > MAX_FILE_SIZE:
            rejected.append(f"???? 95 MiB?{relative} ({size} bytes)")

    if rejected:
        run(["git", "reset"], cwd=clone_root, capture=True, check=False)
        raise UploadError("???????????\n" + "\n".join(rejected))
    return paths


def ensure_git_identity(
    clone_root: Path,
    configured_name: str | None,
    configured_email: str | None,
    assume_yes: bool = False,
) -> None:
    name = (
        configured_name
        or git_output(clone_root, "config", "user.name", check=False)
        or os.environ.get("GIT_AUTHOR_NAME")
        or os.environ.get("GIT_COMMITTER_NAME")
        or "seagullz4"
    )
    email = (
        configured_email
        or git_output(clone_root, "config", "user.email", check=False)
        or os.environ.get("GIT_AUTHOR_EMAIL")
        or os.environ.get("GIT_COMMITTER_EMAIL")
        or "seagullz4@users.noreply.github.com"
    )
    if not name:
        name = "seagullz4"
    if not email:
        email = "seagullz4@users.noreply.github.com"

    run(["git", "config", "user.name", name], cwd=clone_root)
    run(["git", "config", "user.email", email], cwd=clone_root)


def confirm_push(change_summary: str, assume_yes: bool) -> bool:
    print("\n?????????")
    print(change_summary or "?????")
    if assume_yes:
        return True
    if not sys.stdin.isatty():
        raise UploadError("???????? --yes???? --dry-run?")
    answer = input(f"\n???????? {REMOTE_URL} ? {REMOTE_BRANCH}?[Y/n]?")
    return answer.strip().lower() in {"", "y", "yes"}


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="???? VanityForge ??? GitHub???????????????"
    )
    parser.add_argument("--message", help="??? Git ????")
    parser.add_argument("--git-name", help="???????? Git ???")
    parser.add_argument("--git-email", help="???????? Git ??")
    parser.add_argument("--noreply", action="store_true", help="?? GitHub ?????? (seagullz4@users.noreply.github.com)")
    parser.add_argument("--yes", action="store_true", help="???????????")
    parser.add_argument("--dry-run", action="store_true", help="???????????????")
    parser.add_argument("--keep-temp", action="store_true", help="????????????")
    return parser.parse_args()


def upload(options: argparse.Namespace) -> None:
    source_root = Path(__file__).resolve().parent
    if shutil.which("git") is None:
        raise UploadError("??? git????? Git for Windows?")
    if not (source_root / "Cargo.toml").is_file():
        raise UploadError(f"?????? VanityForge ??????{source_root}")

    temp_root = Path(tempfile.mkdtemp(prefix="vanityforge-github-upload-"))
    clone_root = temp_root / "VanityForge"
    succeeded = False
    try:
        print(f"?????{source_root}")
        print(f"?????{clone_root}")
        clone_result = run(
            [
                "git",
                "clone",
                "--origin",
                "origin",
                "--branch",
                REMOTE_BRANCH,
                REMOTE_URL,
                str(clone_root),
            ],
            check=False,
        )
        if clone_result.returncode != 0:
            raise UploadError(
                "??????? GitHub ????????????????????"
                "??????????????????"
            )
        run(["git", "config", "core.autocrlf", "false"], cwd=clone_root)
        run(["git", "config", "core.quotepath", "false"], cwd=clone_root)

        clear_remote_worktree(clone_root)
        file_count, total_bytes = copy_project(source_root, clone_root)
        print(f"??? {file_count} ????? {total_bytes / 1024 / 1024:.2f} MiB?")

        run(["git", "add", "--all"], cwd=clone_root)
        paths = audit_staged_files(clone_root)
        summary = git_output(clone_root, "status", "--short")

        if not paths:
            print("????????????????????")
            succeeded = True
            return
        if options.dry_run:
            print("\nDry-run ??????????????")
            print(summary)
            print("\n??????????? GitHub?")
            succeeded = True
            return
        if not confirm_push(summary, options.yes):
            print("?????????????")
            succeeded = True
            return

        git_email = "seagullz4@users.noreply.github.com" if (options.noreply or not options.git_email) else options.git_email
        ensure_git_identity(clone_root, options.git_name, git_email, options.yes)
        message = options.message or datetime.now().astimezone().strftime(
            "Update VanityForge source %Y-%m-%d %H:%M:%S %z"
        )
        run(["git", "commit", "-m", message], cwd=clone_root)
        push_res = run(["git", "push", "origin", f"HEAD:{REMOTE_BRANCH}"], cwd=clone_root, check=False)
        if push_res.returncode != 0:
            err_text = f"{push_res.stdout}\n{push_res.stderr}"
            if "GH007" in err_text or "private email address" in err_text:
                raise UploadError(
                    "GitHub ????? (GH007: ?????????)?\n"
                    "?????????????? GitHub ???????\n\n"
                    "????? (??)??? GitHub ?????????????\n"
                    "  python .\\upload_github.py --yes --noreply\n\n"
                    "??????? GitHub ??? (https://github.com/settings/emails) ?????\n"
                    "  'Block command line pushes that expose my email'"
                )
            # Try force push if non-fast-forward
            if "fetch first" in err_text or "non-fast-forward" in err_text or "rejected" in err_text:
                print("> ?????????????? (force-with-lease)...")
                push_res = run(["git", "push", "--force-with-lease", "origin", f"HEAD:{REMOTE_BRANCH}"], cwd=clone_root, check=False)
            if push_res.returncode != 0:
                raise UploadError(f"???????? {push_res.returncode}??git push origin HEAD:{REMOTE_BRANCH}")
        commit = git_output(clone_root, "rev-parse", "--short", "HEAD")
        print(f"\n?????{REMOTE_URL.removesuffix('.git')} (commit {commit})")
        succeeded = True
    finally:
        if options.keep_temp:
            print(f"????????{temp_root}")
        else:
            shutil.rmtree(temp_root, ignore_errors=True)
        if not succeeded:
            print("??????????????????", file=sys.stderr)


def main() -> int:
    try:
        upload(parse_args())
        return 0
    except KeyboardInterrupt:
        print("\n????", file=sys.stderr)
        return 130
    except (OSError, UploadError) as error:
        print(f"???{error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
