mod luau;
#[cfg(feature = "python")]
mod python;
#[cfg(feature = "javascript")]
mod typescript;

use std::{collections::BTreeSet, fs, path::Path};

use narcoleptic_ecs::Registry;

use crate::{
    language::Language,
    problem::{Result, problem},
};

pub use luau::definitions;

pub const TYPES_FILE: &str = ".narcoleptic/types.d.luau";

const TYPESCRIPT_SETTINGS: &str = r#"{
    "compilerOptions": {
        "target": "es2023",
        "lib": ["es2023"],
        "module": "es2022",
        "moduleResolution": "bundler",
        "types": [],
        "allowJs": true,
        "strict": true,
        "strictNullChecks": false,
        "erasableSyntaxOnly": true,
        "noEmit": true
    },
    "include": ["scripts", ".narcoleptic/narcoleptic.d.ts"]
}
"#;

pub(crate) fn write_file(path: &Path, text: &str) -> Result<()> {
    if fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    let written = match path.parent() {
        Some(folder) => fs::create_dir_all(folder).and_then(|()| fs::write(path, text)),
        None => fs::write(path, text),
    };
    written.map_err(|error| problem(format!("{}: {error}", path.display())))
}

fn write_once(path: &Path, text: &str) -> Result<()> {
    if path.exists() {
        return Ok(());
    }
    write_file(path, text)
}

pub fn write_editor_files(
    root: &Path,
    registry: &Registry,
    languages: &BTreeSet<Language>,
) -> Result<()> {
    for language in languages {
        match language {
            Language::Luau => {
                write_once(
                    &root.join(".luaurc"),
                    "{\n    \"languageMode\": \"nocheck\"\n}\n",
                )?;
                write_file(&root.join(TYPES_FILE), &definitions(registry))?;
            }
            #[cfg(feature = "python")]
            Language::Python => {
                let file = root.join(".narcoleptic/python/narcoleptic.pyi");
                write_file(&file, &python::stub(registry))?;
            }
            #[cfg(feature = "javascript")]
            Language::JavaScript | Language::TypeScript => {
                write_once(&root.join("tsconfig.json"), TYPESCRIPT_SETTINGS)?;
                let file = root.join(".narcoleptic/narcoleptic.d.ts");
                write_file(&file, &typescript::declarations(registry))?;
            }
            #[cfg(feature = "compiled")]
            Language::Rust | Language::Cpp => {
                crate::Builder::new(root, registry).write_kit(*language)?;
            }
            #[allow(unreachable_patterns)]
            _ => {}
        }
    }
    Ok(())
}
