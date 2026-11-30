#!/usr/bin/env python3
"""Deploy the Aevia registry with Podman and Compose."""

import argparse
from datetime import datetime, timezone
import gzip
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory, TemporaryFile
import zlib

IMAGE_REGISTRY = "localhost/aevia/registry:0.1.0"
IMAGE_DB = "localhost/aevia/postgres:18-trixie"
ARCHIVE_VOLUME = "aevia_aevia-data"
DUMP = 'pg_dump --format=plain --compress=gzip:9 --no-owner --clean --if-exists -U "$POSTGRES_USER" -d "$POSTGRES_DB"'
RESTORE = 'psql -X -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$POSTGRES_DB" --single-transaction --file=-'


class DeploymentError(RuntimeError):
    pass


class Deployment:
    def __init__(self, infra):
        self.infra = infra
        self.root = infra.parents[1]
        self.env_file = infra / ".env"
        self.backups = infra / "backups"
        self.compose_prefix = None

    def tool(self, name, *, required=True):
        path = shutil.which(name)
        if path:
            return [path]
        if required:
            raise DeploymentError(f"{name} is required")
        return []

    def now(self):
        return datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")

    def run(self, command, **kwargs):
        args = [str(part) for part in command]
        rendered = subprocess.list2cmdline(args) if os.name == "nt" else shlex.join(args)
        print(f"+ {rendered}", file=sys.stderr, flush=True)
        return subprocess.run(args, check=True, **kwargs)

    def available(self, command):
        return subprocess.run(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0

    def compose(self, *args):
        if self.compose_prefix is None:
            podman = self.tool("podman", required=False)
            if podman and self.available([*podman, "compose", "version"]):
                self.compose_prefix = [*podman, "compose"]
            else:
                self.compose_prefix = self.tool("podman-compose", required=False)
            if not self.compose_prefix:
                raise DeploymentError("no Podman Compose provider found")
        return [*self.compose_prefix, "--project-name", "aevia", "--env-file", str(self.env_file),
                "--file", str(self.infra / "compose.yaml"), *args]

    def require_env(self):
        if not self.env_file.is_file():
            raise DeploymentError(f"{self.env_file} is missing. Copy .env.example to .env, then fill it in.")
        content = self.env_file.read_text(encoding="utf-8")
        secret = next((line.partition("=")[2] for line in content.splitlines()
                       if line.startswith("AEVIA_SESSION_SECRET=")), "")
        if not re.fullmatch("[0-9a-f]{64}", secret) or secret == "0" * 64:
            raise DeploymentError("AEVIA_SESSION_SECRET must contain 64 random lowercase hex characters")
        if "change-me-to-a-long-random-string" in content:
            raise DeploymentError(f"replace the database password placeholder in {self.env_file}")

    def archive_volume(self):
        if not self.available([*self.tool("podman"), "volume", "exists", ARCHIVE_VOLUME]):
            raise DeploymentError("Compose archive volume is missing; run 'up' first")
        return ARCHIVE_VOLUME

    def require_registry_stopped(self, action):
        status = subprocess.run(self.compose("ps", "--quiet", "--status", "running", "registry"),
                                check=True, capture_output=True, text=True)
        if status.stdout.strip():
            raise DeploymentError(f"stop the registry with 'stop registry' before {action}")

    def builds_in_vm(self):
        return sys.platform != "linux"

    def build(self):
        podman = self.tool("podman")
        if not self.builds_in_vm():
            self.run([*self.tool("bazel"), "run", "//:registry_image", "--", "--tag", IMAGE_REGISTRY], cwd=self.root)
            return
        # Podman on macOS or Windows builds the Linux binary in its VM.
        # Send checkout sources as a build context, independently of VM shares.
        files = subprocess.check_output(
            [*self.tool("git"), "ls-files", "-z", "--", "Cargo.toml", "Cargo.lock", "crates",
             "platform/Cargo.toml", "platform/Cargo.lock", "platform/crates", "tools"], cwd=self.root,
        )
        with TemporaryDirectory(prefix="aevia-registry-source-") as directory:
            context = Path(directory)
            for relative in filter(None, os.fsdecode(files).split("\0")):
                source = self.root / relative
                if source.is_file():
                    output = context / relative
                    output.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(source, output)
            containerfile = context / "Containerfile"
            shutil.copy2(self.infra / "Containerfile.server", containerfile)
            self.run([*podman, "build", "--target", "source-runtime", "--file", containerfile,
                      "--tag", IMAGE_REGISTRY, context])

    def up(self):
        self.require_env()
        self.compose("ps")
        podman = self.tool("podman")
        if not self.available([*podman, "image", "exists", IMAGE_REGISTRY]):
            self.build()
        if not self.available([*podman, "image", "exists", IMAGE_DB]):
            if not self.builds_in_vm():
                self.run([*self.tool("bazel"), "run", "//:postgres_image"], cwd=self.root)
            else:
                self.run([*podman, "build", "--file", self.infra / "Containerfile.postgres",
                          "--tag", IMAGE_DB, self.infra])
        self.recreate()

    def recreate(self):
        self.run(self.compose("up", "--detach", "--remove-orphans"))
        self.run(self.compose("ps"))

    def container_tar(self, volume, *, restore):
        suffix = "" if restore else ":ro"
        interactive = ["-i"] if restore else []
        extra = ["-xzf"] if restore else ["--exclude=*.partial", "-czf"]
        return [*self.tool("podman"), "run", "--rm", *interactive, "--network=none", "--user", "0:0",
                "--volume", f"{volume}:/data{suffix}", "--entrypoint", "/usr/bin/tar", IMAGE_REGISTRY,
                *extra, "-", "-C", "/data", *([] if restore else ["."])]

    def backup(self):
        self.require_env()
        self.require_registry_stopped("taking a backup")
        archive_cmd = self.container_tar(self.archive_volume(), restore=False)
        self.backups.mkdir(parents=True, exist_ok=True)
        stamp = self.now()
        with TemporaryDirectory(prefix=f".backup-{stamp}.", dir=self.backups) as directory:
            stage = Path(directory)
            sql = stage / f"aevia-db-{stamp}.sql.gz"
            archive = stage / f"aevia-data-{stamp}.tar.gz"
            with archive.open("wb") as tar, sql.open("wb") as db:
                print(f"+ snapshot archive volume into {archive}", file=sys.stderr, flush=True)
                with subprocess.Popen(archive_cmd, stdout=tar) as snapshot:
                    try:
                        self.run(self.compose("exec", "-T", "db", "sh", "-c", DUMP), stdout=db)
                    except subprocess.CalledProcessError as error:
                        raise DeploymentError("pg_dump failed; no backup was published") from error
                    if snapshot.wait():
                        raise DeploymentError("archive snapshot failed; no backup was published")
            for file, label in ((sql, "pg_dump"), (archive, "archive snapshot")):
                if file.stat().st_size == 0:
                    raise DeploymentError(f"{label} produced no output")
            linked = []
            try:
                for source in (sql, archive):
                    destination = self.backups / source.name
                    try:
                        os.link(source, destination)
                    except OSError as error:
                        raise DeploymentError(f"could not publish {destination}: {error}") from error
                    linked.append((source, destination))
            except BaseException:
                for source, destination in linked:
                    if destination.exists() and destination.samefile(source):
                        destination.unlink()
                raise
            print("backup written:", *(f"  {destination}" for _, destination in linked), sep="\n", file=sys.stderr)

    def restore(self, path):
        self.require_env()
        self.compose("ps")
        if not path.is_file():
            raise DeploymentError(f"{path} does not exist")
        self.require_registry_stopped("restoring")
        if os.environ.get("AEVIA_RESTORE_YES") != "1":
            print('This overwrites the live database and/or archives. Type "yes" to continue: ',
                  file=sys.stderr, end="", flush=True)
            if sys.stdin.readline().strip() != "yes":
                raise DeploymentError("restore aborted; set AEVIA_RESTORE_YES=1 for unattended restores")
        if path.name.endswith(".sql.gz"):
            with TemporaryFile() as sql, gzip.open(path, "rb") as dump:
                shutil.copyfileobj(dump, sql)
                if sql.tell() == 0:
                    raise DeploymentError("the SQL backup is empty")
                sql.seek(0)
                self.run(self.compose("exec", "-T", "db", "sh", "-c", RESTORE), stdin=sql)
        elif path.name.endswith(".tar.gz"):
            command = self.container_tar(self.archive_volume(), restore=True)
            with path.open("rb") as archive, open(os.devnull, "wb") as sink:
                with gzip.GzipFile(fileobj=archive) as compressed:
                    shutil.copyfileobj(compressed, sink)
                archive.seek(0)
                self.run(command, stdin=archive)
        else:
            raise DeploymentError(f"unknown backup format: {path} (expected .sql.gz or .tar.gz)")

    def upgrade(self):
        self.require_env()
        self.run(self.compose("pull", "caddy"))
        self.build()
        self.recreate()


def main(argv=None, *, deployment=None):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    for action in ("build", "up", "down", "ps", "backup", "upgrade"):
        sub.add_parser(action)
    for action in ("stop", "logs"):
        sub.add_parser(action).add_argument("services", nargs="*")
    sub.add_parser("restore").add_argument("file", type=Path)
    args = parser.parse_args(argv)
    deploy = deployment or Deployment(Path(__file__).resolve().parent)
    try:
        if args.command in ("build", "up", "backup", "upgrade"):
            getattr(deploy, args.command)()
        elif args.command == "restore":
            deploy.restore(args.file)
        elif args.command == "logs":
            deploy.run(deploy.compose("logs", "--follow", "--tail=200", *args.services))
        elif args.command == "stop":
            deploy.run(deploy.compose("stop", *args.services))
        elif args.command == "down":
            deploy.run(deploy.compose("down", "--remove-orphans"))
        else:
            deploy.run(deploy.compose("ps"))
    except subprocess.CalledProcessError as error:
        return error.returncode or 1
    except (OSError, EOFError, zlib.error, DeploymentError) as error:
        print(f"deploy: {error}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        return 130
    return 0


if __name__ == "__main__":
    sys.exit(main())
