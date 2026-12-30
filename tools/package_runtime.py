"""Stage the host Rust runtime next to kumir3-compiler; run from the repo root."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from check_api import exercise
from check_routes import exercise_routes


ROOT = Path(__file__).resolve().parents[1]
EXE = ".exe" if os.name == "nt" else ""


def stage(runtime):
    # Release binaries use LTO and stripping. Libraries passed to rustc later
    # must retain machine code and Rust metadata, so build them separately.
    env = dict(os.environ, CARGO_PROFILE_RELEASE_LTO="off",
               CARGO_PROFILE_RELEASE_STRIP="none")
    messages = subprocess.check_output([
        "cargo", "build", "--release", "--locked", "-p", "shared",
        "--message-format=json-render-diagnostics",
    ], cwd=ROOT, env=env)
    stage_artifacts(runtime, messages)


def stage_artifacts(runtime, messages, packages=None):
    runtime.mkdir()
    for line in messages.splitlines():
        event = json.loads(line)
        if event["reason"] != "compiler-artifact":
            continue
        if packages is not None and event["package_id"] not in packages:
            continue
        macros = "proc-macro" in event["target"]["kind"]
        for file in map(Path, event["filenames"]):
            if file.suffix != ".rlib" and not (
                macros and file.suffix in {".so", ".dll", ".dylib"}
            ):
                continue
            shutil.copy2(file, runtime)
            package = Path(event["manifest_path"]).parent
            if package == ROOT / "shared":
                continue
            for notice in package.iterdir():
                if notice.is_file() and notice.name.upper().startswith(
                    ("LICENSE", "COPYING", "NOTICE", "COPYRIGHT")
                ):
                    dest = runtime / "licenses" / package.name
                    dest.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(notice, dest)
    if not (runtime / "libshared.rlib").is_file():
        raise RuntimeError("Cargo did not produce libshared.rlib")
    (runtime / "toolchain.txt").write_bytes(
        subprocess.check_output(["rustc", "-vV"], cwd=ROOT)
    )


def smoke_test(dist):
    compiler = dist / ("kumir3-compiler" + EXE)
    env = os.environ.copy()
    env.pop("KUMIR3_CORE", None)
    env["RUSTUP_TOOLCHAIN"] = subprocess.check_output(
        ["rustc", "-V"], cwd=ROOT, encoding="utf8"
    ).split()[1]
    with tempfile.TemporaryDirectory(prefix="kumir kit ") as tmp:
        work = Path(tmp)
        env["CARGO_HOME"] = str(work / "empty")
        api = work / ("api" + EXE)
        subprocess.run([compiler, ROOT / "examples/backend/api.kum", "-o", api],
                       cwd=work, env=env, check=True, timeout=120)
        exercise([api])
        routes = work / ("routes" + EXE)
        subprocess.run([compiler, ROOT / "examples/backend/routes.kum", "-o", routes],
                       cwd=work, env=env, check=True, timeout=120)
        exercise_routes([routes])
        for example, expected in [
            ("use_test_library.kum",
             "Тестирование пользовательской библиотеки:\n\nудвоить(5) = 10\nутроить(3) = 9\n"
             "сумма_чисел(10, 20) = 30\nфакториал(5) = 120"),
            ("set/search.kum", "да да\nнет нет\nда да\nда 6\nда 1 0\n1 да 0\nнет 0 0\nда 99\nнет 8"),
            ("set/type_checks.kum", "да да нет\nда да нет\nда да нет\nтаб лит цел вещ лог сим"),
            ("tasks/channels.kum", "да\nнет\n42\nда\n42\nда"),
            ("tasks/queue.kum", "обе в очереди\nстарт 3\nстарт 4\n16\n9"),
            ("tasks/parallel.kum", "50005000\n37502500"),
            ("tasks/nested.kum", "начало\nотметка\nпосле уступки\nвнутри\n41"),
            ("corpus/2-tipy/tablicy/kub.kum", "77"),
            ("set/sockets.kum", "4\nёж\n2\nok\n8\nтест\n4\npong"),
        ]:
            binary = work / (Path(example).stem + EXE)
            subprocess.run([compiler, ROOT / "examples" / example, "-o", binary],
                           cwd=work, env=env, check=True, timeout=120)
            result = subprocess.check_output([binary], cwd=work, env=env,
                                             encoding="utf8", timeout=30)
            if result.strip() != expected:
                raise RuntimeError(f"{example}: {result!r}")


if __name__ == "__main__":
    dist = Path(sys.argv[1]).resolve()
    if "--smoke-only" not in sys.argv[2:]:
        stage(dist / "runtime")
    smoke_test(dist)
