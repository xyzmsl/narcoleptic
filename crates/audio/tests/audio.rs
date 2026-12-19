use std::{fs, path::PathBuf};

use glam::{Quat, Vec3};
use kira::backend::{Backend, Renderer};
use narcoleptic_assets::Assets;
use narcoleptic_audio::{Audio, Bus};
use narcoleptic_ecs::{Entity, World};
use narcoleptic_scene::{Music, SoundSource, Transform, update_transforms};

const RATE: u32 = 48_000;

#[derive(Default)]
struct Recorder(Option<Renderer>);

impl Backend for Recorder {
    type Settings = ();
    type Error = ();

    fn setup(_: (), _: usize) -> Result<(Self, u32), ()> {
        Ok((Self::default(), RATE))
    }

    fn start(&mut self, renderer: Renderer) -> Result<(), ()> {
        self.0 = Some(renderer);
        Ok(())
    }
}

struct Stage {
    audio: Audio<Recorder>,
    assets: Assets,
    world: World,
    folder: PathBuf,
}

impl Stage {
    fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("narcoleptic-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for (file, seconds) in [("short.wav", 0.1), ("tone.wav", 0.5)] {
            fs::write(folder.join(file), tone(seconds)).unwrap();
        }
        Self {
            audio: Audio::with_backend(()).unwrap(),
            assets: Assets::new(&folder),
            world: World::new(),
            folder,
        }
    }

    fn source(&mut self, at: Vec3, settings: SoundSource) -> Entity {
        self.world
            .spawn((Transform::from_translation(at), settings))
    }

    fn listen(&mut self) -> (f32, f32) {
        self.listen_from(Vec3::ZERO, Quat::IDENTITY)
    }

    fn listen_from(&mut self, at: Vec3, rotation: Quat) -> (f32, f32) {
        update_transforms(&mut self.world);
        self.audio.update(&self.assets, &self.world, at, rotation);
        self.record(0.15);
        self.record(0.1)
    }

    fn record(&mut self, seconds: f32) -> (f32, f32) {
        let renderer = self.audio.backend().0.as_mut().unwrap();
        let (mut left, mut right, mut count) = (0.0, 0.0, 0.0);
        for _ in 0..(seconds * RATE as f32 / 480.0) as u32 {
            let mut samples = [0.0; 960];
            renderer.on_start_processing();
            renderer.process(&mut samples, 2);
            for [l, r] in samples.as_chunks::<2>().0 {
                left += l * l;
                right += r * r;
                count += 1.0;
            }
        }
        ((left / count).sqrt(), (right / count).sqrt())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn tone(seconds: f32) -> Vec<u8> {
    let samples: Vec<u8> = (0..(seconds * RATE as f32) as u32)
        .map(|i| (i as f32 / RATE as f32 * 480.0 * std::f32::consts::TAU).sin())
        .flat_map(|v| ((v * 16_000.0) as i16).to_le_bytes())
        .collect();
    let mut file = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + samples.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend([1_u16, 1].map(u16::to_le_bytes).concat());
    file.extend([RATE, RATE * 2].map(u32::to_le_bytes).concat());
    file.extend([2_u16, 16].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend((samples.len() as u32).to_le_bytes());
    file.extend(samples);
    file
}

fn looping(file: &str) -> SoundSource {
    SoundSource {
        file: file.into(),
        ..Default::default()
    }
}

#[test]
fn sounds_come_from_where_they_are() {
    let mut stage = Stage::new("where");
    assert_eq!(stage.listen(), (0.0, 0.0));
    let source = stage.source(Vec3::X * 3.0, looping("tone.wav"));
    let (left, right) = stage.listen();
    assert!(right > 0.05 && right > left * 1.5, "{left} {right}");

    let (left, right) = stage.listen_from(Vec3::ZERO, Quat::from_rotation_y(std::f32::consts::PI));
    assert!(left > right * 1.5, "{left} {right}");

    let mut previous = f32::MAX;
    for distance in [2.0, 8.0, 15.0] {
        stage
            .world
            .get_mut::<Transform>(source)
            .unwrap()
            .translation = Vec3::X * distance;
        let (_, right) = stage.listen();
        assert!(right > 0.0 && right < previous * 0.8, "{distance}: {right}");
        previous = right;
    }
    stage
        .world
        .get_mut::<Transform>(source)
        .unwrap()
        .translation = Vec3::X * 25.0;
    assert!(stage.listen().1 < 1e-3);
}

#[test]
fn sources_follow_their_settings() {
    let mut stage = Stage::new("settings");
    let source = stage.source(Vec3::ZERO, looping("short.wav"));
    let (loud, _) = stage.listen();
    assert!(loud > 0.05, "it repeats: {loud}");
    stage.world.get_mut::<SoundSource>(source).unwrap().volume = 0.5;
    let (half, _) = stage.listen();
    assert!((half / loud - 0.5).abs() < 0.05, "{half} {loud}");

    stage.world.get_mut::<SoundSource>(source).unwrap().playing = false;
    assert!(stage.listen().0 < 1e-4);
    stage.world.get_mut::<SoundSource>(source).unwrap().playing = true;
    assert!(stage.listen().0 > 0.03);
    stage.world.despawn(source);
    assert!(stage.listen().0 < 1e-4);

    let once = SoundSource {
        looping: false,
        ..looping("short.wav")
    };
    stage.source(Vec3::ZERO, once);
    for _ in 0..3 {
        assert!(stage.listen().0 < 1e-4);
    }
}

#[test]
fn effects_play_once_and_have_their_own_volume() {
    let mut stage = Stage::new("effects");
    stage.audio.play(&stage.assets, "tone.wav", 1.0);
    assert!(stage.record(0.2).0 > 0.1);
    stage.record(0.5);
    assert!(stage.record(0.1).0 < 1e-4);

    for i in 0..300 {
        let place = Vec3::X * (i % 5) as f32;
        stage
            .audio
            .play_at(&stage.assets, "short.wav", place, 0.05, 1.1);
    }
    assert!(stage.record(0.05).1 > 0.05);
    stage.record(0.3);
    stage
        .audio
        .play_at(&stage.assets, "tone.wav", Vec3::NEG_X * 2.0, 1.0, 1.0);
    let (left, right) = stage.record(0.2);
    assert!(left > right * 1.5, "there is room again: {left} {right}");

    stage.audio.set_volume(Bus::Effects, 0.0);
    stage.audio.play(&stage.assets, "tone.wav", 1.0);
    stage.record(0.1);
    assert!(stage.record(0.1).0 < 1e-4);
    stage.audio.play(&stage.assets, "missing.wav", 1.0);
    stage.audio.play(&stage.assets, "../outside.wav", 1.0);
}

#[test]
fn music_repeats_and_can_be_changed() {
    let mut stage = Stage::new("music");
    let music = Music {
        file: "tone.wav".into(),
        volume: 0.5,
    };
    let song = stage.world.spawn((music,));
    stage.audio.set_volume(Bus::Effects, 0.0);
    stage.listen();
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        stage.record(0.05);
    }
    let (left, right) = stage.listen();
    assert!(left > 0.1 && (left - right).abs() < 0.01, "{left} {right}");

    stage.world.despawn(song);
    stage.listen();
    stage.record(1.0);
    assert!(stage.record(0.1).0 < 1e-3);
}
