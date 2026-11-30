#!/usr/bin/env python3
"""Check the cross-platform developer stack with isolated container and Bazel fixtures."""

import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest


SCRIPTS_DIR = Path(__file__).resolve().parent
DEV_SH = SCRIPTS_DIR / "dev.sh"
DEV_PS1 = SCRIPTS_DIR / "dev.ps1"
STACK_PY = SCRIPTS_DIR / "dev_stack.py"

TOOLS = r"""
import json
import os
from pathlib import Path
import subprocess
import sys

tool = Path(sys.argv[1]).name
args = sys.argv[2:]
state_path = Path(os.environ["DEV_FIXTURE_STATE"])
state = state_path.read_text(encoding="utf-8").strip()
with open(os.environ["DEV_FIXTURE_TRACE"], "a", encoding="utf-8") as trace:
    trace.write(json.dumps([tool, *args]) + "\n")

if tool == "bazel":
    assert args[:3] == ["run", "//:platform_dev", "--"], args
    root = Path.cwd()
    assert root == Path(os.environ["DEV_FIXTURE_ROOT"]), (root, os.environ["DEV_FIXTURE_ROOT"])
    platform = root / "platform"
    env = os.environ | {"AEVIA_DEV_PLATFORM": str(platform)}
    extras = [str(Path(sys.argv[1]).with_name("aevia-registry" + (".cmd" if os.name == "nt" else "")))] if args[3:] == ["run"] else []
    script = str(platform / "scripts" / "dev_stack.py")
    raise SystemExit(subprocess.run([sys.executable, script, *args[3:], *extras], env=env).returncode)
elif tool == "aevia-registry":
    keys = (
        "AEVIA_BIND",
        "AEVIA_BASE_URL",
        "AEVIA_STORAGE_DIR",
        "AEVIA_SPEC_DIR",
        "AEVIA_SESSION_SECRET",
        "AEVIA_PLAYGROUND_URL",
        "AEVIA_PLAYGROUND_TOKEN",
    )
    values = {key: os.environ.get(key) for key in keys}
    Path(os.environ["DEV_FIXTURE_REGISTRY"]).write_text(json.dumps(values), encoding="utf-8")
elif tool == "aevia-playground":
    import signal, socket, time
    bind = os.environ.get("AEVIA_PLAYGROUND_BIND", "127.0.0.1:9081")
    host, _, port_str = bind.rpartition(":")
    values = {
        "args": args,
        "AEVIA_PLAYGROUND_BIND": bind,
        "AEVIA_PLAYGROUND_TOKEN": os.environ.get("AEVIA_PLAYGROUND_TOKEN"),
    }
    Path(os.environ["DEV_FIXTURE_PLAYGROUND"]).write_text(json.dumps(values), encoding="utf-8")
    running = True
    def _stop(_sig, _frame):
        global running
        running = False
    signal.signal(signal.SIGTERM, _stop)
    deadline = time.monotonic() + 5.0
    reg_file = Path(os.environ["DEV_FIXTURE_REGISTRY"])
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as srv:
        srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        srv.bind((host, int(port_str)))
        srv.listen(4)
        srv.settimeout(0.05)
        while running and time.monotonic() < deadline and not reg_file.exists():
            try:
                conn, _ = srv.accept()
                conn.close()
            except TimeoutError:
                pass
elif args == ["info"]:
    if tool == "podman" and os.environ.get("DEV_FIXTURE_PODMAN_DOWN") == "1":
        sys.exit(1)
    sys.exit(0)
elif args[:2] == ["container", "inspect"]:
    sys.exit(1 if state == "absent" else 0)
elif args[:2] == ["inspect", "--format"]:
    assert args[2] == "{{.State.Running}}"
    print("true" if state == "running" else "false")
elif args[0] in {"run", "start"}:
    if os.environ.get("DEV_FIXTURE_NETWORK_FAILURE") and "--network=host" not in args:
        if "--cidfile" in args:
            Path(args[args.index("--cidfile") + 1]).write_text("new-container-id")
        print("netavark setup failed", file=sys.stderr)
        sys.exit(7)
    state_path.write_text("running", encoding="utf-8")
elif args[0] == "stop":
    state_path.write_text("stopped", encoding="utf-8")
elif args[0] == "rm":
    state_path.write_text("absent", encoding="utf-8")
elif args[:2] == ["exec", "aevia-dev-db"]:
    assert args[2] in ("pg_isready", "psql"), args
    if args[2] == "psql":
        sys.exit(int(os.environ.get("DEV_FIXTURE_SQL_STATUS", "0")))
else:
    raise AssertionError([tool, *args])
"""


class DevTests(unittest.TestCase):
    def setUp(self) -> None:
        temp = TemporaryDirectory(prefix="aevia-dev-")
        self.addCleanup(temp.cleanup)
        scratch = Path(temp.name)
        self.root = scratch / "checkout with 'apostrophe"
        self.platform = self.root / "platform"
        self.scripts = self.platform / "scripts"
        self.scripts.mkdir(parents=True)
        shutil.copyfile(DEV_SH, self.scripts / "dev.sh")
        shutil.copyfile(DEV_PS1, self.scripts / "dev.ps1")
        shutil.copyfile(STACK_PY, self.scripts / "dev_stack.py")

        self.bin = scratch / "bin"
        self.bin.mkdir()
        self.dispatcher = scratch / "dispatcher.py"
        self.dispatcher.write_text(TOOLS, encoding="utf-8")

        for name in ("podman", "docker", "bazel", "aevia-registry", "aevia-playground"):
            self._install_shim(name)

        self.trace = scratch / "trace.jsonl"
        self.state = scratch / "state.txt"
        self.registry = scratch / "registry.json"
        self.playground = scratch / "playground.json"
        self.env = os.environ | {
            "PATH": str(self.bin) + os.pathsep + os.environ.get("PATH", ""),
            "AEVIA_DEV_PLATFORM": str(self.platform),
            "DEV_FIXTURE_TRACE": str(self.trace),
            "DEV_FIXTURE_STATE": str(self.state),
            "DEV_FIXTURE_REGISTRY": str(self.registry),
            "DEV_FIXTURE_PLAYGROUND": str(self.playground),
            "DEV_FIXTURE_ROOT": str(self.root),
        }
        for key in ("AEVIA_DEV_ENGINE", "AEVIA_BIND", "AEVIA_BASE_URL", "AEVIA_PLAYGROUND_URL", "AEVIA_PLAYGROUND_TOKEN"):
            self.env.pop(key, None)

    def _install_shim(self, name: str) -> None:
        if os.name == "nt":
            shim = self.bin / f"{name}.cmd"
            shim.write_text(
                f'@echo off\r\n"{sys.executable}" "{self.dispatcher}" "{name}" %*\r\n',
                encoding="utf-8",
            )
        else:
            shim = self.bin / name
            shim.write_text(
                f'#!/usr/bin/env python3\nimport os, sys\nos.execv(sys.executable, [sys.executable, {str(self.dispatcher)!r}, {name!r}, *sys.argv[1:]])\n',
                encoding="utf-8",
            )
            shim.chmod(0o755)

    def _remove_shim(self, name: str) -> None:
        suffix = ".cmd" if os.name == "nt" else ""
        (self.bin / f"{name}{suffix}").unlink()

    def dev_stack(self, *args: str, state: str = "absent", environment: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
        self.state.write_text(state, encoding="utf-8")
        self.trace.unlink(missing_ok=True)
        return subprocess.run(
            [sys.executable, str(self.scripts / "dev_stack.py"), *args],
            env=self.env | (environment or {}),
            capture_output=True,
            text=True,
            timeout=15,
        )

    def launcher(self, *args: str, state: str = "absent") -> subprocess.CompletedProcess[str]:
        self.state.write_text(state, encoding="utf-8")
        self.trace.unlink(missing_ok=True)
        if os.name == "nt":
            shell = shutil.which("pwsh") or shutil.which("powershell")
            self.assertIsNotNone(shell, "pwsh or powershell is required on Windows")
            cmd = [shell, "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(self.scripts / "dev.ps1"), *args]
        else:
            cmd = ["sh", str(self.scripts / "dev.sh"), *args]
        return subprocess.run(cmd, env=self.env, capture_output=True, text=True, timeout=15)

    def commands(self) -> list[list[str]]:
        if not self.trace.exists():
            return []
        return [json.loads(line) for line in self.trace.read_text(encoding="utf-8").splitlines()]

    def test_up_publishes_loopback_port_and_prints_native_exports(self) -> None:
        result = self.dev_stack("up")
        self.assertEqual(result.returncode, 0, result.stderr)
        prefix = "$env:AEVIA_SPEC_DIR = " if os.name == "nt" else "export AEVIA_SPEC_DIR="
        self.assertIn(prefix, result.stdout)
        self.assertTrue((self.platform / "target" / "packages").is_dir())
        launch = next(call for call in self.commands() if call[:2] == ["podman", "run"])
        self.assertIn("127.0.0.1:55432:5432", launch)

    def test_run_keeps_explicit_listener_and_origin(self) -> None:
        env = {"AEVIA_BIND": "[::1]:9089", "AEVIA_BASE_URL": "http://[::1]:9089"}
        suffix = ".cmd" if os.name == "nt" else ""
        result = self.dev_stack("run", str(self.bin / f"aevia-registry{suffix}"), state="running", environment=env)
        self.assertEqual(result.returncode, 0, result.stderr)
        recorded = json.loads(self.registry.read_text(encoding="utf-8"))
        self.assertEqual(recorded["AEVIA_BIND"], "[::1]:9089")
        self.assertEqual(recorded["AEVIA_BASE_URL"], "http://[::1]:9089")
        self.assertEqual(recorded["AEVIA_STORAGE_DIR"], str(self.platform / "target" / "packages"))
        self.assertEqual(recorded["AEVIA_SPEC_DIR"], str(self.root / "spec"))
        self.assertEqual(len(recorded["AEVIA_SESSION_SECRET"]), 64)
        self.assertEqual(self.commands()[-1], ["aevia-registry"])

    def test_run_starts_local_dev_playground_worker_and_wires_env(self) -> None:
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        bind = f"127.0.0.1:{port}"
        suffix = ".cmd" if os.name == "nt" else ""
        aevia_cli = str(self.bin / f"aevia{suffix}")
        result = self.dev_stack(
            "run",
            str(self.bin / f"aevia-registry{suffix}"),
            "--playground",
            str(self.bin / f"aevia-playground{suffix}"),
            "--aevia",
            aevia_cli,
            state="running",
            environment={"AEVIA_PLAYGROUND_BIND": bind},
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        pg_recorded = json.loads(self.playground.read_text(encoding="utf-8"))
        reg_recorded = json.loads(self.registry.read_text(encoding="utf-8"))
        self.assertEqual(pg_recorded["args"], ["--local-dev", "--aevia", aevia_cli])
        self.assertEqual(pg_recorded["AEVIA_PLAYGROUND_BIND"], bind)
        self.assertEqual(len(pg_recorded["AEVIA_PLAYGROUND_TOKEN"]), 64)
        self.assertEqual(reg_recorded["AEVIA_PLAYGROUND_URL"], f"http://{bind}/run")
        self.assertEqual(reg_recorded["AEVIA_PLAYGROUND_TOKEN"], pg_recorded["AEVIA_PLAYGROUND_TOKEN"])

    def test_host_network_fallback_limits_postgres_and_preserves_existing_containers(self) -> None:
        env = {"DEV_FIXTURE_NETWORK_FAILURE": "1"}
        fresh = self.dev_stack("up", environment=env)
        self.assertEqual(fresh.returncode, 0, fresh.stderr)
        commands = self.commands()
        self.assertIn(["podman", "rm", "new-container-id"], commands)
        fallback = next(args for args in commands if "--network=host" in args)
        self.assertEqual(fallback[-3:], ["postgres", "-c", "listen_addresses=127.0.0.1"])

        existing = self.dev_stack("up", state="stopped", environment=env)
        self.assertEqual(existing.returncode, 7, existing.stderr)
        self.assertFalse(any(call[1] == "rm" for call in self.commands()))

    def test_shared_registry_skips_local_interpreter(self) -> None:
        suffix = ".cmd" if os.name == "nt" else ""
        args = ["run", str(self.bin / f"aevia-registry{suffix}"),
                "--playground", str(self.bin / f"aevia-playground{suffix}"), "--aevia", "aevia"]
        for env in ({"AEVIA_BIND": "0.0.0.0:8080"},
                    {"AEVIA_BASE_URL": "https://registry.example"},
                    {"AEVIA_PLAYGROUND_URL": "https://runner.example/run", "AEVIA_PLAYGROUND_TOKEN": "a" * 64}):
            with self.subTest(env=env):
                result = self.dev_stack(*args, state="running", environment=env)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertFalse(self.playground.exists())
                recorded = json.loads(self.registry.read_text(encoding="utf-8"))
                self.assertEqual(recorded["AEVIA_PLAYGROUND_URL"], env.get("AEVIA_PLAYGROUND_URL"))
                self.assertNotIn(recorded["AEVIA_SESSION_SECRET"], result.stdout)

    def test_docker_fallback_when_podman_daemon_unreachable(self) -> None:
        result = self.dev_stack("up", state="stopped", environment={"DEV_FIXTURE_PODMAN_DOWN": "1"})
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(["docker", "start", "aevia-dev-db"], self.commands())
        self.assertFalse(any(call[:2] == ["docker", "run"] for call in self.commands()))

    def test_down_is_idempotent_and_stops_before_removal(self) -> None:
        result = self.dev_stack("down", state="running")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.commands()[-2:], [
            ["podman", "stop", "aevia-dev-db"],
            ["podman", "rm", "--force", "aevia-dev-db"],
        ])
        result = self.dev_stack("down", state="absent")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.commands(), [
            ["podman", "info"],
            ["podman", "container", "inspect", "aevia-dev-db"],
        ])

    def test_reset_uses_one_transaction_and_reports_sql_exit(self) -> None:
        result = self.dev_stack("reset", state="running", environment={"DEV_FIXTURE_SQL_STATUS": "13"})
        self.assertEqual(result.returncode, 13, result.stderr)
        sql = self.commands()[-1]
        self.assertIn("--single-transaction", sql)
        self.assertEqual(sql[-4:], [
            "--command", "DROP SCHEMA IF EXISTS public CASCADE", "--command", "CREATE SCHEMA public",
        ])
        self.assertNotIn("schema dropped", result.stdout)

    def test_launcher_forwards_arguments_and_validates_usage(self) -> None:
        result = self.launcher("up")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.commands()[0], ["bazel", "run", "//:platform_dev", "--", "up"])
        if os.name == "nt":
            bad = self.launcher("invalid")
            self.assertEqual(bad.returncode, 2)
            self.assertIn("usage: dev.ps1", bad.stderr)


if __name__ == "__main__":
    unittest.main()
