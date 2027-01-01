"""Exercise signed package imports using disposable local keys and a local Git origin."""
from pathlib import Path
import os
import hashlib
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
            result = subprocess.run(args, cwd=cwd, env={**os.environ, "XDG_CACHE_HOME": str(root / "cache"), "XDG_CONFIG_HOME": str(root / "config")}, capture_output=True, encoding="utf8", timeout=60)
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
        run(compiler, "pkg", "lock")
        # Restore a fresh project from the two tracked files only.
        fresh = root / "fresh"
        fresh.mkdir()
        for filename in ("kumir.toml", "kumir.lock"):
            shutil.copyfile(app / filename, fresh / filename)
        restored = fresh / installed.name
        lock = fresh / "kumir.lock"
        snapshot = lock.read_bytes()
        restore = (compiler, "pkg", "install")
        trusted = (*restore, "--key", root / "publisher.pub")
        run(*restore, "--offline", cwd=fresh, error="--key")
        run(*restore, "--offline", "--key", root / "other.pub", cwd=fresh, error="Подпись")
        if sys.platform.startswith("linux"):
            pack, = (root / "cache/kumir3/git-v1").glob(f"*-{revision}.pack")
            os.environ["KUMIR_PKG_NO_CACHE"] = "1"
            try:
                run(*trusted, "--offline", cwd=fresh, error="--offline")
            finally:
                del os.environ["KUMIR_PKG_NO_CACHE"]
            cache = (compiler, "pkg", "cache")
            prune = (*cache, "prune", "--max-mib", "0")
            old = pack.with_name("a" * 64 + "-" + "b" * 40 + ".pack")
            old.write_bytes(bytes(1024 * 1024))
            os.utime(old, (1, 1))
            extra = pack.with_name("unrelated.pack")
            extra.write_bytes(b"keep")
            link = pack.with_name("c" * 64 + "-" + "d" * 40 + ".pack")
            link.symlink_to(extra)
            assert "Файлов 2." in run(*cache, "info")
            assert "К удалению файлов 2," in run(*prune, "--dry-run")
            assert old.exists() and pack.exists()
            run(*cache, "prune", "--max-mib", "1")
            assert not old.exists() and pack.exists()
            run(*prune)
            assert not pack.exists() and extra.read_bytes() == b"keep" and link.is_symlink()
            run(compiler, "pkg", "check", "--locked", cwd=app)
            run(*trusted, "--offline", cwd=fresh, error="--offline")
            old.write_bytes(bytes(1024 * 1024))
            os.utime(old, (1, 1))
            os.environ["KUMIR_PKG_CACHE_MIB"] = "1"
            try:
                run(*trusted, cwd=fresh)
                assert not old.exists() and pack.exists()
            finally:
                del os.environ["KUMIR_PKG_CACHE_MIB"]
            shutil.rmtree(restored)
            pack.write_bytes(b"broken")
            run(*trusted, "--offline", cwd=fresh, error="--offline")
            assert not restored.exists()
            run(*trusted, cwd=fresh)
            assert pack.read_bytes().startswith(b"PACK")
            shutil.rmtree(restored)
            hidden = root / "unavailable"
            repo.rename(hidden)
            try:
                run(*trusted, "--offline", cwd=fresh)
                assert (restored / "lib.kum").read_bytes() == (installed / "lib.kum").read_bytes()
                shutil.rmtree(restored)
            finally:
                hidden.rename(repo)
        run(*restore, cwd=fresh, error="--key")
        run(*restore, "--key", root / "other.pub", cwd=fresh, error="Подпись")
        (fresh / "kumir.toml").write_bytes(saved + b"\n")
        run(*restore, cwd=fresh, error="не соответствует")
        (fresh / "kumir.toml").write_bytes(saved)
        lock.write_bytes(snapshot.replace(b"checksum =", b"unexpected ="))
        run(*trusted, cwd=fresh, error="устарел")
        if restored.exists() or (fresh / "kumir.toml").read_bytes() != saved:
            raise AssertionError("failed restore left partial changes")
        lock.write_bytes(snapshot)
        run(*trusted, cwd=fresh)
        if (restored / "lib.kum").read_bytes() != (installed / "lib.kum").read_bytes():
            raise AssertionError("restored source mismatch")
        # If the second publisher is not trusted, roll back the first package too.
        multi = root / "multi"
        multi.mkdir()
        (multi / "kumir.toml").write_bytes(original)
        run(compiler, "pkg", "add-git", "numbers", repo, "--rev", revision,
            "--key", root / "publisher.pub", cwd=multi)
        git("config", "user.signingkey", root / "other")
        (repo / "kumir.toml").write_text("[package]\nname='extra'\n", encoding="utf8")
        (repo / "lib.kum").write_text("алг цел второй\nнач\nзнач := 2\nкон\n", encoding="utf8")
        git("commit", "-aS", "-qm", "second publisher")
        second = git("rev-parse", "HEAD")
        run(compiler, "pkg", "add-git", "extra", repo, "--rev", second,
            "--key", root / "other.pub", cwd=multi)
        run(compiler, "pkg", "lock", cwd=multi)
        for sha in (revision, second):
            shutil.rmtree(multi / ("kumir-git-" + sha))
        run(*trusted, cwd=multi, error="Подпись")
        if list(multi.glob("kumir-git-*")):
            raise AssertionError("incomplete rollback")
        by_package = (*restore, "--key-for", f"numbers={root / 'publisher.pub'}")
        run(*by_package, "--key-for", "numbers=other", cwd=multi, error="повторно")
        run(*by_package, "--key-for", f"extra={root / 'other.pub'}", cwd=multi)
        run(*restore, "--offline", cwd=multi)
        # Updating one publisher must not re-lock unrelated local changes.
        git("config", "user.signingkey", root / "publisher")
        git("commit", "-S", "--allow-empty", "-qm", "wrong package")
        wrong = git("rev-parse", "HEAD")
        run(compiler, "pkg", "update", "numbers", "--rev", wrong, "--key",
            root / "publisher.pub", cwd=multi, error="ожидался пакет")
        if (multi / ("kumir-git-" + wrong)).exists():
            raise AssertionError("incompatible package left behind")
        (repo / "kumir.toml").write_text("[package]\nname='numbers'\nversion='1.1.0'\n", encoding="utf8")
        (repo / "lib.kum").write_text("алг цел ответ\nнач\nзнач := 43\nкон\n", encoding="utf8")
        git("commit", "-aS", "-qm", "new release")
        latest = git("rev-parse", "HEAD")
        # Publish in reverse order. Resolution must use versions, not insertion order.
        catalog = root / "index.toml"
        consumer = root / "consumer"
        consumer.mkdir()
        target = consumer / "kumir.toml"
        target.write_bytes(original)
        publish = (compiler, "pkg", "registry", "publish", "numbers", repo, "--index", catalog, "--key")
        pub = root / "publisher.pub"
        run(*publish, root / "other.pub", "--rev", latest, error="Подпись")
        assert not catalog.exists()
        run(*publish, pub, "--rev", latest)
        run(*publish, pub, "--rev", revision)
        records = catalog.read_bytes()
        run(*publish, pub, "--rev", revision, error="уже опубликована")
        assert catalog.read_bytes() == records
        results = run(compiler, "pkg", "search", "num", "--index", catalog)
        assert latest in results and revision in results
        add_named = (compiler, "pkg", "add", "numbers", "--index", catalog)
        run(*add_named, cwd=consumer, error="--key")
        run(*add_named, "--key", pub, "--require", "^2.0.0", cwd=consumer, error="Нет подходящей")
        catalog.write_bytes(records.replace(b"1.1.0", b"1.2.0"))
        run(*add_named, "--key", pub, cwd=consumer, error="не совпадает")
        assert target.read_bytes() == original and not list(consumer.glob("kumir-git-*"))
        catalog.write_bytes(records)
        run(*add_named, "--key", pub, "--require", "^1.0.0", cwd=consumer)
        assert latest in target.read_text(encoding="utf8")
        run(compiler, "pkg", "lock", cwd=consumer)
        pinned = root / "pinned"
        pinned.mkdir()
        (pinned / "kumir.toml").write_bytes(original)
        run(*add_named, "--key", pub, "--require", "1.0.0", cwd=pinned)
        assert revision in (pinned / "kumir.toml").read_text(encoding="utf8")
        catalog.unlink()
        shutil.rmtree(consumer / ("kumir-git-" + latest))
        run(*trusted, "--offline", cwd=consumer)
        run(compiler, "pkg", "check", "--locked", cwd=consumer)
        update = (compiler, "pkg", "update", "numbers", "--rev", latest, "--key")
        other_file = multi / ("kumir-git-" + second) / "lib.kum"
        other_bytes = other_file.read_bytes()
        before = {path: path.read_bytes() for path in (multi / "kumir.toml", multi / "kumir.lock")}
        run(*update, root / "other.pub", cwd=multi, error="Подпись")
        other_file.write_bytes(other_bytes + b"\n")
        run(*update, root / "publisher.pub", cwd=multi, error="устарел")
        other_file.write_bytes(other_bytes)
        if any(p.read_bytes() != data for p, data in before.items()) or (multi / ("kumir-git-" + latest)).exists():
            raise AssertionError("failed update changed project")
        run(*update, root / "publisher.pub", cwd=multi)
        run(*restore, "--offline", cwd=multi)
        if other_file.read_bytes() != other_bytes or not (multi / installed.name).exists():
            raise AssertionError("update changed unrelated files")
        updated_script = multi / "main.kum"
        updated_script.write_text('подключить "numbers"\nвывод ответ()\n', encoding="utf8")
        if run(interpreter, updated_script) != "43" or run(compiler, "run", updated_script) != "43":
            raise AssertionError("updated algorithm not selected")
        shutil.rmtree(multi / ("kumir-git-" + latest))
        run(*trusted, cwd=multi)
        if sys.platform.startswith("linux"):
            ring = (compiler, "pkg", "keyring")
            def fingerprint(key):
                return run("ssh-keygen", "-lf", root / (key + ".pub"), "-E", "sha256").split()[1]
            fp = fingerprint("publisher")
            other_fp = fingerprint("other")
            trust = (*ring, "trust", "numbers", repo, "--key", root / "publisher.pub", "--fingerprint")
            run(*trust, other_fp, error="не совпадает")
            if run(*ring, "list"):
                raise AssertionError("unexpected trust after wrong fingerprint")
            run(*trust, fp)
            standalone = compiler.with_name("kumir3-pkg")
            if standalone.exists():
                client = root / "by-name"
                client.mkdir()
                (client / "kumir.toml").write_bytes(original)
                run(standalone, "registry", "publish", "numbers", repo, "--rev", revision, cwd=client)
                assert revision in run(standalone, "search", "num", cwd=client)
                run(standalone, "add", "numbers", cwd=client)
                run(standalone, "lock", cwd=client)
                run(standalone, "check", "--locked", cwd=client)
            if fp not in run(*ring, "list"):
                raise AssertionError("missing fingerprint")
            run(*ring, "trust", "numbers", repo, "--key", root / "other.pub",
                "--fingerprint", other_fp, error="отзовите")
            project = root / "keyring app"
            project.mkdir()
            (project / "kumir.toml").write_bytes(original)
            add = (compiler, "pkg", "add-git", "numbers", repo, "--rev", revision)
            run(compiler, "pkg", "add-git", "extra", repo, "--rev", second,
                cwd=project, error="--key")
            run(compiler, "pkg", "add-git", "numbers", project, "--rev", revision,
                cwd=project, error="--key")
            run(*add, "--key", root / "other.pub", cwd=project, error="не совпадает")
            run(*add, cwd=project)
            run(compiler, "pkg", "lock", cwd=project)
            run(*update[:-1], cwd=project)
            shutil.rmtree(project / ("kumir-git-" + latest))
            run(*restore, cwd=project)
            run(*ring, "revoke", "numbers", repo, cwd=project)
            run(*restore, "--offline", cwd=project)
            shutil.rmtree(project / ("kumir-git-" + latest))
            run(*trusted, "--offline", cwd=project, error="отозвано")
            run(*trusted, cwd=project, error="отозвано")
            run(*trust, fp)
            run(*restore, cwd=project)
            # The publisher is a locally authorized namespace, never a claim in a repository.
            scoped = root / "scoped"
            scoped.mkdir()
            (scoped / "kumir.toml").write_bytes(original)
            (repo / "kumir.toml").write_text("[package]\nname='vai-math'\n", encoding="utf8")
            git("commit", "-aS", "-qm", "no advertised key")
            missing = git("rev-parse", "HEAD")
            public = repo / "kumir.pub"
            shutil.copyfile(root / "publisher.pub", public)
            git("add", "kumir.pub")
            git("commit", "-S", "-qm", "publish key")
            published = git("rev-parse", "HEAD")
            def import_math(rev, error=None):
                run(compiler, "pkg", "add-git", "vai-math", repo, "--rev", rev, cwd=scoped, error=error)
            inspect = (compiler, "pkg", "inspect-git", repo, "--rev")
            run(*inspect, "HEAD", error="полный SHA")
            run(*inspect, missing, error="kumir.pub")
            before = run(*ring, "list")
            info = run(*inspect, published)
            assert f"SSH {fp}" in info and "не подтверждена" in info
            assert run(*ring, "list") == before
            import_math(published, "--key")
            trust_publisher = (*ring, "trust-publisher", "vai", "--fingerprint")
            rotate = (*ring, "rotate-publisher", "vai", "--old-fingerprint", fp, "--fingerprint")
            run(*rotate, other_fp, error="не найден")
            run(*trust_publisher, fp)
            run(*trust_publisher, other_fp, error="отзовите")
            run(compiler, "pkg", "add-git", "vai2-math", repo, "--rev", published,
                cwd=scoped, error="--key")
            import_math(missing, "kumir.pub")
            git("config", "user.signingkey", root / "other")
            git("commit", "-S", "--allow-empty", "-qm", "different signer")
            run(*inspect, git("rev-parse", "HEAD"), error="Подпись")
            import_math(git("rev-parse", "HEAD"), "Подпись")
            shutil.copyfile(root / "other.pub", public)
            git("commit", "-aS", "-qm", "wrong advertised key")
            import_math(git("rev-parse", "HEAD"), "Отпечаток")
            run(*rotate, other_fp)
            run(*rotate, other_fp, error="не совпадают")
            import_math(published, "Отпечаток")
            run(*ring, "rotate-publisher", "vai", "--old-fingerprint", other_fp, "--fingerprint", fp)
            import_math(published)
            git("config", "user.signingkey", root / "publisher")
            shutil.copyfile(root / "publisher.pub", public)
            (repo / "kumir.toml").write_text("[package]\nname='vai-extra'\n", encoding="utf8")
            git("commit", "-aS", "-qm", "second package")
            mirror = root / "mirror"
            git("clone", "--bare", repo, mirror)
            add_extra = (compiler, "pkg", "add-git", "vai-extra", mirror, "--rev", git("rev-parse", "HEAD"))
            run(*add_extra, cwd=scoped)
            run(compiler, "pkg", "lock", cwd=scoped)
            shutil.rmtree(scoped / ("kumir-git-" + published))
            run(*ring, "revoke-publisher", "vai")
            run(*rotate, other_fp, error="отозвано")
            run(*trusted, cwd=scoped, error="отозвано")
            run(*trust_publisher, fp)
            run(*restore, cwd=scoped)
            run(*ring, "trust", "vai-math", repo, "--key", root / "publisher.pub",
                "--fingerprint", fp)
            run(*ring, "revoke", "vai-math", repo, cwd=scoped)
            shutil.rmtree(scoped / ("kumir-git-" + published))
            run(*restore, cwd=scoped, error="отозвано")
            # Always exercise downgrade prevention, even on older OpenSSL hosts.
            pq_app = root / "dual"
            pq_app.mkdir()
            (pq_app / "kumir.toml").write_bytes(original)
            algorithms = run("openssl", "list", "-signature-algorithms")
            pq_pub = repo / "kumir.mldsa65.pub"
            pq_key = root / "private.pem"
            pq_hash = "0" * 64
            if "ML-DSA-65" in algorithms:
                run("openssl", "genpkey", "-algorithm", "ML-DSA-65", "-out", pq_key)
                run("openssl", "pkey", "-in", pq_key, "-pubout", "-outform", "DER", "-out", pq_pub)
                pq_hash = hashlib.sha256(pq_pub.read_bytes()).hexdigest()
            run(*trust_publisher, fp, "--ml-dsa-sha256", pq_hash)
            run(*trust_publisher, fp, error="отзовите")
            run(*rotate, other_fp, error="не совпадают")
            run(*rotate, other_fp, "--old-ml-dsa-sha256", pq_hash, error="--ml-dsa-sha256")
            old_hash = "a" * 64
            run(*rotate, fp, "--old-ml-dsa-sha256", old_hash, "--ml-dsa-sha256", pq_hash,
                error="не совпадают")
            run(*rotate, fp, "--old-ml-dsa-sha256", pq_hash, "--ml-dsa-sha256", old_hash)
            run(*rotate, fp, "--old-ml-dsa-sha256", old_hash, "--ml-dsa-sha256", pq_hash)
            run(*add_extra, cwd=pq_app, error="ML-DSA-65")
            run(*add_extra, "--key", root / "publisher.pub", cwd=pq_app, error="ML-DSA-65")
            if "ML-DSA-65" in algorithms:
                git("add", "kumir.mldsa65.pub")
                data = subprocess.check_output([compiler, "pkg", "signing-input"], cwd=repo)
                (root / "input").write_bytes(data)
                run("openssl", "pkeyutl", "-sign", "-rawin", "-inkey", pq_key,
                    "-in", root / "input", "-out", repo / "kumir.mldsa65.sig")
                git("add", "kumir.mldsa65.sig")
                git("commit", "--no-gpg-sign", "-qm", "ML-DSA only")
                run(compiler, "pkg", "add-git", "vai-extra", repo, "--rev", git("rev-parse", "HEAD"),
                    cwd=pq_app, error="Подпись")
                git("commit", "-S", "--allow-empty", "-qm", "both signatures")
                dual = git("rev-parse", "HEAD")
                info = run(*inspect, dual)
                assert f"ML-DSA-65 {pq_hash}" in info and f"SSH {fp}" in info
                run(compiler, "pkg", "add-git", "vai-extra", repo, "--rev", dual, cwd=pq_app)
                run(compiler, "pkg", "lock", cwd=pq_app)
                cached = pq_app / ("kumir-git-" + dual)
                shutil.rmtree(cached)
                run(*rotate, fp, "--old-ml-dsa-sha256", pq_hash, "--ml-dsa-sha256", old_hash)
                run(*restore, "--offline", cwd=pq_app, error="ML-DSA-65")
                assert not cached.exists()
                run(*rotate, fp, "--old-ml-dsa-sha256", old_hash, "--ml-dsa-sha256", pq_hash)
                run(*restore, "--offline", cwd=pq_app)
                (repo / "lib.kum").write_bytes((repo / "lib.kum").read_bytes() + b"\n")
                git("commit", "-aS", "-qm", "stale ML-DSA signature")
                run(*inspect, git("rev-parse", "HEAD"), error="ML-DSA-65")
                run(compiler, "pkg", "update", "vai-extra", "--rev", git("rev-parse", "HEAD"),
                    cwd=pq_app, error="ML-DSA-65")
                run(*restore, "--offline", cwd=pq_app)
        shutil.rmtree(repo)
        run(*update, root / "publisher.pub", cwd=multi)
        run(*restore, "--offline", cwd=fresh)
        run(*restore, cwd=fresh)
        (restored / "lib.kum").write_bytes(b"\n")
        run(*trusted, cwd=fresh, error="устарел")
        if (restored / "lib.kum").read_bytes() != b"\n" or lock.read_bytes() != snapshot:
            raise AssertionError("restore overwrote existing files")

        run(compiler, "pkg", "check", "--locked")
        script = app / "main.kum"
        script.write_text('подключить "numbers"\nвывод ответ()\n', encoding="utf8")
        if run(interpreter, script) != "42" or run(compiler, "run", script) != "42":
            raise AssertionError("wrong result")
        (installed / "lib.kum").write_text("\n", encoding="utf8")
        run(compiler, "pkg", "check", "--locked", error="kumir.lock")


if __name__ == "__main__":
    check(*sys.argv[1:])
