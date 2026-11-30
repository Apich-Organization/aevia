#!/usr/bin/env python3
"""Check the Aevia source tests, runnable examples, and documentation snippets."""

import argparse
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("aevia", type=Path)
    args = parser.parse_args()
    cli = args.aevia.resolve(strict=True)
    failures = []

    def run(command, *, cwd):
        print("+", *command, flush=True)
        if subprocess.run(command, cwd=cwd).returncode:
            failures.append(" ".join(map(str, command)))

    root = Path.cwd()
    suites = sorted(Path("tests").rglob("*.aev"))
    if not suites:
        raise SystemExit("No Aevia source tests found")
    for source in suites:
        # The 200,000-iteration tail loop requires the IR evaluator.
        backends = ("ir",) if source.name == "jit_native.aev" else ("ast", "ir")
        for backend in backends:
            run([cli, "--caps=", "--jobs", "1", "--backend", backend, "test", "--no-cache", source], cwd=root)

    with tempfile.TemporaryDirectory(prefix="aevia-ci-examples-") as directory:
        scratch = Path(directory)
        shutil.copytree("examples", scratch / "examples")
        for source in sorted((scratch / "examples").rglob("*.aev")):
            contents = source.read_text(encoding="utf-8")
            relative = source.relative_to(scratch)
            if re.search(r"^\s*test\s+\"", contents, re.MULTILINE):
                run([cli, "--caps=", "--jobs", "1", "test", "--no-cache", relative], cwd=scratch)
            if re.search(r"^\s*(?:pub\s+)?fn\s+main\s*\(", contents, re.MULTILINE):
                # Plot and data examples need local file I/O.
                run([cli, "--caps=fs", "--jobs", "1", "run", "--no-cache", relative], cwd=scratch)
            else:
                run([cli, "check", "--no-cache", relative], cwd=scratch)

    run([sys.executable, "tools/check_doc_snippets.py", "--aevia", cli], cwd=root)
    if failures:
        raise SystemExit("Failed checks:\n  " + "\n  ".join(failures))


if __name__ == "__main__":
    main()
