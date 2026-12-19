use std::{collections::HashMap, time::Duration};

use anyhow::{Context, Result, anyhow};
use glam::{Quat, Vec3};
use kira::{
    AudioManager, AudioManagerSettings, Decibels, DefaultBackend, Tween,
    backend::Backend,
    listener::ListenerHandle,
    sound::{
        FromFileError,
        static_sound::{StaticSoundData, StaticSoundHandle},
        streaming::{StreamingSoundData, StreamingSoundHandle},
    },
    track::{SpatialTrackBuilder, SpatialTrackHandle, TrackBuilder, TrackHandle},
};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{Entity, World};
use narcoleptic_scene::GlobalTransform;

use crate::{Music, SoundSource};

const FULL_VOLUME_DISTANCE: f32 = 1.0;
const MAX_PLACES: usize = 128;
const MUSIC_FADE: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    Effects,
    Music,
}

pub struct Audio<B: Backend = DefaultBackend> {
    manager: AudioManager<B>,
    listener: ListenerHandle,
    effects: TrackHandle,
    music: TrackHandle,
    files: HashMap<String, Option<StaticSoundData>>,
    sources: HashMap<Entity, Source>,
    song: Option<Song>,
}

struct Source {
    settings: SoundSource,
    position: Vec3,
    track: SpatialTrackHandle,
    sound: StaticSoundHandle,
}

struct Song {
    settings: Music,
    sound: Option<StreamingSoundHandle<FromFileError>>,
}

impl Audio {
    pub fn new() -> Result<Self> {
        Self::with_backend(Default::default())
    }
}

impl<B: Backend> Audio<B>
where
    B::Error: std::fmt::Debug,
{
    pub fn with_backend(backend_settings: B::Settings) -> Result<Self>
    where
        B::Settings: Default,
    {
        let settings = AudioManagerSettings::<B> {
            backend_settings,
            ..Default::default()
        };
        let mut manager = AudioManager::new(settings)
            .map_err(|error| anyhow!("could not open a sound device: {error:?}"))?;
        Ok(Self {
            listener: manager.add_listener(Vec3::ZERO, Quat::IDENTITY)?,
            effects: manager.add_sub_track(TrackBuilder::new().sub_track_capacity(MAX_PLACES))?,
            music: manager.add_sub_track(TrackBuilder::new())?,
            manager,
            files: HashMap::new(),
            sources: HashMap::new(),
            song: None,
        })
    }

    pub fn backend(&mut self) -> &mut B {
        self.manager.backend_mut()
    }

    pub fn set_volume(&mut self, bus: Bus, volume: f32) {
        let track = match bus {
            Bus::Effects => &mut self.effects,
            Bus::Music => &mut self.music,
        };
        track.set_volume(decibels(volume), Tween::default());
    }

    pub fn play(&mut self, assets: &Assets, file: &str, volume: f32) {
        if let Some(sound) = self.load(assets, file)
            && let Err(error) = self.effects.play(sound.volume(decibels(volume)))
        {
            log::debug!("{file} was left out: {error}");
        }
    }

    pub fn play_at(
        &mut self,
        assets: &Assets,
        file: &str,
        position: Vec3,
        volume: f32,
        speed: f32,
    ) {
        let Some(sound) = self.load(assets, file) else {
            return;
        };
        let sound = sound
            .volume(decibels(volume))
            .playback_rate(f64::from(speed));
        let range = SoundSource::default().range;
        let played = self
            .place(position, range)
            .and_then(|mut track| Ok(track.play(sound)?));
        if let Err(error) = played {
            log::debug!("{file} was left out: {error}");
        }
    }

    pub fn update(&mut self, assets: &Assets, world: &World, position: Vec3, rotation: Quat) {
        self.listener.set_position(position, Tween::default());
        self.listener.set_orientation(rotation, Tween::default());
        self.update_sources(assets, world);
        self.update_music(assets, world);
    }

    fn update_sources(&mut self, assets: &Assets, world: &World) {
        self.sources.retain(|&entity, source| {
            let keep = world.get::<SoundSource>(entity).is_some_and(|settings| {
                settings.playing
                    && settings.file == source.settings.file
                    && settings.looping == source.settings.looping
                    && settings.range == source.settings.range
            });
            if !keep {
                source.sound.stop(Tween::default());
            }
            keep
        });
        world.each::<(&SoundSource, &GlobalTransform)>(|entity, (settings, transform)| {
            let position = Vec3::from(transform.current.translation);
            if let Some(source) = self.sources.get_mut(&entity) {
                if source.position != position {
                    source.track.set_position(position, Tween::default());
                    source.position = position;
                }
                if source.settings.volume != settings.volume {
                    let volume = decibels(settings.volume);
                    source.sound.set_volume(volume, Tween::default());
                    source.settings.volume = settings.volume;
                }
                return;
            }
            if !settings.playing {
                return;
            }
            let Some(mut sound) = self.load(assets, &settings.file) else {
                return;
            };
            sound = sound.volume(decibels(settings.volume));
            if settings.looping {
                sound = sound.loop_region(..);
            }
            let started = self.place(position, settings.range).and_then(|mut track| {
                let sound = track.play(sound)?;
                Ok((track, sound))
            });
            match started {
                Ok((track, sound)) => {
                    let source = Source {
                        settings: settings.clone(),
                        position,
                        track,
                        sound,
                    };
                    self.sources.insert(entity, source);
                }
                Err(error) => log::debug!("{} has to wait: {error}", settings.file),
            }
        });
    }

    fn update_music(&mut self, assets: &Assets, world: &World) {
        let mut wanted = None;
        world.each::<&Music>(|_, music| {
            wanted.get_or_insert_with(|| music.clone());
        });
        let fade = Tween {
            duration: MUSIC_FADE,
            ..Default::default()
        };
        if let (Some(song), Some(wanted)) = (&mut self.song, &wanted)
            && song.settings.file == wanted.file
        {
            if song.settings.volume != wanted.volume {
                if let Some(sound) = &mut song.sound {
                    sound.set_volume(decibels(wanted.volume), Tween::default());
                }
                song.settings.volume = wanted.volume;
            }
            return;
        }
        if let Some(Song {
            sound: Some(mut sound),
            ..
        }) = self.song.take()
        {
            sound.stop(fade);
        }
        self.song = wanted.map(|settings| {
            let sound = self.start_music(assets, &settings, fade);
            Song {
                sound: sound.inspect_err(|error| log::error!("{error:#}")).ok(),
                settings,
            }
        });
    }

    fn start_music(
        &mut self,
        assets: &Assets,
        settings: &Music,
        fade: Tween,
    ) -> Result<StreamingSoundHandle<FromFileError>> {
        let sound = StreamingSoundData::from_file(assets.path(&settings.file)?)
            .with_context(|| format!("could not play {}", settings.file))?
            .volume(decibels(settings.volume))
            .fade_in_tween(fade)
            .loop_region(..);
        Ok(self.music.play(sound)?)
    }

    fn place(&mut self, position: Vec3, range: f32) -> Result<SpatialTrackHandle> {
        let range = range.max(FULL_VOLUME_DISTANCE + 0.1);
        let track = SpatialTrackBuilder::new()
            .distances((FULL_VOLUME_DISTANCE, range))
            .persist_until_sounds_finish(true);
        Ok(self
            .effects
            .add_spatial_sub_track(&self.listener, position, track)?)
    }

    fn load(&mut self, assets: &Assets, file: &str) -> Option<StaticSoundData> {
        if let Some(known) = self.files.get(file) {
            return known.clone();
        }
        let loaded = assets.path(file).and_then(|path| {
            StaticSoundData::from_file(path).with_context(|| format!("could not load {file}"))
        });
        if let Err(error) = &loaded {
            log::error!("{error:#}");
        }
        let sound = loaded.ok();
        self.files.insert(file.to_owned(), sound.clone());
        sound
    }
}

fn decibels(volume: f32) -> Decibels {
    if volume <= 0.001 {
        Decibels::SILENCE
    } else {
        Decibels(20.0 * volume.log10())
    }
}
