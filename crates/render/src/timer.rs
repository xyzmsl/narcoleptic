use std::{
    ops::{Add, Mul},
    sync::mpsc::{Receiver, Sender, channel},
};

use crate::Gpu;

const MOMENTS: u32 = 4;
const BYTES: u64 = MOMENTS as u64 * wgpu::QUERY_SIZE as u64;
const IN_FLIGHT: usize = 4;

#[derive(Debug, Clone, Copy, Default)]
pub struct GpuTimes {
    pub shadows: f32,
    pub world: f32,
    pub tonemap: f32,
}

impl GpuTimes {
    pub fn total(&self) -> f32 {
        self.shadows + self.world + self.tonemap
    }
}

impl Add for GpuTimes {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            shadows: self.shadows + other.shadows,
            world: self.world + other.world,
            tonemap: self.tonemap + other.tonemap,
        }
    }
}

impl Mul<f32> for GpuTimes {
    type Output = Self;

    fn mul(self, factor: f32) -> Self {
        Self {
            shadows: self.shadows * factor,
            world: self.world * factor,
            tonemap: self.tonemap * factor,
        }
    }
}

pub(crate) struct GpuTimer {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    nanoseconds_per_step: f32,
    free: Vec<wgpu::Buffer>,
    recorded: Option<wgpu::Buffer>,
    sender: Sender<wgpu::Buffer>,
    finished: Receiver<wgpu::Buffer>,
    latest: GpuTimes,
}

impl GpuTimer {
    pub const FEATURES: wgpu::Features =
        wgpu::Features::TIMESTAMP_QUERY.union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);

    pub fn new(gpu: &Gpu) -> Option<Self> {
        if !gpu.device.features().contains(Self::FEATURES) {
            return None;
        }
        let buffer = |usage| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("timer"),
                size: BYTES,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let (sender, finished) = channel();
        Some(Self {
            queries: gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("timer"),
                ty: wgpu::QueryType::Timestamp,
                count: MOMENTS,
            }),
            resolved: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            nanoseconds_per_step: gpu.queue.get_timestamp_period(),
            free: (0..IN_FLIGHT)
                .map(|_| buffer(wgpu::BufferUsages::MAP_READ))
                .collect(),
            recorded: None,
            sender,
            finished,
            latest: GpuTimes::default(),
        })
    }

    pub fn mark(&self, encoder: &mut wgpu::CommandEncoder, moment: u32) {
        encoder.write_timestamp(&self.queries, moment);
    }

    pub fn finish(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let Some(buffer) = self.free.pop() else {
            return;
        };
        encoder.resolve_query_set(&self.queries, 0..MOMENTS, &self.resolved, 0);
        encoder.copy_buffer_to_buffer(&self.resolved, 0, &buffer, 0, BYTES);
        self.recorded = Some(buffer);
    }

    pub fn submitted(&mut self) {
        if let Some(buffer) = self.recorded.take() {
            let sender = self.sender.clone();
            let done = buffer.clone();
            buffer.map_async(wgpu::MapMode::Read, .., move |result| {
                if result.is_ok() {
                    let _ = sender.send(done);
                }
            });
        }
    }

    pub fn latest(&mut self) -> GpuTimes {
        while let Ok(buffer) = self.finished.try_recv() {
            if let Ok(mapped) = buffer.get_mapped_range(..) {
                let moments: Vec<u64> = bytemuck::pod_collect_to_vec(&mapped);
                let between = |i: usize| {
                    let steps = moments[i + 1].saturating_sub(moments[i]);
                    steps as f32 * self.nanoseconds_per_step / 1e6
                };
                self.latest = GpuTimes {
                    shadows: between(0),
                    world: between(1),
                    tonemap: between(2),
                };
            }
            buffer.unmap();
            self.free.push(buffer);
        }
        self.latest
    }
}
