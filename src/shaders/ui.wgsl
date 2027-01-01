@group(0) @binding(0) var font_tex: texture_2d<f32>;
@group(0) @binding(1) var font_samp: sampler;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,     // >=0: font atlas; -1: solid/gradient rect; <=-2: normalized SDF (-10 + lp/hw)
    @location(2) color: vec4<f32>,
    @location(3) extra: vec4<f32>,  // SDF: xy = half_size_px, z = radius_px, w = border_px (<0 shadow)
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) extra: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.pos = vec4<f32>(in.pos, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    out.extra = in.extra;
    return out;
}

fn sd_round_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let rgb = pow(max(in.color.rgb, vec3<f32>(0.0)), vec3<f32>(2.2));

    if (in.uv.x >= 0.0 && in.uv.y >= 0.0) {
        let alpha = textureSample(font_tex, font_samp, in.uv).r;
        return vec4<f32>(rgb, in.color.a * alpha);
    }

    // Medium #16 fix: scale-independent SDF encoding (works on any ultrawide resolution!)
    if (in.uv.x <= -2.0 && in.extra.z > 0.01) {
        let hw = max(in.extra.xy, vec2<f32>(1.0));
        let lp = (in.uv + vec2<f32>(10.0, 10.0)) * hw;
        let r = min(in.extra.z, min(hw.x, hw.y));
        let d = sd_round_box(lp, hw, r);
        let border = in.extra.w;
        if (border < 0.0) {
            let soft = -border;
            let a = (1.0 - smoothstep(-soft * 0.2, soft, d)) * in.color.a;
            return vec4<f32>(rgb, a);
        } else if (border > 0.01) {
            let outer = 1.0 - smoothstep(-0.7, 0.9, d);
            let inner = 1.0 - smoothstep(-0.7 - border, 0.9 - border, d);
            let a = clamp(outer - inner, 0.0, 1.0) * in.color.a;
            return vec4<f32>(rgb, a);
        } else {
            let a = (1.0 - smoothstep(-0.8, 0.8, d)) * in.color.a;
            return vec4<f32>(rgb, a);
        }
    }

    if (in.extra.y > 0.5) {
        let t = clamp(in.extra.x, 0.0, 1.0);
        let fade = pow(1.0 - t, 1.85);
        return vec4<f32>(rgb, in.color.a * fade);
    }
    return vec4<f32>(rgb, in.color.a);
}
