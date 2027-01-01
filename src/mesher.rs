use crate::voxel::{
    is_opaque, mat_props, ChunkStorage, Mat, VoxelWorld, CHUNKS_X, CHUNKS_Y, CHUNKS_Z, CHUNK_SIZE,
    SECTOR_CHUNKS, VOX_SIZE,
};
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct VoxelVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color_ao: [f32; 4],   // rgb = sRGB albedo, a = smooth voxel AO (0.40..1.0)
    pub mat_params: [f32; 4], // x = roughness, y = metallic, z = emissive, w = flags (-2 particle; -1 glass; else base sky_open + 2.0 tracks + 4.0 dynamic)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CellKey {
    mat: u8,
    ao0: u8,
    ao1: u8,
    ao2: u8,
    ao3: u8,
    ceiling_warm: bool,
    indoor: bool,
}

#[inline]
fn vertex_ao_q(side1: bool, side2: bool, corner: bool) -> u8 {
    if side1 && side2 {
        3
    } else {
        (side1 as u8) + (side2 as u8) + (corner as u8)
    }
}

#[inline]
fn ao_float(q: u8) -> f32 {
    match q {
        0 => 1.00,
        1 => 0.80,
        2 => 0.60,
        _ => 0.40,
    }
}

#[inline]
fn encode_flag(transparent: bool, receives_tracks: bool, indoor: bool, y: i32) -> f32 {
    if transparent {
        return -1.0;
    }
    let sky = if indoor { 0.24 } else { 1.0 };
    if receives_tracks && y <= 18 {
        sky + 2.0
    } else {
        sky
    }
}

// Padded 18x18x18 cache indexing for ~5x faster greedy meshing!
const PAD: usize = 18;
#[inline]
fn pidx(x: i32, y: i32, z: i32) -> usize {
    (((y + 1) as usize) * PAD + ((z + 1) as usize)) * PAD + ((x + 1) as usize)
}

fn fill_padded_cache(world: &VoxelWorld, cx: usize, cy: usize, cz: usize, cache: &mut [u8; PAD * PAD * PAD]) {
    let bx = (cx * CHUNK_SIZE) as i32;
    let by = (cy * CHUNK_SIZE) as i32;
    let bz = (cz * CHUNK_SIZE) as i32;
    let ch = world.get_chunk(cx, cy, cz);

    // Fill interior 16x16x16 directly from ChunkStorage (zero bounds check!)
    match ch {
        ChunkStorage::Air => cache.fill(0),
        ChunkStorage::Uniform(m) => {
            for ly in 0..16i32 {
                for lz in 0..16i32 {
                    let row = pidx(0, ly, lz);
                    cache[row..row + 16].fill(*m);
                }
            }
        }
        ChunkStorage::Slab { bot, top } => {
            for ly in 0..15i32 {
                for lz in 0..16i32 {
                    let row = pidx(0, ly, lz);
                    cache[row..row + 16].fill(*bot);
                }
            }
            for lz in 0..16i32 {
                let row = pidx(0, 15, lz);
                cache[row..row + 16].fill(*top);
            }
        }
        ChunkStorage::Dense(arr) => {
            for ly in 0..16usize {
                for lz in 0..16usize {
                    let src = (ly * 16 + lz) * 16;
                    let dst = pidx(0, ly as i32, lz as i32);
                    cache[dst..dst + 16].copy_from_slice(&arr[src..src + 16]);
                }
            }
        }
    }

    // Fill only the 1-voxel outer border shell using world.get()
    for ly in -1..=16i32 {
        for lz in -1..=16i32 {
            let on_yz_border = ly == -1 || ly == 16 || lz == -1 || lz == 16;
            if on_yz_border {
                for lx in -1..=16i32 {
                    cache[pidx(lx, ly, lz)] = world.get(bx + lx, by + ly, bz + lz);
                }
            } else {
                cache[pidx(-1, ly, lz)] = world.get(bx - 1, by + ly, bz + lz);
                cache[pidx(16, ly, lz)] = world.get(bx + 16, by + ly, bz + lz);
            }
        }
    }
}

/// Builds a merged greedy mesh for an entire 16x16m sector (8x8 XZ chunks x full Y height).
pub fn build_sector_mesh(
    world: &VoxelWorld,
    sx: usize,
    sz: usize,
    opaque_verts: &mut Vec<VoxelVertex>,
    opaque_indices: &mut Vec<u32>,
    glass_verts: &mut Vec<VoxelVertex>,
    glass_indices: &mut Vec<u32>,
) {
    opaque_verts.clear();
    opaque_indices.clear();
    glass_verts.clear();
    glass_indices.clear();

    let cx0 = sx * SECTOR_CHUNKS;
    let cz0 = sz * SECTOR_CHUNKS;

    let mut mask: [Option<CellKey>; 256] = [None; 256];
    let mut cache = [0u8; PAD * PAD * PAD];

    for cy in 0..CHUNKS_Y {
        for cz in cz0..cz0 + SECTOR_CHUNKS {
            for cx in cx0..cx0 + SECTOR_CHUNKS {
                let ch = world.get_chunk(cx, cy, cz);
                if ch.is_empty() {
                    continue;
                }

                // H12 fix: Slab fast path verifies ALL 4 lateral neighbors are solid full (no crater holes into void!)
                if let ChunkStorage::Slab { bot: _, top } = *ch {
                    let top_p = mat_props(top);
                    let above_empty = cy + 1 >= CHUNKS_Y || world.get_chunk(cx, cy + 1, cz).is_empty();
                    let px_ok = cx + 1 >= CHUNKS_X || world.get_chunk(cx + 1, cy, cz).is_solid_full();
                    let nx_ok = cx == 0 || world.get_chunk(cx - 1, cy, cz).is_solid_full();
                    let pz_ok = cz + 1 >= CHUNKS_Z || world.get_chunk(cx, cy, cz + 1).is_solid_full();
                    let nz_ok = cz == 0 || world.get_chunk(cx, cy, cz - 1).is_solid_full();
                    if above_empty && px_ok && nx_ok && pz_ok && nz_ok && top != 0 && !top_p.transparent {
                        let wx0 = (cx * CHUNK_SIZE) as i32;
                        let wy = (cy * CHUNK_SIZE + 15) as i32;
                        let wz0 = (cz * CHUNK_SIZE) as i32;
                        let x0m = wx0 as f32 * VOX_SIZE;
                        let x1m = (wx0 + 16) as f32 * VOX_SIZE;
                        let ym = (wy + 1) as f32 * VOX_SIZE;
                        let z0m = wz0 as f32 * VOX_SIZE;
                        let z1m = (wz0 + 16) as f32 * VOX_SIZE;
                        let flag = encode_flag(false, top_p.receives_tracks, false, wy);
                        let base = opaque_verts.len() as u32;
                        let c = [top_p.albedo[0], top_p.albedo[1], top_p.albedo[2], 1.0];
                        let mp = [top_p.roughness, top_p.metallic, top_p.emissive, flag];
                        opaque_verts.push(VoxelVertex { pos: [x0m, ym, z1m], normal: [0.0, 1.0, 0.0], color_ao: c, mat_params: mp });
                        opaque_verts.push(VoxelVertex { pos: [x1m, ym, z1m], normal: [0.0, 1.0, 0.0], color_ao: c, mat_params: mp });
                        opaque_verts.push(VoxelVertex { pos: [x1m, ym, z0m], normal: [0.0, 1.0, 0.0], color_ao: c, mat_params: mp });
                        opaque_verts.push(VoxelVertex { pos: [x0m, ym, z0m], normal: [0.0, 1.0, 0.0], color_ao: c, mat_params: mp });
                        opaque_indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                        continue;
                    }
                }

                // Skip completely buried Uniform solid chunks
                if let ChunkStorage::Uniform(m) = *ch {
                    if is_opaque(m) {
                        let px_s = cx + 1 >= CHUNKS_X || world.get_chunk(cx + 1, cy, cz).is_solid_full();
                        let nx_s = cx == 0 || world.get_chunk(cx - 1, cy, cz).is_solid_full();
                        let py_s = cy + 1 < CHUNKS_Y && world.get_chunk(cx, cy + 1, cz).is_solid_full();
                        let ny_s = cy == 0 || world.get_chunk(cx, cy - 1, cz).is_solid_full();
                        let pz_s = cz + 1 >= CHUNKS_Z || world.get_chunk(cx, cy, cz + 1).is_solid_full();
                        let nz_s = cz == 0 || world.get_chunk(cx, cy, cz - 1).is_solid_full();
                        if px_s && nx_s && py_s && ny_s && pz_s && nz_s {
                            continue;
                        }
                    }
                }

                fill_padded_cache(world, cx, cy, cz, &mut cache);

                let bx = (cx * CHUNK_SIZE) as i32;
                let by = (cy * CHUNK_SIZE) as i32;
                let bz = (cz * CHUNK_SIZE) as i32;

                for face_dir in 0..6u8 {
                    let (d, u_axis, v_axis, sign) = match face_dir {
                        0 => (0usize, 2usize, 1usize, 1i32),  // +X
                        1 => (0usize, 2usize, 1usize, -1i32), // -X
                        2 => (1usize, 0usize, 2usize, 1i32),  // +Y
                        3 => (1usize, 0usize, 2usize, -1i32), // -Y
                        4 => (2usize, 0usize, 1usize, 1i32),  // +Z
                        _ => (2usize, 0usize, 1usize, -1i32), // -Z
                    };
                    let mut nvec = [0i32; 3];
                    nvec[d] = sign;
                    let mut uvec = [0i32; 3];
                    uvec[u_axis] = 1;
                    let mut vvec = [0i32; 3];
                    vvec[v_axis] = 1;

                    if face_dir == 3 && cy == 0 {
                        continue;
                    }

                    for slice in 0..16i32 {
                        let mut any = false;
                        for v in 0..16i32 {
                            for u in 0..16i32 {
                                let mut lp = [0i32; 3];
                                lp[d] = slice;
                                lp[u_axis] = u;
                                lp[v_axis] = v;
                                let m = cache[pidx(lp[0], lp[1], lp[2])];
                                if m == 0 {
                                    mask[(v * 16 + u) as usize] = None;
                                    continue;
                                }
                                let props = mat_props(m);
                                let nlp = [lp[0] + nvec[0], lp[1] + nvec[1], lp[2] + nvec[2]];
                                let nm = cache[pidx(nlp[0], nlp[1], nlp[2])];
                                let visible = if props.transparent {
                                    nm != m && !is_opaque(nm)
                                } else {
                                    !is_opaque(nm)
                                };
                                if !visible {
                                    mask[(v * 16 + u) as usize] = None;
                                    continue;
                                }
                                let is_trans = props.transparent;
                                let wp_x = bx + lp[0];
                                let wp_y = by + lp[1];
                                let wp_z = bz + lp[2];
                                let indoor = if is_trans || props.emissive > 0.0 || wp_y < 16 {
                                    false
                                } else {
                                    world.vertical_sky_open(wp_x + nvec[0], wp_y + nvec[1], wp_z + nvec[2]) < 0.5
                                };
                                // H15 fix: ONLY warm-tint real indoor structural concrete ceiling undersides (never canopies, balconies, trees, or craters!)
                                let ceiling_warm = face_dir == 3 && indoor && m == Mat::Concrete as u8 && wp_y >= 36;

                                let (ao0, ao1, ao2, ao3) = if props.emissive > 0.0 || is_trans {
                                    (0, 0, 0, 0)
                                } else {
                                    let s_un = is_opaque(cache[pidx(nlp[0] - uvec[0], nlp[1] - uvec[1], nlp[2] - uvec[2])]);
                                    let s_up = is_opaque(cache[pidx(nlp[0] + uvec[0], nlp[1] + uvec[1], nlp[2] + uvec[2])]);
                                    let s_vn = is_opaque(cache[pidx(nlp[0] - vvec[0], nlp[1] - vvec[1], nlp[2] - vvec[2])]);
                                    let s_vp = is_opaque(cache[pidx(nlp[0] + vvec[0], nlp[1] + vvec[1], nlp[2] + vvec[2])]);
                                    let c0 = is_opaque(cache[pidx(nlp[0] - uvec[0] - vvec[0], nlp[1] - uvec[1] - vvec[1], nlp[2] - uvec[2] - vvec[2])]);
                                    let c1 = is_opaque(cache[pidx(nlp[0] + uvec[0] - vvec[0], nlp[1] + uvec[1] - vvec[1], nlp[2] + uvec[2] - vvec[2])]);
                                    let c2 = is_opaque(cache[pidx(nlp[0] + uvec[0] + vvec[0], nlp[1] + uvec[1] + vvec[1], nlp[2] + uvec[2] + vvec[2])]);
                                    let c3 = is_opaque(cache[pidx(nlp[0] - uvec[0] + vvec[0], nlp[1] - uvec[1] + vvec[1], nlp[2] - uvec[2] + vvec[2])]);
                                    (
                                        vertex_ao_q(s_un, s_vn, c0),
                                        vertex_ao_q(s_up, s_vn, c1),
                                        vertex_ao_q(s_up, s_vp, c2),
                                        vertex_ao_q(s_un, s_vp, c3),
                                    )
                                };
                                mask[(v * 16 + u) as usize] = Some(CellKey {
                                    mat: m,
                                    ao0,
                                    ao1,
                                    ao2,
                                    ao3,
                                    ceiling_warm,
                                    indoor,
                                });
                                any = true;
                            }
                        }
                        if !any {
                            continue;
                        }

                        for v in 0..16usize {
                            let mut u = 0usize;
                            while u < 16 {
                                let Some(key) = mask[v * 16 + u] else {
                                    u += 1;
                                    continue;
                                };
                                let mut w = 1usize;
                                while u + w < 16 && mask[v * 16 + u + w] == Some(key) {
                                    w += 1;
                                }
                                let mut h = 1usize;
                                'grow: while v + h < 16 {
                                    for du in 0..w {
                                        if mask[(v + h) * 16 + u + du] != Some(key) {
                                            break 'grow;
                                        }
                                    }
                                    h += 1;
                                }
                                for dv in 0..h {
                                    for du in 0..w {
                                        mask[(v + dv) * 16 + u + du] = None;
                                    }
                                }

                                let props = mat_props(key.mat);
                                let mut p0 = [bx as f32, by as f32, bz as f32];
                                p0[d] += (slice + if sign > 0 { 1 } else { 0 }) as f32;
                                p0[u_axis] += u as f32;
                                p0[v_axis] += v as f32;

                                let mut pu = p0;
                                pu[u_axis] += w as f32;
                                let mut pv = p0;
                                pv[v_axis] += h as f32;
                                let mut puv = p0;
                                puv[u_axis] += w as f32;
                                puv[v_axis] += h as f32;

                                let nrm = [nvec[0] as f32, nvec[1] as f32, nvec[2] as f32];
                                let (r, g, b) = if key.ceiling_warm {
                                    (0.76, 0.74, 0.70)
                                } else {
                                    (props.albedo[0], props.albedo[1], props.albedo[2])
                                };
                                let flag = encode_flag(props.transparent, props.receives_tracks, key.indoor, by + slice);
                                let mp = [props.roughness, props.metallic, props.emissive, flag];

                                let c_a = [p0[0] * VOX_SIZE, p0[1] * VOX_SIZE, p0[2] * VOX_SIZE];
                                let c_b = [pu[0] * VOX_SIZE, pu[1] * VOX_SIZE, pu[2] * VOX_SIZE];
                                let c_c = [puv[0] * VOX_SIZE, puv[1] * VOX_SIZE, puv[2] * VOX_SIZE];
                                let c_d = [pv[0] * VOX_SIZE, pv[1] * VOX_SIZE, pv[2] * VOX_SIZE];

                                let ao_a = ao_float(key.ao0);
                                let ao_b = ao_float(key.ao1);
                                let ao_c = ao_float(key.ao2);
                                let ao_d = ao_float(key.ao3);

                                let ab = [c_b[0] - c_a[0], c_b[1] - c_a[1], c_b[2] - c_a[2]];
                                let ac = [c_c[0] - c_a[0], c_c[1] - c_a[1], c_c[2] - c_a[2]];
                                let cross = [
                                    ab[1] * ac[2] - ab[2] * ac[1],
                                    ab[2] * ac[0] - ab[0] * ac[2],
                                    ab[0] * ac[1] - ab[1] * ac[0],
                                ];
                                let ccw_ok = cross[0] * nrm[0] + cross[1] * nrm[1] + cross[2] * nrm[2] > 0.0;

                                let (verts, indices) = if props.transparent {
                                    (&mut *glass_verts, &mut *glass_indices)
                                } else {
                                    (&mut *opaque_verts, &mut *opaque_indices)
                                };
                                let base = verts.len() as u32;
                                if ccw_ok {
                                    verts.push(VoxelVertex { pos: c_a, normal: nrm, color_ao: [r, g, b, ao_a], mat_params: mp });
                                    verts.push(VoxelVertex { pos: c_b, normal: nrm, color_ao: [r, g, b, ao_b], mat_params: mp });
                                    verts.push(VoxelVertex { pos: c_c, normal: nrm, color_ao: [r, g, b, ao_c], mat_params: mp });
                                    verts.push(VoxelVertex { pos: c_d, normal: nrm, color_ao: [r, g, b, ao_d], mat_params: mp });
                                } else {
                                    verts.push(VoxelVertex { pos: c_a, normal: nrm, color_ao: [r, g, b, ao_a], mat_params: mp });
                                    verts.push(VoxelVertex { pos: c_d, normal: nrm, color_ao: [r, g, b, ao_d], mat_params: mp });
                                    verts.push(VoxelVertex { pos: c_c, normal: nrm, color_ao: [r, g, b, ao_c], mat_params: mp });
                                    verts.push(VoxelVertex { pos: c_b, normal: nrm, color_ao: [r, g, b, ao_b], mat_params: mp });
                                }
                                if ao_a + ao_c > ao_b + ao_d {
                                    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                                } else {
                                    indices.extend_from_slice(&[base + 1, base + 2, base + 3, base + 1, base + 3, base]);
                                }

                                u += w;
                            }
                        }
                    }
                }
            }
        }
    }
}
