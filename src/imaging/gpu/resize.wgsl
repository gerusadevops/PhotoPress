struct ResizeParams {
    src_width: u32,
    src_height: u32,
    dst_width: u32,
    dst_height: u32,
}

@group(0) @binding(0) var<uniform> params: ResizeParams;
@group(0) @binding(1) var<storage, read> input_pixels: array<u32>;
@group(0) @binding(2) var<storage, read_write> output_pixels: array<u32>;

fn sinc(x: f32) -> f32 {
    if abs(x) < 0.00001 {
        return 1.0;
    }
    let px = 3.141592653589793 * x;
    return sin(px) / px;
}

fn lanczos3(x: f32) -> f32 {
    if abs(x) >= 3.0 {
        return 0.0;
    }
    return sinc(x) * sinc(x / 3.0);
}

fn unpack(word: u32) -> vec4<f32> {
    return vec4<f32>(
        f32(word & 0xFFu),
        f32((word >> 8u) & 0xFFu),
        f32((word >> 16u) & 0xFFu),
        f32((word >> 24u) & 0xFFu),
    );
}

fn pack(pixel: vec4<f32>) -> u32 {
    let r = u32(clamp(round(pixel.r), 0.0, 255.0));
    let g = u32(clamp(round(pixel.g), 0.0, 255.0));
    let b = u32(clamp(round(pixel.b), 0.0, 255.0));
    let a = u32(clamp(round(pixel.a), 0.0, 255.0));
    return r | (g << 8u) | (b << 16u) | (a << 24u);
}

@compute @workgroup_size(8, 8, 1)
fn resize_horizontal(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = gid.x;
    let y = gid.y;
    if x >= params.dst_width || y >= params.src_height {
        return;
    }
    let ratio = f32(params.src_width) / f32(params.dst_width);
    let filter_scale = max(ratio, 1.0);
    let support = 3.0 * filter_scale;
    let center = (f32(x) + 0.5) * ratio - 0.5;
    let start = i32(floor(center - support));
    let end = i32(ceil(center + support));
    var sum = vec4<f32>(0.0);
    var weight_sum = 0.0;
    var index = start;
    loop {
        if index > end {
            break;
        }
        let clamped = clamp(index, 0, i32(params.src_width) - 1);
        let weight = lanczos3((center - f32(index)) / filter_scale);
        sum = sum + unpack(input_pixels[y * params.src_width + u32(clamped)]) * weight;
        weight_sum = weight_sum + weight;
        index = index + 1;
    }
    let pixel = select(vec4<f32>(0.0), sum / weight_sum, weight_sum != 0.0);
    output_pixels[y * params.dst_width + x] = pack(pixel);
}

@compute @workgroup_size(8, 8, 1)
fn resize_vertical(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = gid.x;
    let y = gid.y;
    if x >= params.src_width || y >= params.dst_height {
        return;
    }
    let ratio = f32(params.src_height) / f32(params.dst_height);
    let filter_scale = max(ratio, 1.0);
    let support = 3.0 * filter_scale;
    let center = (f32(y) + 0.5) * ratio - 0.5;
    let start = i32(floor(center - support));
    let end = i32(ceil(center + support));
    var sum = vec4<f32>(0.0);
    var weight_sum = 0.0;
    var index = start;
    loop {
        if index > end {
            break;
        }
        let clamped = clamp(index, 0, i32(params.src_height) - 1);
        let weight = lanczos3((center - f32(index)) / filter_scale);
        sum = sum + unpack(input_pixels[u32(clamped) * params.src_width + x]) * weight;
        weight_sum = weight_sum + weight;
        index = index + 1;
    }
    let pixel = select(vec4<f32>(0.0), sum / weight_sum, weight_sum != 0.0);
    output_pixels[y * params.src_width + x] = pack(pixel);
}
