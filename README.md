<p align="center">
  <img src=".github/assets/astolfo-prod.webp" width="100%" alt="Кумир 3 и PROD 26/27. Астольфо в наушниках машет рукой на фоне ночного города.">
</p>

<h1 align="center">Кумир 3</h1>

<p align="center">
  <a href="https://rust-lang.org/"><img src="https://img.shields.io/badge/Made_with-Rust-ffac91?style=for-the-badge&amp;logo=rust&amp;logoColor=white" alt="Написано на Rust"></a>
  <a href=".github/assets/astolfo-house.webp"><img src="https://img.shields.io/badge/Mascot-Astolfo-ffadd7?style=for-the-badge" alt="Mascot Astolfo"></a>
  <a href="https://www.monsterenergy.com/"><img src="https://img.shields.io/badge/Powered_by-Monster_Energy-b8edaa?style=for-the-badge" alt="Powered by Monster Energy"></a>
  <a href="https://t.me/kumir3com"><img src="https://img.shields.io/badge/Telegram-Join_chat-87cefa?style=for-the-badge&amp;logo=telegram&amp;logoColor=white" alt="Telegram"></a>
  <br>
  <a href="https://github.com/VAIPROG/kumir3-core/actions/workflows/build.yml?query=branch%3Adev"><img src="https://github.com/VAIPROG/kumir3-core/actions/workflows/build.yml/badge.svg?branch=dev" alt="CI · dev"></a>
  <a href="https://github.com/VAIPROG/kumir3-core/actions/workflows/pages.yml?query=branch%3Adev"><img src="https://github.com/VAIPROG/kumir3-core/actions/workflows/pages.yml/badge.svg?branch=dev" alt="KITE · dev"></a>
  <a href="https://github.com/VAIPROG/kumir3-core/releases"><img src="https://img.shields.io/github/v/release/VAIPROG/kumir3-core?include_prereleases&amp;color=cb87ff" alt="Свежая версия"></a>
</p>

<p align="center"><strong>Алгоритмы по-русски. Интерпретатор и компилятор на Rust.</strong></p>

<p align="center">
  <a href="https://github.com/VAIPROG/kumir3-core/releases">Скачать</a> ·
  <a href="https://vai-rice.space/kumir3-core/">Читать KITE</a> ·
  <a href="examples/corpus">Открыть задачник</a> ·
  <a href="https://t.me/kumir3com">Telegram</a> ·
  <a href="EN.README.md">English</a>
</p>

## <img src=".github/assets/emoji/rush.png" alt="" width="42"> Идём брать арену языков

Звучит как рофл? Немного. Но мы всерьёз хотим, чтобы **Кумир 3 стал звездой PROD 26/27**. Представь защиту. Жюри спрашивает, на чём написан бэкенд. Ты открываешь файл, а там `алг главный`.

Если ты готовишься к международной олимпиаде [PROD](https://prodcontest.com/), **попробуй Кумир хотя бы на одну олимпиаду**. Для начала напиши на нём одну тренировочную задачу. Или возьми [наш сервер](examples/backend/api.kum) и добавь маршрут, которого тебе не хватает. Если пришлось переходить на другой язык, нам особенно интересно, на какой строчке это случилось.

[Залетай в чат](https://t.me/kumir3com) с фразой «Я на арену». Расскажи, что собираешься делать. Нам нужны и те, кто пишет ядро, и те, кто впервые открыл файл `.kum`.

> Перед сдачей проверь, разрешены ли выбранные инструменты на твоём этапе. Задания и решения олимпиады оставь у себя. Для обсуждения бага в чате подойдёт придуманный тобой пример.

## <img src=".github/assets/emoji/wink.png" width="42" alt=""> Первая программа

Для файлов `.kum` есть [расширение VS Code и VSCodium](editors/vscode/README.md) с подсветкой, подсказками параметров встроенных и импортированных функций и переходом к алгоритмам. В комплект входит сервер LSP.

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

У Астольфо с обложки есть [ещё один пример](examples/corpus/2-tipy/stroki/russkie-metody.kum). В нём мы убираем пробелы, приводим текст к нижнему регистру и проверяем, что выведут обе версии программы.

### Отобрать, отсортировать, посчитать

```kumir
пусть баллы := массив(3, 1, 4, 2)
вывод отобрать(баллы, x => x > 2)
вывод свернуть(баллы, 0, (итог, x) => итог + x)
```

[Локальные замыкания](examples/local_closures.kum) работают в обоих движках. Если объявить `пусть f := x => x + a`, а затем изменить `a`, вызов `f(5)` использует прежнее значение. Можно передать `f` в `map` или другую локальную лямбду.

Получатся `[3, 4]` и `10`. [Пример для обоих движков](examples/set/collections.kum) показывает ещё и поиск, сортировку по ключу и передачу алгоритма по имени. Для отладки олимпиадного решения пригодится `стдошибки.вывод "Баллы: ", баллы`. Ответ в stdout останется чистым.

## <img src=".github/assets/emoji/code.png" width="42" alt=""> Как запустить

Проект находится в альфе. [Релизы](https://github.com/VAIPROG/kumir3-core/releases) привязаны к тегам. В этом README описана ветка `dev`, поэтому для последних изменений бери артефакт успешной [сборки dev](https://github.com/VAIPROG/kumir3-core/actions/workflows/build.yml?query=branch%3Adev) или собери ядро из исходников.

Распакуй архив для своей системы и положи рядом `путь.kum`. Открой терминал в этой папке. Для интерпретатора установка Rust не требуется.

**Linux и macOS**

```sh
./kumir3-interpreter путь.kum
```

**Windows PowerShell**

```powershell
.\kumir3-interpreter.exe .\путь.kum
```

| Инструмент | Когда его выбрать |
| --- | --- |
| `kumir3-interpreter` | Запустить файл, проверить вывод или воспроизвести ошибку. |
| `kumir3-tui` | Поработать в интерактивном текстовом интерфейсе. |
| `kumir3-compiler` | Собрать исполняемый файл, посмотреть IR или сгенерированный Rust. |

В Alpha 7 команды назывались `interpreter-cli` и `interpreter-tui`. В сборках `dev` используй новые имена. Компилятор сохранил имя `kumir3-compiler`. Держи все три файла рядом.

### От строки в REPL до запуска программы

Открой `./kumir3-interpreter repl` или `./kumir3-tui`. Введи по очереди три строки.

```text
вывод 6 * 7
.save ответ.kum
.opt 2
```

Теперь **F4** проверит синтаксис, **F5** выполнит файл через интерпретатор, **F6** соберёт программу, **F7** соберёт и запустит её. **F8** покажет статистику. Для существующего файла начни с `.открыть ответ.kum`. [Все команды и требования к Rust](docs/COMPILER_GUIDE.md#терминал-и-repl).

Для разового запуска без сохранения бинарника используй `./kumir3-compiler run --time ответ.kum`. Время сборки и выполнения попадёт в stderr, ответ программы останется в stdout.

Запускай программы из доверенных источников. Системные библиотеки позволяют читать и менять файлы, открывать сетевые соединения и вызывать системные команды.

### <img src=".github/assets/emoji/stars.png" alt="" width="30"> Сборка отдельной программы

Если в архиве есть папка `runtime`, оставь её рядом с компилятором. Установи системный линковщик и версию Rust, указанную в `runtime/toolchain.txt`. Ниже пример для комплекта под Rust 1.100.1.

```sh
rustup toolchain install 1.100.1 --profile minimal
rustup run 1.100.1 ./kumir3-compiler путь.kum -O 3 -o route
./route
```

В Windows понадобятся MSVC Build Tools. Укажи имя выходного файла `route.exe`.

Компилятор пока поддерживает часть языка. В обоих режимах поле можно прочитать через `json_разбор(текст)["items"][0]["id"]`. Если нужен сериализованный фрагмент JSON, используй `json_указатель`. Генерация WebAssembly пока недоступна.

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
<summary><img src=".github/assets/emoji/lost.png" alt="" width="30"> Почему части.индекс("api") возвращает 2, а части[2] выдаёт ошибку?</summary>

Поиск нумерует совпадения с единицы. Если совпадений нет, он возвращает ноль. В квадратных скобках первый элемент имеет индекс 0. В нашем пути всего два элемента, поэтому доступны `части[0]` и `части[1]`.

```kumir
цел место := части.индекс("api")
если место > 0 то
    вывод части[место - 1]
все
```

Подробности в [KITE 16, раздел 6](https://vai-rice.space/kumir3-core/KITE-0016-stdlib.html#builtins-other).

</details>

### Числа для олимпиадных задач

Цветовой канал помещается в `нат_8`, номер порта — в `нат_16`. Если сумма может выйти за пределы 64 бит, объяви её как `цел_128`. [Пример с границами типов](examples/set/widths.kum) запускается в обоих режимах.

```kumir
нат_64 максимум := 18446744073709551615
цел_128 сумма := максимум + 1
вывод сумма
```

У `вещ_128` пока экспериментальный статус. Целое при преобразовании сохраняет до 113 значащих двоичных разрядов. Дробный литерал сначала читается как `вещ_64`.

## <img src=".github/assets/emoji/exia.png" width="42" alt=""> Бэкенд на Кумире

В [examples/backend](examples/backend) живёт небольшой трекер подготовки к [PROD](https://prodcontest.com/). Открываешь страницу, отмечаешь готовые части проекта и сохраняешь. После перезапуска отметки остаются на месте.

[Сервер](examples/backend/api.kum) написан на Кумире. Он принимает HTTP-запросы, проверяет JSON и записывает прогресс в файл. [Страница](examples/backend/index.html) работает в браузере на HTML и JavaScript.

### Запуск из корня репозитория

После сборки в режиме release выполни в Linux или macOS следующую команду. Для проверки выбери новый путь к файлу прогресса.

```sh
KUMIR_WEB="$PWD/examples/backend/index.html" \
KUMIR_DATA="$PWD/target/progress.json" \
target/release/kumir3-interpreter examples/backend/api.kum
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
| `GET /health` | Сетевой поток отдаёт постоянный ответ `{"ok":true}`. Для проверки обработчика нужен `/echo`. |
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

Пример читает до 128 запросов одновременно. Через `http_статика` можно зарегистрировать до 64 публичных GET-маршрутов. Их ответы обходят прикладной код, включая проверку прав. Код на Кумире обрабатывает готовые запросы по очереди. Входящего TLS нет. Оставь его на локальном адресе. Для повторяемой проверки есть [скрипт](tools/check_api.py), [инструкция для Docker](docs/PROD.md) и [разбор HTTP в KITE 19](https://vai-rice.space/kumir3-core/KITE-0019-http-api.html).

Это самостоятельная тренировка. Возможность использовать свой компилятор на олимпиаде нужно сверить с условиями конкретного этапа.

### Задачи и несколько ядер в ветке `dev`

В [примере с двумя суммами](examples/tasks/parallel.kum) левая и правая части запускаются до первого ожидания. Попробуй поставить `KUMIR_WORKERS=1`, а затем `2` и сравнить время. Ответ останется тем же.

```kumir
алг асинх главный
нач
    авто левая := параллельно(сумма_отрезка(1, 5000))
    авто правая := параллельно(сумма_отрезка(5001, 10000))
    вывод ждать левая + ждать правая
кон
```

[Маршруты HTTP](examples/backend/routes.kum) можно объявлять прямо над алгоритмом. Попробуй `@get("/hello/{имя}")` или `@получить("/hello/{имя}")`. Запусти пример и открой `http://127.0.0.1:8080/hello/Astolfo`. В обработчиках можно объявлять локальные строки и выбирать ответ через вложенные `если`. Каждая ветвь должна вернуть строку через `знач`.

Попробуй `curl --data '  Астольфо  ' http://127.0.0.1:8080/greet/SPB`. Сервер вернёт `Привет, Астольфо (SPB)`. Если отправить одни пробелы, получишь `Представься!`.

В том же примере `POST /users` собирает ответ из JSON, строки запроса и заголовка. Запусти сервер и выполни команду во втором терминале.

```sh
curl -i 'http://127.0.0.1:8080/users?city=Saint+Petersburg' -H 'Content-Type: application/json' -H 'X-Request-Id: prod-7' -d '{"user":{"name":"Астольфо"}}'
```

Сервер ответит `201`, вернёт `X-Request-Id: prod-7` и объект `{"city":"Saint Petersburg","name":"Астольфо"}`. За пустое имя получишь `422`, за сломанный JSON — `400`. Для вложенных данных смотри `POST /envelope` и [KITE 19](arch/kite/KITE-0019-http-api.html).

Сервер `http_запуск` поддерживает HTTP/1.1 Keep-Alive. Попробуй `curl -i -b 'theme=dark' http://127.0.0.1:8080/theme`. В примере `http_куки("theme")` читает выбор пользователя, PUT задаёт тему, DELETE сбрасывает её. Для передачи Secure cookie в браузере нужен HTTPS.

Чтобы подключить фронтенд с `http://localhost:5173` и получить [OpenAPI 3.1](http://127.0.0.1:8080/openapi.json), перезапустите сервер с двумя переменными окружения. Они работают и в нативной сборке. По умолчанию обе возможности отключены.

```sh
KUMIR_CORS_ORIGINS=http://localhost:5173 KUMIR_OPENAPI=1 target/debug/kumir3-interpreter examples/backend/routes.kum
```

Для частичного обновления есть `@изменить` / `@patch`, для удаления — `@удалить` / `@delete`. Команда `curl -i -X OPTIONS http://127.0.0.1:8080/notes/7` покажет доступные методы. Пример возвращает текст без сохранения данных.

В [примере с каналом](examples/tasks/channels.kum) одна задача отправляет число, другая отменяется до старта. Оба примера экспериментальные.

Для работы в одном потоке есть `запустить`, `уступить` и `ждать`. Обе модели экспериментальные. [Три запускаемых примера и ограничения](examples/tasks/README.md).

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

<p align="center">
  <a href="https://github.com/stvlynn/spines"><img src=".github/assets/stack.svg" width="320" alt="Rust · Docker · GitHub"></a>
</p>

Установи [rustup](https://rustup.rs/). Версию Rust задаёт [rust-toolchain.toml](rust-toolchain.toml). Для сетевой библиотеки на Windows также нужен [NASM](https://www.nasm.us/).

```sh
git clone -b dev https://github.com/VAIPROG/kumir3-core.git
cd kumir3-core
cargo build --workspace --release --locked
cargo test --workspace --locked
```

Проверить установку можно на готовой программе.

```sh
target/release/kumir3-interpreter examples/test_integration.kum
```

Для PowerShell используй `.\target\release\kumir3-interpreter.exe examples\test_integration.kum`.

### Куда смотреть в исходниках

| Каталог | С чего начать |
| --- | --- |
| [shared](shared/src) | Лексер, парсер, типы данных и общие операции. |
| [interpreter](interpreter/src) | Выполнение выражений, область видимости и вызовы алгоритмов. |
| [compiler](compiler/src) | Перевод дерева программы в IR, оптимизации и генерация Rust. |
| [tools](tools) | Сборка документации, проверка HTTP и [замеры производительности](tools/bench/README.md). |

Если меняешь библиотеку, загляни в [общий реестр](shared/src/libraries/registry.rs). Если пишешь собственную, начни с [руководства по пользовательским библиотекам](docs/USER_LIBRARIES.md).

### <img src=".github/assets/emoji/angry.png" alt="" width="30"> Проверка перед pull request

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p kumir3-interpreter --test corpus --locked -- --nocapture
```

Для ошибки компилятора полезнее всего маленький файл, который даёт разные ответы при обычном запуске и после сборки. Приложи его к [задаче](https://github.com/VAIPROG/kumir3-core/issues), укажи ОС, версию и команду запуска. Если проблема зависит от уровня оптимизации, покажи оба результата.

<p align="center">
  <img src=".github/assets/astolfo-house.webp" width="100%" alt="Kumir House. Астольфо за ноутбуком в ночной студии.">
</p>

## <img src=".github/assets/emoji/monster.png" width="42" alt=""> Кто всё это придумал

Я Вадим, в сети VAIPROG. Всё началось с шутки. А что, если взять школьный Кумир, переписать его на Rust и пойти с ним на PROD?

Поначалу мне хватило бы того, что программа с `алг`, `нач` и `кон` вообще запустится. Потом захотелось собрать её в отдельный файл. А однажды я открыл в браузере `localhost:8080` и получил ответ от сервера, написанного на Кумире.

В этот момент шутка зашла слишком далеко, чтобы вот так взять и бросить проект. Теперь мне хочется увидеть, что на этом языке напишешь ты.

Кумир 3 развивается независимо от авторов классического [КуМира](https://www.niisi.ru/). Спасибо им за язык, на котором многие из нас написали первый цикл.

<details>
<summary>Почему в репозитории столько розового?</summary>

Кто-то однажды сказал, что «на Rust пишут только фембои». Я понимаю, что это мем, но тейк был слишком хорош, чтобы оставить его в том чате. Так у нас и сложилось комбо **Астольфо × Rust × Кумир**. Теперь у школьного языка две розовые обложки, а у краба на ноутбуке Астольфо есть собственный стикер.

**Из журнала расследований Kumir House. Дело о пропавшем тесте.**

<img src=".github/assets/emoji/smug.png" alt="Астольфо ухмыляется" width="30"> Астольфо перехватил косу, чтобы она опять не нажала Enter.

> Погоди, у меня идея. Давай отправим пустую строку. Если сервер вернёт 500, с тебя белый Monster. Если 400, я крашу ногти в цвет твоей темы редактора.

<img src=".github/assets/emoji/doubt.png" alt="Скепсис" width="30"> Эксия из NIKKE молча отправила `{"message":""}`. Сервер ответил 200.

<img src=".github/assets/emoji/laugh.png" alt="Смех" width="30"> Поле на месте. Строка пустая. Для `/echo` это корректное сообщение. А вот на `{}` сервер вернёт 400. Так у нас появился ещё один тест, а у Астольфо появился повод выбрать сразу два лака.

В отделе фембойской эстетики до сих пор спорят, какой бант лучше смотрится при свете газовых фонарей. [Старая обложка с Астольфо](.github/assets/kumir3-banner.webp) приобщена к делу как вещественное доказательство.

<img src=".github/assets/emoji/tears.png" alt="Слёзы" width="30"> В учебном банке операция «купить белый Monster» проходит дважды. Первый раз по карте, второй раз в тесте на повторный запрос. Если баланс уменьшился дважды, у нас баг. Т-Банк в этом эксперименте участия не принимает.

За зелёную сборку БВИ пока никто не выдаёт. Условия приёма без вступительных испытаний проверяй на сайте выбранного вуза.

<img src=".github/assets/emoji/sleep.png" alt="Астольфо заснул" width="30"> Кстати, сборка уже закончилась. Можно идти спать.

[Забрать все 18 эмодзи из README](.github/assets/emoji)

</details>

## <img src=".github/assets/emoji/heart.png" width="42" alt=""> Присоединиться

В [Telegram](https://t.me/kumir3com) можно показать свою программу и обсудить идеи. Для изменений в ядре есть [правила участия](CONTRIBUTING.md), для вопросов о проекте есть [ЧаВо](arch/ru/ЧаВо.md). Связаться с автором можно по адресу [just@vai-prog.ru](mailto:just@vai-prog.ru).

Код распространяется на выбор по [MIT](LICENSE-MIT) или [Apache 2.0](LICENSE-APACHE). [Манифест Kumir3 House](LICENSE.md).

<p align="center"><a href="CHANGELOG.md">История изменений</a> · <a href="https://github.com/VAIPROG/kumir3-core/actions/workflows/build.yml">Состояние сборки</a> · <a href="EN.CONTRIBUTING.md">Contributing in English</a></p>
