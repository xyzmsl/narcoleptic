use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

use anyhow::{Context, Result, ensure};

use crate::{
    Image, Model,
    cooked::{self, Loaded},
    gltf_model::load_gltf,
    shapes,
};

const COOKED_FOLDER: &str = ".cooked";
const LARGEST_IMAGE: u32 = 4096;

static GENERATIONS: AtomicU64 = AtomicU64::new(1);

type Stamp = Option<(SystemTime, u64)>;

#[derive(Clone, Default)]
struct Known {
    model: Option<Arc<Model>>,
    sources: Vec<(PathBuf, Stamp)>,
    changing: Option<Vec<Stamp>>,
}

impl Known {
    fn new(model: Option<Arc<Model>>, sources: Vec<PathBuf>) -> Self {
        let stamped = sources.into_iter().map(|source| {
            let stamp = stamp(&source);
            (source, stamp)
        });
        Self {
            model,
            sources: stamped.collect(),
            changing: None,
        }
    }

    fn has_settled_change(&mut self) -> bool {
        let now: Vec<Stamp> = self
            .sources
            .iter()
            .map(|(source, _)| stamp(source))
            .collect();
        if now.iter().eq(self.sources.iter().map(|(_, known)| known)) {
            self.changing = None;
            return false;
        }
        let settled = self.changing.as_ref() == Some(&now);
        self.changing = Some(now);
        settled
    }
}

fn stamp(path: &Path) -> Stamp {
    let details = fs::metadata(path).ok()?;
    Some((details.modified().ok()?, details.len()))
}

pub struct Assets {
    root: PathBuf,
    models: RefCell<HashMap<String, Known>>,
    generation: Cell<u64>,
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
            generation: Cell::new(0),
        };
        assets.add_model(shapes::FILE, shapes::model());
        assets
    }

    pub fn add_model(&self, file: &str, model: Model) {
        let known = Known::new(Some(Arc::new(model)), Vec::new());
        self.models.borrow_mut().insert(file.to_owned(), known);
        self.next_generation();
    }

    pub fn model(&self, file: &str) -> Option<Arc<Model>> {
        if let Some(known) = self.models.borrow().get(file) {
            return known.model.clone();
        }
        let known = match self.load_model(file) {
            Ok((model, sources)) => Known::new(Some(Arc::new(model)), sources),
            Err(error) => {
                log::error!("{error:#}");
                Known::new(None, self.path(file).into_iter().collect())
            }
        };
        let model = known.model.clone();
        self.models.borrow_mut().insert(file.to_owned(), known);
        model
    }

    pub fn loaded(&self, file: &str) -> Option<Arc<Model>> {
        self.models.borrow().get(file)?.model.clone()
    }

    pub fn generation(&self) -> u64 {
        self.generation.get()
    }

    fn next_generation(&self) {
        self.generation
            .set(GENERATIONS.fetch_add(1, Ordering::Relaxed));
    }

    pub fn refresh(&self) -> Vec<String> {
        let mut changed: Vec<String> = self
            .models
            .borrow_mut()
            .iter_mut()
            .filter_map(|(file, known)| known.has_settled_change().then(|| file.clone()))
            .collect();
        changed.retain(|file| match self.load_model(file) {
            Ok((model, sources)) => {
                let known = Known::new(Some(Arc::new(model)), sources);
                self.models.borrow_mut().insert(file.clone(), known);
                true
            }
            Err(error) => {
                log::error!("{file} keeps its old look: {error:#}");
                if let Some(known) = self.models.borrow_mut().get_mut(file) {
                    let sources = known.sources.drain(..).map(|(source, _)| source).collect();
                    *known = Known::new(known.model.take(), sources);
                }
                false
            }
        });
        if !changed.is_empty() {
            self.next_generation();
        }
        changed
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

    fn load_model(&self, file: &str) -> Result<Loaded> {
        let source = self.path(file)?;
        let folder = source.parent().unwrap_or(&self.root);
        let cooked = self
            .root
            .join(COOKED_FOLDER)
            .join(file)
            .with_added_extension("cooked");
        if cooked.exists() {
            match cooked::read(&cooked, folder, &source) {
                Ok(Some(loaded)) => return Ok(loaded),
                Ok(None) => log::info!("{file} has changed"),
                Err(error) => log::warn!("{}: {error:#}", cooked.display()),
            }
        }
        let (model, sources) = load_gltf(&source)?;
        match cooked::write(&cooked, folder, &sources, &model) {
            Ok(()) => log::info!("cooked {file}"),
            Err(error) => log::warn!("could not save {}: {error:#}", cooked.display()),
        }
        Ok((model, sources))
    }

    pub fn image(&self, file: &str) -> Result<Image> {
        let path = self.path(file)?;
        let mut reader = image::ImageReader::open(&path)
            .with_context(|| format!("could not open {}", path.display()))?
            .with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(LARGEST_IMAGE);
        limits.max_image_height = Some(LARGEST_IMAGE);
        reader.limits(limits);
        let image = reader
            .decode()
            .with_context(|| format!("could not read {file}"))?
            .into_rgba8();
        Ok(Image {
            width: image.width(),
            height: image.height(),
            pixels: image.into_raw(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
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
