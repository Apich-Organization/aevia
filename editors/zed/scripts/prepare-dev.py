#!/usr/bin/env python3
"""Stages a development Zed extension with a checkout-local tree-sitter grammar."""

from pathlib import Path
import re
import shutil
import subprocess
import tempfile


def _copy_entry(src: Path, dst_dir: Path) -> None:
    target = dst_dir / src.name
    if src.is_dir():
        shutil.copytree(src, target)
    else:
        shutil.copy2(src, target)


def _git(grammar_dir: Path, *args: str) -> str:
    result = subprocess.run(
        ["git", "-C", str(grammar_dir), *args],
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise RuntimeError(
            f"git failed while staging the grammar (exit {result.returncode}): {result.stderr.strip()}"
        )
    return result.stdout


def main() -> None:
    here = Path(__file__).resolve().parent.parent
    grammar_src = (here.parent / "tree-sitter-aevia").resolve()
    work = Path(tempfile.mkdtemp(prefix="aevia-zed-"))
    grammar = work / "grammar"
    extension = work / "extension"

    (grammar / "src").mkdir(parents=True, exist_ok=True)
    extension.mkdir(parents=True, exist_ok=True)

    for item in ("grammar.js", "package.json", "tree-sitter.json", "queries"):
        _copy_entry(grammar_src / item, grammar)
    for item in ("grammar.json", "node-types.json", "parser.c", "scanner.c", "tree_sitter"):
        _copy_entry(grammar_src / "src" / item, grammar / "src")
    for item in ("Cargo.toml", "extension.toml", "src", "languages", "debug_adapter_schemas"):
        _copy_entry(here / item, extension)

    _git(grammar, "init", "-q")
    _git(grammar, "add", "-A")
    _git(grammar, "-c", "user.name=Aevia", "-c", "user.email=dev@localhost",
         "commit", "--no-gpg-sign", "-q", "-m", "grammar")
    rev = _git(grammar, "rev-parse", "HEAD").strip()
    url = grammar.as_uri()

    toml_path = extension / "extension.toml"
    text = toml_path.read_text(encoding="utf-8")
    replacement = f'[grammars.aevia]\nrepository = "{url}"\nrev = "{rev}"\n'
    text = re.sub(r"(?ms)^\[grammars\.aevia\].*?(?=^\[|\Z)", replacement, text)
    toml_path.write_text(text, encoding="utf-8")
    print(f"In Zed, choose 'zed: install dev extension' and select {extension}")


if __name__ == "__main__":
    main()
