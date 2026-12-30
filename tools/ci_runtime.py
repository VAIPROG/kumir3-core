"""Build once per host and run native compiler tests against the shipped rlibs."""
import json
import os
from pathlib import Path
import shutil
import subprocess
from contextlib import ExitStack

from package_runtime import ROOT, stage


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
    stage(runtime)
    flags = ["--release", "--workspace", "--locked"]
    subprocess.run(["cargo", "build", *flags], check=True)
    if os.environ.get("SKIP_TESTS") == "true":
        return
    messages = subprocess.check_output([
        "cargo", "test", *flags, "--no-run", "--message-format=json-render-diagnostics",
    ])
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
