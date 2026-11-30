#!/usr/bin/env python3
"""Run the shipped browser example through the authenticated rootless Podman worker."""

import argparse
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import time
from urllib.error import HTTPError
from urllib.request import build_opener, ProxyHandler, Request


EXAMPLE = Path(__file__).resolve().parents[1] / "crates/aevia-registry-web/examples/hello_units.aev"
STARTUP_TIMEOUT_SECONDS = 140


def wait_for_worker(process: subprocess.Popen, port: int) -> None:
    deadline = time.monotonic() + STARTUP_TIMEOUT_SECONDS
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"playground worker exited during startup (code {process.returncode})")
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.5):
                return
        except OSError:
            time.sleep(0.15)
    raise RuntimeError(f"playground worker did not start within {STARTUP_TIMEOUT_SECONDS} seconds")


def verify(port: int, token: str) -> None:
    source = EXAMPLE.read_text(encoding="utf-8")
    endpoint = f"http://127.0.0.1:{port}/run"
    client = build_opener(ProxyHandler({}))

    def post(mode: str, authenticated: bool = True) -> dict:
        headers = {"Content-Type": "application/json"}
        if authenticated:
            headers["Authorization"] = "Bearer " + token
        payload = json.dumps({"mode": mode, "source": source}).encode()
        with client.open(Request(endpoint, data=payload, headers=headers), timeout=20) as response:
            return json.load(response)

    try:
        post("check", authenticated=False)
    except HTTPError as error:
        with error:
            if error.code != 401 or json.load(error)["error"]["code"] != "E_PLAYGROUND_AUTH":
                raise
    else:
        raise RuntimeError("worker accepted a request without its bearer token")

    for mode, field, expected in [
        ("check", "stdout", "main.aev: ok"),
        ("run", "stdout", "fall_time(3.2 m) = 0.807847"),
        ("test", "stdout", "1 passed, 0 failed"),
        ("format", "formatted", "fn fall_time("),
    ]:
        result = post(mode)
        if result["status"] != "success" or expected not in result.get(field, ""):
            raise RuntimeError(f"worker {mode} failed: {result}")
        print(f"playground worker: {mode} passed", flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--worker", required=True, type=Path, help="aevia-playground executable")
    parser.add_argument("--image", required=True, help="local image containing the Aevia CLI")
    options = parser.parse_args()
    token = secrets.token_hex(32)
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    env = os.environ | {
        "AEVIA_PLAYGROUND_BIND": f"127.0.0.1:{port}",
        "AEVIA_PLAYGROUND_IMAGE": options.image,
        "AEVIA_PLAYGROUND_TOKEN": token,
        "AEVIA_PLAYGROUND_CONCURRENCY": "1",
    }
    with subprocess.Popen([options.worker.resolve()], env=env) as process:
        try:
            wait_for_worker(process, port)
            verify(port, token)
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()


if __name__ == "__main__":
    main()
