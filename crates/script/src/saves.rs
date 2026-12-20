use std::{
    fs,
    path::{Path, PathBuf},
};

use mlua::{Error, Lua, MultiValue, Result, Table, Value as Script};
use serde::{Deserialize, Serialize};

use crate::{
    host::{Host, Side},
    note::Note,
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

pub fn install(lua: &Lua) -> Result<Table> {
    let table = lua.create_table()?;
    table.raw_set(
        "write",
        lua.create_function(|lua, (name, version, data): (String, u32, Script)| {
            let folder = folder(&*Host::of(lua)?)?;
            let path = path(&folder, &name)?;
            let data = Note::from_script(&data)?;
            if data.mentions_entities() {
                return Err(Error::runtime("entities can't be saved"));
            }
            if !path.exists() && names(&folder).len() >= MOST_SAVES {
                return Err(Error::runtime("there are too many saves"));
            }
            let text = ron::to_string(&Save { version, data }).map_err(Error::external)?;
            if text.len() > LARGEST {
                return Err(Error::runtime("this is too much for one save"));
            }
            store(&path, &text).map_err(|error| {
                Error::runtime(format!("could not save {}: {error}", path.display()))
            })
        })?,
    )?;
    table.raw_set(
        "read",
        lua.create_function(|lua, name: String| {
            let host = Host::of(lua)?;
            let path = path(&folder(&host)?, &name)?;
            let found = load(&path).or_else(|| {
                let older = load(&path.with_extension("old"))?;
                log::warn!("{} is damaged, so the one before was used", path.display());
                Some(older)
            });
            let Some(Save { version, data }) = found else {
                return Ok(MultiValue::new());
            };
            let data = data.to_script(lua, &host)?;
            Ok(MultiValue::from_vec(vec![
                data,
                Script::Number(f64::from(version)),
            ]))
        })?,
    )?;
    table.raw_set(
        "list",
        lua.create_function(|lua, ()| Ok(names(&folder(&*Host::of(lua)?)?)))?,
    )?;
    table.raw_set(
        "delete",
        lua.create_function(|lua, name: String| {
            let path = path(&folder(&*Host::of(lua)?)?, &name)?;
            let _ = fs::remove_file(path.with_extension("old"));
            match fs::remove_file(&path) {
                Err(error) if path.exists() => Err(Error::external(error)),
                _ => Ok(()),
            }
        })?,
    )?;
    Ok(table)
}

fn folder(host: &Host) -> Result<PathBuf> {
    if host.side == Side::Movement {
        return Err(Error::runtime("movement scripts can't save"));
    }
    let folder = host.saves.borrow().clone();
    let folder = folder.ok_or_else(|| Error::runtime("saving isn't possible here"))?;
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
        return Err(Error::runtime(format!(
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
