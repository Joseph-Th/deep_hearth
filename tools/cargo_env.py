"""Shared environment for repository-owned local Rust verification."""

from __future__ import annotations

import json
import os
from collections.abc import Mapping
from pathlib import Path
import subprocess


MANAGED_CHECKOUT = Path("F:/DEV/deep_hearth")
MANAGED_TARGET = Path("H:/ManagedDevCache/entries/deep_hearth/cargo-target")


def _volume_id() -> str:
    import ctypes

    buffer = ctypes.create_unicode_buffer(1024)
    if not ctypes.windll.kernel32.GetVolumeNameForVolumeMountPointW(
        str(Path("H:/")), buffer, len(buffer)
    ):
        raise OSError("cannot identify the H: Dev Drive")
    return buffer.value


def require_managed_cargo_target(root: Path, environment: Mapping[str, str]) -> None:
    """Verify the protected cache and Cargo's final and intermediate paths on this host."""
    if os.name != "nt" or root.resolve() != MANAGED_CHECKOUT:
        return
    expected = MANAGED_TARGET
    entry = expected.parent
    cache_root = entry.parent.parent
    if (not expected.is_dir() or not (entry / "PROTECTED.txt").is_file()
            or (entry / "last-use.txt").exists()
            or any(path.is_junction() or path.is_symlink() for path in
                   (cache_root, cache_root / "entries", entry, expected))):
        raise OSError("Protected Deep Hearth Dev Drive cache unavailable or unsafe; do not build elsewhere.")
    try:
        journal = json.loads((root.parent / "pc_optimize/backup/dev-drive-state.json").read_text(encoding="utf-8-sig"))
        owner = (cache_root / "owner.txt").read_text(encoding="utf-8-sig").strip()
        if (journal.get("Stage") != "ready" or owner.casefold() != journal["DevVolumeId"].casefold()
                or _volume_id().casefold() != owner.casefold()):
            raise OSError("H: is not the original managed Dev Drive; do not build elsewhere.")
        metadata = subprocess.run(
            ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"],
            cwd=root, env=environment, text=True, capture_output=True, check=False,
        )
        if metadata.returncode:
            raise OSError(f"Cannot verify Cargo destination: {metadata.stderr.strip()}")
        paths = json.loads(metadata.stdout)
        for field in ("target_directory", "build_directory"):
            actual = Path(paths[field])
            if actual != expected:
                raise OSError(f"Wrong Cargo {field}: {actual}; expected {expected}. Remove the override.")
    except (ValueError, KeyError, TypeError) as error:
        raise OSError(f"Cannot verify managed Cargo destination: {error}") from error


def local_cargo_environment(
    base: Mapping[str, str] | None = None,
) -> dict[str, str]:
    """Normalize ambient overrides so every local lane reuses one Cargo artifact shape."""

    environment = dict(os.environ if base is None else base)
    environment["CARGO_TERM_COLOR"] = "never"
    for key in (
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "CARGO_INCREMENTAL",
        "CARGO_BUILD_INCREMENTAL",
        "CARGO_BUILD_RUSTFLAGS",
        "CARGO_BUILD_TARGET",
        "CARGO_BUILD_JOBS",
    ):
        environment.pop(key, None)
    for key in tuple(environment):
        if key.startswith("CARGO_PROFILE_") or (
            key.startswith("CARGO_TARGET_") and key.endswith("_RUSTFLAGS")
        ):
            environment.pop(key)
    return environment
