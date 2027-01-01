struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    sun_vp: mat4x4<f32>,
    cam_pos: vec4<f32>,        // xyz = eye, w = time
    sun_dir: vec4<f32>,        // xyz = normalized toward sun, w = sun_intensity
    sun_color: vec4<f32>,      // rgb = sun light color, w = ambient_scale
    sky_zenith: vec4<f32>,     // rgb, w = fog_density
    sky_horizon: vec4<f32>,    // rgb, w = night_factor (0..1)
    params: vec4<f32>,         // x = filter_mode, y = light_count, z = screen_w, w = screen_h
    fx0: vec4<f32>,            // x = bloom, y = exposure, z = contrast, w = saturation
    fx1: vec4<f32>,            // x = vignette, y = shadow_quality, z = draw_dist, w = encode_srgb
};

@group(0) @binding(0) var<uniform> globals: Globals;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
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
    out.pos = vec4<f32>(p, 0.9999, 1.0);
    out.ndc = p;
    return out;
}

fn hash31(p: vec3<f32>) -> f32 {
    let q = fract(p * 0.1031);
    let r = q + dot(q, q.yzx + 33.33);
    return fract((r.x + r.y) * r.z);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let far_clip = globals.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let world_far = far_clip.xyz / max(far_clip.w, 1e-4);
    let dir = normalize(world_far - globals.cam_pos.xyz);

    let elev = clamp(dir.y, -0.35, 1.0);
    let t = pow(max(elev, 0.0), 0.55);
    var sky = mix(globals.sky_horizon.rgb, globals.sky_zenith.rgb, t);

    let sun_dir = normalize(globals.sun_dir.xyz);
    let sdot = max(dot(dir, sun_dir), 0.0);
    let night_amt = globals.sky_horizon.w;
    let sun_low = clamp(1.0 - sun_dir.y * 2.2, 0.0, 1.0) * (1.0 - night_amt);

    // C3 fix: safe horizontal normalize (zero NaN straight up/down!)
    let h_len = length(dir.xz);
    let hs_len = length(sun_dir.xz);
    var azim = 0.0;
    if (h_len > 1e-4 && hs_len > 1e-4) {
        azim = max(dot(dir.xz / h_len, sun_dir.xz / hs_len), 0.0);
    }

    // Sunset / twilight glow band
    if (sun_low > 0.02) {
        let horizon_glow = exp(-abs(elev) * 6.5) * pow(azim, 2.2);
        sky += vec3<f32>(0.90, 0.40, 0.22) * horizon_glow * 0.72 * sun_low;
    }

    // Realistic crisp sun/moon angular disk (~1.2° instead of giant 9° blob!)
    let disk_col = mix(globals.sun_color.rgb * 1.4 + vec3<f32>(0.35), vec3<f32>(0.92, 0.96, 1.0), night_amt);
    let halo_pow = mix(18.0, 44.0, night_amt);
    sky += globals.sun_color.rgb * pow(sdot, halo_pow) * mix(0.32, 0.22, night_amt);
    sky += disk_col * smoothstep(0.99935, 0.99978, sdot) * mix(4.2, 2.8, night_amt);

    // Spherical non-stretched stars + subtle Aurora Borealis ribbons at night!
    if (night_amt > 0.15 && dir.y > 0.03) {
        let cell = floor(dir * 260.0);
        let h = hash31(cell);
        if (h > 0.9968) {
            let tw = 0.65 + 0.35 * sin(globals.cam_pos.w * 2.4 + h * 900.0);
            let mag = (h - 0.9968) / 0.0032;
            sky += vec3<f32>(0.80, 0.88, 1.0) * mag * 2.0 * tw * night_amt * smoothstep(0.03, 0.25, dir.y);
        }
        // Subtle Arctic Aurora Borealis curtain
        let aur_u = dir.x * 2.4 + sin(dir.z * 3.1 + globals.cam_pos.w * 0.06) * 0.65;
        let band = exp(-pow((dir.y - (0.34 + sin(aur_u * 1.8) * 0.09)) * 7.5, 2.0));
        let streak = 0.55 + 0.45 * sin(aur_u * 9.0 + globals.cam_pos.w * 0.25);
        let aur_col = mix(vec3<f32>(0.10, 0.72, 0.55), vec3<f32>(0.24, 0.40, 0.88), clamp((dir.y - 0.24) * 3.5, 0.0, 1.0));
        sky += aur_col * band * streak * 0.22 * night_amt * smoothstep(0.08, 0.32, dir.y);
    }

    // Subtle stratified winter clouds
    if (dir.y > 0.02) {
        let uv = dir.xz / (dir.y + 0.22) * 0.9 + vec2<f32>(globals.cam_pos.w * 0.004, 0.0);
        let c1 = sin(uv.x * 2.1 + cos(uv.y * 1.7)) * 0.5 + 0.5;
        let c2 = sin(uv.y * 3.3 - sin(uv.x * 2.9)) * 0.5 + 0.5;
        let cloud = smoothstep(0.62, 0.94, c1 * c2 * 1.38) * smoothstep(0.05, 0.34, dir.y);
        let cloud_col = mix(globals.sky_horizon.rgb * 1.15, globals.sun_color.rgb * 0.6 + globals.sky_horizon.rgb * 0.7, pow(sdot, 3.0) * 0.4);
        sky = mix(sky, cloud_col, cloud * 0.14);
    }

    // Endless surrounding winter mountain range & forest silhouette (no square island in void!)
    let ang = atan2(dir.z, dir.x);
    let mtn_far = 0.058 + 0.036 * sin(ang * 5.0 + 0.6) + 0.022 * cos(ang * 11.0 - 0.8) + 0.014 * sin(ang * 21.0);
    let ridge_near = 0.024 + 0.015 * sin(ang * 13.0) + 0.009 * cos(ang * 29.0 + 1.4) + 0.005 * sin(ang * 53.0);

    if (dir.y < mtn_far) {
        let snow_cap = smoothstep(mtn_far - 0.026, mtn_far - 0.004, dir.y);
        let mtn_dark = globals.sky_horizon.rgb * 0.62 + globals.sky_zenith.rgb * 0.25;
        let mtn_snow = mix(globals.sky_horizon.rgb * 0.96, globals.sun_color.rgb * 0.32 + globals.sky_horizon.rgb * 0.80, azim * 0.5);
        let mtn_col = mix(mtn_dark, mtn_snow, snow_cap * 0.65);
        let edge_aa = 1.0 - smoothstep(mtn_far - 0.003, mtn_far + 0.002, dir.y);
        sky = mix(sky, mtn_col, edge_aa * 0.85);
    }
    if (dir.y < ridge_near) {
        let tree_col = mix(globals.sky_horizon.rgb * 0.50, globals.sky_horizon.rgb * 0.78, smoothstep(-0.02, ridge_near, dir.y));
        sky = mix(sky, tree_col, 1.0 - smoothstep(ridge_near - 0.002, ridge_near + 0.002, dir.y));
    }
    // Smooth ground blend below horizon (no hard seam at dir.y == 0!)
    let ground_blend = smoothstep(0.015, -0.06, dir.y);
    let snow_ground = mix(globals.sky_horizon.rgb * 0.88, globals.sky_zenith.rgb * 0.45 + vec3<f32>(0.05, 0.08, 0.12), clamp(-dir.y * 2.4, 0.0, 1.0));
    sky = mix(sky, snow_ground, ground_blend);

    return vec4<f32>(max(sky, vec3<f32>(0.0)), 1.0);
}
