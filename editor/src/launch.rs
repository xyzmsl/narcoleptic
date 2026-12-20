use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{Receiver, TryRecvError, channel},
    thread,
};

use anyhow::{Context, Result, ensure};

const CODE_EDITORS: [&str; 4] = ["code", "codium", "zed", "zeditor"];

fn start(mut command: Command) -> Result<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let name = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .spawn()
        .with_context(|| format!("could not start {name}"))?;
    thread::spawn(move || child.wait());
    Ok(())
}

pub fn show(path: &Path) -> Result<()> {
    ensure!(path.exists(), "{} doesn't exist", path.display());
    let mut command = Command::new(if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    });
    command.arg(path);
    start(command)
}

fn find_program(name: &str) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd"]
    } else {
        &[""]
    };
    let folders = std::env::var_os("PATH")?;
    std::env::split_paths(&folders)
        .flat_map(|folder| {
            endings
                .iter()
                .map(move |ending| folder.join(format!("{name}{ending}")))
        })
        .find(|path| path.is_file())
}

pub fn edit(code_editor: &str, folder: &Path, file: &Path) -> Result<()> {
    let chosen = match code_editor.trim() {
        "" => CODE_EDITORS.into_iter().find_map(find_program),
        name => Some(find_program(name).unwrap_or_else(|| name.into())),
    };
    let Some(program) = chosen else {
        return show(file);
    };
    let mut command = Command::new(program);
    command.arg(folder).arg(file);
    start(command)
}

pub struct FolderPicker(Receiver<Option<PathBuf>>);

impl FolderPicker {
    pub fn open(title: &str, start: &Path) -> Self {
        let (sender, receiver) = channel();
        let start = start.ancestors().find(|folder| folder.is_dir());
        let (title, start) = (title.to_owned(), start.map(Path::to_owned));
        thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new().set_title(title);
            if let Some(start) = start {
                dialog = dialog.set_directory(start);
            }
            let _ = sender.send(dialog.pick_folder());
        });
        Self(receiver)
    }

    pub fn poll(picker: &mut Option<Self>) -> Option<PathBuf> {
        match picker.as_ref()?.0.try_recv() {
            Ok(chosen) => {
                *picker = None;
                chosen
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                *picker = None;
                None
            }
        }
    }
}
