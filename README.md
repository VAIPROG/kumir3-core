<h1 align="center"><img width="100%" src=".github/assets/kumir3-banner.webp" alt="KUMIR 3 — VAIPROG"></h1>

<div align="center">
  <a href="https://github.com/VAIPROG/kumir3-core/actions/workflows/build.yml">
    <img src="https://github.com/VAIPROG/kumir3-core/actions/workflows/build.yml/badge.svg" alt="Build & Release" />
  </a>
  <img src="https://img.shields.io/badge/Rust-built-orange?style=for-the-badge&logo=rust" alt="Rust built" />
  <img src="https://img.shields.io/badge/Powered%20by-Monster%20Energy-green?style=for-the-badge" alt="Powered by Monster Energy" />
  <img src="https://img.shields.io/badge/Mascot-Astolfo-pink?style=for-the-badge" alt="Mascot Astolfo" />
  <br>
  <a href="https://t.me/kumir3com" target="_blank" rel="noopener">
    <img src="https://img.shields.io/badge/Telegram-Join%20Chat-blue?style=for-the-badge&logo=telegram" alt="Telegram Join Chat" />
  </a>
</div>

---

> [!IMPORTANT]
> **Kumir** is an educational programming language originally developed by NIISI "Kurchatovskiy University". This repository is a total **Rust-powered recreation** by Vadim Khristenko (**VAI‑Prog**). If you aren't from the CIS, you might be confused, but stay for the memes and stay for the code! 🦀✨
> [English README.md](EN.README.md)

---

> [!CAUTION]
> **Дисклеймер для серьезных дядь:** Этот проект — независимая разработка. Мы не связаны с НИИСИ РАН юридически, но уважаем корни. Оригиналы тут: [НИИСИ РАН](https://www.niisi.ru/). По всем вопросам (включая «где мой мердж?») пишите в Issues или на [just@vai-prog.ru](mailto:just@vai-prog.ru).

---

## 👋 Привет! Это ядро Kumir3 (и тут уютно)

### 🦀 Кто тут главный?

Меня зовут **Вадим**, но в сети я — `VAI‑Prog`. Можете звать по псевдониму, можете звать кодить. Пишу на `C++`, `Python` и, конечно, `Rust` (потому что *Rewrite it in Rust* — это база). Учусь в 1501-й школе, пью LemonFresh (пока что без белого Monster) и верю, что код должен приносить радость.

### 🐱 Что это за зверь?

`Kumir` — это легендарный алгоритмический язык, на котором выросло не одно поколение школьников. Он учит программировать без боли, на русском языке и без лишнего «синтаксического сахара», который липнет к рукам.

### 🔄 Немного истории (и почему всё переписано)

Раньше КуМир был на `C` и выглядел... ну, как софт из нулевых. Когда я за него взялся, сработал инстинкт: **«Напиши это на Rust!»**.
Сначала это был тяжеловесный монолит (настоящий *багище*), но сейчас мы строим **Kumir3 House** — модульное, быстрое и элегантное ядро, которое мурчит при компиляции.

---

## 📥 Скачать и запустить

Готовые бинарники собираются автоматически через **GitHub Actions** под Windows, macOS и Linux:

* **Релизы (по тегам):** [Releases](https://github.com/VAIPROG/kumir3-core/releases) — стабильные архивы `kumir3-<ос>-<арх>`.
* **Свежие сборки (каждый коммит):** [Actions → Build & Release](https://github.com/VAIPROG/kumir3-core/actions/workflows/build.yml) → артефакты внизу страницы запуска.

В архиве три инструмента:

| Бинарник | Что делает |
| --- | --- |
| `interpreter-cli` | Запуск `.kum`-программ в консоли. |
| `interpreter-tui` | Интерактивный текстовый интерфейс. |
| `kumir3-compiler` | Экспериментальная сборка exe через rustc, генерация Rust и IR. WASM пока недоступен. |

```bash
# Запустить программу
interpreter-cli программа.kum
```

---

[Учебный HTTP API на Кумире](examples/backend/api.kum) · [Подготовка к PROD, проверка API и Docker](docs/PROD.md)

## Готовый комплект компилятора

Если в архиве есть каталог `runtime`, распакуйте его рядом с `kumir3-compiler`. Для сборки программ с таблицами и сетью достаточно Rust 1.100.1 и системного линковщика. Исходники проекта, Cargo и NASM понадобятся только при самостоятельной сборке комплекта. Используйте доверенные архивы. [Установка и проверка](docs/COMPILER_GUIDE.md#установка).

## 🛠 Сборка из исходников

Нужен [Rust](https://rustup.rs/) с rustup. Версия 1.100.1 закреплена в `rust-toolchain.toml`. На Windows для сетевой библиотеки также понадобится [NASM](https://www.nasm.us/).

```bash
git clone -b dev https://github.com/VAIPROG/kumir3-core.git
cd kumir3-core
cargo build --workspace --release --locked            # бинарники в target/release/
cargo test --workspace --locked           # прогнать тесты
```

---

Для проверки сборки запустите `target/release/interpreter-cli examples/test_integration.kum`. В PowerShell используйте `.\target\release\interpreter-cli.exe examples/test_integration.kum`.

[Шесть форм цикла](examples/corpus/1-osnovy/cikly/shest-form.kum) · [Руководство компилятора](docs/COMPILER_GUIDE.md) · [Системные библиотеки и сеть](docs/SYSTEM_LIBRARIES.md) · [Пользовательские библиотеки](docs/USER_LIBRARIES.md) · [Аудит ядра и план](docs/CORE_AUDIT.md)

## ⚡ Быстрый старт

Следующие примеры предназначены для интерпретатора. Для нативной сборки пока начните с первого примера. Запускайте только доверенные программы. Библиотеки допускают доступ к файлам и системным командам.

```kumir
| hello.kum
алг Главный
нач
    вывод "Привет, Kumir 3!"
кон
```

**Кастомные библиотеки** — подключай свой `.kum` или папку-проект с `kumir.toml`:

```kumir
использовать "examples/test_user_library/src/lib.kum"
| или использовать "examples/test_user_library"

алг Главный
нач
    вывод удвоить(21)   | 42
кон
```

**Новые типы** — например, диапазоны (`1..10`, `1..=10`) с перебором:

```kumir
алг Главный
нач
    цел сумма := 0
    нц для к в 1..=5
        сумма := сумма + к
    кц
    вывод сумма          | 15
кон
```

---

## 📐 Стандарты языка (KITE)

Язык развивается по серии документов **KITE** (*Кумир: Инновации, Технологии, Эволюция*) — аналог Python PEP. Открой оглавление: [`arch/kite/index.html`](arch/kite/index.html) (тёмная тема, живой поиск). Там — обзор языка, система типов, окружения, асинхронность, библиотеки, ООП и режим совместимости с КуМир 2.

---

## ✨ Что готовим в Kumir 3 (Наши планы)

Мы не просто делаем интерпретатор, мы строим экосистему:

* **📦 Пакетный менеджер:** Да-да, свой `cargo` для Кумира. Делись либами и уроками в один клик.
* **⚡ Модульность:** Ядро легкое, как Астольфо, и быстрое, как кот в 3 часа ночи.
* **🔌 Плагины:** Пиши на Кумире хоть в VS Code, хоть в Vim (если ты хардкорщик).
* **📖 Документация в стиле BDoc:** Никакой скуки. Гайды, которые реально хочется читать.
* **🍎 Кроссплатформенность:** Windows, macOS, Linux — везде как дома.

### 🎯 Почему это круто?

Мы берем идею «прикладного русского языка» (привет, 1С!), но делаем это **весело, современно и для людей**. Это язык для олимпиад, крутых школьных проектов и первого шага в мир ИТ.

---

## 🎨 Тон и стиль (Vibe Check)

Kumir3 House — это не про скучные лекции. Это про:

* **Мемы и котиков** в комментариях.
* **BDoc стандарт:** Код должен быть красивым.
* **Monster Energy:** Топливо для нашего компилятора.
* **Астольфо:** Наш символ легкости и того, что программирование — это творчество!

---

## 🚀 Наш Roadmap (Путь к звездам)

1. Сравнить вывод, ошибки и коды завершения компилятора и интерпретатора на учебном корпусе.
2. Добавить разрешение имён и проверку типов по KITE 2 и 4.
3. Расширить перебор коллекций и реализовать передачу аргументов по ссылке в Rust-бэкенде.
4. Расширить поддержку библиотек и инструментов разработки.

---

## ⚖️ Лицензия (License)

Проект **Kumir 3 | CoreLibrary** распространяется под эгидой **KUL (Kumir Universal License)**.

Мы ценим свободу и безопасность, поэтому проект лицензирован на ваш выбор (dual-licensed) под управлением:

* **Apache License, Version 2.0** ([LICENSE-APACHE](LICENSE-APACHE) или [http://www.apache.org](http://www.apache.org))
* **MIT license** ([LICENSE-MIT](LICENSE-MIT) или [http://opensource.org](http://opensource.org))

> [!TIP]
> **Простыми словами:** вы можете свободно использовать, изменять и распространять этот код (даже в коммерческих целях), при условии сохранения уведомления об авторстве. И не забудьте про **"Кодекс Дома"** в основном файле лицензии — котики сами себя не погладят! 🐾

---

## 🤝 Присоединяйся к движу!

Если у тебя есть идеи, мемы или ты нашел баг — заходи, мы рады всем!

1. **Читай:** [CONTRIBUTING.md](CONTRIBUTING.md) (как не сломать коту лапки).
2. **Смейся:** [FAQ (ЧаВо)](arch/ru/ЧаВо.md).
3. **Общайся:** Наш уютный **[Telegram-чат](https://t.me/kumir3com)**. Там все апдейты, спойлеры и ламповая атмосфера.

Ставь **звездочку ⭐**, бахай Monster и погнали делать Кумир великим снова!

---

<div align="center">
<small><b>Kumir3 House: Пишем код, мурчим в терминале.</b></small>

<small>Обновлено: 2026-06-18 | Сделано с ❤️ и 🦀</small>
</div>
