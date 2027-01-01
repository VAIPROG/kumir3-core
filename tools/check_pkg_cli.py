"""Exercise the standalone package manager and both engines from an empty workspace."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def main(pkg, interpreter, compiler):
    with tempfile.TemporaryDirectory(prefix="kumir pkg ") as tmp:
        root = Path(tmp)
        app = root / "app"

        def run(*args, cwd=root, fail=False):
            result = subprocess.run(args, cwd=cwd, capture_output=True, encoding="utf8", timeout=120)
            if bool(result.returncode) != fail:
                raise AssertionError((args, result.returncode, result.stderr))
            return result.stdout.strip()

        assert run(pkg, "--version").startswith("kumir3-pkg ")
        run(pkg, "new", "../bad", fail=True)
        run(pkg, "new", "числа")
        run(pkg, "new", "числа", fail=True)
        assert run(interpreter, "числа/examples/demo.kum") == "42"
        run(pkg, "new", "app", "--bin")
        assert run(interpreter, "main.kum", cwd=app) == "Привет, мир!"
        run(pkg, "init", "again", cwd=app, fail=True)
        run(pkg, "add", "числа", "../числа", cwd=app)
        (app / "main.kum").write_text('использовать "числа"\nвывод удвоить(21)\n', encoding="utf8")
        run(pkg, "lock", cwd=app)
        run(pkg, "check", "--locked", cwd=app)
        run(compiler, "pkg", "check", "--locked", cwd=app)
        run(pkg, "install", "--offline", cwd=app)
        assert run(interpreter, "main.kum", cwd=app) == "42"
        exe = app / ("demo.exe" if os.name == "nt" else "demo")
        run(compiler, "main.kum", "-o", exe, cwd=app)
        assert run(exe) == "42"
        ws = (pkg, "ws")
        manifest = root / "kumir.toml"
        run(*ws, "init", "app", "./app", fail=True)
        run(*ws, "init", "app", "../outside", fail=True)
        assert not manifest.exists()
        run(*ws, "init", "числа", "app")
        original_ws = manifest.read_bytes()
        run(*ws, "init", "app", fail=True)
        assert manifest.read_bytes() == original_ws
        listing = run(compiler, "pkg", "workspace", "list").splitlines()
        assert [row.split()[0] for row in listing] == ["числа", "app"]
        run(*ws, "check")
        run(*ws, "check", "--locked", fail=True)
        run(*ws, "lock")
        run(*ws, "check", "--locked")
        assert not (root / "kumir.lock").exists()
        lib = root / "числа"
        before = (lib / "kumir.lock").read_bytes()
        with (lib / "kumir.toml").open("a", encoding="utf8") as f:
            f.write("# changed\n")
        main_manifest = (app / "kumir.toml").read_bytes()
        (app / "kumir.toml").write_bytes(main_manifest + b'missing = { path = "../missing" }\n')
        run(*ws, "lock", fail=True)
        assert (lib / "kumir.lock").read_bytes() == before
        (app / "kumir.toml").write_bytes(main_manifest)
        run(*ws, "check", "--locked", fail=True)
        run(*ws, "lock")
        run(*ws, "check", "--locked")
        manifest.write_text('["рабочее_пространство"]\nmembers=["app","absent"]\nexclude=["./absent"]', encoding="utf8")
        assert len(run(*ws, "list").splitlines()) == 1
        for invalid in ('["app", 42]', '[""]', '["absent"]', '[]'):
            manifest.write_text("[workspace]\nmembers=" + invalid, encoding="utf8")
            run(*ws, "check", fail=True)
        duplicate = root / "duplicate"
        duplicate.mkdir()
        (duplicate / "kumir.toml").write_bytes(main_manifest)
        manifest.write_text('[workspace]\nmembers=["app","duplicate"]', encoding="utf8")
        run(*ws, "list", fail=True)
        if os.name != "nt":
            with tempfile.TemporaryDirectory() as outside:
                run(pkg, "init", "external", cwd=outside)
                (root / "escape").symlink_to(outside, target_is_directory=True)
                manifest.write_text('[workspace]\nmembers=["escape"]', encoding="utf8")
                run(*ws, "lock", fail=True)
                assert not (Path(outside) / "kumir.lock").exists()
        manifest.write_text('[package]\nname="top"\n[workspace]\nmembers=[".","app"]', encoding="utf8")
        assert run(*ws, "list").split()[0] == "top"
        manifest.write_bytes(original_ws)

        legacy = root / "existing"
        legacy.mkdir()
        src = legacy / "моя программа.kum"
        src.write_text('вывод 42\n', encoding="utf8")
        original = src.read_bytes()
        (legacy / ".git").mkdir()
        for bad in ("../app/main.kum", "absent.kum", str(src)):
            run(pkg, "init", "old", "--from", bad, cwd=legacy, fail=True)
            assert not (legacy / "kumir.toml").exists()
        run(pkg, "init", "old", "--bin", "--from", src.name, cwd=legacy)
        manifest = (legacy / "kumir.toml").read_bytes()
        run(pkg, "init", "again", "--from", src.name, cwd=legacy, fail=True)
        assert src.read_bytes() == original and (legacy / "kumir.toml").read_bytes() == manifest
        russian = manifest.replace(b"[dependencies]", '["зависимости"]'.encode())
        assert russian != manifest
        (legacy / "kumir.toml").write_bytes(russian)
        alias = (pkg, "add", "числа", "../числа", "--alias", "math", "--require")
        run(*alias, "9.0.0", cwd=legacy, fail=True)
        assert (legacy / "kumir.toml").read_bytes() == russian
        run(*alias, "0.1.0", cwd=legacy)
        assert "[dependencies]" not in (legacy / "kumir.toml").read_text(encoding="utf8")
        assert run(pkg, "list", cwd=legacy).split()[:2] == ["math", "числа"]
        (legacy / "test.kum").write_text('использовать "math"\nвывод удвоить(21)\n', encoding="utf8")
        assert run(interpreter, "test.kum", cwd=legacy) == "42"
        run(pkg, "remove", "math", cwd=legacy)
        assert run(pkg, "list", cwd=legacy) == ""
        run(pkg, "add", "числа", "../числа", cwd=legacy)
        run(pkg, "check", cwd=legacy)
        existing_lib = root / "existing_lib"
        existing_lib.mkdir()
        (existing_lib / "math.kum").write_bytes((root / "числа/src/lib.kum").read_bytes())
        run(pkg, "init", "oldmath", "--from", "math.kum", cwd=existing_lib)
        run(pkg, "add", "oldmath", "../existing_lib", cwd=app)
        run(pkg, "check", cwd=app)
        for folder, flags in [("lib", []), ("client", ["--bin"])]:
            dest = root / folder
            dest.mkdir()
            run(pkg, "init", folder, *flags, cwd=dest)
            run(pkg, "check", cwd=dest)


if __name__ == "__main__":
    main(*(Path(arg).resolve() for arg in sys.argv[1:]))
