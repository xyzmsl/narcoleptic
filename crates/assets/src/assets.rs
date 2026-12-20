use std::{
    cell::RefCell,
    collections::HashMap,
    fs,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result, ensure};

use crate::{Model, cooked, gltf_model::load_gltf, shapes};

const COOKED_FOLDER: &str = ".cooked";

pub struct Assets {
    root: PathBuf,
    models: RefCell<HashMap<String, Option<Arc<Model>>>>,
}

impl Assets {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let mut root = root.into();
        if root.as_os_str().is_empty() {
            root.push(".");
        }
        let assets = Self {
            root,
            models: RefCell::default(),
        };
        assets.add_model(shapes::FILE, shapes::model());
        assets
    }

    pub fn add_model(&self, file: &str, model: Model) {
        self.models
            .borrow_mut()
            .insert(file.to_owned(), Some(Arc::new(model)));
    }

    pub fn model(&self, file: &str) -> Option<Arc<Model>> {
        if let Some(known) = self.models.borrow().get(file) {
            return known.clone();
        }
        let model = self.load_model(file).map(Arc::new);
        if let Err(error) = &model {
            log::error!("{error:#}");
        }
        let model = model.ok();
        self.models
            .borrow_mut()
            .insert(file.to_owned(), model.clone());
        model
    }

    pub fn path(&self, file: &str) -> Result<PathBuf> {
        ensure!(
            !file.is_empty()
                && Path::new(file)
                    .components()
                    .all(|part| matches!(part, Component::Normal(_))),
            "\"{file}\" is not a file inside the asset folder"
        );
        Ok(self.root.join(file))
    }

    fn load_model(&self, file: &str) -> Result<Model> {
        let source = self.path(file)?;
        let folder = source.parent().unwrap_or(&self.root);
        let cooked = self
            .root
            .join(COOKED_FOLDER)
            .join(file)
            .with_added_extension("cooked");
        if cooked.exists() {
            match cooked::read(&cooked, folder, &source) {
                Ok(Some(model)) => return Ok(model),
                Ok(None) => log::info!("{file} has changed"),
                Err(error) => log::warn!("{}: {error:#}", cooked.display()),
            }
        }
        let (model, sources) = load_gltf(&source)?;
        match cooked::write(&cooked, folder, &sources, &model) {
            Ok(()) => log::info!("cooked {file}"),
            Err(error) => log::warn!("could not save {}: {error:#}", cooked.display()),
        }
        Ok(model)
    }

    pub fn files(&self) -> Result<Vec<String>> {
        let mut folders = vec![self.root.clone()];
        let mut files = Vec::new();
        while let Some(folder) = folders.pop() {
            let entries = fs::read_dir(&folder).with_context(|| folder.display().to_string())?;
            for entry in entries {
                let path = entry?.path();
                let hidden = path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with('.'));
                if hidden {
                    continue;
                } else if path.is_dir() {
                    folders.push(path);
                } else {
                    let parts: Vec<_> = path
                        .strip_prefix(&self.root)?
                        .iter()
                        .map(|part| part.to_string_lossy())
                        .collect();
                    files.push(parts.join("/"));
                }
            }
        }
        files.sort();
        Ok(files)
    }

    pub fn cook_all(&self) -> Result<usize> {
        let mut count = 0;
        for file in self.files()? {
            if file.ends_with(".glb") || file.ends_with(".gltf") {
                self.load_model(&file)?;
                count += 1;
            }
        }
        Ok(count)
    }
}
