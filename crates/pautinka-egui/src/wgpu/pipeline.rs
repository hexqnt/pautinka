use std::{
    ops::Range,
    sync::{Arc, Weak},
};

use bytemuck::{Pod, Zeroable};
use egui::{Vec2, epaint::PaintCallbackInfo};
use egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor, wgpu};

use super::{Config, Instance, SpareInstances};

pub(super) struct Batch {
    pub(super) frame: Arc<Frame>,
    pub(super) range: Range<usize>,
    pub(super) vertices: u32,
}

impl CallbackTrait for Batch {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        callbacks: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let resources = callbacks
            .entry::<Resources>()
            .or_insert_with(|| Resources::new(device, self.frame.config));
        if resources.slot(&self.frame).is_none() {
            resources.upload(&self.frame, device, queue);
        }
        Vec::new()
    }

    fn finish_prepare(
        &self,
        _: &wgpu::Device,
        _: &wgpu::Queue,
        _: &mut wgpu::CommandEncoder,
        callbacks: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(resources) = callbacks.get_mut::<Resources>() {
            // Все холсты уже загрузили данные: свободные слоты больше не понадобятся в этом кадре.
            resources.slots.retain(|slot| slot.owner.strong_count() > 0);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _: PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        callbacks: &CallbackResources,
    ) {
        if let Some(resources) = callbacks.get::<Resources>()
            && let Some(slot) = resources.slot(&self.frame)
        {
            pass.set_pipeline(&resources.pipeline);
            pass.set_bind_group(0, &slot.uniforms, &[]);
            let start = self.range.start as u64 * Instance::STRIDE;
            let end = self.range.end as u64 * Instance::STRIDE;
            pass.set_vertex_buffer(0, slot.instances.slice(start..end));
            pass.draw(0..self.vertices, 0..self.range.len() as u32);
        }
    }
}

pub(super) struct Frame {
    config: Config,
    instances: Vec<Instance>,
    uniforms: Uniforms,
    spare: Weak<SpareInstances>,
}

impl Frame {
    pub(super) fn new(
        config: Config,
        instances: Vec<Instance>,
        size: Vec2,
        feather: f32,
        spare: Weak<SpareInstances>,
    ) -> Self {
        Self {
            config,
            instances,
            uniforms: Uniforms {
                scale: [2.0 / size.x, -2.0 / size.y],
                feather,
                padding: 0.0,
            },
            spare,
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        // Callback владеет данными до конца чтения; после сильного уменьшения нагрузки освобождаем большой буфер.
        if self.instances.len() >= self.instances.capacity() / 4
            && let Some(spare) = self.spare.upgrade()
            && let Ok(mut spare) = spare.lock()
            && spare.capacity() < self.instances.capacity()
        {
            self.instances.clear();
            *spare = std::mem::take(&mut self.instances);
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    scale: [f32; 2],
    feather: f32,
    padding: f32,
}

struct Slot {
    owner: Weak<Frame>,
    instances: wgpu::Buffer,
    uniform_buffer: wgpu::Buffer,
    uniforms: wgpu::BindGroup,
}

struct Resources {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    slots: Vec<Slot>,
}

impl Resources {
    const UNIFORM_SIZE: u64 = size_of::<Uniforms>() as u64;

    fn new(device: &wgpu::Device, config: Config) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("shapes.wgsl"));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Pautinka graph uniforms"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(Self::UNIFORM_SIZE),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Pautinka graph pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Pautinka graph shapes"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: Instance::STRIDE,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4, 1 => Float32x4, 2 => Float32,
                        3 => Uint32, 4 => Unorm8x4, 5 => Unorm8x4
                    ],
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: config.depth.map(|format| wgpu::DepthStencilState {
                format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: config.samples,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(if config.format.is_srgb() {
                    "fs_srgb"
                } else {
                    "fs_main"
                }),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            layout,
            slots: Vec::new(),
        }
    }

    fn slot(&self, frame: &Frame) -> Option<&Slot> {
        self.slots
            .iter()
            .find(|slot| std::ptr::eq(slot.owner.as_ptr(), frame))
    }

    fn upload(&mut self, frame: &Arc<Frame>, device: &wgpu::Device, queue: &wgpu::Queue) {
        let bytes = bytemuck::cast_slice(frame.instances.as_slice());
        let size = bytes.len() as u64;
        let create_buffer = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Pautinka graph instances"),
                size: size
                    .next_power_of_two()
                    .min(frame.config.max_instances as u64 * Instance::STRIDE),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        // Все callbacks одного холста разделяют загрузку. Свободный слот переиспользуется
        // после снятия предыдущих callbacks, запись в очередь сохраняет порядок команд GPU.
        let slot = if let Some(slot) = self
            .slots
            .iter_mut()
            .find(|slot| slot.owner.strong_count() == 0)
        {
            if slot.instances.size() < size || slot.instances.size() / 4 > size {
                slot.instances = create_buffer();
            }
            slot
        } else {
            let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Pautinka graph transform"),
                size: Self::UNIFORM_SIZE,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let uniforms = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Pautinka graph uniforms"),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                }],
            });
            self.slots.push_mut(Slot {
                owner: Weak::new(),
                instances: create_buffer(),
                uniform_buffer,
                uniforms,
            })
        };
        slot.owner = Arc::downgrade(frame);
        queue.write_buffer(&slot.instances, 0, bytes);
        queue.write_buffer(&slot.uniform_buffer, 0, bytemuck::bytes_of(&frame.uniforms));
    }
}
#[cfg(feature = "geometry-probe")]
pub(crate) fn storage(callbacks: &CallbackResources) -> crate::geometry_probe::WgpuStorage {
    callbacks
        .get::<Resources>()
        .map_or_default(|resources| crate::geometry_probe::WgpuStorage {
            slots: resources.slots.len(),
            bytes: resources
                .slots
                .iter()
                .map(|slot| slot.instances.size())
                .sum(),
        })
}

