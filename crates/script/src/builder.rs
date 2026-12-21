use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

use narcoleptic_assets::Assets;
use narcoleptic_ecs::Registry;

use crate::{
    compiled::program_file,
    host::Side,
    kits,
    language::{Language, is_script},
    problem::{Problem, Result, problem},
    runtime::Event,
    types::write_file,
};

const FOLDER: &str = ".narcoleptic";
const MOST_MISTAKES: usize = 8;
const COMPILED: [Language; 2] = [Language::Rust, Language::Cpp];
const MOST_COMPILERS: usize = 4;

const NO_CLANG: &str = "C++ scripts need LLVM with clang and lld. Install it from \
                        https://releases.llvm.org or with your package manager";

const CPP_FLAGS: [&str; 10] = [
    "--target=wasm32-unknown-unknown",
    "-std=c++20",
    "-ffreestanding",
    "-nostdlib",
    "-nostdinc++",
    "-fno-exceptions",
    "-fno-rtti",
    "-fno-threadsafe-statics",
    "-mbulk-memory",
    "-Wall",
];

#[derive(Clone)]
pub struct Builder {
    root: PathBuf,
    rust_parts: String,
    cpp_parts: String,
}

struct Source {
    file: String,
    text: String,
}

fn failed(error: impl std::fmt::Display) -> Problem {
    problem(error.to_string())
}

fn forward(text: &str) -> String {
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.to_owned()
    }
}

fn belongs(file: &str, language: Language) -> bool {
    let header = file.ends_with(".hpp") || file.ends_with(".h");
    is_script(file) && Language::of(file) == Some(language) || header && language == Language::Cpp
}

impl Builder {
    pub fn new(root: &Path, registry: &Registry) -> Self {
        let root = std::path::absolute(root).unwrap_or_else(|_| root.to_owned());
        let plain = root.to_str().and_then(|root| root.strip_prefix(r"\\?\"));
        let root = plain.map_or(root.clone(), PathBuf::from);
        Self {
            root,
            rust_parts: kits::rust_parts(registry),
            cpp_parts: kits::cpp_parts(registry),
        }
    }

    fn sources(&self, language: Language) -> Result<Vec<Source>> {
        let files = Assets::new(&self.root).files().map_err(failed)?;
        let files = files.into_iter().filter(|file| belongs(file, language));
        files
            .map(|file| {
                let text = fs::read_to_string(self.root.join(&file));
                let text = text.map_err(|error| problem(format!("{file}: {error}")))?;
                Ok(Source { file, text })
            })
            .collect()
    }

    fn stamp(&self, language: Language, sources: &[Source]) -> String {
        let mut hasher = DefaultHasher::new();
        self.root.hash(&mut hasher);
        match language {
            Language::Cpp => {
                (kits::CPP_KIT, kits::CPP_RUNTIME, kits::cpp_numbers()).hash(&mut hasher);
                self.cpp_parts.hash(&mut hasher);
            }
            _ => {
                (kits::RUST_KIT, kits::rust_numbers()).hash(&mut hasher);
                self.rust_parts.hash(&mut hasher);
            }
        }
        for source in sources {
            (&source.file, &source.text).hash(&mut hasher);
        }
        format!("{} {:016x}", language.ending(), hasher.finish())
    }

    fn is_built(&self, language: Language, sources: &[Source]) -> bool {
        let program = self.root.join(program_file(language));
        let stamp = fs::read_to_string(program.with_extension("stamp"));
        program.is_file() && stamp.is_ok_and(|stamp| stamp == self.stamp(language, sources))
    }

    pub fn state(&self) -> String {
        COMPILED
            .map(|language| match self.sources(language) {
                Ok(sources) => self.stamp(language, &sources),
                Err(error) => error.text,
            })
            .join(" ")
    }

    pub fn is_ready(&self) -> bool {
        COMPILED.into_iter().all(|language| {
            let sources = self.sources(language);
            sources.is_ok_and(|sources| sources.is_empty() || self.is_built(language, &sources))
        })
    }

    pub fn build(&self) -> Result<()> {
        for language in COMPILED {
            let sources = self.sources(language)?;
            let program = self.root.join(program_file(language));
            if sources.is_empty() {
                let stamp = program.with_extension("stamp");
                if stamp.exists() {
                    let _ = fs::remove_file(&program);
                    let _ = fs::remove_file(stamp);
                }
                continue;
            }
            if self.is_built(language, &sources) {
                continue;
            }
            let made = match language {
                Language::Rust => self.rust(&sources)?,
                _ => self.cpp(&sources)?,
            };
            fs::copy(made, &program).map_err(failed)?;
            let stamp = self.stamp(language, &sources);
            write_file(&program.with_extension("stamp"), &stamp)?;
        }
        Ok(())
    }

    pub fn write_kit(&self, language: Language) -> Result<()> {
        match language {
            Language::Rust => self.write_rust(&self.sources(language)?).map(drop),
            _ => {
                let folders = ["-I.narcoleptic/cpp", "-I.", "-DNARCOLEPTIC_FILE=\"\""];
                let flags = [&CPP_FLAGS[..], &folders].concat().join("\n") + "\n";
                write_file(&self.root.join("compile_flags.txt"), &flags)?;
                self.write_cpp().map(drop)
            }
        }
    }

    fn write_cpp(&self) -> Result<PathBuf> {
        let folder = self.root.join(FOLDER).join("cpp");
        write_file(&folder.join("narcoleptic.hpp"), kits::CPP_KIT)?;
        write_file(&folder.join("numbers.hpp"), &kits::cpp_numbers())?;
        write_file(&folder.join("parts.hpp"), &self.cpp_parts)?;
        write_file(&folder.join("runtime.cpp"), kits::CPP_RUNTIME)?;
        Ok(folder)
    }

    fn compile(&self, file: &str, object: &Path) -> Result<()> {
        let mut clang = Command::new("clang++");
        clang
            .current_dir(&self.root)
            .args(CPP_FLAGS)
            .args(["-O2", "-gline-tables-only", "-fno-color-diagnostics", "-c"])
            .args(["-I", ".narcoleptic/cpp", "-I", "."])
            .arg(format!("-ffile-prefix-map={}=.", self.root.display()))
            .arg(format!("-DNARCOLEPTIC_FILE={file:?}"))
            .arg(file)
            .arg("-o")
            .arg(object);
        self.run(clang, NO_CLANG)
    }

    fn cpp(&self, sources: &[Source]) -> Result<PathBuf> {
        let folder = self.write_cpp()?;
        let objects = folder.join("objects");
        fs::create_dir_all(&objects).map_err(failed)?;
        let mut shared = DefaultHasher::new();
        for source in sources
            .iter()
            .filter(|source| !source.file.ends_with(".cpp"))
        {
            (&source.file, &source.text).hash(&mut shared);
        }
        (
            kits::CPP_KIT,
            &self.cpp_parts,
            kits::cpp_numbers(),
            CPP_FLAGS,
        )
            .hash(&mut shared);
        let shared = shared.finish();
        let named = |file: &str, text: &str| {
            let mut hasher = DefaultHasher::new();
            (shared, file, text).hash(&mut hasher);
            (file.to_owned(), format!("{:016x}.o", hasher.finish()))
        };
        let scripts = sources
            .iter()
            .filter(|source| source.file.ends_with(".cpp"));
        let mut wanted: Vec<(String, String)> = scripts
            .map(|source| named(&source.file, &source.text))
            .collect();
        wanted.push(named(".narcoleptic/cpp/runtime.cpp", kits::CPP_RUNTIME));
        for old in fs::read_dir(&objects).map_err(failed)?.flatten() {
            let name = old.file_name();
            if !wanted.iter().any(|(_, object)| name == object.as_str()) {
                let _ = fs::remove_file(old.path());
            }
        }
        let missing: Vec<_> = wanted
            .iter()
            .filter(|(_, object)| !objects.join(object).exists())
            .collect();
        let next = AtomicUsize::new(0);
        let mistakes = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..missing.len().min(MOST_COMPILERS) {
                scope.spawn(|| {
                    while let Some((file, object)) = missing.get(next.fetch_add(1, Relaxed)) {
                        if let Err(error) = self.compile(file, &objects.join(object))
                            && let Ok(mut mistakes) = mistakes.lock()
                        {
                            mistakes.push(error.text);
                        }
                    }
                });
            }
        });
        let mut mistakes = mistakes.into_inner().unwrap_or_default();
        mistakes.sort();
        mistakes.dedup();
        if !mistakes.is_empty() {
            return Err(problem(mistakes.join("\n")));
        }
        let program = folder.join("scripts.wasm");
        let mut linker = Command::new("wasm-ld");
        linker
            .args(["--no-entry", "--stack-first", "-z", "stack-size=262144"])
            .args(["--export=__stack_pointer", "-o"])
            .arg(&program)
            .args(wanted.iter().map(|(_, object)| objects.join(object)));
        self.run(linker, NO_CLANG)?;
        Ok(program)
    }

    fn write_rust(&self, sources: &[Source]) -> Result<PathBuf> {
        let folder = self.root.join(FOLDER).join("rust");
        let kit = folder.join("narcoleptic");
        write_file(
            &folder.join("Cargo.toml"),
            "[package]\nname = \"scripts\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = \
             false\n\n[lib]\ncrate-type = [\"cdylib\"]\npath = \
             \"lib.rs\"\n\n[dependencies]\nnarcoleptic = { path = \"narcoleptic\" \
             }\n\n[profile.release]\npanic = \"abort\"\ncodegen-units = 4\ndebug = \"line-tables-only\"\n\n[workspace]\nmembers = \
             [\"narcoleptic\"]\n",
        )?;
        write_file(
            &kit.join("Cargo.toml"),
            "[package]\nname = \"narcoleptic\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish \
             = false\n\n[lib]\npath = \"lib.rs\"\n",
        )?;
        write_file(&kit.join("lib.rs"), kits::RUST_KIT)?;
        write_file(&kit.join("parts.rs"), &self.rust_parts)?;
        write_file(&kit.join("numbers.rs"), &kits::rust_numbers())?;
        write_file(&folder.join("lib.rs"), &self.rust_modules(sources))?;
        Ok(folder)
    }

    fn rust(&self, sources: &[Source]) -> Result<PathBuf> {
        let folder = self.write_rust(sources)?;
        let mut cargo = Command::new("cargo");
        cargo
            .current_dir(&folder)
            .args(["build", "--release", "--offline", "--quiet"])
            .args(["--target", "wasm32-unknown-unknown"])
            .args(["--message-format", "short", "--color", "never"])
            .arg("--target-dir")
            .arg(folder.join("target"))
            .env(
                "CARGO_ENCODED_RUSTFLAGS",
                [
                    format!("--remap-path-prefix={}/=", self.root.display()),
                    "-Clink-arg=--export=__stack_pointer".to_owned(),
                ]
                .join("\x1f"),
            )
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_TARGET_DIR");
        self.run(
            cargo,
            "Rust scripts need Rust. Install it from https://rustup.rs",
        )
        .map_err(|error| {
            if error.text.contains("can't find crate for `core`")
                || error.text.contains("can't find crate for `std`")
            {
                problem(
                    "Rust scripts need one more part of Rust. Install it with: rustup target add \
                     wasm32-unknown-unknown",
                )
            } else {
                error
            }
        })?;
        Ok(folder.join("target/wasm32-unknown-unknown/release/scripts.wasm"))
    }

    fn run(&self, mut command: Command, missing: &str) -> Result<()> {
        let output = command.stdin(Stdio::null()).output();
        let output = output.map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => problem(missing),
            _ => failed(error),
        })?;
        if output.status.success() {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&output.stderr);
        Err(problem(self.mistakes(&text)))
    }

    fn mistakes(&self, text: &str) -> String {
        if let Some((_, class)) = text.split_once("duplicate symbol: nl_only_one(") {
            let class = class.split('*').next().unwrap_or_default();
            return format!("two C++ scripts have a class called {class}. Rename one of them");
        }
        let root = forward(&format!("{}/", self.root.display()));
        let shorten = |line: &str| forward(line).replace(&root, "").replace("../../", "");
        let lines: Vec<String> = text.lines().map(shorten).collect();
        let mistakes: Vec<&String> = lines
            .iter()
            .filter(|line| line.contains("error") && !line.starts_with("error: could not"))
            .take(MOST_MISTAKES)
            .collect();
        if mistakes.is_empty() {
            return lines.join("\n");
        }
        let mistakes: Vec<&str> = mistakes.iter().map(|line| line.as_str()).collect();
        mistakes.join("\n")
    }

    fn rust_modules(&self, sources: &[Source]) -> String {
        let mut tree = Folder::default();
        let mut adds = String::new();
        for source in sources {
            let name = source.file.strip_suffix(".rs").unwrap_or(&source.file);
            let mut place = &mut tree;
            let mut path = String::from("crate");
            let mut parts = name.split('/').peekable();
            while let Some(part) = parts.next() {
                let part = identifier(part);
                path = format!("{path}::{part}");
                if parts.peek().is_some() {
                    place = place.folders.entry(part).or_default();
                } else {
                    let file = self.root.join(&source.file);
                    place.files.push((part, file.display().to_string()));
                }
            }
            for (trait_name, class, events) in rust_classes(&source.text) {
                let mover = Side::of(&source.file) == Side::Movement;
                if mover != (trait_name == "Mover") {
                    continue;
                }
                let add = if mover { "add_mover" } else { "add_script" };
                adds.push_str(&format!(
                    "    narcoleptic::{add}::<{path}::{class}>({:?}, {events});\n",
                    source.file
                ));
            }
        }
        let mut text = String::from("#![allow(dead_code)]\n\n");
        tree.write(&mut text, 0);
        format!(
            "{text}\nfn add() {{\n{adds}}}\n\n#[unsafe(no_mangle)]\nextern \"C\" fn nl_begin() {{\n    \
             narcoleptic::begin(add);\n}}\n"
        )
    }
}

#[derive(Default)]
struct Folder {
    folders: std::collections::BTreeMap<String, Folder>,
    files: Vec<(String, String)>,
}

impl Folder {
    fn write(&self, text: &mut String, depth: usize) {
        let space = "    ".repeat(depth);
        for (name, file) in &self.files {
            text.push_str(&format!(
                "{space}#[path = {file:?}]\n{space}pub mod {name};\n"
            ));
        }
        for (name, folder) in &self.folders {
            text.push_str(&format!("{space}pub mod {name} {{\n"));
            folder.write(text, depth + 1);
            text.push_str(&format!("{space}}}\n"));
        }
    }
}

fn identifier(name: &str) -> String {
    let fits = |c: char| if c.is_alphanumeric() { c } else { '_' };
    let name: String = name.chars().map(fits).collect();
    let keywords = [
        "as", "async", "await", "box", "break", "const", "continue", "crate", "do", "dyn", "else",
        "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop",
        "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return", "self",
        "static", "struct", "super", "trait", "true", "try", "type", "unsafe", "use", "virtual",
        "where", "while", "yield",
    ];
    let bad = keywords.contains(&name.as_str()) || name.starts_with(|c: char| c.is_numeric());
    if bad { format!("_{name}") } else { name }
}

fn rust_code(text: &str) -> String {
    let mut code = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(next) = rest.chars().next() {
        let skipped = if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if rest.starts_with("/*") {
            rest.find("*/").map_or(rest.len(), |end| end + 2)
        } else if next == '"' {
            let mut escaped = false;
            let end = rest[1..].find(|c| {
                let ends = c == '"' && !escaped;
                escaped = c == '\\' && !escaped;
                ends
            });
            end.map_or(rest.len(), |end| end + 2)
        } else if rest.starts_with("'{'") || rest.starts_with("'}'") || rest.starts_with("'\"'") {
            3
        } else {
            code.push(next);
            rest = &rest[next.len_utf8()..];
            continue;
        };
        code.push(' ');
        rest = &rest[skipped..];
    }
    code
}

fn rust_classes(text: &str) -> Vec<(String, String, u32)> {
    let code = rust_code(text);
    let words: Vec<&str> = code
        .split_inclusive(|c: char| !c.is_alphanumeric() && c != '_')
        .flat_map(|part| {
            let cut = part.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '_');
            [cut, part[cut.len()..].trim()]
        })
        .filter(|word| !word.is_empty())
        .collect();
    let mut found = Vec::new();
    for (i, window) in words.windows(4).enumerate() {
        let ["impl", kind @ ("Script" | "Mover"), "for", class] = window else {
            continue;
        };
        let mut events = 0;
        let mut depth = 0;
        for (j, word) in words.iter().enumerate().skip(i + 4) {
            match *word {
                "{" => depth += 1,
                "}" if depth == 1 => break,
                "}" => depth -= 1,
                "fn" if depth == 1 => {
                    let name = words.get(j + 1).copied().unwrap_or_default();
                    let name = if name == "steer" { "move" } else { name };
                    let event = Event::ALL.iter().find(|event| event.name() == name);
                    events |= event.map_or(0, |event| 1 << *event as u32);
                }
                _ => {}
            }
        }
        found.push(((*kind).to_owned(), (*class).to_owned(), events));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_scripts_are_found() {
        let text = r#"
            // impl Script for Not { fn start() {} }
            use narcoleptic::*;
            impl Hero { fn frame(&self) { let a = '{'; let b = "}"; } }
            impl Script for Hero {
                fn start(&mut self, me: Entity) { if true { fn left() {} } }
                /* fn used() {} */
                fn message(&mut self) { log("fn touched {"); }
            }
            impl Mover for Run { fn steer(&mut self) {} }
        "#;
        let start = 1 << Event::Start as u32 | 1 << Event::Message as u32;
        let steer = 1 << Event::Move as u32;
        let expected = [("Script", "Hero", start), ("Mover", "Run", steer)];
        let expected = expected.map(|(kind, class, events)| (kind.into(), class.into(), events));
        assert_eq!(rust_classes(text), expected);
        assert_eq!(identifier("hero.move"), "hero_move");
        assert_eq!(identifier("move"), "_move");
        assert_eq!(identifier("2 fast"), "_2_fast");
    }
}
