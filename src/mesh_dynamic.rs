use crate::entities::{GameState, PartKind, ParticleKind, ToolKind};
use crate::math::look_basis;
use crate::mesher::VoxelVertex;
use crate::voxel::{mat_props, Mat};
use glam::{Mat4, Quat, Vec3};

// Flag bit +4.0 tells voxel.wgsl this is a dynamic/viewmodel quad (skip world-space micro-grain & bevel crawling!)
const DYN_FLAG: f32 = 4.0;

fn push_box(
    verts: &mut Vec<VoxelVertex>,
    indices: &mut Vec<u32>,
    xf: Mat4,
    center: Vec3,
    half: Vec3,
    mat: Mat,
    emissive_override: Option<f32>,
    flag_override: Option<f32>,
) {
    let p = mat_props(mat as u8);
    let em = emissive_override.unwrap_or(p.emissive);
    let fl = flag_override.unwrap_or(if p.transparent { -1.0 } else { DYN_FLAG + 1.0 });

    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([1.0, 0.0, 0.0], [[1.0, -1.0, 1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0]]),
        ([-1.0, 0.0, 0.0], [[-1.0, -1.0, -1.0], [-1.0, -1.0, 1.0], [-1.0, 1.0, 1.0], [-1.0, 1.0, -1.0]]),
        ([0.0, 1.0, 0.0], [[-1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0]]),
        ([0.0, -1.0, 0.0], [[-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, 1.0]]),
        ([0.0, 0.0, 1.0], [[-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]]),
        ([0.0, 0.0, -1.0], [[1.0, -1.0, -1.0], [-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [1.0, 1.0, -1.0]]),
    ];

    for &(n, corners) in &faces {
        let wn = xf.transform_vector3(Vec3::from(n)).normalize_or_zero();
        let ao = if n[1] < -0.5 { 0.72 } else if n[1] > 0.5 { 1.0 } else { 0.90 };
        let base = verts.len() as u32;
        for &c in &corners {
            let local = center + Vec3::new(c[0] * half.x, c[1] * half.y, c[2] * half.z);
            let wp = xf.transform_point3(local);
            verts.push(VoxelVertex {
                pos: wp.to_array(),
                normal: wn.to_array(),
                color_ao: [p.albedo[0], p.albedo[1], p.albedo[2], ao],
                mat_params: [p.roughness, p.metallic, em, fl],
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// World-space dynamic objects (cars, doors, NPCs, physics props, tracers) — cast shadows, NO viewmodel!
pub fn build_dynamic_mesh(
    state: &GameState,
    opaque_verts: &mut Vec<VoxelVertex>,
    opaque_indices: &mut Vec<u32>,
) {
    opaque_verts.clear();
    opaque_indices.clear();

    // 1. Vehicles
    for v in &state.vehicles {
        let xf = Mat4::from_rotation_translation(v.rotation(), v.pos);
        let paint = if v.wrecked { Mat::Coal } else { v.color_mat };

        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.36, 0.0), Vec3::new(0.86, 0.14, 1.98), Mat::MetalDark, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.66, 0.0), Vec3::new(0.88, 0.28, 2.02), paint, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.88, -1.25), Vec3::new(0.84, 0.12, 0.72), paint, None, None);
        if !v.wrecked {
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 1.01, -1.22), Vec3::new(0.68, 0.025, 0.44), Mat::Snow, None, None);
        }

        let cab_z = if v.is_wagon { 0.42 } else { 0.18 };
        let cab_len = if v.is_wagon { 1.32 } else { 0.94 };
        let win_mat = if v.wrecked { Mat::Scorch } else { Mat::GlassWindow };
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 1.18, cab_z), Vec3::new(0.76, 0.26, cab_len - 0.08), win_mat, None, Some(DYN_FLAG + 1.0));
        for &sx in &[-0.76, 0.76] {
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(sx, 1.18, cab_z - cab_len + 0.14), Vec3::new(0.06, 0.27, 0.06), paint, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(sx, 1.18, cab_z + cab_len - 0.14), Vec3::new(0.06, 0.27, 0.08), paint, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(sx, 1.18, cab_z), Vec3::new(0.05, 0.27, 0.05), paint, None, None);
        }
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 1.48, cab_z), Vec3::new(0.79, 0.06, cab_len), paint, None, None);
        if !v.wrecked {
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 1.56, cab_z), Vec3::new(0.70, 0.035, cab_len - 0.12), Mat::RoofSnow, None, None);
        }

        let chrome = if v.wrecked { Mat::MetalRust } else { Mat::CarChrome };
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.42, -2.06), Vec3::new(0.90, 0.09, 0.09), chrome, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.42, 2.06), Vec3::new(0.90, 0.09, 0.09), chrome, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.66, -2.03), Vec3::new(0.52, 0.12, 0.04), Mat::MetalDark, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.42, -2.16), Vec3::new(0.24, 0.06, 0.015), Mat::PaintWhite, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.42, 2.16), Vec3::new(0.24, 0.06, 0.015), Mat::PaintWhite, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(-0.96, 1.00, -0.58), Vec3::new(0.09, 0.065, 0.055), Mat::MetalDark, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.96, 1.00, -0.58), Vec3::new(0.09, 0.065, 0.055), Mat::MetalDark, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(-0.32, 0.99, -0.82), Vec3::new(0.22, 0.015, 0.015), Mat::MetalDark, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.26, 0.99, -0.82), Vec3::new(0.22, 0.015, 0.015), Mat::MetalDark, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.56, 0.28, 2.08), Vec3::new(0.065, 0.065, 0.12), chrome, None, None);
        for &(ax, az) in &[(-0.88, -1.28), (0.88, -1.28), (-0.88, 1.28), (0.88, 1.28)] {
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(ax, 0.72, az), Vec3::new(0.06, 0.08, 0.42), Mat::MetalDark, None, None);
        }
        if v.is_wagon {
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(-0.62, 1.60, cab_z), Vec3::new(0.03, 0.04, 1.05), Mat::MetalDark, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.62, 1.60, cab_z), Vec3::new(0.03, 0.04, 1.05), Mat::MetalDark, None, None);
        }
        if v.headlights_on && !v.wrecked {
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(-0.32, 0.98, -0.45), Vec3::new(0.22, 0.04, 0.04), Mat::NeonAmber, Some(1.6), None);
        }

        let hl_em = if v.headlights_on && !v.wrecked { Some(7.5) } else { Some(0.0) };
        let hl_mat = if v.headlights_on && !v.wrecked { Mat::HeadlightGlow } else { Mat::CeramicWhite };
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(-0.62, 0.70, -2.04), Vec3::new(0.16, 0.10, 0.04), hl_mat, hl_em, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.62, 0.70, -2.04), Vec3::new(0.16, 0.10, 0.04), hl_mat, hl_em, None);

        // Medium #21 fix: parked cars with lights OFF emit ZERO taillight glow!
        let tl_em = if v.wrecked {
            Some(0.0)
        } else if v.braking {
            Some(7.0)
        } else if v.headlights_on {
            Some(3.0)
        } else {
            Some(0.0)
        };
        let tl_mat = if v.wrecked { Mat::Scorch } else { Mat::TaillightGlow };
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(-0.64, 0.72, 2.04), Vec3::new(0.18, 0.09, 0.04), tl_mat, tl_em, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.64, 0.72, 2.04), Vec3::new(0.18, 0.09, 0.04), tl_mat, tl_em, None);

        for (wx, wy, wz, is_front) in [
            (-0.84, 0.34, -1.28, true),
            (0.84, 0.34, -1.28, true),
            (-0.84, 0.34, 1.28, false),
            (0.84, 0.34, 1.28, false),
        ] {
            let steer = if is_front { -v.steer_angle } else { 0.0 };
            let wrot = Quat::from_rotation_y(steer) * Quat::from_rotation_x(-v.wheel_spin);
            let wxf = xf * Mat4::from_rotation_translation(wrot, Vec3::new(wx, wy, wz));
            push_box(opaque_verts, opaque_indices, wxf, Vec3::ZERO, Vec3::new(0.14, 0.33, 0.33), Mat::TireRubber, None, None);
            push_box(opaque_verts, opaque_indices, wxf, Vec3::new(if wx < 0.0 { -0.02 } else { 0.02 }, 0.0, 0.0), Vec3::new(0.145, 0.17, 0.17), chrome, None, None);
        }
    }

    // 2. Doors
    for d in &state.doors {
        if d.broken {
            continue;
        }
        let rot = Quat::from_rotation_y(-(d.base_yaw + d.angle));
        let xf = Mat4::from_rotation_translation(rot, d.hinge_pos);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(d.width * 0.5, d.height * 0.5, 0.0), Vec3::new(d.width * 0.5, d.height * 0.5, 0.09), d.mat, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(d.width * 0.82, d.height * 0.48, 0.11), Vec3::new(0.06, 0.04, 0.05), Mat::CarChrome, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(d.width * 0.82, d.height * 0.48, -0.11), Vec3::new(0.06, 0.04, 0.05), Mat::CarChrome, None, None);
    }

    // 3. NPC figures
    for n in &state.npcs {
        if !n.alive {
            continue;
        }
        let sway = (state.time * 1.9 + n.idle_phase).sin() * 0.025;
        let xf = Mat4::from_rotation_translation(Quat::from_rotation_y(-n.yaw), n.pos);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(-0.12, 0.09, -0.04), Vec3::new(0.09, 0.09, 0.13), Mat::MetalDark, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.12, 0.09, -0.04), Vec3::new(0.09, 0.09, 0.13), Mat::MetalDark, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(-0.12, 0.46, 0.0), Vec3::new(0.09, 0.29, 0.09), n.pants_mat, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.12, 0.46, 0.0), Vec3::new(0.09, 0.29, 0.09), n.pants_mat, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 1.04 + sway, 0.0), Vec3::new(0.24, 0.34, 0.16), n.coat_mat, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(-0.32, 1.02 + sway, 0.0), Vec3::new(0.08, 0.28, 0.08), n.coat_mat, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.32, 1.02 + sway, 0.0), Vec3::new(0.08, 0.28, 0.08), n.coat_mat, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(-0.32, 0.72 + sway, 0.0), Vec3::new(0.07, 0.07, 0.07), Mat::MetalDark, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.32, 0.72 + sway, 0.0), Vec3::new(0.07, 0.07, 0.07), Mat::MetalDark, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 1.40 + sway, 0.0), Vec3::new(0.18, 0.06, 0.15), n.hat_mat, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 1.59 + sway, 0.0), Vec3::new(0.15, 0.15, 0.15), Mat::SkinTone, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 1.73 + sway, 0.0), Vec3::new(0.16, 0.07, 0.16), n.hat_mat, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(-0.05, 1.60 + sway, -0.155), Vec3::new(0.025, 0.025, 0.01), Mat::Coal, None, None);
        push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.05, 1.60 + sway, -0.155), Vec3::new(0.025, 0.025, 0.01), Mat::Coal, None, None);
    }

    // 4. Dynamic Physics Objects
    for o in &state.objects {
        let xf = Mat4::from_rotation_translation(o.rot, o.pos);
        match o.kind {
            PartKind::DroppedHammer => {
                push_box(opaque_verts, opaque_indices, xf, Vec3::ZERO, Vec3::new(0.035, 0.035, 0.34), Mat::WoodOak, None, None);
                push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.0, -0.32), Vec3::new(0.12, 0.075, 0.075), Mat::MetalDark, None, None);
            }
            PartKind::DroppedPistol => {
                push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.04, -0.04), Vec3::new(0.03, 0.045, 0.16), Mat::MetalDark, None, None);
                push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, -0.04, 0.08), Vec3::new(0.028, 0.07, 0.035), Mat::WoodDark, None, None);
            }
            PartKind::DroppedShotgun => {
                push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.04, -0.10), Vec3::new(0.035, 0.04, 0.38), Mat::MetalDark, None, None);
                push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, -0.02, 0.24), Vec3::new(0.04, 0.06, 0.18), Mat::WoodOak, None, None);
                push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.01, -0.08), Vec3::new(0.045, 0.035, 0.10), Mat::WoodDark, None, None);
            }
            PartKind::DroppedCharge => {
                push_box(opaque_verts, opaque_indices, xf, Vec3::ZERO, o.half_extents, Mat::PaintRed, None, None);
                push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.09, 0.0), Vec3::new(0.04, 0.02, 0.04), Mat::NeonAmber, Some(3.0), None);
            }
            PartKind::ActiveCharge => {
                let blink = (state.time * 18.0).sin() > 0.0;
                push_box(opaque_verts, opaque_indices, xf, Vec3::ZERO, o.half_extents, Mat::PaintRed, None, None);
                push_box(
                    opaque_verts,
                    opaque_indices,
                    xf,
                    Vec3::new(0.0, 0.09, 0.0),
                    Vec3::new(0.045, 0.025, 0.045),
                    if blink { Mat::TaillightGlow } else { Mat::MetalDark },
                    if blink { Some(9.0) } else { Some(0.0) },
                    None,
                );
            }
            PartKind::FuelBarrel => {
                push_box(opaque_verts, opaque_indices, xf, Vec3::ZERO, o.half_extents, Mat::PaintRed, None, None);
                push_box(opaque_verts, opaque_indices, xf, Vec3::ZERO, Vec3::new(o.half_extents.x + 0.015, 0.09, o.half_extents.z + 0.015), Mat::PaintYellow, None, None);
                push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, o.half_extents.y - 0.04, 0.0), Vec3::new(o.half_extents.x + 0.015, 0.035, o.half_extents.z + 0.015), Mat::MetalDark, None, None);
                push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, -o.half_extents.y + 0.04, 0.0), Vec3::new(o.half_extents.x + 0.015, 0.035, o.half_extents.z + 0.015), Mat::MetalDark, None, None);
            }
            PartKind::AmmoBox => {
                push_box(opaque_verts, opaque_indices, xf, Vec3::ZERO, o.half_extents, Mat::MetalGreen, None, None);
                push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, o.half_extents.y + 0.02, 0.0), Vec3::new(0.09, 0.02, 0.04), Mat::PaintYellow, None, None);
            }
            PartKind::Icicle => {
                push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, o.half_extents.y * 0.45, 0.0), Vec3::new(o.half_extents.x * 1.15, o.half_extents.y * 0.55, o.half_extents.z * 1.15), Mat::Ice, None, None);
                push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, -o.half_extents.y * 0.45, 0.0), Vec3::new(o.half_extents.x * 0.55, o.half_extents.y * 0.55, o.half_extents.z * 0.55), Mat::Ice, None, None);
            }
            PartKind::BrokenDoor => {
                push_box(opaque_verts, opaque_indices, xf, Vec3::ZERO, o.half_extents, o.mat, None, None);
                push_box(opaque_verts, opaque_indices, xf, Vec3::new(o.half_extents.x * 0.65, 0.0, 0.09), Vec3::new(0.06, 0.04, 0.04), Mat::CarChrome, None, None);
            }
            PartKind::Crate => {
                push_box(opaque_verts, opaque_indices, xf, Vec3::ZERO, o.half_extents, Mat::WoodCrate, None, None);
                push_box(opaque_verts, opaque_indices, xf, Vec3::ZERO, o.half_extents + Vec3::splat(0.015) * Vec3::new(1.0, 0.25, 1.0), Mat::WoodDark, None, None);
            }
            _ => {
                push_box(opaque_verts, opaque_indices, xf, Vec3::ZERO, o.half_extents, o.mat, None, None);
            }
        }
    }

    // 5. Tracers
    for p in &state.projectiles {
        let xf = Mat4::from_translation(p.pos);
        push_box(opaque_verts, opaque_indices, xf, Vec3::ZERO, Vec3::splat(0.036), Mat::LampWarm, Some(8.0), None);
    }
}

/// Separate First-Person Viewmodel Pass (H13 fix: rendered after depth clear & NEVER cast in shadow pass!).
pub fn build_viewmodel_mesh(
    state: &GameState,
    eye: Vec3,
    cam_fwd: Vec3,
    opaque_verts: &mut Vec<VoxelVertex>,
    opaque_indices: &mut Vec<u32>,
) {
    opaque_verts.clear();
    opaque_indices.clear();
    if state.player.in_vehicle.is_some() || state.photo_mode {
        return;
    }

    let (f, r, u) = look_basis(cam_fwd);
    let kick = state.player.weapon_kick;
    let sway_x = state.player.sway_x;
    let sway_y = state.player.sway_y;
    let bob_x = (state.player.bob_phase * 0.5).cos() * 0.014;
    let bob_y = (state.player.bob_phase).sin().abs() * 0.015;
    let base_pos = eye
        + f * (0.44 - kick * 0.095)
        + r * (0.24 + bob_x + sway_x)
        - u * (0.20 + bob_y + sway_y - kick * 0.045);
    let basis = Mat4::from_cols(r.extend(0.0), u.extend(0.0), (-f).extend(0.0), base_pos.extend(1.0));
    let xf = basis * Mat4::from_rotation_x(kick * 0.28) * Mat4::from_rotation_y(-sway_x * 1.6);

    if state.player.kick_anim > 0.02 {
        let kt = (state.player.kick_anim * std::f32::consts::PI).sin();
        let leg_pos = eye + f * (0.35 + kt * 0.42) + r * 0.04 - u * (0.58 - kt * 0.42);
        let leg_xf = Mat4::from_cols(r.extend(0.0), u.extend(0.0), (-f).extend(0.0), leg_pos.extend(1.0))
            * Mat4::from_rotation_x(-0.85 * kt);
        push_box(opaque_verts, opaque_indices, leg_xf, Vec3::new(0.0, 0.0, 0.16), Vec3::new(0.075, 0.075, 0.24), Mat::FabricCharcoal, None, None);
        push_box(opaque_verts, opaque_indices, leg_xf, Vec3::new(0.0, 0.03, -0.09), Vec3::new(0.082, 0.095, 0.11), Mat::MetalDark, None, None);
    }

    let draw_right_arm = |verts: &mut Vec<VoxelVertex>, idx: &mut Vec<u32>, hand_xf: Mat4, grip_off: Vec3| {
        let arm_xf = hand_xf * Mat4::from_translation(grip_off) * Mat4::from_rotation_x(-0.24) * Mat4::from_rotation_y(-0.20);
        push_box(verts, idx, arm_xf, Vec3::new(0.032, -0.075, 0.25), Vec3::new(0.048, 0.044, 0.19), Mat::CoatNavy, None, None);
        push_box(verts, idx, arm_xf, Vec3::new(0.015, -0.055, 0.075), Vec3::new(0.042, 0.038, 0.028), Mat::FabricCharcoal, None, None);
        push_box(verts, idx, arm_xf, Vec3::new(0.004, -0.042, 0.005), Vec3::new(0.028, 0.030, 0.044), Mat::Coal, None, None);
        push_box(verts, idx, arm_xf, Vec3::new(-0.022, -0.036, -0.010), Vec3::new(0.010, 0.024, 0.028), Mat::MetalDark, None, None);
    };

    // Medium #20 fix: lower, tucked left arm cleanly cupping shotgun pump without occluding sightline!
    let draw_left_arm = |verts: &mut Vec<VoxelVertex>, idx: &mut Vec<u32>, hand_xf: Mat4, grip_off: Vec3| {
        let arm_xf = hand_xf * Mat4::from_translation(grip_off) * Mat4::from_rotation_x(-0.14) * Mat4::from_rotation_y(0.58);
        push_box(verts, idx, arm_xf, Vec3::new(-0.075, -0.105, 0.22), Vec3::new(0.043, 0.040, 0.19), Mat::CoatNavy, None, None);
        push_box(verts, idx, arm_xf, Vec3::new(-0.034, -0.068, 0.052), Vec3::new(0.038, 0.034, 0.026), Mat::FabricCharcoal, None, None);
        push_box(verts, idx, arm_xf, Vec3::new(0.0, -0.034, -0.004), Vec3::new(0.028, 0.022, 0.040), Mat::Coal, None, None);
    };

    match state.player.active_tool {
        ToolKind::Hands => {
            draw_right_arm(opaque_verts, opaque_indices, xf, Vec3::new(0.0, kick * 0.14, -0.06));
            let l_pos = eye + f * (0.44 - kick * 0.04) - r * (0.28 - bob_x - sway_x) - u * (0.27 + bob_y + sway_y);
            let lxf = Mat4::from_cols(r.extend(0.0), u.extend(0.0), (-f).extend(0.0), l_pos.extend(1.0));
            draw_left_arm(opaque_verts, opaque_indices, lxf, Vec3::new(0.02, 0.02, -0.04));
        }
        ToolKind::Hammer => {
            let hxf = xf * Mat4::from_rotation_x(-kick * 1.15);
            push_box(opaque_verts, opaque_indices, hxf, Vec3::new(0.0, -0.04, 0.0), Vec3::new(0.022, 0.08, 0.024), Mat::FabricCharcoal, None, None);
            push_box(opaque_verts, opaque_indices, hxf, Vec3::new(0.0, 0.12, -0.01), Vec3::new(0.019, 0.22, 0.021), Mat::WoodOak, None, None);
            push_box(opaque_verts, opaque_indices, hxf, Vec3::new(0.0, 0.30, -0.015), Vec3::new(0.025, 0.025, 0.028), Mat::CarChrome, None, None);
            push_box(opaque_verts, opaque_indices, hxf, Vec3::new(0.0, 0.33, -0.02), Vec3::new(0.056, 0.054, 0.105), Mat::MetalDark, None, None);
            push_box(opaque_verts, opaque_indices, hxf, Vec3::new(0.0, 0.33, -0.125), Vec3::new(0.046, 0.044, 0.014), Mat::CarChrome, None, None);
            draw_right_arm(opaque_verts, opaque_indices, hxf, Vec3::new(0.0, 0.01, 0.01));
        }
        ToolKind::Pistol => {
            let blowback = kick * 0.055;
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, -0.042, 0.02), Vec3::new(0.019, 0.062, 0.030), Mat::WoodDark, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, -0.102, 0.026), Vec3::new(0.021, 0.008, 0.033), Mat::MetalDark, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.016, -0.055), Vec3::new(0.018, 0.014, 0.115), Mat::Coal, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, -0.012, -0.032), Vec3::new(0.008, 0.018, 0.026), Mat::MetalDark, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.044, -0.075 + blowback), Vec3::new(0.020, 0.024, 0.135), Mat::MetalDark, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.018, 0.047, -0.055 + blowback), Vec3::new(0.004, 0.013, 0.032), Mat::CarChrome, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.042, -0.215), Vec3::new(0.010, 0.010, 0.020), Mat::CarChrome, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.071, -0.195 + blowback), Vec3::new(0.005, 0.007, 0.007), Mat::NeonCyan, Some(2.6), None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(-0.011, 0.071, 0.045 + blowback), Vec3::new(0.004, 0.006, 0.006), Mat::PaintWhite, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.011, 0.071, 0.045 + blowback), Vec3::new(0.004, 0.006, 0.006), Mat::PaintWhite, None, None);
            draw_right_arm(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.005, 0.02));
        }
        ToolKind::Shotgun => {
            let pump_back = (kick * 2.0 - 0.5).clamp(0.0, 1.0) * 0.085;
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.032, -0.02), Vec3::new(0.026, 0.036, 0.11), Mat::MetalDark, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.027, 0.036, -0.02), Vec3::new(0.003, 0.014, 0.042), Mat::CarChrome, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.046, -0.28), Vec3::new(0.017, 0.017, 0.24), Mat::MetalDark, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.012, -0.25), Vec3::new(0.016, 0.016, 0.20), Mat::Coal, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.068, -0.50), Vec3::new(0.006, 0.008, 0.008), Mat::NeonAmber, Some(2.2), None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.005, -0.18 + pump_back), Vec3::new(0.029, 0.028, 0.095), Mat::WoodOak, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, -0.022, 0.14), Vec3::new(0.028, 0.048, 0.11), Mat::WoodDark, None, None);
            draw_right_arm(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.01, 0.09));
            draw_left_arm(opaque_verts, opaque_indices, xf, Vec3::new(-0.008, -0.018, -0.18 + pump_back));
        }
        ToolKind::Charge => {
            let blink = (state.time * 8.0).sin() > 0.0;
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.0, -0.04), Vec3::new(0.075, 0.048, 0.065), Mat::PaintRed, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(-0.032, 0.0, -0.04), Vec3::new(0.012, 0.052, 0.068), Mat::FabricCharcoal, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.032, 0.0, -0.04), Vec3::new(0.012, 0.052, 0.068), Mat::FabricCharcoal, None, None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.0, 0.052, -0.052), Vec3::new(0.042, 0.008, 0.022), Mat::NeonAmber, Some(2.6), None);
            push_box(opaque_verts, opaque_indices, xf, Vec3::new(0.042, 0.058, -0.018), Vec3::new(0.014, 0.014, 0.014), if blink { Mat::TaillightGlow } else { Mat::MetalDark }, if blink { Some(6.0) } else { Some(0.0) }, None);
            draw_right_arm(opaque_verts, opaque_indices, xf, Vec3::new(0.02, -0.01, 0.03));
            draw_left_arm(opaque_verts, opaque_indices, xf, Vec3::new(-0.04, -0.01, -0.03));
        }
    }
}

/// Camera-facing billboard quads for falling snow, breath vapor, exhaust, explosion smoke, fire & sparks!
pub fn build_particles_mesh(
    state: &GameState,
    cam_fwd: Vec3,
    verts: &mut Vec<VoxelVertex>,
    indices: &mut Vec<u32>,
) {
    verts.clear();
    indices.clear();
    let (_, r, u) = look_basis(cam_fwd);
    let nrm = (-cam_fwd).to_array();
    for p in &state.particles {
        let fade = (p.life / p.max_life.max(0.01)).clamp(0.0, 1.0);
        let sz = p.size * match p.kind {
            ParticleKind::Snow => 1.0,
            ParticleKind::Spark => 1.0,
            _ => 0.65 + (1.0 - fade) * 0.75,
        };
        let a = p.color[3] * fade;
        let base = verts.len() as u32;
        let c0 = p.pos - r * sz - u * sz;
        let c1 = p.pos + r * sz - u * sz;
        let c2 = p.pos + r * sz + u * sz;
        let c3 = p.pos - r * sz + u * sz;
        // mat_params.w = -2.0 triggers soft particle fade path in voxel.wgsl (no Fresnel glass tint!)
        let mp = [0.95, 0.0, p.emissive, -2.0];
        let col = [p.color[0], p.color[1], p.color[2], a];
        verts.push(VoxelVertex { pos: c0.to_array(), normal: nrm, color_ao: col, mat_params: mp });
        verts.push(VoxelVertex { pos: c1.to_array(), normal: nrm, color_ao: col, mat_params: mp });
        verts.push(VoxelVertex { pos: c2.to_array(), normal: nrm, color_ao: col, mat_params: mp });
        verts.push(VoxelVertex { pos: c3.to_array(), normal: nrm, color_ao: col, mat_params: mp });
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}
