"""Cross-engine checks for nested imports. Run with interpreter and compiler paths."""
from pathlib import Path
import os
import shutil
import subprocess
import sys
import tempfile


def check_graph(interpreter, compiler):
    interpreter, compiler = Path(interpreter).resolve(), Path(compiler).resolve()
    with tempfile.TemporaryDirectory(prefix="kumir modules ") as tmp:
        root = Path(tmp)
        app = root / "app"
        folder = app / "части"
        project = app / "общая библиотека"
        folder.mkdir(parents=True)
        project.mkdir()
        manifest = project / "kumir.toml"
        manifest.write_text("[package]\nname='common'\nmain='base.kum'\n", encoding="utf8")
        base = project / "base.kum"
        body = "алг цел основа\nнач\nзнач := 21\nкон\n"
        base.write_text(body, encoding="utf8")
        main = app / "main.kum"
        main.write_text('подключить "части/a.kum"\nиспользовать "части/b.kum"\n'
                        'вывод левый() + правый()\n', encoding="utf8")
        for file, name, suffix in [("a", "левый", ""), ("b", "правый", "/base.kum")]:
            (folder / f"{file}.kum").write_text(
                f'подключить "../общая библиотека{suffix}"\n'
                f"алг цел {name}\nнач\nзнач := основа()\nкон\n", encoding="utf8")
        exe = root / ("answer.exe" if os.name == "nt" else "answer")

        def run(*cmd, error=None):
            result = subprocess.run(cmd, cwd=root, capture_output=True, encoding="utf8", timeout=120)
            if error is None:
                result.check_returncode()
            elif result.returncode == 0 or error not in result.stderr:
                raise AssertionError((cmd, result.returncode, result.stderr))
            return result

        run(compiler, main, "-o", exe)
        for result in [run(interpreter, main), run(exe)]:
            if result.stdout != "42\n" or result.stderr:
                raise AssertionError((result.stdout, result.stderr))

        for path in (manifest, base):
            before = path.read_bytes()
            run(compiler, main, "-t", "ir", "-o", path, error="исходный файл")
            if path.read_bytes() != before:
                raise AssertionError(path)

        for source, message in [
            ('подключить "../части/a.kum"\n' + body, "Циклический импорт"),
            (body.replace("основа", "левый"), "конфликт имени"),
            ('подключить "missing.kum"\n' + body, "missing.kum"),
        ]:
            base.write_text(source, encoding="utf8")
            for cmd in [(interpreter, main), (compiler, main, "-t", "ir")]:
                result = run(*cmd, error=message)
                if message == "Циклический импорт":
                    trace = result.stderr.split(message, 1)[1]
                    if trace.count("a.kum") != 2 or "base.kum" not in trace:
                        raise AssertionError(trace)

        # Same private name in two independent packages, including recursive calls.
        for name, public, number in [("one", "первый_ответ", 20), ("two", "второй_ответ", 22)]:
            package = app / name
            package.mkdir()
            (package / "kumir.toml").write_text(
                f"[package]\nname='{name}'\nexports=['{public}']\n", encoding="utf8")
            (package / "lib.kum").write_text(
                f"алг цел {public}\nнач\nзнач := помощник(2)\nкон\n"
                "алг цел помощник(цел n)\nнач\nесли n = 0 то\n"
                f"знач := {number}\nиначе\nзнач := помощник(n-1)\nвсе\nкон\n",
                encoding="utf8")
        imports = 'подключить "./one"\nподключить "./two"\n'
        main.write_text(imports + "вывод первый_ответ() + второй_ответ()\n", encoding="utf8")
        run(compiler, main, "-o", exe)
        for result in [run(interpreter, main), run(exe)]:
            if result.stdout != "42\n" or result.stderr:
                raise AssertionError((result.stdout, result.stderr))

        for exports, call, error in [
            ("['первый_ответ']", "помощник(0)", "помощник"),
            ("[]", "первый_ответ()", "первый_ответ"),
            ("['опечатка']", "1", "exports"),
            ("['первый_ответ','первый_ответ']", "1", "exports"),
        ]:
            (app / "one/kumir.toml").write_text(f"[package]\nexports={exports}\n", encoding="utf8")
            main.write_text(imports + f"вывод {call}\n", encoding="utf8")
            run(interpreter, main, error=error)
            run(compiler, main, "-t", "rust", error=error)

        # Public names can coincide when projects have distinct aliases.
        for name, value in [("one", 20), ("two", 22)]:
            (app / name / "kumir.toml").write_text(
                "[package]\nexports=['итог', 'счёт', 'изменить']\n", encoding="utf8")
            (app / name / "lib.kum").write_text(
                "алг изменить(аргрез цел x)\nнач\nx := x + 1\nкон\n"
                "алг цел итог\nнач\nзнач := счёт(2)\nкон\n"
                "алг цел счёт(цел n)\nнач\nесли n = 0 то\nзнач := основа()\n"
                "иначе\nзнач := счёт(n-1)\nвсе\nкон\n"
                f"алг цел основа\nнач\nзнач := {value}\nкон\n", encoding="utf8")
        aliases = 'подключить "./one" как А\nиспользовать "./two" как Б\n'
        main.write_text(aliases + "вывод А.итог() + Б::итог()\nвывод А::итог() + Б.итог()\n"
                        "цел x := 1\nА.изменить(x)\nвывод x\nБ::изменить(x)\nвывод x\n",
                        encoding="utf8")
        run(compiler, main, "-o", exe)
        for result in [run(interpreter, main), run(exe)]:
            if result.stdout != "42\n42\n2\n3\n" or result.stderr:
                raise AssertionError((result.stdout, result.stderr))
        # A nested full import still needs the ordinary name of an aliased leaf.
        (app / "parent.kum").write_text(
            'подключить "./one"\nалг цел из_родителя\nнач\nзнач := итог()\nкон\n', encoding="utf8")
        main.write_text(aliases + 'подключить "./parent.kum"\nвывод из_родителя() + Б.итог()\n',
                        encoding="utf8")
        run(compiler, main, "-o", exe)
        for result in [run(interpreter, main), run(exe)]:
            if result.stdout != "42\n" or result.stderr:
                raise AssertionError((result.stdout, result.stderr))
        for code, diagnostic in [
            (aliases + "вывод итог()", "итог"),
            (aliases + "вывод А::основа()", "основа"),
            (aliases.replace("как Б", "как А") + "вывод 1", "псевдонима"),
        ]:
            main.write_text(code + "\n", encoding="utf8")
            run(interpreter, main, error=diagnostic)
            run(compiler, main, "-t", "rust", error=diagnostic)

        selected = ('подключить "./one": итог\n'
                    'подключить "./one": изменить\n'
                    'использовать "./two": итог, изменить как Б\n')
        main.write_text(selected + "цел x := 0\nизменить(x)\nБ.изменить(x)\n"
                        "вывод итог() + Б::итог()\nвывод x\n", encoding="utf8")
        run(compiler, main, "-o", exe)
        for result in [run(interpreter, main), run(exe)]:
            if result.stdout != "42\n2\n" or result.stderr:
                raise AssertionError((result.stdout, result.stderr))
        for code, diagnostic in [
            ('подключить "./one": итог как А\nподключить "./one": счёт\nвывод А::счёт(1)', "счёт"),
            (selected + "вывод счёт(1)", "счёт"),
            (selected + "вывод Б::счёт(1)", "счёт"),
            ('подключить "./one": основа', "нет публичного алгоритма"),
            ('подключить "./one": опечатка', "нет публичного алгоритма"),
            ('подключить "./one": итог, итог', "повтор имени"),
            (selected + 'подключить "./two": итог', "конфликт имени"),
        ]:
            main.write_text(code + "\nвывод 1\n", encoding="utf8")
            run(interpreter, main, error=diagnostic)
            run(compiler, main, "-t", "rust", error=diagnostic)

        # The package CLI edits the project root. The script lives two directories below it.
        owner = root / "kumir.toml"
        owner.write_text("# keep me\n[package]\nname='demo'\n", encoding="utf8")
        package = root / "local libs" / "math"
        package.mkdir(parents=True)
        spec = package / "kumir.toml"
        spec.write_text("[package]\nname='math'\nversion='1.0.0'\nexports=['удвоить']\n", encoding="utf8")
        lib = package / "lib.kum"
        lib.write_text("алг цел удвоить(цел x)\nнач\nзнач := x * 2\nкон\n", encoding="utf8")
        run(compiler, "pkg", "add", "math", "local libs/math")
        saved = owner.read_bytes()
        if b"# keep me" not in saved or "math ->" not in run(compiler, "pkg", "check").stdout:
            raise AssertionError(saved)
        run(compiler, "pkg", "add", "math", "missing", error="уже существует")
        run(compiler, "pkg", "add", "demo", ".", error="самого проекта")
        run(compiler, "pkg", "add", "bad", "local libs/math", error="ожидался пакет")
        if owner.read_bytes() != saved:
            raise AssertionError("failed add changed manifest")
        script = folder / "pkg.kum"
        script.write_text('подключить "math": удвоить как М\nвывод М.удвоить(21)\n', encoding="utf8")
        run(compiler, script, "-o", exe)
        for result in [run(interpreter, script), run(exe)]:
            if result.stdout != "42\n" or result.stderr:
                raise AssertionError((result.stdout, result.stderr))
        for protected in (owner, spec, lib):
            run(compiler, script, "-t", "rust", "-o", protected, error="исходный файл")
        owner.write_text('[dependencies]\nmath={path="local libs/math",version="2.0.0"}\n', encoding="utf8")
        for cmd in [(compiler, "pkg", "check"), (compiler, script, "-t", "rust"), (interpreter, script)]:
            run(*cmd, error="несовместимая версия")
        owner.write_bytes(saved)
        lock = root / "kumir.lock"
        locked = (compiler, "pkg", "check", "--locked")
        run(*locked, error="Нет kumir.lock")
        if lock.exists():
            raise AssertionError("check wrote a lock")
        nested = package / "часть.kum"
        nested.write_text("алг цел пять\nнач\nзнач := 5\nкон\n", encoding="utf8")
        lib.write_text('подключить "./часть.kum"\n' + lib.read_text(encoding="utf8"), encoding="utf8")
        run(compiler, "pkg", "lock")
        snapshot = lock.read_bytes()
        if b"sha256:" not in snapshot or b"path:local libs/math" not in snapshot:
            raise AssertionError(snapshot)
        run(*locked)
        run(compiler, "pkg", "lock")
        if lock.read_bytes() != snapshot:
            raise AssertionError("non-deterministic lock")
        moved = root / "moved"
        moved.mkdir()
        shutil.copytree(package, moved / "local libs" / "math")
        for file in (owner, lock):
            shutil.copyfile(file, moved / file.name)
        subprocess.run(locked, cwd=moved, capture_output=True, check=True, timeout=120)
        for file in (owner, spec, lib, nested):
            previous = file.read_bytes()
            file.write_bytes(previous + b"\n")
            run(*locked, error="kumir.lock")
            if lock.read_bytes() != snapshot:
                raise AssertionError("check changed the snapshot")
            file.write_bytes(previous)
        lock.write_bytes(b"invalid [")
        run(*locked, error="kumir.lock")
        lock.write_bytes(snapshot)
        run(*locked)
        run(compiler, "pkg", "remove", "math")
        run(*locked, error="kumir.lock")
        run(compiler, "pkg", "lock")
        run(*locked)
        if "math" in owner.read_text(encoding="utf8") or not lib.is_file():
            raise AssertionError("unexpected removal")


if __name__ == "__main__":
    check_graph(*sys.argv[1:])
