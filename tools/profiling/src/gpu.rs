use std::{
    error::Error,
    time::{Duration, Instant},
};

use egui::{FullOutput, Pos2, Rect, Vec2};
use egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor, wgpu};
use pautinka_test_support::cpu::CpuUiHarness;

pub const SIZE: [u32; 2] = [1440, 1000];
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Общий жизненный цикл текстур и команд GPU; UI использует тот же harness, что и CPU-сценарии.
pub struct GpuUiHarness {
    pub ui: CpuUiHarness,
    pub renderer: Renderer,
    screen: ScreenDescriptor,
}

impl GpuUiHarness {
    pub fn new(device: &wgpu::Device) -> Self {
        let options = RendererOptions::default();
        let ui = CpuUiHarness::default();
        pautinka_egui::wgpu::install(ui.context(), device, FORMAT, &options);
        Self {
            ui,
            renderer: Renderer::new(device, FORMAT, options),
            screen: ScreenDescriptor {
                size_in_pixels: SIZE,
                pixels_per_point: 1.0,
            },
        }
    }

    /// `None` подготавливает и загружает буферы без растеризации, сохраняя порядок завершения callbacks.
    pub fn submit(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mut output: FullOutput,
        target: Option<&wgpu::TextureView>,
        start: Instant,
    ) -> Result<FrameSample, wgpu::PollError> {
        let tessellation = Instant::now();
        let jobs = self
            .ui
            .context()
            .tessellate(output.shapes, output.pixels_per_point);
        let tessellation = tessellation.elapsed();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        for (id, deltas) in &output.textures_delta.set {
            for delta in deltas {
                self.renderer.update_texture(device, queue, *id, delta);
            }
        }
        let extra = self
            .renderer
            .update_buffers(device, queue, &mut encoder, &jobs, &self.screen);
        if let Some(target) = target {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            self.renderer
                .render(&mut pass.forget_lifetime(), &jobs, &self.screen);
        }
        let submission = queue.submit(extra.into_iter().chain([encoder.finish()]));
        let submit = start.elapsed();
        let result = device.poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: None,
        });
        let complete = start.elapsed();
        for id in &output.textures_delta.free {
            self.renderer.free_texture(id);
        }
        output.textures_delta.clear();
        result?;
        Ok(FrameSample {
            submit,
            complete,
            tessellation,
            has_callback: jobs
                .iter()
                .any(|job| matches!(job.primitive, egui::epaint::Primitive::Callback(_))),
        })
    }
}
pub struct FrameSample {
    pub submit: Duration,
    pub complete: Duration,
    pub tessellation: Duration,
    pub has_callback: bool,
}

pub fn device() -> Result<(wgpu::Device, wgpu::Queue), Box<dyn Error>> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))?;
    let info = adapter.get_info();
    eprintln!("{} ({:?})", info.name, info.backend);
    Ok(pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor::default()),
    )?)
}

pub fn viewport() -> Rect {
    Rect::from_min_size(Pos2::ZERO, Vec2::new(SIZE[0] as f32, SIZE[1] as f32))
}

