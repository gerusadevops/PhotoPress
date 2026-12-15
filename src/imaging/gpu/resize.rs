use anyhow::{Context, Result, bail};
use image::RgbaImage;

pub(crate) struct ResizePipeline {
    bind_group_layout: wgpu::BindGroupLayout,
    horizontal: wgpu::ComputePipeline,
    vertical: wgpu::ComputePipeline,
}

impl ResizePipeline {
    pub(crate) fn new(device: &wgpu::Device) -> Result<Self> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("PhotoPress GPU Lanczos resize"),
            source: wgpu::ShaderSource::Wgsl(include_str!("resize.wgsl").into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("PhotoPress GPU resize bind group layout"),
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
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("PhotoPress GPU resize pipeline layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let make_pipeline = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Ok(Self {
            bind_group_layout,
            horizontal: make_pipeline("resize_horizontal"),
            vertical: make_pipeline("resize_vertical"),
        })
    }
}

pub(crate) fn resize(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &ResizePipeline,
    source: &RgbaImage,
    dst_width: u32,
    dst_height: u32,
) -> Result<RgbaImage> {
    let src_width = source.width();
    let src_height = source.height();
    if src_width == 0 || src_height == 0 || dst_width == 0 || dst_height == 0 {
        bail!("invalid resize dimensions");
    }
    if (src_width, src_height) == (dst_width, dst_height) {
        return Ok(source.clone());
    }
    let limits = device.limits();
    let input_bytes = u64::from(src_width) * u64::from(src_height) * 4;
    let temp_bytes = u64::from(dst_width) * u64::from(src_height) * 4;
    let output_bytes = u64::from(dst_width) * u64::from(dst_height) * 4;
    for bytes in [input_bytes, temp_bytes, output_bytes] {
        if bytes > limits.max_storage_buffer_binding_size || bytes > limits.max_buffer_size {
            bail!("image is too large for the GPU resize");
        }
    }

    let input_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU resize input"),
        size: input_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let temp_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU resize intermediate"),
        size: temp_bytes,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let output_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU resize output"),
        size: output_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU resize readback"),
        size: output_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let horizontal_params = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU resize horizontal params"),
        size: 16,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let vertical_params = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU resize vertical params"),
        size: 16,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    queue.write_buffer(&input_buffer, 0, source.as_raw());
    write_params(
        queue,
        &horizontal_params,
        src_width,
        src_height,
        dst_width,
        src_height,
    );
    write_params(
        queue,
        &vertical_params,
        dst_width,
        src_height,
        dst_width,
        dst_height,
    );

    let horizontal_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("PhotoPress GPU resize horizontal bind group"),
        layout: &pipeline.bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: horizontal_params.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: input_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: temp_buffer.as_entire_binding(),
            },
        ],
    });
    let vertical_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("PhotoPress GPU resize vertical bind group"),
        layout: &pipeline.bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: vertical_params.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: temp_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: output_buffer.as_entire_binding(),
            },
        ],
    });

    let mut commands = device.create_command_encoder(&Default::default());
    {
        let mut pass = commands.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("PhotoPress GPU resize horizontal"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline.horizontal);
        pass.set_bind_group(0, &horizontal_bind_group, &[]);
        pass.dispatch_workgroups(dst_width.div_ceil(8), src_height.div_ceil(8), 1);
    }
    {
        let mut pass = commands.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("PhotoPress GPU resize vertical"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline.vertical);
        pass.set_bind_group(0, &vertical_bind_group, &[]);
        pass.dispatch_workgroups(dst_width.div_ceil(8), dst_height.div_ceil(8), 1);
    }
    commands.copy_buffer_to_buffer(&output_buffer, 0, &readback_buffer, 0, output_bytes);
    let submission = queue.submit(Some(commands.finish()));

    let slice = readback_buffer.slice(0..output_bytes);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: None,
        })
        .context("waiting for the GPU resize")?;
    receiver
        .recv()
        .context("GPU resize readback callback was dropped")?
        .map_err(|error| anyhow::anyhow!("mapping the GPU resize readback buffer: {error}"))?;
    let bytes = {
        let view = slice
            .get_mapped_range()
            .map_err(|error| anyhow::anyhow!("reading the GPU resize output: {error}"))?;
        view.to_vec()
    };
    readback_buffer.unmap();
    RgbaImage::from_raw(dst_width, dst_height, bytes).context("building the resized GPU image")
}

fn write_params(
    queue: &wgpu::Queue,
    buffer: &wgpu::Buffer,
    src_width: u32,
    src_height: u32,
    dst_width: u32,
    dst_height: u32,
) {
    let mut bytes = Vec::with_capacity(16);
    for value in [src_width, src_height, dst_width, dst_height] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    queue.write_buffer(buffer, 0, &bytes);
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
    use image::{Rgba, RgbaImage};

    fn test_image(width: u32, height: u32) -> RgbaImage {
        let mut image = RgbaImage::new(width, height);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            *pixel = Rgba([
                ((x * 37 + y * 11) % 256) as u8,
                ((x * 13 + y * 53) % 256) as u8,
                ((x * 71 + y * 7) % 256) as u8,
                255,
            ]);
        }
        image
    }

    #[test]
    fn gpu_resize_matches_cpu_lanczos_closely() {
        let Some(context) = super::super::context() else {
            return;
        };
        let source = test_image(320, 240);
        let gpu = resize(
            &context.device,
            &context.queue,
            &context.resize_pipeline,
            &source,
            120,
            90,
        )
        .unwrap();
        let cpu = image::imageops::resize(&source, 120, 90, image::imageops::FilterType::Lanczos3);
        assert_eq!(gpu.dimensions(), cpu.dimensions());
        let mut total = 0u64;
        for (a, b) in gpu.pixels().zip(cpu.pixels()) {
            for channel in 0..3 {
                total += u64::from(a[channel].abs_diff(b[channel]));
            }
        }
        let average = total as f64 / (120.0 * 90.0 * 3.0);
        assert!(average < 5.0, "average resize difference: {average}");
    }

    #[test]
    fn gpu_resize_handles_strong_downscaling() {
        let Some(context) = super::super::context() else {
            return;
        };
        let source = test_image(400, 300);
        let gpu = resize(
            &context.device,
            &context.queue,
            &context.resize_pipeline,
            &source,
            20,
            15,
        )
        .unwrap();
        assert_eq!(gpu.dimensions(), (20, 15));
    }
}
