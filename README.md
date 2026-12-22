<p align="center">
  <img src=".github/assets/kumir3-banner.webp" width="100%" alt="Kumir 3 · VAIPROG">
</p>

<h1 align="center">Кумир 3</h1>

<p align="center"><strong>Алгоритмы по-русски. Интерпретатор и компилятор на Rust.</strong></p>

<p align="center">
  <a href="https://github.com/VAIPROG/kumir3-core/releases">Скачать</a> ·
  <a href="https://vai-rice.space/kumir3-core/">Читать KITE</a> ·
  <a href="examples/corpus">Открыть задачник</a> ·
  <a href="https://t.me/kumir3com">Telegram</a> ·
  <a href="EN.README.md">English</a>
</p>

## <img src=".github/assets/emoji/wink.png" width="42" alt=""> Первая программа

Как вытащить имя раздела из адреса `Кумир/api`? Разделим строку по косой черте и возьмём последнюю часть.

```kumir
алг главный
нач
    лит путь := "Кумир/api"
    таб лит части := путь.разделить("/")

    вывод части.первая()
    вывод части.последняя()
    вывод части.содержит("api")
кон
```

```text
Кумир
api
да
```

Сохрани программу в UTF-8 под именем `путь.kum`. Её можно запустить как обычный текстовый файл через интерпретатор или собрать в отдельную программу.

А теперь допиши перед `кон` ещё одну строку.

```kumir
вывод части.перевернуть().соединить(" → ")
```

Получится `api → Кумир`. Если снова вывести `части.первая()`, там по-прежнему будет `Кумир`. Метод разворота возвращает новую таблицу.

У Астольфо на обложке есть [ещё один пример](examples/corpus/2-tipy/stroki/russkie-metody.kum). В нём мы убираем пробелы, приводим текст к нижнему регистру и проверяем, что выведут обе версии программы.

## <img src=".github/assets/emoji/code.png" width="42" alt=""> Как запустить

Проект находится в альфе. [Релизы](https://github.com/VAIPROG/kumir3-core/releases) привязаны к тегам. В этом README описана ветка `dev`, поэтому для последних изменений бери артефакт успешной [сборки dev](https://github.com/VAIPROG/kumir3-core/actions/workflows/build.yml?query=branch%3Adev) или собери ядро из исходников.

Распакуй архив для своей системы и положи рядом `путь.kum`. Открой терминал в этой папке. Для интерпретатора установка Rust не требуется.

**Linux и macOS**

```sh
./interpreter-cli путь.kum
```

**Windows PowerShell**

```powershell
.\interpreter-cli.exe .\путь.kum
```

| Инструмент | Когда его выбрать |
| --- | --- |
| `interpreter-cli` | Запустить файл, проверить вывод или воспроизвести ошибку. |
| `interpreter-tui` | Поработать в интерактивном текстовом интерфейсе. |
| `kumir3-compiler` | Собрать исполняемый файл, посмотреть IR или сгенерированный Rust. |

Запускай программы из доверенных источников. Системные библиотеки позволяют читать и менять файлы, открывать сетевые соединения и вызывать системные команды.

### Сборка отдельной программы

Если в архиве есть папка `runtime`, оставь её рядом с компилятором. Установи системный линковщик и версию Rust, указанную в `runtime/toolchain.txt`. Ниже пример для комплекта под Rust 1.100.1.

```sh
rustup toolchain install 1.100.1 --profile minimal
rustup run 1.100.1 ./kumir3-compiler путь.kum -O 3 -o route
./route
```

В Windows понадобятся MSVC Build Tools. Укажи имя выходного файла `route.exe`.

Компилятор пока поддерживает часть языка. В частности, результат динамического типа у `json_разбор` доступен только в интерпретаторе. Для извлечения поля в обоих режимах подойдёт `json_указатель`. Генерация WebAssembly пока недоступна.

[Установка компилятора, параметры запуска и ограничения](docs/COMPILER_GUIDE.md)

## <img src=".github/assets/emoji/duck.png" width="42" alt=""> Задачник с ответами

В [корпусе программ](examples/corpus) тесты записаны прямо в комментариях. Открой файл, найди `КЕЙС` и попробуй предсказать ответ, прежде чем читать `ОЖИДАЕМЫЙ ВЫВОД`. В одном файле может быть несколько независимых задач. Все случаи по отдельности запускает тестовая программа корпуса.

| Что хочется понять | Что открыть |
| --- | --- |
| Когда выбирать цикл со счётчиком | [Шесть форм цикла](examples/corpus/1-osnovy/cikly/shest-form.kum) |
| Как связать несколько методов | [Обработка пути](examples/corpus/2-tipy/stroki/cepochka-metodov.kum) |
| Как найти первое совпадение | [Поиск и удаление повторов](examples/corpus/5-algoritmy/tablicy-algoritmy/unikalnye.kum) |
| Как подключить свой код | [Пример библиотеки](examples/test_user_library) и [вызовы её алгоритмов](examples/use_test_library.kum) |

<details>
<summary>Почему части.индекс("api") возвращает 2, а части[2] выдаёт ошибку?</summary>

Поиск нумерует совпадения с единицы. Если совпадений нет, он возвращает ноль. В квадратных скобках первый элемент имеет индекс 0. В нашем пути всего два элемента, поэтому доступны `части[0]` и `части[1]`.

```kumir
цел место := части.индекс("api")
если место > 0 то
    вывод части[место - 1]
все
```

Подробности в [KITE 16, раздел 6](https://vai-rice.space/kumir3-core/KITE-0016-stdlib.html#builtins-other).

</details>

## <img src=".github/assets/emoji/exia.png" width="42" alt=""> Бэкенд на Кумире

В [examples/backend](examples/backend) живёт небольшой трекер подготовки к [PROD](https://prodcontest.com/). Открываешь страницу, отмечаешь готовые части проекта и сохраняешь. После перезапуска отметки остаются на месте.

[Сервер](examples/backend/api.kum) написан на Кумире. Он принимает HTTP-запросы, проверяет JSON и записывает прогресс в файл. [Страница](examples/backend/index.html) работает в браузере на HTML и JavaScript.

### Запуск из корня репозитория

После сборки в режиме release выполни в Linux или macOS следующую команду. Для проверки выбери новый путь к файлу прогресса.

```sh
KUMIR_WEB="$PWD/examples/backend/index.html" \
KUMIR_DATA="$PWD/target/progress.json" \
target/release/interpreter-cli examples/backend/api.kum
```

Открой <http://127.0.0.1:8080/>. Во втором терминале можно обратиться к серверу напрямую.

```sh
curl http://127.0.0.1:8080/health
curl -H 'Content-Type: application/json' \
  -d '{"message":"Эксия, сборка готова?"}' \
  http://127.0.0.1:8080/echo
```

| Запрос | Что проверить |
| --- | --- |
| `GET /health` | Сервер отвечает `{"ok":true}`. |
| `POST /echo` | Ответ содержит переданное поле `message`. |
| `GET /api/progress` | До первого сохранения все четыре значения ложные. |
| `PUT /api/progress` | Сервер принимает полный набор логических значений и отклоняет неверные данные. |

Пример тела запроса для сохранения прогресса.

```json
{
  "backend": true,
  "api": true,
  "web": false,
  "mobile": false
}
```

Попробуй заменить `true` на `"true"`. Сервер ответит кодом 400. Кавычки превратили логическое значение в строку.

Сервер обрабатывает подключения по очереди. Входящего TLS нет. Оставь его на локальном адресе. Для повторяемой проверки есть [скрипт](tools/check_api.py), [инструкция для Docker](docs/PROD.md) и [разбор HTTP в KITE 19](https://vai-rice.space/kumir3-core/KITE-0019-http-api.html).

Это самостоятельная тренировка. Возможность использовать свой компилятор на олимпиаде нужно сверить с условиями конкретного этапа.

## <img src=".github/assets/emoji/db.png" width="42" alt=""> Что будет с данными

Сейчас трекер сохраняет план целиком. Для одного человека этого достаточно. Представь, что два участника открыли одну версию плана. Первый отметил бэкенд, второй отметил веб и сохранил свою копию позже. Первая отметка пропала.

В [KITE 20](arch/kite/KITE-0020-databases.html) обсуждаем, как обновлять отдельные записи и отменять группу изменений при ошибке. Начать хотим с SQLite, затем подключить PostgreSQL. В черновике есть примеры параметров SQL и сценарий для проверки отката в обоих режимах.

**Драйверы пока не реализованы.** В текущей версии для сохранения доступны [файловые операции](docs/SYSTEM_LIBRARIES.md).

## <img src=".github/assets/emoji/kite.png" width="42" alt=""> Как читать KITE

KITE расшифровывается как «Кумир: Инновации, Технологии, Эволюция». В [реестре](https://vai-rice.space/kumir3-core/) можно искать по номеру, названию или задаче. Попробуй ввести `16`, `импорт` или `HTTP`.

| Вопрос | Где искать |
| --- | --- |
| Из чего состоит программа? | [KITE 1](https://vai-rice.space/kumir3-core/KITE-0001-language-overview.html) |
| Почему значение нельзя присвоить переменной? | [Типы](https://vai-rice.space/kumir3-core/KITE-0002-type-system.html) |
| Где ищется имя переменной? | [Области видимости](https://vai-rice.space/kumir3-core/KITE-0004-environments-scope.html) |
| Как записать выражение и в каком порядке оно вычислится? | [Грамматика](https://vai-rice.space/kumir3-core/KITE-0012-grammar.html) и [семантика](https://vai-rice.space/kumir3-core/KITE-0013-expression-semantics.html) |
| Как сделать тест из примера? | [Структура корпуса](https://vai-rice.space/kumir3-core/KITE-0018-testing.html) |

Статус документа показывает, на какой стадии находится обсуждение правил. Фактическую поддержку в интерпретаторе и компиляторе сверяй с [аудитом ядра](docs/CORE_AUDIT.md).

### Локальная копия стандарта

Для сборки сайта нужен [Bun](https://bun.sh/). Запусти команды из корня проекта.

```sh
bun tools/kite-site.ts
python3 -m http.server 7000 --bind 127.0.0.1 --directory target/kite-site
```

Открой <http://127.0.0.1:7000/>. Исходные документы и инструкция по редактированию лежат в [arch/kite](arch/kite/README.md).

## <img src=".github/assets/emoji/ferris.png" width="42" alt=""> Сборка ядра

Установи [rustup](https://rustup.rs/). Версию Rust задаёт [rust-toolchain.toml](rust-toolchain.toml). Для сетевой библиотеки на Windows также нужен [NASM](https://www.nasm.us/).

```sh
git clone -b dev https://github.com/VAIPROG/kumir3-core.git
cd kumir3-core
cargo build --workspace --release --locked
cargo test --workspace --locked
```

Проверить установку можно на готовой программе.

```sh
target/release/interpreter-cli examples/test_integration.kum
```

Для PowerShell используй `.\target\release\interpreter-cli.exe examples\test_integration.kum`.

### Куда смотреть в исходниках

| Каталог | С чего начать |
| --- | --- |
| [shared](shared/src) | Лексер, парсер, типы данных и общие операции. |
| [interpreter](interpreter/src) | Выполнение выражений, область видимости и вызовы алгоритмов. |
| [compiler](compiler/src) | Перевод дерева программы в IR, оптимизации и генерация Rust. |
| [tools](tools) | Сборка документации, проверка HTTP и измерение производительности. |

Если меняешь библиотеку, загляни в [общий реестр](shared/src/libraries/registry.rs). Если пишешь собственную, начни с [руководства по пользовательским библиотекам](docs/USER_LIBRARIES.md).

### Проверка перед pull request

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p kumir3-interpreter --test corpus --locked -- --nocapture
```

Для ошибки компилятора полезнее всего маленький файл, который даёт разные ответы при обычном запуске и после сборки. Приложи его к [задаче](https://github.com/VAIPROG/kumir3-core/issues), укажи ОС, версию и команду запуска. Если проблема зависит от уровня оптимизации, покажи оба результата.

## <img src=".github/assets/emoji/monster.png" width="42" alt=""> Кто всё это придумал

Я Вадим, в сети VAIPROG. В школе мы пишем алгоритмы на русском. Мне захотелось оставить знакомые `алг`, `нач` и `кон` и посмотреть, насколько далеко с ними можно зайти. Сейчас один из ответов на этот вопрос открывается в браузере на порту 8080.

Кумир 3 развивается независимо от авторов классического [КуМира](https://www.niisi.ru/). Спасибо им за язык, на котором многие из нас написали первый цикл.

<details>
<summary>Почему в репозитории столько розового?</summary>

Астольфо занял обложку. Фембои из отдела контроля качества попросили свою тему оформления. Эксия из NIKKE проверяет, что в JSON уцелели кавычки, а белый Monster на скриншоте проходит как светлая тема.

В учебном банке операция «купить белый Monster» проходит дважды. Первый раз по карте, второй раз в тесте на повторный запрос. Если баланс уменьшился дважды, у нас баг. Т-Банк в этом эксперименте участия не принимает.

За зелёную сборку БВИ пока никто не выдаёт. Условия приёма без вступительных испытаний проверяй на сайте выбранного вуза.

[Забрать эмодзи из README](.github/assets/emoji)

</details>

## <img src=".github/assets/emoji/heart.png" width="42" alt=""> Присоединиться

В [Telegram](https://t.me/kumir3com) можно показать свою программу и обсудить идеи. Для изменений в ядре есть [правила участия](CONTRIBUTING.md), для вопросов о проекте есть [ЧаВо](arch/ru/ЧаВо.md). Связаться с автором можно по адресу [just@vai-prog.ru](mailto:just@vai-prog.ru).

Код распространяется на выбор по [MIT](LICENSE-MIT) или [Apache 2.0](LICENSE-APACHE). [Манифест Kumir3 House](LICENSE.md).

<p align="center"><a href="CHANGELOG.md">История изменений</a> · <a href="https://github.com/VAIPROG/kumir3-core/actions/workflows/build.yml">Состояние сборки</a> · <a href="EN.CONTRIBUTING.md">Contributing in English</a></p>
