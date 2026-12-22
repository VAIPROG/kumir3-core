"""Compare two interpreter-cli builds on identical programs, including startup."""
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def program(action, result):
    matrix = [[1] * 64 for _ in range(64)]
    return f"""алг главный
нач
    таб таб цел м := {matrix}
    цел сумма := 0
    нц для i от 0 до 63
        нц для j от 0 до 63
            {action}
        кц
    кц
    вывод {result}
кон
"""


def compare(path, expected, binaries):
    samples = [[], []]
    for run in range(8):
        for index in (0, 1) if run % 2 == 0 else (1, 0):
            start = time.perf_counter()
            output = subprocess.check_output([binaries[index], path], timeout=30)
            elapsed = time.perf_counter() - start
            if output.strip() != expected:
                raise ValueError(output)
            if run:
                samples[index].append(elapsed * 1000)
    old, new = map(statistics.median, samples)
    print(f"{path.stem}: {old:.2f} ms -> {new:.2f} ms ({old/new:.2f}x)")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("bench_tables.py BEFORE AFTER")
    compare(Path(__file__).resolve().parents[1] / "examples/bench/calls.kum",
            b"4999050990", sys.argv[1:])
    compare(Path(__file__).resolve().parents[1] / "examples/bench/first-char.kum",
            "ё".encode(), sys.argv[1:])
    with tempfile.TemporaryDirectory() as folder:
        # Constant-time queries should not copy the 4096-element receiver.
        for case, expr in [
            ("methods", "м.длина() + м.первая() + м.последняя() + м.индекс(1)"),
            ("functions", "длина(м) + первый(м) + последний(м) + индекс(м, 1)"),
        ]:
            source = Path(folder) / (case + ".kum")
            source.write_text(f"""алг главный
нач
    таб цел м := {[1] * 4096}
    цел итог := 0
    нц для i от 1 до 1000
        итог := итог + {expr}
    кц
    вывод итог
кон
""", encoding="utf8")
            compare(source, b"4099000", sys.argv[1:])
        for case, action, result, expected in [
            ("read", "сумма := сумма + м[i][j]", "сумма", b"4096"),
            ("write", "м[i][j] := i + j", "м[63][63]", b"126"),
            ("computed", "м[63 - i][j] := м[63 - i][j] + i + j", "м[0][63]", b"127"),
        ]:
            source = Path(folder) / (case + ".kum")
            source.write_text(program(action, result), encoding="utf8")
            compare(source, expected, sys.argv[1:])
