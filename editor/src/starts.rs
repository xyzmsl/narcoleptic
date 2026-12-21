use narcoleptic_script::{Language, Pack, Part, Side};

pub struct StartScript {
    name: &'static str,
    part: Part,
    texts: [&'static str; Language::ALL.len()],
}

impl StartScript {
    pub fn file(&self, language: Language) -> String {
        format!("scripts/{}.{}", self.name, language.ending())
    }

    pub fn language(&self, pack: &Pack) -> Language {
        pack.language(self.part)
    }

    pub fn text(&self, language: Language) -> &'static str {
        let place = Language::ALL.iter().position(|&other| other == language);
        self.texts[place.unwrap_or_default()]
    }
}

macro_rules! scripts {
    ($($folder:literal $name:literal $part:ident,)*) => {
        [$(StartScript {
            name: $name,
            part: Part::$part,
            texts: scripts!(@ $folder $name "luau" "py" "js" "ts" "rs" "cpp"),
        }),*]
    };
    (@ $folder:literal $name:literal $($ending:literal)*) => {
        [$(include_str!(concat!("../starts/", $folder, "/", $name, ".", $ending))),*]
    };
}

pub static COINS: [StartScript; 3] = scripts![
    "coins" "coin" Rules,
    "coins" "platform" Enemies,
    "coins" "score.client" Menus,
];

pub static ADVENTURE: [StartScript; 12] = scripts![
    "adventure" "title" Rules,
    "adventure" "title.client" Menus,
    "adventure" "level" Rules,
    "adventure" "level.client" Menus,
    "adventure" "hero" Rules,
    "adventure" "hero.client" Menus,
    "adventure" "hero.move" Movement,
    "adventure" "enemy" Enemies,
    "adventure" "enemy.client" Menus,
    "adventure" "pickup" Rules,
    "adventure" "gate" Rules,
    "coins" "platform" Enemies,
];

static NEW: [StartScript; 2] = scripts![
    "common" "script" Rules,
    "common" "script.move" Movement,
];

pub fn starting_script(file: &str) -> String {
    let movement = Side::of(file) == Side::Movement;
    let language = Language::of(file).unwrap_or_default();
    let text = NEW[usize::from(movement)].text(language);
    text.replace("Example", &class_name(file))
}

fn class_name(file: &str) -> String {
    let name = file.rsplit('/').next().unwrap_or(file);
    let name = name.rsplit_once('.').map_or(name, |(name, _)| name);
    let mut class = String::new();
    for word in name.split(|c: char| !c.is_alphanumeric()) {
        let mut letters = word.chars();
        class.extend(letters.next().into_iter().flat_map(char::to_uppercase));
        class.push_str(letters.as_str());
    }
    let starts_well = class.starts_with(char::is_alphabetic);
    let taken = [
        "Script", "Mover", "Vector", "Rotation", "Input", "Entity", "Value", "Search", "Hit",
        "Body", "String", "List", "Name", "Data",
    ];
    if starts_well && !taken.contains(&class.as_str()) {
        class
    } else {
        format!("My{class}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_scripts_get_a_class_with_their_name() {
        for (file, class) in [
            ("scripts/door.py", "Door"),
            ("scripts/big door.client.ts", "BigDoorClient"),
            ("scripts/hero.move.cpp", "HeroMove"),
            ("scripts/2 doors.js", "My2Doors"),
            ("scripts/input.rs", "MyInput"),
        ] {
            let text = starting_script(file);
            assert!(text.contains(&format!(" {class}")), "{file}: {text}");
            assert!(!text.contains("Example"), "{file}");
        }
        assert!(starting_script("scripts/door.luau").contains("return script"));
    }
}
