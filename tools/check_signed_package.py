"""Exercise signed package imports using disposable local keys and a local Git origin."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def check(compiler, interpreter):
    compiler, interpreter = Path(compiler).resolve(), Path(interpreter).resolve()
    with tempfile.TemporaryDirectory(prefix="kumir git ") as temp:
        root = Path(temp)
        repo, app = root / "library", root / "app"
        repo.mkdir()
        app.mkdir()
        manifest = app / "kumir.toml"
        manifest.write_text("[package]\nname='demo'\n", encoding="utf8")
        original = manifest.read_bytes()

        def run(*args, cwd=app, error=None):
            result = subprocess.run(args, cwd=cwd, capture_output=True, encoding="utf8", timeout=60)
            if error is None and result.returncode:
                raise AssertionError((args, result.stderr))
            if error is not None and (not result.returncode or error not in result.stderr):
                raise AssertionError((args, result.returncode, result.stderr))
            return result.stdout.strip()

        def git(*args):
            return run("git", *args, cwd=repo)

        def install(rev, key="publisher", error=None):
            run(compiler, "pkg", "add-git", "numbers", repo, "--rev", rev,
                "--key", root / (key + ".pub"), error=error)
            if error and (manifest.read_bytes() != original or list(app.glob("kumir-git-*"))):
                raise AssertionError("failed import changed the project")

        for key in ("publisher", "other"):
            run("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", root / key)
        git("init", "-q")
        git("config", "user.name", "Test publisher")
        git("config", "user.email", "test@example.invalid")
        git("config", "gpg.format", "ssh")
        git("config", "user.signingkey", root / "publisher")
        (repo / "kumir.toml").write_text("[package]\nname='numbers'\nversion='1.0.0'\n", encoding="utf8")
        (repo / "lib.kum").write_text("алг цел ответ\nнач\nзнач := 42\nкон\n", encoding="utf8")
        (repo / "ignored.txt").write_text("not a source", encoding="utf8")
        git("add", ".")
        git("commit", "--no-gpg-sign", "-qm", "unsigned")
        install("HEAD", error="SHA")
        install(git("rev-parse", "HEAD"), error="Подпись")
        git("commit", "-S", "--allow-empty", "-qm", "signed")
        revision = git("rev-parse", "HEAD")
        install(revision, key="other", error="Подпись")
        (repo / "link.kum").symlink_to("lib.kum")
        git("add", "link.kum")
        git("commit", "-S", "-qm", "link")
        install(git("rev-parse", "HEAD"), error="Недопустимый файл")
        git("rm", "-q", "link.kum")
        (app / "outside.kum").write_text("алг цел извне\nнач\nзнач := 1\nкон\n", encoding="utf8")
        (repo / "lib.kum").write_text('подключить "../outside.kum"\n', encoding="utf8")
        git("commit", "-aS", "-qm", "outside")
        install(git("rev-parse", "HEAD"), error="за пределы")
        install(revision)
        installed = app / ("kumir-git-" + revision)
        if (installed / "ignored.txt").exists() or (installed / ".git").exists():
            raise AssertionError("unexpected file exported")
        saved = manifest.read_bytes()
        run(compiler, "pkg", "add-git", "numbers", repo, "--rev", revision,
            "--key", root / "publisher.pub", error="уже существует")
        if manifest.read_bytes() != saved:
            raise AssertionError("repeat install changed manifest")
        shutil.rmtree(repo)
        run(compiler, "pkg", "lock")
        run(compiler, "pkg", "check", "--locked")
        script = app / "main.kum"
        script.write_text('подключить "numbers"\nвывод ответ()\n', encoding="utf8")
        if run(interpreter, script) != "42" or run(compiler, "run", script) != "42":
            raise AssertionError("wrong result")
        (installed / "lib.kum").write_text("\n", encoding="utf8")
        run(compiler, "pkg", "check", "--locked", error="kumir.lock")


if __name__ == "__main__":
    check(*sys.argv[1:])
