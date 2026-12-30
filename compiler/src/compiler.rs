// Copyright (c) 2024-2026 Vadim Khristenko <just@vai-prog.ru>
// Licensed under MIT OR Apache-2.0

//! Main Kumir 3 compiler module.
//!
//! Coordinates the compilation process:
//! 1. Lexical analysis (shared::lexer)
//! 2. Syntax analysis (shared::parser)
//! 3. AST → IR transformation
//! 4. IR optimization
//! 5. Code generation via chosen backend

use std::path::{Path, PathBuf};

use shared::codegen::ir::IrModule;

use shared::parser::parse;
use shared::types::Program;

use crate::ast_to_ir::AstToIr;
use crate::backend::{Backend, RustBackend};
use crate::optimizer::IrOptimizer;

// =============================================================================
//                           COMPILER
// =============================================================================

/// Kumir 3 compiler.
pub struct Compiler {
    base_dir: PathBuf,
    additional_outputs: Vec<PathBuf>,
    dependencies: Vec<PathBuf>,
    /// Debug mode
    pub(crate) debug: bool,

    /// Optimization level (0-3)
    pub(crate) opt_level: u8,

    /// Last compiled IR module
    last_ir: Option<IrModule>,

    /// Last generated Rust code
    last_rust: Option<String>,
}

impl Compiler {
    /// Creates a new compiler.
    pub fn new() -> Self {
        Self {
            additional_outputs: Vec::new(),
            dependencies: Vec::new(),
            debug: false,
            base_dir: ".".into(),
            opt_level: 0,
            last_ir: None,
            last_rust: None,
        }
    }

    /// Resolve source libraries relative to this directory.
    pub fn set_base_dir(&mut self, dir: impl Into<std::path::PathBuf>) {
        self.base_dir = dir.into();
    }

    /// Preflight side outputs before the primary artifact is written.
    pub fn set_additional_outputs(&mut self, paths: Vec<PathBuf>) {
        self.additional_outputs = paths;
    }

    fn check_output(&self, output: &Path) -> Result<(), String> {
        if self.dependencies.is_empty() {
            return Ok(());
        }
        let handle = match same_file::Handle::from_path(output) {
            Ok(handle) => handle,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("Не удалось проверить {}: {e}", output.display())),
        };
        for file in &self.dependencies {
            let input = same_file::Handle::from_path(file)
                .map_err(|e| format!("Не удалось проверить {}: {e}", file.display()))?;
            if input == handle {
                return Err(format!(
                    "Нельзя перезаписать исходный файл {}",
                    file.display()
                ));
            }
        }
        Ok(())
    }

    /// Sets debug mode.
    pub fn set_debug(&mut self, debug: bool) {
        self.debug = debug;
    }

    /// Sets optimization level.
    pub fn set_opt_level(&mut self, level: u8) {
        self.opt_level = level.min(3);
    }

    // =========================================================================
    //                    SYNTAX CHECK
    // =========================================================================

    /// Checks syntax without compilation.
    pub fn check(&self, source: &str) -> Result<(), String> {
        self.parse(source).map(|_| ())
    }

    // =========================================================================
    //                    COMPILATION TO VARIOUS FORMATS
    // =========================================================================

    /// Compiles to native executable.
    pub fn compile_to_exe(&mut self, source: &str, output: &Path) -> Result<(), String> {
        let backend = RustBackend::new().with_debug(self.debug);
        backend.compile_to_exe(self.generate_rust(source, output)?, output)
    }

    fn build_ir(&mut self, source: &str, output: &Path) -> Result<IrModule, String> {
        self.last_ir = None;
        self.last_rust = None;
        let mut program = self.parse(source)?;
        self.dependencies.clear();
        let bindings = crate::modules::link(&mut program, &self.base_dir, &mut self.dependencies)?;
        self.check_output(output)?;
        for path in &self.additional_outputs {
            self.check_output(path)?;
        }
        self.ast_to_ir(&program, bindings)
    }

    fn generate_rust(&mut self, source: &str, output: &Path) -> Result<&str, String> {
        let ir = self.build_ir(source, output)?;
        let optimized = self.optimize_ir(ir)?;
        let code = RustBackend::new().generate(self.last_ir.insert(optimized))?;
        Ok(self.last_rust.insert(code))
    }

    /// Compiles to WebAssembly module.
    pub fn compile_to_wasm(&mut self, source: &str, output: &Path) -> Result<(), String> {
        self.last_ir = Some(self.build_ir(source, output)?);
        // TODO: WASM backend
        Err("WASM backend пока не реализован".to_string())
    }

    /// Compiles to IR (intermediate representation).
    pub fn compile_to_ir(&mut self, source: &str, output: &Path) -> Result<(), String> {
        let ir_module = self.build_ir(source, output)?;
        // Write IR to file
        let ir_text = format!("{:#?}", ir_module);
        std::fs::write(output, ir_text).map_err(|e| format!("Не удалось записать IR: {}", e))?;

        self.last_ir = Some(ir_module);
        Ok(())
    }

    /// Compiles to Rust source code.
    pub fn compile_to_rust(&mut self, source: &str, output: &Path) -> Result<(), String> {
        std::fs::write(output, self.generate_rust(source, output)?)
            .map_err(|e| format!("Не удалось записать Rust код: {e}"))
    }

    // =========================================================================
    //                    ВСПОМОГАТЕЛЬНЫЕ МЕТОДЫ
    // =========================================================================

    /// Парсит исходный код в AST.
    fn parse(&self, source: &str) -> Result<Program, String> {
        if self.debug {
            eprintln!("[DEBUG] Парсинг исходного кода...");
        }

        let program = parse(source).map_err(|e| format!("Ошибка парсера: {:?}", e))?;

        if self.debug {
            eprintln!("[DEBUG] Алгоритмов: {}", program.algorithms.len());
            eprintln!("[DEBUG] Классов: {}", program.classes.len());
        }

        Ok(program)
    }

    /// Преобразует AST в IR.
    fn ast_to_ir(
        &self,
        program: &Program,
        bindings: std::collections::HashMap<String, String>,
    ) -> Result<IrModule, String> {
        if self.debug {
            eprintln!("[DEBUG] Преобразование AST → IR...");
        }

        let mut converter = AstToIr::new();
        let ir_module = converter.convert_linked(program, bindings)?;

        if self.debug {
            eprintln!("[DEBUG] IR функций: {}", ir_module.functions.len());
        }

        Ok(ir_module)
    }

    /// Оптимизирует IR модуль.
    fn optimize_ir(&self, module: IrModule) -> Result<IrModule, String> {
        if self.opt_level == 0 {
            return Ok(module);
        }

        if self.debug {
            eprintln!("[DEBUG] Оптимизация IR (уровень {})...", self.opt_level);
        }

        let optimizer = IrOptimizer::new(self.opt_level).with_debug(self.debug);
        let optimized = optimizer.optimize(module);

        Ok(optimized)
    }

    /// Сохраняет IR в файл.
    pub fn emit_ir(&self, path: &Path) -> Result<(), String> {
        self.check_output(path)?;
        let ir = self.last_ir.as_ref().ok_or("IR не был сгенерирован")?;

        let ir_text = format!("{:#?}", ir);
        std::fs::write(path, ir_text).map_err(|e| format!("Не удалось записать IR: {}", e))?;

        Ok(())
    }

    /// Сохраняет Rust код в файл.
    pub fn emit_rust(&self, path: &Path) -> Result<(), String> {
        self.check_output(path)?;
        let rust = self
            .last_rust
            .as_ref()
            .ok_or("Rust код не был сгенерирован")?;

        std::fs::write(path, rust).map_err(|e| format!("Не удалось записать Rust код: {}", e))?;

        Ok(())
    }
}

impl Default for Compiler {
    fn default() -> Self {
        Self::new()
    }
}
