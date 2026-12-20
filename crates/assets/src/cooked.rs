use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::Model;

pub type Loaded = (Model, Vec<PathBuf>);

const VERSION: u32 = 1;
const MAGIC: [u8; 4] = *b"NRCL";

#[derive(Serialize, Deserialize)]
struct Header {
    magic: [u8; 4],
    version: u32,
    checksum: u32,
    sources: Vec<Source>,
}

#[derive(Serialize, Deserialize, PartialEq)]
struct Source {
    path: String,
    size: u64,
    modified: u64,
}

impl Source {
    fn of(folder: &Path, path: String) -> Result<Self> {
        let metadata = fs::metadata(folder.join(&path)).with_context(|| path.clone())?;
        let modified = metadata.modified()?.duration_since(UNIX_EPOCH)?;
        Ok(Self {
            path,
            size: metadata.len(),
            modified: modified.as_nanos() as u64,
        })
    }
}

pub fn write(cooked: &Path, folder: &Path, sources: &[PathBuf], model: &Model) -> Result<()> {
    let body = postcard::to_stdvec(model)?;
    let sources = sources
        .iter()
        .map(|source| {
            let path = source.strip_prefix(folder).unwrap_or(source);
            Source::of(folder, path.to_string_lossy().into_owned())
        })
        .collect::<Result<_>>()?;
    let header = Header {
        magic: MAGIC,
        version: VERSION,
        checksum: crc32fast::hash(&body),
        sources,
    };
    let mut bytes = postcard::to_stdvec(&header)?;
    bytes.extend(body);
    if let Some(parent) = cooked.parent() {
        fs::create_dir_all(parent)?;
    }
    let partial = cooked.with_added_extension(format!("{}.tmp", std::process::id()));
    fs::write(&partial, bytes)?;
    fs::rename(&partial, cooked)?;
    Ok(())
}

pub fn read(cooked: &Path, folder: &Path, source: &Path) -> Result<Option<Loaded>> {
    let bytes = fs::read(cooked)?;
    let (header, body): (Header, _) = postcard::take_from_bytes(&bytes)?;
    ensure!(header.magic == MAGIC, "not a cooked file");
    if header.version != VERSION {
        return Ok(None);
    }
    let unchanged = |source: &Source| {
        Source::of(folder, source.path.clone()).is_ok_and(|current| current == *source)
    };
    if source.exists() && !header.sources.iter().all(unchanged) {
        return Ok(None);
    }
    ensure!(
        crc32fast::hash(body) == header.checksum,
        "the file is damaged"
    );
    let sources = header.sources.iter();
    let sources = sources.map(|source| folder.join(&source.path)).collect();
    Ok(Some((postcard::from_bytes(body)?, sources)))
}
