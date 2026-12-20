use std::time::{Duration, Instant};

use anyhow::Result;
use narcoleptic_assets::Assets;
use narcoleptic_ecs::World;
use narcoleptic_render::{Gpu, GpuTimes, Offscreen};
use narcoleptic_runtime::{Game, run_ticks};

use player::Sandbox;

const WARM_UP: u32 = 200;
const FRAMES: u32 = 400;

pub fn run(game: &mut Sandbox, world: &mut World, assets: &Assets, size: (u32, u32)) -> Result<()> {
    let gpu = Gpu::headless()?;
    let mut offscreen = Offscreen::new(&gpu, size);
    println!("{} x {}, milliseconds per frame:", size.0, size.1);
    for (name, turn) in [("standing still", 0.0), ("looking around", 0.5_f32)] {
        let mut cpu = Duration::ZERO;
        let mut times = GpuTimes::default();
        let mut draw_calls = 0;
        for i in 0..WARM_UP + FRAMES {
            run_ticks(game, world, 1);
            let direction = if (i / 60).is_multiple_of(2) {
                1.0
            } else {
                -1.0
            };
            game.turn(turn.to_radians() * direction);
            let started = Instant::now();
            game.show(world, 1.0, 1.0 / 60.0);
            let frame = game.frame(world, 1.0);
            let stats = offscreen.draw(&gpu, assets, world, &frame)?;
            if i >= WARM_UP {
                cpu += started.elapsed();
                times = times + stats.gpu;
                draw_calls += stats.draw_calls;
            }
        }
        let times = times * (1.0 / FRAMES as f32);
        let all = cpu.as_secs_f32() * 1000.0 / FRAMES as f32;
        println!(
            "{name}: CPU {:.2}, GPU {:.2} (shadows {:.2}, world {:.2}, tonemap {:.2}), \
             {} draw calls",
            all - times.total(),
            times.total(),
            times.shadows,
            times.world,
            times.tonemap,
            draw_calls / FRAMES,
        );
    }
    Ok(())
}
