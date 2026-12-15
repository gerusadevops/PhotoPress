struct Params {
    width: u32,
    height: u32,
    grid_x: u32,
    strip_block_start: u32,
    strip_grid_y: u32,
    strip_pixel_height: u32,
    _pad0: u32,
    _pad1: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> input_pixels: array<u32>;
@group(0) @binding(2) var<storage, read> quant_tables: array<u32>;
@group(0) @binding(3) var<storage, read_write> output_coeffs: array<u32>;

var<workgroup> samples: array<f32, 64>;
var<workgroup> row_dct: array<f32, 64>;
var<workgroup> coeffs: array<i32, 64>;

const DCT_BASIS: array<f32, 64> = array<f32, 64>(
    0.353553391, 0.490392640, 0.461939766, 0.415734806, 0.353553391, 0.277785117, 0.191341716, 0.097545161,
    0.353553391, 0.415734806, 0.191341716, -0.097545161, -0.353553391, -0.490392640, -0.461939766, -0.277785117,
    0.353553391, 0.277785117, -0.191341716, -0.490392640, -0.353553391, 0.097545161, 0.461939766, 0.415734806,
    0.353553391, 0.097545161, -0.461939766, -0.277785117, 0.353553391, 0.415734806, -0.191341716, -0.490392640,
    0.353553391, -0.097545161, -0.461939766, 0.277785117, 0.353553391, -0.415734806, -0.191341716, 0.490392640,
    0.353553391, -0.277785117, -0.191341716, 0.490392640, -0.353553391, -0.097545161, 0.461939766, -0.415734806,
    0.353553391, -0.415734806, 0.191341716, 0.097545161, -0.353553391, 0.490392640, -0.461939766, 0.277785117,
    0.353553391, -0.490392640, 0.461939766, -0.415734806, 0.353553391, -0.277785117, 0.191341716, -0.097545161,
);

@compute @workgroup_size(8, 8, 1)
fn encode_block(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
) {
    let component = wg.z;
    let block_x = wg.x;
    let block_y = params.strip_block_start + wg.y;

    let global_x = block_x * 8u + local.x;
    let global_y = block_y * 8u + local.y;
    let clamped_x = min(global_x, params.width - 1u);
    let clamped_y = min(global_y, params.height - 1u);
    let pixel_row = clamped_y - params.strip_block_start * 8u;
    let pixel = input_pixels[pixel_row * params.width + clamped_x];

    let r = i32(pixel & 0xFFu);
    let g = i32((pixel >> 8u) & 0xFFu);
    let b = i32((pixel >> 16u) & 0xFFu);

    let y_value = (19595 * r + 38469 * g + 7471 * b + 32767) >> 16u;
    let cb_value = (-11059 * r - 21709 * g + 32768 * b + 8388608 + 32767) >> 16u;
    let cr_value = (32768 * r - 27439 * g - 5329 * b + 8388608 + 32767) >> 16u;

    var sample = f32(y_value);
    if component == 1u {
        sample = f32(cb_value);
    }
    if component == 2u {
        sample = f32(cr_value);
    }
    samples[local.y * 8u + local.x] = sample - 128.0;
    workgroupBarrier();

    let id = local.y * 8u + local.x;
    let row = id / 8u;
    let u = id % 8u;
    var row_sum = 0.0;
    for (var x = 0u; x < 8u; x = x + 1u) {
        row_sum = row_sum + samples[row * 8u + x] * DCT_BASIS[x * 8u + u];
    }
    row_dct[row * 8u + u] = row_sum;
    workgroupBarrier();

    let v = id / 8u;
    let col = id % 8u;
    var col_sum = 0.0;
    for (var y = 0u; y < 8u; y = y + 1u) {
        col_sum = col_sum + row_dct[y * 8u + col] * DCT_BASIS[y * 8u + v];
    }
    let coeff_index = v * 8u + col;
    let q = f32(quant_tables[component * 64u + coeff_index]);
    coeffs[coeff_index] = i32(round(col_sum / q));
    workgroupBarrier();

    if id < 32u {
        let a = coeffs[id * 2u];
        let b = coeffs[id * 2u + 1u];
        let packed = (u32(a) & 0xFFFFu) | ((u32(b) & 0xFFFFu) << 16u);
        let strip_blocks = params.grid_x * params.strip_grid_y;
        let block_local = wg.y * params.grid_x + wg.x;
        let out_index = (component * strip_blocks + block_local) * 32u + id;
        output_coeffs[out_index] = packed;
    }
}
