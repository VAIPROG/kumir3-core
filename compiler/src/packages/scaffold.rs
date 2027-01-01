use std::{fs, io, path::Path};

fn validate(name: &str) -> Result<(), String> {
    if !name.starts_with(char::is_alphanumeric)
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err(
            "Начните имя с буквы или цифры. Допустимы буквы, цифры, дефис и подчёркивание".into(),
        );
    }
    Ok(())
}

pub(super) fn existing(name: &str, bin: bool, file: &str) -> Result<(), String> {
    validate(name)?;
    let path = Path::new(file);
    if !file.ends_with(".kum")
        || file.contains(['\\', ':'])
        || file.chars().any(char::is_control)
        || file.split('/').any(|part| matches!(part, "" | "." | ".."))
        || !path.is_file()
        || !path
            .canonicalize()
            .map_err(|e| e.to_string())?
            .starts_with(Path::new(".").canonicalize().map_err(|e| e.to_string())?)
    {
        return Err("Укажите существующий .kum файл внутри проекта".into());
    }
    let mut doc = toml_edit::DocumentMut::new();
    let mut package = toml_edit::Table::new();
    package["name"] = toml_edit::value(name);
    package["version"] = toml_edit::value("0.1.0");
    package["main"] = toml_edit::value(file);
    if !bin {
        package["type"] = toml_edit::value("library");
    }
    doc["package"] = toml_edit::Item::Table(package);
    doc["dependencies"] = toml_edit::Item::Table(toml_edit::Table::new());
    write(Path::new("."), "kumir.toml", &doc.to_string()).map_err(|e| format!("kumir.toml: {e}"))
}

pub(super) fn create(name: &str, bin: bool, new_dir: bool) -> Result<(), String> {
    validate(name)?;
    let root = Path::new(if new_dir { name } else { "." });
    write_project(root, name, bin, new_dir).map_err(|e| format!("{}: {e}", root.display()))?;
    let entry = if bin { "main.kum" } else { "examples/demo.kum" };
    println!("kumir3-interpreter {}", root.join(entry).display());
    Ok(())
}

fn write_project(root: &Path, name: &str, bin: bool, new_dir: bool) -> io::Result<()> {
    if new_dir {
        fs::create_dir(root)?;
    } else if fs::read_dir(root)?.next().transpose()?.is_some() {
        return Err(io::Error::other("Нужен пустой каталог"));
    }
    let package = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n");
    let settings = if bin {
        write(root, "main.kum", "вывод \"Привет, мир!\"\n")?;
        "main = \"main.kum\"\n"
    } else {
        fs::create_dir(root.join("src"))?;
        fs::create_dir(root.join("examples"))?;
        write(
            root,
            "src/lib.kum",
            "алг цел удвоить(цел х)\nнач\n    знач := х * 2\nкон\n",
        )?;
        write(
            root,
            "examples/demo.kum",
            "использовать \"../\"\nвывод удвоить(21)\n",
        )?;
        "type = \"library\"\nmain = \"src/lib.kum\"\nexports = [\"удвоить\"]\n"
    };
    write(
        root,
        "kumir.toml",
        &format!("{package}{settings}\n[dependencies]\n"),
    )
}

fn write(root: &Path, path: &str, text: &str) -> io::Result<()> {
    use io::Write;
    fs::File::create_new(root.join(path))?.write_all(text.as_bytes())
}
