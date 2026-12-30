"""Run every spelling from the KITE 16 math, I/O and collection tables in both engines."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from check_library_graph import check_graph


MATH = {
    "abs": ("-7", "7"), "sqrt": ("81", "9"), "sin": ("0", "0"),
    "cos": ("0", "1"), "tan": ("0", "0"), "asin": ("0", "0"),
    "acos": ("1", "0"), "atan": ("0", "0"), "ctg": ("1", "0"),
    "arcctg": ("0", "1"), "sh": ("0", "0"), "ch": ("0", "1"),
    "th": ("0", "0"), "atan2": ("0, 1", "0"), "ln": ("1", "0"),
    "log10": ("100", "2"), "exp": ("0", "1"), "pow": ("2, 5", "32"),
    "floor": ("-1.1", "-2"), "ceil": ("-1.1", "-1"),
    "цел_часть": ("-3.7", "-3"), "frac": ("3.5", "0.5"),
    "div": ("17, 5", "3"), "остаток": ("17, 5", "2"),
    "round": ("2.5", "3"), "min": ("7, -2, 3", "-2"),
    "max": ("7, -2, 3", "7"), "sign": ("-4", "-1"),
    "пи": ("", "3"), "е": ("", "2"), "случайное": ("7, 7", "7"),
}


OTHER = {
    "массив": ("1, 2", "[1, 2]"),
    "добавить": ("[1], 2", "[1, 2]"),
    "удалить_последний": ("[1, 2]", "2"),
    "первый": ("[1, 2]", "1"),
    "последний": ("[1, 2]", "2"),
    "сумма": ("[1, 2]", "3"),
    "среднее": ("[1, 2]", "1.5"),
    "обратить": ("[1, 2]", "[2, 1]"),
    "уникальные": ("[1, 1, 2]", "[1, 2]"),
    "вхождений": ("[1, 1, 2], 1", "2"),
    "сортировать": ("[2, 1]", "[1, 2]"),
    "содержит": ("[1, 2], 1", "да"),
    "индекс": ("[1, 2], 2", "2"),
    "empty": ("[1]", "нет"),
    "целое": ('"42"', "42"),
    "вещественное": ('"0.5"', "0.5"),
    "строка": ("да", "да"),
    "логическое": ("0", "нет"),
    "это_число": ("2", "да"),
    "это_строка": ('"а"', "да"),
    "это_массив": ("[1]", "да"),
    "это_пусто": ("1", "нет"),
    "тип": ("2", "цел"),
    "ошибка": ('"x"', "<Ошибка ошибка: x>"),
    "пара": ("1, 2", "(1, 2)"),
    "тройка": ("1, 2, 3", "(1, 2, 3)"),
    "кортеж": ("1, 2, 3, 4", "(1, 2, 3, 4)"),
    "некоторое": ("1", "Некоторое(1)"),
    "есть": ("some(1)", "да"),
    "извлечь": ("some(1)", "1"),
    "отобразить": ("[1, 2], x => x * x", "[1, 4]"),
    "отобрать": ("[1, 2], x => x > 1", "[2]"),
    "свернуть": ("[1, 2], 10, (a, x) => a - x", "7"),
    "любой_из": ("[1, 0], x => 10 див x > 0", "да"),
    "все_из": ("[1, 0], x => 10 див x < 0", "нет"),
    "найти_первый": ("[1, 0], x => 10 див x > 0", "Некоторое(1)"),
    "количество": ("[2, 2, 3], x => x = 2", "2"),
    "сортировать_по": ("[3, 1, 4, 2], x => x мод 2", "[4, 2, 3, 1]"),
}


def check(interpreter, compiler):
    root = Path(__file__).resolve().parents[1]
    html = (root / "arch/kite/KITE-0016-stdlib.html").read_text(encoding="utf8")
    lines, expected = ["алг главный", "нач"], []
    seen = set()
    for section in ("builtins-math", "builtins-io", "builtins-other"):
        table = html.split(f'id="{section}">')[1].split("</section>")[0]
        for cell in re.findall(r"<tr[^>]*><td>(.*?)</td>", table):
            names = re.findall(r"<code>(.*?)</code>", cell)
            key = names[0]
            for name in names:
                if name in seen:
                    raise ValueError(name)
                seen.add(name)
                if section == "builtins-math":
                    args, result = MATH[key]
                    expr = f"{name}({args})"
                    if key in ("ctg", "arcctg", "пи", "е"):
                        expr = f"trunc({expr})"
                    lines.append("вывод " + expr)
                    expected.append(result)
                elif section == "builtins-other":
                    args, result = OTHER[key]
                    lines.append(f"вывод {name}({args})")
                    expected.append(result)
                elif key == "печать":
                    lines.extend([f'{name}("а", 2)', 'вывод "б"'])
                    expected.append("а 2б")
                elif key == "печатьстр":
                    lines.append(f'{name}("ёж", 42, да)')
                    expected.append("ёж 42 да")
                elif key == "нс":
                    lines.append(f'вывод "а", {name}(), "б"')
                    expected.extend(["а", "б"])
                elif key == "время":
                    lines.append(f"вывод {name}() > 0")
                    expected.append("да")
                elif key == "sleep":
                    lines.append(f"{name}(0)")
                else:
                    raise ValueError(name)
    if len(seen) != 168:
        raise ValueError(f"Check the KITE 16 catalog: {len(seen)} names")
    lines.extend(["вывод round(1.234, 2)", "вывод random(1)",
                  "вывод random() < 1", "вывод max(9007199254740992, 9007199254740993)",
                  "цел_8 узкий := -7", "вывод abs(узкий)", "кон"])
    expected.extend(["1.23", "0", "да", "9007199254740993", "7"])
    exercise(interpreter, compiler, "\n".join(lines), expected)
    print(f"KITE 16 §§3,5,6: {len(seen)} names passed in both modes")

    order = (root / "examples/set/json_fields.kum").read_text(encoding="utf8")
    exercise(interpreter, compiler, order, ["Чай", "91", "нет"])

    example = (root / "examples/set/collections.kum").read_text(encoding="utf8")
    exercise(interpreter, compiler, example, [
        "[9, 1, 16, 4]", "[3, 4]", "10", "да", "да", "2", "3",
        "[4, 2, 3, 1]", "[3, 1, 4, 2]",
    ])
    exercise(interpreter, compiler, r'''
использовать время
использовать файлы
использовать система
использовать сеть как веб
алг главный
нач
стдвыв.вывод "Ответ ", 42
стдошибки.вывод "Ошибка: ", 17
stderr.вывод "Диагностика"
вывод [1,2,3,2] - [2]
вывод [1,2] + [3]
вывод "я" * 3
вывод "ёжжаб" / 3
вывод "a,b,c" / ","
вывод fold([], 7, (a,x) => a + x)
вывод is_some(find_first([1,3], x => x мод 2 = 0))
вывод map([-1,2], abs)
вывод map([1,2], x => map([4,5], y => x + y))
вывод дней_в_месяце(2024, 2), " ", дней_в_году(2024)
вывод високосный_год(2024)
вывод создать_штамп_дата(1970,1,1)
вывод разобрать_штамп_сек(0)["год"]
вывод дни_недели()[1]
вывод месяцы()[1]
вывод количество_ядер() > 0
вывод идентификатор_процесса() > 0
вывод информация_о_файле("README.md")["тип"]
пауза_мс(0)
вывод json_разбор("{\"a\":[{\"b\":42}]}")["a"][0]["b"]
вывод url_разбор("https://example.com/hello")["host"]
вывод json_корректен(" null ")
вывод json_valid("true false")
вывод json_valid("[1,]")
вывод json_тип("{\"x\":null}", "/x")
вывод json_type("{}", "/x") = ""
вывод json_type("bad", "") = ""
вывод json_type("{}", "")
вывод json_type("[]", "")
вывод json_type("true", "")
вывод json_type("[42]", "/0")
вывод json_type("{\"a/b~\":\"да\"}", "/a~1b~0")
вывод json_pointer("[null]", "/0")
вывод json_указатели("{\"a/b\":[null,42]}", ["/a~1b/1","/a~1b/0","/x","/a~1b/1"])
вывод json_pointers("bad", ["", "/x"])
вывод json_pointers("[true]", ["", "/0"])
вывод json_stringify([1,2])
вывод base64_encode("abc")
вывод base64_decode("YWJj")
вывод url_decode(url_encode("ёж +/%"))
вывод basename(join_path("dir","file.kum"))
вывод extension("file.kum")
вывод веб.json_цел("{\"items\":[42]}", "/items/0", -1) + 1
вывод net.json_int("9007199254740993", "", 0)
вывод json_int("9223372036854775808", "", -1)
вывод json_int("1.5", "", -2)
вывод json_int("\"42\"", "", -3)
вывод json_вещ("[1.25]", "/0", 0.0) * 2.0
вывод json_float("null", "", 3.5)
вывод json_float("2.5", "", 0.0) - 1
вывод 1 + json_float("2.5", "", 0.0)
вывод json_лог("false", "", да)
вывод json_bool("{}", "/missing", да)
вывод json_лит("{\"a/b\":\"ёж\"}", "/a~1b", "?") + "!"
вывод json_text("bad", "", "ошибка")
вывод json_text("\"\"", "", "?") = ""
кон
''', [
        "Ответ 42", "[1, 3, 2]", "[1, 2, 3]", "яяя", "[ёж, жа, б]", "([a, b, c], 2)",
        "7", "нет", "[1, 2]", "[[5, 6], [6, 7]]", "29 366", "да", "0", "1970",
        "понедельник", "январь", "да", "да", "file", "42", "example.com",
        "да", "нет", "нет", "null", "да", "да", "object", "array", "boolean",
        "number", "string", "null", "[42, null, , 42]", "[, ]", "[[true], true]",
        "[1,2]", "YWJj", "abc", "ёж +/%", "file.kum", "kum",
        "43", "9007199254740993", "-1", "-2", "-3", "2.5", "3.5", "1.5", "3.5", "нет", "да",
        "ёж!", "ошибка", "да",
    ], ["Ошибка: 17", "Диагностика"])


def exercise(interpreter, compiler, program, expected, errors=()):
    with tempfile.TemporaryDirectory() as folder:
        source = Path(folder) / "parity.kum"
        exe = Path(folder) / ("parity.exe" if os.name == "nt" else "parity")
        source.write_text(program + "\n", encoding="utf8")
        for cmd in ([interpreter, source], [exe]):
            if cmd == [exe]:
                subprocess.run([compiler, source, "-O", "3", "-o", exe], check=True, timeout=300)
            run = subprocess.run(cmd, encoding="utf8", capture_output=True, timeout=30)
            output = run.stdout.splitlines()
            if run.returncode or run.stderr.splitlines() != list(errors):
                raise ValueError(f"{cmd}: exit {run.returncode}, stderr {run.stderr!r}")
            if output != expected:
                differences = [(i, a, b) for i, (a, b) in enumerate(zip(output, expected)) if a != b]
                raise ValueError(f"{cmd}: {differences[:5]}, line counts {len(output)}, {len(expected)}")


if __name__ == "__main__":
    check_graph(*sys.argv[1:])
    check(*sys.argv[1:])
