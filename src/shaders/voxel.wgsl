struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    sun_vp: mat4x4<f32>,
    cam_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    sky_zenith: vec4<f32>,
    sky_horizon: vec4<f32>, // w = night_factor (0..1)
    params: vec4<f32>,      // x = filter_mode, y = light_count, z = w, w = h
    fx0: vec4<f32>,
    fx1: vec4<f32>,         // x = vignette, y = shadow_quality, z = draw_dist, w = encode_srgb
};

struct GpuLight {
    pos_radius: vec4<f32>,
    color_intensity: vec4<f32>,
    dir_cone: vec4<f32>,
    flags: vec4<f32>,
};

struct LightBuffer {
    lights: array<GpuLight, 24>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<uniform> light_buf: LightBuffer;
@group(0) @binding(2) var shadow_tex: texture_depth_2d;
@group(0) @binding(3) var shadow_samp: sampler_comparison;
@group(0) @binding(4) var track_tex: texture_2d<f32>;
@group(0) @binding(5) var track_samp: sampler;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color_ao: vec4<f32>,
    @location(3) mat_params: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color_ao: vec4<f32>,
    @location(3) mat_params: vec4<f32>,
};

@vertex
fn vs_shadow(in: VsIn) -> @builtin(position) vec4<f32> {
    return globals.sun_vp * vec4<f32>(in.pos, 1.0);
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = globals.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.normal = in.normal;
    out.color_ao = in.color_ao;
    out.mat_params = in.mat_params;
    return out;
}

const INV_VOX: f32 = 8.0;
const WORLD_SIZE_M: vec2<f32> = vec2<f32>(304.0, 304.0);

fn hash31(p: vec3<f32>) -> f32 {
    let q = fract(p * 0.1031);
    let r = q + dot(q, q.yzx + 33.33);
    return fract((r.x + r.y) * r.z);
}

fn sample_sun_shadow(world_pos: vec3<f32>, n: vec3<f32>, sh_q: i32) -> f32 {
    if (sh_q <= 0) {
        return 1.0;
    }
    let biased = world_pos + n * 0.14;
    let sc = globals.sun_vp * vec4<f32>(biased, 1.0);
    let ndc = sc.xyz / max(sc.w, 1e-4);
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (uv.x <= 0.002 || uv.x >= 0.998 || uv.y <= 0.002 || uv.y >= 0.998 || ndc.z <= 0.0 || ndc.z >= 1.0) {
        return 1.0;
    }
    let texel = 1.0 / 2048.0;
    let depth = ndc.z - 0.00105;
    if (sh_q == 1) {
        return textureSampleCompareLevel(shadow_tex, shadow_samp, uv, depth);
    }
    if (sh_q == 2) {
        var sum = 0.0;
        for (var dy = -1; dy <= 1; dy = dy + 1) {
            for (var dx = -1; dx <= 1; dx = dx + 1) {
                sum += textureSampleCompareLevel(shadow_tex, shadow_samp, uv + vec2<f32>(f32(dx), f32(dy)) * texel * 1.15, depth);
            }
        }
        return sum / 9.0;
    }
    // H17 fix: Ultra (sh_q >= 3) uses true 5x5 soft PCF kernel!
    var sum = 0.0;
    for (var dy = -2; dy <= 2; dy = dy + 1) {
        for (var dx = -2; dx <= 2; dx = dx + 1) {
            sum += textureSampleCompareLevel(shadow_tex, shadow_samp, uv + vec2<f32>(f32(dx), f32(dy)) * texel * 1.1, depth);
        }
    }
    return sum / 25.0;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let view_vec = globals.cam_pos.xyz - in.world_pos;
    let cam_dist = length(view_vec);
    let v = view_vec / max(cam_dist, 1e-4);
    let flag = in.mat_params.w;

    // Fast path for soft billboard particles (snow, breath vapor, exhaust, smoke, fire, sparks)!
    if (flag < -1.5) {
        let fog_t = clamp(1.0 - exp(-pow(cam_dist * globals.sky_zenith.w, 1.48)), 0.0, 0.90);
        let p_lin = pow(max(in.color_ao.rgb, vec3<f32>(0.0)), vec3<f32>(2.2));
        if (in.mat_params.z > 0.2) {
            return vec4<f32>(mix(p_lin * in.mat_params.z, globals.sky_horizon.rgb, fog_t), in.color_ao.a);
        }
        let lit = p_lin * (globals.sky_horizon.rgb * 0.9 + globals.sun_color.rgb * globals.sun_dir.w * 0.28 + vec3<f32>(0.12));
        return vec4<f32>(mix(lit, globals.sky_horizon.rgb, fog_t * 0.8), in.color_ao.a);
    }

    var n = normalize(in.normal);
    let is_glass = flag < -0.5;
    let sun_dir = normalize(globals.sun_dir.xyz);
    let fog_t = clamp(1.0 - exp(-pow(cam_dist * globals.sky_zenith.w, 1.48)), 0.0, 0.92);
    let sun_scatter = pow(max(dot(-v, sun_dir), 0.0), 4.0) * 0.15 * globals.sun_dir.w;
    let fog_col = globals.sky_horizon.rgb + globals.sun_color.rgb * sun_scatter;
    let sky_refl = mix(globals.sky_horizon.rgb, globals.sky_zenith.rgb, clamp(reflect(-v, n).y * 0.8 + 0.2, 0.0, 1.0));

    // §5.8 optimization: ultra-fast glass path (skip 24-light loop, shadow PCF, tracks & bevel!)
    if (is_glass) {
        let ndotv = max(dot(n, v), 0.0);
        let fresnel = pow(1.0 - ndotv, 4.0);
        let base_g = pow(max(in.color_ao.rgb, vec3<f32>(0.0)), vec3<f32>(2.2));
        let h_sun = normalize(sun_dir + v);
        let spec_g = pow(max(dot(n, h_sun), 0.0), 64.0) * globals.sun_dir.w * 0.5;
        let glass_col = mix(base_g * 0.30, sky_refl * 0.92, clamp(fresnel * 0.78 + 0.18, 0.0, 0.88)) + globals.sun_color.rgb * spec_g;
        let alpha = clamp(0.18 + fresnel * 0.45, 0.16, 0.58);
        return vec4<f32>(mix(glass_col, fog_col, fog_t * 0.55), alpha);
    }

    let is_dyn = flag >= 3.5;
    let w_no_dyn = select(flag, flag - 4.0, is_dyn);
    let has_tracks = (!is_dyn) && (w_no_dyn >= 1.9);
    let sky_vis = clamp(select(w_no_dyn, w_no_dyn - 2.0, has_tracks), 0.22, 1.0);

    // H13 fix: skip world-space micro-grain & bevel on dynamic/viewmodel meshes (zero shimmer/crawl!)
    var srgb_albedo = in.color_ao.rgb;
    if (!is_dyn) {
        let v_id = floor(in.world_pos * INV_VOX - n * 0.02);
        let micro_h = hash31(v_id) - 0.5;
        srgb_albedo *= 1.0 + micro_h * 0.055;
    }
    var albedo = pow(max(srgb_albedo, vec3<f32>(0.0)), vec3<f32>(2.2));
    let ao = in.color_ao.a;
    var roughness = in.mat_params.x;
    let metallic = in.mat_params.y;
    var emissive = in.mat_params.z;

    if (!is_dyn && cam_dist < 42.0) {
        let vlocal = fract(in.world_pos * INV_VOX);
        let edge_d = min(vlocal, vec3<f32>(1.0) - vlocal);
        let t_min = select(
            select(min(edge_d.x, edge_d.y), min(edge_d.x, edge_d.z), abs(n.y) > 0.5),
            min(edge_d.y, edge_d.z),
            abs(n.x) > 0.5,
        );
        let bev = smoothstep(0.0, 0.08, t_min);
        let fade = 1.0 - smoothstep(14.0, 42.0, cam_dist);
        albedo *= mix(1.0, mix(0.92, 1.0, bev), fade);
    }

    // Track map overlay (Medium #7 fix: strictly y < 2.25; §5.8: skip 4 gradient taps when tr.r < 0.005!)
    if (has_tracks && n.y > 0.5 && in.world_pos.y < 2.25) {
        let uv = clamp(in.world_pos.xz / WORLD_SIZE_M, vec2<f32>(0.001), vec2<f32>(0.999));
        let tr = textureSampleLevel(track_tex, track_samp, uv, 0.0);
        if (tr.r > 0.005 || tr.g > 0.005 || tr.b > 0.005 || tr.a > 0.005) {
            let lum_surf = dot(albedo, vec3<f32>(0.299, 0.587, 0.114));
            let on_snow = smoothstep(0.18, 0.45, lum_surf);

            if (tr.r > 0.005) {
                let texel = vec2<f32>(1.0 / 2048.0, 0.0);
                let d_r = textureSampleLevel(track_tex, track_samp, uv + texel.xy, 0.0).r;
                let d_l = textureSampleLevel(track_tex, track_samp, uv - texel.xy, 0.0).r;
                let d_u = textureSampleLevel(track_tex, track_samp, uv + texel.yx, 0.0).r;
                let d_d = textureSampleLevel(track_tex, track_samp, uv - texel.yx, 0.0).r;
                let grad = vec2<f32>(d_l - d_r, d_d - d_u) * 1.1;
                if (length(grad) > 0.005) {
                    n = normalize(n + vec3<f32>(grad.x, 0.0, grad.y));
                }
                let snow_rut = albedo * vec3<f32>(0.58, 0.66, 0.78);
                let damp_asphalt = albedo * vec3<f32>(0.76, 0.78, 0.82);
                albedo = mix(albedo, mix(damp_asphalt, snow_rut, on_snow), tr.r * 0.58);
                roughness = mix(roughness, 0.34, tr.r * 0.42);
            }
            if (tr.g > 0.01) {
                let snow_slush = vec3<f32>(0.18, 0.21, 0.26);
                let road_rubber = vec3<f32>(0.045, 0.048, 0.055);
                let tint = mix(road_rubber, snow_slush, on_snow);
                albedo = mix(albedo, tint, tr.g * mix(0.42, 0.34, on_snow));
                roughness = mix(roughness, 0.28, tr.g * 0.45);
            }
            if (tr.b > 0.01) {
                albedo = mix(albedo, vec3<f32>(0.015, 0.013, 0.013), tr.b * 0.88);
                roughness = mix(roughness, 0.96, tr.b * 0.78);
            }
            if (tr.a > 0.01) {
                albedo = mix(albedo, vec3<f32>(0.18, 0.008, 0.012), tr.a * 0.85);
                roughness = mix(roughness, 0.20, tr.a * 0.70);
            }
        }
    }

    // Subtle snow sparkle restricted to outdoor snow surfaces
    let is_snow = (!is_dyn && sky_vis > 0.6 && albedo.b > albedo.r * 1.04 && albedo.b > 0.45 && roughness >= 0.72);
    let sp_hash = hash31(floor(in.world_pos * 18.0));
    let sparkle = select(0.0, pow(max(sp_hash - 0.92, 0.0) * 12.0, 2.0) * 0.40, is_snow && cam_dist < 30.0);

    // Emissive lamps, neon signs (gentle live flicker!), and TV screens (live broadcast tint!)
    if (emissive > 0.2) {
        if (emissive > 2.9 && emissive < 3.1 && !is_dyn) {
            // Live animated TV screen static & shifting blue-warm broadcast glow (stays saturated!)
            let scan = 0.85 + 0.15 * sin(in.world_pos.y * 42.0 + globals.cam_pos.w * 14.0);
            let tint = mix(vec3<f32>(0.18, 0.52, 1.0), vec3<f32>(0.92, 0.62, 0.28), 0.5 + 0.5 * sin(globals.cam_pos.w * 0.8 + in.world_pos.x * 0.5));
            let col = mix(tint * 0.46 * emissive * scan, fog_col, fog_t);
            return vec4<f32>(col, 1.0);
        }
        if (emissive > 4.7 && emissive < 4.9 && !is_dyn) {
            // Subtle warm neon sign buzz (e.g. КАФЕ 24!)
            let buzz = 0.90 + 0.10 * sin(globals.cam_pos.w * 23.0 + in.world_pos.x * 2.0);
            emissive *= buzz;
        }
        let col = mix(albedo * emissive, fog_col, fog_t);
        return vec4<f32>(col, 1.0);
    }

    let ndotv = max(dot(n, v), 0.0);
    let fresnel = pow(1.0 - ndotv, 4.0);

    let sh_q = i32(globals.fx1.y + 0.5);
    let ndotl_sun = max(dot(n, sun_dir), 0.0);
    let sun_vis = select(1.0, sample_sun_shadow(in.world_pos, n, sh_q), ndotl_sun > 0.001 && globals.sun_dir.w > 0.02);

    let hemi = n.y * 0.5 + 0.5;
    let ambient_col = mix(globals.sky_horizon.rgb * 0.36, globals.sky_zenith.rgb * 0.86 + vec3<f32>(0.02, 0.03, 0.05), hemi);
    let diffuse_base = albedo * (1.0 - metallic * 0.82);
    let f0 = mix(vec3<f32>(0.04), albedo, metallic);

    // H14 fix: restrained indoor ambient & bounce so rooms look cozy and moody (never washed out!)
    let ao_pow = pow(max(ao, 0.25), 1.15);
    var color = diffuse_base * (ambient_col * globals.sun_color.w * sky_vis + vec3<f32>(0.018, 0.024, 0.036)) * ao_pow;
    let indoor_fill = (1.0 - sky_vis) * 0.068 * ao_pow;
    color += diffuse_base * vec3<f32>(0.96, 0.78, 0.56) * indoor_fill;

    let sun_rad = globals.sun_color.rgb * globals.sun_dir.w * sun_vis;
    let h_sun = normalize(sun_dir + v);
    let spec_pow = mix(96.0, 6.0, roughness * roughness);
    let spec_sun = pow(max(dot(n, h_sun), 0.0), spec_pow) * (mix(0.45, 0.03, roughness) + sparkle);
    color += (diffuse_base * ndotl_sun + (f0 + vec3<f32>(0.03)) * spec_sun * ndotl_sun * 2.2) * sun_rad;

    // Local Lights with balanced inverse-square falloff (prevents close-up blowout!)
    let lcount = i32(globals.params.y);
    for (var i = 0; i < 24; i = i + 1) {
        if (i >= lcount) {
            break;
        }
        let l = light_buf.lights[i];
        let to_l = l.pos_radius.xyz - in.world_pos;
        let dist2 = dot(to_l, to_l);
        let rad = l.pos_radius.w;
        if (dist2 > rad * rad || dist2 < 1e-4) {
            continue;
        }
        let dist = sqrt(dist2);
        let ldir = to_l / dist;
        let ndotl = max(dot(n, ldir), 0.0);
        if (ndotl <= 0.001) {
            continue;
        }
        let norm_d = dist / rad;
        let win = pow(max(1.0 - norm_d * norm_d, 0.0), 2.0);
        var att = win / (1.0 + dist2 * 0.36);
        if (l.dir_cone.w > -0.5) {
            let spot_cos = dot(-ldir, normalize(l.dir_cone.xyz));
            let cone = smoothstep(l.dir_cone.w, min(l.dir_cone.w + 0.24, 0.99), spot_cos);
            if (cone <= 0.001) {
                continue;
            }
            att *= cone;
        }
        let rad_l = l.color_intensity.rgb * l.color_intensity.w * att;
        let h_l = normalize(ldir + v);
        let spec_l = pow(max(dot(n, h_l), 0.0), spec_pow) * (mix(0.42, 0.04, roughness) + sparkle);
        color += (diffuse_base * ndotl + (f0 + vec3<f32>(0.05)) * spec_l * ndotl) * rad_l;
    }

    // Restrained sky reflections indoors & on shadowed non-metal paint (no purple tint wash!)
    let refl_strength = (1.0 - roughness) * (metallic * 0.55 + fresnel * 0.24);
    color += sky_refl * refl_strength * (0.10 + 0.90 * sky_vis);

    color = mix(color, fog_col, fog_t);
    return vec4<f32>(max(color, vec3<f32>(0.0)), 1.0);
}
