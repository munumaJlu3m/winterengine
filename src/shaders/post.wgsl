struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    sun_vp: mat4x4<f32>,
    cam_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    sky_zenith: vec4<f32>,
    sky_horizon: vec4<f32>,
    params: vec4<f32>,
    fx0: vec4<f32>,
    fx1: vec4<f32>, // w = 1.0 if surface is non-sRGB (manual encode)
};

@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var bloom_tex: texture_2d<f32>;
@group(0) @binding(2) var lin_samp: sampler;
@group(0) @binding(3) var<uniform> globals: Globals;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: VsOut;
    let p = positions[idx];
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let mode = i32(globals.params.x + 0.5);
    var hdr = textureSample(scene_tex, lin_samp, in.uv).rgb;
    let bloom = textureSample(bloom_tex, lin_samp, in.uv).rgb;

    // Night factor is encoded smoothly in sky_horizon.w (0..1)
    let night_amt = globals.sky_horizon.w;
    let tod_exp = mix(1.0, 1.24, night_amt);

    var col: vec3<f32>;
    if (mode == 3) {
        // Medium #5 fix: TRUE Raw / NO FILTER — zero bloom, zero grading, zero contrast/sat/vignette!
        col = hdr * globals.fx0.y * tod_exp;
        col = col / (col + vec3<f32>(1.0));
    } else {
        hdr += bloom * globals.fx0.x;
        col = aces_tonemap(hdr * globals.fx0.y * tod_exp);
        if (mode == 0) {
            let lum = dot(col, vec3<f32>(0.299, 0.587, 0.114));
            col = mix(col * vec3<f32>(0.91, 0.96, 1.09), col * vec3<f32>(1.07, 1.01, 0.93), smoothstep(0.22, 0.80, lum));
        } else if (mode == 1) {
            col = pow(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.06));
        } else if (mode == 2) {
            let lum = dot(col, vec3<f32>(0.299, 0.587, 0.114));
            col = mix(vec3<f32>(lum), col, 0.72) * vec3<f32>(0.89, 0.96, 1.11);
            // Low fix: pixel-coordinate film grain (aspect-independent!)
            let g = fract(sin(dot(in.pos.xy + globals.cam_pos.w * 29.0, vec2<f32>(12.9898, 78.233))) * 43758.5453) - 0.5;
            col += g * 0.022;
        }

        // Apply Contrast, Saturation & Vignette in perceptual gamma space so shadows NEVER crush to #000!
        let contrast = globals.fx0.z;
        let sat = globals.fx0.w;
        let vig = globals.fx1.x;
        var perc = pow(max(col, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
        perc = clamp((perc - 0.5) * contrast + 0.5, vec3<f32>(0.0), vec3<f32>(1.0));
        let luma = dot(perc, vec3<f32>(0.299, 0.587, 0.114));
        perc = mix(vec3<f32>(luma), perc, sat);
        if (vig > 0.001) {
            let d = length(in.uv - vec2<f32>(0.5));
            perc *= 1.0 - smoothstep(0.38, 0.95, d) * vig;
        }
        col = pow(clamp(perc, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
    }

    // Fallback manual sRGB encode only if window surface format is linear (non-sRGB)
    if (globals.fx1.w > 0.5) {
        col = pow(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
    }

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
