#!/usr/bin/env python3
"""Cross-document Aevia code snippet and stdlib doctest runner.

Extracts fenced ``aevia`` code blocks from the language specification,
READMEs, ARCHITECTURE.md, and numerical guides, validates tagged blocks
(``aevia,run``, ``aevia,check``, ``aevia,compile_fail``) as well as
standalone ``module`` programs, and runs ``aevia test --doc`` on the
standard library.
"""

from __future__ import annotations

import argparse
import glob
import os
import re
import shutil
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

DOC_GLOBS = [
    "spec/*.md",
    "spec/en/*.md",
    "README.md",
    "README.zh-CN.md",
    "ARCHITECTURE.md",
    "ARCHITECTURE.zh-CN.md",
    "BAZEL.md",
    "BAZEL.zh-CN.md",
    "examples/*.md",
    "platform/*.md",
    "platform/docs/*.md",
    "editors/*.md",
    "editors/*/*.md",
]

PLAYGROUND_RS = ROOT / "platform" / "crates" / "aevia-registry-web" / "src" / "playground.rs"
HOME_RS = ROOT / "platform" / "crates" / "aevia-registry-web" / "src" / "home.rs"

STDLIB_DIR = ROOT / "crates" / "aevia-std" / "stdlib"

MODULE_START_RE = re.compile(
    r"^\s*(?:@private\s+|private\s+)?module\s+[A-Z][A-Za-z0-9_.]*"
)
ELLIPSIS_RE = re.compile(r"(?m)(?:^\s*\.\.\.\s*$|=\s*\.\.\.\s*$|…)")


@dataclass
class Snippet:
    file: Path
    line: int
    tag: str
    code: str

    @property
    def label(self) -> str:
        rel = self.file.relative_to(ROOT).as_posix()
        return f"{rel}:{self.line}"


def find_aevia_binary(explicit: str | None) -> Path:
    if explicit:
        p = Path(explicit)
        if not p.exists():
            raise FileNotFoundError(f"aevia binary not found: {p}")
        return p

    exe = "aevia.exe" if os.name == "nt" else "aevia"
    candidates = [
        ROOT / "target" / "debug" / exe,
        ROOT / "target" / "release" / exe,
    ]
    for c in candidates:
        if c.exists():
            return c

    which = shutil.which("aevia")
    if which:
        return Path(which)

    raise FileNotFoundError(
        "Could not locate `aevia` binary. Pass --aevia <path> or build it first."
    )


def collect_doc_files() -> list[Path]:
    seen: set[Path] = set()
    files: list[Path] = []
    for pattern in DOC_GLOBS:
        for match in sorted(glob.glob(str(ROOT / pattern))):
            p = Path(match).resolve()
            if p not in seen and p.is_file():
                seen.add(p)
                files.append(p)
    return files


def extract_snippets(path: Path) -> list[Snippet]:
    lines = path.read_text(encoding="utf-8").splitlines()
    snippets: list[Snippet] = []
    in_fence = False
    fence_char = ""
    fence_len = 0
    tag = ""
    start_line = 0
    buf: list[str] = []

    for idx, line in enumerate(lines, start=1):
        stripped = line.lstrip()
        if not in_fence:
            m = re.match(r"^(`{3,}|~{3,})(.*)$", stripped)
            if m:
                in_fence = True
                fence_char = m.group(1)[0]
                fence_len = len(m.group(1))
                tag = m.group(2).strip()
                start_line = idx
                buf = []
        else:
            if re.match(rf"^{re.escape(fence_char)}{{{fence_len},}}\s*$", stripped):
                in_fence = False
                if tag == "aevia" or tag.startswith("aevia,") or tag.startswith("aevia "):
                    snippets.append(
                        Snippet(
                            file=path,
                            line=start_line,
                            tag=tag,
                            code="\n".join(buf) + "\n",
                        )
                    )
            else:
                buf.append(line)
    return snippets


def extract_embedded_web_snippets() -> list[Snippet]:
    snippets: list[Snippet] = []
    if PLAYGROUND_RS.is_file():
        text = PLAYGROUND_RS.read_text(encoding="utf-8")
        for m in re.finditer(r'id:\s*"([^"]+)"[\s\S]*?code:\s*r#"(.*?)"#', text, flags=re.DOTALL):
            line = text[: m.start()].count("\n") + 1
            code = m.group(2).lstrip("\n")
            snippets.append(Snippet(file=PLAYGROUND_RS, line=line, tag=f"aevia,run ({m.group(1)})", code=code))
            if '\ntest "' in code or code.startswith('test "'):
                snippets.append(Snippet(file=PLAYGROUND_RS, line=line, tag=f"aevia,test ({m.group(1)})", code=code))
    if HOME_RS.is_file():
        text = HOME_RS.read_text(encoding="utf-8")
        m = re.search(r'const SNIPPET:\s*&str\s*=\s*"((?:[^"\\]|\\.)*)";', text)
        if m:
            line = text[: m.start()].count("\n") + 1
            code = bytes(m.group(1), "utf-8").decode("unicode_escape")
            snippets.append(Snippet(file=HOME_RS, line=line, tag="aevia,run (hero)", code=code))
    return snippets


def classify_snippet(snippet: Snippet) -> tuple[str, str | None]:
    """Return (mode, expected_error_code) where mode is check|run|test|compile_fail|skip."""
    parts = [p.strip() for p in re.split(r"[,\s]+", snippet.tag) if p.strip()]
    modifiers = parts[1:]

    if any(m in ("ignore", "skip", "no_run", "illustrative") for m in modifiers):
        return ("skip", None)
    if "compile_fail" in modifiers:
        idx = modifiers.index("compile_fail")
        expected = modifiers[idx + 1] if idx + 1 < len(modifiers) else None
        return ("compile_fail", expected)
    if "test" in modifiers:
        return ("test", None)
    if "run" in modifiers:
        return ("run", None)
    if "check" in modifiers:
        return ("check", None)

    # Plain `aevia` block: validate complete standalone `module` programs unless
    # they are illustrative fragments (contain `...` / `…`).
    if MODULE_START_RE.match(snippet.code) and not ELLIPSIS_RE.search(snippet.code):
        return ("check", None)

    return ("skip", None)


def run_aevia_on_snippet(
    aevia_bin: Path, snippet: Snippet, mode: str, expected_err: str | None, tmpdir: Path
) -> tuple[bool, str]:
    subcmd = "test" if mode == "test" else ("run" if mode == "run" else "check")
    tmp_file = tmpdir / "snippet.aev"
    tmp_file.write_text(snippet.code, encoding="utf-8")

    proc = subprocess.run(
        [str(aevia_bin), subcmd, "--no-cache", str(tmp_file)],
        cwd=str(ROOT),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=30,
    )
    combined = (proc.stdout + "\n" + proc.stderr).strip()

    if mode == "compile_fail":
        if proc.returncode == 0:
            return (False, f"expected compile failure, but `{subcmd}` succeeded")
        if expected_err and expected_err not in combined:
            return (False, f"expected error `{expected_err}`, got:\n{combined}")
        return (True, "ok (compile_fail)")

    if proc.returncode != 0:
        return (False, f"`aevia {subcmd}` exited {proc.returncode}:\n{combined}")
    return (True, f"ok ({subcmd})")


def run_stdlib_doctests(aevia_bin: Path, verbose: bool) -> tuple[bool, str]:
    if not STDLIB_DIR.exists():
        return (False, f"stdlib directory not found: {STDLIB_DIR}")

    proc = subprocess.run(
        [str(aevia_bin), "test", "--doc", "--no-cache", str(STDLIB_DIR)],
        cwd=str(ROOT),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=120,
    )
    combined = (proc.stdout + "\n" + proc.stderr).strip()
    if verbose and combined:
        print(combined)
    if proc.returncode != 0:
        if "no fenced `aevia` code blocks found" in combined:
            return (True, "0 doctests found in stdlib")
        return (False, f"`aevia test --doc` exited {proc.returncode}:\n{combined}")
    return (True, combined or "ok")


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Validate Aevia code snippets across documentation and stdlib doctests."
    )
    parser.add_argument(
        "--aevia",
        help="Path to the `aevia` CLI binary (auto-detected if omitted).",
    )
    parser.add_argument(
        "--verbose",
        "-v",
        action="store_true",
        help="Print each checked snippet and stdlib doctest output.",
    )
    parser.add_argument(
        "--skip-doctests",
        action="store_true",
        help="Skip running `aevia test --doc` on the standard library.",
    )
    args = parser.parse_args()

    try:
        aevia_bin = find_aevia_binary(args.aevia)
    except FileNotFoundError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2

    files = collect_doc_files()
    all_snippets: list[Snippet] = []
    for f in files:
        all_snippets.extend(extract_snippets(f))
    all_snippets.extend(extract_embedded_web_snippets())

    checked = 0
    skipped = 0
    failures: list[tuple[str, str]] = []

    with tempfile.TemporaryDirectory(prefix="aevia-doc-snippets-") as tmp:
        tmpdir = Path(tmp)
        for snip in all_snippets:
            mode, expected_err = classify_snippet(snip)
            if mode == "skip":
                skipped += 1
                continue
            checked += 1
            ok, msg = run_aevia_on_snippet(aevia_bin, snip, mode, expected_err, tmpdir)
            if args.verbose:
                status = "PASS" if ok else "FAIL"
                print(f"[{status}] {snip.label} ({snip.tag}) -> {msg.splitlines()[0]}")
            if not ok:
                failures.append((snip.label, msg))

    print(
        f"Doc snippets: {checked} checked, {skipped} illustrative/skipped, "
        f"{len(failures)} failed (across {len(files)} files)."
    )

    if not args.skip_doctests:
        ok, msg = run_stdlib_doctests(aevia_bin, args.verbose)
        if not ok:
            failures.append(("stdlib --doc", msg))
        else:
            summary_line = msg.splitlines()[-1] if msg else "ok"
            print(f"Stdlib doctests: PASS ({summary_line})")

    if failures:
        print("\nFailures:", file=sys.stderr)
        for label, msg in failures:
            print(f"--- {label} ---\n{msg}", file=sys.stderr)
        return 1

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
