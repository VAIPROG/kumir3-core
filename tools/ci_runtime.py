"""Build once per host and run native compiler tests against the shipped rlibs."""
import json
import os
from pathlib import Path
import shutil
import subprocess
from contextlib import ExitStack

from package_runtime import ROOT, stage_artifacts


def runtime_packages():
    """Keep the runtime closure without shipping the CLI or its UI dependencies."""
    rust = subprocess.check_output(["rustc", "-vV"], text=True)
    host = next(line.split()[1] for line in rust.splitlines() if line.startswith("host:"))
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", host,
    ]))
    graph = {node["id"]: node["deps"] for node in metadata["resolve"]["nodes"]}
    todo = [next(p["id"] for p in metadata["packages"]
                 if Path(p["manifest_path"]).parent == ROOT / "shared")]
    seen = set()
    while todo:
        package = todo.pop()
        if package not in seen:
            seen.add(package)
            todo.extend(dep["pkg"] for dep in graph[package]
                        if any(kind["kind"] is None for kind in dep["dep_kinds"]))
    return seen


def test_dirs(messages):
    # Cargo may place each integration test in its own hashed directory.
    dirs = set()
    for line in messages.splitlines():
        artifact = json.loads(line)
        if (artifact["reason"] == "compiler-artifact"
                and artifact["executable"]
                and Path(artifact["manifest_path"]).parent == ROOT / "compiler"):
            dirs.add(Path(artifact["executable"]).parent)
    if not dirs:
        raise RuntimeError("No compiler test executables found")
    return dirs


def run():
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    runtime = dist / "runtime"
    skip = os.environ.get("SKIP_TESTS") == "true"
    flags = ["--release", "--workspace", "--locked"]
    targets = [] if skip else ["--lib", "--bins", "--tests"]
    # One feature resolution for shared, both CLIs, the compiler and test binaries.
    messages = subprocess.check_output([
        "cargo", "build", *flags, *targets, "--message-format=json-render-diagnostics",
    ])
    stage_artifacts(runtime, messages, runtime_packages())
    if skip:
        return
    with ExitStack() as stack:
        for directory in test_dirs(messages):
            # Do not replace an existing runtime or leave it in the build cache.
            kit = directory / "runtime"
            kit.mkdir()
            stack.callback(shutil.rmtree, kit)
            for lib in runtime.iterdir():
                if lib.is_file():
                    os.link(lib, kit / lib.name)
        subprocess.run(["cargo", "nextest", "run", "--cargo-profile", "release",
                        "--workspace", "--locked"], check=True)
    subprocess.run(["cargo", "test", "--doc", *flags], check=True)


if __name__ == "__main__":
    run()
