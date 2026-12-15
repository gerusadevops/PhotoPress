use anyhow::{Context, Result, bail};
use image::RgbaImage;

use crate::domain::options::Position;

pub(crate) struct OverlayPipeline {
    bind_group_layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

impl OverlayPipeline {
    pub(crate) fn new(device: &wgpu::Device) -> Result<Self> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("PhotoPress GPU watermark overlay"),
            source: wgpu::ShaderSource::Wgsl(include_str!("overlay.wgsl").into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("PhotoPress GPU overlay bind group layout"),
            entries: &[
                bind_group_entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                bind_group_entry(
                    1,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                bind_group_entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                bind_group_entry(
                    3,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("PhotoPress GPU overlay pipeline layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("PhotoPress GPU overlay pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("overlay"),
            compilation_options: Default::default(),
            cache: None,
        });
        Ok(Self {
            bind_group_layout,
            pipeline,
        })
    }
}

pub(crate) struct Placement {
    pub offset_x: i32,
    pub offset_y: i32,
    pub margin: i32,
    pub step_x: i32,
    pub step_y: i32,
    pub tiled: bool,
}

impl Placement {
    pub(crate) fn for_canvas(
        position: Position,
        canvas: (u32, u32),
        watermark: (u32, u32),
    ) -> Self {
        let canvas_w = i64::from(canvas.0);
        let canvas_h = i64::from(canvas.1);
        let wm_w = i64::from(watermark.0);
        let wm_h = i64::from(watermark.1);
        let margin = (f64::from(canvas.0.min(canvas.1)) * 0.02).round().max(8.0) as i64;
        let (offset_x, offset_y) = match position {
            Position::TopLeft => (margin, margin),
            Position::TopCenter => ((canvas_w - wm_w) / 2, margin),
            Position::TopRight => (canvas_w - wm_w - margin, margin),
            Position::BottomLeft => (margin, canvas_h - wm_h - margin),
            Position::BottomCenter => ((canvas_w - wm_w) / 2, canvas_h - wm_h - margin),
            Position::BottomRight => (canvas_w - wm_w - margin, canvas_h - wm_h - margin),
            Position::Center => ((canvas_w - wm_w) / 2, (canvas_h - wm_h) / 2),
            Position::Tiled => (0, 0),
        };
        Self {
            offset_x: offset_x as i32,
            offset_y: offset_y as i32,
            margin: margin as i32,
            step_x: (wm_w + wm_w / 2).max(1) as i32,
            step_y: (wm_h + wm_h / 2).max(1) as i32,
            tiled: position == Position::Tiled,
        }
    }
}

pub(crate) fn render(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &OverlayPipeline,
    base: &RgbaImage,
    watermark: &RgbaImage,
    placement: &Placement,
) -> Result<RgbaImage> {
    let width = base.width();
    let height = base.height();
    if width == 0 || height == 0 || watermark.width() == 0 || watermark.height() == 0 {
        bail!("cannot composite an empty image");
    }
    let limits = device.limits();
    let base_bytes = u64::from(width) * u64::from(height) * 4;
    let wm_bytes = u64::from(watermark.width()) * u64::from(watermark.height()) * 4;
    for bytes in [base_bytes, wm_bytes] {
        if bytes > limits.max_storage_buffer_binding_size || bytes > limits.max_buffer_size {
            bail!("image is too large for the GPU overlay");
        }
    }

    let base_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU overlay base"),
        size: base_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let wm_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU overlay watermark"),
        size: wm_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let out_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU overlay output"),
        size: base_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU overlay readback"),
        size: base_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU overlay params"),
        size: 48,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    queue.write_buffer(&base_buffer, 0, base.as_raw());
    queue.write_buffer(&wm_buffer, 0, watermark.as_raw());
    let params: [u32; 12] = [
        width,
        height,
        watermark.width(),
        watermark.height(),
        placement.offset_x as u32,
        placement.offset_y as u32,
        placement.margin as u32,
        placement.step_x as u32,
        placement.step_y as u32,
        u32::from(placement.tiled),
        0,
        0,
    ];
    let mut params_bytes = Vec::with_capacity(48);
    for value in params {
        params_bytes.extend_from_slice(&value.to_le_bytes());
    }
    queue.write_buffer(&params_buffer, 0, &params_bytes);

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("PhotoPress GPU overlay bind group"),
        layout: &pipeline.bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: base_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wm_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: out_buffer.as_entire_binding(),
            },
        ],
    });

    let mut commands = device.create_command_encoder(&Default::default());
    {
        let mut pass = commands.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("PhotoPress GPU watermark overlay"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
    commands.copy_buffer_to_buffer(&out_buffer, 0, &readback_buffer, 0, base_bytes);
    let submission = queue.submit(Some(commands.finish()));

    let slice = readback_buffer.slice(0..base_bytes);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: None,
        })
        .context("waiting for the GPU overlay")?;
    receiver
        .recv()
        .context("GPU overlay readback callback was dropped")?
        .map_err(|error| anyhow::anyhow!("mapping the GPU overlay readback buffer: {error}"))?;
    let bytes = {
        let view = slice
            .get_mapped_range()
            .map_err(|error| anyhow::anyhow!("reading the GPU overlay output: {error}"))?;
        view.to_vec()
    };
    readback_buffer.unmap();
    RgbaImage::from_raw(width, height, bytes).context("building the GPU overlay image")
}

fn bind_group_entry(binding: u32, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty,
        count: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::options::{Position, WatermarkSize};
    use crate::imaging::watermark;
    use image::{DynamicImage, Rgba};

    fn test_watermark() -> RgbaImage {
        let mut image = RgbaImage::new(16, 16);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            *pixel = Rgba([
                (x * 15) as u8,
                (y * 15) as u8,
                200,
                if (x + y) % 3 == 0 { 128 } else { 255 },
            ]);
        }
        image
    }

    #[test]
    fn gpu_overlay_matches_cpu_render() {
        let Some(context) = super::super::context() else {
            return;
        };
        let base = RgbaImage::from_pixel(120, 90, Rgba([80, 120, 160, 255]));
        let watermark = test_watermark();
        for position in Position::ALL {
            let cpu = watermark::render(
                &DynamicImage::ImageRgba8(base.clone()),
                &watermark,
                position,
                WatermarkSize::Percent(30),
                80,
            );
            let scaled = watermark::prepare_for_canvas(
                &watermark,
                base.width(),
                base.height(),
                WatermarkSize::Percent(30),
                80,
            )
            .unwrap();
            let placement = Placement::for_canvas(
                position,
                (base.width(), base.height()),
                (scaled.width(), scaled.height()),
            );
            let gpu = render(
                &context.device,
                &context.queue,
                &context.overlay_pipeline,
                &base,
                &scaled,
                &placement,
            )
            .unwrap();
            let mut total = 0u64;
            for (a, b) in cpu.pixels().zip(gpu.pixels()) {
                for channel in 0..4 {
                    total += u64::from(a[channel].abs_diff(b[channel]));
                }
            }
            let average = total as f64 / (f64::from(base.width()) * f64::from(base.height()) * 4.0);
            assert!(average < 2.0, "{position:?} average difference {average}");
        }
    }
}
