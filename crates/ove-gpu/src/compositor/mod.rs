//! The GPU compositing backend (design D1): `ove-render`'s [`Backend`] on wgpu compute shaders.
//!
//! Images are `rgba8unorm` storage textures; every operation reads its inputs and writes a fresh output texture
//! (ping-pong), rounding to 8 bits exactly where the CPU reference does, so the CPU backend stays the oracle and the
//! two agree within the parity tolerance. Layer drawing with all 16 blend modes, the basic grade, LUTs and baked
//! grade lattices, partial-strength mixing and the final alpha pass run natively. Every other operation (effects,
//! transition masks, captions) falls back per layer: the image is read back, the CPU code runs, and the result is
//! uploaded (design D2).

mod effects;
mod select;
mod shaders;

pub use effects::PORTED as NATIVE_EFFECTS;

pub use select::{Choice, SelectOptions, Selection, select, select_with, self_test};

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use ove_render::backend::{Backend, PendingRead, ReadLayout, Ready, Slab, Tex};
use ove_render::canvas::{DrawParams, Place, Rgba};
use ove_render::color::Lut;
use ove_render::eval::{Blend, Grade};
use wgpu::util::DeviceExt;

use crate::renderer::{AdapterSummary, GpuContext, GpuError, GpuOptions};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Largest LUT (per side) uploaded to the GPU; larger ones run on the CPU.
const MAX_LUT_SIDE: usize = 65;

struct Image {
    tex: wgpu::Texture,
    w: u32,
    h: u32,
}

struct Pipes {
    draw: wgpu::ComputePipeline,
    grade: wgpu::ComputePipeline,
    lut: wgpu::ComputePipeline,
    mix: wgpu::ComputePipeline,
    opaque: wgpu::ComputePipeline,
    fill: wgpu::ComputePipeline,
}

fn pipeline(device: &wgpu::Device, label: &str, source: String) -> wgpu::ComputePipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    })
}

/// A pipeline whose shader is checked: `None` (logged) when the driver rejects it, so the caller can fall back to
/// the CPU instead of producing empty frames.
fn checked_pipeline(device: &wgpu::Device, label: &str, source: String) -> Option<wgpu::ComputePipeline> {
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let p = pipeline(device, label, source);
    match pollster::block_on(scope.pop()) {
        None => Some(p),
        Some(e) => {
            tracing::warn!(shader = label, "GPU shader rejected; using the CPU for it: {e}");
            None
        }
    }
}

impl Pipes {
    fn new(device: &wgpu::Device) -> Pipes {
        Pipes {
            draw: pipeline(device, "compositor draw", shaders::draw()),
            grade: pipeline(device, "compositor grade", shaders::grade()),
            lut: pipeline(device, "compositor lut", shaders::lut()),
            mix: pipeline(device, "compositor mix", shaders::mix()),
            opaque: pipeline(device, "compositor opaque", shaders::opaque()),
            fill: pipeline(device, "compositor fill", shaders::fill()),
        }
    }
}

/// Counters for the diagnostics overlay and the readback-cost risk (design: Risks).
#[derive(Debug, Default)]
pub struct Counters {
    /// Compute passes run.
    pub passes: AtomicU64,
    /// Operations that fell back to the CPU (readback, CPU code, upload).
    pub cpu_fallbacks: AtomicU64,
    /// Bytes read back from the GPU.
    pub readback_bytes: AtomicU64,
    /// Bytes uploaded to the GPU.
    pub upload_bytes: AtomicU64,
}

/// One binding of a compute pass.
enum Bind<'a> {
    Buffer(&'a wgpu::Buffer),
    Texture(&'a wgpu::TextureView),
}

/// `blendMode` as the shader's mode number.
fn mode(b: Blend) -> u32 {
    match b {
        Blend::Normal => 0,
        Blend::Multiply => 1,
        Blend::Screen => 2,
        Blend::Overlay => 3,
        Blend::Darken => 4,
        Blend::Lighten => 5,
        Blend::ColorDodge => 6,
        Blend::ColorBurn => 7,
        Blend::HardLight => 8,
        Blend::SoftLight => 9,
        Blend::Difference => 10,
        Blend::Exclusion => 11,
        Blend::Hue => 12,
        Blend::Saturation => 13,
        Blend::Color => 14,
        Blend::Luminosity => 15,
        Blend::Add => 16,
    }
}

fn f32s(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// The GPU compositing backend.
pub struct GpuBackend {
    ctx: GpuContext,
    pipes: Pipes,
    images: Slab<Image>,
    /// Spare textures by size, reused as ping-pong outputs.
    /// Spare textures by size, with the batch they were released in (see [`GpuBackend::upload_texture`]).
    pool: HashMap<(u32, u32), Vec<(wgpu::Texture, u64)>>,
    /// The commands recorded since the last submit: a frame's passes go to the GPU in one submit (a submit per pass
    /// cost about 0.3 ms of CPU each).
    enc: Option<wgpu::CommandEncoder>,
    /// Submits so far.
    batch: u64,
    /// Uploaded lattices by the address of their `Arc<Lut>`.
    luts: HashMap<usize, (Weak<Lut>, wgpu::Buffer)>,
    /// Ported effects' pipelines, built on first use (`None`: the driver rejected the shader; CPU fallback).
    fx: HashMap<&'static str, Option<wgpu::ComputePipeline>>,
    /// The transition mask pipeline, built on first use (inner `None`: rejected by the driver; CPU fallback).
    mask: Option<Option<wgpu::ComputePipeline>>,
    /// The scope binning pipeline, built on first use.
    scope_pipe: Option<Option<wgpu::ComputePipeline>>,
    /// The two Gaussian blur passes, built on first use (inner `None`: rejected by the driver; CPU fallback).
    blur_pipes: Option<Option<(wgpu::ComputePipeline, wgpu::ComputePipeline)>>,
    pub counters: Arc<Counters>,
    /// Readback buffers of [`Backend::read_later`], returned by the frames when they have been read.
    read_pool: Arc<std::sync::Mutex<Vec<wgpu::Buffer>>>,
    /// The blur's intermediate buffer (see [`GpuBackend::blur`]).
    blur_mid: Option<wgpu::Buffer>,
    /// The last readback buffer (see [`GpuBackend::readback_buffer`]).
    readback: Option<wgpu::Buffer>,
    /// Upload staging buffers (see [`Staging`]): free ones (mapped again, or being mapped) and the ones the current
    /// batch copies from.
    staging: Vec<Staging>,
    staging_used: Vec<Staging>,
    /// The RGBA → NV12 pass, built on first use (inner `None`: rejected by the driver), and its output buffer.
    nv12_pipe: Option<Option<wgpu::ComputePipeline>>,
    nv12_out: Option<wgpu::Buffer>,
}

/// A buffer the CPU writes a picture into and the GPU copies to a texture. It is written while mapped, copied by
/// the batch it was used in, and mapped again after that batch is submitted, for a later frame.
struct Staging {
    buffer: wgpu::Buffer,
    /// Mapped and free to write.
    ready: Arc<std::sync::atomic::AtomicBool>,
}

/// Staging buffers kept for later frames (four layers in each of three frames in flight).
const STAGING_POOL: usize = 12;

impl GpuBackend {
    /// A backend on an opened GPU.
    pub fn new(ctx: GpuContext) -> GpuBackend {
        let pipes = Pipes::new(&ctx.device);
        GpuBackend {
            ctx,
            pipes,
            images: Slab::default(),
            pool: HashMap::new(),
            enc: None,
            batch: 0,
            luts: HashMap::new(),
            fx: HashMap::new(),
            mask: None,
            scope_pipe: None,
            blur_pipes: None,
            counters: Arc::new(Counters::default()),
            readback: None,
            blur_mid: None,
            read_pool: Arc::default(),
            staging: Vec::new(),
            staging_used: Vec::new(),
            nv12_pipe: None,
            nv12_out: None,
        }
    }

    /// Opens the GPU and builds the backend.
    pub fn open(options: GpuOptions) -> Result<GpuBackend, GpuError> {
        GpuContext::new(options).map(GpuBackend::new)
    }

    pub fn adapter(&self) -> AdapterSummary {
        self.ctx.summary()
    }

    pub fn context(&self) -> &GpuContext {
        &self.ctx
    }

    /// A handle that simulates a device loss after the backend has moved into a renderer (tests, diagnostics).
    pub fn loss_handle(&self) -> crate::renderer::LossHandle {
        self.ctx.loss_handle()
    }

    /// The device was lost (driver reset, removal); the backend cannot be used any more.
    pub fn is_lost(&self) -> bool {
        self.ctx.is_lost()
    }

    /// Waits until the GPU has finished all submitted work (timings).
    pub fn finish(&mut self) {
        self.submit();
        let _ = self.ctx.wait(None, "the compositor's work");
    }

    /// The command encoder of the current batch.
    fn enc(&mut self) -> &mut wgpu::CommandEncoder {
        let device = &self.ctx.device;
        self.enc.get_or_insert_with(|| device.create_command_encoder(&Default::default()))
    }

    /// Submits the recorded commands (and the uploads written since the last submit, which run before them).
    fn submit(&mut self) -> wgpu::SubmissionIndex {
        let cmds: Vec<wgpu::CommandBuffer> = self.enc.take().map(|e| e.finish()).into_iter().collect();
        self.batch += 1;
        let index = self.ctx.queue.submit(cmds);
        // The staging buffers this batch copied from are mapped again once the GPU is done with them.
        for s in self.staging_used.drain(..) {
            let ready = s.ready.clone();
            s.buffer.slice(..).map_async(wgpu::MapMode::Write, move |r| {
                if r.is_ok() {
                    ready.store(true, Ordering::Release);
                }
            });
            if self.staging.len() < STAGING_POOL {
                self.staging.push(s);
            }
        }
        index
    }

    /// A mapped staging buffer of `size` bytes: a free one, else a new one (mapped at creation).
    fn staging_buffer(&mut self, size: u64) -> Staging {
        if self.staging.iter().any(|s| s.buffer.size() == size && !s.ready.load(Ordering::Acquire)) {
            // Let finished mappings call back.
            let _ = self.ctx.device.poll(wgpu::PollType::Poll);
        }
        self.staging.retain(|s| s.buffer.size() == size || !s.ready.load(Ordering::Acquire));
        if let Some(i) = self.staging.iter().position(|s| s.buffer.size() == size && s.ready.load(Ordering::Acquire)) {
            return self.staging.swap_remove(i);
        }
        let buffer = self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("compositor upload"),
            size,
            usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: true,
        });
        Staging { buffer, ready: Arc::new(std::sync::atomic::AtomicBool::new(true)) }
    }

    /// Uploads `imgs` into new images: each picture is copied into a mapped staging buffer (on threads of their own
    /// when there are several; wgpu's queue writes hold one lock for their copies, so they ran one after the other),
    /// then the batch copies the buffers to the textures, in order with the passes that use them.
    fn upload_staged(&mut self, imgs: &[Arc<Rgba>]) -> Vec<Tex> {
        let row = |img: &Rgba| img.w as u64 * 4;
        // Rows must start at 256-byte steps for a buffer-to-texture copy; other widths take the queue write.
        let staged =
            |img: &Rgba| img.w > 0 && img.h > 0 && row(img) % u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) == 0;
        let texs: Vec<wgpu::Texture> = imgs.iter().map(|img| self.upload_texture(img.w, img.h)).collect();
        let buffers: Vec<Option<Staging>> =
            imgs.iter().map(|img| staged(img).then(|| self.staging_buffer(row(img) * u64::from(img.h)))).collect();
        let fill = |s: &Staging, img: &Rgba| {
            s.ready.store(false, Ordering::Release);
            if let Ok(mut view) = s.buffer.slice(..).get_mapped_range_mut() {
                view.copy_from_slice(&img.data[..view.len()]);
            }
            s.buffer.unmap();
        };
        if imgs.len() > 1 {
            std::thread::scope(|scope| {
                for (s, img) in buffers.iter().zip(imgs) {
                    if let Some(s) = s {
                        scope.spawn(move || fill(s, img));
                    }
                }
            });
        } else {
            for (s, img) in buffers.iter().zip(imgs) {
                if let Some(s) = s {
                    fill(s, img);
                }
            }
        }
        let mut out = Vec::with_capacity(imgs.len());
        for ((tex, img), s) in texs.into_iter().zip(imgs).zip(buffers) {
            match s {
                Some(s) => {
                    self.enc().copy_buffer_to_texture(
                        wgpu::TexelCopyBufferInfo {
                            buffer: &s.buffer,
                            layout: wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(img.w * 4),
                                rows_per_image: Some(img.h),
                            },
                        },
                        tex.as_image_copy(),
                        wgpu::Extent3d { width: img.w, height: img.h, depth_or_array_layers: 1 },
                    );
                    self.counters.upload_bytes.fetch_add(img.data.len() as u64, Ordering::Relaxed);
                    self.staging_used.push(s);
                }
                None => self.write(&tex, img),
            }
            out.push(self.images.insert(Image { tex, w: img.w, h: img.h }));
        }
        out
    }

    /// The counts of `scope` for image `t` (`ove_render::scopes::SIZE`² bins), from a compute pass with atomic
    /// counters; the same integer binning as `ove_render::scopes::bin`. `None` when the GPU cannot run it.
    pub fn scope(&mut self, t: Tex, scope: ove_render::scopes::Scope) -> Option<Vec<u32>> {
        let n = ove_render::scopes::SIZE * ove_render::scopes::SIZE;
        // The passes that made `t` go first.
        self.submit();
        let img = self.images.get(t)?;
        let (w, h) = (img.w, img.h);
        let view = img.tex.create_view(&Default::default());
        let pipeline = match &self.scope_pipe {
            Some(p) => p.clone()?,
            None => {
                let p = checked_pipeline(&self.ctx.device, "scope", effects::SCOPE.to_string());
                self.scope_pipe = Some(p.clone());
                p?
            }
        };
        let kind = match scope {
            ove_render::scopes::Scope::Waveform => 0u32,
            ove_render::scopes::Scope::Parade => 1,
            ove_render::scopes::Scope::Vectorscope => 2,
        };
        let head = self.uniform(&[kind, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
        let bytes = (n * 4) as u64;
        let counts = self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scope counts"),
            size: bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let readback = self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scope readback"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let group = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scope"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: head.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: counts.as_entire_binding() },
            ],
        });
        let mut encoder = self.ctx.device.create_command_encoder(&Default::default());
        encoder.clear_buffer(&counts, 0, None);
        {
            let mut pass = encoder
                .begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("scope"), timestamp_writes: None });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        encoder.copy_buffer_to_buffer(&counts, 0, &readback, 0, bytes);
        self.ctx.queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.ctx.wait(None, "a scope").ok()?;
        crate::renderer::wait_for_mapping(&rx, &self.ctx.lost_flag(), "a scope's readback").ok()?;
        let mapped = slice.get_mapped_range().ok()?;
        let out = mapped.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        drop(mapped);
        readback.unmap();
        Some(out)
    }

    /// Images currently held.
    pub fn held(&self) -> usize {
        self.images.len()
    }

    /// Rebuilds the layer-drawing shader from edited source. For tests that check a wrong shader is caught by the
    /// parity harness; never used by the app.
    #[doc(hidden)]
    pub fn rebuild_draw_shader(&mut self, edit: impl Fn(String) -> String) {
        self.pipes.draw = pipeline(&self.ctx.device, "compositor draw (edited)", edit(shaders::draw()));
    }

    /// A texture for a pass to write: any spare one, since commands run in the order they are recorded.
    fn texture(&mut self, w: u32, h: u32) -> wgpu::Texture {
        let (w, h) = (w.max(1), h.max(1));
        if let Some((t, _)) = self.pool.get_mut(&(w, h)).and_then(Vec::pop) {
            return t;
        }
        self.new_texture(w, h)
    }

    /// A texture to write pixels into with the queue. Queue writes run before the commands of the next submit, so a
    /// texture released in the current batch (still read or written by its commands) is not reused for one.
    fn upload_texture(&mut self, w: u32, h: u32) -> wgpu::Texture {
        let (w, h) = (w.max(1), h.max(1));
        let batch = self.batch;
        if let Some(spare) = self.pool.get_mut(&(w, h))
            && let Some(i) = spare.iter().position(|(_, b)| *b < batch)
        {
            return spare.swap_remove(i).0;
        }
        self.new_texture(w, h)
    }

    fn new_texture(&self, w: u32, h: u32) -> wgpu::Texture {
        self.ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("compositor image"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    }

    fn recycle(&mut self, tex: wgpu::Texture) {
        let key = (tex.width(), tex.height());
        let batch = self.batch;
        let spare = self.pool.entry(key).or_default();
        if spare.len() < 8 {
            spare.push((tex, batch));
        }
    }

    fn write(&self, tex: &wgpu::Texture, img: &Rgba) {
        write_texture(&self.ctx.queue, &self.counters, tex, img);
    }

    fn insert(&mut self, img: &Rgba) -> Tex {
        let tex = self.upload_texture(img.w, img.h);
        self.write(&tex, img);
        self.images.insert(Image { tex, w: img.w, h: img.h })
    }

    /// The readback buffer, kept for the next frame of the same size (a mapped buffer of 8 MB at 1080p, 33 MB at
    /// 2160p made for every frame cost more than the copy itself).
    fn readback_buffer(&mut self, size: u64) -> wgpu::Buffer {
        if let Some(b) = &self.readback
            && b.size() == size
        {
            return b.clone();
        }
        let b = self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("compositor readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        self.readback = Some(b.clone());
        b
    }

    /// Converts `tex` to NV12 into a pooled readback buffer, maps it, and returns at once; `None` when the size does
    /// not suit the pass (width a multiple of 4, even height) or the driver rejected it.
    fn read_texture_later_nv12(&mut self, tex: &wgpu::Texture, w: u32, h: u32) -> Option<Box<dyn PendingRead>> {
        if w == 0 || h == 0 || !w.is_multiple_of(4) || !h.is_multiple_of(2) {
            return None;
        }
        let pipe = match &self.nv12_pipe {
            Some(p) => p.clone()?,
            None => {
                let p = checked_pipeline(&self.ctx.device, "export nv12", shaders::nv12());
                self.nv12_pipe = Some(p.clone());
                p?
            }
        };
        let size = u64::from(w) * u64::from(h) * 3 / 2;
        let out = match &self.nv12_out {
            Some(b) if b.size() == size => b.clone(),
            _ => {
                let b = self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("export nv12"),
                    size,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                });
                self.nv12_out = Some(b.clone());
                b
            }
        };
        let dims = self.uniform(&[w, h, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
        let view = tex.create_view(&Default::default());
        let group = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("export nv12"),
            layout: &pipe.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: dims.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: out.as_entire_binding() },
            ],
        });
        {
            let mut cpass = self.enc().begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("export nv12"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&pipe);
            cpass.set_bind_group(0, &group, &[]);
            cpass.dispatch_workgroups((w / 4).div_ceil(8), (h / 2).div_ceil(8), 1);
        }
        self.counters.passes.fetch_add(1, Ordering::Relaxed);
        let buffer = self.pooled_readback(size);
        self.enc().copy_buffer_to_buffer(&out, 0, &buffer, 0, size);
        let index = self.submit();
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.counters.readback_bytes.fetch_add(size, Ordering::Relaxed);
        Some(Box::new(GpuRead {
            device: self.ctx.device.clone(),
            lost: self.ctx.lost_flag(),
            buffer: Some(buffer),
            index,
            mapped: rx,
            w,
            h,
            stride: w as usize,
            layout: ReadLayout::Nv12,
            pool: self.read_pool.clone(),
        }))
    }

    /// A readback buffer of `size` bytes from the pool of frames read back later, else a new one.
    fn pooled_readback(&mut self, size: u64) -> wgpu::Buffer {
        let pooled = {
            let mut pool = self.read_pool.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            pool.retain(|b| b.size() == size);
            pool.pop()
        };
        pooled.unwrap_or_else(|| {
            self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("compositor readback (pooled)"),
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        })
    }

    /// Copies `tex` into a pooled readback buffer, maps it, and returns at once (see [`GpuRead`]).
    fn read_texture_later(&mut self, tex: &wgpu::Texture, w: u32, h: u32) -> Box<dyn PendingRead> {
        if w == 0 || h == 0 {
            return Box::new(Ready(Arc::new(Rgba::new(w, h))));
        }
        let row = w * 4;
        let padded = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let size = u64::from(padded) * u64::from(h);
        let buffer = self.pooled_readback(size);
        self.enc().copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let index = self.submit();
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.counters.readback_bytes.fetch_add(u64::from(row) * u64::from(h), Ordering::Relaxed);
        Box::new(GpuRead {
            device: self.ctx.device.clone(),
            lost: self.ctx.lost_flag(),
            buffer: Some(buffer),
            index,
            mapped: rx,
            w,
            h,
            stride: padded as usize,
            layout: ReadLayout::Rgba,
            pool: self.read_pool.clone(),
        })
    }

    fn read_texture(&mut self, tex: &wgpu::Texture, w: u32, h: u32) -> Result<Rgba, GpuError> {
        if w == 0 || h == 0 {
            return Ok(Rgba::new(w, h));
        }
        let row = w * 4;
        let padded = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.readback_buffer(u64::from(padded) * u64::from(h));
        self.enc().copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.submit();
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.ctx.wait(None, "a frame's readback")?;
        crate::renderer::wait_for_mapping(&rx, &self.ctx.lost_flag(), "a frame's readback")?;
        let mapped = slice.get_mapped_range().map_err(|e| GpuError::Readback(e.to_string()))?;
        let data = if padded == row {
            mapped[..(row * h) as usize].to_vec()
        } else {
            let mut data = Vec::with_capacity((row * h) as usize);
            for r in 0..h as usize {
                let start = r * padded as usize;
                data.extend_from_slice(&mapped[start..start + row as usize]);
            }
            data
        };
        drop(mapped);
        buffer.unmap();
        self.counters.readback_bytes.fetch_add(data.len() as u64, Ordering::Relaxed);
        Ok(Rgba { w, h, data })
    }

    /// Runs `pipe` over a `w`×`h` output with the given bindings (the output storage texture is added as the last
    /// binding), and returns the output texture.
    fn pass(&mut self, pipe: Pipe, binds: &[(u32, Bind<'_>)], out_binding: u32, w: u32, h: u32) -> wgpu::Texture {
        let pipeline = match pipe {
            Pipe::Draw => self.pipes.draw.clone(),
            Pipe::Grade => self.pipes.grade.clone(),
            Pipe::Lut => self.pipes.lut.clone(),
            Pipe::Mix => self.pipes.mix.clone(),
            Pipe::Opaque => self.pipes.opaque.clone(),
            Pipe::Fill => self.pipes.fill.clone(),
            Pipe::Other(p) => p,
        };
        let pipeline = &pipeline;
        let out = self.texture(w, h);
        let out_view = out.create_view(&Default::default());
        let mut entries: Vec<wgpu::BindGroupEntry<'_>> = binds
            .iter()
            .map(|(b, r)| wgpu::BindGroupEntry {
                binding: *b,
                resource: match r {
                    Bind::Buffer(buf) => buf.as_entire_binding(),
                    Bind::Texture(v) => wgpu::BindingResource::TextureView(v),
                },
            })
            .collect();
        entries.push(wgpu::BindGroupEntry {
            binding: out_binding,
            resource: wgpu::BindingResource::TextureView(&out_view),
        });
        let group = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("compositor pass"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        {
            let mut cpass = self
                .enc()
                .begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("compositor"), timestamp_writes: None });
            cpass.set_pipeline(pipeline);
            cpass.set_bind_group(0, &group, &[]);
            cpass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        self.counters.passes.fetch_add(1, Ordering::Relaxed);
        out
    }

    fn uniform(&self, bytes: &[u8]) -> wgpu::Buffer {
        self.ctx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("compositor params"),
            contents: bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        })
    }

    fn storage(&self, bytes: &[u8]) -> wgpu::Buffer {
        self.ctx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("compositor data"),
            contents: bytes,
            usage: wgpu::BufferUsages::STORAGE,
        })
    }

    /// Replaces the texture of `t` with `tex` (the old one goes back to the pool).
    fn replace(&mut self, t: Tex, tex: wgpu::Texture) {
        let old = match self.images.get_mut(t) {
            Some(img) => std::mem::replace(&mut img.tex, tex),
            None => tex,
        };
        self.recycle(old);
    }

    /// Runs a one-input pass (`src` at binding 1, output at 2, parameters at 0, extra data at 3) on `t` in place.
    fn unary(&mut self, t: Tex, pipe: Pipe, params: Option<&wgpu::Buffer>, data: Option<&wgpu::Buffer>) {
        let Some(img) = self.images.get(t) else { return };
        let (w, h) = (img.w, img.h);
        if w == 0 || h == 0 {
            return;
        }
        let view = img.tex.create_view(&Default::default());
        let mut binds = vec![(1, Bind::Texture(&view))];
        if let Some(p) = params {
            binds.push((0, Bind::Buffer(p)));
        }
        if let Some(d) = data {
            binds.push((3, Bind::Buffer(d)));
        }
        let out = self.pass(pipe, &binds, 2, w, h);
        self.replace(t, out);
    }

    /// The lattice of `lut` on the GPU (cached while the `Arc` lives).
    fn lattice(&mut self, lut: &Arc<Lut>) -> wgpu::Buffer {
        self.luts.retain(|_, (w, _)| w.strong_count() > 0);
        let key = Arc::as_ptr(lut) as usize;
        if let Some((w, b)) = self.luts.get(&key)
            && w.upgrade().is_some_and(|l| Arc::ptr_eq(&l, lut))
        {
            return b.clone();
        }
        let flat: Vec<f32> = lut.data.iter().flat_map(|c| [c[0], c[1], c[2], 0.0]).collect();
        let buf = self.storage(&f32s(&flat));
        self.luts.insert(key, (Arc::downgrade(lut), buf.clone()));
        buf
    }
}

/// Writes `img` into `tex` through the queue (a staging copy now, the texture copy at the next submit). Callable from
/// several threads at once: the copy into staging memory runs outside the queue's lock.
fn write_texture(queue: &wgpu::Queue, counters: &Counters, tex: &wgpu::Texture, img: &Rgba) {
    if img.w == 0 || img.h == 0 {
        return;
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &img.data,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(img.w * 4), rows_per_image: Some(img.h) },
        wgpu::Extent3d { width: img.w, height: img.h, depth_or_array_layers: 1 },
    );
    counters.upload_bytes.fetch_add(img.data.len() as u64, Ordering::Relaxed);
}

/// Readback buffers kept for the next frames of the same size (one per frame in flight).
const READ_POOL: usize = 4;

/// A frame being copied to a mapped buffer. Waiting polls the device only up to its own submission, so a thread
/// that waits for frame N does not wait for the work of frame N + 1 submitted since.
struct GpuRead {
    device: wgpu::Device,
    /// The device's lost flag: set when the read does not finish within [`crate::renderer::GPU_WAIT`].
    lost: Arc<std::sync::atomic::AtomicBool>,
    buffer: Option<wgpu::Buffer>,
    index: wgpu::SubmissionIndex,
    mapped: std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    w: u32,
    h: u32,
    stride: usize,
    layout: ReadLayout,
    pool: Arc<std::sync::Mutex<Vec<wgpu::Buffer>>>,
}

impl PendingRead for GpuRead {
    fn size(&self) -> (u32, u32) {
        (self.w, self.h)
    }

    fn layout(&self) -> ReadLayout {
        self.layout
    }

    fn with_pixels(mut self: Box<Self>, f: &mut dyn FnMut(&[u8], usize)) {
        let Some(buffer) = self.buffer.take() else { return };
        let waiting = std::time::Instant::now();
        let ok =
            crate::renderer::wait_for_gpu(&self.device, &self.lost, Some(self.index.clone()), "a frame's readback")
                .and_then(|()| crate::renderer::wait_for_mapping(&self.mapped, &self.lost, "a frame's readback"))
                .is_ok();
        ove_render::stages::record(ove_render::stages::Stage::Readback, waiting.elapsed().as_secs_f64() * 1e3);
        let rows = if self.layout == ReadLayout::Nv12 { self.h as usize * 3 / 2 } else { self.h as usize };
        if !ok {
            tracing::error!("GPU readback failed");
            let black = vec![0u8; self.stride * rows];
            f(&black, self.stride);
            return;
        }
        {
            let slice = buffer.slice(..);
            match slice.get_mapped_range() {
                Ok(mapped) => f(&mapped, self.stride),
                Err(e) => {
                    tracing::error!("GPU readback failed: {e}");
                    f(&vec![0u8; self.stride * rows], self.stride);
                }
            }
        }
        buffer.unmap();
        let mut pool = self.pool.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if pool.len() < READ_POOL {
            pool.push(buffer);
        }
    }
}

#[derive(Clone)]
enum Pipe {
    Draw,
    Grade,
    Lut,
    Mix,
    Opaque,
    Fill,
    /// A ported effect or the transition mask.
    Other(wgpu::ComputePipeline),
}

/// The destination pixels a draw touches (as `canvas::draw` computes them), or `None` when it draws nothing.
fn draw_box(dw: u32, dh: u32, sw: f64, sh: f64, place: &Place, crop: [f64; 4]) -> Option<[u32; 4]> {
    let [crop_l, crop_r, crop_t, crop_b] = crop;
    let th = place.rotation.to_radians();
    let (sin, cos) = th.sin_cos();
    let corners = [(crop_l, crop_t), (crop_r, crop_t), (crop_l, crop_b), (crop_r, crop_b)];
    let (mut minx, mut miny, mut maxx, mut maxy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (u, v) in corners {
        let (lx, ly) = ((u - sw / 2.0) * place.sx, (v - sh / 2.0) * place.sy);
        let (x, y) = (lx * cos - ly * sin + place.cx, lx * sin + ly * cos + place.cy);
        minx = minx.min(x);
        miny = miny.min(y);
        maxx = maxx.max(x);
        maxy = maxy.max(y);
    }
    let x0 = minx.floor().max(0.0) as u32;
    let y0 = miny.floor().max(0.0) as u32;
    let x1 = (maxx.ceil().max(0.0) as u32).min(dw);
    let y1 = (maxy.ceil().max(0.0) as u32).min(dh);
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

/// For each row of `bbox`, the destination pixels `[x0, x1)` whose centre maps inside the cropped source, decided
/// with the reference's own f64 arithmetic (`canvas::draw`). The mapped area is convex, so each row is one span.
fn draw_spans(bbox: [u32; 4], sw: f64, sh: f64, place: &Place, crop: [f64; 4]) -> Vec<[u32; 2]> {
    let [crop_l, crop_r, crop_t, crop_b] = crop;
    let (sin, cos) = place.rotation.to_radians().sin_cos();
    let uv = |x: u32, dy: f64| {
        let dx = x as f64 + 0.5 - place.cx;
        let rx = dx * cos + dy * sin;
        let ry = -dx * sin + dy * cos;
        (rx / place.sx + sw / 2.0, ry / place.sy + sh / 2.0)
    };
    let inside = |x: u32, dy: f64| {
        let (u, v) = uv(x, dy);
        !(u < crop_l || u >= crop_r || v < crop_t || v >= crop_b)
    };
    let [bx0, by0, bx1, by1] = bbox;
    let mut out = Vec::with_capacity((by1 - by0) as usize);
    for y in by0..by1 {
        let dy = y as f64 + 0.5 - place.cy;
        // u and v are linear in x: x-ranges from the four edges, then exact checks around the ends.
        let (au, bu) = (cos / place.sx, ((0.5 - place.cx) * cos + dy * sin) / place.sx + sw / 2.0);
        let (av, bv) = (-sin / place.sy, (-(0.5 - place.cx) * sin + dy * cos) / place.sy + sh / 2.0);
        let (mut lo, mut hi) = (bx0 as f64, bx1 as f64);
        for (a, b, min, max) in [(au, bu, crop_l, crop_r), (av, bv, crop_t, crop_b)] {
            if a.abs() < 1e-12 {
                if b < min || b >= max {
                    hi = lo;
                }
            } else {
                let (e0, e1) = ((min - b) / a, (max - b) / a);
                lo = lo.max(e0.min(e1));
                hi = hi.min(e0.max(e1));
            }
        }
        let clamp = |v: f64| v.clamp(bx0 as f64, bx1 as f64) as u32;
        let (mut x0, mut x1) = (clamp(lo.floor() - 1.0), clamp(hi.ceil() + 1.0));
        while x0 < x1 && !inside(x0, dy) {
            x0 += 1;
        }
        while x1 > x0 && !inside(x1 - 1, dy) {
            x1 -= 1;
        }
        out.push([x0, x1]);
    }
    out
}

impl Backend for GpuBackend {
    fn name(&self) -> &'static str {
        "gpu"
    }

    fn create(&mut self, w: u32, h: u32, fill: [u8; 4]) -> Tex {
        // Filled by a compute pass: no picture of the frame's size is made and uploaded for every new image.
        let colour = self.uniform(&f32s(&fill.map(|c| f32::from(c) / 255.0)));
        let tex = self.pass(Pipe::Fill, &[(0, Bind::Buffer(&colour))], 1, w, h);
        self.images.insert(Image { tex, w, h })
    }

    fn upload(&mut self, img: &Arc<Rgba>) -> Tex {
        self.upload_staged(std::slice::from_ref(img)).pop().unwrap_or_else(|| self.insert(img))
    }

    fn upload_many(&mut self, imgs: &[Arc<Rgba>]) -> Vec<Tex> {
        self.upload_staged(imgs)
    }

    fn trim(&mut self) {
        // An idle preview gives back the memory kept for the next frames.
        self.submit();
        self.staging.clear();
        self.staging_used.clear();
        self.pool.clear();
        self.readback = None;
        self.blur_mid = None;
        self.nv12_out = None;
        self.read_pool.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    }

    fn read(&mut self, t: Tex) -> Rgba {
        let Some(img) = self.images.get(t) else { return Rgba::new(0, 0) };
        let (tex, w, h) = (img.tex.clone(), img.w, img.h);
        match self.read_texture(&tex, w, h) {
            Ok(r) => r,
            Err(e) => {
                tracing::error!("GPU readback failed: {e}");
                Rgba::new(w, h)
            }
        }
    }

    fn release(&mut self, t: Tex) {
        if let Some(img) = self.images.remove(t) {
            self.recycle(img.tex);
        }
    }

    fn size(&self, t: Tex) -> (u32, u32) {
        self.images.get(t).map(|i| (i.w, i.h)).unwrap_or((0, 0))
    }

    fn healthy(&self) -> bool {
        !self.ctx.is_lost()
    }

    fn flush(&mut self) {
        self.finish();
    }

    fn read_later(&mut self, t: Tex) -> Box<dyn PendingRead> {
        let Some(img) = self.images.get(t) else { return Box::new(Ready(Arc::new(Rgba::new(0, 0)))) };
        let (tex, w, h) = (img.tex.clone(), img.w, img.h);
        self.read_texture_later(&tex, w, h)
    }

    fn read_later_nv12(&mut self, t: Tex) -> Option<Box<dyn PendingRead>> {
        let img = self.images.get(t)?;
        let (tex, w, h) = (img.tex.clone(), img.w, img.h);
        self.read_texture_later_nv12(&tex, w, h)
    }

    fn cpu(&mut self, t: Tex, f: &mut dyn FnMut(&mut Rgba)) {
        let mut img = self.read(t);
        f(&mut img);
        self.counters.cpu_fallbacks.fetch_add(1, Ordering::Relaxed);
        match self.images.get(t).map(|i| (i.w, i.h)) {
            Some((w, h)) if (w, h) == (img.w, img.h) => {
                let tex = self.upload_texture(w, h);
                self.write(&tex, &img);
                self.replace(t, tex);
            }
            Some(_) => {
                let tex = self.upload_texture(img.w, img.h);
                self.write(&tex, &img);
                if let Some(slot) = self.images.get_mut(t) {
                    let old = std::mem::replace(slot, Image { tex, w: img.w, h: img.h });
                    self.recycle(old.tex);
                }
            }
            None => {}
        }
    }

    fn copy(&mut self, t: Tex) -> Tex {
        let Some((w, h)) = self.images.get(t).map(|i| (i.w, i.h)) else { return self.create(0, 0, [0; 4]) };
        let out = self.texture(w, h);
        if let Some(img) = self.images.get(t) {
            let src = img.tex.clone();
            self.enc().copy_texture_to_texture(
                src.as_image_copy(),
                out.as_image_copy(),
                wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
            );
        }
        self.images.insert(Image { tex: out, w, h })
    }

    fn draw(&mut self, dst: Tex, src: Tex, place: Place, p: &DrawParams) {
        if dst == src {
            let copy = self.copy(src);
            self.draw(dst, copy, place, p);
            self.release(copy);
            return;
        }
        let (Some(d), Some(s)) = (self.images.get(dst), self.images.get(src)) else { return };
        let (dw, dh, sw, sh) = (d.w, d.h, s.w as f64, s.h as f64);
        if s.w == 0 || s.h == 0 || dw == 0 || dh == 0 || p.opacity <= 0.0 || place.sx == 0.0 || place.sy == 0.0 {
            return;
        }
        let crop = [
            sw * p.crop[3] as f64 / 100.0,
            sw - sw * p.crop[1] as f64 / 100.0,
            sh * p.crop[0] as f64 / 100.0,
            sh - sh * p.crop[2] as f64 / 100.0,
        ];
        if crop[1] <= crop[0] || crop[3] <= crop[2] {
            return;
        }
        let Some(bbox) = draw_box(dw, dh, sw, sh, &place, crop) else { return };
        let (sin, cos) = place.rotation.to_radians().sin_cos();
        let mut bytes = f32s(&[
            place.cx as f32,
            place.cy as f32,
            place.sx as f32,
            place.sy as f32,
            cos as f32,
            sin as f32,
            sw as f32,
            sh as f32,
            crop[0] as f32,
            crop[1] as f32,
            crop[2] as f32,
            crop[3] as f32,
            p.radius.max(0.0),
            p.opacity,
            mode(p.blend) as f32,
            0.0,
        ]);
        bytes.extend(bbox.iter().flat_map(|v| v.to_le_bytes()));
        let params = self.uniform(&bytes);
        let spans: Vec<u8> =
            draw_spans(bbox, sw, sh, &place, crop).iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        let spans = self.storage(&spans);
        let dv = d.tex.create_view(&Default::default());
        let sv = s.tex.create_view(&Default::default());
        let out = self.pass(
            Pipe::Draw,
            &[(0, Bind::Buffer(&params)), (1, Bind::Texture(&dv)), (2, Bind::Texture(&sv)), (4, Bind::Buffer(&spans))],
            3,
            dw,
            dh,
        );
        self.replace(dst, out);
    }

    fn grade(&mut self, t: Tex, g: &Grade) {
        let tables = ove_render::canvas::grade_tables(g);
        let flat: Vec<u8> = tables.iter().flatten().flat_map(|&v| u32::from(v).to_le_bytes()).collect();
        let data = self.storage(&flat);
        let params = self.uniform(&f32s(&[1.0 + g.saturation, g.vibrance, 0.0, 0.0]));
        self.unary(t, Pipe::Grade, Some(&params), Some(&data));
    }

    fn lut(&mut self, t: Tex, lut: &Arc<Lut>, intensity: f32) {
        let k = if intensity.is_finite() { intensity.clamp(0.0, 1.0) } else { 0.0 };
        if k <= 0.0 {
            return;
        }
        if lut.three_d && lut.size > MAX_LUT_SIDE {
            self.cpu(t, &mut |img| ove_render::color::apply_lut(img, lut, k));
            return;
        }
        let data = self.lattice(lut);
        let (a, b) = (lut.domain_min, lut.domain_max);
        let params = self.uniform(&f32s(&[
            a[0],
            a[1],
            a[2],
            0.0,
            b[0],
            b[1],
            b[2],
            1.0,
            lut.size as f32,
            if lut.three_d { 1.0 } else { 0.0 },
            k,
            0.0,
        ]));
        self.unary(t, Pipe::Lut, Some(&params), Some(&data));
    }

    fn mix(&mut self, dst: Tex, before: Tex, k: f32) {
        let (Some(d), Some(b)) = (self.images.get(dst), self.images.get(before)) else { return };
        let (w, h) = (d.w, d.h);
        if (b.w, b.h) != (w, h) || w == 0 || h == 0 {
            return;
        }
        let params = self.uniform(&f32s(&[k, 0.0, 0.0, 0.0]));
        let dv = d.tex.create_view(&Default::default());
        let bv = b.tex.create_view(&Default::default());
        let out = self.pass(
            Pipe::Mix,
            &[(0, Bind::Buffer(&params)), (1, Bind::Texture(&dv)), (2, Bind::Texture(&bv))],
            3,
            w,
            h,
        );
        self.replace(dst, out);
    }

    fn blur(&mut self, t: Tex, sigma: f32) {
        let Some(k) = ove_render::blur::kernel(sigma) else { return };
        let Some(img) = self.images.get(t) else { return };
        let (w, h) = (img.w, img.h);
        if w == 0 || h == 0 {
            return;
        }
        let pipes = match &self.blur_pipes {
            Some(p) => p.clone(),
            None => {
                let d = &self.ctx.device;
                let ph = checked_pipeline(d, "blur horizontal", effects::BLUR_H.to_string());
                let pv = checked_pipeline(d, "blur vertical", format!("{}{}", effects::BLUR_V, effects::CDIV));
                let p = ph.zip(pv);
                self.blur_pipes = Some(p.clone());
                p
            }
        };
        let Some((ph, pv)) = pipes else {
            self.cpu(t, &mut |img| ove_render::blur::gaussian(img, sigma));
            return;
        };
        let n = (k.len() / 2) as u32;
        let head = self.uniform(&[w, h, n, 0u32].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
        let weights = self.storage(&f32s(&k));
        // The intermediate (16 bytes a pixel: 33 MB at 1080p, 133 MB at 2160p) is kept for the next blur of the
        // same size instead of being made for every call.
        let size = u64::from(w) * u64::from(h) * 16;
        let mid = match &self.blur_mid {
            Some(b) if b.size() == size => b.clone(),
            _ => {
                let b = self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("blur mid"),
                    size,
                    usage: wgpu::BufferUsages::STORAGE,
                    mapped_at_creation: false,
                });
                self.blur_mid = Some(b.clone());
                b
            }
        };
        let Some(img) = self.images.get(t) else { return };
        let view = img.tex.create_view(&Default::default());
        let group = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blur horizontal"),
            layout: &ph.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: head.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: mid.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: weights.as_entire_binding() },
            ],
        });
        {
            let mut cpass = self
                .enc()
                .begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("blur"), timestamp_writes: None });
            cpass.set_pipeline(&ph);
            cpass.set_bind_group(0, &group, &[]);
            cpass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        self.counters.passes.fetch_add(1, Ordering::Relaxed);
        let out = self.pass(
            Pipe::Other(pv),
            &[(0, Bind::Buffer(&head)), (1, Bind::Buffer(&mid)), (3, Bind::Buffer(&weights))],
            2,
            w,
            h,
        );
        self.replace(t, out);
    }

    fn opaque(&mut self, t: Tex) {
        self.unary(t, Pipe::Opaque, None, None);
    }

    fn effect(
        &mut self,
        t: Tex,
        id: &str,
        values: &serde_json::Map<String, serde_json::Value>,
        amount: f32,
        time: f32,
    ) -> bool {
        let Some(spec) = ove_render::effects::find(id) else { return false };
        let native = effects::PORTED.iter().find(|p| **p == id).copied();
        let pipeline = native.and_then(|id| match self.fx.get(id) {
            Some(p) => p.clone(),
            None => {
                let p = checked_pipeline(&self.ctx.device, id, effects::source(id).unwrap_or_default());
                self.fx.insert(id, p.clone());
                p
            }
        });
        let Some(pipeline) = pipeline else {
            // Not ported (or rejected by the driver): the CPU code on this layer (readback, effect, upload).
            let mut known = false;
            self.cpu(t, &mut |img| known = ove_render::effects::apply(img, id, values, amount, time));
            return known;
        };
        let amount = if amount.is_finite() { amount.clamp(0.0, 1.0) } else { 0.0 };
        let (w, h) = self.size(t);
        if amount <= 0.0 || w == 0 || h == 0 {
            return true;
        }
        let params = ove_render::effects::Params::resolve(spec, values);
        let mut packed = params.packed(spec);
        packed.extend(effects::extra(id, &params));
        packed.push(0.0); // a storage buffer is never empty
        let time = if time.is_finite() { time } else { 0.0 };
        let generator = spec.group == ove_render::effects::Group::Background;
        let head = self.uniform(&f32s(&[
            w as f32,
            h as f32,
            w as f32 / h as f32,
            time,
            amount,
            if generator { 1.0 } else { 0.0 },
            0.0,
            0.0,
        ]));
        let data = self.storage(&f32s(&packed));
        self.unary(t, Pipe::Other(pipeline), Some(&head), Some(&data));
        true
    }

    fn transition_mask(&mut self, t: Tex, st: &ove_render::transitions::TransState) {
        if !st.has_mask() {
            return;
        }
        let (base, dir) = ove_render::transitions::split(&st.kind, None);
        let kind = match base {
            "wipe" => 0.0,
            "radial-wipe" => 1.0,
            "ink-bleed" => 2.0,
            _ => 3.0,
        };
        let dir = match dir {
            ove_render::transitions::Dir::Left => 0.0,
            ove_render::transitions::Dir::Right => 1.0,
            ove_render::transitions::Dir::Up => 2.0,
            ove_render::transitions::Dir::Down => 3.0,
        };
        let pipeline = match &self.mask {
            Some(p) => p.clone(),
            None => {
                let p = checked_pipeline(&self.ctx.device, "transition mask", effects::MASK.to_string());
                self.mask = Some(p.clone());
                p
            }
        };
        let Some(pipeline) = pipeline else {
            self.cpu(t, &mut |img| st.apply_mask(img));
            return;
        };
        let head = self.uniform(&f32s(&[kind, dir, st.q, 0.0]));
        self.unary(t, Pipe::Other(pipeline), Some(&head), None);
    }
}
