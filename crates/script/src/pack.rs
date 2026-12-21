use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{host::Side, language::Language};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Part {
    Rules,
    Movement,
    Enemies,
    Menus,
}

impl Part {
    pub const ALL: [Self; 4] = [Self::Rules, Self::Movement, Self::Enemies, Self::Menus];

    pub fn of(side: Side) -> Self {
        match side {
            Side::Server => Self::Rules,
            Side::Client => Self::Menus,
            Side::Movement => Self::Movement,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Rules => "Rules",
            Self::Movement => "Movement",
            Self::Enemies => "Enemies",
            Self::Menus => "Menus",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Rules => "Health, pickups, levels and saved games",
            Self::Movement => "How the player walks, jumps and dashes",
            Self::Enemies => "Enemies and moving platforms",
            Self::Menus => "Menus, and everything else that one player sees",
        }
    }
}

pub type Mix = BTreeMap<Part, Language>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pack {
    main: Language,
    mix: Mix,
}

impl From<Language> for Pack {
    fn from(main: Language) -> Self {
        Self {
            main,
            mix: Mix::new(),
        }
    }
}

impl Pack {
    pub const PAIRS: [(Language, Language); 6] = [
        (Language::Rust, Language::Luau),
        (Language::Rust, Language::Python),
        (Language::Rust, Language::TypeScript),
        (Language::Cpp, Language::Luau),
        (Language::Cpp, Language::Python),
        (Language::Cpp, Language::TypeScript),
    ];

    pub fn new(main: Language, mix: Mix) -> Self {
        let mut pack = Self { main, mix };
        pack.mix
            .retain(|&part, language| part != Part::Rules && *language != main);
        pack
    }

    pub fn pair(world: Language, rules: Language) -> Self {
        Self::new(
            rules,
            [(Part::Movement, world), (Part::Enemies, world)].into(),
        )
    }

    pub fn main(&self) -> Language {
        self.main
    }

    pub fn mix(&self) -> &Mix {
        &self.mix
    }

    pub fn language(&self, part: Part) -> Language {
        self.mix.get(&part).copied().unwrap_or(self.main)
    }

    pub fn set(&mut self, part: Part, language: Language) {
        let mut all: Mix = Part::ALL.map(|part| (part, self.language(part))).into();
        all.insert(part, language);
        *self = Self::new(all[&Part::Rules], all);
    }

    pub fn languages(&self) -> BTreeSet<Language> {
        Part::ALL.map(|part| self.language(part)).into()
    }

    pub fn about(&self) -> String {
        if self.mix.is_empty() {
            return self.main.about().to_owned();
        }
        let parts = |language| {
            let parts = Part::ALL
                .into_iter()
                .filter(|&part| self.language(part) == language)
                .map(|part| part.name().to_lowercase());
            parts.collect::<Vec<_>>().join(" and ")
        };
        let uses = self
            .languages()
            .into_iter()
            .map(|language| format!("{} for {}", language.name(), parts(language)));
        let mut text = uses.collect::<Vec<_>>().join(", ") + ".";
        let needed: Vec<&str> = self
            .languages()
            .into_iter()
            .filter_map(Language::needs)
            .collect();
        if !needed.is_empty() {
            text += &format!(" You need {}, but your players don't", needed.join(" and "));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_can_have_its_own_language() {
        let mut pack = Pack::from(Language::Luau);
        assert!(pack.mix().is_empty());
        pack.set(Part::Rules, Language::Python);
        assert_eq!(pack.main(), Language::Python);
        for part in [Part::Movement, Part::Enemies, Part::Menus] {
            assert_eq!(pack.language(part), Language::Luau, "only one part changed");
            pack.set(part, Language::Python);
        }
        assert_eq!(pack, Language::Python.into());

        let pack = Pack::pair(Language::Rust, Language::Luau);
        assert_eq!(pack.language(Part::Rules), Language::Luau);
        assert_eq!(pack.language(Part::Enemies), Language::Rust);
        assert_eq!(pack.languages(), [Language::Luau, Language::Rust].into());
        assert_eq!(
            pack.about(),
            "Luau for rules and menus, Rust for movement and enemies. \
             You need Rust, but your players don't"
        );
    }
}
