use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    host::{Host, Side},
    note::Note,
    problem::{Result, problem},
    var::Var,
};

const ENDING: &str = "save";
const LONGEST_NAME: usize = 40;
const MOST_SAVES: usize = 200;
const LARGEST: usize = 4 << 20;

#[derive(Serialize, Deserialize)]
struct Save {
    version: u32,
    data: Note,
}

pub fn write(host: &Host, name: &str, version: f64, data: &Var) -> Result<()> {
    let folder = folder(host)?;
    let path = path(&folder, name)?;
    if version.fract() != 0.0 || !(0.0..=f64::from(u32::MAX)).contains(&version) {
        return Err(problem("the version has to be a whole number"));
    }
    let data = data.to_note()?;
    if data.mentions_entities() {
        return Err(problem("entities can't be saved"));
    }
    if data.is_too_deep() {
        return Err(problem("these tables are nested too deeply"));
    }
    if !path.exists() && names(&folder).len() >= MOST_SAVES {
        return Err(problem("there are too many saves"));
    }
    let version = version as u32;
    let text = ron::to_string(&Save { version, data }).map_err(|e| problem(e.to_string()))?;
    if text.len() > LARGEST {
        return Err(problem("this is too much for one save"));
    }
    store(&path, &text)
        .map_err(|error| problem(format!("could not save {}: {error}", path.display())))
}

pub fn read(host: &Host, name: &str) -> Result<Var> {
    let path = path(&folder(host)?, name)?;
    let found = load(&path).or_else(|| {
        let older = load(&path.with_extension("old"))?;
        log::warn!("{} is damaged, so the one before was used", path.display());
        Some(older)
    });
    Ok(match found {
        Some(Save { version, data }) => {
            let data = Var::from_note(&data, &|_| false);
            Var::List(vec![data, f64::from(version).into()])
        }
        None => Var::Nil,
    })
}

pub fn list(host: &Host) -> Result<Var> {
    let names = names(&folder(host)?);
    Ok(Var::List(names.into_iter().map(Var::Text).collect()))
}

pub fn delete(host: &Host, name: &str) -> Result<()> {
    let path = path(&folder(host)?, name)?;
    let _ = fs::remove_file(path.with_extension("old"));
    match fs::remove_file(&path) {
        Err(error) if path.exists() => Err(problem(error.to_string())),
        _ => Ok(()),
    }
}

fn folder(host: &Host) -> Result<PathBuf> {
    if host.side == Side::Movement {
        return Err(problem("movement scripts can't save"));
    }
    let folder = host.saves.borrow().clone();
    let folder = folder.ok_or_else(|| problem("saving isn't possible here"))?;
    Ok(folder.join(if host.side == Side::Server {
        "game"
    } else {
        "player"
    }))
}

fn path(folder: &Path, name: &str) -> Result<PathBuf> {
    let fits = !name.is_empty()
        && name.len() <= LONGEST_NAME
        && name.trim() == name
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_ ".contains(c));
    if !fits {
        return Err(problem(format!(
            "\"{name}\" can't be the name of a save. Use up to {LONGEST_NAME} letters, digits, \
             spaces, - and _"
        )));
    }
    Ok(folder.join(format!("{name}.{ENDING}")))
}

fn names(folder: &Path) -> Vec<String> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = files
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|ending| ending == ENDING))
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
        .collect();
    names.sort();
    names
}

fn store(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let partial = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&partial, text)?;
    if load(path).is_some() {
        fs::rename(path, path.with_extension("old"))?;
    }
    fs::rename(&partial, path)
}

fn load(path: &Path) -> Option<Save> {
    ron::from_str(&fs::read_to_string(path).ok()?).ok()
}
