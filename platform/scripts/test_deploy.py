#!/usr/bin/env python3
"""Exercise deployment backup and restore with a local Podman stand-in."""

import gzip
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import unittest


DEPLOY = Path(__file__).resolve().parents[1] / "infra" / "deploy.py"
STAMP = "20261120T120000Z"
SQL = b"CREATE TABLE package (id integer);\n"

PODMAN = """\
import gzip
import json
import os
from pathlib import Path
import sys
import time

root = Path(os.environ["FIXTURE_ROOT"])
mode = os.environ["FIXTURE_MODE"]
tool, *args = sys.argv[1:]
with (root / "commands.jsonl").open("a", encoding="utf-8") as trace:
    trace.write(json.dumps([tool, *args]) + "\\n")
if tool == "git":
    assert Path.cwd() == root
    assert args[:3] == ["ls-files", "-z", "--"]
    sys.stdout.buffer.write(b"Cargo.toml\\0")
    sys.exit(0)
if tool == "bazel":
    assert Path.cwd() == root
    assert args in (["run", "//:registry_image", "--", "--tag", "localhost/aevia/registry:0.1.0"],
                    ["run", "//:postgres_image"])
    sys.exit(0)
if args == ["image", "exists", "localhost/aevia/registry:0.1.0"]:
    sys.exit(mode == "missing-image")
if args == ["image", "exists", "localhost/aevia/postgres:18-trixie"]:
    sys.exit(mode == "missing-db-image")

def run_job(name, *, compressed=True):
    (root / f"{name}.started").touch()
    if mode == "parallel":
        other = "archive" if name == "db" else "db"
        deadline = time.monotonic() + 3
        while not (root / f"{other}.started").exists():
            if time.monotonic() >= deadline:
                sys.exit(77)
            time.sleep(0.01)
    if mode != f"empty-{name}":
        suffix = os.environ.get("FIXTURE_SUFFIX", "")
        data = (root / f"{name}{suffix}.gz").read_bytes()
        sys.stdout.buffer.write(data if compressed else gzip.decompress(data))
    sys.exit(71 if mode == f"fail-{name}" else 0)

if args == ["compose", "version"]:
    sys.exit(0)
if args[0] == "compose":
    command = args[7:]
    if command == ["ps", "--quiet", "--status", "running", "registry"]:
        if mode == "running":
            print("registry-fixture")
    elif command in (["up", "--detach", "--remove-orphans"], ["ps"]):
        sys.exit(0)
    elif command[:4] == ["exec", "-T", "db", "sh"]:
        operation = command[-1]
        if operation.startswith("pg_dump "):
            run_job("db", compressed="--format=plain --compress=gzip:9" in operation)
        elif operation.startswith("psql "):
            assert "--single-transaction --file=-" in operation
            (root / "restored.sql").write_bytes(sys.stdin.buffer.read())
            sys.exit(73 if mode == "fail-psql" else 0)
        else:
            raise AssertionError(command)
    else:
        raise AssertionError(command)
elif args == ["volume", "exists", "aevia_aevia-data"]:
    sys.exit(1 if mode == "no-volume" else 0)
elif args[0] == "build":
    assert args[args.index("--target") + 1] == "source-runtime"
    assert (Path(args[-1]) / "Cargo.toml").is_file()
    assert Path(args[args.index("--file") + 1]) == Path(args[-1]) / "Containerfile"
elif args[0] == "run":
    assert args[args.index("--entrypoint") + 1] == "/usr/bin/tar"
    volume = args[args.index("--volume") + 1]
    if "-i" in args:
        assert volume == "aevia_aevia-data:/data" and "-xzf" in args
        (root / "restored.tar.gz").write_bytes(sys.stdin.buffer.read())
        sys.exit(0)
    assert volume == "aevia_aevia-data:/data:ro"
    assert "--exclude=*.partial" in args
    run_job("archive")
else:
    raise AssertionError(args)
"""


def write_archive(path, payload):
    with tarfile.open(path, "w:gz") as archive:
        entry = tarfile.TarInfo("package.aevpkg")
        entry.size = len(payload)
        archive.addfile(entry, io.BytesIO(payload))


class ImageTests(unittest.TestCase):
    def test_local_image_lookups_and_postgres_major(self):
        infra = DEPLOY.parent
        root = infra.parents[1]
        compose = {line.split()[1] for line in (infra / "compose.yaml").read_text(encoding="utf-8").splitlines()
                   if line.strip().startswith("image: localhost/")}
        quadlet = {line.removeprefix("Image=") for path in (infra / "quadlet").glob("*.container")
                   for line in path.read_text(encoding="utf-8").splitlines() if line.startswith("Image=localhost/")}
        self.assertEqual(compose, quadlet)
        config = json.loads((root / "renovate.json").read_text(encoding="utf-8"))
        rules = [rule for rule in config["packageRules"]
                 if rule.get("enabled") is False and rule.get("matchDatasources") == ["docker"]]
        ignored = {name for rule in rules if "matchUpdateTypes" not in rule
                   for name in rule["matchPackageNames"]}
        self.assertEqual(ignored, {image.rsplit(":", 1)[0] for image in compose})

        containerfile = infra / "Containerfile.postgres"
        image = next(line.split("=", 1)[1] for line in containerfile.read_text(encoding="utf-8").splitlines()
                     if line.startswith("ARG POSTGRES_IMAGE="))
        package, tag = image.rsplit(":", 1)
        self.assertIn(f"localhost/aevia/postgres:{tag}", compose)
        self.assertTrue(any(package in rule["matchPackageNames"]
                            and rule.get("matchUpdateTypes") == ["major"]
                            and rule.get("matchFileNames") == [containerfile.relative_to(root).as_posix()]
                            for rule in rules))


class BackupTests(unittest.TestCase):
    def setUp(self):
        fixture = TemporaryDirectory(prefix="aevia-deploy-")
        self.addCleanup(fixture.cleanup)
        self.root = Path(fixture.name)
        infra = self.root / "platform" / "infra"
        infra.mkdir(parents=True)
        self.script = infra / "launch.py"
        self.backups = infra / "backups"
        shutil.copyfile(DEPLOY, infra / "deploy.py")
        (infra / "Containerfile.server").touch()
        (infra / ".env").write_text(f"AEVIA_SESSION_SECRET={'1' * 64}\n", encoding="utf-8")
        (self.root / "Cargo.toml").write_text("[workspace]\n", encoding="utf-8")
        (infra / "tool.py").write_text(PODMAN, encoding="utf-8")
        self.script.write_text("""
import os
from pathlib import Path
import sys
import deploy

class FixtureDeployment(deploy.Deployment):
    def tool(self, name, *, required=True):
        return [sys.executable, str(self.infra / "tool.py"), name]

    def now(self):
        return """ + repr(STAMP) + """

    def builds_in_vm(self):
        return os.environ["FIXTURE_MODE"] == "build-in-vm"

sys.exit(deploy.main(deployment=FixtureDeployment(Path(__file__).resolve().parent)))
""", encoding="utf-8")
        self.temp = self.root / "tmp"
        self.temp.mkdir()
        self.env = os.environ | {
            "FIXTURE_ROOT": str(self.root),
            "TMP": str(self.temp),
            "TEMP": str(self.temp),
            "TMPDIR": str(self.temp),
            "PYTHONDONTWRITEBYTECODE": "1",
        }
        (self.root / "db.gz").write_bytes(gzip.compress(SQL))
        write_archive(self.root / "archive.gz", b"fixture package")
        self.sql = self.backups / f"aevia-db-{STAMP}.sql.gz"
        self.archive = self.backups / f"aevia-data-{STAMP}.tar.gz"

    def deploy(self, *arguments, mode="ok"):
        return subprocess.run(
            [sys.executable, self.script, *arguments],
            env=self.env | {"FIXTURE_MODE": mode, "AEVIA_RESTORE_YES": "1"},
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )

    def assert_unpublished(self):
        self.assertEqual(list(self.backups.glob("*")), [])

    def test_build_delegates_registry_packaging_to_bazel(self):
        result = self.deploy("build")
        self.assertEqual(result.returncode, 0, result.stderr)
        commands = (self.root / "commands.jsonl").read_text(encoding="utf-8").splitlines()
        self.assertEqual(commands, ['["bazel", "run", "//:registry_image", "--", "--tag", '
                                    '"localhost/aevia/registry:0.1.0"]'])

    def test_non_linux_host_builds_in_podman_vm(self):
        result = self.deploy("build", mode="build-in-vm")
        self.assertEqual(result.returncode, 0, result.stderr)
        commands = (self.root / "commands.jsonl").read_text(encoding="utf-8").splitlines()
        self.assertTrue(commands[0].startswith('["git", "ls-files"'))
        self.assertTrue(commands[1].startswith('["podman", "build"'))

    def test_up_builds_a_missing_image_before_starting_compose(self):
        result = self.deploy("up", mode="missing-image")
        self.assertEqual(result.returncode, 0, result.stderr)
        commands = (self.root / "commands.jsonl").read_text(encoding="utf-8").splitlines()
        launch = next(i for i, line in enumerate(commands) if '"up", "--detach"' in line)
        build = next(i for i, line in enumerate(commands) if line.startswith('["bazel",'))
        self.assertLess(build, launch)

    def test_up_builds_only_the_missing_database_image(self):
        result = self.deploy("up", mode="missing-db-image")
        self.assertEqual(result.returncode, 0, result.stderr)
        commands = (self.root / "commands.jsonl").read_text(encoding="utf-8").splitlines()
        builds = [line for line in commands if line.startswith('["bazel",')]
        self.assertEqual(builds, ['["bazel", "run", "//:postgres_image"]'])

    def test_up_uses_the_existing_image(self):
        result = self.deploy("up")
        self.assertEqual(result.returncode, 0, result.stderr)
        commands = (self.root / "commands.jsonl").read_text(encoding="utf-8").splitlines()
        self.assertFalse(any(line.startswith('["bazel",') for line in commands))

    def test_backups_overlap_and_keep_plain_sql_restore_format(self):
        result = self.deploy("backup", mode="parallel")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(set(self.backups.iterdir()), {self.sql, self.archive})
        self.assertEqual(gzip.decompress(self.sql.read_bytes()), SQL)
        with tarfile.open(self.archive) as archive:
            with archive.extractfile("package.aevpkg") as package:
                self.assertEqual(package.read(), b"fixture package")
        restore = self.deploy("restore", self.sql)
        self.assertEqual(restore.returncode, 0, restore.stderr)
        self.assertEqual((self.root / "restored.sql").read_bytes(), SQL)
        self.assertEqual(list(self.temp.iterdir()), [])
        restore = self.deploy("restore", self.archive)
        self.assertEqual(restore.returncode, 0, restore.stderr)
        self.assertEqual((self.root / "restored.tar.gz").read_bytes(), self.archive.read_bytes())

    def test_failed_or_empty_decompression_never_starts_psql(self):
        sql = self.root / "-backup.sql.gz"
        for mode, data in [
            ("ok", gzip.compress(SQL)[:-4]),
            ("ok", gzip.compress(b"")),
        ]:
            with self.subTest(mode=mode, size=len(data)):
                sql.write_bytes(data)
                result = self.deploy("restore", sql, mode=mode)
                self.assertNotEqual(result.returncode, 0, result.stderr)
                self.assertFalse((self.root / "restored.sql").exists())
                self.assertEqual(list(self.temp.iterdir()), [])

    def test_sql_error_removes_the_temporary_input(self):
        sql = self.root / "backup.sql.gz"
        sql.write_bytes(gzip.compress(SQL))
        result = self.deploy("restore", sql, mode="fail-psql")
        self.assertEqual(result.returncode, 73, result.stderr)
        self.assertEqual((self.root / "restored.sql").read_bytes(), SQL)
        self.assertEqual(list(self.temp.iterdir()), [])

    def test_each_failed_or_empty_snapshot_leaves_no_visible_or_staged_files(self):
        for mode in ["fail-db", "empty-db", "fail-archive", "empty-archive", "no-volume"]:
            with self.subTest(mode=mode):
                result = self.deploy("backup", mode=mode)
                self.assertNotEqual(result.returncode, 0, result.stderr)
                self.assert_unpublished()

    def test_live_registry_is_rejected_before_either_snapshot(self):
        result = self.deploy("backup", mode="running")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("stop the registry", result.stderr)
        self.assertFalse((self.root / "db.started").exists())
        self.assertFalse((self.root / "archive.started").exists())
        self.assert_unpublished()

    def test_repeated_timestamp_cannot_overwrite_an_existing_pair(self):
        self.backups.mkdir()
        self.sql.write_bytes(b"previous sql")
        self.archive.write_bytes(b"previous archive")
        result = self.deploy("backup")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.sql.read_bytes(), b"previous sql")
        self.assertEqual(self.archive.read_bytes(), b"previous archive")
        self.assertEqual(set(self.backups.iterdir()), {self.sql, self.archive})

    def test_conflicting_archive_rolls_back_only_the_new_sql_file(self):
        self.backups.mkdir()
        self.archive.write_bytes(b"previous archive")
        result = self.deploy("backup")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.archive.read_bytes(), b"previous archive")
        self.assertEqual(set(self.backups.iterdir()), {self.archive})

    def test_concurrent_backups_publish_one_matching_pair(self):
        (self.root / "db-other.gz").write_bytes(gzip.compress(SQL + b"SELECT 2;\n"))
        write_archive(self.root / "archive-other.gz", b"other fixture package")
        args = [sys.executable, self.script, "backup"]
        env = self.env | {"FIXTURE_MODE": "parallel"}
        with subprocess.Popen(args, env=env, stderr=subprocess.PIPE) as first:
            with subprocess.Popen(
                args, env=env | {"FIXTURE_SUFFIX": "-other"}, stderr=subprocess.PIPE
            ) as other:
                _, first_error = first.communicate(timeout=10)
                _, other_error = other.communicate(timeout=10)
        self.assertEqual(sorted([first.returncode, other.returncode]), [0, 1])
        suffix = "" if first.returncode == 0 else "-other"
        self.assertEqual(set(self.backups.iterdir()), {self.sql, self.archive})
        self.assertEqual(self.sql.read_bytes(), (self.root / f"db{suffix}.gz").read_bytes())
        self.assertEqual(self.archive.read_bytes(), (self.root / f"archive{suffix}.gz").read_bytes())
        self.assertIn(b"could not publish", first_error if first.returncode else other_error)


if __name__ == "__main__":
    unittest.main()
