use std::fmt::Debug;

use anyhow::{Context, Result};
use wgpu::{Backends, rwh::HasDisplayHandle};

use crate::timer::GpuTimer;

pub(crate) type MakeSurface = Box<dyn Fn(&wgpu::Instance) -> Result<wgpu::Surface<'static>>>;

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    pub fn headless() -> Result<Self> {
        let (instance, adapter, _) = first_working(|backends| {
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
            descriptor.backends = backends;
            let instance = wgpu::Instance::new(descriptor);
            let adapter = find_adapter(&instance, None)?;
            Ok((instance, adapter, ()))
        })?;
        Self::open(instance, adapter)
    }

    pub(crate) fn for_window(
        display: impl HasDisplayHandle + Clone + Debug + Send + Sync + 'static,
        make_surface: &MakeSurface,
    ) -> Result<(Self, wgpu::Surface<'static>)> {
        let (instance, adapter, surface) = first_working(|backends| {
            let mut descriptor = wgpu::InstanceDescriptor::new_with_display_handle_from_env(
                Box::new(display.clone()),
            );
            descriptor.backends = backends;
            let instance = wgpu::Instance::new(descriptor);
            let surface = make_surface(&instance)?;
            let adapter = find_adapter(&instance, Some(&surface))?;
            Ok((instance, adapter, surface))
        })?;
        Ok((Self::open(instance, adapter)?, surface))
    }

    pub(crate) fn wait(&self) -> Result<()> {
        self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })?;
        Ok(())
    }

    fn open(instance: wgpu::Instance, adapter: wgpu::Adapter) -> Result<Self> {
        let info = adapter.get_info();
        log::info!("GPU: {} ({:?})", info.name, info.backend);
        let supported = adapter.limits();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: adapter.features() & GpuTimer::FEATURES,
            required_limits: wgpu::Limits {
                max_texture_dimension_2d: supported.max_texture_dimension_2d,
                max_buffer_size: supported.max_buffer_size,
                ..Default::default()
            },
            ..Default::default()
        }))
        .context("could not open the GPU")?;
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
        })
    }
}

fn first_working<T>(connect: impl Fn(Backends) -> Result<T>) -> Result<T> {
    if let Some(chosen) = Backends::from_env() {
        return connect(chosen);
    }
    connect(Backends::VULKAN).or_else(|error| {
        log::warn!("Vulkan is not available, trying other graphics APIs: {error:#}");
        connect(Backends::all() - Backends::VULKAN)
    })
}

fn find_adapter(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<wgpu::Adapter> {
    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: surface,
        ..Default::default()
    }))
    .context("no usable GPU found")
}
