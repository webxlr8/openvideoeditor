//! GPU device management and the viewer renderer.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::cpu::{range_params, tone_params, yuv_matrix};
use crate::fit::{PhysicalRect, fit_rect};
use crate::frame::{FrameError, PixelFormat, Transfer, VideoFrame};
use crate::shaders;

/// Errors from the GPU layer. All are recoverable by the caller (show a message, retry, or fall
/// back to the CPU presenter); none panic.
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("no GPU adapter is available: {0}")]
    NoAdapter(String),
    #[error("could not open the GPU device: {0}")]
    Device(String),
    #[error("could not create the viewer surface: {0}")]
    Surface(String),
    #[error("the GPU device was lost: {0}")]
    DeviceLost(String),
    #[error("invalid frame: {0}")]
    Frame(#[from] FrameError),
    #[error("GPU readback failed: {0}")]
    Readback(String),
}

/// Adapter description for logs and diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterSummary {
    pub name: String,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
}

impl std::fmt::Display for AdapterSummary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Metal gives no driver name: say nothing rather than "driver )".
        match self.driver.trim() {
            "" => write!(f, "{} ({}, {})", self.name, self.backend, self.device_type),
            driver => write!(f, "{} ({}, {}, driver {driver})", self.name, self.backend, self.device_type),
        }
    }
}

#[cfg(test)]
mod summary_tests {
    use super::AdapterSummary;

    #[test]
    fn an_empty_driver_name_is_left_out() {
        let s = |driver: &str| AdapterSummary {
            name: "Apple M4".into(),
            backend: "Metal".into(),
            device_type: "IntegratedGpu".into(),
            driver: driver.into(),
        };
        assert_eq!(s("").to_string(), "Apple M4 (Metal, IntegratedGpu)");
        assert_eq!(s("31.0.1").to_string(), "Apple M4 (Metal, IntegratedGpu, driver 31.0.1)");
    }
}

/// Options for opening the GPU.
#[derive(Debug, Clone, Default)]
pub struct GpuOptions {
    /// Allow a software adapter (WARP on Windows). Used by headless tests.
    pub allow_software: bool,
}

fn backends() -> wgpu::Backends {
    if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else if cfg!(windows) {
        wgpu::Backends::DX12
    } else {
        wgpu::Backends::VULKAN | wgpu::Backends::GL
    }
}

/// Instance + adapter + device + queue, with a device-lost flag. Clones use the same device.
#[derive(Clone)]
pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    lost: Arc<AtomicBool>,
    lost_reason: Arc<std::sync::Mutex<String>>,
    options: GpuOptions,
    /// Increments every time the device is recreated.
    pub generation: u64,
    /// Set on contexts from [`GpuContext::shared`]: keeps the shared device in its slot while this context lives.
    shared: Option<Arc<SharedDevice>>,
}

/// The device [`GpuContext::shared`] hands out. It lives while any context holding it lives.
struct SharedDevice(GpuContext);

/// The shared device, if one is alive.
fn shared_slot() -> &'static std::sync::Mutex<std::sync::Weak<SharedDevice>> {
    static SLOT: std::sync::OnceLock<std::sync::Mutex<std::sync::Weak<SharedDevice>>> = std::sync::OnceLock::new();
    SLOT.get_or_init(Default::default)
}

impl SharedDevice {
    fn hand_out(self: &Arc<Self>) -> GpuContext {
        GpuContext { shared: Some(self.clone()), ..self.0.clone() }
    }
}

/// A hardware adapter (high performance), else the software one when `options` allow it.
fn select_adapter(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
    options: &GpuOptions,
) -> Result<wgpu::Adapter, GpuError> {
    let request = |force_fallback_adapter| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter,
            compatible_surface: surface,
            ..Default::default()
        }))
    };
    // `OVE_GPU_SOFTWARE=1`: the software adapter only (WARP on Windows), as on a machine without a GPU (CI runners);
    // for diagnostics such as memory checks.
    if std::env::var("OVE_GPU_SOFTWARE").is_ok_and(|v| v == "1") {
        return if options.allow_software {
            request(true).map_err(|e| GpuError::NoAdapter(e.to_string()))
        } else {
            Err(GpuError::NoAdapter("only a software adapter is allowed (OVE_GPU_SOFTWARE=1)".into()))
        };
    }
    match request(false) {
        Ok(a) => Ok(a),
        Err(e) if options.allow_software => request(true).map_err(|e2| GpuError::NoAdapter(format!("{e}; {e2}"))),
        Err(e) => Err(GpuError::NoAdapter(e.to_string())),
    }
}

fn summary_of(adapter: &wgpu::Adapter) -> AdapterSummary {
    let info = adapter.get_info();
    AdapterSummary {
        name: info.name,
        backend: format!("{:?}", info.backend),
        device_type: format!("{:?}", info.device_type),
        driver: if info.driver_info.is_empty() { info.driver } else { info.driver_info },
    }
}

impl GpuContext {
    /// Opens the GPU, preferring a hardware adapter.
    pub fn new(options: GpuOptions) -> Result<Self, GpuError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: backends(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        Self::with_instance(instance, None, options, 0)
    }

    /// The process's shared GPU device (a hardware adapter first, else the software one), opened on first use. The
    /// viewer and the compositor use it together: on Windows each D3D12 device costs about 100 MB of working set, so
    /// a second one for the same adapter is waste. The device closes when the last context using it is dropped, and
    /// a lost device is replaced on the next call.
    pub fn shared() -> Result<Self, GpuError> {
        let mut slot = shared_slot().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let ctx = match slot.upgrade() {
            Some(s) if !s.0.is_lost() => return Ok(s.hand_out()),
            // A lost device still in use: its replacement keeps the instance (the viewer's surface stays valid) and
            // the next generation (so the other user's `recreate` takes it instead of opening a third device).
            Some(s) => s.0.recreate_unshared(None)?,
            None => GpuContext::new(GpuOptions { allow_software: true })?,
        };
        let s = Arc::new(SharedDevice(ctx));
        *slot = Arc::downgrade(&s);
        Ok(s.hand_out())
    }

    /// Opens the software adapter only (WARP on Windows): CI-like runs and parity checks on
    /// machines without a usable GPU.
    pub fn software() -> Result<Self, GpuError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: backends(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: true,
            compatible_surface: None,
            ..Default::default()
        }))
        .map_err(|e| GpuError::NoAdapter(e.to_string()))?;
        Self::with_adapter(instance, adapter, GpuOptions { allow_software: true }, 0)
    }

    /// Opens the GPU on an existing instance, compatible with `surface` when given.
    pub fn with_instance(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        options: GpuOptions,
        generation: u64,
    ) -> Result<Self, GpuError> {
        let adapter = select_adapter(&instance, surface, &options)?;
        Self::with_adapter(instance, adapter, options, generation)
    }

    fn with_adapter(
        instance: wgpu::Instance,
        adapter: wgpu::Adapter,
        options: GpuOptions,
        generation: u64,
    ) -> Result<Self, GpuError> {
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("ove-viewer"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            // wgpu's default (`Performance`) suballocates from 128–256 MB device blocks and 64–128 MB host blocks;
            // on Windows the host blocks (upload and readback heaps) are resident process memory. `MemoryUsage`
            // uses 8–64 MB and 4–32 MB blocks: the app's idle memory with a clip open fell 524 → 245 MB (one device
            // each for viewer and compositor) on an RTX 4070, with no dropped frames.
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(|e| GpuError::Device(e.to_string()))?;

        let lost = Arc::new(AtomicBool::new(false));
        let lost_reason = Arc::new(std::sync::Mutex::new(String::new()));
        {
            let lost = lost.clone();
            let lost_reason = lost_reason.clone();
            device.set_device_lost_callback(move |reason, message| {
                tracing::warn!(?reason, %message, "GPU device lost");
                if let Ok(mut r) = lost_reason.lock() {
                    *r = format!("{reason:?}: {message}");
                }
                lost.store(true, Ordering::SeqCst);
            });
        }
        device.on_uncaptured_error(Arc::new(|e| tracing::error!(error = %e, "uncaptured GPU error")));
        Ok(GpuContext { instance, adapter, device, queue, lost, lost_reason, options, generation, shared: None })
    }

    pub fn summary(&self) -> AdapterSummary {
        summary_of(&self.adapter)
    }

    /// The adapter [`GpuContext::new`] would open, without creating a device. Much cheaper: on Windows with an NVIDIA
    /// driver the device costs about 100 MB of working set and 250 MB of private memory, the adapter about 50 MB.
    pub fn probe(options: GpuOptions) -> Result<AdapterSummary, GpuError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: backends(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        select_adapter(&instance, None, &options).map(|a| summary_of(&a))
    }

    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::SeqCst)
    }

    /// Waits until the GPU has finished submission `index` (all submitted work when `None`), at most [`GPU_WAIT`].
    /// When it does not finish in time the device counts as lost (see [`wait_for_gpu`]).
    pub fn wait(&self, index: Option<wgpu::SubmissionIndex>, what: &str) -> Result<(), GpuError> {
        let r = wait_for_gpu(&self.device, &self.lost, index, what);
        if let Err(e) = &r
            && self.is_lost()
            && let Ok(mut reason) = self.lost_reason.lock()
            && reason.is_empty()
        {
            *reason = e.to_string();
        }
        r
    }

    /// The device-lost flag, for work that outlives a borrow of this context (pending readbacks).
    pub(crate) fn lost_flag(&self) -> Arc<AtomicBool> {
        self.lost.clone()
    }

    pub fn lost_reason(&self) -> String {
        self.lost_reason.lock().map(|r| r.clone()).unwrap_or_default()
    }

    /// A handle that can simulate a device loss after the context has been moved into a renderer or backend.
    pub fn loss_handle(&self) -> LossHandle {
        LossHandle { device: self.device.clone(), lost: self.lost.clone() }
    }

    /// Destroys the device as a driver reset would. Test and diagnostics hook.
    pub fn simulate_device_loss(&self) {
        // Some backends report the loss lazily; make the state observable immediately, and before the device goes,
        // so that a user of a shared device whose call fails from now on finds it lost and recovers.
        self.lost.store(true, Ordering::SeqCst);
        self.device.destroy();
        let _ = self.device.poll(wgpu::PollType::Poll);
    }

    /// Recreates adapter and device on the same instance (so existing surfaces stay valid). A shared context replaces
    /// the shared device, unless another user of it already has.
    pub fn recreate(&self, surface: Option<&wgpu::Surface<'_>>) -> Result<GpuContext, GpuError> {
        if self.shared.is_none() {
            return self.recreate_unshared(surface);
        }
        let mut slot = shared_slot().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(s) = slot.upgrade()
            && !s.0.is_lost()
            && s.0.generation > self.generation
        {
            return Ok(s.hand_out());
        }
        let s = Arc::new(SharedDevice(self.recreate_unshared(surface)?));
        *slot = Arc::downgrade(&s);
        Ok(s.hand_out())
    }

    fn recreate_unshared(&self, surface: Option<&wgpu::Surface<'_>>) -> Result<GpuContext, GpuError> {
        GpuContext::with_instance(self.instance.clone(), surface, self.options.clone(), self.generation + 1)
    }
}

/// How long one wait for the GPU may take. wgpu's own waits have no limit, so a device that stops answering (a driver
/// fault, the software adapter starved on a loaded machine) would hold an export or a preview forever. A 2160-line
/// frame takes well under a second even on the software adapter of a 4-core CI runner; a minute means the device has
/// stopped.
pub const GPU_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// Waits until the GPU has finished submission `index` (all submitted work when `None`), at most [`GPU_WAIT`]. When
/// it does not finish, `lost` is set: renders on this device move to the CPU (design D9) and the next shared context
/// replaces the device. The error names what was waited for.
pub fn wait_for_gpu(
    device: &wgpu::Device,
    lost: &AtomicBool,
    index: Option<wgpu::SubmissionIndex>,
    what: &str,
) -> Result<(), GpuError> {
    match device.poll(wgpu::PollType::Wait { submission_index: index, timeout: Some(GPU_WAIT) }) {
        Ok(_) => Ok(()),
        Err(wgpu::PollError::Timeout) => Err(gave_up(lost, what)),
        Err(e) => Err(GpuError::Readback(format!("{what}: {e}"))),
    }
}

/// Waits for a buffer mapping's callback (called by a poll on any thread), at most [`GPU_WAIT`]; past that the device
/// counts as lost, as in [`wait_for_gpu`].
pub fn wait_for_mapping(
    mapped: &std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    lost: &AtomicBool,
    what: &str,
) -> Result<(), GpuError> {
    use std::sync::mpsc::RecvTimeoutError;
    match mapped.recv_timeout(GPU_WAIT) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(GpuError::Readback(format!("{what}: {e}"))),
        Err(RecvTimeoutError::Timeout) => Err(gave_up(lost, what)),
        Err(RecvTimeoutError::Disconnected) => Err(GpuError::Readback(format!("{what}: the mapping was dropped"))),
    }
}

fn gave_up(lost: &AtomicBool, what: &str) -> GpuError {
    lost.store(true, Ordering::SeqCst);
    let message = format!(
        "the GPU did not finish {what} within {} s; the device is treated as lost and rendering moves to the CPU",
        GPU_WAIT.as_secs()
    );
    tracing::error!(%message, "GPU wait timed out");
    GpuError::Readback(message)
}

/// Simulates a device loss on a context held elsewhere (tests and the diagnostics menu).
#[derive(Clone)]
pub struct LossHandle {
    device: wgpu::Device,
    lost: Arc<AtomicBool>,
}

impl LossHandle {
    /// Destroys the device as a driver reset would.
    pub fn trigger(&self) {
        self.lost.store(true, Ordering::SeqCst);
        self.device.destroy();
        let _ = self.device.poll(wgpu::PollType::Poll);
    }
}

/// Upload counters for the diagnostics overlay.
#[derive(Debug, Default)]
pub struct UploadStats {
    pub frames: AtomicU64,
    pub bytes: AtomicU64,
    /// CPU→GPU copies of the most recent frame (1 for the upload path, 0 for zero-copy import).
    pub copies_last_frame: AtomicU64,
}

struct SourceTextures {
    format: PixelFormat,
    width: u32,
    height: u32,
    planes: Vec<wgpu::Texture>,
    intermediate: wgpu::Texture,
    convert_bind: wgpu::BindGroup,
    present_bind: wgpu::BindGroup,
}

struct Pipelines {
    convert_layouts: HashMap<PixelFormat, wgpu::BindGroupLayout>,
    convert: HashMap<PixelFormat, wgpu::RenderPipeline>,
    present_layout: wgpu::BindGroupLayout,
    present: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    sampler: wgpu::Sampler,
    params: wgpu::Buffer,
}

const INTERMEDIATE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Uploads decoded frames and draws the current one letterboxed into a target.
pub struct ViewerRenderer {
    ctx: GpuContext,
    pipelines: Pipelines,
    source: Option<SourceTextures>,
    current: Option<VideoFrame>,
    current_transfer: Transfer,
    /// Background colour around the image (linear 0..1 RGBA, written as-is).
    pub background: wgpu::Color,
    pub stats: UploadStats,
}

impl std::fmt::Debug for ViewerRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewerRenderer").field("generation", &self.ctx.generation).finish()
    }
}

fn plane_texture_format(format: PixelFormat, plane: usize) -> wgpu::TextureFormat {
    match (format, plane) {
        (PixelFormat::Rgba8, _) => wgpu::TextureFormat::Rgba8Unorm,
        (PixelFormat::Nv12, 0) => wgpu::TextureFormat::R8Unorm,
        (PixelFormat::Nv12, _) => wgpu::TextureFormat::Rg8Unorm,
        (PixelFormat::P010, 0) => wgpu::TextureFormat::R16Uint,
        (PixelFormat::P010, _) => wgpu::TextureFormat::Rg16Uint,
    }
}

impl Pipelines {
    fn new(device: &wgpu::Device) -> Self {
        let mut convert_layouts = HashMap::new();
        let mut convert = HashMap::new();
        for format in [PixelFormat::Rgba8, PixelFormat::Nv12, PixelFormat::P010] {
            let sample_type = if format == PixelFormat::P010 {
                wgpu::TextureSampleType::Uint
            } else {
                wgpu::TextureSampleType::Float { filterable: false }
            };
            let mut entries = vec![wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }];
            for plane in 0..format.plane_count() {
                entries.push(wgpu::BindGroupLayoutEntry {
                    binding: plane as u32 + 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                });
            }
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("convert"),
                entries: &entries,
            });
            let source = match format {
                PixelFormat::Rgba8 => shaders::rgba_convert(),
                PixelFormat::Nv12 => shaders::nv12_convert(),
                PixelFormat::P010 => shaders::p010_convert(),
            };
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("convert"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
            let pipeline = render_pipeline(device, &layout, &module, INTERMEDIATE_FORMAT);
            convert_layouts.insert(format, layout);
            convert.insert(format, pipeline);
        }
        let present_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("present"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("viewer"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("convert params"),
            size: 128,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Pipelines { convert_layouts, convert, present_layout, present: HashMap::new(), sampler, params }
    }

    fn present_pipeline(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) -> &wgpu::RenderPipeline {
        let layout = &self.present_layout;
        self.present.entry(format).or_insert_with(|| {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("present"),
                source: wgpu::ShaderSource::Wgsl(shaders::present().into()),
            });
            render_pipeline(device, layout, &module, format)
        })
    }
}

fn render_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs"),
            targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Where the last `render` call drew the image, for diagnostics and tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RenderInfo {
    pub image: PhysicalRect,
    pub target_width: u32,
    pub target_height: u32,
}

impl ViewerRenderer {
    pub fn new(ctx: GpuContext) -> Self {
        let pipelines = Pipelines::new(&ctx.device);
        ViewerRenderer {
            ctx,
            pipelines,
            source: None,
            current: None,
            current_transfer: Transfer::Sdr,
            background: wgpu::Color::BLACK,
            stats: UploadStats::default(),
        }
    }

    pub fn context(&self) -> &GpuContext {
        &self.ctx
    }

    /// The frame currently shown (kept for device-loss recovery).
    pub fn current_frame(&self) -> Option<&VideoFrame> {
        self.current.as_ref()
    }

    /// The transfer the current frame was uploaded with.
    pub fn current_transfer(&self) -> Transfer {
        self.current_transfer
    }

    /// Uploads an SDR `frame` (one CPU→GPU copy per plane) and converts it to the intermediate texture.
    pub fn upload(&mut self, frame: &VideoFrame) -> Result<(), GpuError> {
        self.upload_with_transfer(frame, Transfer::Sdr)
    }

    /// Like [`ViewerRenderer::upload`], tone-mapping a PQ / HLG YUV frame to SDR BT.709 in the
    /// conversion pass (the same pipeline as `ove_media::tonemap`). Ignored for RGBA frames.
    pub fn upload_with_transfer(&mut self, frame: &VideoFrame, transfer: Transfer) -> Result<(), GpuError> {
        frame.validate()?;
        if self.ctx.is_lost() {
            return Err(GpuError::DeviceLost(self.ctx.lost_reason()));
        }
        self.ensure_source(frame.format, frame.width, frame.height);
        let Some(source) = self.source.as_ref() else {
            return Err(GpuError::Device("the frame textures were not created".into()));
        };
        let mut bytes = 0u64;
        for (plane, texture) in source.planes.iter().enumerate() {
            let (w, h, _) = frame.format.plane_layout(plane, frame.width, frame.height);
            self.ctx.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &frame.planes[plane],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(frame.strides[plane]),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            bytes += u64::from(frame.strides[plane]) * u64::from(h);
        }

        let (bits, full) = match frame.format {
            PixelFormat::P010 => (10, frame.full_range),
            PixelFormat::Nv12 => (8, frame.full_range),
            PixelFormat::Rgba8 => (8, true),
        };
        let m = yuv_matrix(frame.matrix);
        let r = range_params(bits, full);
        let transfer = if frame.format == PixelFormat::Rgba8 { Transfer::Sdr } else { transfer };
        let (tone, g) = tone_params(transfer);
        let params: [f32; 32] = [
            m[0][0], m[0][1], m[0][2], 0.0, m[1][0], m[1][1], m[1][2], 0.0, m[2][0], m[2][1], m[2][2], 0.0, r[0], r[1],
            r[2], r[3], tone[0], tone[1], tone[2], tone[3], g[0][0], g[0][1], g[0][2], 0.0, g[1][0], g[1][1], g[1][2],
            0.0, g[2][0], g[2][1], g[2][2], 0.0,
        ];
        self.ctx.queue.write_buffer(&self.pipelines.params, 0, bytemuck::cast_slice(&params));

        let view = source.intermediate.create_view(&Default::default());
        let mut encoder = self.ctx.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("convert"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipelines.convert[&frame.format]);
            pass.set_bind_group(0, &source.convert_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.ctx.queue.submit([encoder.finish()]);

        self.stats.frames.fetch_add(1, Ordering::Relaxed);
        self.stats.bytes.fetch_add(bytes, Ordering::Relaxed);
        self.stats.copies_last_frame.store(1, Ordering::Relaxed);
        self.current = Some(frame.clone());
        self.current_transfer = transfer;
        Ok(())
    }

    fn ensure_source(&mut self, format: PixelFormat, width: u32, height: u32) {
        if let Some(s) = &self.source
            && s.format == format
            && s.width == width
            && s.height == height
        {
            return;
        }
        let device = &self.ctx.device;
        let planes: Vec<wgpu::Texture> = (0..format.plane_count())
            .map(|plane| {
                let (w, h, _) = format.plane_layout(plane, width, height);
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("frame plane"),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: plane_texture_format(format, plane),
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
            })
            .collect();
        let intermediate = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("frame rgba"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: INTERMEDIATE_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let plane_views: Vec<wgpu::TextureView> = planes.iter().map(|t| t.create_view(&Default::default())).collect();
        let mut entries =
            vec![wgpu::BindGroupEntry { binding: 0, resource: self.pipelines.params.as_entire_binding() }];
        for (i, view) in plane_views.iter().enumerate() {
            entries.push(wgpu::BindGroupEntry {
                binding: i as u32 + 1,
                resource: wgpu::BindingResource::TextureView(view),
            });
        }
        let convert_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("convert"),
            layout: &self.pipelines.convert_layouts[&format],
            entries: &entries,
        });
        let intermediate_view = intermediate.create_view(&Default::default());
        let present_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("present"),
            layout: &self.pipelines.present_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&intermediate_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.pipelines.sampler) },
            ],
        });
        self.source = Some(SourceTextures { format, width, height, planes, intermediate, convert_bind, present_bind });
    }

    /// Draws the current frame letterboxed into `target` (whole target = viewer rectangle).
    pub fn render(
        &mut self,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> RenderInfo {
        let device = self.ctx.device.clone();
        self.pipelines.present_pipeline(&device, format);
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut info = RenderInfo { image: PhysicalRect::default(), target_width: width, target_height: height };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("present"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(self.background), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            if let Some(source) = &self.source {
                let fit = fit_rect(source.width, source.height, width, height);
                if fit.width > 0 && fit.height > 0 {
                    pass.set_viewport(fit.x as f32, fit.y as f32, fit.width as f32, fit.height as f32, 0.0, 1.0);
                    pass.set_pipeline(&self.pipelines.present[&format]);
                    pass.set_bind_group(0, &source.present_bind, &[]);
                    pass.draw(0..3, 0..1);
                    info.image = fit;
                }
            }
        }
        self.ctx.queue.submit([encoder.finish()]);
        info
    }

    /// Renders into an offscreen RGBA8 texture and reads it back (tight rows). Used by tests and
    /// by the frame-streaming presenter.
    pub fn render_to_rgba(&mut self, width: u32, height: u32) -> Result<(Vec<u8>, RenderInfo), GpuError> {
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let texture = self.ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let info = self.render(&view, format, width, height);

        let row = width * 4;
        let padded = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(padded) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.ctx.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        self.ctx.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.ctx.wait(None, "a frame's readback")?;
        wait_for_mapping(&rx, &self.ctx.lost, "a frame's readback")?;
        let mapped = slice.get_mapped_range().map_err(|e| GpuError::Readback(e.to_string()))?;
        let mut out = Vec::with_capacity((row * height) as usize);
        for r in 0..height as usize {
            let start = r * padded as usize;
            out.extend_from_slice(&mapped[start..start + row as usize]);
        }
        drop(mapped);
        buffer.unmap();
        Ok((out, info))
    }

    /// If the device was lost, recreates it (on the same instance), rebuilds all GPU resources
    /// and re-uploads the current frame. Returns true when a recovery happened.
    pub fn recover_if_lost(&mut self, surface: Option<&wgpu::Surface<'_>>) -> Result<bool, GpuError> {
        if !self.ctx.is_lost() {
            return Ok(false);
        }
        let reason = self.ctx.lost_reason();
        let ctx = self.ctx.recreate(surface)?;
        tracing::info!(%reason, adapter = %ctx.summary(), generation = ctx.generation, "GPU device recreated");
        self.pipelines = Pipelines::new(&ctx.device);
        self.ctx = ctx;
        self.source = None;
        if let Some(frame) = self.current.take() {
            self.upload_with_transfer(&frame, self.current_transfer)?;
        }
        Ok(true)
    }
}
