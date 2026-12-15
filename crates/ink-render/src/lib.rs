//! GPU-Renderer für die Schreibfläche.
//!
//! Der Renderer hängt sich als `egui_wgpu`-Callback in den Renderpass von
//! egui. Fertige Striche einer Seite liegen in Blöcken (je bis zu 32 Striche
//! in Zeichenreihenfolge) als Vertex-/Indexbuffer auf der GPU. Ein Block wird
//! nur neu hochgeladen, wenn sich seine Revision ändert – beim Radieren also
//! nur der betroffene Bereich, nicht die ganze Seite. Textmarker liegen in einem eigenen Netz und
//! werden zuerst mit Minimum-Blending gezeichnet (Überlappungen dunkeln nicht
//! nach, die Schrift bleibt darüber sichtbar). Der gerade entstehende Strich („wet ink“) wird
//! jedes Frame separat hochgeladen und als Letztes gezeichnet.

use egui_wgpu::wgpu;
use egui_wgpu::wgpu::util::DeviceExt;
use egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};
use ink_core::tessellate::{LayeredMesh, Mesh};
use std::collections::HashMap;
use std::sync::Arc;

/// Multisampling, das auch in `eframe::NativeOptions::multisampling` gesetzt sein muss.
pub const MSAA_SAMPLES: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 2],
    color: [f32; 4],
    grain: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ViewUniform {
    origin: [f32; 2],
    zoom: f32,
    srgb_target: f32,
    canvas_size: [f32; 2],
    _pad: [f32; 2],
}

/// Abstand der Uniform-Einträge (Mindest-Alignment für dynamische Offsets).
const UNIFORM_STRIDE: u64 = 256;

/// Lage einer Seite auf der Zeichenfläche.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageView {
    /// Position der Seitenecke (0,0) relativ zur Zeichenfläche in egui-Punkten.
    pub origin: [f32; 2],
    /// egui-Punkte pro Seiten-Punkt.
    pub zoom: f32,
}

/// Ein Block fertiger Striche.
#[derive(Clone)]
pub struct ChunkDraw {
    /// Global eindeutiger Schlüssel des Blocks.
    pub key: u64,
    /// Ändert sich, sobald sich der Inhalt ändert; steuert den Upload.
    pub revision: u64,
    pub mesh: Arc<LayeredMesh>,
}

/// Eine sichtbare Seite im aktuellen Frame.
#[derive(Clone)]
pub struct PageDraw {
    /// Blöcke in Zeichenreihenfolge.
    pub chunks: Vec<ChunkDraw>,
    pub view: PageView,
}

/// Alles, was im aktuellen Frame auf die Zeichenfläche kommt.
#[derive(Clone)]
pub struct CanvasFrame {
    pub canvas_size: [f32; 2],
    pub pages: Vec<PageDraw>,
    /// Aktiver Strich (Mesh in Seitenkoordinaten) und die Seite, auf der er liegt.
    pub wet: Option<(Arc<LayeredMesh>, PageView)>,
}

impl CanvasFrame {
    /// Erzeugt den egui-Callback für das Rechteck der Zeichenfläche.
    #[must_use]
    pub fn into_paint_callback(self, rect: egui::Rect) -> egui::PaintCallback {
        egui_wgpu::Callback::new_paint_callback(rect, self)
    }
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
}

impl GpuMesh {
    fn upload(device: &wgpu::Device, mesh: &Mesh, label: &str) -> Option<Self> {
        if mesh.is_empty() {
            return None;
        }
        let verts: Vec<Vertex> = mesh
            .positions
            .iter()
            .zip(&mesh.colors)
            .zip(mesh.grain.iter().copied().chain(std::iter::repeat(0.0)))
            .map(|((&pos, &color), grain)| Vertex { pos, color, grain })
            .collect();
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let index_count = u32::try_from(mesh.indices.len()).ok()?;
        Some(Self {
            vertices,
            indices,
            index_count,
        })
    }
}

#[derive(Default)]
struct GpuLayers {
    highlight: Option<GpuMesh>,
    ink: Option<GpuMesh>,
}

impl GpuLayers {
    fn upload(device: &wgpu::Device, mesh: &LayeredMesh, label: &str) -> Self {
        Self {
            highlight: GpuMesh::upload(device, &mesh.highlight, label),
            ink: GpuMesh::upload(device, &mesh.ink, label),
        }
    }
}

struct GpuChunk {
    revision: u64,
    layers: GpuLayers,
}

/// GPU-Ressourcen, die eframe für uns aufbewahrt.
pub struct CanvasRenderer {
    pipeline: wgpu::RenderPipeline,
    highlight_pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    uniform_capacity: u64,
    bind_group: wgpu::BindGroup,
    srgb_target: bool,
    chunks: HashMap<u64, GpuChunk>,
    wet: GpuLayers,
    /// Reihenfolge der Blöcke im aktuellen Frame (Schlüssel, Uniform-Index der Seite).
    draw_list: Vec<(u64, u32)>,
    wet_uniform: Option<u32>,
}

impl CanvasRenderer {
    /// Registriert den Renderer bei eframe. Einmal beim Start aufrufen.
    pub fn register(render_state: &egui_wgpu::RenderState) {
        let renderer = Self::new(&render_state.device, render_state.target_format);
        render_state
            .renderer
            .write()
            .callback_resources
            .insert(renderer);
    }

    fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ink-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ink-view-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(
                        std::mem::size_of::<ViewUniform>() as u64
                    ),
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ink-pipeline-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let make_pipeline = |label: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4, 2 => Float32],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, ..Default::default() },
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make_pipeline(
            "ink-pipeline",
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        );
        // Minimum je Farbkanal: wie ein echter Textmarker, ohne Nachdunkeln bei Überlappung.
        let min = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Min,
        };
        let max = wgpu::BlendComponent {
            operation: wgpu::BlendOperation::Max,
            ..min
        };
        let highlight_pipeline = make_pipeline(
            "ink-highlight-pipeline",
            wgpu::BlendState {
                color: min,
                alpha: max,
            },
        );
        let uniform_capacity = 16;
        let (uniforms, bind_group) =
            Self::create_uniforms(device, &bind_group_layout, uniform_capacity);
        Self {
            pipeline,
            highlight_pipeline,
            bind_group_layout,
            uniforms,
            uniform_capacity,
            bind_group,
            srgb_target: target_format.is_srgb(),
            chunks: HashMap::new(),
            wet: GpuLayers::default(),
            draw_list: Vec::new(),
            wet_uniform: None,
        }
    }

    fn create_uniforms(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        capacity: u64,
    ) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ink-view-uniforms"),
            size: capacity * UNIFORM_STRIDE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ink-view-bind-group"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: wgpu::BufferSize::new(std::mem::size_of::<ViewUniform>() as u64),
                }),
            }],
        });
        (buffer, bind_group)
    }

    fn uniform(&self, view: PageView, canvas_size: [f32; 2]) -> ViewUniform {
        ViewUniform {
            origin: view.origin,
            zoom: view.zoom,
            srgb_target: if self.srgb_target { 1.0 } else { 0.0 },
            canvas_size: [canvas_size[0].max(1.0), canvas_size[1].max(1.0)],
            _pad: [0.0; 2],
        }
    }

    fn prepare_frame(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &CanvasFrame) {
        // Blöcke, die nicht mehr sichtbar sind, freigeben.
        let visible: std::collections::HashSet<u64> = frame
            .pages
            .iter()
            .flat_map(|p| p.chunks.iter().map(|c| c.key))
            .collect();
        self.chunks.retain(|k, _| visible.contains(k));

        for chunk in frame.pages.iter().flat_map(|p| &p.chunks) {
            let stale = self
                .chunks
                .get(&chunk.key)
                .is_none_or(|g| g.revision != chunk.revision);
            if stale {
                let layers = GpuLayers::upload(device, &chunk.mesh, "ink-chunk");
                self.chunks.insert(
                    chunk.key,
                    GpuChunk {
                        revision: chunk.revision,
                        layers,
                    },
                );
            }
        }
        self.wet = frame
            .wet
            .as_ref()
            .map(|(m, _)| GpuLayers::upload(device, m, "ink-wet"))
            .unwrap_or_default();

        let needed = frame.pages.len() as u64 + 1;
        if needed > self.uniform_capacity {
            self.uniform_capacity = needed.next_power_of_two();
            let (b, g) =
                Self::create_uniforms(device, &self.bind_group_layout, self.uniform_capacity);
            self.uniforms = b;
            self.bind_group = g;
        }

        let mut data = vec![0u8; (needed * UNIFORM_STRIDE) as usize];
        let mut write = |slot: u32, u: ViewUniform| {
            let start = slot as usize * UNIFORM_STRIDE as usize;
            let bytes = bytemuck::bytes_of(&u);
            if let Some(dst) = data.get_mut(start..start + bytes.len()) {
                dst.copy_from_slice(bytes);
            }
        };
        self.draw_list.clear();
        let mut slot = 0u32;
        for page in &frame.pages {
            write(slot, self.uniform(page.view, frame.canvas_size));
            self.draw_list
                .extend(page.chunks.iter().map(|c| (c.key, slot)));
            slot += 1;
        }
        self.wet_uniform = frame.wet.as_ref().map(|(_, view)| {
            write(slot, self.uniform(*view, frame.canvas_size));
            slot
        });
        queue.write_buffer(&self.uniforms, 0, &data);
    }

    fn draw<'a>(&self, pass: &mut wgpu::RenderPass<'a>, mesh: &GpuMesh, slot: u32) {
        let offset = slot * UNIFORM_STRIDE as u32;
        pass.set_bind_group(0, &self.bind_group, &[offset]);
        pass.set_vertex_buffer(0, mesh.vertices.slice(..));
        pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..mesh.index_count, 0, 0..1);
    }
}

impl CallbackTrait for CanvasFrame {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(r) = resources.get_mut::<CanvasRenderer>() {
            r.prepare_frame(device, queue, self);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Some(r) = resources.get::<CanvasRenderer>() else {
            return;
        };
        // 1. Textmarker (unter der Schrift), 2. Tinte, 3. aktiver Strich.
        pass.set_pipeline(&r.highlight_pipeline);
        for (key, slot) in &r.draw_list {
            if let Some(mesh) = r.chunks.get(key).and_then(|p| p.layers.highlight.as_ref()) {
                r.draw(pass, mesh, *slot);
            }
        }
        if let (Some(mesh), Some(slot)) = (&r.wet.highlight, r.wet_uniform) {
            r.draw(pass, mesh, slot);
        }
        pass.set_pipeline(&r.pipeline);
        for (key, slot) in &r.draw_list {
            if let Some(mesh) = r.chunks.get(key).and_then(|p| p.layers.ink.as_ref()) {
                r.draw(pass, mesh, *slot);
            }
        }
        if let (Some(mesh), Some(slot)) = (&r.wet.ink, r.wet_uniform) {
            r.draw(pass, mesh, slot);
        }
    }
}
