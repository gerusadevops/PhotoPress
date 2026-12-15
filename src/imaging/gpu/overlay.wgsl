struct OverlayParams {
    width: u32,
    height: u32,
    wm_width: u32,
    wm_height: u32,
    offset_x: i32,
    offset_y: i32,
    margin: i32,
    step_x: i32,
    step_y: i32,
    tiled: u32,
    _pad0: u32,
    _pad1: u32,
}

@group(0) @binding(0) var<uniform> params: OverlayParams;
@group(0) @binding(1) var<storage, read> base_pixels: array<u32>;
@group(0) @binding(2) var<storage, read> wm_pixels: array<u32>;
@group(0) @binding(3) var<storage, read_write> out_pixels: array<u32>;

fn pack_rgba(r: u32, g: u32, b: u32, a: u32) -> u32 {
    return r | (g << 8u) | (b << 16u) | (a << 24u);
}

@compute @workgroup_size(8, 8, 1)
fn overlay(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = gid.x;
    let y = gid.y;
    if x >= params.width || y >= params.height {
        return;
    }
    let index = y * params.width + x;
    let dst_word = base_pixels[index];
    var out_word = dst_word;

    var src_u: i32 = -1;
    var src_v: i32 = -1;
    let xi = i32(x);
    let yi = i32(y);
    if params.tiled != 0u {
        if xi >= params.margin && yi >= params.margin {
            let local_x = (xi - params.margin) % params.step_x;
            let local_y = (yi - params.margin) % params.step_y;
            if local_x >= 0 && local_y >= 0
                && u32(local_x) < params.wm_width
                && u32(local_y) < params.wm_height {
                src_u = local_x;
                src_v = local_y;
            }
        }
    } else {
        let rel_x = xi - params.offset_x;
        let rel_y = yi - params.offset_y;
        if rel_x >= 0 && rel_y >= 0
            && u32(rel_x) < params.wm_width
            && u32(rel_y) < params.wm_height {
            src_u = rel_x;
            src_v = rel_y;
        }
    }

    if src_u >= 0 && src_v >= 0 {
        let src_word = wm_pixels[u32(src_v) * params.wm_width + u32(src_u)];
        let fg_a = f32((src_word >> 24u) & 0xFFu) / 255.0;
        if fg_a > 0.0 {
            let bg_r = f32(dst_word & 0xFFu) / 255.0;
            let bg_g = f32((dst_word >> 8u) & 0xFFu) / 255.0;
            let bg_b = f32((dst_word >> 16u) & 0xFFu) / 255.0;
            let bg_a = f32((dst_word >> 24u) & 0xFFu) / 255.0;
            let fg_r = f32(src_word & 0xFFu) / 255.0;
            let fg_g = f32((src_word >> 8u) & 0xFFu) / 255.0;
            let fg_b = f32((src_word >> 16u) & 0xFFu) / 255.0;
            let alpha_final = bg_a + fg_a - bg_a * fg_a;
            if alpha_final > 0.0 {
                let out_r = (fg_r * fg_a + bg_r * bg_a * (1.0 - fg_a)) / alpha_final;
                let out_g = (fg_g * fg_a + bg_g * bg_a * (1.0 - fg_a)) / alpha_final;
                let out_b = (fg_b * fg_a + bg_b * bg_a * (1.0 - fg_a)) / alpha_final;
                out_word = pack_rgba(
                    u32(clamp(round(out_r * 255.0), 0.0, 255.0)),
                    u32(clamp(round(out_g * 255.0), 0.0, 255.0)),
                    u32(clamp(round(out_b * 255.0), 0.0, 255.0)),
                    u32(clamp(round(alpha_final * 255.0), 0.0, 255.0)),
                );
            }
        }
    }
    out_pixels[index] = out_word;
}
