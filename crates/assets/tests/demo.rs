use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use glam::Vec3;
use narcoleptic_assets::{Alpha, Assets, Light, Model};

const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../demo/demo.glb");

struct TempFolder(PathBuf);

impl TempFolder {
    fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("narcoleptic-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn load(folder: &Path, file: &str) -> Option<Model> {
    Assets::new(folder)
        .model(file)
        .map(|model| (*model).clone())
}

#[test]
fn demo_model_loads_completely() {
    let folder = TempFolder::new("complete");
    fs::copy(DEMO, folder.0.join("demo.glb")).unwrap();
    let model = load(&folder.0, "demo.glb").unwrap();

    let node = |name: &str| model.nodes.iter().find(|node| node.name == name).unwrap();
    let lamp = node("House lamp");
    assert!(lamp.translation.distance(Vec3::new(-6.0, 2.6, -7.0)) < 0.01);
    assert!(matches!(lamp.light, Some(Light::Point { .. })));
    let camera = node("Camera");
    assert!(camera.translation.distance(Vec3::new(8.5, 4.2, 10.5)) < 0.01);
    assert!(camera.camera_fov_y.is_some());

    let suns = model.nodes.iter().filter_map(|node| match node.light {
        Some(Light::Sun { lux, .. }) => Some((node.rotation * Vec3::NEG_Z, lux)),
        _ => None,
    });
    let [(direction, lux)] = suns.collect::<Vec<_>>()[..] else {
        panic!("there should be one sun");
    };
    assert!(direction.y < -0.5, "the sun shines down");
    assert!((lux - 3.0 * 683.0).abs() < 1.0, "Blender strength 3");

    let with = |test: fn(&Alpha) -> bool| model.materials.iter().filter(|m| test(&m.alpha)).count();
    assert_eq!(with(|alpha| matches!(alpha, Alpha::Mask(_))), 1);
    assert_eq!(with(|alpha| matches!(alpha, Alpha::Blend)), 1);
    let bumpy = model
        .materials
        .iter()
        .filter(|m| m.normal_texture.is_some());
    assert_eq!(bumpy.count(), 2);
    for part in model.meshes.iter().flat_map(|mesh| &mesh.parts) {
        assert!(part.vertices.iter().all(|v| v.normal.is_normalized()));
        assert!(part.material < model.materials.len());
    }
    for (i, node) in model.nodes.iter().enumerate() {
        assert!(node.parent.is_none_or(|parent| parent < i));
    }
}

#[test]
fn cooked_files_are_used_only_while_they_are_valid() {
    let folder = TempFolder::new("cooked");
    let source = folder.0.join("sub/demo.glb");
    fs::create_dir(folder.0.join("sub")).unwrap();
    fs::copy(DEMO, &source).unwrap();
    assert_eq!(Assets::new(&folder.0).cook_all().unwrap(), 1);
    let cooked = folder.0.join(".cooked/sub/demo.glb.cooked");
    let cooked_at = || fs::metadata(&cooked).unwrap().modified().unwrap();
    let describe = |model: Option<Model>| format!("{:?}", model.unwrap());

    let first = cooked_at();
    let from_cooked = describe(load(&folder.0, "sub/demo.glb"));
    assert_eq!(cooked_at(), first);
    fs::remove_file(&cooked).unwrap();
    assert_eq!(describe(load(&folder.0, "sub/demo.glb")), from_cooked);

    let before = cooked_at();
    let file = fs::File::options().write(true).open(&source).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(5))
        .unwrap();
    load(&folder.0, "sub/demo.glb").unwrap();
    assert_ne!(cooked_at(), before);

    let mut bytes = fs::read(&cooked).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    fs::write(&cooked, &bytes).unwrap();
    assert_eq!(describe(load(&folder.0, "sub/demo.glb")), from_cooked);
    assert_ne!(fs::read(&cooked).unwrap(), bytes);
    fs::write(&cooked, b"nonsense").unwrap();
    assert_eq!(describe(load(&folder.0, "sub/demo.glb")), from_cooked);

    fs::remove_file(&source).unwrap();
    assert_eq!(describe(load(&folder.0, "sub/demo.glb")), from_cooked);
}

#[test]
fn files_outside_the_asset_folder_are_refused() {
    let folder = TempFolder::new("outside");
    fs::create_dir(folder.0.join("inside")).unwrap();
    fs::copy(DEMO, folder.0.join("demo.glb")).unwrap();
    let absolute = folder.0.join("demo.glb");
    for file in ["../demo.glb", "", absolute.to_str().unwrap(), "missing.glb"] {
        assert!(load(&folder.0.join("inside"), file).is_none(), "{file}");
    }
}

#[test]
fn changed_models_are_reloaded_once_they_are_complete() {
    let folder = TempFolder::new("refresh");
    let file = folder.0.join("a.glb");
    fs::copy(DEMO, &file).unwrap();
    let assets = Assets::new(&folder.0);
    let first = assets.model("a.glb").unwrap();
    let generation = assets.generation();
    assert!(assets.refresh().is_empty() && assets.refresh().is_empty());

    let props = fs::read(Path::new(DEMO).with_file_name("props.glb")).unwrap();
    fs::write(&file, &props[..props.len() / 2]).unwrap();
    assert!(assets.refresh().is_empty(), "it may still be changing");
    assert!(assets.refresh().is_empty(), "half a file is no model");
    assert!(std::sync::Arc::ptr_eq(
        &first,
        &assets.model("a.glb").unwrap()
    ));
    assert_eq!(assets.generation(), generation);

    fs::write(&file, &props).unwrap();
    assert!(assets.refresh().is_empty());
    assert_eq!(assets.refresh(), ["a.glb"]);
    assert_ne!(assets.generation(), generation);
    let model = assets.model("a.glb").unwrap();
    assert!(model.meshes.iter().any(|mesh| mesh.name == "Coin"));
    assert!(assets.refresh().is_empty() && assets.refresh().is_empty());

    assert!(assets.model("later.glb").is_none());
    fs::write(folder.0.join("later.glb"), &props).unwrap();
    assets.refresh();
    assert_eq!(assets.refresh(), ["later.glb"]);
    assert!(assets.model("later.glb").is_some());

    let cooked = Assets::new(&folder.0);
    assert!(cooked.model("a.glb").is_some());
    fs::write(&file, fs::read(DEMO).unwrap()).unwrap();
    cooked.refresh();
    assert_eq!(cooked.refresh(), ["a.glb"], "cooked models notice it too");
}
