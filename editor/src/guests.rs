use std::{
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    rc::Rc,
};

use anyhow::{Context, Result};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::World;
use narcoleptic_net::{Identity, KnownServers, QuicConnection, QuicListener};
use narcoleptic_project::Opened;
use narcoleptic_runtime::{WindowOptions, run};
use player::{Line, Sandbox, Setup, connect, load_controls};
use server::{GameServer, registry, saves_folder};

pub const MOST_GUESTS: u32 = 4;
pub const LAGS: [u32; 4] = [0, 50, 100, 200];
const SIZE: (u32, u32) = (960, 540);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayOptions {
    pub players: u32,
    pub lag: u32,
}

impl Default for PlayOptions {
    fn default() -> Self {
        Self { players: 1, lag: 0 }
    }
}

#[derive(Default)]
pub struct Guests(Vec<Child>);

impl Drop for Guests {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Guests {
    pub fn invite(server: &mut GameServer, game: &Path, options: PlayOptions) -> Result<Self> {
        let mut guests = Self::default();
        if options.players < 2 {
            return Ok(guests);
        }
        let identity = Identity::generate()?;
        let listener = QuicListener::bind((Ipv4Addr::LOCALHOST, 0).into(), &identity)?;
        let address = listener.address();
        server.listen(listener);
        if cfg!(test) {
            return Ok(guests);
        }
        let program = std::env::current_exe()?;
        for number in 2..=options.players {
            let mut command = Command::new(&program);
            command
                .arg(game)
                .args(["--join", &address.to_string()])
                .args(["--guest", &number.to_string()])
                .args(["--lag", &options.lag.to_string()])
                .stdin(Stdio::null());
            let child = command.spawn().context("could not open another window")?;
            guests.0.push(child);
        }
        Ok(guests)
    }
}

pub struct Guest {
    pub game: Option<PathBuf>,
    pub address: SocketAddr,
    pub number: u32,
    pub lag: f32,
    pub frames: Option<u64>,
}

pub fn join(guest: Guest) -> Result<()> {
    let Opened {
        folder, project, ..
    } = Opened::open_or_default(guest.game.as_deref())?;
    let assets = Rc::new(Assets::new(folder));
    let registry = registry();
    let name = format!("narcoleptic-guest-{}", std::process::id());
    let known = std::env::temp_dir().join(name);
    let connection = QuicConnection::connect(
        &guest.address.to_string(),
        KnownServers::new(known.join("servers")),
    );
    let line = Line {
        lag: guest.lag,
        loss: 0.0,
    };
    let title = format!("{}, player {}", project.name, guest.number);
    let saves = saves_folder(&project).join(format!("guest {}", guest.number));
    let mut game = Sandbox::new(Setup {
        client: connect(connection, &registry, &project, line),
        controls: load_controls(&assets)?,
        assets,
        project,
        registry,
        server: None,
        camera: None,
        flies: false,
        saves: Some(saves),
    });
    game.enable_sound();
    let mut world = World::new();
    game.enter(&mut world);
    let options = WindowOptions {
        title,
        size: SIZE,
        fullscreen: false,
        max_frames: guest.frames,
        overlay: false,
    };
    let result = run(game, world, options);
    let _ = std::fs::remove_dir_all(known);
    result
}
