struct BloomParams {
    dir: vec4<f32>, // xy = texel direction (1/w, 0) or (0, 1/h), z = threshold, w = strength
};

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_samp: sampler;
@group(0) @binding(2) var<uniform> bp: BloomParams;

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

@fragment
fn fs_bright(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(src_tex, src_samp, in.uv).rgb;
    let lum = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    let soft = smoothstep(bp.dir.z * 0.65, bp.dir.z * 1.65, lum);
    return vec4<f32>(min(c * soft, vec3<f32>(12.0)), 1.0);
}

@fragment
fn fs_blur(in: VsOut) -> @location(0) vec4<f32> {
    let d = bp.dir.xy;
    var sum = textureSample(src_tex, src_samp, in.uv).rgb * 0.227027;
    sum += textureSample(src_tex, src_samp, in.uv + d * 1.384615).rgb * 0.316216;
    sum += textureSample(src_tex, src_samp, in.uv - d * 1.384615).rgb * 0.316216;
    sum += textureSample(src_tex, src_samp, in.uv + d * 3.230769).rgb * 0.070270;
    sum += textureSample(src_tex, src_samp, in.uv - d * 3.230769).rgb * 0.070270;
    return vec4<f32>(sum, 1.0);
}
