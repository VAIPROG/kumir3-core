<h1 align="center"><img width="100%" src=".github/assets/kumir3-banner.webp" alt="KUMIR 3 — VAIPROG"></h1>

<div align="center">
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
> **Kumir** is an educational programming language originally developed by NIISI "Kurchatovskiy University". This repository is a total **Rust-powered recreation** by Vadim Khristenko (**VAI‑Prog**). If you aren't from the CIS (Commonwealth of Independent States), you might be a bit confused by the Russian keywords, but stay for the memes and the high-performance Rust code! 🦀✨
> [Русский README.md](README.md)

---

> [!CAUTION]
> **Disclaimer for the Serious Folks:** This project is an independent recreation. We are not legally affiliated with NIISI RAS, though we deeply respect our roots. Original materials can be found here: [NIISI RAS](https://www.niisi.ru/). For any legal inquiries, rights requests, or "where is my merge?" questions, please open an Issue or contact the author at [just@vai-prog.ru](mailto:just@vai-prog.ru).

---

## 👋 Hey there! This is the Kumir3 Core (and it's cozy here)

### 🦀 Who's in charge?

My name is **Vadim**, known online as `VAI‑Prog`. You can call me by my handle or just call me to code. I work with `C++`, `Python`, and of course, `Rust` (because *Rewrite it in Rust* is a lifestyle). I'm a student at School 1501, drinking LemonFresh (working my way up to white Monster), and I firmly believe that code should spark joy.

### 🐱 What is this beast?

`Kumir` is a legendary algorithmic language that raised generations of students in Russia. It teaches programming without the pain, using native Russian keywords and stripping away the "syntactic sugar" that usually confuses beginners.

### 🔄 A bit of history (and why it's all rewritten)

The original Kumir was written in `C` and looked... well, like software from the early 2000s. When I took over, my developer instincts kicked in: **"Let's rewrite this in Rust!"**.
It started as a heavy monolith (a total *bug-fest*), but now we are building **Kumir3 House**—a modular, lightning-fast, and elegant core that literally purrs when you compile.

---

[Example HTTP service](examples/backend/api.kum) · [Local API checks and Docker instructions in Russian](docs/PROD.md)

## Build and run

Install rustup and a native linker. Rust 1.100.1 is pinned in `rust-toolchain.toml`. Windows builds may also need NASM.

```bash
git clone -b dev https://github.com/VAIPROG/kumir3-core.git
cd kumir3-core
cargo build --release --workspace --locked
cargo test --workspace --locked
target/release/interpreter-cli examples/test_integration.kum
```

Run trusted code only. Libraries can access files and invoke shell commands. The interpreter supports the example above. The experimental compiler can emit IR, Rust and simple native programs via rustc. Nested conditionals and scalar calls work. [System libraries](docs/SYSTEM_LIBRARIES.md) include TCP, UDP and HTTP. For archives with a bundled `runtime`, keep that directory beside the compiler. Building native programs requires the matching Rust 1.100.1 toolchain and a linker. Without the bundle, library calls require Cargo and a trusted local core checkout. All six [loop forms](examples/corpus/1-osnovy/cikly/shest-form.kum) work with scalar counters, strings and explicit integer ranges. WASM and project builds are pending.

[Compiler guide](docs/COMPILER_GUIDE.md) · [Libraries](docs/USER_LIBRARIES.md) · [KITE registry](arch/kite/README.md) · [Core audit](docs/CORE_AUDIT.md) (Russian)

## ✨ What's Cooking in Kumir 3 (The Roadmap)

We aren't just making an interpreter; we are building an entire ecosystem:

* **📦 Package Manager:** Yes, a dedicated `cargo` for Kumir. Share libraries and educational sets in one click.
* **⚡ Modularity:** A core as light as Astolfo and as fast as a cat at 3 AM.
* **🔌 Plugins:** Code in Kumir via VS Code, Vim, or whatever your heart desires.
* **📖 BDoc Documentation:** No more boring manuals. Guides you actually *want* to read.
* **🍎 Cross-platform:** Windows, macOS, Linux—it feels at home everywhere.

### 🎯 Why does this matter?

We are taking the idea of a "localized algorithmic language" and making it **fun, modern, and human-centric**. It’s a language for competitions, cool student projects, and that first step into the IT world.

---

## 🎨 Tone & Style (Vibe Check)

Kumir3 House is not about boring lectures. It's about:

* **Memes and cats** in the comments.
* **BDoc Standard:** Code must be beautiful.
* **Monster Energy:** Fuel for our compiler.
* **Astolfo:** Our symbol of lightness and the fact that programming is a creative art!

---

## 🚀 Our Roadmap

1. Compare native output, diagnostics and exit status against the interpreter.
2. Resolve names and type expressions using KITE 2 and 4.
3. Extend collection iteration and implement reference parameters in the Rust backend.
4. Extend libraries and developer tools.

---

## ⚖️ License

The **Kumir 3 | CoreLibrary** project is distributed under the **KUL (Kumir Universal License)** umbrella.

We value both freedom and legal security. Therefore, the project is **dual-licensed** under your choice of:

* **Apache License, Version 2.0** ([LICENSE-APACHE](LICENSE-APACHE) or [http://www.apache.org](http://www.apache.org)) — **(Primary)**
* **MIT license** ([LICENSE-MIT](LICENSE-MIT) or [http://opensource.org](http://opensource.org))

> [!TIP]
> **In plain English:** You are free to use, modify, and distribute this code (even for commercial purposes), provided that you keep the original copyright notice. Don't forget to check out the **"House Code"** in our main license manifest — those cats won't pet themselves! 🐾

---

## 🤝 Join the Movement!

If you have ideas, memes, or found a bug—step inside, everyone is welcome!

1. **Read:** [CONTRIBUTING.md](EN.CONTRIBUTING.md) (Don't break the cat's paws).
2. **Laugh:** [FAQ](arch/en/FAQ.md).
3. **Chat:** Join our cozy **[Telegram Chat](https://t.me/kumir3com)**. That’s where the updates, spoilers, and chill vibes are.

Give us a **Star ⭐**, crack open a Monster, and let's make Kumir great again!

---

<div align="center">
<small><b>Kumir3 House: Writing code, purring in the terminal.</b></small>

<small>Updated: 2026-01-31 | Made with ❤️ and 🦀</small>
</div>
