use anyhow::{Context, Result, bail};
use image::RgbaImage;

const STD_LUMA_QTABLE: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];

const STD_CHROMA_QTABLE: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];

const UNZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

const LUMA_DC_LENGTHS: [u8; 16] = [
    0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];
const LUMA_DC_VALUES: [u8; 12] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
];
const CHROMA_DC_LENGTHS: [u8; 16] = [
    0x00, 0x03, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
];
const CHROMA_DC_VALUES: [u8; 12] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
];

const LUMA_AC_LENGTHS: [u8; 16] = [
    0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05, 0x04, 0x04, 0x00, 0x00, 0x01, 0x7D,
];
const LUMA_AC_VALUES: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
    0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xA1, 0x08, 0x23, 0x42, 0xB1, 0xC1, 0x15, 0x52, 0xD1, 0xF0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0A, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2A, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6A, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8A, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7,
    0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3, 0xC4, 0xC5,
    0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA, 0xE1, 0xE2,
    0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8,
    0xF9, 0xFA,
];
const CHROMA_AC_LENGTHS: [u8; 16] = [
    0x00, 0x02, 0x01, 0x02, 0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77,
];
const CHROMA_AC_VALUES: [u8; 162] = [
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71,
    0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xA1, 0xB1, 0xC1, 0x09, 0x23, 0x33, 0x52, 0xF0,
    0x15, 0x62, 0x72, 0xD1, 0x0A, 0x16, 0x24, 0x34, 0xE1, 0x25, 0xF1, 0x17, 0x18, 0x19, 0x1A, 0x26,
    0x27, 0x28, 0x29, 0x2A, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x49, 0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
    0x69, 0x6A, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
    0x88, 0x89, 0x8A, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0xA2, 0xA3, 0xA4, 0xA5,
    0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3,
    0xC4, 0xC5, 0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA,
    0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8,
    0xF9, 0xFA,
];

type HuffCodes = [(u16, u8); 256];

struct HuffmanTables {
    luma_dc: HuffCodes,
    luma_ac: HuffCodes,
    chroma_dc: HuffCodes,
    chroma_ac: HuffCodes,
}

pub(crate) struct JpegPipeline {
    bind_group_layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

impl JpegPipeline {
    pub(crate) fn new(device: &wgpu::Device) -> Result<Self> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("PhotoPress GPU JPEG block DCT"),
            source: wgpu::ShaderSource::Wgsl(include_str!("jpeg_block.wgsl").into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("PhotoPress GPU JPEG bind group layout"),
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
            label: Some("PhotoPress GPU JPEG pipeline layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("PhotoPress GPU JPEG DCT pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("encode_block"),
            compilation_options: Default::default(),
            cache: None,
        });
        Ok(Self {
            bind_group_layout,
            pipeline,
        })
    }
}

pub(crate) fn encode(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &JpegPipeline,
    rgba: &RgbaImage,
    quality: u8,
) -> Result<Vec<u8>> {
    encode_with_budget(device, queue, pipeline, rgba, quality, 32 * 1024 * 1024)
}

fn encode_with_budget(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &JpegPipeline,
    rgba: &RgbaImage,
    quality: u8,
    strip_budget: u64,
) -> Result<Vec<u8>> {
    let width = rgba.width();
    let height = rgba.height();
    let width_u16 = u16::try_from(width)
        .ok()
        .filter(|value| *value > 0)
        .context("invalid JPEG width")?;
    let height_u16 = u16::try_from(height)
        .ok()
        .filter(|value| *value > 0)
        .context("invalid JPEG height")?;

    let grid_x = width.div_ceil(8);
    let grid_y = height.div_ceil(8);

    let limits = device.limits();
    let budget = strip_budget
        .min(limits.max_storage_buffer_binding_size)
        .min(limits.max_buffer_size);
    let output_bytes_per_block_row = 3 * u64::from(grid_x) * 32 * 4;
    let input_bytes_per_block_row = u64::from(width) * 8 * 4;
    let rows_by_output = (budget / output_bytes_per_block_row.max(1)).max(1);
    let rows_by_input = (budget / input_bytes_per_block_row.max(1)).max(1);
    let strip_rows = u64::from(grid_y)
        .min(rows_by_output)
        .min(rows_by_input)
        .clamp(1, u64::from(u32::MAX)) as u32;

    let max_input_bytes = u64::from(width) * u64::from((strip_rows * 8).min(height)) * 4;
    let max_output_bytes = 3 * u64::from(grid_x) * u64::from(strip_rows) * 32 * 4;
    if max_input_bytes > limits.max_storage_buffer_binding_size
        || max_output_bytes > limits.max_storage_buffer_binding_size
        || max_input_bytes > limits.max_buffer_size
        || max_output_bytes > limits.max_buffer_size
    {
        bail!("image is too large for the GPU JPEG encoder");
    }

    let luma_quant = scaled_quant_table(&STD_LUMA_QTABLE, quality);
    let chroma_quant = scaled_quant_table(&STD_CHROMA_QTABLE, quality);
    let tables = HuffmanTables {
        luma_dc: build_codes(&LUMA_DC_LENGTHS, &LUMA_DC_VALUES),
        luma_ac: build_codes(&LUMA_AC_LENGTHS, &LUMA_AC_VALUES),
        chroma_dc: build_codes(&CHROMA_DC_LENGTHS, &CHROMA_DC_VALUES),
        chroma_ac: build_codes(&CHROMA_AC_LENGTHS, &CHROMA_AC_VALUES),
    };

    let header = jpeg_header(width_u16, height_u16, &luma_quant, &chroma_quant);
    let mut writer = BitWriter::new(header, (width as usize).saturating_mul(height as usize));

    let params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU JPEG params"),
        size: 32,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let quant_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU JPEG quant tables"),
        size: 192 * 4,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let input_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU JPEG input"),
        size: max_input_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let output_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU JPEG coefficients"),
        size: max_output_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("PhotoPress GPU JPEG readback"),
        size: max_output_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let mut quant_data = Vec::with_capacity(192 * 4);
    for value in luma_quant
        .iter()
        .chain(chroma_quant.iter())
        .chain(chroma_quant.iter())
    {
        quant_data.extend_from_slice(&value.to_le_bytes());
    }
    queue.write_buffer(&quant_buffer, 0, &quant_data);

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("PhotoPress GPU JPEG bind group"),
        layout: &pipeline.bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: input_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: quant_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: output_buffer.as_entire_binding(),
            },
        ],
    });

    let mut prev_dc = [0i32; 3];
    let mut strip_block_start = 0u32;
    while strip_block_start < grid_y {
        let strip_grid_y = strip_rows.min(grid_y - strip_block_start);
        let pixel_start = strip_block_start * 8;
        let pixel_end = ((strip_block_start + strip_grid_y) * 8).min(height);
        let strip_pixel_height = pixel_end - pixel_start;

        let params_data = [
            width,
            height,
            grid_x,
            strip_block_start,
            strip_grid_y,
            strip_pixel_height,
            0,
            0,
        ];
        let mut params_bytes = Vec::with_capacity(32);
        for value in params_data {
            params_bytes.extend_from_slice(&value.to_le_bytes());
        }
        queue.write_buffer(&params_buffer, 0, &params_bytes);

        let row_stride = (width as usize) * 4;
        let byte_start = (pixel_start as usize) * row_stride;
        let byte_end = (pixel_end as usize) * row_stride;
        queue.write_buffer(&input_buffer, 0, &rgba.as_raw()[byte_start..byte_end]);

        let strip_bytes = 3 * u64::from(grid_x) * u64::from(strip_grid_y) * 32 * 4;
        let mut commands = device.create_command_encoder(&Default::default());
        {
            let mut pass = commands.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("PhotoPress GPU JPEG DCT"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(grid_x, strip_grid_y, 3);
        }
        commands.copy_buffer_to_buffer(&output_buffer, 0, &readback_buffer, 0, strip_bytes);
        let submission = queue.submit(Some(commands.finish()));

        let slice = readback_buffer.slice(0..strip_bytes);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: None,
            })
            .context("waiting for the GPU JPEG encoder")?;
        receiver
            .recv()
            .context("GPU JPEG readback callback was dropped")?
            .map_err(|error| anyhow::anyhow!("mapping the GPU JPEG readback buffer: {error}"))?;

        {
            let view = slice
                .get_mapped_range()
                .map_err(|error| anyhow::anyhow!("reading the GPU JPEG coefficients: {error}"))?;
            encode_strip(
                &mut writer,
                &view,
                grid_x,
                strip_grid_y,
                &mut prev_dc,
                &tables,
            );
        }
        readback_buffer.unmap();
        strip_block_start += strip_grid_y;
    }

    writer.pad_byte();
    writer.out.extend_from_slice(&[0xFF, 0xD9]);
    Ok(writer.out)
}

fn bind_group_entry(binding: u32, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty,
        count: None,
    }
}

fn scaled_quant_table(base: &[u8; 64], quality: u8) -> [u32; 64] {
    let quality = u32::from(quality.clamp(1, 100));
    let scale = if quality < 50 {
        5000 / quality
    } else {
        200 - quality * 2
    };
    let mut table = [0u32; 64];
    for (index, value) in base.iter().enumerate() {
        table[index] = ((u32::from(*value) * scale + 50) / 100).clamp(1, 255);
    }
    table
}

fn build_codes(lengths: &[u8; 16], values: &[u8]) -> HuffCodes {
    let mut table = [(0u16, 0u8); 256];
    let mut code = 0u32;
    let mut index = 0usize;
    for (length_index, count) in lengths.iter().enumerate() {
        let length = (length_index + 1) as u8;
        for _ in 0..*count {
            let symbol = values[index] as usize;
            table[symbol] = (code as u16, length);
            code += 1;
            index += 1;
        }
        code <<= 1;
    }
    table
}

fn jpeg_header(
    width: u16,
    height: u16,
    luma_quant: &[u32; 64],
    chroma_quant: &[u32; 64],
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0xFF, 0xD8]); // SOI

    let mut app0 = Vec::new();
    app0.extend_from_slice(b"JFIF\0");
    app0.extend_from_slice(&[1, 1, 0, 0, 1, 0, 1, 0, 0]);
    push_segment(&mut out, 0xE0, &app0);

    let mut sof0 = Vec::new();
    sof0.push(8);
    sof0.extend_from_slice(&height.to_be_bytes());
    sof0.extend_from_slice(&width.to_be_bytes());
    sof0.extend_from_slice(&[
        3, // components
        1, 0x11, 0, // Y, 1x1, table 0
        2, 0x11, 1, // Cb, 1x1, table 1
        3, 0x11, 1, // Cr, 1x1, table 1
    ]);
    push_segment(&mut out, 0xC0, &sof0);

    push_quant_segment(&mut out, 0, luma_quant);
    push_quant_segment(&mut out, 1, chroma_quant);

    push_huffman_segment(&mut out, 0x00, &LUMA_DC_LENGTHS, &LUMA_DC_VALUES);
    push_huffman_segment(&mut out, 0x10, &LUMA_AC_LENGTHS, &LUMA_AC_VALUES);
    push_huffman_segment(&mut out, 0x01, &CHROMA_DC_LENGTHS, &CHROMA_DC_VALUES);
    push_huffman_segment(&mut out, 0x11, &CHROMA_AC_LENGTHS, &CHROMA_AC_VALUES);

    let mut sos = Vec::new();
    sos.extend_from_slice(&[
        3, // components
        1, 0x00, // Y: DC table 0, AC table 0
        2, 0x11, // Cb: DC table 1, AC table 1
        3, 0x11, // Cr: DC table 1, AC table 1
        0, 63, 0,
    ]);
    push_segment(&mut out, 0xDA, &sos);
    out
}

fn push_quant_segment(out: &mut Vec<u8>, id: u8, table: &[u32; 64]) {
    let mut payload = Vec::with_capacity(65);
    payload.push(id);
    for index in UNZIGZAG {
        payload.push(table[usize::from(index)] as u8);
    }
    push_segment(out, 0xDB, &payload);
}

fn push_huffman_segment(out: &mut Vec<u8>, id: u8, lengths: &[u8; 16], values: &[u8]) {
    let mut payload = Vec::with_capacity(17 + values.len());
    payload.push(id);
    payload.extend_from_slice(lengths);
    payload.extend_from_slice(values);
    push_segment(out, 0xC4, &payload);
}

fn push_segment(out: &mut Vec<u8>, marker: u8, payload: &[u8]) {
    out.push(0xFF);
    out.push(marker);
    out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(payload);
}

fn encode_strip(
    writer: &mut BitWriter,
    strip: &[u8],
    grid_x: u32,
    strip_grid_y: u32,
    prev_dc: &mut [i32; 3],
    tables: &HuffmanTables,
) {
    let strip_blocks = (grid_x * strip_grid_y) as usize;
    let mut block = [0i16; 64];
    for block_y in 0..strip_grid_y {
        for block_x in 0..grid_x {
            let local_block = (block_y * grid_x + block_x) as usize;
            for (component, prev) in prev_dc.iter_mut().enumerate() {
                let block_index = component * strip_blocks + local_block;
                let offset = block_index * 128;
                let words = &strip[offset..offset + 128];
                for (index, chunk) in words.as_chunks::<4>().0.iter().enumerate() {
                    let word = u32::from_le_bytes(*chunk);
                    block[index * 2] = (word & 0xFFFF) as u16 as i16;
                    block[index * 2 + 1] = (word >> 16) as u16 as i16;
                }
                let (dc_table, ac_table) = if component == 0 {
                    (&tables.luma_dc, &tables.luma_ac)
                } else {
                    (&tables.chroma_dc, &tables.chroma_ac)
                };
                encode_block(writer, prev, dc_table, ac_table, &block);
            }
        }
    }
}

fn encode_block(
    writer: &mut BitWriter,
    prev_dc: &mut i32,
    dc_table: &HuffCodes,
    ac_table: &HuffCodes,
    block: &[i16; 64],
) {
    let dc = i32::from(block[0]);
    let diff = dc - *prev_dc;
    *prev_dc = dc;
    let (category, bits) = encode_coefficient(diff);
    write_huffman_with_bits(writer, dc_table, category, bits, category);

    let mut zero_run = 0u8;
    for zigzag_index in 1..64 {
        let value = i32::from(block[usize::from(UNZIGZAG[zigzag_index])]);
        if value == 0 {
            zero_run += 1;
            continue;
        }
        while zero_run >= 16 {
            write_huffman(writer, ac_table, 0xF0);
            zero_run -= 16;
        }
        let (category, bits) = encode_coefficient(value);
        let symbol = (zero_run << 4) | category;
        write_huffman_with_bits(writer, ac_table, symbol, bits, category);
        zero_run = 0;
    }
    if zero_run > 0 {
        write_huffman(writer, ac_table, 0x00);
    }
}

#[inline]
fn encode_coefficient(coefficient: i32) -> (u8, u16) {
    let magnitude = coefficient.unsigned_abs();
    let num_bits = (32 - magnitude.leading_zeros()) as u8;
    let mask = (1u16 << num_bits) - 1;
    let bits = if coefficient < 0 {
        ((coefficient - 1) as u16) & mask
    } else {
        (coefficient as u16) & mask
    };
    (num_bits, bits)
}

#[inline]
fn write_huffman(writer: &mut BitWriter, table: &HuffCodes, symbol: u8) {
    let (code, length) = table[usize::from(symbol)];
    writer.write_bits(u64::from(code), length);
}

#[inline]
fn write_huffman_with_bits(
    writer: &mut BitWriter,
    table: &HuffCodes,
    symbol: u8,
    extra_bits: u16,
    extra_size: u8,
) {
    let (code, length) = table[usize::from(symbol)];
    let combined = (u64::from(code) << extra_size) | u64::from(extra_bits);
    writer.write_bits(combined, length + extra_size);
}

struct BitWriter {
    out: Vec<u8>,
    accumulator: u64,
    nbits: u8,
}

impl BitWriter {
    fn new(out: Vec<u8>, capacity_hint: usize) -> Self {
        let mut out = out;
        out.reserve(capacity_hint / 2);
        Self {
            out,
            accumulator: 0,
            nbits: 0,
        }
    }

    #[inline]
    fn write_bits(&mut self, bits: u64, size: u8) {
        if size == 0 {
            return;
        }
        let mask = (1u64 << size) - 1;
        self.nbits += size;
        self.accumulator |= (bits & mask) << (64 - self.nbits);
        while self.nbits >= 8 {
            let byte = (self.accumulator >> 56) as u8;
            self.out.push(byte);
            if byte == 0xFF {
                self.out.push(0x00);
            }
            self.accumulator <<= 8;
            self.nbits -= 8;
        }
    }

    fn pad_byte(&mut self) {
        if self.nbits > 0 {
            let padding = 8 - self.nbits;
            self.write_bits((1u64 << padding) - 1, padding);
        }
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

    fn encode_with_gpu(image: &RgbaImage, quality: u8) -> Option<Vec<u8>> {
        let context = super::super::context()?;
        Some(context.encode_jpeg(image, quality).unwrap())
    }

    #[test]
    fn gpu_jpeg_output_is_readable_and_close_to_cpu() {
        let image = test_image(64, 48);
        let Some(gpu_bytes) = encode_with_gpu(&image, 90) else {
            return;
        };
        let cpu_bytes = crate::imaging::encode::encode_jpeg(&image, 90).unwrap();
        let gpu = image::load_from_memory(&gpu_bytes).unwrap().to_rgba8();
        let cpu = image::load_from_memory(&cpu_bytes).unwrap().to_rgba8();
        assert_eq!(gpu.dimensions(), (64, 48));
        assert_eq!(cpu.dimensions(), (64, 48));

        let mut total_difference = 0u64;
        for (gpu_pixel, cpu_pixel) in gpu.pixels().zip(cpu.pixels()) {
            for channel in 0..3 {
                total_difference += u64::from(gpu_pixel[channel].abs_diff(cpu_pixel[channel]));
            }
        }
        let average = total_difference as f64 / (64.0 * 48.0 * 3.0);
        assert!(average < 4.0, "average CPU/GPU difference: {average}");
    }

    #[test]
    fn gpu_jpeg_handles_odd_dimensions_and_multiple_strips() {
        let small = test_image(13, 17);
        let Some(gpu_bytes) = encode_with_gpu(&small, 80) else {
            return;
        };
        let decoded = image::load_from_memory(&gpu_bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (13, 17));

        let large = test_image(1024, 512);
        let Some(context) = super::super::context() else {
            return;
        };
        let gpu_bytes = encode_with_budget(
            &context.device,
            &context.queue,
            &context.jpeg_pipeline,
            &large,
            85,
            128 * 1024,
        )
        .unwrap();
        let decoded = image::load_from_memory(&gpu_bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (1024, 512));
    }

    #[test]
    fn gpu_jpeg_encoder_is_thread_safe() {
        let Some(context) = super::super::context() else {
            return;
        };
        let images: Vec<RgbaImage> = (0..4).map(|i| test_image(64, 48 + i * 8)).collect();
        std::thread::scope(|scope| {
            for image in &images {
                scope.spawn(move || {
                    let bytes = context
                        .encode_jpeg(image, 85)
                        .expect("GPU should be available");
                    assert!(image::load_from_memory(&bytes).is_ok());
                });
            }
        });
    }

    #[test]
    fn gpu_jpeg_respects_quality() {
        let image = test_image(64, 64);
        let Some(low) = encode_with_gpu(&image, 20) else {
            return;
        };
        let Some(high) = encode_with_gpu(&image, 95) else {
            return;
        };
        assert!(low.len() < high.len());
    }

    #[test]
    fn quant_table_matches_jpeg_quality_scaling() {
        let table = scaled_quant_table(&STD_LUMA_QTABLE, 100);
        assert_eq!(table[0], 1);
        let table = scaled_quant_table(&STD_LUMA_QTABLE, 50);
        assert_eq!(table[0], 16);
        let table = scaled_quant_table(&STD_LUMA_QTABLE, 1);
        assert_eq!(table[0], 255);
    }
}
