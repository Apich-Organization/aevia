#!/usr/bin/env python3
"""A local stack for developing the Aevia registry."""

import argparse
import ipaddress
import os
from pathlib import Path
import secrets
import shlex
import shutil
import socket
import subprocess
import sys
import time
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit


CONTAINER = "aevia-dev-db"
IMAGE = "docker.io/library/postgres:18-trixie"
PORT = 55432


def _engine_ready(engine: str) -> bool:
    try:
        result = subprocess.run(
            [engine, "info"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=5,
        )
        return result.returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


def _try_start_podman_machine(podman_bin: str = "podman") -> bool:
    if os.name != "nt" and sys.platform != "darwin":
        return False
    try:
        listed = subprocess.run(
            [podman_bin, "machine", "list", "--format", "{{.Name}}"],
            capture_output=True,
            text=True,
            timeout=10,
        )
    except (OSError, subprocess.TimeoutExpired):
        return False
    if listed.returncode != 0 or not any(line.strip() for line in listed.stdout.splitlines()):
        return False
    print("dev_stack.py: starting podman machine...", flush=True)
    started = subprocess.run([podman_bin, "machine", "start"], check=False)
    return started.returncode == 0 and _engine_ready(podman_bin)


def _find_engine(action: str) -> str:
    override = os.environ.get("AEVIA_DEV_ENGINE", "").strip()
    if override:
        resolved = shutil.which(override)
        if not resolved:
            print(f"dev_stack.py: AEVIA_DEV_ENGINE={override!r} was not found on PATH", file=sys.stderr)
            sys.exit(1)
        if not _engine_ready(resolved):
            if Path(resolved).stem.lower() == "podman" and action in ("up", "run") and _try_start_podman_machine(resolved):
                return resolved
            print(f"dev_stack.py: {override} is installed but not reachable; start its daemon/machine first", file=sys.stderr)
            sys.exit(1)
        return resolved

    available = [(candidate, resolved) for candidate in ("podman", "docker") if (resolved := shutil.which(candidate))]
    if not available:
        print("dev_stack.py: podman or docker is required", file=sys.stderr)
        sys.exit(1)

    for _, resolved in available:
        if _engine_ready(resolved):
            return resolved

    podman_path = next((resolved for name, resolved in available if name == "podman"), None)
    if podman_path and action in ("up", "run") and _try_start_podman_machine(podman_path):
        return podman_path

    print(
        f"dev_stack.py: found {', '.join(name for name, _ in available)} on PATH, but no container daemon is reachable. "
        "Start Podman machine (`podman machine start`) or Docker Desktop and retry.",
        file=sys.stderr,
    )
    sys.exit(1)


def _run_cmd(
    args: list[str],
    *,
    env: dict[str, str] | None = None,
    capture_stderr: bool = False,
) -> subprocess.CompletedProcess[str]:
    if os.name == "nt":
        rendered = subprocess.list2cmdline(args)
    else:
        rendered = shlex.join(args)
    print(f"+ {rendered}", flush=True)
    if capture_stderr:
        result = subprocess.run(args, env=env, stderr=subprocess.PIPE, text=True)
        if result.stderr:
            print(result.stderr, end="", file=sys.stderr)
        result.check_returncode()
        return result
    return subprocess.run(args, env=env, check=True)


def _container_exists(engine: str) -> bool:
    result = subprocess.run(
        [engine, "container", "inspect", CONTAINER],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    return result.returncode == 0


def _container_running(engine: str) -> bool:
    result = subprocess.run(
        [engine, "inspect", "--format", "{{.State.Running}}", CONTAINER],
        capture_output=True,
        text=True,
    )
    return result.returncode == 0 and result.stdout.strip() == "true"


def _wait_for_db(engine: str) -> None:
    for _ in range(60):
        result = subprocess.run(
            [engine, "exec", CONTAINER, "pg_isready", "-h", "127.0.0.1", "-U", "aevia", "-d", "aevia"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        if result.returncode == 0:
            print(f"dev_stack.py: database ready on 127.0.0.1:{PORT}")
            return
        time.sleep(1)
    print("dev_stack.py: database did not become ready in 60s", file=sys.stderr)
    sys.exit(1)


def _configure(root: Path) -> dict[str, str]:
    storage_dir = root / "target" / "packages"
    storage_dir.mkdir(parents=True, exist_ok=True)
    return {
        "DATABASE_URL": f"postgres://aevia:aevia@127.0.0.1:{PORT}/aevia",
        "AEVIA_SESSION_SECRET": os.environ.get("AEVIA_SESSION_SECRET") or secrets.token_hex(32),
        "AEVIA_STORAGE_DIR": str(storage_dir),
        "AEVIA_SPEC_DIR": str(root.parent / "spec"),
        "AEVIA_MANUALS_DIR": str(root / "manuals"),
        "AEVIA_STDLIB_DOCS_DIR": str(root / "stdlib-docs"),
        "AEVIA_INSTALL_DIR": str(root),
        "AEVIA_BIND": os.environ.get("AEVIA_BIND") or "127.0.0.1:8080",
        "AEVIA_BASE_URL": os.environ.get("AEVIA_BASE_URL") or "http://127.0.0.1:8080",
    }


def _print_exports(env: dict[str, str]) -> None:
    print("dev_stack.py: exports for this database:")
    for key, value in env.items():
        if os.name == "nt":
            escaped = value.replace("'", "''")
            print(f"$env:{key} = '{escaped}'")
        else:
            print(f"export {key}={shlex.quote(value)}")


def _start_or_create_db(engine: str) -> None:
    if _container_exists(engine):
        if _container_running(engine):
            print(f"dev_stack.py: {CONTAINER} is already running")
        else:
            _run_cmd([engine, "start", CONTAINER], capture_stderr=True)
        return

    create = [
        engine, "run", "--detach", "--name", CONTAINER,
        "--env", "POSTGRES_USER=aevia",
        "--env", "POSTGRES_PASSWORD=aevia",
        "--env", "POSTGRES_DB=aevia",
    ]
    with TemporaryDirectory() as scratch:
        cidfile = Path(scratch) / "db.cid"
        try:
            _run_cmd([*create, "--cidfile", str(cidfile), "--publish", f"127.0.0.1:{PORT}:5432", IMAGE],
                     capture_stderr=True)
        except subprocess.CalledProcessError as error:
            stderr = error.stderr or ""
            if Path(engine).stem.lower() != "podman" or not ("netavark" in stderr or "nftables" in stderr):
                raise
            print("dev_stack.py: port mapping failed; using PostgreSQL's loopback listener", flush=True)
            if cidfile.is_file():
                _run_cmd([engine, "rm", cidfile.read_text().strip()])
            _run_cmd([*create, "--network=host", "--env", f"PGPORT={PORT}", IMAGE,
                      "postgres", "-c", "listen_addresses=127.0.0.1"])


def up(engine: str, root: Path) -> dict[str, str]:
    env = _configure(root)
    _start_or_create_db(engine)
    _wait_for_db(engine)
    return env


def down(engine: str) -> None:
    if not _container_exists(engine):
        print(f"dev_stack.py: no {CONTAINER} to remove")
        return
    if _container_running(engine):
        _run_cmd([engine, "stop", CONTAINER])
    _run_cmd([engine, "rm", "--force", CONTAINER])


def reset_schema(engine: str) -> None:
    if not _container_running(engine):
        print(f"dev_stack.py: {CONTAINER} is not running; run 'up' first", file=sys.stderr)
        sys.exit(1)
    _run_cmd([
        engine, "exec", CONTAINER,
        "psql", "--username", "aevia", "--dbname", "aevia",
        "--set", "ON_ERROR_STOP=1", "--single-transaction",
        "--command", "DROP SCHEMA IF EXISTS public CASCADE",
        "--command", "CREATE SCHEMA public",
    ])
    print("dev_stack.py: schema dropped; the server applies the migrations on start")


def _wait_for_tcp(bind: str, proc: subprocess.Popen[bytes] | subprocess.Popen[str]) -> None:
    host, _, port_str = bind.rpartition(":")
    host = host.strip("[]") or "127.0.0.1"
    port = int(port_str)
    for _ in range(100):
        if proc.poll() is not None:
            print(
                f"dev_stack.py: playground worker exited early with code {proc.returncode}",
                file=sys.stderr,
            )
            sys.exit(proc.returncode or 1)
        try:
            with socket.create_connection((host, port), timeout=0.5):
                print(f"dev_stack.py: playground worker ready on {bind}", flush=True)
                return
        except OSError:
            time.sleep(0.1)
    print(f"dev_stack.py: playground worker did not become ready on {bind} in 10s", file=sys.stderr)
    sys.exit(1)


def _is_loopback(host: str | None) -> bool:
    if host == "localhost":
        return True
    try:
        return ipaddress.ip_address(host or "").is_loopback
    except ValueError:
        return False


def run_server(
    engine: str,
    root: Path,
    executable: str,
    playground: str = "",
    aevia_cli: str = "",
) -> None:
    if not executable:
        print("dev_stack.py: Bazel must supply the registry executable", file=sys.stderr)
        sys.exit(2)
    if bool(playground) != bool(aevia_cli):
        print("dev_stack.py: --playground and --aevia must be supplied together", file=sys.stderr)
        sys.exit(2)

    env = up(engine, root)
    playground_proc: subprocess.Popen[bytes] | None = None
    registry_host = env["AEVIA_BIND"].rpartition(":")[0].strip("[]")
    origin_host = urlsplit(env["AEVIA_BASE_URL"]).hostname
    local_worker = bool(playground) and not os.environ.get("AEVIA_PLAYGROUND_URL", "").strip()
    if local_worker and not (_is_loopback(registry_host) and _is_loopback(origin_host)):
        print("dev_stack.py: the local interpreter requires a loopback registry and origin; "
              "starting the registry without execution. Configure a sandboxed worker for a shared site.", flush=True)
        local_worker = False
    if local_worker:
        pg_bind = os.environ.get("AEVIA_PLAYGROUND_BIND") or "127.0.0.1:9081"
        pg_token = os.environ.get("AEVIA_PLAYGROUND_TOKEN") or secrets.token_hex(32)
        pg_url = f"http://{pg_bind}/run"
        env["AEVIA_PLAYGROUND_BIND"] = pg_bind
        env["AEVIA_PLAYGROUND_TOKEN"] = pg_token
        env["AEVIA_PLAYGROUND_URL"] = pg_url

    full_env = {**os.environ, **env, "RUST_LOG": "aevia_registry=debug,tower_http=warn"}
    try:
        if local_worker:
            pg_cmd = [playground, "--local-dev", "--aevia", aevia_cli]
            rendered = subprocess.list2cmdline(pg_cmd) if os.name == "nt" else shlex.join(pg_cmd)
            print(f"+ {rendered}", flush=True)
            playground_proc = subprocess.Popen(pg_cmd, env=full_env)
            _wait_for_tcp(env["AEVIA_PLAYGROUND_BIND"], playground_proc)
        _run_cmd([executable], env=full_env)
    except KeyboardInterrupt:
        pass
    finally:
        if playground_proc is not None and playground_proc.poll() is None:
            playground_proc.terminate()
            try:
                playground_proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                playground_proc.kill()
                playground_proc.wait()


def main(argv: list[str]) -> int:
    root_value = os.environ.get("AEVIA_DEV_PLATFORM")
    root = Path(root_value).resolve() if root_value else Path(__file__).resolve().parent.parent
    os.chdir(root)

    if not argv or argv[0] not in ("up", "down", "reset", "run"):
        print("usage: dev_stack.py {up|down|reset|run}", file=sys.stderr)
        return 2

    action = argv[0]
    engine = _find_engine(action)
    if action == "up":
        _print_exports(up(engine, root))
    elif action == "down":
        down(engine)
    elif action == "reset":
        reset_schema(engine)
    elif action == "run":
        parser = argparse.ArgumentParser(prog="dev_stack.py run")
        parser.add_argument("executable", nargs="?", default="")
        parser.add_argument("--playground", default="")
        parser.add_argument("--aevia", default="")
        parsed = parser.parse_args(argv[1:])
        run_server(engine, root, parsed.executable, parsed.playground, parsed.aevia)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except subprocess.CalledProcessError as error:
        sys.exit(error.returncode or 1)
