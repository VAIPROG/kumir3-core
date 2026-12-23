//! Experimental KITE 15 native extensions. Only the host selects library paths.
//! A native library has the full permissions of the current process.
use crate::types::{
    TypeKind, Value,
    library::{LibFunctionDef, LibParamDef, LibraryDef},
};
use libloading::Library;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, LazyLock, OnceLock},
};

const LIMIT: usize = 64 * 1024;
type Call = unsafe extern "C" fn(*const u8, usize, *mut u8, usize) -> isize;

struct Plugin {
    path: PathBuf,
    library: OnceLock<Result<Library, String>>,
}

// Keep the library alive for the entire process, including across repeated calls.
static PLUGINS: LazyLock<HashMap<String, Plugin>> = LazyLock::new(|| {
    std::env::vars_os()
        .filter_map(|(key, path)| {
            let name = key.to_str()?.strip_prefix("KUMIR3_PLUGIN_")?;
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            {
                return None;
            }
            Some((
                name.to_ascii_lowercase(),
                Plugin {
                    path: path.into(),
                    library: OnceLock::new(),
                },
            ))
        })
        .collect()
});

/// Capture the host configuration before running Kumir code. Never scan the CWD.
pub fn capture_config() {
    LazyLock::force(&PLUGINS);
}

impl Plugin {
    fn invoke(&self, request: &str) -> Result<String, String> {
        if request.len() > LIMIT {
            return Err("Запрос расширения превышает 64 КиБ".into());
        }
        let library = self
            .library
            .get_or_init(|| {
                if !self.path.is_absolute() || !self.path.is_file() {
                    return Err("Укажите абсолютный путь к файлу расширения".into());
                }
                // SAFETY: only a trusted, host-selected library implementing the documented
                // ABI is permitted. Its initializers must be safe to run in this process.
                unsafe { Library::new(&self.path) }
                    .map_err(|e| format!("Ошибка загрузки расширения: {e}"))
            })
            .as_ref()
            .map_err(Clone::clone)?;
        let mut output = vec![0; LIMIT];
        // SAFETY: the v1 contract requires exactly Call, synchronous access, no
        // unwinding or pointer retention, and writes confined to the given capacity.
        // The host owns both separate buffers and keeps the library loaded.
        let size = unsafe {
            let call = library
                .get::<Call>(b"kumir3_call_v1\0")
                .map_err(|_| "Расширение не экспортирует kumir3_call_v1")?;
            call(
                request.as_ptr(),
                request.len(),
                output.as_mut_ptr(),
                output.len(),
            )
        };
        let len = usize::try_from(size).map_err(|_| format!("Ошибка расширения ({size})"))?;
        if len > output.len() {
            return Err("Расширение вернуло неверную длину ответа".into());
        }
        output.truncate(len);
        String::from_utf8(output).map_err(|_| "Ответ расширения не является UTF-8".into())
    }
}

pub fn create_extensions_library() -> LibraryDef {
    capture_config();
    let mut lib = LibraryDef::new("extensions", "Расширения");
    lib.aliases = vec![Arc::from("расширения"), Arc::from("extensions")];
    lib.stable = false;
    lib.functions.push(
        LibFunctionDef::new("вызвать_расширение")
            .with_aliases(vec![Arc::from("plugin_call")])
            .with_param(LibParamDef::value("имя", TypeKind::String))
            .with_param(LibParamDef::value("запрос", TypeKind::String))
            .returns(TypeKind::String)
            .with_handler(|args| {
                let [Value::String(name), Value::String(request)] = args else {
                    return Err("Ожидались имя и запрос типа лит".into());
                };
                PLUGINS
                    .get(name)
                    .ok_or("Расширение не разрешено при запуске")?
                    .invoke(request)
                    .map(Value::String)
            }),
    );
    lib
}
