# Внешняя библиотека на Rust

Эксперимент KITE 15 §3.13. В [demo.kum](demo.kum) подключается модуль `расширения`. Вызов по имени `demo` передаёт строку в скомпилированный отдельно [demo.rs](demo.rs). Пример считает символы Unicode, поэтому программа печатает 5 и 3.

**Запускайте только проверенные библиотеки.** Их код работает внутри процесса с его правами. Загружать библиотеки из недоверенного каталога опасно. Сбой или нарушение контракта в модуле может повредить память или завершить программу.

## Linux и macOS

Выполните из корня репозитория. В macOS замените расширение `.so` на `.dylib` в обеих строках.

```sh
cargo build --locked --workspace
rustc --edition=2024 --crate-type=cdylib examples/extensions/demo.rs -o target/demo.so
export KUMIR3_PLUGIN_DEMO="$PWD/target/demo.so"
target/debug/kumir3-interpreter examples/extensions/demo.kum
target/debug/kumir3-compiler examples/extensions/demo.kum -o target/demo-app
target/demo-app
unset KUMIR3_PLUGIN_DEMO
```

## Windows PowerShell

```powershell
cargo build --locked --workspace
rustc --edition=2024 --crate-type=cdylib examples/extensions/demo.rs -o target/demo.dll
$env:KUMIR3_PLUGIN_DEMO = (Resolve-Path target/demo.dll).Path
target/debug/kumir3-interpreter.exe examples/extensions/demo.kum
target/debug/kumir3-compiler.exe examples/extensions/demo.kum -o target/demo-app.exe
target/demo-app.exe
Remove-Item Env:KUMIR3_PLUGIN_DEMO
```

## Контракт v1

- Имя задаёт запускающий процесс. Для `пример` выберите латинский идентификатор, например `example`, и задайте `KUMIR3_PLUGIN_EXAMPLE` абсолютным путём к файлу. Допустимы A–Z, цифры и подчёркивание. В Кумире используйте нижний регистр. Не передавайте путь в качестве имени.
- Динамическая библиотека должна соответствовать платформе и архитектуре процесса. Загрузка происходит при первом вызове. Загруженная библиотека остаётся в процессе до его завершения. Если файл заменили, перезапустите процесс.
- Символ `kumir3_call_v1` имеет соглашение вызова C. Аргументы в порядке передачи — указатель на входные байты UTF-8, длина в байтах, указатель на выходной буфер и его ёмкость. Обе длины имеют тип `size_t`. Возвращаемое значение типа `ptrdiff_t` задаёт число записанных байтов или отрицательный код ошибки. Лимит запроса и ответа равен 65 536 байтам для каждого. Завершающий нуль не требуется.
- Буферами владеет вызывающая сторона. Нельзя сохранять указатели, освобождать чужую память, выходить за границы, раскручивать стек через ABI или полагаться на однопоточность. На границе проверяются размер ответа и корректность UTF-8.
- Для структурированных запросов модуль может определить протокол JSON. Типы Rust, указатели на соединения и SQL-параметры в соглашение v1 не входят. Пример не содержит драйверов баз данных.
