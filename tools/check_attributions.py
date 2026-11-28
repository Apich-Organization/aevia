#!/usr/bin/env python3
"""Verify that ATTRIBUTIONS.md and platform/ATTRIBUTIONS.md are up to date with cargo-about."""

from __future__ import annotations

import pathlib
import subprocess
import sys
import tempfile


def normalize(text: str) -> str:
    return text.replace("\r\n", "\n")


def check_workspace(
    workdir: pathlib.Path,
    config: pathlib.Path,
    template: pathlib.Path,
    target: pathlib.Path,
    regen_cmd: str,
) -> bool:
    if not target.is_file():
        print(
            f"ERROR: {target} is missing.\n"
            f"Regenerate it with:\n  {regen_cmd}",
            file=sys.stderr,
        )
        return False

    with tempfile.TemporaryDirectory() as tmpdir:
        out_path = pathlib.Path(tmpdir) / "ATTRIBUTIONS.md"
        cmd = [
            "cargo",
            "about",
            "generate",
            "--frozen",
            "--config",
            str(config),
            str(template),
            "-o",
            str(out_path),
        ]
        result = subprocess.run(cmd, cwd=workdir, check=False)
        if result.returncode != 0:
            print(
                f"ERROR: cargo-about failed in {workdir} with exit code {result.returncode}",
                file=sys.stderr,
            )
            return False

        generated = normalize(out_path.read_text(encoding="utf-8"))

    if not generated.strip():
        print(f"ERROR: cargo-about produced empty output for {target}.", file=sys.stderr)
        return False

    existing = normalize(target.read_text(encoding="utf-8"))
    if generated != existing:
        print(
            f"ERROR: {target} is stale and does not match cargo-about output.\n"
            f"Regenerate it with:\n  {regen_cmd}",
            file=sys.stderr,
        )
        return False

    print(f"OK: {target} is up to date ({len(generated.splitlines())} lines).")
    return True


def main() -> int:
    repo_root = pathlib.Path(__file__).resolve().parent.parent
    template = repo_root / "about.hbs"

    checks = [
        (
            repo_root,
            repo_root / "about.toml",
            template,
            repo_root / "ATTRIBUTIONS.md",
            "cargo about generate --config about.toml about.hbs -o ATTRIBUTIONS.md",
        ),
        (
            repo_root / "platform",
            repo_root / "platform" / "about.toml",
            template,
            repo_root / "platform" / "ATTRIBUTIONS.md",
            "(cd platform && cargo about generate --config about.toml ../about.hbs -o ATTRIBUTIONS.md)",
        ),
    ]

    ok = True
    for workdir, config, tmpl, target, regen_cmd in checks:
        if not check_workspace(workdir, config, tmpl, target, regen_cmd):
            ok = False

    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
