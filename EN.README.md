<p align="center">
  <img src=".github/assets/astolfo-prod.webp" width="100%" alt="Kumir 3 at PROD 26/27. Astolfo waves above the city at night.">
</p>

<h1 align="center">Kumir 3</h1>

<p align="center">
  <a href="https://rust-lang.org/"><img src="https://img.shields.io/badge/Made_with-Rust-ffac91?style=for-the-badge&amp;logo=rust&amp;logoColor=white" alt="Made with Rust"></a>
  <a href=".github/assets/astolfo-house.webp"><img src="https://img.shields.io/badge/Mascot-Astolfo-ffadd7?style=for-the-badge" alt="Mascot Astolfo"></a>
  <a href="https://www.monsterenergy.com/"><img src="https://img.shields.io/badge/Powered_by-Monster_Energy-b8edaa?style=for-the-badge" alt="Powered by Monster Energy"></a>
  <a href="https://t.me/kumir3com"><img src="https://img.shields.io/badge/Telegram-Join_chat-87cefa?style=for-the-badge&amp;logo=telegram&amp;logoColor=white" alt="Telegram"></a>
  <br>
  <a href="https://github.com/VAIPROG/kumir3-core/actions/workflows/build.yml?query=branch%3Adev"><img src="https://github.com/VAIPROG/kumir3-core/actions/workflows/build.yml/badge.svg?branch=dev" alt="CI · dev"></a>
  <a href="https://github.com/VAIPROG/kumir3-core/actions/workflows/pages.yml?query=branch%3Adev"><img src="https://github.com/VAIPROG/kumir3-core/actions/workflows/pages.yml/badge.svg?branch=dev" alt="KITE · dev"></a>
  <a href="https://github.com/VAIPROG/kumir3-core/releases"><img src="https://img.shields.io/github/v/release/VAIPROG/kumir3-core?include_prereleases&amp;color=cb87ff" alt="Latest release"></a>
</p>

<p align="center"><strong>Write algorithms in Russian. Run them with an interpreter or compile a native executable.</strong></p>

<p align="center">
  <a href="https://github.com/VAIPROG/kumir3-core/releases">Downloads</a> ·
  <a href="https://vai-rice.space/kumir3-core/">KITE</a> ·
  <a href="examples/corpus">Practice problems</a> ·
  <a href="https://t.me/kumir3com">Telegram</a> ·
  <a href="README.md">Русский</a>
</p>

## <img src=".github/assets/emoji/rush.png" width="42" alt=""> One contest. One very pink language.

Imagine a judge asking what you used for your backend. You share your screen and the first line reads `алг главный`.

We want Kumir 3 to be the breakout language of the [International PROD Olympiad for School Students](https://prodcontest.com/eng) in 2026/27. Winning the language arena started as a running joke. We could use your help making it an awkwardly accurate prediction.

Try Kumir for **one contest**, even if you switch back afterwards. Start with a practice problem or add a route to [our sample API](examples/backend/api.kum). If you reach for another language halfway through, tell us which line made you switch.

> Check the rules for your round before submitting. Keep contest problems and solutions private. Share a small example you made up yourself when reporting bugs.

## <img src=".github/assets/emoji/wink.png" width="42" alt=""> Read your first program

Both engines support library aliases. After `использовать сеть как веб`, try `веб.json_int("42", "", 0)`. Type `веб.` in the editor to list the library’s functions.

The [VS Code and VSCodium extension](editors/vscode/README.md) provides syntax highlighting, completion, signature help for builtins and imported libraries, and go-to-definition for `.kum` files. It includes a standalone LSP server.

Save this as `route.kum` in UTF-8. The program splits a path on the slash and checks whether one of the parts is exactly `api`.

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

| Russian | Meaning |
| --- | --- |
| `алг главный` | Main algorithm, the entry point |
| `нач` and `кон` | Begin and end |
| `лит` and `таб лит` | String and table of strings |
| `вывод` | Print a value |
| `первая()`, `последняя()`, `содержит()` | First, last and contains |
| `да` | True |

Try inserting `вывод части.перевернуть().соединить("/")` before `кон`. You get `api/Кумир`. The original table still starts with `Кумир`.

One detail worth remembering when solving problems is that `части.индекс("api")` returns 2. Search counts from one and returns zero for a missing item. Subscripts start at zero, so the matching string lives at `части[1]`.

### Filter and fold

```kumir
пусть scores := массив(3, 1, 4, 2)
вывод filter(scores, x => x > 2)
вывод fold(scores, 0, (total, x) => total + x)
```

A [named algorithm](examples/named_functions.kum) can initialize a local variable directly. With `пусть f := удвоить`, the signature comes from the algorithm declaration. Call `f(5)` or pass `f` to `map`.

A [local function array](examples/function_tables.kum) holds closures with matching signatures. Select an entry with `пусть f := операции[i]` and call `f(10)`, or pass it directly to `map([1, 2], операции[0])`. Indices start at zero.

Use `таб (цел) -> цел` for a [parameter or result](examples/function_table_params.kum) holding an array of integer-to-integer functions. The algorithm receives a copy. Return the updated array to keep a replacement.

[Function values](examples/function_values.kum) can cross algorithm boundaries in both engines. The experimental signature `(цел) -> цел` describes a function that takes one integer and returns an integer. This factory remembers its offset and prints `[4, 5]` when used with `map`.

```kumir
алг сдвиг(цел n): (цел) -> цел
нач
    знач := x => x + n
кон

алг главный
нач
    пусть плюс_три := сдвиг(3)
    вывод map([1, 2], плюс_три)
кон
```

[Local closures](examples/local_closures.kum) capture by value in both engines. After `пусть f := x => x + a`, changing `a` leaves the result of `f(5)` unchanged. Pass `f` to `map` or another local lambda.

Both engines print `[3, 4]` and `10`. The [full example](examples/set/collections.kum) also covers stable sorting, search and named callbacks. Use `stderr.вывод "Scores: ", scores` to keep diagnostics out of the judged output.

## <img src=".github/assets/emoji/stars.png" width="42" alt=""> Run or compile

Try [computed properties](examples/properties.kum), [operator overloading](examples/operators.kum) and [generic classes](examples/generic_pair.kum) in Beta 1. Extract the full archive into a new directory to keep the compiler and its `runtime` together.

Create a library with `kumir3-pkg new math` or an application with `kumir3-pkg new demo --bin`. Run `cd demo`, then `kumir3-pkg add math ../math` and `kumir3-pkg lock`.

Download [Beta 1](https://github.com/VAIPROG/kumir3-core/releases/tag/v0.2.0-beta.1) and the matching `.sha256` file. Run the command for your platform from the download directory.

| Platform | Verify the archive |
| --- | --- |
| Linux x86-64 | `sha256sum -c kumir3-linux-x86_64.tar.gz.sha256` |
| macOS ARM64 | `shasum -a 256 -c kumir3-macos-arm64.tar.gz.sha256` |
| Windows x86-64 (PowerShell) | `Get-FileHash .\kumir3-windows-x86_64.zip -Algorithm SHA256` |

In PowerShell compare the `Hash` field with the first word of the checksum file, ignoring case. Download the archive again if the values differ. Extract the complete archive and put `route.kum` alongside the executables. The interpreter runs without Rust.

```sh
./kumir3-interpreter route.kum
```

On Windows use `.\kumir3-interpreter.exe route.kum` in PowerShell. For an interactive terminal interface, start `kumir3-tui`.

Alpha 7 used `interpreter-cli` and `interpreter-tui`. Update scripts to use `kumir3-interpreter` and `kumir3-tui` respectively. Keep both beside `kumir3-compiler`.

Start `./kumir3-interpreter repl` or `./kumir3-tui`. Enter `вывод 6 * 7`, then `.save answer.kum`. To select an existing file without executing it, use `.open answer.kum`. Press **F4** to check syntax, **F5** to interpret, **F6** to compile, **F7** to compile and run, or **F8** for session statistics. Set optimization with `.opt 2`.

For a one-off native run use `./kumir3-compiler run --time answer.kum` or `./kumir3-interpreter native --time answer.kum`. Build and execution times go to stderr. The temporary executable is removed after the program exits.

To produce a standalone executable, keep the bundled `runtime` directory beside the compiler. Install a system linker and the Rust version listed in `runtime/toolchain.txt`. For a kit built with 1.100.1, run

```sh
rustup toolchain install 1.100.1 --profile minimal
rustup run 1.100.1 ./kumir3-compiler route.kum -O 3 -o route
./route
```

Only run trusted programs. Kumir code can modify files, open network connections and run system commands.

## <img src=".github/assets/emoji/ferris.png" width="42" alt=""> Build from source

<p align="center">
  <a href="https://github.com/stvlynn/spines"><img src=".github/assets/stack.svg" width="320" alt="Rust · Docker · GitHub"></a>
</p>

```sh
git clone -b dev https://github.com/VAIPROG/kumir3-core.git
cd kumir3-core
cargo build --workspace --release --locked
target/release/kumir3-interpreter examples/test_integration.kum
```

### Numbers for contest problems

Use `нат_8` for a colour channel, `нат_16` for a port and `цел_128` for large signed totals. The [numeric limits example](examples/set/widths.kum) runs in both modes. Experimental `вещ_128` converts integers directly to binary128. Decimal literals still start as binary64.

## <img src=".github/assets/emoji/exia.png" width="42" alt=""> Try the backend

The [practice tracker](examples/backend) saves your checklist between runs. Start it from the repository root and open <http://127.0.0.1:8080/>. Tick a box, save, restart the server and check that the box is still ticked.

```sh
target/release/kumir3-interpreter examples/backend/api.kum
```

From a second terminal, check the health endpoint and send a message.

```sh
curl http://127.0.0.1:8080/health
curl -H 'Content-Type: application/json' -d '{"message":"Hello, Astolfo!"}' http://127.0.0.1:8080/echo
```

Expect `{"ok":true}` from the first request. The network worker serves this public response directly. Use `POST /echo` to check the Kumir handler. Never register private data with `http_static`, which bypasses application authorization. Keep the demo on loopback. The demo reads up to 128 requests concurrently and runs Kumir handlers one at a time. It has no inbound TLS. See the [API checks](tools/check_api.py) and [Docker guide](docs/PROD.md).

### Tasks on the dev branch

Try the experimental [HTTP routes](examples/backend/routes.kum) with `@get("/hello/{имя}")`. Run the example and open `http://127.0.0.1:8080/hello/Astolfo`. Handlers can bind local strings and use nested conditions. Each branch must return a string. Try `curl --data '  Astolfo  ' http://127.0.0.1:8080/greet/Paris` for `Hello, Astolfo (Paris)`. The [channel example](examples/tasks/channels.kum) covers cancellation, polling and bounded integer queues.

Use `алг асинх главный` to opt in. The [FIFO example](examples/tasks/queue.kum) captures arguments at launch and waits for the second task first. The [parallel example](examples/tasks/parallel.kum) splits a sum between isolated integer algorithms. Set `KUMIR_WORKERS=2` before starting either the interpreter or the compiled binary.

Try `curl -i 'http://127.0.0.1:8080/users?city=New+York' -H 'Content-Type: application/json' -H 'X-Request-Id: prod-7' -d '{"user":{"name":"Astolfo"}}'`. The example returns JSON with status 201 and echoes the request ID. Blank names return 422 and malformed JSON returns 400. See `POST /envelope` for nested JSON values.

The route server reuses HTTP/1.1 connections for up to 100 requests. Try `curl -i -b 'theme=dark' http://127.0.0.1:8080/theme`. PUT sets a Secure, HttpOnly cookie and DELETE expires it. Use HTTPS for browser clients.

To allow a frontend at `http://localhost:5173` and serve [OpenAPI 3.1](http://127.0.0.1:8080/openapi.json), restart the server with these environment variables. Native binaries use the same settings. Both features are off by default.

```sh
KUMIR_CORS_ORIGINS=http://localhost:5173 KUMIR_OPENAPI=1 target/debug/kumir3-interpreter examples/backend/routes.kum
```

Use `@patch` for partial updates and `@delete` for deletion. Run `curl -i -X OPTIONS http://127.0.0.1:8080/notes/7` to list supported methods. The example returns text without persisting changes.

Both modes are experimental. Blocking I/O and waiting for a worker pause the cooperative queue. [Examples and limits](examples/tasks/README.md).

## <img src=".github/assets/emoji/kite.png" width="42" alt=""> Read the language proposals

[KITE](https://vai-rice.space/kumir3-core/) documents the language in Russian. Start with the [standard library](https://vai-rice.space/kumir3-core/KITE-0016-stdlib.html#builtins-other). APPROVED means the project has accepted the design. Check individual features against your build before relying on them.

To browse locally with Bun and Python, run

```sh
bun tools/kite-site.ts
python3 -m http.server 7000 --bind 127.0.0.1 --directory target/kite-site
```

## <img src=".github/assets/emoji/duck.png" width="42" alt=""> Send a small reproducer

Pick an example from the [corpus](examples/corpus). Run it both ways and compare the output. A five-line program that prints different answers is a great [issue](https://github.com/VAIPROG/kumir3-core/issues). Include the command, OS, build version and expected result.

Before opening a pull request, run

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test -p kumir3-interpreter --test corpus --locked -- --nocapture
```

<p align="center">
  <img src=".github/assets/astolfo-house.webp" width="100%" alt="Kumir House. Astolfo at a laptop in a late-night studio.">
</p>

## <img src=".github/assets/emoji/monster.png" width="42" alt=""> Why all the pink?

Vadim Khristenko (VAIPROG) started this independent Rust implementation of the educational language Kumir as a joke. Somewhere between the first working interpreter and a web server written in Kumir, it got way too far to quit.

Then someone said “only femboys use Rust.” That was too good a meme to leave alone. Astolfo joined the team, the README turned pink and now we have a mascot for compiler bugs. The white Monster is optional.

[Join us on Telegram](https://t.me/kumir3com). Bring one problem you want to solve in Kumir.
