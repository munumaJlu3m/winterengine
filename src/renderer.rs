use crate::entities::{GameState, TimeOfDay};
use crate::math::{camera_forward, look_basis, view_proj, Frustum};
use crate::mesh_dynamic::{build_dynamic_mesh, build_particles_mesh, build_viewmodel_mesh};
use crate::mesher::{build_sector_mesh, VoxelVertex};
use crate::settings::GraphicsSettings;
use crate::tracks::{TrackMap, TRACK_RES, TRACK_TILE, TRACK_TILES};
use crate::ui::{FontAtlas, UiVertex, ATLAS_H, ATLAS_W};
use crate::voxel::{
    sector_idx, VoxelWorld, CHUNK_SIZE, SECTOR_CHUNKS, SECTORS_X, SECTORS_Z, VOX_SIZE, WORLD_METERS_Y,
};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::path::Path;
use wgpu::util::DeviceExt;

const MAX_LIGHTS: usize = 24;
const SHADOW_SIZE: u32 = 2048;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlobalsUniform {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    sun_vp: [[f32; 4]; 4],
    cam_pos: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    sky_zenith: [f32; 4],
    sky_horizon: [f32; 4], // w = night_amt (0..1)
    params: [f32; 4],
    fx0: [f32; 4],
    fx1: [f32; 4], // w = encode_srgb fallback
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuLight {
    pos_radius: [f32; 4],
    color_intensity: [f32; 4],
    dir_cone: [f32; 4],
    flags: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LightUniform {
    lights: [GpuLight; MAX_LIGHTS],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BloomParams {
    dir: [f32; 4],
}

struct SectorGpu {
    opaque_vb: Option<wgpu::Buffer>,
    opaque_vb_cap: usize,
    opaque_ib: Option<wgpu::Buffer>,
    opaque_ib_cap: usize,
    opaque_count: u32,
    glass_vb: Option<wgpu::Buffer>,
    glass_vb_cap: usize,
    glass_ib: Option<wgpu::Buffer>,
    glass_ib_cap: usize,
    glass_count: u32,
    aabb_min: Vec3,
    aabb_max: Vec3,
    center: Vec3,
}

impl SectorGpu {
    fn empty(sx: usize, sz: usize) -> Self {
        let span = (SECTOR_CHUNKS * CHUNK_SIZE) as f32 * VOX_SIZE; // 16.0m
        let aabb_min = Vec3::new(sx as f32 * span, 0.0, sz as f32 * span);
        let aabb_max = Vec3::new((sx + 1) as f32 * span, WORLD_METERS_Y, (sz + 1) as f32 * span);
        let center = (aabb_min + aabb_max) * 0.5;
        Self {
            opaque_vb: None, opaque_vb_cap: 0, opaque_ib: None, opaque_ib_cap: 0, opaque_count: 0,
            glass_vb: None, glass_vb_cap: 0, glass_ib: None, glass_ib_cap: 0, glass_count: 0,
            aabb_min, aabb_max, center,
        }
    }
}

pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub width: u32,
    pub height: u32,
    output_format: wgpu::TextureFormat,
    output_is_srgb: bool,
    hdr_format: wgpu::TextureFormat,
    vsync: bool,

    surface: Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,

    hdr_tex: wgpu::Texture,
    hdr_view: wgpu::TextureView,
    depth_tex: wgpu::Texture,
    depth_view: wgpu::TextureView,
    shadow_view: wgpu::TextureView,
    bloom_a_tex: wgpu::Texture,
    bloom_a_view: wgpu::TextureView,
    bloom_b_tex: wgpu::Texture,
    bloom_b_view: wgpu::TextureView,

    track_tex: wgpu::Texture,
    linear_samp: wgpu::Sampler,

    globals_buf: wgpu::Buffer,
    lights_buf: wgpu::Buffer,
    bloom_h_buf: wgpu::Buffer,
    bloom_v_buf: wgpu::Buffer,

    sky_pipeline: wgpu::RenderPipeline,
    sky_bg: wgpu::BindGroup,

    shadow_pipeline: wgpu::RenderPipeline,
    shadow_bg: wgpu::BindGroup,

    opaque_pipeline: wgpu::RenderPipeline,
    glass_pipeline: wgpu::RenderPipeline,
    voxel_bg: wgpu::BindGroup,

    bloom_bright_pipeline: wgpu::RenderPipeline,
    bloom_blur_pipeline: wgpu::RenderPipeline,
    bloom_bgl: wgpu::BindGroupLayout,
    bloom_bright_bg: wgpu::BindGroup,
    bloom_h_bg: wgpu::BindGroup,
    bloom_v_bg: wgpu::BindGroup,

    post_pipeline: wgpu::RenderPipeline,
    post_bgl: wgpu::BindGroupLayout,
    post_bg: wgpu::BindGroup,

    ui_pipeline: wgpu::RenderPipeline,
    ui_bg: wgpu::BindGroup,
    pub font: FontAtlas,
    ui_vb: wgpu::Buffer,
    ui_vb_cap: usize,

    dyn_vb: wgpu::Buffer,
    dyn_ib: wgpu::Buffer,
    dyn_vb_cap: usize,
    dyn_ib_cap: usize,

    vm_vb: wgpu::Buffer,
    vm_ib: wgpu::Buffer,
    vm_vb_cap: usize,
    vm_ib_cap: usize,

    part_vb: wgpu::Buffer,
    part_ib: wgpu::Buffer,
    part_vb_cap: usize,
    part_ib_cap: usize,

    sectors: Vec<SectorGpu>,
    scratch_dv: Vec<VoxelVertex>,
    scratch_di: Vec<u32>,
    scratch_vmv: Vec<VoxelVertex>,
    scratch_vmi: Vec<u32>,
    scratch_pv: Vec<VoxelVertex>,
    scratch_pi: Vec<u32>,
    draw_distance: f32,
    shadow_enabled: bool,
    shadow_cull_dist: f32,
    #[allow(dead_code)]
    pub backend_info: String,
}

impl Renderer {
    pub fn new(window: Option<std::sync::Arc<winit::window::Window>>, width: u32, height: u32, vsync: bool) -> Self {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN | wgpu::Backends::GL | wgpu::Backends::DX12 | wgpu::Backends::METAL,
            ..Default::default()
        });
        let surface = window.map(|w| instance.create_surface(w).expect("create surface"));

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface.as_ref(),
            force_fallback_adapter: false,
        }))
        .or_else(|| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: surface.as_ref(),
                force_fallback_adapter: true,
            }))
        })
        .expect("no GPU adapter found");

        let info = adapter.get_info();
        let backend_info = format!("{:?} - {}", info.backend, info.name);
        println!("[winterengine] GPU adapter: {}", backend_info);

        // Safe minimal limits resolved against adapter (works reliably on older/mobile/integrated GPUs)
        let req_limits = wgpu::Limits::default().using_resolution(adapter.limits());
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("winterengine-device"),
                required_features: wgpu::Features::empty(),
                required_limits: req_limits,
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .expect("request_device failed");

        let output_format = if let Some(ref s) = surface {
            let caps = s.get_capabilities(&adapter);
            caps.formats.iter().copied().find(|f| f.is_srgb()).unwrap_or(caps.formats[0])
        } else {
            wgpu::TextureFormat::Rgba8UnormSrgb
        };
        let output_is_srgb = output_format.is_srgb();

        let present_mode = if vsync { wgpu::PresentMode::Fifo } else { wgpu::PresentMode::AutoNoVsync };
        let surface_config = surface.as_ref().map(|s| {
            let cfg = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: output_format,
                width: width.max(1),
                height: height.max(1),
                present_mode,
                alpha_mode: wgpu::CompositeAlphaMode::Auto,
                view_formats: vec![],
                desired_maximum_frame_latency: 2,
            };
            s.configure(&device, &cfg);
            cfg
        });

        let hdr_format = wgpu::TextureFormat::Rgba16Float;

        let linear_samp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear-samp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sun-shadow-map"),
            size: wgpu::Extent3d { width: SHADOW_SIZE, height: SHADOW_SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_samp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow-pcf-samp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let track_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("track-map-2d"),
            size: wgpu::Extent3d { width: TRACK_RES as u32, height: TRACK_RES as u32, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let track_view = track_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let globals_zero = GlobalsUniform {
            view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            sun_vp: Mat4::IDENTITY.to_cols_array_2d(),
            cam_pos: [0.0; 4],
            sun_dir: [0.0, 1.0, 0.0, 1.0],
            sun_color: [1.0; 4],
            sky_zenith: [0.04, 0.09, 0.24, 0.004],
            sky_horizon: [0.18, 0.25, 0.42, 0.0],
            params: [0.0; 4],
            fx0: [0.24, 1.14, 1.06, 1.02],
            fx1: [0.18, 2.0, 300.0, 0.0],
        };
        let globals_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("globals-buf"),
            contents: bytemuck::bytes_of(&globals_zero),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let lights_zero = LightUniform {
            lights: [GpuLight { pos_radius: [0.0; 4], color_intensity: [0.0; 4], dir_cone: [0.0, 0.0, 0.0, -1.0], flags: [0.0; 4] }; MAX_LIGHTS],
        };
        let lights_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("lights-buf"),
            contents: bytemuck::bytes_of(&lights_zero),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let bw = (width / 2).max(1);
        let bh = (height / 2).max(1);
        let bloom_h_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("bloom-h-buf"),
            contents: bytemuck::bytes_of(&BloomParams { dir: [1.0 / bw as f32, 0.0, 1.80, 1.0] }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bloom_v_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("bloom-v-buf"),
            contents: bytemuck::bytes_of(&BloomParams { dir: [0.0, 1.0 / bh as f32, 1.80, 1.0] }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let (hdr_tex, hdr_view, depth_tex, depth_view, bloom_a_tex, bloom_a_view, bloom_b_tex, bloom_b_view) =
            create_render_targets(&device, width, height, hdr_format);

        let sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sky-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/sky.wgsl").into()),
        });
        let voxel_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/voxel.wgsl").into()),
        });
        let bloom_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bloom-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/bloom.wgsl").into()),
        });
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/post.wgsl").into()),
        });
        let ui_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/ui.wgsl").into()),
        });

        let sky_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sky-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None,
            }],
        });
        let sky_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky-bg"), layout: &sky_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals_buf.as_entire_binding() }],
        });
        let sky_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("sky-pl"), bind_group_layouts: &[&sky_bgl], push_constant_ranges: &[] });
        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky-pipe"), layout: Some(&sky_pl),
            vertex: wgpu::VertexState { module: &sky_shader, entry_point: Some("vs_main"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &sky_shader, entry_point: Some("fs_main"), targets: &[Some(wgpu::ColorTargetState { format: hdr_format, blend: None, write_mask: wgpu::ColorWrites::ALL })], compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None, multisample: wgpu::MultisampleState::default(), multiview: None, cache: None,
        });

        let vox_attribs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x4];
        let vox_vb_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<VoxelVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &vox_attribs,
        };

        let shadow_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0, visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None,
            }],
        });
        let shadow_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow-bg"), layout: &shadow_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals_buf.as_entire_binding() }],
        });
        let shadow_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("shadow-pl"), bind_group_layouts: &[&shadow_bgl], push_constant_ranges: &[] });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow-pipe"), layout: Some(&shadow_pl),
            vertex: wgpu::VertexState { module: &voxel_shader, entry_point: Some("vs_shadow"), buffers: &[vox_vb_layout.clone()], compilation_options: Default::default() },
            fragment: None,
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), front_face: wgpu::FrontFace::Ccw, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true, depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 1.5, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(), multiview: None, cache: None,
        });

        let voxel_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison), count: None },
                wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 5, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let voxel_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel-bg"), layout: &voxel_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: lights_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&shadow_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&shadow_samp) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&track_view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&linear_samp) },
            ],
        });
        let voxel_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("voxel-pl"), bind_group_layouts: &[&voxel_bgl], push_constant_ranges: &[] });

        let opaque_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel-opaque-pipe"), layout: Some(&voxel_pl),
            vertex: wgpu::VertexState { module: &voxel_shader, entry_point: Some("vs_main"), buffers: &[vox_vb_layout.clone()], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &voxel_shader, entry_point: Some("fs_main"), targets: &[Some(wgpu::ColorTargetState { format: hdr_format, blend: None, write_mask: wgpu::ColorWrites::ALL })], compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), front_face: wgpu::FrontFace::Ccw, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: true, depth_compare: wgpu::CompareFunction::Less, stencil: wgpu::StencilState::default(), bias: wgpu::DepthBiasState::default() }),
            multisample: wgpu::MultisampleState::default(), multiview: None, cache: None,
        });
        let glass_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel-glass-pipe"), layout: Some(&voxel_pl),
            vertex: wgpu::VertexState { module: &voxel_shader, entry_point: Some("vs_main"), buffers: &[vox_vb_layout], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &voxel_shader, entry_point: Some("fs_main"), targets: &[Some(wgpu::ColorTargetState { format: hdr_format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })], compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: false, depth_compare: wgpu::CompareFunction::Less, stencil: wgpu::StencilState::default(), bias: wgpu::DepthBiasState::default() }),
            multisample: wgpu::MultisampleState::default(), multiview: None, cache: None,
        });

        let bloom_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bloom-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let bloom_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("bloom-pl"), bind_group_layouts: &[&bloom_bgl], push_constant_ranges: &[] });
        let bloom_bright_pipeline = make_fs_pipeline(&device, &bloom_pl, &bloom_shader, "fs_bright", hdr_format, "bloom-bright");
        let bloom_blur_pipeline = make_fs_pipeline(&device, &bloom_pl, &bloom_shader, "fs_blur", hdr_format, "bloom-blur");
        let (bloom_bright_bg, bloom_h_bg, bloom_v_bg) = make_bloom_bgs(&device, &bloom_bgl, &hdr_view, &bloom_a_view, &bloom_b_view, &linear_samp, &bloom_h_buf, &bloom_v_buf);

        let post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let post_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("post-pl"), bind_group_layouts: &[&post_bgl], push_constant_ranges: &[] });
        let post_pipeline = make_fs_pipeline(&device, &post_pl, &post_shader, "fs_main", output_format, "post-pipe");
        let post_bg = make_post_bg(&device, &post_bgl, &hdr_view, &bloom_a_view, &linear_samp, &globals_buf);

        let font = FontAtlas::load_embedded();
        let font_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("font-atlas"),
            size: wgpu::Extent3d { width: ATLAS_W as u32, height: ATLAS_H as u32, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &font_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &font.pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(ATLAS_W as u32), rows_per_image: Some(ATLAS_H as u32) },
            wgpu::Extent3d { width: ATLAS_W as u32, height: ATLAS_H as u32, depth_or_array_layers: 1 },
        );
        let font_view = font_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let ui_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let ui_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui-bg"), layout: &ui_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&font_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&linear_samp) },
            ],
        });
        let ui_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("ui-pl"), bind_group_layouts: &[&ui_bgl], push_constant_ranges: &[] });
        let ui_attribs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4];
        let ui_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui-pipe"), layout: Some(&ui_pl),
            vertex: wgpu::VertexState {
                module: &ui_shader, entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<UiVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &ui_attribs }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &ui_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState { format: output_format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None, multisample: wgpu::MultisampleState::default(), multiview: None, cache: None,
        });

        let ui_vb_cap = 65536;
        let ui_vb = device.create_buffer(&wgpu::BufferDescriptor { label: Some("ui-vb"), size: (ui_vb_cap * std::mem::size_of::<UiVertex>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let dyn_vb_cap = 65536;
        let dyn_ib_cap = 98304;
        let dyn_vb = device.create_buffer(&wgpu::BufferDescriptor { label: Some("dyn-vb"), size: (dyn_vb_cap * std::mem::size_of::<VoxelVertex>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let dyn_ib = device.create_buffer(&wgpu::BufferDescriptor { label: Some("dyn-ib"), size: (dyn_ib_cap * std::mem::size_of::<u32>()) as u64, usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });

        let vm_vb_cap = 4096;
        let vm_ib_cap = 6144;
        let vm_vb = device.create_buffer(&wgpu::BufferDescriptor { label: Some("vm-vb"), size: (vm_vb_cap * std::mem::size_of::<VoxelVertex>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let vm_ib = device.create_buffer(&wgpu::BufferDescriptor { label: Some("vm-ib"), size: (vm_ib_cap * std::mem::size_of::<u32>()) as u64, usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });

        let part_vb_cap = 8192;
        let part_ib_cap = 12288;
        let part_vb = device.create_buffer(&wgpu::BufferDescriptor { label: Some("part-vb"), size: (part_vb_cap * std::mem::size_of::<VoxelVertex>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let part_ib = device.create_buffer(&wgpu::BufferDescriptor { label: Some("part-ib"), size: (part_ib_cap * std::mem::size_of::<u32>()) as u64, usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });

        let mut sectors = Vec::with_capacity(SECTORS_X * SECTORS_Z);
        for sz in 0..SECTORS_Z {
            for sx in 0..SECTORS_X {
                sectors.push(SectorGpu::empty(sx, sz));
            }
        }

        Self {
            device, queue, width, height, output_format, output_is_srgb, hdr_format, vsync,
            surface, surface_config, hdr_tex, hdr_view, depth_tex, depth_view, shadow_view,
            bloom_a_tex, bloom_a_view, bloom_b_tex, bloom_b_view, track_tex, linear_samp,
            globals_buf, lights_buf, bloom_h_buf, bloom_v_buf,
            sky_pipeline, sky_bg, shadow_pipeline, shadow_bg, opaque_pipeline, glass_pipeline, voxel_bg,
            bloom_bright_pipeline, bloom_blur_pipeline, bloom_bgl, bloom_bright_bg, bloom_h_bg, bloom_v_bg,
            post_pipeline, post_bgl, post_bg, ui_pipeline, ui_bg, font, ui_vb, ui_vb_cap,
            dyn_vb, dyn_ib, dyn_vb_cap, dyn_ib_cap,
            vm_vb, vm_ib, vm_vb_cap, vm_ib_cap,
            part_vb, part_ib, part_vb_cap, part_ib_cap,
            sectors,
            scratch_dv: Vec::with_capacity(16384), scratch_di: Vec::with_capacity(24576),
            scratch_vmv: Vec::with_capacity(1024), scratch_vmi: Vec::with_capacity(1536),
            scratch_pv: Vec::with_capacity(4096), scratch_pi: Vec::with_capacity(6144),
            draw_distance: 300.0, shadow_enabled: true, shadow_cull_dist: 175.0, backend_info,
        }
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        if self.vsync == vsync {
            return;
        }
        self.vsync = vsync;
        if let (Some(ref s), Some(ref mut cfg)) = (&self.surface, &mut self.surface_config) {
            cfg.present_mode = if vsync { wgpu::PresentMode::Fifo } else { wgpu::PresentMode::AutoNoVsync };
            s.configure(&self.device, cfg);
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 || (width == self.width && height == self.height) {
            return;
        }
        self.width = width;
        self.height = height;
        if let (Some(ref s), Some(ref mut cfg)) = (&self.surface, &mut self.surface_config) {
            cfg.width = width;
            cfg.height = height;
            s.configure(&self.device, cfg);
        }
        let (ht, hv, dt, dv, ba, bav, bb, bbv) = create_render_targets(&self.device, width, height, self.hdr_format);
        self.hdr_tex = ht; self.hdr_view = hv; self.depth_tex = dt; self.depth_view = dv;
        self.bloom_a_tex = ba; self.bloom_a_view = bav; self.bloom_b_tex = bb; self.bloom_b_view = bbv;
        let bw = (width / 2).max(1);
        let bh = (height / 2).max(1);
        self.queue.write_buffer(&self.bloom_h_buf, 0, bytemuck::bytes_of(&BloomParams { dir: [1.0 / bw as f32, 0.0, 1.80, 1.0] }));
        self.queue.write_buffer(&self.bloom_v_buf, 0, bytemuck::bytes_of(&BloomParams { dir: [0.0, 1.0 / bh as f32, 1.80, 1.0] }));
        let (bbg, bhg, bvg) = make_bloom_bgs(&self.device, &self.bloom_bgl, &self.hdr_view, &self.bloom_a_view, &self.bloom_b_view, &self.linear_samp, &self.bloom_h_buf, &self.bloom_v_buf);
        self.bloom_bright_bg = bbg; self.bloom_h_bg = bhg; self.bloom_v_bg = bvg;
        self.post_bg = make_post_bg(&self.device, &self.post_bgl, &self.hdr_view, &self.bloom_a_view, &self.linear_samp, &self.globals_buf);
    }

    pub fn sync_world(&mut self, world: &mut VoxelWorld, tracks: &mut TrackMap, flush_all: bool) {
        // §5.7 optimization: upload ONLY dirty 128x128 TrackMap tiles!
        if tracks.any_dirty {
            let full_bpr = TRACK_RES * 4;
            let tile_row_bytes = TRACK_TILE * 4;
            let mut tile_buf = vec![0u8; TRACK_TILE * tile_row_bytes];
            for ty in 0..TRACK_TILES {
                for tx in 0..TRACK_TILES {
                    let tid = ty * TRACK_TILES + tx;
                    if !tracks.dirty_tiles[tid] {
                        continue;
                    }
                    tracks.dirty_tiles[tid] = false;
                    let py0 = ty * TRACK_TILE;
                    let px0 = tx * TRACK_TILE;
                    for r in 0..TRACK_TILE {
                        let src = (py0 + r) * full_bpr + px0 * 4;
                        let dst = r * tile_row_bytes;
                        tile_buf[dst..dst + tile_row_bytes].copy_from_slice(&tracks.data[src..src + tile_row_bytes]);
                    }
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.track_tex,
                            mip_level: 0,
                            origin: wgpu::Origin3d { x: px0 as u32, y: py0 as u32, z: 0 },
                            aspect: wgpu::TextureAspect::All,
                        },
                        &tile_buf,
                        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(tile_row_bytes as u32), rows_per_image: Some(TRACK_TILE as u32) },
                        wgpu::Extent3d { width: TRACK_TILE as u32, height: TRACK_TILE as u32, depth_or_array_layers: 1 },
                    );
                }
            }
            tracks.any_dirty = false;
        }

        // §5.2: cap runtime per-frame sector rebuilds to 8 (flush all on cold load / screenshots!)
        let mut dirty_list = Vec::new();
        for sz in 0..SECTORS_Z {
            for sx in 0..SECTORS_X {
                let idx = sector_idx(sx, sz);
                if world.dirty_sectors[idx] {
                    dirty_list.push((idx, sx, sz));
                }
            }
        }
        if dirty_list.is_empty() {
            return;
        }
        let budget = if flush_all || dirty_list.len() >= 36 { dirty_list.len() } else { 8 };
        dirty_list.truncate(budget);
        for &(idx, _, _) in &dirty_list {
            world.dirty_sectors[idx] = false;
        }

        let thread_count = if dirty_list.len() >= 12 { 6.min(dirty_list.len()) } else { 1 };
        let built: Vec<(usize, Vec<VoxelVertex>, Vec<u32>, Vec<VoxelVertex>, Vec<u32>)> = if thread_count == 1 {
            dirty_list
                .iter()
                .map(|&(idx, sx, sz)| {
                    let (mut ov, mut oi, mut gv, mut gi) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                    build_sector_mesh(world, sx, sz, &mut ov, &mut oi, &mut gv, &mut gi);
                    (idx, ov, oi, gv, gi)
                })
                .collect()
        } else {
            let chunk_n = (dirty_list.len() + thread_count - 1) / thread_count;
            let world_ref: &VoxelWorld = world;
            std::thread::scope(|s| {
                let handles: Vec<_> = dirty_list
                    .chunks(chunk_n)
                    .map(|slice| {
                        s.spawn(move || {
                            slice
                                .iter()
                                .map(|&(idx, sx, sz)| {
                                    let (mut ov, mut oi, mut gv, mut gi) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                                    build_sector_mesh(world_ref, sx, sz, &mut ov, &mut oi, &mut gv, &mut gi);
                                    (idx, ov, oi, gv, gi)
                                })
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
            })
        };

        // §5.3: reuse existing GPU vertex/index buffers whenever capacity suffices!
        for (idx, ov, oi, gv, gi) in built {
            let sg = &mut self.sectors[idx];
            upload_sector_buf(&self.device, &self.queue, &mut sg.opaque_vb, &mut sg.opaque_vb_cap, bytemuck::cast_slice(&ov), wgpu::BufferUsages::VERTEX, "sec-ovb");
            upload_sector_buf(&self.device, &self.queue, &mut sg.opaque_ib, &mut sg.opaque_ib_cap, bytemuck::cast_slice(&oi), wgpu::BufferUsages::INDEX, "sec-oib");
            sg.opaque_count = oi.len() as u32;

            upload_sector_buf(&self.device, &self.queue, &mut sg.glass_vb, &mut sg.glass_vb_cap, bytemuck::cast_slice(&gv), wgpu::BufferUsages::VERTEX, "sec-gvb");
            upload_sector_buf(&self.device, &self.queue, &mut sg.glass_ib, &mut sg.glass_ib_cap, bytemuck::cast_slice(&gi), wgpu::BufferUsages::INDEX, "sec-gib");
            sg.glass_count = gi.len() as u32;
        }
    }

    pub fn active_camera(world: &VoxelWorld, state: &GameState) -> (Vec3, Vec3, bool) {
        if state.photo_mode {
            let fwd = camera_forward(state.photo_yaw, state.photo_pitch);
            return (state.photo_pos, fwd, false);
        }
        if let Some(vid) = state.player.in_vehicle {
            if let Some(v) = state.vehicles.iter().find(|v| v.id == vid) {
                let fwd = v.forward();
                let vel_dir = if v.speed.abs() > 2.5 { v.vel.normalize_or_zero() * v.speed.signum() } else { fwd };
                let smooth_dir = (fwd * 0.65 + vel_dir * 0.35).normalize_or_zero();
                let anchor = v.pos + Vec3::Y * 1.65;
                let desired = v.pos - smooth_dir * 6.4 + Vec3::Y * 2.85;
                // Medium #12 fix: chase camera raycast prevents clipping inside buildings!
                let to_cam = desired - anchor;
                let d_len = to_cam.length();
                let eye = if let Some(hit) = world.raycast(anchor, to_cam / d_len.max(0.01), d_len, true) {
                    anchor + (to_cam / d_len) * (hit.dist - 0.35).max(1.2)
                } else {
                    desired
                };
                let look_at = v.pos + fwd * 4.5 + Vec3::Y * 1.15;
                return (eye, (look_at - eye).normalize(), false);
            }
        }
        let fwd = camera_forward(state.player.yaw, state.player.pitch);
        let (_, r, u) = look_basis(fwd);
        let shake = state.screen_shake;
        // Medium #12 fix: camera-local right/up shake instead of world X/Y!
        let sx = (state.time * 47.0).sin() * shake * 0.055;
        let sy = (state.time * 61.0).cos() * shake * 0.045;
        let eye = state.player.eye_pos() + r * sx + u * sy;
        (eye, fwd, true)
    }

    fn atmosphere_params(state: &GameState, settings: &GraphicsSettings) -> (Vec3, f32, [f32; 3], f32, [f32; 3], [f32; 3], f32, f32, f32) {
        if state.auto_cycle_time {
            // Smooth continuous cycle across 0..1 (Day ~0.30, Dusk ~0.62, Night ~0.90)
            let ang = state.time_cycle_t * std::f32::consts::TAU;
            let elev = (ang - std::f32::consts::FRAC_PI_2).sin(); // +1 noon, -1 midnight
            let day_t = ((elev + 0.1) / 0.55).clamp(0.0, 1.0);
            let night_t = ((-elev + 0.08) / 0.45).clamp(0.0, 1.0);
            let sun_dir = Vec3::new(-0.55, elev.max(0.06), -0.72).normalize();
            let moon_dir = Vec3::new(0.45, (-elev).max(0.28), -0.68).normalize();
            let dir = if elev >= -0.04 { sun_dir } else { moon_dir };
            let lerp3 = |a: [f32; 3], b: [f32; 3], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
            let sun_col = lerp3(lerp3([1.0, 0.62, 0.34], [1.0, 0.96, 0.88], day_t), [0.44, 0.62, 0.94], night_t);
            let zen = lerp3(lerp3([0.032, 0.082, 0.24], [0.10, 0.29, 0.68], day_t), [0.008, 0.018, 0.06], night_t);
            let hor = lerp3(lerp3([0.18, 0.25, 0.42], [0.44, 0.60, 0.82], day_t), [0.028, 0.052, 0.125], night_t);
            let sun_i = (1.35 + day_t * 1.2) * (1.0 - night_t) + 0.42 * night_t;
            let amb = (0.48 + day_t * 0.22) * (1.0 - night_t) + 0.25 * night_t;
            let lamp_s = 1.32 * (1.0 - day_t) * (1.0 - night_t) + 0.08 * day_t + 1.85 * night_t;
            let fog_m = 1.0 * (1.0 - day_t) + 0.62 * day_t;
            return (dir, sun_i, sun_col, amb, zen, hor, (settings.fog_density * fog_m).clamp(0.0, 0.03), night_t, lamp_s);
        }

        // H16 fix: read atmosphere from state.time_of_day (preserved across save loads!)
        let (sun_dir, sun_intensity, sun_color, ambient_scale, sky_zenith, sky_horizon, tod_fog_mul, night_amt, lamp_scale) = match state.time_of_day {
            TimeOfDay::Dusk => (Vec3::new(-0.58, 0.28, -0.76).normalize(), 1.38, [1.00, 0.64, 0.36], 0.48, [0.032, 0.082, 0.24], [0.18, 0.25, 0.42], 1.0, 0.0, 1.35),
            TimeOfDay::Day => (Vec3::new(-0.50, 0.62, -0.60).normalize(), 2.55, [1.00, 0.96, 0.88], 0.70, [0.10, 0.29, 0.68], [0.44, 0.60, 0.82], 0.62, 0.0, 0.08),
            TimeOfDay::Night => (Vec3::new(0.45, 0.58, -0.68).normalize(), 0.42, [0.44, 0.62, 0.94], 0.25, [0.008, 0.018, 0.06], [0.028, 0.052, 0.125], 1.12, 1.0, 1.85),
        };
        (sun_dir, sun_intensity, sun_color, ambient_scale, sky_zenith, sky_horizon, (settings.fog_density * tod_fog_mul).clamp(0.0, 0.03), night_amt, lamp_scale)
    }

    fn upload_frame_uniforms(&mut self, state: &GameState, settings: &GraphicsSettings, eye: Vec3, fwd: Vec3, include_vm: bool) -> (Mat4, Mat4) {
        self.draw_distance = settings.draw_distance;
        self.shadow_enabled = settings.shadow_quality > 0;
        let aspect = self.width.max(1) as f32 / self.height.max(1) as f32;
        let speed_fov = state.player.in_vehicle.and_then(|id| state.vehicles.iter().find(|v| v.id == id)).map_or(0.0, |v| (v.speed.abs() * 0.45).min(11.0));
        let fov = settings.fov_deg + speed_fov;
        let (mut view, proj) = view_proj(eye, fwd, aspect, fov);
        if state.player.in_vehicle.is_none() && !state.photo_mode && state.player.cam_roll.abs() > 0.001 {
            view = Mat4::from_rotation_z(state.player.cam_roll) * view;
        }
        let vp = proj * view;
        let inv_vp = vp.inverse();

        let (sun_dir, sun_intensity, sun_color, ambient_scale, sky_zenith, sky_horizon, fog_density, night_amt, lamp_scale) =
            Self::atmosphere_params(state, settings);

        // H17 fix: texel-snapped sun shadow frustum (zero shadow swimming!) + matching cull radius!
        let sh_rad = match settings.shadow_quality { 1 => 65.0, 2 => 100.0, _ => 135.0 };
        self.shadow_cull_dist = sh_rad * 1.48 + 26.0;
        let raw_center = (eye + fwd * 36.0).clamp(Vec3::new(30.0, 0.0, 30.0), Vec3::new(274.0, 20.0, 274.0));
        let sun_basis = Mat4::look_at_rh(sun_dir * 180.0, Vec3::ZERO, Vec3::Y);
        let texel_world = (sh_rad * 2.0) / SHADOW_SIZE as f32;
        let mut center_ls = sun_basis.transform_point3(raw_center);
        center_ls.x = (center_ls.x / texel_world).floor() * texel_world;
        center_ls.y = (center_ls.y / texel_world).floor() * texel_world;
        let snapped_center = sun_basis.inverse().transform_point3(center_ls);
        let sun_eye = snapped_center + sun_dir * 180.0;
        let sun_view = Mat4::look_at_rh(sun_eye, snapped_center, Vec3::Y);
        let sun_proj = Mat4::orthographic_rh(-sh_rad, sh_rad, -sh_rad, sh_rad, 15.0, 380.0);
        let sun_vp = sun_proj * sun_view;

        // Prioritize visible in-front lights + dual headlights + flashes!
        let mut candidates: Vec<(f32, GpuLight)> = Vec::with_capacity(128);
        for f in &state.flashes {
            let fade = (f.life / f.max_life).clamp(0.0, 1.0);
            candidates.push((-1000.0, GpuLight { pos_radius: [f.pos.x, f.pos.y, f.pos.z, f.radius], color_intensity: [f.color.x, f.color.y, f.color.z, f.intensity * fade], dir_cone: [0.0, 0.0, 0.0, -1.0], flags: [0.0; 4] }));
        }
        if state.player.flashlight_on && state.player.in_vehicle.is_none() {
            let p = eye + fwd * 0.35;
            candidates.push((-900.0, GpuLight { pos_radius: [p.x, p.y, p.z, 26.0], color_intensity: [1.0, 0.96, 0.86, 20.0], dir_cone: [fwd.x, fwd.y, fwd.z, 0.82], flags: [0.0; 4] }));
        }
        for v in &state.vehicles {
            if v.headlights_on && !v.wrecked {
                let vf = v.forward();
                let vr = v.right();
                let dir = (vf - Vec3::Y * 0.13).normalize();
                // Medium #23 fix: true dual left & right headlights!
                for sx in [-0.62f32, 0.62f32] {
                    let hp = v.pos + vf * 2.15 + vr * sx + Vec3::Y * 0.72;
                    let d = (hp - eye).length();
                    let behind = if (hp - eye).dot(fwd) < -2.0 { 40.0 } else { 0.0 };
                    candidates.push((d * 0.42 + behind, GpuLight { pos_radius: [hp.x, hp.y, hp.z, 24.0], color_intensity: [1.0, 0.94, 0.78, 13.5], dir_cone: [dir.x, dir.y, dir.z, 0.78], flags: [0.0; 4] }));
                }
                // Compact directional rear brake/tail glow (only noticeable behind vehicle, no pink crosswalk bleed!)
                if v.braking || night_amt > 0.3 {
                    let tp = v.pos - vf * 2.18 + Vec3::Y * 0.72;
                    let d = (tp - eye).length();
                    let behind = if (tp - eye).dot(fwd) < -2.0 { 40.0 } else { 0.0 };
                    let back_dir = -vf;
                    candidates.push((d * 0.9 + behind, GpuLight { pos_radius: [tp.x, tp.y, tp.z, 4.8], color_intensity: [1.0, 0.14, 0.08, if v.braking { 6.5 } else { 2.6 }], dir_cone: [back_dir.x, back_dir.y, back_dir.z, 0.25], flags: [0.0; 4] }));
                }
            }
        }
        if lamp_scale > 0.12 {
            for sl in &state.static_lights {
                let to_l = sl.pos - eye;
                let d = to_l.length();
                if d > 85.0 {
                    continue;
                }
                let behind_pen = if d > 12.0 && to_l.dot(fwd) < -sl.radius { 60.0 } else { 0.0 };
                candidates.push((d + behind_pen, GpuLight { pos_radius: [sl.pos.x, sl.pos.y, sl.pos.z, sl.radius], color_intensity: [sl.color.x, sl.color.y, sl.color.z, sl.intensity * lamp_scale], dir_cone: [sl.dir.x, sl.dir.y, sl.dir.z, sl.cone_cos], flags: [0.0; 4] }));
            }
        }
        candidates.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut light_uniform = LightUniform { lights: [GpuLight { pos_radius: [0.0; 4], color_intensity: [0.0; 4], dir_cone: [0.0, 0.0, 0.0, -1.0], flags: [0.0; 4] }; MAX_LIGHTS] };
        let lcount = candidates.len().min(MAX_LIGHTS);
        for i in 0..lcount {
            light_uniform.lights[i] = candidates[i].1;
        }
        self.queue.write_buffer(&self.lights_buf, 0, bytemuck::bytes_of(&light_uniform));

        // H16 fix: read filter_mode from state (NOT settings!)
        let globals = GlobalsUniform {
            view_proj: vp.to_cols_array_2d(),
            inv_view_proj: inv_vp.to_cols_array_2d(),
            sun_vp: sun_vp.to_cols_array_2d(),
            cam_pos: [eye.x, eye.y, eye.z, state.time],
            sun_dir: [sun_dir.x, sun_dir.y, sun_dir.z, sun_intensity],
            sun_color: [sun_color[0], sun_color[1], sun_color[2], ambient_scale],
            sky_zenith: [sky_zenith[0], sky_zenith[1], sky_zenith[2], fog_density],
            sky_horizon: [sky_horizon[0], sky_horizon[1], sky_horizon[2], night_amt],
            params: [state.filter_mode as u8 as f32, lcount as f32, self.width as f32, self.height as f32],
            fx0: [settings.bloom_strength, settings.exposure, settings.contrast, settings.saturation],
            fx1: [settings.vignette, settings.shadow_quality as f32, settings.draw_distance, if self.output_is_srgb { 0.0 } else { 1.0 }],
        };
        self.queue.write_buffer(&self.globals_buf, 0, bytemuck::bytes_of(&globals));

        // Build world dynamic, separate viewmodel, and particle buffers!
        build_dynamic_mesh(state, &mut self.scratch_dv, &mut self.scratch_di);
        ensure_and_write(&self.device, &self.queue, &mut self.dyn_vb, &mut self.dyn_vb_cap, &self.scratch_dv, wgpu::BufferUsages::VERTEX, "dyn-vb");
        ensure_and_write(&self.device, &self.queue, &mut self.dyn_ib, &mut self.dyn_ib_cap, &self.scratch_di, wgpu::BufferUsages::INDEX, "dyn-ib");

        if include_vm {
            build_viewmodel_mesh(state, eye, fwd, &mut self.scratch_vmv, &mut self.scratch_vmi);
            ensure_and_write(&self.device, &self.queue, &mut self.vm_vb, &mut self.vm_vb_cap, &self.scratch_vmv, wgpu::BufferUsages::VERTEX, "vm-vb");
            ensure_and_write(&self.device, &self.queue, &mut self.vm_ib, &mut self.vm_ib_cap, &self.scratch_vmi, wgpu::BufferUsages::INDEX, "vm-ib");
        } else {
            self.scratch_vmi.clear();
        }

        build_particles_mesh(state, fwd, &mut self.scratch_pv, &mut self.scratch_pi);
        ensure_and_write(&self.device, &self.queue, &mut self.part_vb, &mut self.part_vb_cap, &self.scratch_pv, wgpu::BufferUsages::VERTEX, "part-vb");
        ensure_and_write(&self.device, &self.queue, &mut self.part_ib, &mut self.part_ib_cap, &self.scratch_pi, wgpu::BufferUsages::INDEX, "part-ib");

        (vp, sun_vp)
    }

    fn encode_passes(&mut self, encoder: &mut wgpu::CommandEncoder, target_view: &wgpu::TextureView, eye: Vec3, vp: Mat4, ui_verts: &[UiVertex]) {
        let ui_count = ui_verts.len().min(self.ui_vb_cap);
        if ui_count > 0 {
            self.queue.write_buffer(&self.ui_vb, 0, bytemuck::cast_slice(&ui_verts[..ui_count]));
        }

        let frustum = Frustum::from_vp(vp);

        // Pass 0: Sun/Moon Shadow Map Pass (NO viewmodel, NO particles!)
        if self.shadow_enabled {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sun-shadow-pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            rp.set_pipeline(&self.shadow_pipeline);
            rp.set_bind_group(0, &self.shadow_bg, &[]);
            for sg in &self.sectors {
                if sg.opaque_count == 0 {
                    continue;
                }
                if (sg.center - eye).length() > self.shadow_cull_dist {
                    continue;
                }
                if let (Some(ref vb), Some(ref ib)) = (&sg.opaque_vb, &sg.opaque_ib) {
                    rp.set_vertex_buffer(0, vb.slice(..));
                    rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    rp.draw_indexed(0..sg.opaque_count, 0, 0..1);
                }
            }
            if !self.scratch_di.is_empty() {
                rp.set_vertex_buffer(0, self.dyn_vb.slice(..));
                rp.set_index_buffer(self.dyn_ib.slice(..), wgpu::IndexFormat::Uint32);
                rp.draw_indexed(0..self.scratch_di.len() as u32, 0, 0..1);
            }
        }

        // Pass 1: Sky dome
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sky-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &self.hdr_view, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None, ..Default::default()
            });
            rp.set_pipeline(&self.sky_pipeline);
            rp.set_bind_group(0, &self.sky_bg, &[]);
            rp.draw(0..3, 0..1);
        }

        // Pass 2: Batched Sector World (6-plane Frustum AABB culling!) + Dynamic + Glass + Particles
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("world-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &self.hdr_view, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &self.depth_view, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
                ..Default::default()
            });
            let max_d = self.draw_distance + 28.0;
            rp.set_pipeline(&self.opaque_pipeline);
            rp.set_bind_group(0, &self.voxel_bg, &[]);
            for sg in &self.sectors {
                if sg.opaque_count == 0 {
                    continue;
                }
                if (sg.center - eye).length() > max_d || !frustum.intersects_aabb(sg.aabb_min, sg.aabb_max) {
                    continue;
                }
                if let (Some(ref vb), Some(ref ib)) = (&sg.opaque_vb, &sg.opaque_ib) {
                    rp.set_vertex_buffer(0, vb.slice(..));
                    rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    rp.draw_indexed(0..sg.opaque_count, 0, 0..1);
                }
            }
            if !self.scratch_di.is_empty() {
                rp.set_vertex_buffer(0, self.dyn_vb.slice(..));
                rp.set_index_buffer(self.dyn_ib.slice(..), wgpu::IndexFormat::Uint32);
                rp.draw_indexed(0..self.scratch_di.len() as u32, 0, 0..1);
            }

            // Glass + Particles
            rp.set_pipeline(&self.glass_pipeline);
            rp.set_bind_group(0, &self.voxel_bg, &[]);
            for sg in &self.sectors {
                if sg.glass_count == 0 {
                    continue;
                }
                if (sg.center - eye).length() > max_d || !frustum.intersects_aabb(sg.aabb_min, sg.aabb_max) {
                    continue;
                }
                if let (Some(ref vb), Some(ref ib)) = (&sg.glass_vb, &sg.glass_ib) {
                    rp.set_vertex_buffer(0, vb.slice(..));
                    rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    rp.draw_indexed(0..sg.glass_count, 0, 0..1);
                }
            }
            if !self.scratch_pi.is_empty() {
                rp.set_vertex_buffer(0, self.part_vb.slice(..));
                rp.set_index_buffer(self.part_ib.slice(..), wgpu::IndexFormat::Uint32);
                rp.draw_indexed(0..self.scratch_pi.len() as u32, 0, 0..1);
            }
        }

        // Pass 2b (H13 fix): Separate First-Person Viewmodel Pass (depth cleared — ZERO wall clipping!)
        if !self.scratch_vmi.is_empty() {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewmodel-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &self.hdr_view, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &self.depth_view, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
                ..Default::default()
            });
            rp.set_pipeline(&self.opaque_pipeline);
            rp.set_bind_group(0, &self.voxel_bg, &[]);
            rp.set_vertex_buffer(0, self.vm_vb.slice(..));
            rp.set_index_buffer(self.vm_ib.slice(..), wgpu::IndexFormat::Uint32);
            rp.draw_indexed(0..self.scratch_vmi.len() as u32, 0, 0..1);
        }

        // Pass 3: Half-res Bloom
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bloom-bright"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &self.bloom_a_view, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None, ..Default::default()
            });
            rp.set_pipeline(&self.bloom_bright_pipeline);
            rp.set_bind_group(0, &self.bloom_bright_bg, &[]);
            rp.draw(0..3, 0..1);
        }
        for _ in 0..2 {
            {
                let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("bloom-h"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &self.bloom_b_view, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                    depth_stencil_attachment: None, ..Default::default()
                });
                rp.set_pipeline(&self.bloom_blur_pipeline);
                rp.set_bind_group(0, &self.bloom_h_bg, &[]);
                rp.draw(0..3, 0..1);
            }
            {
                let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("bloom-v"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &self.bloom_a_view, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                    depth_stencil_attachment: None, ..Default::default()
                });
                rp.set_pipeline(&self.bloom_blur_pipeline);
                rp.set_bind_group(0, &self.bloom_v_bg, &[]);
                rp.draw(0..3, 0..1);
            }
        }

        // Pass 4: Post-processing + UI
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post-ui-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: target_view, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None, ..Default::default()
            });
            rp.set_pipeline(&self.post_pipeline);
            rp.set_bind_group(0, &self.post_bg, &[]);
            rp.draw(0..3, 0..1);
            if ui_count > 0 {
                rp.set_pipeline(&self.ui_pipeline);
                rp.set_bind_group(0, &self.ui_bg, &[]);
                rp.set_vertex_buffer(0, self.ui_vb.slice(..));
                rp.draw(0..ui_count as u32, 0..1);
            }
        }
    }

    pub fn render_frame(&mut self, world: &mut VoxelWorld, tracks: &mut TrackMap, state: &GameState, settings: &GraphicsSettings, eye: Vec3, fwd: Vec3, include_vm: bool, ui_verts: &[UiVertex]) -> Result<(), wgpu::SurfaceError> {
        self.set_vsync(settings.vsync);
        self.sync_world(world, tracks, false);
        let (vp, _) = self.upload_frame_uniforms(state, settings, eye, fwd, include_vm);
        let frame = self.surface.as_ref().expect("window surface").get_current_texture()?;
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame-enc") });
        self.encode_passes(&mut encoder, &view, eye, vp, ui_verts);
        self.queue.submit(Some(encoder.finish()));
        frame.present();
        Ok(())
    }

    pub fn render_to_png(&mut self, world: &mut VoxelWorld, tracks: &mut TrackMap, state: &GameState, settings: &GraphicsSettings, eye: Vec3, look_at: Vec3, include_vm: bool, ui_verts: &[UiVertex], out_path: &Path) {
        self.sync_world(world, tracks, true);
        let fwd = (look_at - eye).normalize_or_zero();
        let (vp, _) = self.upload_frame_uniforms(state, settings, eye, fwd, include_vm);
        let target_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("capture-tex"),
            size: wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: self.output_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, view_formats: &[],
        });
        let target_view = target_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let unpadded_bpr = self.width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = (unpadded_bpr + align - 1) / align * align;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("capture-readback"), size: (padded_bpr * self.height) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("capture-enc") });
        self.encode_passes(&mut encoder, &target_view, eye, vp, ui_verts);
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &target_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &readback, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded_bpr), rows_per_image: Some(self.height) } },
            wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
        );
        self.queue.submit(Some(encoder.finish()));
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| { let _ = tx.send(res); });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv().expect("map channel").expect("map readback");
        let mapped = slice.get_mapped_range();
        let mut img_bytes = Vec::with_capacity((self.width * self.height * 4) as usize);
        let is_bgra = matches!(self.output_format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        for row in 0..self.height {
            let start = (row * padded_bpr) as usize;
            let row_slice = &mapped[start..start + unpadded_bpr as usize];
            if is_bgra {
                for px in row_slice.chunks_exact(4) { img_bytes.extend_from_slice(&[px[2], px[1], px[0], 255]); }
            } else {
                for px in row_slice.chunks_exact(4) { img_bytes.extend_from_slice(&[px[0], px[1], px[2], 255]); }
            }
        }
        drop(mapped);
        readback.unmap();
        if let Some(parent) = out_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        image::save_buffer(out_path, &img_bytes, self.width, self.height, image::ColorType::Rgba8).expect("save PNG");
    }
}

fn upload_sector_buf(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    slot: &mut Option<wgpu::Buffer>,
    cap: &mut usize,
    bytes: &[u8],
    usage: wgpu::BufferUsages,
    label: &str,
) {
    if bytes.is_empty() {
        return;
    }
    if bytes.len() <= *cap {
        if let Some(ref buf) = slot {
            queue.write_buffer(buf, 0, bytes);
            return;
        }
    }
    let new_cap = bytes.len().next_power_of_two().max(512);
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: new_cap as u64,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buf, 0, bytes);
    *slot = Some(buf);
    *cap = new_cap;
}

fn ensure_and_write<T: Pod>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buf: &mut wgpu::Buffer,
    cap: &mut usize,
    data: &[T],
    usage: wgpu::BufferUsages,
    label: &str,
) {
    if data.is_empty() {
        return;
    }
    if data.len() > *cap {
        *cap = data.len().next_power_of_two();
        *buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (*cap * std::mem::size_of::<T>()) as u64,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
    }
    queue.write_buffer(buf, 0, bytemuck::cast_slice(data));
}

fn create_render_targets(device: &wgpu::Device, width: u32, height: u32, hdr_format: wgpu::TextureFormat) -> (wgpu::Texture, wgpu::TextureView, wgpu::Texture, wgpu::TextureView, wgpu::Texture, wgpu::TextureView, wgpu::Texture, wgpu::TextureView) {
    let hdr_tex = device.create_texture(&wgpu::TextureDescriptor { label: Some("hdr-tex"), size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: hdr_format, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[] });
    let hdr_view = hdr_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let depth_tex = device.create_texture(&wgpu::TextureDescriptor { label: Some("depth-tex"), size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Depth32Float, usage: wgpu::TextureUsages::RENDER_ATTACHMENT, view_formats: &[] });
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let bw = (width / 2).max(1);
    let bh = (height / 2).max(1);
    let mk_b = |label| {
        let t = device.create_texture(&wgpu::TextureDescriptor { label: Some(label), size: wgpu::Extent3d { width: bw, height: bh, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: hdr_format, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[] });
        let v = t.create_view(&wgpu::TextureViewDescriptor::default());
        (t, v)
    };
    let (ba, bav) = mk_b("bloom-a");
    let (bb, bbv) = mk_b("bloom-b");
    (hdr_tex, hdr_view, depth_tex, depth_view, ba, bav, bb, bbv)
}

fn make_fs_pipeline(device: &wgpu::Device, layout: &wgpu::PipelineLayout, module: &wgpu::ShaderModule, fs_entry: &str, format: wgpu::TextureFormat, label: &str) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label), layout: Some(layout),
        vertex: wgpu::VertexState { module, entry_point: Some("vs_main"), buffers: &[], compilation_options: Default::default() },
        fragment: Some(wgpu::FragmentState { module, entry_point: Some(fs_entry), targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })], compilation_options: Default::default() }),
        primitive: wgpu::PrimitiveState::default(), depth_stencil: None, multisample: wgpu::MultisampleState::default(), multiview: None, cache: None,
    })
}

fn make_bloom_bgs(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, hdr: &wgpu::TextureView, ba: &wgpu::TextureView, bb: &wgpu::TextureView, samp: &wgpu::Sampler, hbuf: &wgpu::Buffer, vbuf: &wgpu::Buffer) -> (wgpu::BindGroup, wgpu::BindGroup, wgpu::BindGroup) {
    let mk = |label, src, buf: &wgpu::Buffer| device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(label), layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(src) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(samp) }, wgpu::BindGroupEntry { binding: 2, resource: buf.as_entire_binding() }] });
    (mk("bloom-bright-bg", hdr, hbuf), mk("bloom-h-bg", ba, hbuf), mk("bloom-v-bg", bb, vbuf))
}

fn make_post_bg(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, hdr: &wgpu::TextureView, bloom: &wgpu::TextureView, samp: &wgpu::Sampler, globals: &wgpu::Buffer) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("post-bg"), layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(hdr) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(bloom) }, wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(samp) }, wgpu::BindGroupEntry { binding: 3, resource: globals.as_entire_binding() }] })
}
