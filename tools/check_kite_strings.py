"""Verify one representative call per spelling in the KITE 16 string table."""
from pathlib import Path
import os
import re
import subprocess
import sys
import tempfile


CASES = {
    "длина": ('"ёж"', "2"),
    "байты": ('"ёж"', "4"),
    "строка_из_байт": ('байты("ёж")', "ёж"),
    "символ": ("1071", "Я"),
    "код": ('"Я"', "1071"),
    "подстрока": ('"ёж", 2', "ж"),
    "позиция": ('"ёж", "ж"', "2"),
    "верхний_регистр": ('"ёж"', "ЁЖ"),
    "нижний_регистр": ('"ЁЖ"', "ёж"),
    "слева": ('"ёж", 1', "ё"),
    "справа": ('"ёж", 1', "ж"),
    "повторить": ('"ёж", 2', "ёжёж"),
    "обрезать": ('" ёж "', "ёж"),
    "заменить": ('"ёж", "ж", "л"', "ёл"),
    "разделить": ('"ё,ж", ","', "[ё, ж]"),
    "начинается_с": ('"ёж", "ё"', "да"),
    "заканчивается_на": ('"ёж", "ё"', "нет"),
    "соединить": ('["ё", "ж"], "-"', "ё-ж"),
}


def check(interpreter, compiler):
    root = Path(__file__).resolve().parents[1]
    html = (root / "arch/kite/KITE-0016-stdlib.html").read_text(encoding="utf8")
    section = html.split('id="builtins-string">')[1].split("</section>")[0]
    lines, expected, seen = ["алг главный", "нач"], [], set()
    for cell in re.findall(r"<tr><td>(.*?)</td>", section, re.S):
        names = re.findall(r"<code>(.*?)</code>", cell)
        canonical = names[0]
        args, result = CASES[canonical]
        for name in names:
            if name in seen:
                raise ValueError(f"Duplicate alias: {name}")
            seen.add(name)
            call = f"{name}({args})"
            if canonical == "байты":
                call = f"длина({call})"
            lines.append(f"    вывод {call}")
            expected.append(result)
    if not seen.issuperset(CASES) or len(seen) != 55:
        raise ValueError("Check the spelling count and cases against KITE 16 §4")
    with tempfile.TemporaryDirectory() as folder:
        source = Path(folder) / "aliases.kum"
        exe = Path(folder) / ("aliases.exe" if os.name == "nt" else "aliases")
        source.write_text("\n".join(lines + ["кон", ""]), encoding="utf8")
        subprocess.run([compiler, source, "-o", exe], check=True, timeout=300)
        for cmd in ([interpreter, source], [exe]):
            output = subprocess.check_output(cmd, encoding="utf8", timeout=30)
            if output.splitlines() != expected:
                raise ValueError(f"{cmd}: {output!r}")
    print(f"KITE 16 §4: {len(seen)} names passed in both modes")


if __name__ == "__main__":
    check(*sys.argv[1:])
