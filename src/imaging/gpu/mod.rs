mod jpeg;
mod overlay;
mod resize;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use image::RgbaImage;

use crate::domain::plan::RenderPlan;
use crate::imaging::watermark;

/// Information about the GPU adapter used for acceleration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuInfo {
    pub name: String,
    pub backend: String,
    pub device_type: String,
}

impl GpuInfo {
    pub fn summary(&self) -> String {
        format!("{} ({}, {})", self.name, self.backend, self.device_type)
    }
}

pub(crate) struct GpuContext {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) jpeg_pipeline: jpeg::JpegPipeline,
    pub(crate) overlay_pipeline: overlay::OverlayPipeline,
    pub(crate) resize_pipeline: resize::ResizePipeline,
    info: GpuInfo,
}

impl GpuContext {
    fn new() -> Result<Self> {
        if std::env::var_os("PHOTOPRESS_DISABLE_GPU").is_some() {
            bail!("GPU acceleration disabled by PHOTOPRESS_DISABLE_GPU");
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
        let adapter = pick_adapter(adapters).context("no compatible GPU adapter found")?;
        let adapter_info = adapter.get_info();
        let info = GpuInfo {
            name: adapter_info.name,
            backend: adapter_info.backend.to_string(),
            device_type: format!("{:?}", adapter_info.device_type),
        };
        let limits = adapter.limits();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("PhotoPress GPU"),
            required_features: wgpu::Features::empty(),
            required_limits: limits,
            memory_hints: wgpu::MemoryHints::Performance,
            ..Default::default()
        }))
        .context("creating the GPU device")?;
        let jpeg_pipeline =
            jpeg::JpegPipeline::new(&device).context("creating the GPU JPEG pipeline")?;
        let overlay_pipeline =
            overlay::OverlayPipeline::new(&device).context("creating the GPU overlay pipeline")?;
        let resize_pipeline =
            resize::ResizePipeline::new(&device).context("creating the GPU resize pipeline")?;
        Ok(Self {
            device,
            queue,
            jpeg_pipeline,
            overlay_pipeline,
            resize_pipeline,
            info,
        })
    }

    pub(crate) fn info(&self) -> &GpuInfo {
        &self.info
    }

    pub(crate) fn encode_jpeg(&self, rgba: &RgbaImage, quality: u8) -> Result<Vec<u8>> {
        jpeg::encode(
            &self.device,
            &self.queue,
            &self.jpeg_pipeline,
            rgba,
            quality,
        )
    }
}

static GPU: OnceLock<Option<GpuContext>> = OnceLock::new();
static GPU_USED: AtomicBool = AtomicBool::new(false);

const MIN_GPU_JPEG_PIXELS: u32 = 1_000_000;
const MIN_GPU_RENDER_PIXELS: u32 = 200_000;
const MIN_GPU_OVERLAY_PIXELS: u32 = 4_000_000;

fn pick_adapter(adapters: Vec<wgpu::Adapter>) -> Option<wgpu::Adapter> {
    adapters
        .into_iter()
        .filter(|adapter| adapter.get_info().device_type != wgpu::DeviceType::Cpu)
        .max_by_key(|adapter| {
            let info = adapter.get_info();
            let device_rank = match info.device_type {
                wgpu::DeviceType::DiscreteGpu => 4,
                wgpu::DeviceType::IntegratedGpu => 3,
                wgpu::DeviceType::VirtualGpu => 2,
                wgpu::DeviceType::Other => 1,
                wgpu::DeviceType::Cpu => 0,
            };
            let backend_rank = match info.backend {
                wgpu::Backend::Vulkan => 3,
                wgpu::Backend::Metal => 2,
                wgpu::Backend::Dx12 => 1,
                _ => 0,
            };
            (device_rank, backend_rank)
        })
}

/// Returns the process-wide GPU context, initializing it on first use.
/// Returns `None` when no hardware GPU is available, so callers can fall back
/// to the CPU implementations.
pub(crate) fn context() -> Option<&'static GpuContext> {
    GPU.get_or_init(|| GpuContext::new().ok()).as_ref()
}

/// Initializes the GPU eagerly (useful to warm up before a batch).
pub fn warm_up() -> bool {
    context().is_some()
}

/// Returns information about the active GPU adapter, if one was initialized.
pub fn active_info() -> Option<GpuInfo> {
    context().map(|context| context.info().clone())
}

/// Returns a human-readable summary of the active GPU adapter, if any.
pub fn active_summary() -> Option<String> {
    active_info().map(|info| info.summary())
}

/// GPU-assisted JPEG encoding. Returns `None` when no GPU is available so the
/// caller can fall back to the CPU encoder transparently.
pub fn encode_jpeg(rgba: &RgbaImage, quality: u8) -> Option<Vec<u8>> {
    if rgba.width().saturating_mul(rgba.height()) < MIN_GPU_JPEG_PIXELS {
        return None;
    }
    let context = context()?;
    let encoded = context.encode_jpeg(rgba, quality).ok()?;
    GPU_USED.store(true, Ordering::Relaxed);
    Some(encoded)
}

/// Resets the per-batch GPU usage flag.
pub fn reset_usage() {
    GPU_USED.store(false, Ordering::Relaxed);
}

/// Whether the GPU encoder actually processed at least one image since the
/// last call to [`reset_usage`].
pub fn was_used() -> bool {
    GPU_USED.load(Ordering::Relaxed)
}

/// Renders the resize and watermark stages on the GPU when GPU acceleration
/// is beneficial. Returns `None` so callers can fall back to the CPU path.
pub fn render_plan(
    base: &image::DynamicImage,
    watermark_image: Option<&RgbaImage>,
    plan: &RenderPlan,
) -> Option<RgbaImage> {
    let pixel_count = base.width().saturating_mul(base.height());
    if let Some((width, height)) = plan.resize_to {
        if pixel_count < MIN_GPU_RENDER_PIXELS {
            return None;
        }
        let context = context()?;
        let base_rgba = base.to_rgba8();
        let resized = resize::resize(
            &context.device,
            &context.queue,
            &context.resize_pipeline,
            &base_rgba,
            width,
            height,
        )
        .ok()?;
        let rendered = if let Some(spec) = plan.watermark {
            let watermark_image = watermark_image?;
            watermark::render_on_canvas(
                resized,
                watermark_image,
                spec.position,
                spec.size,
                spec.opacity_pct,
            )
        } else {
            resized
        };
        GPU_USED.store(true, Ordering::Relaxed);
        return Some(rendered);
    }

    let spec = plan.watermark?;
    if pixel_count < MIN_GPU_OVERLAY_PIXELS
        || spec.position != crate::domain::options::Position::Tiled
    {
        return None;
    }
    let context = context()?;
    let watermark_image = watermark_image?;
    let canvas = base.to_rgba8();
    let scaled = watermark::prepare_for_canvas(
        watermark_image,
        canvas.width(),
        canvas.height(),
        spec.size,
        spec.opacity_pct,
    )?;
    let placement = overlay::Placement::for_canvas(
        spec.position,
        (canvas.width(), canvas.height()),
        (scaled.width(), scaled.height()),
    );
    let rendered = overlay::render(
        &context.device,
        &context.queue,
        &context.overlay_pipeline,
        &canvas,
        &scaled,
        &placement,
    )
    .ok()?;
    GPU_USED.store(true, Ordering::Relaxed);
    Some(rendered)
}
