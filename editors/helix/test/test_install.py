#!/usr/bin/env python3
"""Cross-platform test for the Helix Aevia installer."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest


HELIX_DIR = Path(__file__).resolve().parent.parent
INSTALL_PS1 = HELIX_DIR / "scripts" / "install.ps1"
INSTALL_SH = HELIX_DIR / "scripts" / "install.sh"


class HelixInstallTests(unittest.TestCase):
    def _run_installer(self, config_dir: Path, env: dict[str, str], *, build: bool) -> None:
        if os.name == "nt":
            shell = shutil.which("pwsh") or shutil.which("powershell")
            self.assertIsNotNone(shell, "pwsh or powershell is required on Windows")
            cmd = [shell, "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(INSTALL_PS1),
                   "-ConfigDir", str(config_dir)]
            if build:
                cmd.append("-Build")
        else:
            cmd = ["sh", str(INSTALL_SH)]
            if build:
                cmd.append("--build")
        result = subprocess.run(cmd, cwd=config_dir.parent, env=env, capture_output=True, text=True)
        if result.returncode != 0:
            self.fail(f"Installer failed ({result.returncode}):\n{result.stdout}\n{result.stderr}")

    def test_install_preserves_grammar_selection_and_is_idempotent(self) -> None:
        with TemporaryDirectory(prefix="aevia-helix-test-") as tmp:
            root = Path(tmp)
            config_base = root / "with spaces"
            config_dir = config_base / "helix"
            cache_dir = root / "cache"
            config_dir.mkdir(parents=True)
            (root / ".helix").mkdir()

            selection = 'use-grammars = { only = ["rust"] }'
            languages_toml = config_dir / "languages.toml"
            languages_toml.write_text(selection + "\n", encoding="utf-8")

            env = os.environ.copy()
            env.pop("CARGO_MANIFEST_DIR", None)
            env.pop("HELIX_RUNTIME", None)
            if os.name == "nt":
                env["APPDATA"] = str(config_base)
                env["LOCALAPPDATA"] = str(cache_dir)
            else:
                env["XDG_CONFIG_HOME"] = str(config_base)
                env["XDG_CACHE_HOME"] = str(cache_dir)

            has_hx = shutil.which("hx") is not None
            self._run_installer(config_dir, env, build=has_hx)

            installed_text = languages_toml.read_text(encoding="utf-8")
            self.assertEqual(installed_text.splitlines()[0], selection)
            self.assertIn("# --- aevia (managed by editors/helix/scripts/install", installed_text)

            queries_dir = config_dir / "runtime" / "queries" / "aevia"
            expected_queries = sorted(p.name for p in (HELIX_DIR / "runtime" / "queries" / "aevia").glob("*.scm"))
            self.assertTrue(expected_queries)
            for name in expected_queries:
                self.assertTrue((queries_dir / name).is_file(), f"missing query file {name}")

            if has_hx:
                parser_name = "aevia.dll" if os.name == "nt" else "aevia.so"
                parser_path = config_dir / "runtime" / "grammars" / parser_name
                self.assertTrue(parser_path.is_file() and parser_path.stat().st_size > 0)

            self._run_installer(config_dir, env, build=has_hx)
            self.assertEqual(languages_toml.read_text(encoding="utf-8"), installed_text)

            if has_hx:
                health = subprocess.run(["hx", "--health", "aevia"], env=env, capture_output=True, text=True, check=True)
                for component in ("Tree-sitter parser", "Highlight queries", "Textobject queries"):
                    self.assertRegex(health.stdout, rf"(?m)^{component}: .*✓")


if __name__ == "__main__":
    unittest.main()
