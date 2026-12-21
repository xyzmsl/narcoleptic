use serde::{Deserialize, Serialize};

use crate::host::Side;

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum Language {
    #[default]
    Luau,
    Python,
    JavaScript,
    TypeScript,
    Rust,
    Cpp,
}

impl Language {
    pub const ALL: [Self; 6] = [
        Self::Luau,
        Self::Python,
        Self::JavaScript,
        Self::TypeScript,
        Self::Rust,
        Self::Cpp,
    ];

    pub fn of(file: &str) -> Option<Self> {
        let (_, ending) = file.rsplit_once('.')?;
        Self::ALL
            .into_iter()
            .find(|language| language.ending() == ending)
    }

    pub fn ending(self) -> &'static str {
        match self {
            Self::Luau => "luau",
            Self::Python => "py",
            Self::JavaScript => "js",
            Self::TypeScript => "ts",
            Self::Rust => "rs",
            Self::Cpp => "cpp",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Luau => "Luau",
            Self::Python => "Python",
            Self::JavaScript => "JavaScript",
            Self::TypeScript => "TypeScript",
            Self::Rust => "Rust",
            Self::Cpp => "C++",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Luau => "Simple and fast. Made for games",
            Self::Python => "Easy to read. The slowest one, but fine for the rules of a game",
            Self::JavaScript => "The language of the web",
            Self::TypeScript => "JavaScript that knows its types, so your code editor helps more",
            Self::Rust => "For heavy calculations. You need Rust, but your players don't",
            Self::Cpp => "For heavy calculations. You need LLVM, but your players don't",
        }
    }

    pub fn needs(self) -> Option<&'static str> {
        match self {
            Self::Rust => Some("Rust"),
            Self::Cpp => Some("LLVM"),
            _ => None,
        }
    }

    pub fn is_compiled(self) -> bool {
        self.needs().is_some()
    }

    pub(crate) fn engine(self) -> Self {
        match self {
            Self::TypeScript => Self::JavaScript,
            other => other,
        }
    }

    pub fn file(self, name: &str, side: Side) -> String {
        let side = match side {
            Side::Server => "",
            Side::Client => ".client",
            Side::Movement => ".move",
        };
        format!("{name}{side}.{}", self.ending())
    }
}

pub fn is_script(file: &str) -> bool {
    Language::of(file).is_some() && !file.ends_with(".d.ts") && !file.ends_with(".d.luau")
}
