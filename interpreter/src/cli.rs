//! Command-line interface for the Kumir 3 interpreter.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

// =============================================================================
//                          CLI ARGUMENTS
// =============================================================================

#[derive(Parser)]
#[command(
    name = env!("CARGO_BIN_NAME"),
    author = "Vadim Khristenko <just@vai-prog.ru>",
    version = env!("CARGO_PKG_VERSION"),
    about = "Kumir 3 Interpreter - Интерпретатор языка Кумир",
    long_about = None,
    styles = get_styles(),
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    /// .kum program file to execute.
    #[arg(value_name = "ФАЙЛ")]
    pub file: Option<PathBuf>,

    /// Enable debug mode.
    #[arg(short, long)]
    pub debug: bool,

    /// Strict mode: undeclared variable assignment is an error.
    #[arg(long, visible_alias = "строгий")]
    pub strict: bool,

    /// Measure execution time.
    #[arg(short, long)]
    pub time: bool,

    /// [KITE 18] Print the runtime error kind as a machine-readable string
    /// `[вид ошибки] <Kind>` to stderr. Serves the test corpus runner and is hidden
    /// from the student-facing help.
    #[arg(long, hide = true)]
    pub error_kind: bool,

    /// Arguments for the program.
    #[arg(last = true)]
    pub args: Vec<String>,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Запустить файл .kum
    #[command(name = "run", visible_alias = "запуск")]
    Run {
        file: PathBuf,
        #[arg(short, long)]
        debug: bool,
        #[arg(short, long)]
        time: bool,
    },

    /// Собрать во временной папке и запустить
    #[command(name = "native", visible_alias = "нативно")]
    Native {
        file: PathBuf,
        #[arg(short='O',default_value_t=0,value_parser=clap::value_parser!(u8).range(0..=3))]
        level: u8,
        #[arg(long)]
        time: bool,
        #[arg(last = true)]
        args: Vec<std::ffi::OsString>,
    },
    /// Интерактивный режим (REPL)
    #[command(name = "repl", visible_alias = "консоль")]
    Repl {
        #[arg(short, long)]
        debug: bool,
    },

    /// Собрать нативную программу через kumir3-compiler
    #[command(name = "compile", visible_alias = "собрать")]
    Compile {
        file: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(short='O',default_value_t=0,value_parser=clap::value_parser!(u8).range(0..=3))]
        level: u8,
    },

    /// Проверить синтаксис файла
    #[command(name = "check", visible_alias = "проверка")]
    Check { file: PathBuf },

    /// Показать AST программы
    #[command(name = "ast", visible_alias = "дерево")]
    Ast { file: PathBuf },

    /// Информация о версии
    #[command(name = "info", visible_alias = "инфо")]
    Info,
}

fn get_styles() -> clap::builder::Styles {
    clap::builder::Styles::styled()
        .header(clap::builder::styling::AnsiColor::Cyan.on_default().bold())
        .usage(clap::builder::styling::AnsiColor::Cyan.on_default().bold())
        .literal(clap::builder::styling::AnsiColor::Green.on_default())
        .placeholder(clap::builder::styling::AnsiColor::Yellow.on_default())
}

impl Cli {
    pub fn file(&self) -> &PathBuf {
        self.file.as_ref().unwrap_or_else(|| {
            eprintln!("не указан файл");
            std::process::exit(1);
        })
    }
}

pub fn sibling(name: &str) -> std::io::Result<std::process::Command> {
    let path =
        std::env::current_exe()?.with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if !path.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!(
                "Не найден {}. Установите инструменты из одного архива.",
                path.display()
            ),
        ));
    }
    Ok(std::process::Command::new(path))
}
pub fn forward(name: &str, args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>) -> ! {
    match sibling(name).and_then(|mut cmd| cmd.args(args).status()) {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(e) => {
            eprintln!("{name}: {e}");
            std::process::exit(1)
        }
    }
}
pub fn compile(file: PathBuf, output: Option<PathBuf>, level: u8) -> ! {
    let mut args = vec![file.into_os_string(), "-O".into(), level.to_string().into()];
    if let Some(out) = output {
        args.extend(["-o".into(), out.into_os_string()]);
    }
    forward("kumir3-compiler", args)
}

pub fn native(file: PathBuf, level: u8, time: bool, args: Vec<std::ffi::OsString>) -> ! {
    let mut argv = vec!["run".into(), "-O".into(), level.to_string().into()];
    if time {
        argv.push("--time".into())
    }
    argv.extend([file.into_os_string(), "--".into()]);
    argv.extend(args);
    forward("kumir3-compiler", argv)
}
