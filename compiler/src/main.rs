// Copyright (c) 2024-2026 Vadim Khristenko <just@vai-prog.ru>
// Licensed under MIT OR Apache-2.0

//! Kumir 3 compiler.
//!
//! Compiles Kumir programs to various targets:
//! - Native executables (via Rust backend)
//! - WebAssembly modules
//! - Interpretable IR (for debugging)

use std::path::{Path, PathBuf};
use std::process;

use clap::{Parser, Subcommand, ValueEnum};

use kumir3_compiler::Compiler;

// =============================================================================
//                           CLI ARGUMENTS
// =============================================================================

#[derive(Parser)]
#[command(
    name = "kumir3-compiler",
    subcommand_negates_reqs = true,
    args_conflicts_with_subcommands = true
)]
#[command(about = "Компилятор языка Кумир 3", long_about = None)]
#[command(version)]
struct Cli {
    /// Входной файл .kum
    #[arg(value_name = "FILE")]
    input: Option<PathBuf>,

    /// Выходной файл
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,

    /// Тип выходного файла
    #[arg(short = 't', long, value_enum, default_value = "exe")]
    target: Target,

    /// Уровень оптимизации (0-3)
    #[arg(short = 'O', long, default_value = "0")]
    opt_level: u8,

    /// Режим отладки (добавляет отладочную информацию)
    #[arg(short, long)]
    debug: bool,

    /// Вывести IR (промежуточное представление)
    #[arg(long)]
    emit_ir: bool,

    /// Вывести сгенерированный Rust код
    #[arg(long)]
    emit_rust: bool,

    /// Только проверить синтаксис, не компилировать
    #[arg(long)]
    check: bool,

    /// Подкоманды
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Собрать проект из kumir.toml
    Build {
        /// Путь к директории проекта
        #[arg(default_value = ".")]
        path: PathBuf,

        /// Release сборка (с оптимизациями)
        #[arg(short, long)]
        release: bool,
    },

    /// Запустить программу после компиляции
    #[command(visible_alias = "запуск")]
    Run {
        #[arg(short='O',default_value_t=0,value_parser=clap::value_parser!(u8).range(0..=3))]
        level: u8,
        #[arg(long)]
        time: bool,
        /// Входной файл .kum
        file: PathBuf,

        /// Аргументы для программы
        #[arg(trailing_var_arg = true)]
        args: Vec<String>,
    },

    /// Показать информацию о компиляторе
    Info,
}

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
enum Target {
    /// Нативный исполняемый файл
    Exe,
    /// WebAssembly модуль
    Wasm,
    /// IR (промежуточное представление)
    Ir,
    /// Rust исходный код
    Rust,
}

// =============================================================================
//                           MAIN
// =============================================================================

fn main() {
    let cli = Cli::parse();

    // Handle subcommands
    if let Some(command) = cli.command {
        match command {
            Commands::Build { path, release } => {
                if let Err(e) = build_project(&path, release) {
                    eprintln!("Ошибка сборки: {}", e);
                    process::exit(1);
                }
            }
            Commands::Run {
                file,
                args,
                level,
                time,
            } => match run_program(&file, &args, level, time) {
                Ok(code) => process::exit(code),
                Err(e) => {
                    eprintln!("Ошибка выполнения: {}", e);
                    process::exit(1);
                }
            },
            Commands::Info => {
                print_info();
            }
        }
        return;
    }

    // Main compilation
    if let Err(e) = compile(&cli) {
        eprintln!("Ошибка компиляции: {}", e);
        process::exit(1);
    }
}

// =============================================================================
//                           FUNCTIONS
// =============================================================================

fn compile(cli: &Cli) -> Result<(), String> {
    let input = cli.input.as_ref().ok_or("Не указан файл .kum")?;
    let mut compiler = Compiler::new();
    compiler.set_base_dir(input.parent().unwrap_or(Path::new(".")));
    compiler.set_debug(cli.debug);
    compiler.set_opt_level(cli.opt_level);

    // Read source file
    let source = std::fs::read_to_string(input)
        .map_err(|e| format!("Не удалось прочитать файл '{}': {}", input.display(), e))?;

    // Syntax check only
    if cli.check {
        compiler.check(&source)?;
        println!("✓ Синтаксис корректен");
        return Ok(());
    }

    // Determine output file
    let output = cli.output.clone().unwrap_or_else(|| {
        let mut out = input.clone();
        out.set_extension(match cli.target {
            Target::Exe => {
                if cfg!(windows) {
                    "exe"
                } else {
                    ""
                }
            }
            Target::Wasm => "wasm",
            Target::Ir => "ir",
            Target::Rust => "rs",
        });
        out
    });

    let mut dependencies = None;
    // Проверяем и побочные файлы до первой записи, включая ссылки на исходник.
    for path in [
        Some(output.clone()),
        cli.emit_ir.then(|| output.with_extension("ir")),
        cli.emit_rust.then(|| output.with_extension("rs")),
    ]
    .into_iter()
    .flatten()
    {
        match same_file::is_same_file(input, &path) {
            Ok(true) => {
                return Err(format!(
                    "Нельзя перезаписать исходный файл {}",
                    path.display()
                ));
            }
            Ok(false) => {
                // Only existing outputs can alias a module or its manifest.
                if dependencies.is_none() {
                    let base = input.parent().unwrap_or(Path::new("."));
                    let mut files = Vec::new();
                    let mut roots = Vec::new();
                    for stmt in shared::parser::parse(&source)
                        .map_err(|e| e.to_string())?
                        .imports
                    {
                        if let shared::types::Stmt::Import { path: name, .. } = stmt
                            && let Some(file) = shared::module_path::resolve(base, &name)?
                        {
                            roots.push(file);
                            let manifest = base.join(name).join("kumir.toml");
                            if manifest.is_file() {
                                files.push(manifest);
                            }
                        }
                    }
                    let graph =
                        shared::module_path::graph(roots, shared::module_path::parse_module)?;
                    files.extend(graph.manifests);
                    files.extend(graph.modules.into_iter().map(|(path, _)| path));
                    dependencies = Some(files);
                }
                for file in dependencies.iter().flatten() {
                    if same_file::is_same_file(file, &path).map_err(|e| e.to_string())? {
                        return Err(format!(
                            "Нельзя перезаписать исходный файл {}",
                            file.display()
                        ));
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Не удалось проверить {}: {e}", path.display())),
        }
    }

    // Compile
    println!("Компиляция {} → {}", input.display(), output.display());

    match cli.target {
        Target::Exe => {
            compiler.compile_to_exe(&source, &output)?;
        }
        Target::Wasm => {
            compiler.compile_to_wasm(&source, &output)?;
        }
        Target::Ir => {
            compiler.compile_to_ir(&source, &output)?;
        }
        Target::Rust => {
            compiler.compile_to_rust(&source, &output)?;
        }
    }

    // Emit additional outputs
    if cli.emit_ir {
        let ir_path = output.with_extension("ir");
        compiler.emit_ir(&ir_path)?;
        println!("IR сохранён в {}", ir_path.display());
    }

    if cli.emit_rust {
        let rust_path = output.with_extension("rs");
        compiler.emit_rust(&rust_path)?;
        println!("Rust код сохранён в {}", rust_path.display());
    }

    println!("✓ Компиляция завершена");
    Ok(())
}

fn build_project(path: &Path, release: bool) -> Result<(), String> {
    println!("Сборка проекта в {}", path.display());
    if release {
        println!("Режим: Release (с оптимизациями)");
    } else {
        println!("Режим: Debug");
    }
    // TODO: implement project build
    Err("Сборка проектов пока не реализована".to_string())
}

fn run_program(file: &Path, args: &[String], level: u8, time: bool) -> Result<i32, String> {
    let source = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let exe = dir
        .path()
        .join(format!("program{}", std::env::consts::EXE_SUFFIX));
    let mut compiler = Compiler::new();
    compiler.set_base_dir(file.parent().unwrap_or(Path::new(".")));
    compiler.set_opt_level(level);
    let start = std::time::Instant::now();
    compiler.compile_to_exe(&source, &exe)?;
    let built = start.elapsed();
    let start = std::time::Instant::now();
    let status = process::Command::new(&exe)
        .args(args)
        .status()
        .map_err(|e| e.to_string())?;
    if time {
        eprintln!("Сборка {built:.2?} · выполнение {:.2?}", start.elapsed());
    }
    Ok(status.code().unwrap_or(1))
}

fn print_info() {
    println!("Компилятор Kumir 3");
    println!("Версия: {}", env!("CARGO_PKG_VERSION"));
    println!("Автор: Vadim Khristenko <just@vai-prog.ru>");
    println!();
    println!("Поддерживаемые цели компиляции:");
    println!("  - exe:  Нативный исполняемый файл");
    println!("  - wasm: WebAssembly модуль");
    println!("  - ir:   Промежуточное представление");
    println!("  - rust: Rust исходный код");
    println!();
    println!("Используемые компоненты:");
    println!("  - Лексер:  shared::lexer");
    println!("  - Парсер:  shared::parser");
    println!("  - IR:      shared::codegen::ir");
}
