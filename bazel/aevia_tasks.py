"""Aevia compiler, editor and platform workflows."""

import argparse
from contextlib import redirect_stdout
from datetime import date
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
from zipfile import ZIP_DEFLATED, ZipFile

from rssn_tasks import GENERATED, archive_checksum, generate_contracts


_RELEASE_INPUTS = "release-inputs.json"
# Both Linux release runners use Ubuntu 24.04.
_RELEASE_GLIBC = (2, 39)


def bins(build, directory=None):
    path = directory or build.extra[0]
    suffix = ".exe" if "windows" in build.target else ""
    return path / ("aevia" + suffix), path / ("aevia-lsp" + suffix)


def verify_kernel_features(build):
    rssn = build.mirror / "rssn/Cargo.toml"
    bridge = build.root / "crates/aevia-rssn/Cargo.toml"
    features = tomllib.loads(rssn.read_text(encoding="utf-8"))["features"]
    forwarding = tomllib.loads(bridge.read_text(encoding="utf-8"))["features"]["all-kernel-features"]
    pending = [edge.removeprefix("rssn/") for edge in forwarding if edge.startswith("rssn/")]
    enabled = set()
    while pending:
        feature = pending.pop()
        if feature in features and feature not in enabled:
            enabled.add(feature)
            pending.extend(features[feature])
    if missing := features.keys() - enabled:
        raise ValueError(
            f"all-kernel-features in {bridge} must forward every RSSN release feature. "
            f"Missing: {', '.join(sorted(missing))}"
        )


def cargo_profile(build, normal=()):
    if build.release:
        return build.profile(), {}
    if "--release" not in build.settings["build"]:
        return list(normal), {}
    return ["--release", "--all-features"], {
        "CARGO_PROFILE_RELEASE_OPT_LEVEL": "3",
        "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": build.codegen_units,
        "CARGO_PROFILE_RELEASE_LTO": build.lto,
        "CARGO_PROFILE_RELEASE_INCREMENTAL": "false",
    }


def source_digests(inputs):
    projects = {}
    for path, source in sorted(inputs.items()):
        project, _, relative = path.partition("/")
        if project not in projects:
            projects[project] = hashlib.sha256()
        with source.open("rb") as stream:
            content = hashlib.file_digest(stream, "sha256")
        projects[project].update(relative.encode("utf-8") + b"\0" + content.digest())
    return {project: digest.hexdigest() for project, digest in projects.items()}


def artifacts(build, workflow):
    flags, overrides = cargo_profile(build)
    optimized = "--release" in flags
    if workflow == "toolchain_minimal":
        flags = [flag for flag in flags if flag != "--all-features"]
        build.cargo(["build", "-p", "aevia-cli", "--no-default-features", *flags], env=overrides)
        names = ["aevia"]
    elif workflow == "toolchain_profiling":
        build.cargo(["build", "-p", "aevia-cli", "--profile", "profiling"])
        optimized = False
        names = ["aevia"]
    elif workflow == "toolchain":
        features = []
        if optimized:
            verify_kernel_features(build)
            features = ["--features", "aevia-rssn/all-kernel-features"]
        if build.lto == "fat":
            build.cargo(["build", "-p", "aevia-cli", *flags, *features], env=overrides)
            build.cargo(["build", "-p", "aevia-lsp", *flags], env=overrides)
        else:
            build.cargo(["build", "-p", "aevia-cli", "-p", "aevia-lsp", *flags, *features], env=overrides)
        names = ["aevia", "aevia-lsp"]
    else:
        if workflow == "registry_server":
            names = ["aevia-registry"]
            packages = ["-p", "aevia-registry-server", "--bin", "aevia-registry"]
        else:
            names = ["aevia-pkg"]
            packages = ["-p", "aevia-pkg"]
        if workflow == "platform_binaries":
            packages += ["-p", "aevia-registry-server"]
            names += ["aevia-playground", "aevia-registry"]
        build.cargo(["build", *packages, *flags], cwd=build.root / "platform", env=overrides)
    suffix = ".exe" if "windows" in build.target else ""
    profile = "profiling" if workflow == "toolchain_profiling" else ("release" if optimized else "debug")
    output = build.cargo_output(profile)
    binaries = [name + suffix for name in names]
    if workflow == "toolchain_profiling" and build.target.endswith("-windows-msvc"):
        binaries.append("aevia.pdb")
    build.copy_artifacts("bin", output, binaries)
    if optimized:
        receipt = build.outputs["bin"] / _RELEASE_INPUTS
        staged = {path: build.mirror / path for path in build.inputs}
        receipt.write_text(json.dumps(source_digests(staged), sort_keys=True) + "\n", encoding="utf-8")


def run_domain_plan(build, cli):
    parser = argparse.ArgumentParser(description="Run the Bazel RSSN domain test plan")
    parser.add_argument("--backend", action="append", choices=("ast", "ir"), required=True)
    parser.add_argument("--example", action="append", default=[])
    parser.add_argument("--source", action="append", required=True)
    parser.add_argument("--ir-source", action="append", default=[])
    plan = parser.parse_args(build.settings["build"])
    for example in plan.example:
        build.run([cli, "--caps=", "--jobs", "1", "test", f"examples/{example}.aev"])
    for backend in plan.backend:
        sources = plan.source + plan.ir_source if backend == "ir" else plan.source
        for source in sources:
            build.run([cli, "--caps=", "--jobs", "1", "--backend", backend, "test", "--no-cache",
                       source])


def release_smoke(build, directory, *, expected_version=None):
    build.assert_runnable()
    cli, lsp = bins(build, directory)
    suffix = cli.suffix
    version = build.run([cli, "--version"], capture_output=True, text=True).stdout.strip()
    if expected_version is not None and version != f"aevia {expected_version}":
        raise ValueError(f"Expected packaged CLI version {expected_version}, got {version!r}")
    print(version)
    build.run([directory / ("aevia-pkg" + suffix), "--version"])
    flags = ["--require-default-backends"]
    if build.target in ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"):
        architecture = build.target.split("-", 1)[0]
        configured = build.env.get("VK_DRIVER_FILES")
        data = build.env.get("XDG_DATA_DIRS") or "/usr/local/share:/usr/share"
        roots = [build.env.get("XDG_DATA_HOME") or str(Path.home() / ".local/share"), *data.split(os.pathsep)]
        candidates = (Path(configured),) if configured else (
            Path(root) / "vulkan" / "icd.d" / name
            for root in roots if root for name in (f"lvp_icd.{architecture}.json", "lvp_icd.json")
        )
        icd = next((path for path in candidates if path.is_file() and path.stat().st_size), None)
        if icd is None:
            raise ValueError("Install software Vulkan or set VK_DRIVER_FILES to its ICD manifest")
        flags.append("--require-gpu-adapter")
        with tempfile.TemporaryDirectory(prefix="aevia-vulkan-", dir=build.scratch) as runtime:
            build.python("scripts/test_toolchain.py", cli, *flags,
                         env={"VK_DRIVER_FILES": str(icd), "XDG_RUNTIME_DIR": runtime})
    else:
        build.python("scripts/test_toolchain.py", cli, *flags)
    build.run(["node", "editors/test/lsp-smoke.js", lsp, "--initialize-only"])
    build.run(["node", "editors/test/dap-smoke.js", cli])
    build.run(["node", "editors/test/dap-smoke.js", cli, "--exception"])
    run_domain_plan(build, cli)


_RELEASE_FILES = (
    "LICENSE", "README.md", "README.zh-CN.md", "ARCHITECTURE.md", "CHANGELOG.md", "CHANGELOG.zh-CN.md", "SECURITY.md",
    "Aevia-Language-Specification.md", "Aevia-Language-Specification.html",
    "Aevia-Language-Specification.en.md", "Aevia-Language-Specification.en.html",
    "spec", "examples", "editors", "platform/README.md", "platform/install.sh", "platform/install.ps1",
    "platform/docs", "platform/infra", "platform/manuals", "platform/stdlib-docs",
)
_RELEASE_GUIDES = (
    "BAZEL.md", "BAZEL.zh-CN.md", "ARCHITECTURE.zh-CN.md", "SECURITY.zh-CN.md",
    "CONTRIBUTING.md", "CONTRIBUTING.zh-CN.md",
    "platform/README.zh-CN.md", "platform/Cargo.toml", "platform/crates/aevia-registry-web/examples",
)


def verify_release_archive(build, archive, *, require_guides=False, rssn_commit=None, expected_version=None):
    flags = ["--expected-target", build.target]
    if require_guides:
        flags.append("--require-build-guides")
    if rssn_commit is not None:
        flags.extend(("--expected-rssn-commit", rssn_commit))
    build.python("scripts/check_release_archive.py", archive, *flags)
    name = archive.stem if archive.suffix == ".zip" else archive.name.removesuffix(".tar.gz")
    distribution = name.removeprefix("aevia-").removesuffix(f"-{build.target}")
    if expected_version is None and not distribution.startswith("nightly-"):
        expected_version = distribution
    with tempfile.TemporaryDirectory(prefix="aevia-extract-", dir=build.scratch) as temp:
        if archive.suffix == ".zip":
            shutil.unpack_archive(archive, temp)
        else:
            shutil.unpack_archive(archive, temp, filter="data")
        directory = Path(temp) / name
        release_smoke(build, directory, expected_version=expected_version)
        cli, _ = bins(build, directory)
        build.run([cli, "--caps=fs", "--jobs", "1", "run", "--no-cache",
                   "examples/point_cloud_persistence.aev"], cwd=directory)
        if require_guides:
            for example in ("riemann_hilbert_jump", "sim_io_visualization"):
                build.run([cli, "--caps=", "--jobs", "1", "test", "--no-cache", f"examples/{example}.aev"],
                          cwd=directory)


def resolve_commit(build, checkout, revision):
    return build.run(
        ["git", "rev-parse", "--verify", "--end-of-options", f"{revision}^{{commit}}"],
        cwd=checkout, capture_output=True, text=True,
    ).stdout.strip()


def verify_release_inputs(build, aevia_commit, rssn_commit, toolchain, platform):
    for project, commit in (("aevia", aevia_commit), ("rssn", rssn_commit)):
        checkout = build.checkout(project)
        if resolve_commit(build, checkout, "HEAD") != commit:
            raise ValueError(f"{project} must be checked out at {commit} for this release")
        changes = build.run(
            ["git", "status", "--porcelain=v1", "--untracked-files=all"],
            cwd=checkout, capture_output=True, text=True,
        ).stdout
        if changes:
            raise ValueError(f"Create a clean {project} checkout for the release. Local changes:\n{changes}")
        tracked = set(build.run(
            ["git", "ls-files", "--cached", "-z"],
            cwd=checkout, capture_output=True, text=True,
        ).stdout.split("\0"))
        prefix = project + "/"
        untracked_inputs = sorted(
            path for path in build.inputs if path.startswith(prefix) and path.removeprefix(prefix) not in tracked
        )
        if untracked_inputs:
            raise ValueError(f"Release inputs must be tracked by Git: {', '.join(untracked_inputs)}")

    digests = source_digests(build.inputs)
    # Package actions have their own source mirror. Compare with the snapshots
    # actually staged for each build so an intervening checkout cannot relabel an artifact.
    for directory, expected in ((toolchain, digests), (platform, {"aevia": digests["aevia"]})):
        receipt = directory / _RELEASE_INPUTS
        if not receipt.is_file() or json.loads(receipt.read_text(encoding="utf-8")) != expected:
            raise ValueError(f"{directory} was not built from the selected release sources")


def verify_linux_release_abi(build, binaries):
    for binary in binaries:
        versions = build.run(
            ["readelf", "--version-info", "--wide", binary],
            capture_output=True, text=True, env={"LC_ALL": "C"},
        ).stdout
        # Weak version references do not prevent the loader from starting.
        strong = re.findall(r"\bName: GLIBC_(\d+(?:\.\d+)+)\s+Flags: none\b", versions)
        requirements = {tuple(map(int, version.split("."))) for version in strong}
        unsupported = sorted(version for version in requirements if version > _RELEASE_GLIBC)
        if unsupported:
            names = ", ".join("GLIBC_" + ".".join(map(str, version)) for version in unsupported)
            raise ValueError(f"{binary.name} requires {names}. Build the Linux release with the Ubuntu 24.04 ABI")


def verify_release_distribution(build, commit, distribution):
    manifest = build.run(["git", "show", f"{commit}:Cargo.toml"], cwd=build.workspace,
                         capture_output=True, text=True).stdout
    version = tomllib.loads(manifest)["workspace"]["package"]["version"]
    if distribution.startswith("nightly-"):
        try:
            date.fromisoformat(distribution.removeprefix("nightly-"))
        except ValueError as error:
            raise ValueError(f"{distribution} must contain a valid calendar date") from error
    elif distribution != version:
        raise ValueError(f"Distribution {distribution} must match the Aevia version {version} at {commit}")
    return version


def package_release(build, args, *, from_binaries=False):
    build.assert_runnable()
    parser = argparse.ArgumentParser(description="Package and verify a native Aevia distribution")
    parser.add_argument("--distribution", required=True)
    parser.add_argument("--rssn-commit", required=True)
    parser.add_argument("--source-commit", default="HEAD")
    parser.add_argument("--dist-dir", type=Path, default=Path("dist"))
    parser.add_argument("--registry-image", action="store_true")
    if from_binaries:
        parser.add_argument("--toolchain-bin", type=Path, required=True)
        parser.add_argument("--platform-bin", type=Path, required=True)
    options = parser.parse_args(args)
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?|nightly-\d{4}-\d{2}-\d{2}", options.distribution):
        parser.error("--distribution must be a release version or nightly-YYYY-MM-DD")
    if not re.fullmatch(r"[0-9a-f]{40}", options.rssn_commit):
        parser.error("--rssn-commit must be a 40-character Git commit")
    cwd = Path(os.getenv("BUILD_WORKING_DIRECTORY", str(build.workspace)))
    commit = resolve_commit(build, build.workspace, options.source_commit)
    version = verify_release_distribution(build, commit, options.distribution)
    if from_binaries:
        toolchain = (cwd / options.toolchain_bin).resolve()
        platform = (cwd / options.platform_bin).resolve()
        guides = build.run(
            ["git", "ls-tree", "--name-only", commit, "--", *_RELEASE_GUIDES],
            cwd=build.workspace, capture_output=True, text=True,
        ).stdout.splitlines()
    else:
        if (build.lto, build.codegen_units) != ("fat", "1"):
            raise ValueError("Run //:package_release with --config=release-max")
        toolchain, platform = build.extra
        verify_release_inputs(build, commit, options.rssn_commit, toolchain, platform)
        guides = _RELEASE_GUIDES
    out = (cwd / options.dist_dir).resolve()
    out.mkdir(parents=True, exist_ok=True)
    name = f"aevia-{options.distribution}-{build.target}"
    windows = build.target.endswith("-windows-msvc")
    linux = build.target.endswith(("-linux-gnu", "-linux-musl"))
    with_registry_image = options.registry_image
    ship_registry = linux and (with_registry_image or not from_binaries or build.target.startswith("x86_64-"))
    if with_registry_image and not linux:
        parser.error("--registry-image requires a native Linux distribution")
    suffix = ".exe" if windows else ""
    with tempfile.TemporaryDirectory(prefix="aevia-package-", dir=out) as temp:
        temporary = Path(temp)
        stage = temporary / name
        stage.mkdir()
        for directory, names in ((toolchain, ("aevia", "aevia-lsp")), (platform, ("aevia-pkg",))):
            for binary in names:
                shutil.copy2(directory / (binary + suffix), stage)
        if linux:
            shutil.copy2(platform / "aevia-playground", stage)
            if ship_registry:
                shutil.copy2(platform / "aevia-registry", stage)
            if not from_binaries:
                verify_linux_release_abi(build, sorted(stage.iterdir()))
        (stage / "RSSN-COMMIT").write_text(f"{options.rssn_commit}\n", encoding="ascii", newline="\n")
        sources = temporary / "sources.tar"
        with sources.open("wb") as stream:
            build.run(["git", "archive", "--format=tar", commit, "--", *_RELEASE_FILES, *guides],
                      cwd=build.workspace, stdout=stream)
        shutil.unpack_archive(sources, stage, filter="data")
        sources.unlink()
        archive = Path(shutil.make_archive(str(temporary / name), "zip" if windows else "gztar",
                                           root_dir=temporary, base_dir=name))
        with archive.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        checksum = archive.with_name(archive.name + ".sha256")
        checksum.write_text(f"{digest}  {archive.name}\n", encoding="ascii", newline="\n")
        verify_release_archive(build, archive, require_guides=not from_binaries or with_registry_image,
                               rssn_commit=options.rssn_commit, expected_version=version)
        if ship_registry:
            registry = temporary / "aevia-registry"
            shutil.copy2(platform / "aevia-registry", registry)
            registry_files = [registry]
            if with_registry_image:
                architecture = build.target.split("-", 1)[0].removesuffix("gc")
                libc_suffix = "-musl" if build.target.endswith("-musl") else ""
                variant = f"linux-{architecture}{libc_suffix}"
                image_archive = temporary / f"aevia-registry-{variant}.tar"
                registry_image_archive(build, ["--registry", str(registry), "--tag", f"aevia-registry:{variant}",
                                       "--archive", str(image_archive)])
                registry_files += [image_archive, image_archive.with_suffix(".tar.sha256")]
            registry_out = out / "registry"
            registry_out.mkdir(exist_ok=True)
            for item in registry_files:
                item.replace(registry_out / item.name)
        archive.replace(out / archive.name)
        checksum.replace(out / checksum.name)
    print(out / archive.name)


def registry_image_archive(build, args):
    build.assert_runnable()
    if not build.target.endswith(("-linux-gnu", "-linux-musl")):
        raise ValueError("The registry image requires a Linux build")
    parser = argparse.ArgumentParser(description="Package a Bazel-built registry binary in a Linux image")
    parser.add_argument("--registry", type=Path)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--archive", type=Path)
    options = parser.parse_args(args)
    caller = Path(os.getenv("BUILD_WORKING_DIRECTORY", str(build.workspace)))
    if options.registry:
        registry = (caller / options.registry).resolve(strict=True)
    else:
        directory, = build.extra
        registry = directory / "aevia-registry"
    platform = build.root / "platform"
    build_registry_image(build, registry, "docker", [options.tag])
    result = build.run(["docker", "run", "--rm", "--platform", registry_platform(build.target),
                        "--network=none", options.tag], cwd=platform,
                       capture_output=True, text=True, check=False)
    if result.returncode != 2 or "DATABASE_URL" not in (result.stdout + result.stderr):
        raise ValueError(f"Registry startup smoke failed ({result.returncode}):\n{result.stdout}{result.stderr}")
    if options.archive:
        archive = (caller / options.archive).resolve()
        archive.parent.mkdir(parents=True, exist_ok=True)
        build.run(["docker", "save", "--output", archive, options.tag], cwd=platform)
        archive_checksum(archive)


def registry_platform(target):
    architecture = target.split("-", 1)[0]
    return "linux/" + {"aarch64": "arm64", "x86_64": "amd64", "riscv64gc": "riscv64"}[architecture]


def build_registry_image(build, binary, engine, tags):
    if not binary.is_file():
        raise ValueError(f"Missing registry executable {binary}")
    if not build.target.endswith(("-linux-gnu", "-linux-musl")):
        raise ValueError("Build the registry executable for a Linux target before packaging it")
    base = "docker.io/library/alpine:3.23" if build.target.endswith("-musl") else "docker.io/library/debian:trixie-slim"
    platform = build.root / "platform"
    with tempfile.TemporaryDirectory(prefix="aevia-image-", dir=build.scratch) as directory:
        executable = Path(directory) / "aevia-registry"
        shutil.copyfile(binary, executable)
        executable.chmod(0o755)
        command = [engine, "build", "--file", platform / "infra/Containerfile.server",
                   "--target", "optimized-runtime", "--build-context", f"optimized={directory}",
                   "--platform", registry_platform(build.target), "--build-arg", f"RUNTIME_BASE={base}"]
        for tag in tags:
            command.extend(["--tag", tag])
        build.run([*command, platform], cwd=platform)


def registry_image(build, args):
    parser = argparse.ArgumentParser(description="Build an Aevia registry image with the selected executable")
    parser.add_argument("--binary", type=Path, help="use an executable built by Bazel")
    parser.add_argument("--engine", choices=("podman", "docker"), default="podman")
    parser.add_argument("--tag", action="append", required=True)
    options = parser.parse_args(args)
    if options.binary is not None:
        cwd = Path(os.getenv("BUILD_WORKING_DIRECTORY", str(build.workspace)))
        binary = (cwd / options.binary).resolve()
    elif build.extra:
        binary = build.extra[0] / "aevia-registry"
    else:
        raise ValueError("Pass --binary to registry_image_from_binary")
    build_registry_image(build, binary, options.engine, options.tag)


def registry_image_test(build):
    build.assert_native()
    tag = "localhost/aevia-registry:ci"
    build_registry_image(build, build.extra[0] / "aevia-registry", "docker", [tag])
    result = build.run(["docker", "run", "--rm", "--network=none", tag], check=False,
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    print(result.stdout, end="")
    if result.returncode != 2 or "DATABASE_URL" not in result.stdout:
        raise ValueError("the registry image did not start and report its missing database configuration")


def build_playground_image(build, cli, tag):
    if not cli.is_file():
        raise ValueError(f"Missing Aevia executable {cli}")
    with tempfile.TemporaryDirectory(prefix="aevia-playground-", dir=build.scratch) as directory:
        executable = Path(directory) / "aevia"
        shutil.copyfile(cli, executable)
        executable.chmod(0o755)
        containerfile = build.root / "platform/infra/Containerfile.playground"
        base = "docker.io/library/alpine:3.23" if build.target.endswith("-musl") else "docker.io/library/debian:trixie-slim"
        build.run(["podman", "build", "--file", containerfile, "--platform", registry_platform(build.target),
                   "--build-arg", f"RUNTIME_BASE={base}", "--tag", tag, directory])


def playground_image(build, args):
    parser = argparse.ArgumentParser(description="Build a playground image with the selected CLI")
    parser.add_argument("--aevia", type=Path, help="use a Linux CLI built by Bazel")
    parser.add_argument("--tag", required=True)
    options = parser.parse_args(args)
    if options.aevia is not None:
        cwd = Path(os.getenv("BUILD_WORKING_DIRECTORY", str(build.workspace)))
        cli = (cwd / options.aevia).resolve()
    elif build.extra:
        cli, _ = bins(build)
    else:
        raise ValueError("Pass --aevia to playground_image_from_binary")
    build_playground_image(build, cli, options.tag)


def playground_image_test(build):
    build.assert_native()
    cli, _ = bins(build)
    tag = "localhost/aevia-playground:ci"
    build_playground_image(build, cli, tag)
    build.python("platform/scripts/test_playground_worker.py",
                 "--worker", build.extra[1] / "aevia-playground", "--image", tag)


def doc_browser_test(build):
    build.assert_native()
    cli, _ = bins(build)
    chrome = next((path for name in ("google-chrome", "chromium", "chromium-browser")
                   if (path := shutil.which(name, path=build.env.get("PATH")))), None)
    if not chrome:
        raise ValueError("Install Chrome or Chromium on PATH for //:doc_browser_test")
    modules = build.workspace / "tools/doc-browser/node_modules"
    if not (modules / "playwright-core/package.json").is_file():
        raise ValueError("Run npm ci --prefix tools/doc-browser --ignore-scripts before //:doc_browser_test")
    with tempfile.TemporaryDirectory(dir=build.scratch) as temporary:
        root = build.root / "platform"
        build.cargo(["run", "-p", "aevia-registry-web", "--bin", "aevia-book-export",
                     "--", "--manuals", root / "manuals", "--out", Path(temporary) / "dist"], cwd=root)
        build.run(["node", "tools/doc-browser/check.cjs", chrome, cli, temporary],
                  env={"NODE_PATH": str(modules)})


def platform_test(build):
    build.assert_native()
    if not build.env.get("AEVIA_TEST_DATABASE_URL"):
        raise ValueError("AEVIA_TEST_DATABASE_URL is required for PostgreSQL integration tests")
    root = build.root / "platform"
    # Unix GnuPG agents may use filesystem sockets with a short path limit.
    scratch = build.env.get("AEVIA_GPG_TEMP_DIR")
    if not scratch:
        scratch = tempfile.gettempdir()
        if os.name != "nt" and len(os.fsencode(scratch)) > 50 and Path("/tmp").is_dir():
            scratch = "/tmp"
    with tempfile.TemporaryDirectory(prefix="aevia-gpg-", dir=scratch) as temporary:
        flags, overrides = cargo_profile(build, ["--all-features"])
        env = {**overrides, "GNUPGHOME": temporary, "AEVIA_REQUIRE_TEST_FIXTURES": "1"}
        build.run([
            "gpg", "--batch", "--pinentry-mode", "loopback", "--passphrase", "",
            "--quick-generate-key", "Aevia Bazel Test <test@aevia.invalid>", "ed25519", "cert", "1d",
        ], env=env)
        listing = build.run(["gpg", "--batch", "--with-colons", "--list-secret-keys"], env=env,
                            capture_output=True, text=True)
        fingerprint = next(line.split(":")[9] for line in listing.stdout.splitlines() if line.startswith("fpr:"))
        build.run([
            "gpg", "--batch", "--pinentry-mode", "loopback", "--passphrase", "",
            "--quick-add-key", fingerprint, "ed25519", "sign", "1d",
        ], env=env)
        try:
            build.cargo(["test", "--workspace", *flags], cwd=root, env=env)
            release = ["--release"] if "--release" in flags else []
            build.cargo(["test", *release, "-p", "aevia-registry-docs", "--no-default-features"], cwd=root, env=env)
        finally:
            build.run(["gpgconf", "--kill", "gpg-agent"], env=env, check=False)


def editors(build):
    build.python("editors/test/configs.py")
    if os.name != "nt":
        build.run(["bash", "-n", "editors/helix/scripts/install.sh"])
    else:
        ps = shutil.which("pwsh") or shutil.which("powershell")
        if ps:
            for ps1 in ("editors/helix/scripts/install.ps1", "platform/scripts/dev.ps1"):
                build.run([
                    ps, "-NoProfile", "-Command",
                    f"$e = $null; [void][System.Management.Automation.Language.Parser]::ParseFile('{(build.root / ps1)}', [ref]$null, [ref]$e); if ($e.Count) {{ $e | ForEach-Object {{ Write-Error $_ }}; exit 1 }}",
                ])
    build.python("editors/helix/test/test_install.py")
    tree = build.root / "editors/tree-sitter-aevia"
    build.run(["node", "--check", "grammar.js"], cwd=tree)
    if os.name == "nt":
        if shutil.which("cl"):
            build.run(["cl", "/nologo", "/Zs", "/I", "src", "src/parser.c", "src/scanner.c"], cwd=tree)
        elif shutil.which("cc"):
            build.run(["cc", "-std=c11", "-fsyntax-only", "-I", "src", "src/parser.c", "src/scanner.c"], cwd=tree)
    else:
        build.run(["cc", "-std=c11", "-fsyntax-only", "-I", "src", "src/parser.c", "src/scanner.c"], cwd=tree)
    if os.name != "nt" or shutil.which("vim"):
        build.run([
            "vim", "-Nu", "NONE", "-i", "NONE", "-n", "-es",
            "--cmd", f"set runtimepath^={build.root / 'editors/vim'}",
            "--cmd", "filetype plugin indent on", "--cmd", "syntax enable", "examples/symbolic.aev",
            "-c", "if &filetype !=# 'aevia' || &syntax !=# 'aevia' || exists(':AeviaRun') != 2 || exists(':AeviaTest') != 2 || exists(':AeviaRepl') != 2 | cquit | endif",
            "-c", "quit",
        ])
    if os.name != "nt" or shutil.which("emacs"):
        build.run([
            "emacs", "--batch", "-Q", "-l", "editors/emacs/aevia-mode.el", "examples/symbolic.aev",
            "--eval", "(unless (and (derived-mode-p 'aevia-mode) (commandp 'aevia-run-file) (commandp 'aevia-test-file) (commandp 'aevia-repl)) (error \"Aevia mode failed to register\"))",
        ])

def format_workspaces(build, args):
    if args not in ([], ["--check"]):
        raise ValueError("fmt accepts only --check")
    command = ["rustup", "run", "nightly", "cargo", "fmt", "--all", *args]
    if args:
        for workspace in (build.root, build.root / "platform"):
            build.run(command, cwd=workspace)
    else:
        with build.refresh(["aevia/crates/**/*.rs", "aevia/platform/crates/**/*.rs", "aevia/tools/**/*.rs"]):
            for workspace in (build.root, build.root / "platform"):
                build.run(command, cwd=workspace)


def platform_dev(build, args):
    if len(args) != 1 or args[0] not in ("up", "down", "reset", "run"):
        raise ValueError("platform_dev expects up, down, reset or run")
    script = str(build.root / "platform/scripts/dev_stack.py")
    env = {"AEVIA_DEV_PLATFORM": str(build.checkout("aevia") / "platform")}
    command = [sys.executable, script, *args]
    if args[0] != "run":
        build.run(command, env=env)
        return
    build.assert_native()
    build.cargo(
        ["build", "-p", "aevia-registry-server", "--bin", "aevia-registry", "--bin", "aevia-playground"],
        cwd=build.root / "platform",
    )
    suffix = ".exe" if "windows" in build.target else ""
    output = build.cargo_output()
    cli, _ = bins(build)
    command.extend([
        str(output / ("aevia-registry" + suffix)),
        "--playground",
        str(output / ("aevia-playground" + suffix)),
        "--aevia",
        str(cli),
    ])
    subprocess.run(command, env=build.env | env, check=True)


def zed_wasm(build):
    root = build.root / "editors/zed"
    build.cargo(["clippy", "--target", "wasm32-wasip2", "--all-targets", "--", "-D", "warnings"], cwd=root, target=False)
    build.cargo(["build", "--target", "wasm32-wasip2"], cwd=root, target=False)


def vscode_check(build):
    vscode = build.root / "editors/vscode"
    build.run(["npm", "ci", "--ignore-scripts"], cwd=vscode)
    build.run(["node", "--check", "extension.js"], cwd=vscode)
    build.run(["npm", "test"], cwd=vscode)
    build.run(["node", "-e", 'JSON.parse(require("node:fs").readFileSync("syntaxes/aevia.tmLanguage.json", "utf8"))'],
              cwd=vscode)


def editor_packages(build, args):
    parser = argparse.ArgumentParser(description="Package and verify Aevia editor extensions")
    parser.add_argument("--editor", choices=("all", "vscode"), default="all")
    parser.add_argument("output", type=Path, nargs="?", help="output directory (default: dist/editor-extensions)")
    options = parser.parse_args(args)
    vscode_check(build)
    vscode = build.root / "editors/vscode"
    jetbrains = build.root / "editors/jetbrains"
    with tempfile.TemporaryDirectory(dir=build.scratch) as temporary:
        destination = Path(temporary) / "extensions"
        destination.mkdir()
        build.run(["npm", "run", "package", "--", "--out", destination], cwd=vscode)
        if options.editor == "all":
            # Retry transient Maven Central / Gradle Plugin Portal rate limits (HTTP 429) in CI.
            for attempt in range(3):
                try:
                    build.run(["gradle", "--no-daemon", "--max-workers=2", "buildPlugin", "verifyPluginStructure"], cwd=jetbrains)
                    break
                except subprocess.CalledProcessError:
                    if attempt == 2:
                        raise
                    time.sleep(15 * (attempt + 1))
            for package in (jetbrains / "build/distributions").glob("*.zip"):
                shutil.copy2(package, destination)
        build.python("editors/test/packages.py", destination, "--editor", options.editor)
        if not os.getenv("TEST_TMPDIR"):
            if options.editor == "all":
                zed = build.root / "editors/zed"
                build.cargo(["build", "--release", "--target", "wasm32-wasip2"], cwd=zed, target=False, env={
                    "CARGO_PROFILE_RELEASE_OPT_LEVEL": "3",
                    "CARGO_PROFILE_RELEASE_LTO": build.lto,
                    "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": build.codegen_units,
                    "CARGO_PROFILE_RELEASE_INCREMENTAL": "false",
                })
                wasm = build.target_dir / "wasm32-wasip2/release/zed_aevia.wasm"
                if not wasm.is_file():
                    raise ValueError("Zed extension was not built as a WebAssembly component")
                with wasm.open("rb") as binary:
                    if binary.read(8) != b"\0asm\x0d\0\x01\0":
                        raise ValueError("Zed output is not a WebAssembly component")
                version = tomllib.loads((build.root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
                for editor in ("emacs", "helix", "kate", "sublime", "tree-sitter-aevia", "vim", "zed"):
                    directory = build.root / "editors" / editor
                    archive = destination / f"aevia-{editor}-{version}.zip"
                    with ZipFile(archive, "w", compression=ZIP_DEFLATED) as package:
                        for source in sorted(directory.rglob("*")):
                            relative = source.relative_to(directory)
                            if source.is_file() and not set(relative.parts) & {"target", "node_modules", "test", "extension.wasm"}:
                                package.write(source, relative.as_posix())
                        if editor == "zed":
                            package.write(wasm, "extension.wasm")
                    with ZipFile(archive) as package:
                        if not package.namelist() or package.testzip():
                            raise ValueError(f"Invalid editor package: {archive}")
            caller = Path(build.env.get("BUILD_WORKING_DIRECTORY", build.workspace))
            out = caller / options.output if options.output else build.workspace / "dist/editor-extensions"
            out.mkdir(parents=True, exist_ok=True)
            for package in list(destination.iterdir()):
                shutil.copy2(package, out)
                shutil.copy2(archive_checksum(package), out)


def contracts(build):
    cli, _ = bins(build)
    build.tool("aevia-stdlib-gen", "--check")
    build.tool("rssn-api-audit", "--codecs-check")
    with tempfile.TemporaryDirectory(dir=build.scratch) as directory:
        manifest = Path(directory) / "rssn-manifest.json"
        with manifest.open("wb") as stream:
            build.run([cli, "rssn", "--manifest-json"], stdout=stream)
        build.tool("rssn-api-audit", "--verify", "--manifest", manifest)
        build.tool("rssn-api-audit", "--domains-check", "--manifest", manifest)
    build.python("tools/check_stdlib_docs.py", "--aevia", cli)
    build.python("tools/bundle_spec.py", "--check")
    build.python("tools/check_manuals.py", "--aevia", cli)
    run_domain_plan(build, cli)


def refresh_stdlib(build):
    build.tool("aevia-stdlib-gen", "--write")


def refresh_stdlib_reference(build, args):
    parser = argparse.ArgumentParser(description="Refresh the checked-in standard library reference")
    parser.add_argument("--check", action="store_true", help="verify without updating the checkout")
    parser.add_argument("--aevia", type=Path, help="use an existing native CLI from the paired source")
    options = parser.parse_args(args)
    build.assert_native()
    if options.aevia is None:
        build.cargo(["build", "-p", "aevia-cli"])
        cli, _ = bins(build, build.cargo_output())
    else:
        cwd = Path(os.getenv("BUILD_WORKING_DIRECTORY", str(build.workspace)))
        cli = (cwd / options.aevia).resolve()
    if options.check:
        build.python("tools/check_stdlib_docs.py", "--aevia", cli)
    else:
        with build.refresh(["aevia/platform/stdlib-docs/*.md", "aevia/platform/stdlib-docs/stdlib-docs.json"]):
            build.python("tools/check_stdlib_docs.py", "--aevia", cli, "--write")


_BENCHMARK_COMMANDS = {
    "interp": ["bench", "-p", "aevia-core", "--bench", "interp"],
    "matmul": ["run", "-p", "aevia-std", "--release", "--example", "matmul_bench"],
    "startup": ["run", "-p", "aevia-rssn", "--profile", "profiling", "--example", "startup"],
    "startup-phases": ["test", "-p", "aevia-core", "--test", "startup",
                       "--", "--nocapture", "--exact", "startup_phases_are_profiled"],
    "tail-call": ["test", "-p", "aevia-core", "--test", "ir_tail",
                  "--", "--ignored", "--nocapture", "--exact", "bench_tail_call_step"],
    "dense-tensors": ["test", "--release", "-p", "aevia-core", "--test", "tensors_dense",
                      "--", "--ignored", "--nocapture", "--exact", "bench_dense_vs_boxed_100k"],
    "dense-matmul": ["test", "--release", "-p", "aevia-core", "--test", "tensors_dense",
                     "--", "--ignored", "--nocapture", "--exact", "bench_matmul_256"],
    "dense-axis": ["test", "-p", "aevia-core", "--test", "reductions_axis",
                   "--", "--nocapture", "--exact", "the_dense_axis_path_does_not_box_per_element"],
    "dense-minmax": ["test", "-p", "aevia-core", "--test", "reductions_minmax",
                     "--", "--nocapture", "--exact", "the_dense_scan_is_the_fast_path"],
    "cli": ["test", "-p", "aevia-cli", "--test", "cli", "--", "--exact",
            "bench_times_bench_functions_and_reports_failures"],
}
_BENCHMARK_SMOKE = ("tail-call", "cli")


def benchmark(build, args, *, ci=False):
    parser = argparse.ArgumentParser(description="Run Aevia performance benchmarks")
    if ci:
        parser.add_argument("--full", action="store_true", help="run every workload")
        options = parser.parse_args(args)
        workloads = _BENCHMARK_COMMANDS if options.full else _BENCHMARK_SMOKE
    else:
        parser.add_argument("workload", choices=tuple(_BENCHMARK_COMMANDS))
        workloads = (parser.parse_args(args).workload,)
    build.assert_runnable()
    for workload in workloads:
        print(f"Aevia benchmark {workload}", flush=True)
        env = None
        if workload == "dense-matmul":
            env = {"RAYON_NUM_THREADS": build.env.get("RAYON_NUM_THREADS", "2")}
        build.cargo(_BENCHMARK_COMMANDS[workload], env=env)


def profile(build, args):
    if not args:
        raise ValueError("Pass the Aevia command and its arguments after //:profile --")
    build.assert_native()
    if build.target not in ("x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu"):
        raise ValueError("The sampling profiler requires x86-64 Windows")
    build.cargo(["build", "-p", "aevia-prof", "--release"])
    executable = build.cargo_output("release") / "aevia-prof.exe"
    (toolchain,) = build.extra
    cwd = Path(os.getenv("BUILD_WORKING_DIRECTORY", str(build.workspace)))
    build.run([executable, toolchain / "aevia.exe", *args], cwd=cwd)


def rustdoc(build, *, platform):
    flags = ["--all-features"] if platform else []
    root = build.root / "platform" if platform else build.root
    diagnostics = ("broken_intra_doc_links", "private_intra_doc_links", "redundant_explicit_links")
    build.cargo(["doc", "--workspace", *flags, "--no-deps", "--keep-going"], cwd=root,
                env={"RUSTDOCFLAGS": " ".join(f"-D rustdoc::{lint}" for lint in diagnostics)})


def dispatch(build, workflow, args):
    if workflow in ("toolchain", "toolchain_minimal", "toolchain_profiling",
                    "platform_cli", "platform_binaries", "registry_server"):
        artifacts(build, workflow)
    elif workflow == "registry-image":
        registry_image(build, args)
    elif workflow == "registry-image-test":
        registry_image_test(build)
    elif workflow == "postgres-image":
        infra = build.root / "platform/infra"
        build.run(["podman", "build", "--file", infra / "Containerfile.postgres",
                   "--tag", "localhost/aevia/postgres:18-trixie", infra])
    elif workflow == "playground-image-test":
        playground_image_test(build)
    elif workflow == "playground-image":
        playground_image(build, args)
    elif workflow in ("package-release", "package-release-from-binaries"):
        package_release(build, args, from_binaries=workflow.endswith("-from-binaries"))
    elif workflow == "release-inputs-test":
        module_paths = [str(Path(__file__).absolute().parent), sys.path[0]]
        build.python("scripts/test_release_inputs.py", env={"PYTHONPATH": os.pathsep.join(module_paths)})
    elif workflow == "release-smoke":
        parser = argparse.ArgumentParser(description="Verify an Aevia release archive or staged binaries")
        source = parser.add_mutually_exclusive_group(required=True)
        source.add_argument("--archive", type=Path)
        source.add_argument("--bin-dir", type=Path)
        parser.add_argument("--rssn-commit", help="expected RSSN source commit for the archive")
        inputs = parser.parse_args(args)
        if inputs.rssn_commit is not None:
            if inputs.archive is None:
                parser.error("--rssn-commit requires --archive")
            if not re.fullmatch(r"[0-9a-f]{40}", inputs.rssn_commit):
                parser.error("--rssn-commit must be a 40-character Git commit")
        cwd = Path(os.getenv("BUILD_WORKING_DIRECTORY", str(build.workspace)))
        if inputs.archive:
            verify_release_archive(build, (cwd / inputs.archive).resolve(), rssn_commit=inputs.rssn_commit)
        else:
            release_smoke(build, (cwd / inputs.bin_dir).resolve())
    elif workflow in ("benchmark", "benchmark-ci"):
        benchmark(build, args, ci=workflow == "benchmark-ci")
    elif workflow == "profile":
        profile(build, args)
    elif workflow == "check":
        build.cargo(["check", *(args or ["--workspace", "--all-targets"])])
    elif workflow == "fmt":
        format_workspaces(build, build.settings["build"] + args)
    elif workflow in ("rustdoc", "platform-rustdoc"):
        rustdoc(build, platform=workflow == "platform-rustdoc")
    elif workflow == "profiler-clippy":
        build.cargo(["clippy", "-p", "aevia-prof", "--all-targets", "--", "-D", "warnings"])
    elif workflow == "platform-dev":
        platform_dev(build, args)
    elif workflow in ("clippy", "platform-clippy"):
        root = build.root / "platform" if workflow == "platform-clippy" else build.root
        build.cargo(["clippy", "--workspace", "--all-targets", "--all-features", "--", "-D", "warnings"], cwd=root)
    elif workflow == "rust-tests":
        build.assert_runnable()
        flags, overrides = cargo_profile(build, build.settings["build"])
        if "--all-features" in flags or "--all-features" in args:
            verify_kernel_features(build)
        build.rust_workspace_tests(["--workspace", *flags], args, env=overrides)
    elif workflow == "platform-doc-browser":
        doc_browser_test(build)
    elif workflow == "platform-test":
        platform_test(build)
    elif workflow == "platform-unit":
        build.cargo(["test", "--workspace", *args], cwd=build.root / "platform")
    elif workflow == "platform-scripts":
        build.python("platform/scripts/test_dev.py")
        build.python("platform/scripts/test_deploy.py")
    elif workflow == "editors":
        editors(build)
    elif workflow == "editor-kate":
        build.python("editors/kate/test/check_strings.py", *args)
    elif workflow == "editor-zed-runnables":
        build.python("editors/zed/test/check_runnables.py", *args)
    elif workflow == "editor-zed-wasm":
        zed_wasm(build)
    elif workflow == "editor-protocol":
        build.assert_native()
        cli, lsp = bins(build)
        build.run(["node", "editors/test/lsp-smoke.js", lsp])
        build.run(["node", "editors/test/dap-smoke.js", cli])
        build.run(["node", "editors/test/dap-smoke.js", cli, "--exception"])
    elif workflow == "editor-vscode":
        vscode_check(build)
    elif workflow == "editor-packages":
        editor_packages(build, args)
    elif workflow == "toolchain-test":
        build.assert_native()
        cli, _ = bins(build)
        build.python("platform/scripts/test_installers.py", "--aevia", cli)
        build.python("scripts/test_toolchain.py", cli)
    elif workflow == "attributions-check":
        build.python("tools/check_attributions.py")
    elif workflow == "refresh-attributions":
        with build.refresh(["aevia/ATTRIBUTIONS.md", "aevia/platform/ATTRIBUTIONS.md"]):
            build.python("tools/check_attributions.py", "--write")
    elif workflow == "contracts":
        build.assert_native()
        contracts(build)
    elif workflow == "doc-snippets":
        build.assert_native()
        cli, _ = bins(build)
        build.python("tools/check_doc_snippets.py", "--aevia", cli, *args)
    elif workflow == "fuzz-aevi-cache-smoke":
        build.cargo(["test", "-p", "aevia-core", "--test", "disk_cache", "aevi_cache_roundtrip_fuzz_smoke"])
    elif workflow == "fuzz-aevi-cache":
        build.cargo(["+nightly", "fuzz", "run", "aevi_cache_roundtrip", "--", *(args or ["-max_total_time=30"])], cwd=build.root / "fuzz")
    elif workflow == "rssn-api-audit":
        build.assert_runnable()
        options = list(args or ["--verify"])
        if len(options) == 3 and options[1] == "--manifest":
            cwd = Path(os.getenv("BUILD_WORKING_DIRECTORY", str(build.workspace)))
            options[2] = str((cwd / options[2]).resolve())
        with redirect_stdout(sys.stderr):
            build.tool("rssn-api-audit", *options)
    elif workflow == "refresh-kernel":
        build.assert_native()
        with build.refresh([*GENERATED, "aevia/tools/rssn-api-audit/inventory.tsv",
                            "aevia/tools/rssn-api-audit/RSSN-COVERAGE.md",
                            "aevia/crates/aevia-std/stdlib/**/*.aev",
                            "aevia/crates/aevia-std/src/stdlib_table.rs"]):
            generate_contracts(build, "write")
            build.tool("rssn-api-audit", "--write-checked")
            refresh_stdlib(build)
            build.cargo(["test", "-p", "aevia-rssn", "--test", "domains"], env={"AEVIA_BLESS": "1"})
    elif workflow == "refresh-stdlib":
        with build.refresh(["aevia/crates/aevia-std/stdlib/**/*.aev", "aevia/crates/aevia-std/src/stdlib_table.rs"]):
            refresh_stdlib(build)
    elif workflow == "refresh-stdlib-reference":
        refresh_stdlib_reference(build, args)
    elif workflow == "refresh-spec":
        with build.refresh(["aevia/Aevia-Language-Specification*"]):
            build.python("tools/bundle_spec.py", *args)
    elif workflow == "cli":
        build.assert_native()
        cli, _ = bins(build)
        # Keep the runner's command trace off the CLI's stdout.
        with redirect_stdout(sys.stderr):
            build.run([cli, *args], cwd=Path(os.getenv("BUILD_WORKING_DIRECTORY", str(build.workspace))))
    else:
        raise ValueError(f"unknown Aevia workflow: {workflow}")
