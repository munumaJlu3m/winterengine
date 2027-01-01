use crate::entities::{Door, GameState, NpcFigure, PartKind, PhysObject, Player, StaticLight, Vehicle};
use crate::math::Rng;
use crate::voxel::{Mat, VoxelWorld, CHUNKS_X, CHUNKS_Z, GROUND_VOX_Y, VOX_SIZE};
use glam::{Quat, Vec3};

const FLOOR_H: i32 = 24; // 24 * 0.125m = 3.00m floor-to-floor!
const M: i32 = 8;        // 8 voxels per meter!

#[inline]
fn v2w(x: i32, y: i32, z: i32) -> Vec3 {
    Vec3::new(x as f32 * VOX_SIZE, y as f32 * VOX_SIZE, z as f32 * VOX_SIZE)
}

#[derive(Clone, Copy)]
struct BldgSpec {
    ox_m: i32,
    oz_m: i32,
    w_m: i32,
    d_m: i32,
    floors: i32,
    entrances: i32,
    wall_lower: Mat,
    wall_upper: Mat,
    trim: Mat,
    balconies: bool,
    pitched_roof: bool,
    plaque: Mat,
    furnish_all: bool,
}

fn road_mat_for_meter(mx: i32, mz: i32) -> Mat {
    let ew_main = mz >= 144 && mz < 160;
    let ew_north = mz >= 54 && mz < 66;
    let ew_south = mz >= 236 && mz < 248;
    let ns_west = mx >= 76 && mx < 88;
    let ns_center = mx >= 148 && mx < 162;
    let ns_east = mx >= 218 && mx < 230;

    if ew_main || ew_north || ew_south || ns_west || ns_center || ns_east {
        return Mat::Asphalt;
    }

    let sw_ew = (mz >= 140 && mz < 164) || (mz >= 50 && mz < 70) || (mz >= 232 && mz < 252);
    let sw_ns = (mx >= 72 && mx < 92) || (mx >= 144 && mx < 166) || (mx >= 214 && mx < 234);
    if sw_ew || sw_ns {
        return Mat::Sidewalk;
    }

    // Parking aprons for supermarket & café
    if mx >= 104 && mx < 142 && mz >= 122 && mz < 140 {
        return Mat::Asphalt;
    }
    if mx >= 238 && mx < 270 && mz >= 126 && mz < 140 {
        return Mat::Asphalt;
    }

    let n = ((mx as f32 * 0.14).sin() * (mz as f32 * 0.13).cos()
        + (mx as f32 * 0.05 + mz as f32 * 0.06).sin() * 0.5)
        * 0.5;
    if n > 0.30 { Mat::PackedSnow } else { Mat::Snow }
}

fn hill_height_vox(mx: f32, mz: f32) -> i32 {
    let dx = mx.min(304.0 - mx);
    let dz = mz.min(304.0 - mz);
    let edge_d = dx.min(dz);
    if edge_d >= 20.0 {
        return 0;
    }
    let t = ((20.0 - edge_d) / 20.0).clamp(0.0, 1.0);
    let ridge = ((mx * 0.09).sin() * 0.4 + (mz * 0.11).cos() * 0.4 + (mx * 0.23 + mz * 0.19).sin() * 0.2) * 0.5 + 0.5;
    let h_m = t * t * (6.0 + ridge * 6.5);
    (h_m * 8.0).round() as i32
}

pub fn generate_winter_town(world: &mut VoxelWorld, state: &mut GameState) {
    let mut rng = Rng::new(20261231);
    state.vehicles.clear();
    state.doors.clear();
    state.npcs.clear();
    state.objects.clear();
    state.projectiles.clear();
    state.static_lights.clear();
    state.flashes.clear();
    state.particles.clear();
    state.next_id = 100;

    // 1. Fast Slab ground generation across 152x152 chunks (304x304m)
    for cz in 0..CHUNKS_Z {
        let mz = (cz * 2) as i32;
        for cx in 0..CHUNKS_X {
            let mx = (cx * 2) as i32;
            let m = road_mat_for_meter(mx, mz);
            world.set_slab_chunk(cx, cz, Mat::SoilFrozen, m);
        }
    }

    // H2 fix: Explicit continuous 0.375m (3-vox) curbs along ALL road edges (both even & odd coordinates!)
    let is_ns_road = |mx: i32| (mx >= 76 && mx < 88) || (mx >= 148 && mx < 162) || (mx >= 218 && mx < 230);
    let is_ew_road = |mz: i32| (mz >= 54 && mz < 66) || (mz >= 144 && mz < 160) || (mz >= 236 && mz < 248);

    for &curb_z in &[53, 66, 143, 160, 235, 248] {
        let vz0 = if curb_z == 53 || curb_z == 143 || curb_z == 235 { curb_z * M + 5 } else { curb_z * M };
        let vz1 = vz0 + 2;
        for mx in 24..280 {
            if is_ns_road(mx) {
                continue;
            }
            world.fill_box(mx * M, 15, vz0, (mx + 1) * M - 1, 15, vz1, Mat::Curb);
        }
    }
    for &curb_x in &[75, 88, 147, 162, 217, 230] {
        let vx0 = if curb_x == 75 || curb_x == 147 || curb_x == 217 { curb_x * M + 5 } else { curb_x * M };
        let vx1 = vx0 + 2;
        for mz in 24..280 {
            if is_ew_road(mz) {
                continue;
            }
            world.fill_box(vx0, 15, mz * M, vx1, 15, (mz + 1) * M - 1, Mat::Curb);
        }
    }

    // Crisp slim 0.25m dashed yellow lane lines & wet tire ruts (skip intersections to avoid tic-tac-toe!)
    for &(rz0, rz1) in &[(54, 66), (144, 160), (236, 248)] {
        let mid_v = ((rz0 + rz1) / 2) * M;
        for mx in 24..280 {
            if (mx >= 72 && mx < 92) || (mx >= 144 && mx < 166) || (mx >= 214 && mx < 234) {
                continue;
            }
            if (mx - 24) % 9 < 4 {
                world.fill_box(mx * M, 15, mid_v - 1, (mx + 1) * M - 1, 15, mid_v, Mat::RoadLine);
            }
            for &lane_off in &[3, 5, -5, -3] {
                let lv = mid_v + lane_off * M;
                world.fill_box(mx * M, 15, lv, (mx + 1) * M - 1, 15, lv + 3, Mat::AsphaltWet);
            }
        }
    }
    for &(rx0, rx1) in &[(76, 88), (148, 162), (218, 230)] {
        let mid_v = ((rx0 + rx1) / 2) * M;
        for mz in 24..280 {
            if (mz >= 50 && mz < 70) || (mz >= 140 && mz < 164) || (mz >= 232 && mz < 252) {
                continue;
            }
            if (mz - 24) % 9 < 4 {
                world.fill_box(mid_v - 1, 15, mz * M, mid_v, 15, (mz + 1) * M - 1, Mat::RoadLine);
            }
            for &lane_off in &[3, 5, -5, -3] {
                let lv = mid_v + lane_off * M;
                world.fill_box(lv, 15, mz * M, lv + 3, 15, (mz + 1) * M - 1, Mat::AsphaltWet);
            }
        }
    }

    // Zebra crosswalks at all 9 intersections
    for &iz in &[54, 144, 236] {
        let iz1 = if iz == 144 { 160 } else { iz + 12 };
        for &ix in &[76, 148, 218] {
            let ix1 = if ix == 148 { 162 } else { ix + 12 };
            for s in (iz + 1..iz1 - 1).step_by(2) {
                world.fill_box((ix - 3) * M, 15, s * M, (ix - 1) * M + 4, 15, s * M + 6, Mat::PaintWhite);
                world.fill_box((ix1 + 1) * M, 15, s * M, (ix1 + 3) * M - 4, 15, s * M + 6, Mat::PaintWhite);
            }
            for s in (ix + 1..ix1 - 1).step_by(2) {
                world.fill_box(s * M, 15, (iz - 3) * M, s * M + 6, 15, (iz - 1) * M + 4, Mat::PaintWhite);
                world.fill_box(s * M, 15, (iz1 + 1) * M, s * M + 6, 15, (iz1 + 3) * M - 4, Mat::PaintWhite);
            }
        }
    }

    // 2. Smooth 1x1m rounded snowy valley walls enclosing ALL 4 borders!
    build_border_snow_hills(world, &mut rng);

    // 3. Roadblocks facing INWARD toward the city on all 4 edges!
    for &rz in &[54, 144, 236] {
        let rz1 = if rz == 144 { 160 } else { rz + 12 };
        build_road_barrier_x(world, 22, rz, rz1, 1);   // West edge, plank faces +X
        build_road_barrier_x(world, 282, rz, rz1, -1); // East edge, plank faces -X
    }
    for &rx in &[76, 148, 218] {
        let rx1 = if rx == 148 { 162 } else { rx + 12 };
        build_road_barrier_z(world, 22, rx, rx1, 1);   // North edge, plank faces +Z
        build_road_barrier_z(world, 280, rx, rx1, -1); // South edge, plank faces -Z
    }

    // 4. Buildings & Districts
    // --- NORTH ROW ---
    build_apartment_block(world, state, BldgSpec {
        ox_m: 32, oz_m: 26, w_m: 36, d_m: 16, floors: 10, entrances: 2,
        wall_lower: Mat::Concrete, wall_upper: Mat::PanelSoviet, trim: Mat::StuccoGrey,
        balconies: true, pitched_roof: false, plaque: Mat::NeonAmber, furnish_all: false,
    });
    build_apartment_block(world, state, BldgSpec {
        ox_m: 100, oz_m: 26, w_m: 40, d_m: 16, floors: 10, entrances: 2,
        wall_lower: Mat::MetalDark, wall_upper: Mat::PlasterBlue, trim: Mat::PaintWhite,
        balconies: true, pitched_roof: false, plaque: Mat::NeonCyan, furnish_all: true,
    });
    build_apartment_block(world, state, BldgSpec {
        ox_m: 170, oz_m: 26, w_m: 38, d_m: 16, floors: 9, entrances: 2,
        wall_lower: Mat::BrickDark, wall_upper: Mat::PlasterOchre, trim: Mat::PlasterCream,
        balconies: true, pitched_roof: false, plaque: Mat::NeonAmber, furnish_all: false,
    });
    build_apartment_block(world, state, BldgSpec {
        ox_m: 238, oz_m: 28, w_m: 34, d_m: 16, floors: 7, entrances: 1,
        wall_lower: Mat::BrickDark, wall_upper: Mat::BrickRed, trim: Mat::StuccoGrey,
        balconies: true, pitched_roof: false, plaque: Mat::NeonAmber, furnish_all: false,
    });

    // --- MID-NORTH ROW (HERO AVENUE) ---
    build_apartment_block(world, state, BldgSpec {
        ox_m: 30, oz_m: 84, w_m: 36, d_m: 16, floors: 6, entrances: 2,
        wall_lower: Mat::BrickDark, wall_upper: Mat::BrickRed, trim: Mat::PaintWhite,
        balconies: true, pitched_roof: false, plaque: Mat::NeonAmber, furnish_all: true,
    });
    build_playground(world, 36 * M, 114 * M);

    build_apartment_block(world, state, BldgSpec {
        ox_m: 98, oz_m: 78, w_m: 40, d_m: 16, floors: 10, entrances: 2,
        wall_lower: Mat::Concrete, wall_upper: Mat::PanelSoviet, trim: Mat::StuccoGrey,
        balconies: true, pitched_roof: false, plaque: Mat::NeonAmber, furnish_all: true,
    });
    build_supermarket(world, state, 102 * M, 112 * M);

    build_apartment_block(world, state, BldgSpec {
        ox_m: 170, oz_m: 78, w_m: 38, d_m: 16, floors: 5, entrances: 2,
        wall_lower: Mat::PlasterCream, wall_upper: Mat::PlasterBlue, trim: Mat::WoodDark,
        balconies: true, pitched_roof: true, plaque: Mat::NeonAmber, furnish_all: true,
    });
    build_cafe(world, state, 174 * M, 116 * M);

    build_apartment_block(world, state, BldgSpec {
        ox_m: 238, oz_m: 82, w_m: 34, d_m: 16, floors: 8, entrances: 1,
        wall_lower: Mat::BrickDark, wall_upper: Mat::PlasterGreen, trim: Mat::PlasterCream,
        balconies: true, pitched_roof: false, plaque: Mat::NeonCyan, furnish_all: false,
    });

    // --- MID-SOUTH ROW ---
    build_garages_row(world, state, 28 * M, 174 * M, 6);
    build_transformer_substation(world, 65 * M, 176 * M);
    build_apartment_block(world, state, BldgSpec {
        ox_m: 32, oz_m: 202, w_m: 32, d_m: 16, floors: 4, entrances: 1,
        wall_lower: Mat::BrickDark, wall_upper: Mat::BrickWarm, trim: Mat::WoodDark,
        balconies: false, pitched_roof: true, plaque: Mat::NeonAmber, furnish_all: false,
    });

    build_central_park(world, state, 96 * M, 170 * M, &mut rng);

    build_apartment_block(world, state, BldgSpec {
        ox_m: 170, oz_m: 180, w_m: 38, d_m: 16, floors: 7, entrances: 2,
        wall_lower: Mat::BrickDark, wall_upper: Mat::BrickWarm, trim: Mat::StuccoGrey,
        balconies: true, pitched_roof: false, plaque: Mat::NeonAmber, furnish_all: true,
    });
    build_bus_stop(world, state, 126 * M, 165 * M);
    build_bus_stop(world, state, 180 * M, 138 * M);

    build_apartment_block(world, state, BldgSpec {
        ox_m: 238, oz_m: 174, w_m: 32, d_m: 16, floors: 5, entrances: 1,
        wall_lower: Mat::StuccoGrey, wall_upper: Mat::PlasterCream, trim: Mat::BrickDark,
        balconies: true, pitched_roof: false, plaque: Mat::NeonAmber, furnish_all: false,
    });
    build_cottage(world, state, 240 * M, 206 * M);

    // --- FAR SOUTH ROW ---
    build_apartment_block(world, state, BldgSpec {
        ox_m: 102, oz_m: 256, w_m: 36, d_m: 16, floors: 5, entrances: 2,
        wall_lower: Mat::BrickDark, wall_upper: Mat::PlasterOchre, trim: Mat::PaintWhite,
        balconies: true, pitched_roof: false, plaque: Mat::NeonAmber, furnish_all: false,
    });
    build_apartment_block(world, state, BldgSpec {
        ox_m: 172, oz_m: 256, w_m: 36, d_m: 16, floors: 6, entrances: 2,
        wall_lower: Mat::Concrete, wall_upper: Mat::PlasterBlue, trim: Mat::StuccoGrey,
        balconies: true, pitched_roof: false, plaque: Mat::NeonCyan, furnish_all: false,
    });

    // 5. Streetlamps + subtle overhead powerline wires linking Main Avenue poles!
    let mut north_poles = Vec::new();
    let mut south_poles = Vec::new();
    for mx in (36..270).step_by(24) {
        if (mx > 70 && mx < 94) || (mx > 142 && mx < 168) || (mx > 212 && mx < 236) {
            continue;
        }
        build_streetlamp(world, state, mx * M, 16, 141 * M, 1);
        build_streetlamp(world, state, mx * M, 16, 162 * M, -1);
        north_poles.push((mx * M, 141 * M));
        south_poles.push((mx * M, 162 * M));
        if mx % 48 == 36 {
            build_streetlamp(world, state, mx * M, 16, 51 * M, 1);
            build_streetlamp(world, state, mx * M, 16, 250 * M, -1);
        }
    }
    for pair in north_poles.windows(2) {
        let (x0, z0) = pair[0];
        let (x1, z1) = pair[1];
        if x1 - x0 <= 30 * M {
            draw_sag_wire(world, [x0, 58, z0], [x1, 58, z1], 4, Mat::Coal);
        }
    }
    for pair in south_poles.windows(2) {
        let (x0, z0) = pair[0];
        let (x1, z1) = pair[1];
        if x1 - x0 <= 30 * M {
            draw_sag_wire(world, [x0, 58, z0], [x1, 58, z1], 4, Mat::Coal);
        }
    }
    for mz in (40..268).step_by(28) {
        if (mz > 48 && mz < 72) || (mz > 138 && mz < 166) || (mz > 230 && mz < 254) {
            continue;
        }
        build_streetlamp(world, state, 145 * M, 16, mz * M, 0);
        build_streetlamp(world, state, 164 * M, 16, mz * M, 0);
    }

    // Courtyard benches & trash bins along Hero Boulevard
    for &(bx, bz) in &[(108, 138), (136, 138), (178, 139), (140, 164), (168, 164)] {
        build_bench_and_bin(world, bx * M, 16, bz * M);
    }

    // 6. Lush Snowy Pine Trees anchored cleanly on TOP of hills so bases never get buried!
    let mut pines = Vec::new();
    for mx in (24..284).step_by(14) {
        pines.push((mx, 14 + rng.range_i32(0, 6), rng.range_i32(5, 8)));
        pines.push((mx, 286 + rng.range_i32(0, 6), rng.range_i32(5, 8)));
    }
    for mz in (28..280).step_by(16) {
        pines.push((16 + rng.range_i32(0, 5), mz, rng.range_i32(5, 8)));
        pines.push((286 + rng.range_i32(0, 5), mz, rng.range_i32(5, 8)));
    }
    pines.extend_from_slice(&[
        (96, 108, 5), (140, 108, 5), (210, 108, 5), (68, 128, 5),
        (166, 174, 5), (212, 224, 5), (96, 226, 6), (26, 134, 5),
        (274, 134, 5), (274, 222, 5),
    ]);
    for &(px, pz, sz) in &pines {
        let base_y = 16 + hill_height_vox(px as f32, pz as f32);
        build_pine(world, px * M, base_y, pz * M, sz, &mut rng);
    }

    // 7. 10 Drivable Vehicles (using metallic car paints — NO Mat::CoatNavy!)
    let veh_defs = [
        (Vec3::new(136.0, 2.0, 155.5), std::f32::consts::FRAC_PI_2, Mat::PaintTeal, false, true),
        (Vec3::new(124.0, 2.0, 136.0), 0.04, Mat::PaintRed, true, false),
        (Vec3::new(168.0, 2.0, 149.0), -std::f32::consts::FRAC_PI_2, Mat::PaintYellow, false, true),
        (Vec3::new(158.0, 2.0, 126.0), 0.0, Mat::PaintWhite, true, true),
        (Vec3::new(152.0, 2.0, 182.0), std::f32::consts::PI, Mat::MetalDark, false, true),
        (Vec3::new(84.5, 2.0, 134.0), 0.0, Mat::PaintOrange, false, false),
        (Vec3::new(226.5, 2.0, 118.0), 0.0, Mat::MetalGreen, true, false),
        (Vec3::new(118.0, 2.0, 62.5), std::f32::consts::FRAC_PI_2, Mat::PaintWhite, false, true),
        (Vec3::new(196.0, 2.0, 240.0), -std::f32::consts::FRAC_PI_2, Mat::PaintRed, false, false),
        (Vec3::new(252.0, 2.0, 132.0), 0.05, Mat::PaintTeal, true, false),
    ];
    for &(pos, yaw, mat, wagon, lights) in &veh_defs {
        let id = state.alloc_id();
        state.vehicles.push(Vehicle::new(id, pos, yaw, mat, wagon, lights));
    }

    // 8. Static/Idle Voxel People — H4 fix: NPC #14 & #15 placed cleanly in furnished rooms of ДОМ 14!
    let npc_defs = [
        (Vec3::new(128.0, 2.0, 166.5), 3.1, Mat::CoatNavy, Mat::FabricBeige),
        (Vec3::new(131.0, 2.0, 167.0), 2.7, Mat::CoatBurgundy, Mat::FabricCharcoal),
        (Vec3::new(146.0, 2.0, 142.0), 0.4, Mat::CoatMustard, Mat::FabricBlue),
        (Vec3::new(164.0, 2.0, 141.5), -0.8, Mat::CoatOlive, Mat::FabricRed),
        (Vec3::new(182.0, 2.0, 140.5), 2.1, Mat::CoatNavy, Mat::FabricRed),
        (Vec3::new(112.0, 2.0, 138.0), 0.1, Mat::CoatBurgundy, Mat::FabricBeige),
        (Vec3::new(120.0, 2.5, 118.0), 3.1, Mat::CoatNavy, Mat::FabricBeige), // inside Supermarket
        (Vec3::new(188.0, 2.5, 122.0), 2.8, Mat::CoatMustard, Mat::FabricCharcoal), // inside Café
        (Vec3::new(118.0, 2.0, 198.0), -1.5, Mat::CoatBurgundy, Mat::FabricGreen), // Park
        (Vec3::new(124.0, 2.0, 206.0), 0.9, Mat::CoatOlive, Mat::FabricCharcoal),
        (Vec3::new(116.0, 2.0, 212.0), 0.2, Mat::CoatNavy, Mat::FabricBlue),
        (Vec3::new(112.0, 2.0, 98.0), 0.1, Mat::CoatOlive, Mat::FabricBeige),
        (Vec3::new(48.0, 2.0, 106.0), 0.2, Mat::CoatMustard, Mat::FabricCharcoal),
        (Vec3::new(38.0, 2.5, 92.0), 2.2, Mat::CoatMustard, Mat::FabricCharcoal), // ДОМ 12 apt
        (Vec3::new(176.2, 2.5, 89.2), -1.2, Mat::CoatNavy, Mat::FabricRed), // ДОМ 14 Floor 1 West living room
        (Vec3::new(189.0, 5.5, 89.5), 1.9, Mat::CoatBurgundy, Mat::FabricBeige), // ДОМ 14 Floor 2 Center living room
        (Vec3::new(122.0, 2.0, 48.0), 0.0, Mat::CoatOlive, Mat::FabricBlue),
        (Vec3::new(256.0, 2.0, 141.0), 2.4, Mat::CoatNavy, Mat::FabricRed),
    ];
    for (i, &(pos, yaw, coat, hat)) in npc_defs.iter().enumerate() {
        let id = state.alloc_id();
        state.npcs.push(NpcFigure {
            id,
            pos,
            yaw,
            coat_mat: coat,
            hat_mat: hat,
            pants_mat: if i % 2 == 0 { Mat::FabricCharcoal } else { Mat::FabricBlue },
            alive: true,
            idle_phase: i as f32 * 1.13,
        });
    }

    // Crates, Explosive Fuel Barrels & Ammo Boxes!
    spawn_crate_stack(state, Vec3::new(116.0, 2.0, 108.0), 3);
    spawn_crate_stack(state, Vec3::new(192.0, 2.0, 134.0), 2);
    spawn_crate_stack(state, Vec3::new(46.0, 2.0, 110.0), 2);
    for &bpos in &[
        Vec3::new(49.5, 2.0, 101.4),
        Vec3::new(50.3, 2.0, 101.8),
        Vec3::new(34.5, 2.0, 183.5),
        Vec3::new(35.3, 2.0, 183.7),
        Vec3::new(62.8, 2.0, 179.0),
        Vec3::new(131.0, 2.0, 128.0),
        Vec3::new(131.8, 2.0, 128.4),
        Vec3::new(191.0, 2.0, 131.5),
    ] {
        let id = state.alloc_id();
        let mut o = PhysObject::new(id, PartKind::FuelBarrel, bpos + Vec3::Y * 0.45, Vec3::new(0.29, 0.45, 0.29), Mat::PaintRed);
        o.sleeping = true;
        o.sleep_timer = 5.0;
        state.objects.push(o);
    }
    for &apos in &[
        Vec3::new(108.0, 2.5, 116.5), // inside Supermarket
        Vec3::new(39.0, 2.12, 178.0), // inside Garage 2
        Vec3::new(48.0, 2.0, 108.5),  // courtyard ДОМ 12
    ] {
        let id = state.alloc_id();
        let mut o = PhysObject::new(id, PartKind::AmmoBox, apos + Vec3::Y * 0.16, Vec3::new(0.24, 0.16, 0.18), Mat::MetalGreen);
        o.sleeping = true;
        o.sleep_timer = 5.0;
        state.objects.push(o);
    }

    state.player = Player::new(Vec3::new(150.0, 2.0, 168.0), -0.32);
    state.player.pitch = 0.08;
    state.player.cam_y_smooth = state.player.pos.y + state.player.eye_height();
    state.time_cycle_t = state.time_of_day.default_cycle_t();

    world.mark_all_dirty();
    world.freeze_base_snapshot();
}

/// Smooth 1x1m rounded snowy valley walls closing ALL 4 map edges!
fn build_border_snow_hills(world: &mut VoxelWorld, rng: &mut Rng) {
    for mz in 0..304 {
        for mx in 0..304 {
            let h_vox = hill_height_vox(mx as f32 + 0.5, mz as f32 + 0.5);
            if h_vox < 2 {
                continue;
            }
            let x0 = mx * M;
            let z0 = mz * M;
            let top_y = 15 + h_vox + if rng.chance(0.25) { 1 } else { 0 };
            if h_vox >= 16 {
                world.fill_box(x0, 16, z0, x0 + M - 1, top_y - 2, z0 + M - 1, Mat::PackedSnow);
                world.fill_box(x0, top_y - 1, z0, x0 + M - 1, top_y, z0 + M - 1, Mat::Snow);
            } else {
                world.fill_box(x0, 16, z0, x0 + M - 1, top_y, z0 + M - 1, Mat::Snow);
            }
        }
    }
}

fn build_road_barrier_x(world: &mut VoxelWorld, xm: i32, z0m: i32, z1m: i32, face_dir: i32) {
    let x = xm * M;
    // Snow mound behind the red/white barrier facing inward toward the city!
    if face_dir > 0 {
        world.fill_box(x - 14, 16, z0m * M, x - 2, 24, z1m * M, Mat::Snow);
        world.fill_box(x, 16, z0m * M + 4, x + 2, 23, z1m * M - 4, Mat::PaintRed);
        world.fill_box(x, 20, z0m * M + 4, x + 2, 21, z1m * M - 4, Mat::PaintWhite);
    } else {
        world.fill_box(x + 2, 16, z0m * M, x + 14, 24, z1m * M, Mat::Snow);
        world.fill_box(x - 2, 16, z0m * M + 4, x, 23, z1m * M - 4, Mat::PaintRed);
        world.fill_box(x - 2, 20, z0m * M + 4, x, 21, z1m * M - 4, Mat::PaintWhite);
    }
}

fn build_road_barrier_z(world: &mut VoxelWorld, zm: i32, x0m: i32, x1m: i32, face_dir: i32) {
    let z = zm * M;
    if face_dir > 0 {
        world.fill_box(x0m * M, 16, z - 14, x1m * M, 24, z - 2, Mat::Snow);
        world.fill_box(x0m * M + 4, 16, z, x1m * M - 4, 23, z + 2, Mat::PaintRed);
        world.fill_box(x0m * M + 4, 20, z, x1m * M - 4, 21, z + 2, Mat::PaintWhite);
    } else {
        world.fill_box(x0m * M, 16, z + 2, x1m * M, 24, z + 14, Mat::Snow);
        world.fill_box(x0m * M + 4, 16, z - 2, x1m * M - 4, 23, z, Mat::PaintRed);
        world.fill_box(x0m * M + 4, 20, z - 2, x1m * M - 4, 21, z, Mat::PaintWhite);
    }
}

fn draw_sag_wire(world: &mut VoxelWorld, a: [i32; 3], b: [i32; 3], sag: i32, mat: Mat) {
    let steps = (b[0] - a[0]).abs().max((b[2] - a[2]).abs()).max(1);
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let x = a[0] + ((b[0] - a[0]) as f32 * t).round() as i32;
        let z = a[2] + ((b[2] - a[2]) as f32 * t).round() as i32;
        let y_lin = a[1] + ((b[1] - a[1]) as f32 * t).round() as i32;
        let droop = (4.0 * t * (1.0 - t) * sag as f32).round() as i32;
        world.set_gen(x, y_lin - droop, z, mat);
    }
}

fn build_bench_and_bin(world: &mut VoxelWorld, x: i32, y: i32, z: i32) {
    world.fill_box(x - 6, y + 3, z - 2, x + 6, y + 3, z + 2, Mat::WoodOak);
    world.fill_box(x - 6, y + 4, z - 2, x + 6, y + 7, z - 2, Mat::WoodOak);
    world.fill_box(x - 5, y, z - 1, x - 5, y + 2, z + 1, Mat::MetalDark);
    world.fill_box(x + 5, y, z - 1, x + 5, y + 2, z + 1, Mat::MetalDark);
    world.fill_box(x + 9, y, z - 1, x + 11, y + 4, z + 1, Mat::MetalGreen);
    world.set_gen(x + 10, y + 5, z, Mat::Snow);
}

fn build_transformer_substation(world: &mut VoxelWorld, ox: i32, oz: i32) {
    let x1 = ox + 32;
    let z1 = oz + 28;
    world.fill_box(ox, 15, oz, x1, 16, z1, Mat::Concrete);
    world.fill_box(ox, 17, oz, x1, 38, oz + 1, Mat::StuccoGrey);
    world.fill_box(ox, 17, z1 - 1, x1, 38, z1, Mat::StuccoGrey);
    world.fill_box(ox, 17, oz, ox + 1, 38, z1, Mat::StuccoGrey);
    world.fill_box(x1 - 1, 17, oz, x1, 38, z1, Mat::StuccoGrey);
    // Double steel vents + yellow/black hazard sign
    world.fill_box(ox + 6, 17, z1, ox + 15, 32, z1, Mat::MetalDark);
    world.fill_box(ox + 17, 17, z1, ox + 26, 32, z1, Mat::MetalDark);
    world.fill_box(ox + 14, 24, z1 + 1, ox + 18, 27, z1 + 1, Mat::PaintYellow);
    world.fill_box(ox - 1, 39, oz - 1, x1 + 1, 40, z1 + 1, Mat::RoofSlate);
    world.fill_box(ox + 1, 41, oz + 1, x1 - 1, 41, z1 - 1, Mat::RoofSnow);
}

fn spawn_icicles_row(state: &mut GameState, x0: i32, x1: i32, y_top: i32, z: i32, step: i32, seed: u64) {
    let mut rng = Rng::new(seed);
    let mut x = x0;
    while x <= x1 {
        if rng.chance(0.55) {
            let h_m = rng.range(0.24, 0.48);
            let id = state.alloc_id();
            let mut o = PhysObject::new(
                id,
                PartKind::Icicle,
                v2w(x, y_top, z) - Vec3::Y * (h_m * 0.5),
                Vec3::new(0.045, h_m * 0.5, 0.045),
                Mat::Ice,
            );
            o.sleeping = true;
            o.stuck = true;
            o.sleep_timer = 999.0;
            state.objects.push(o);
        }
        x += step;
    }
}

fn spawn_crate_stack(state: &mut GameState, base: Vec3, count: usize) {
    for i in 0..count {
        let id = state.alloc_id();
        let ox = if i == 1 { 0.72 } else if i == 2 { 0.34 } else { 0.0 };
        let oy = if i == 2 { 0.62 } else { 0.0 };
        let mut o = PhysObject::new(
            id,
            PartKind::Crate,
            base + Vec3::new(ox, 0.31 + oy, if i == 1 { 0.12 } else { 0.0 }),
            Vec3::splat(0.30),
            Mat::WoodCrate,
        );
        o.rot = Quat::from_rotation_y(i as f32 * 0.18);
        o.sleeping = true;
        o.sleep_timer = 5.0;
        state.objects.push(o);
    }
}

fn build_streetlamp(world: &mut VoxelWorld, state: &mut GameState, x: i32, base_y: i32, z: i32, arm_z_dir: i32) {
    world.fill_box(x - 1, base_y, z - 1, x + 1, base_y + 3, z + 1, Mat::MetalDark);
    world.fill_box(x, base_y + 4, z, x, base_y + 44, z, Mat::MetalDark);
    let lamp_z = z + arm_z_dir * 10;
    if arm_z_dir != 0 {
        world.fill_box(x, base_y + 44, z.min(lamp_z), x, base_y + 44, z.max(lamp_z), Mat::MetalDark);
        world.fill_box(x - 1, base_y + 43, lamp_z - 1, x + 1, base_y + 43, lamp_z + 1, Mat::MetalDark);
        world.fill_box(x - 1, base_y + 41, lamp_z - 1, x + 1, base_y + 42, lamp_z + 1, Mat::LampWarm);
        state.static_lights.push(StaticLight {
            pos: v2w(x, base_y + 39, lamp_z),
            color: Vec3::new(1.0, 0.74, 0.38),
            intensity: 15.0,
            radius: 22.0,
            dir: Vec3::ZERO,
            cone_cos: -1.0,
            cast_shadow: false,
        });
    } else {
        world.fill_box(x - 1, base_y + 45, z - 1, x + 1, base_y + 45, z + 1, Mat::MetalDark);
        world.fill_box(x - 1, base_y + 42, z - 1, x + 1, base_y + 44, z + 1, Mat::LampWarm);
        state.static_lights.push(StaticLight {
            pos: v2w(x, base_y + 40, z),
            color: Vec3::new(1.0, 0.76, 0.42),
            intensity: 14.0,
            radius: 20.0,
            dir: Vec3::ZERO,
            cone_cos: -1.0,
            cast_shadow: false,
        });
    }
}

fn build_pine(world: &mut VoxelWorld, cx: i32, base_y: i32, cz: i32, size: i32, rng: &mut Rng) {
    let trunk_h = 12 + size * 3;
    world.fill_box(cx - 1, base_y, cz - 1, cx + 1, base_y + trunk_h, cz + 1, Mat::TreeTrunk);
    let layers = 5 + size / 2;
    let mut y = base_y + 9;
    for l in 0..layers {
        let frac = l as f32 / layers as f32;
        let rad = ((size as f32 * 1.95 + 5.5) * (1.0 - frac * 0.74)).ceil() as i32;
        for dy in 0..5 {
            let r = (rad - dy / 2).max(2);
            let trim = (r / 2).max(1);
            world.fill_box(cx - r, y + dy, cz - r, cx + r, y + dy, cz + r, Mat::TreePine);
            world.clear_box(cx - r, y + dy, cz - r, cx - r + trim - 1, y + dy, cz - r + trim - 1);
            world.clear_box(cx + r - trim + 1, y + dy, cz - r, cx + r, y + dy, cz - r + trim - 1);
            world.clear_box(cx - r, y + dy, cz + r - trim + 1, cx - r + trim - 1, y + dy, cz + r);
            world.clear_box(cx + r - trim + 1, y + dy, cz + r - trim + 1, cx + r, y + dy, cz + r);
            // Natural scattered snow tufts on upper rim instead of harsh flat white stripes!
            if dy >= 3 {
                for dz in -r..=r {
                    for dx in -r..=r {
                        if dx.abs() + dz.abs() >= r && dx.abs() + dz.abs() <= r + 3 && rng.chance(0.45) {
                            if world.get(cx + dx, y + dy, cz + dz) != 0 {
                                world.set_gen(cx + dx, y + dy, cz + dz, Mat::TreePineSnow);
                            }
                        }
                    }
                }
            }
        }
        y += 4;
    }
    world.fill_box(cx - 2, y, cz - 2, cx + 2, y + 2, cz + 2, Mat::TreePine);
    world.fill_box(cx - 1, y + 3, cz - 1, cx + 1, y + 5, cz + 1, Mat::TreePineSnow);
}

fn place_door_entity(
    state: &mut GameState,
    hinge_vox: [i32; 3],
    width_vox: i32,
    height_vox: i32,
    base_yaw: f32,
    mat: Mat,
    is_exterior: bool,
    start_open: bool,
) {
    let swing = if (base_yaw - std::f32::consts::PI).abs() < 0.1 { -1.48 } else { 1.48 };
    let angle = if start_open { swing } else { 0.0 };
    let id = state.alloc_id();
    state.doors.push(Door {
        id,
        hinge_pos: v2w(hinge_vox[0], hinge_vox[1], hinge_vox[2]),
        width: width_vox as f32 * VOX_SIZE,
        height: height_vox as f32 * VOX_SIZE,
        base_yaw,
        angle,
        target_angle: angle,
        open: start_open,
        broken: false,
        mat,
        is_exterior,
    });
}

fn cut_window(world: &mut VoxelWorld, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, glass: Mat) {
    world.fill_box(x0, y0, z0, x1, y1, z1, glass);
    world.fill_box(x0, y0 - 1, z0, x1, y0 - 1, z1, Mat::PaintWhite);
    world.fill_box(x0, y1 + 1, z0, x1, y1 + 1, z1, Mat::PaintWhite);
    if (x1 - x0).abs() >= 8 {
        let xm = (x0 + x1) / 2;
        world.fill_box(xm, y0, z0, xm, y1, z1, Mat::PaintWhite);
    }
    if (z1 - z0).abs() >= 8 {
        let zm = (z0 + z1) / 2;
        world.fill_box(x0, y0, zm, x1, y1, zm, Mat::PaintWhite);
    }
}

fn build_exterior_steps_south(world: &mut VoxelWorld, x0: i32, x1: i32, z_wall: i32) {
    // 4 real 0.125m concrete steps rising from 2.00m sidewalk (top y=15) to 2.50m floor (top y=19)!
    world.fill_box(x0, 16, z_wall + 1, x1, 19, z_wall + 8, Mat::Concrete);
    for st in 0..4 {
        world.fill_box(x0, 16, z_wall + 9 + st * 2, x1, 18 - st, z_wall + 10 + st * 2, Mat::Concrete);
    }
}

fn furnish_apartment(
    world: &mut VoxelWorld,
    state: &mut GameState,
    x0: i32,
    fy: i32,
    z0: i32,
    x1: i32,
    z1: i32,
    variant: usize,
    face_west: bool,
    add_light: bool,
) {
    if x1 - x0 < 36 || z1 - z0 < 48 {
        return;
    }
    let cy = fy + 21;
    let wall_mat = match variant % 3 {
        0 => Mat::WallpaperWarm,
        1 => Mat::WallpaperMint,
        _ => Mat::WallpaperBlue,
    };
    let rug_mat = if variant % 2 == 0 { Mat::RugWarm } else { Mat::RugBlue };
    let sofa_mat = match variant % 4 {
        0 => Mat::FabricRed,
        1 => Mat::FabricBlue,
        2 => Mat::FabricGreen,
        _ => Mat::FabricBeige,
    };
    let bed_mat = match variant % 3 {
        0 => Mat::FabricBlue,
        1 => Mat::FabricRed,
        _ => Mat::FabricGreen,
    };

    world.fill_box(x0, fy - 1, z0, x1, fy - 1, z1, Mat::WoodFloor);

    let split_z = (z0 + z1) / 2;
    world.fill_box(x0, fy, split_z, x1, cy, split_z + 1, wall_mat);
    let dx = if face_west { x1 - 14 } else { x0 + 6 };
    world.clear_box(dx, fy, split_z, dx + 8, fy + 16, split_z + 1);

    let (bx0, bx1) = if face_west { (x0, x0 + 22) } else { (x1 - 22, x1) };
    world.fill_box(bx0, fy - 1, z0, bx1, fy - 1, split_z - 1, Mat::TileBath);
    let bwx = if face_west { bx1 } else { bx0 };
    world.fill_box(bwx, fy, z0, bwx + 1, cy, split_z - 1, Mat::TileBath);
    world.clear_box(bwx, fy, split_z - 12, bwx + 1, fy + 16, split_z - 4);
    let tub_x = if face_west { bx0 + 2 } else { bx1 - 14 };
    world.fill_box(tub_x, fy, z0 + 2, tub_x + 12, fy + 4, z0 + 7, Mat::CeramicWhite);

    let (rx0, rx1) = if face_west { (bx1 + 3, x1) } else { (x0, bx0 - 3) };
    if rx1 - rx0 >= 22 {
        let bed_x = (rx0 + rx1) / 2 - 7;
        world.fill_box(bed_x, fy, z0 + 2, bed_x + 14, fy + 3, z0 + 18, Mat::WoodDark);
        world.fill_box(bed_x + 1, fy + 4, z0 + 3, bed_x + 13, fy + 5, z0 + 17, bed_mat);
        world.fill_box(bed_x + 2, fy + 6, z0 + 3, bed_x + 12, fy + 6, z0 + 6, Mat::CeramicWhite);
    }

    let mx = (x0 + x1) / 2;
    let mz = (split_z + 4 + z1 - 4) / 2;
    world.fill_box((mx - 12).max(x0 + 4), fy - 1, (mz - 10).max(split_z + 4), (mx + 12).min(x1 - 4), fy - 1, (mz + 10).min(z1 - 4), rug_mat);
    world.fill_box(mx - 10, fy, mz - 4, mx + 10, fy + 3, mz + 2, sofa_mat);
    world.fill_box(mx - 10, fy + 4, mz - 4, mx + 10, fy + 7, mz - 2, sofa_mat);
    world.fill_box(mx - 10, fy + 4, mz - 2, mx - 8, fy + 5, mz + 2, sofa_mat);
    world.fill_box(mx + 8, fy + 4, mz - 2, mx + 10, fy + 5, mz + 2, sofa_mat);
    world.fill_box(mx - 6, fy, mz + 8, mx + 6, fy + 2, mz + 12, Mat::WoodOak);
    let tv_z = z1 - 3;
    if tv_z > mz + 14 {
        world.fill_box(mx - 9, fy, tv_z - 2, mx + 9, fy + 3, tv_z + 1, Mat::WoodDark);
        world.fill_box(mx - 7, fy + 5, tv_z - 1, mx + 7, fy + 11, tv_z - 1, Mat::MetalDark);
        world.fill_box(mx - 6, fy + 6, tv_z - 2, mx + 6, fy + 10, tv_z - 2, Mat::TvGlow);
    }

    world.fill_box(mx - 1, cy - 1, mz + 2, mx + 1, cy, mz + 4, Mat::MetalDark);
    world.fill_box(mx - 1, cy - 3, mz + 2, mx + 1, cy - 2, mz + 4, Mat::LampWarm);
    if add_light {
        state.static_lights.push(StaticLight {
            pos: v2w(mx, cy - 5, mz + 3),
            color: match variant % 3 {
                0 => Vec3::new(1.0, 0.72, 0.36),
                1 => Vec3::new(1.0, 0.80, 0.50),
                _ => Vec3::new(1.0, 0.65, 0.32),
            },
            intensity: 7.2, // H14: balanced warm cozy bulb instead of blown-out whitewash!
            radius: 11.5,
            dir: Vec3::ZERO,
            cone_cos: -1.0,
            cast_shadow: false,
        });
    }
}

fn build_apartment_block(world: &mut VoxelWorld, state: &mut GameState, spec: BldgSpec) {
    let bx0 = spec.ox_m * M;
    let bx1 = (spec.ox_m + spec.w_m) * M;
    let bz0 = spec.oz_m * M;
    let bz1 = (spec.oz_m + spec.d_m) * M;

    world.fill_box(bx0, 15, bz0, bx1, 19, bz1, Mat::Concrete);

    let core_w = 42;
    let mut cores = Vec::new();
    if spec.entrances == 1 {
        let sx0 = (bx0 + bx1) / 2 - core_w / 2;
        cores.push((sx0, sx0 + core_w));
    } else {
        let third = (bx1 - bx0) / 3;
        let c1 = bx0 + third - core_w / 2;
        let c2 = bx0 + third * 2 - core_w / 2;
        cores.push((c1, c1 + core_w));
        cores.push((c2, c2 + core_w));
    }

    for f in 0..spec.floors {
        let fy = 20 + f * FLOOR_H;
        let cy = fy + FLOOR_H - 1;
        let wall = if f == 0 { spec.wall_lower } else { spec.wall_upper };

        world.fill_box(bx0, fy - 2, bz0, bx1, fy - 1, bz1, Mat::Concrete);
        world.fill_box(bx0, cy - 1, bz0, bx1, cy, bz1, Mat::Concrete);

        world.fill_box(bx0, fy, bz0, bx1, cy - 2, bz0 + 1, wall);
        world.fill_box(bx0, fy, bz1 - 1, bx1, cy - 2, bz1, wall);
        world.fill_box(bx0, fy, bz0, bx0 + 1, cy - 2, bz1, wall);
        world.fill_box(bx1 - 1, fy, bz0, bx1, cy - 2, bz1, wall);

        world.fill_box(bx0, cy - 1, bz0, bx1, cy, bz0, spec.trim);
        world.fill_box(bx0, cy - 1, bz1, bx1, cy, bz1, spec.trim);
        world.fill_box(bx0, cy - 1, bz0, bx0, cy, bz1, spec.trim);
        world.fill_box(bx1, cy - 1, bz0, bx1, cy, bz1, spec.trim);

        for (ci, &(sx0, sx1)) in cores.iter().enumerate() {
            let smx = (sx0 + sx1) / 2;
            let stair_z_start = bz1 - 18;
            let mid_z_end = stair_z_start - 24;

            world.fill_box(sx0, fy, bz0 + 2, sx0 + 1, cy - 2, bz1 - 2, Mat::PlasterCream);
            world.fill_box(sx1 - 1, fy, bz0 + 2, sx1, cy - 2, bz1 - 2, Mat::PlasterCream);
            world.clear_box(sx0 + 2, fy, bz0 + 2, sx1 - 2, cy - 2, bz1 - 2);

            // H3 fix: tiled landing starts right at stair_z_start (zero gap at top of East stair flight!)
            world.fill_box(sx0 + 2, fy - 1, stair_z_start, sx1 - 2, fy - 1, bz1 - 2, Mat::TileLobby);

            if f < spec.floors - 1 {
                // Clear slab opening only strictly north of stair_z_start
                world.clear_box(sx0 + 2, cy - 1, bz0 + 2, sx1 - 2, cy, stair_z_start - 1);

                // West flight climbing North (12 steps, solid concrete soffit down to fy!)
                for s in 0..12 {
                    let z_a = stair_z_start - s * 2;
                    let z_b = z_a - 1;
                    let y_top = fy + s;
                    world.fill_box(sx0 + 2, fy, z_b, sx0 + 17, y_top, z_a, Mat::Concrete);
                }
                for s in 0..12 {
                    let z_a = stair_z_start - s * 2;
                    let y_r = fy + s + 7;
                    world.fill_box(sx0 + 17, y_r, z_a - 1, sx0 + 17, y_r, z_a, Mat::MetalDark);
                    if s % 3 == 0 {
                        world.fill_box(sx0 + 17, fy + s, z_a, sx0 + 17, y_r, z_a, Mat::MetalDark);
                    }
                }

                // H3 fix: Mid-landing extends cleanly through `mid_z_end` meeting BOTH West & East flights!
                world.fill_box(sx0 + 2, fy + 9, bz0 + 2, sx1 - 2, fy + 11, mid_z_end, Mat::TileLobby);
                // Solid concrete central support pier under mid-landing lip (no floating slabs!)
                world.fill_box(sx0 + 18, fy, mid_z_end, sx0 + 23, fy + 11, mid_z_end + 1, Mat::Concrete);
                world.fill_box(sx0 + 18, fy + 12, mid_z_end, sx0 + 23, fy + 12, mid_z_end, Mat::Concrete);
                world.fill_box(sx0 + 18, fy + 19, mid_z_end, sx0 + 23, fy + 19, mid_z_end, Mat::MetalDark);
                world.fill_box(sx0 + 18, fy + 13, mid_z_end, sx0 + 18, fy + 18, mid_z_end, Mat::MetalDark);
                world.fill_box(sx0 + 23, fy + 13, mid_z_end, sx0 + 23, fy + 18, mid_z_end, Mat::MetalDark);

                // H3 fix: East flight climbing South (12 steps, solid concrete under-carriage stringer + flush top!)
                for s in 0..12 {
                    let z_a = mid_z_end + s * 2;
                    let z_b = z_a + 1;
                    let y_top = fy + 12 + s;
                    let y_bot = (fy + 9 + s).max(fy);
                    world.fill_box(sx0 + 24, y_bot, z_a, sx1 - 2, y_top, z_b, Mat::Concrete);
                    // Side structural steel/concrete stringer tying straight into support wall & landing
                    world.fill_box(sx0 + 24, (fy + 10).min(y_bot), z_a, sx0 + 25, y_bot, z_b, Mat::Concrete);
                }
                for s in 0..12 {
                    let z_a = mid_z_end + s * 2;
                    let y_r = fy + 12 + s + 7;
                    world.fill_box(sx0 + 24, y_r, z_a, sx0 + 24, y_r, z_a + 1, Mat::MetalDark);
                    if s % 3 == 0 {
                        world.fill_box(sx0 + 24, fy + 12 + s, z_a, sx0 + 24, y_r, z_a, Mat::MetalDark);
                    }
                }
                // Extra support column beneath top of East flight meeting floor slab
                world.fill_box(sx0 + 24, fy, stair_z_start - 1, sx0 + 25, fy + 22, stair_z_start - 1, Mat::Concrete);
            }

            cut_window(world, smx - 8, fy + 13, bz0, smx + 8, fy + 21, bz0 + 1, Mat::GlassWindow);

            world.fill_box(smx - 2, cy - 2, bz1 - 10, smx + 2, cy - 2, bz1 - 6, Mat::LampWarm);
            if f <= 2 {
                state.static_lights.push(StaticLight {
                    pos: v2w(smx, cy - 4, bz1 - 8),
                    color: Vec3::new(1.0, 0.76, 0.42),
                    intensity: 6.5,
                    radius: 10.5,
                    dir: Vec3::ZERO,
                    cone_cos: -1.0,
                    cast_shadow: false,
                });
            }

            // Elevator doors recessed cleanly inside high-rise lobby front corner (non-blocking!)
            if spec.floors >= 9 && f < spec.floors {
                world.fill_box(sx1 - 11, fy, bz1 - 2, sx1 - 3, fy + 16, bz1 - 2, Mat::MetalLight);
                world.fill_box(sx1 - 7, fy, bz1 - 2, sx1 - 7, fy + 16, bz1 - 2, Mat::MetalDark);
                world.set_gen(sx1 - 7, fy + 17, bz1 - 2, Mat::NeonAmber);
            }

            if f == 0 {
                world.clear_box(smx - 7, fy, bz1 - 1, smx + 6, fy + 17, bz1);
                place_door_entity(state, [smx - 7, fy, bz1], 14, 18, 0.0, Mat::MetalDark, true, ci == 0);
                world.fill_box(smx - 7, fy + 18, bz1 - 1, smx + 6, fy + 20, bz1 - 1, Mat::GlassShop);
                // Moved blue mailboxes to South vestibule wall so West apartment door is 100% unobstructed!
                world.fill_box(sx0 + 3, fy + 7, bz1 - 2, sx0 + 11, fy + 14, bz1 - 2, Mat::MailboxBlue);
                world.fill_box(sx0 + 4, fy + 10, bz1 - 3, sx0 + 10, fy + 10, bz1 - 3, Mat::MetalLight);
                // Exterior porch + 4 crisp 0.125m steps
                build_exterior_steps_south(world, sx0, sx1, bz1);
                world.fill_box(sx0 - 1, cy - 1, bz1 + 1, sx1 + 1, cy, bz1 + 12, Mat::MetalDark);
                world.fill_box(sx0, cy + 1, bz1 + 1, sx1, cy + 1, bz1 + 11, Mat::RoofSnow);
                world.fill_box(smx - 4, cy + 2, bz1 + 11, smx + 4, cy + 4, bz1 + 11, Mat::MetalDark);
                world.fill_box(smx - 3, cy + 3, bz1 + 12, smx + 3, cy + 3, bz1 + 12, spec.plaque);
                world.fill_box(smx - 2, cy - 2, bz1 + 5, smx + 2, cy - 2, bz1 + 8, Mat::LampWarm);
                state.static_lights.push(StaticLight {
                    pos: v2w(smx, cy - 5, bz1 + 7),
                    color: Vec3::new(1.0, 0.72, 0.36),
                    intensity: 8.8,
                    radius: 13.5,
                    dir: Vec3::ZERO,
                    cone_cos: -1.0,
                    cast_shadow: false,
                });
                world.fill_box(smx + 8, fy + 9, bz1 + 1, smx + 9, fy + 11, bz1 + 1, Mat::MetalDark);
                world.set_gen(smx + 8, fy + 10, bz1 + 2, Mat::NeonCyan);
                // Hanging icicles along canopy edge!
                spawn_icicles_row(state, sx0 + 1, sx1 - 1, cy - 1, bz1 + 12, 7, (bx0 + ci as i32 * 31) as u64);
            } else {
                cut_window(world, smx - 7, fy + 6, bz1 - 1, smx + 7, fy + 18, bz1, Mat::GlassWindow);
            }

            // Apartment doors opening INTO the apartments (NOT into the stairwell!)
            let dz0 = bz1 - 12;
            let dz1 = bz1 - 5;
            world.clear_box(sx0, fy, dz0, sx0 + 1, fy + 16, dz1);
            world.fill_box(sx0, fy + 17, dz0 - 1, sx0 + 1, fy + 17, dz1 + 1, Mat::WoodDark);
            // West door hinged at dz0, base_yaw=+FRAC_PI_2 -> +1.48 swings toward -X (INTO West apartment!)
            place_door_entity(state, [sx0, fy, dz0], 8, 17, std::f32::consts::FRAC_PI_2, Mat::DoorWood, false, f == 0 && ci == 0);
            world.clear_box(sx1 - 1, fy, dz0, sx1, fy + 16, dz1);
            world.fill_box(sx1 - 1, fy + 17, dz0 - 1, sx1, fy + 17, dz1 + 1, Mat::WoodDark);
            // East door hinged at dz1, base_yaw=-FRAC_PI_2 -> +1.48 swings toward +X (INTO East apartment!)
            place_door_entity(state, [sx1, fy, dz1], 8, 17, -std::f32::consts::FRAC_PI_2, Mat::DoorWood, false, false);
        }

        let mut ranges: Vec<(i32, i32, bool)> = Vec::new();
        let mut cursor = bx0 + 2;
        for (ci, &(sx0, sx1)) in cores.iter().enumerate() {
            ranges.push((cursor, sx0 - 1, ci % 2 == 0));
            cursor = sx1 + 1;
        }
        ranges.push((cursor, bx1 - 2, false));

        for (ri, &(ax0, ax1, fw)) in ranges.iter().enumerate() {
            if spec.furnish_all || f <= 2 {
                let add_l = spec.furnish_all && f <= 1 && ri == 0;
                furnish_apartment(world, state, ax0, fy, bz0 + 2, ax1, bz1 - 2, (spec.ox_m as usize) + f as usize * 3 + ri, fw, add_l);
            } else {
                world.fill_box(ax0, fy - 1, bz0 + 2, ax1, fy - 1, bz1 - 2, Mat::WoodFloor);
                let sz = (bz0 + bz1) / 2;
                world.fill_box(ax0, fy, sz, ax1, cy - 2, sz + 1, Mat::WallpaperWarm);
                let dx = (ax0 + ax1) / 2 - 4;
                world.clear_box(dx, fy, sz, dx + 8, fy + 16, sz + 1);
                world.fill_box((ax0 + ax1) / 2 - 1, cy - 2, (sz + bz1) / 2 - 1, (ax0 + ax1) / 2 + 1, cy - 2, (sz + bz1) / 2 + 1, Mat::LampWarm);
            }

            let span = ax1 - ax0;
            if span >= 30 {
                let w1 = ax0 + 8;
                let w2 = w1 + 16;
                cut_window(world, w1, fy + 7, bz1 - 1, w2, fy + 18, bz1, Mat::GlassWindow);
                cut_window(world, w1, fy + 7, bz0, w2, fy + 18, bz0 + 1, Mat::GlassWindow);
                if span >= 64 {
                    let w3 = ax1 - 24;
                    let w4 = ax1 - 8;
                    cut_window(world, w3, fy + 7, bz1 - 1, w4, fy + 18, bz1, Mat::GlassWindow);
                    cut_window(world, w3, fy + 7, bz0, w4, fy + 18, bz0 + 1, Mat::GlassWindow);
                }
                if spec.balconies && f >= 1 && (ri == 0 || ri == ranges.len() - 1) {
                    let bx_a = ax0 + 6;
                    let bx_b = (ax0 + 28).min(ax1 - 6);
                    world.fill_box(bx_a, fy - 1, bz1 + 1, bx_b, fy, bz1 + 9, Mat::Concrete);
                    world.fill_box(bx_a, fy + 1, bz1 + 8, bx_b, fy + 8, bz1 + 9, spec.trim);
                    world.fill_box(bx_a, fy + 1, bz1 + 1, bx_a + 1, fy + 8, bz1 + 9, spec.trim);
                    world.fill_box(bx_b - 1, fy + 1, bz1 + 1, bx_b, fy + 8, bz1 + 9, spec.trim);
                    world.fill_box(bx_a + 2, fy + 1, bz1 + 1, bx_b - 2, fy + 1, bz1 + 7, Mat::Snow);
                    // Medium #10 fix: cut real glazed balcony door onto every balcony!
                    let bdx = (bx_a + bx_b) / 2 - 3;
                    world.clear_box(bdx, fy + 1, bz1 - 1, bdx + 6, fy + 16, bz1);
                    world.fill_box(bdx, fy + 1, bz1 - 1, bdx + 6, fy + 16, bz1 - 1, Mat::GlassWindow);
                    world.fill_box(bdx - 1, fy + 17, bz1 - 1, bdx + 7, fy + 17, bz1, Mat::PaintWhite);
                }
            }
        }

        cut_window(world, bx0, fy + 7, bz0 + 22, bx0 + 1, fy + 18, bz0 + 38, Mat::GlassWindow);
        cut_window(world, bx0, fy + 7, bz1 - 38, bx0 + 1, fy + 18, bz1 - 22, Mat::GlassWindow);
        cut_window(world, bx1 - 1, fy + 7, bz0 + 22, bx1, fy + 18, bz0 + 38, Mat::GlassWindow);
        cut_window(world, bx1 - 1, fy + 7, bz1 - 38, bx1, fy + 18, bz1 - 22, Mat::GlassWindow);
    }

    let top_y = 20 + spec.floors * FLOOR_H;
    if spec.pitched_roof {
        for step in 0..=10 {
            let z_a = bz0 - 2 + step * 6;
            let z_b = bz1 + 2 - step * 6;
            if z_a > z_b {
                break;
            }
            let y = top_y + step * 2;
            world.fill_box(bx0 - 2, y, z_a, bx1 + 2, y + 1, z_b, Mat::RoofSlate);
            world.fill_box(bx0 - 2, y + 2, z_a, bx1 + 2, y + 2, (z_a + 4).min(z_b), Mat::RoofSnow);
            world.fill_box(bx0 - 2, y + 2, (z_b - 4).max(z_a), bx1 + 2, y + 2, z_b, Mat::RoofSnow);
            // Medium #10 fix: solid gable triangle walls sealing both ends!
            world.fill_box(bx0, y, z_a + 2, bx0 + 1, y + 1, (z_b - 2).max(z_a + 2), spec.wall_upper);
            world.fill_box(bx1 - 1, y, z_a + 2, bx1, y + 1, (z_b - 2).max(z_a + 2), spec.wall_upper);
        }
    } else {
        world.fill_box(bx0 - 2, top_y, bz0 - 2, bx1 + 2, top_y + 1, bz1 + 2, Mat::RoofSlate);
        world.fill_box(bx0, top_y + 2, bz0, bx1, top_y + 3, bz1, Mat::RoofSnow);
        world.fill_box(bx0 - 2, top_y + 2, bz0 - 2, bx1 + 2, top_y + 6, bz0, spec.trim);
        world.fill_box(bx0 - 2, top_y + 2, bz1, bx1 + 2, top_y + 6, bz1 + 2, spec.trim);
        world.fill_box(bx0 - 2, top_y + 2, bz0 - 2, bx0, top_y + 6, bz1 + 2, spec.trim);
        world.fill_box(bx1, top_y + 2, bz0 - 2, bx1 + 2, top_y + 6, bz1 + 2, spec.trim);
        for &(sx0, sx1) in &cores {
            let smx = (sx0 + sx1) / 2;
            world.fill_box(smx - 10, top_y + 2, bz0 + 18, smx + 10, top_y + 16, bz0 + 38, spec.wall_upper);
            world.fill_box(smx - 10, top_y + 17, bz0 + 18, smx + 10, top_y + 18, bz0 + 38, Mat::RoofSnow);
            if spec.floors >= 9 {
                world.fill_box(smx - 1, top_y + 19, bz0 + 27, smx + 1, top_y + 21, bz0 + 29, Mat::TaillightGlow);
            }
        }
    }
}

fn build_supermarket(world: &mut VoxelWorld, state: &mut GameState, ox: i32, oz: i32) {
    let x0 = ox;
    let x1 = ox + 26 * M;
    let z0 = oz;
    let z1 = oz + 18 * M;
    let fy = 20;
    let cy = 48;

    world.fill_box(x0, 15, z0, x1, 19, z1, Mat::Concrete);
    world.fill_box(x0, fy - 1, z0, x1, fy - 1, z1, Mat::TileShop);
    world.fill_box(x0, cy, z0, x1, cy + 1, z1, Mat::RoofSlate);
    world.fill_box(x0 + 2, cy + 2, z0 + 2, x1 - 2, cy + 3, z1 - 2, Mat::RoofSnow);

    world.fill_box(x0, fy, z0, x1, cy - 1, z0 + 1, Mat::PlasterGreen);
    world.fill_box(x0, fy, z1 - 1, x1, cy - 1, z1, Mat::PlasterGreen);
    world.fill_box(x0, fy, z0, x0 + 1, cy - 1, z1, Mat::PlasterGreen);
    world.fill_box(x1 - 1, fy, z0, x1, cy - 1, z1, Mat::PlasterGreen);

    let mx = (x0 + x1) / 2;
    cut_window(world, x0 + 16, fy + 6, z1 - 1, mx - 18, fy + 22, z1, Mat::GlassShop);
    cut_window(world, mx + 18, fy + 6, z1 - 1, x1 - 16, fy + 22, z1, Mat::GlassShop);
    world.clear_box(mx - 10, fy, z1 - 1, mx + 9, fy + 19, z1);
    place_door_entity(state, [mx - 10, fy, z1], 10, 19, 0.0, Mat::MetalDark, true, true);
    place_door_entity(state, [mx + 10, fy, z1], 10, 19, std::f32::consts::PI, Mat::MetalDark, true, false);
    // H1 fix: 4 real 0.125m steps up to supermarket entrance!
    build_exterior_steps_south(world, mx - 18, mx + 18, z1);

    world.fill_box(x0 - 4, cy - 6, z1 + 1, x1 + 4, cy, z1 + 6, Mat::MetalDark);
    world.fill_box(x0 + 14, cy - 4, z1 + 7, mx - 16, cy - 2, z1 + 7, Mat::NeonCyan);
    world.fill_box(mx - 14, cy - 4, z1 + 7, mx + 14, cy - 2, z1 + 7, Mat::NeonAmber);
    world.fill_box(mx + 16, cy - 4, z1 + 7, x1 - 14, cy - 2, z1 + 7, Mat::NeonCyan);
    spawn_icicles_row(state, x0, x1, cy - 6, z1 + 6, 11, 777);
    state.static_lights.push(StaticLight {
        pos: v2w(mx, cy - 6, z1 + 12),
        color: Vec3::new(0.55, 0.90, 1.0),
        intensity: 11.0,
        radius: 19.0,
        dir: Vec3::ZERO,
        cone_cos: -1.0,
        cast_shadow: false,
    });
    world.fill_box(mx - 24, fy, z0 + 52, mx - 4, fy + 7, z0 + 60, Mat::WoodOak);
    let smats = [Mat::ShopShelfA, Mat::ShopShelfB, Mat::ShopShelfC];
    for i in 0..4 {
        let rx = x0 + 24 + i * 40;
        world.fill_box(rx, fy, z0 + 20, rx + 8, fy + 14, z0 + 44, smats[i as usize % 3]);
    }
    world.fill_box(mx - 12, cy - 2, z0 + 60, mx + 12, cy - 2, z0 + 64, Mat::LampCool);
}

fn build_cafe(world: &mut VoxelWorld, state: &mut GameState, ox: i32, oz: i32) {
    let x0 = ox;
    let x1 = ox + 22 * M;
    let z0 = oz;
    let z1 = oz + 16 * M;
    let fy = 20;
    let cy = 48;

    world.fill_box(x0, 15, z0, x1, 19, z1, Mat::Concrete);
    world.fill_box(x0, fy - 1, z0, x1, fy - 1, z1, Mat::WoodFloor);
    world.fill_box(x0, cy, z0, x1, cy + 1, z1, Mat::RoofSlate);
    world.fill_box(x0 + 2, cy + 2, z0 + 2, x1 - 2, cy + 3, z1 - 2, Mat::RoofSnow);
    world.fill_box(x0, fy, z0, x1, cy - 1, z0 + 1, Mat::BrickDark);
    world.fill_box(x0, fy, z1 - 1, x1, cy - 1, z1, Mat::BrickDark);
    world.fill_box(x0, fy, z0, x0 + 1, cy - 1, z1, Mat::BrickDark);
    world.fill_box(x1 - 1, fy, z0, x1, cy - 1, z1, Mat::BrickDark);

    let mx = (x0 + x1) / 2;
    cut_window(world, x0 + 14, fy + 6, z1 - 1, mx - 14, fy + 22, z1, Mat::GlassShop);
    cut_window(world, mx + 14, fy + 6, z1 - 1, x1 - 14, fy + 22, z1, Mat::GlassShop);
    cut_window(world, x0, fy + 6, z0 + 24, x0 + 1, fy + 22, z1 - 24, Mat::GlassShop);
    world.clear_box(mx - 7, fy, z1 - 1, mx + 6, fy + 18, z1);
    place_door_entity(state, [mx - 7, fy, z1], 14, 18, 0.0, Mat::DoorWood, true, false);
    // H1 fix: 4 real 0.125m steps up to Café 24!
    build_exterior_steps_south(world, mx - 14, mx + 14, z1);

    world.fill_box(x0 + 16, cy - 3, z1 + 2, x1 - 16, cy - 1, z1 + 3, Mat::NeonAmber);
    spawn_icicles_row(state, x0 + 8, x1 - 8, cy - 1, z1 + 1, 10, 912);
    state.static_lights.push(StaticLight {
        pos: v2w(mx, cy - 5, z1 + 10),
        color: Vec3::new(1.0, 0.68, 0.30),
        intensity: 11.0,
        radius: 19.0,
        dir: Vec3::ZERO,
        cone_cos: -1.0,
        cast_shadow: false,
    });
    // Interior bar counter + tables & chairs + warm bulb
    world.fill_box(x0 + 24, fy, z0 + 18, x1 - 24, fy + 7, z0 + 26, Mat::WoodOak);
    for &tx in &[x0 + 28, mx, x1 - 36] {
        world.fill_box(tx, fy, z1 - 38, tx + 10, fy + 5, z1 - 28, Mat::WoodOak);
        world.fill_box(tx + 3, fy, z1 - 44, tx + 7, fy + 3, z1 - 40, Mat::FabricRed);
    }
    world.fill_box(mx - 8, cy - 2, z0 + 50, mx + 8, cy - 2, z0 + 54, Mat::LampWarm);
}

fn build_garages_row(world: &mut VoxelWorld, state: &mut GameState, ox: i32, oz: i32, count: i32) {
    let bw = 44;
    let d = 64;
    for i in 0..count {
        let gx0 = ox + i * bw;
        let gx1 = gx0 + bw;
        let gz0 = oz;
        let gz1 = oz + d;
        world.fill_box(gx0, 15, gz0, gx1, 16, gz1, Mat::Concrete);
        world.fill_box(gx0, 17, gz0, gx1, 36, gz0 + 1, Mat::Concrete);
        world.fill_box(gx0, 17, gz0, gx0 + 1, 36, gz1, Mat::Concrete);
        world.fill_box(gx1 - 1, 17, gz0, gx1, 36, gz1, Mat::Concrete);
        world.fill_box(gx0, 37, gz0, gx1, 38, gz1, Mat::MetalDark);
        world.fill_box(gx0 + 1, 39, gz0 + 1, gx1 - 1, 40, gz1 - 1, Mat::RoofSnow);
        // Medium #10 fix: real openable double garage doors!
        let gmat = if i % 2 == 1 { Mat::MetalGreen } else { Mat::MetalRust };
        let half_w = (gx1 - gx0 - 6) / 2;
        place_door_entity(state, [gx0 + 3, 17, gz1], half_w, 17, 0.0, gmat, true, i == 0 || i == 2);
        place_door_entity(state, [gx1 - 3, 17, gz1], half_w, 17, std::f32::consts::PI, gmat, true, i == 2);
        if i % 2 == 0 {
            world.fill_box(gx0 + 8, 17, gz0 + 8, gx1 - 8, 22, gz0 + 16, Mat::WoodOak);
        }
    }
}

fn build_bus_stop(world: &mut VoxelWorld, state: &mut GameState, ox: i32, oz: i32) {
    world.fill_box(ox, 16, oz + 16, ox + 36, 32, oz + 17, Mat::GlassShop);
    world.fill_box(ox, 16, oz, ox + 2, 32, oz + 17, Mat::MetalDark);
    world.fill_box(ox + 34, 16, oz, ox + 36, 32, oz + 17, Mat::MetalDark);
    world.fill_box(ox - 2, 33, oz - 2, ox + 38, 34, oz + 19, Mat::MetalDark);
    world.fill_box(ox, 35, oz, ox + 36, 36, oz + 17, Mat::Snow);
    world.fill_box(ox + 8, 16, oz + 12, ox + 28, 19, oz + 14, Mat::WoodOak);
    world.fill_box(ox + 10, 31, oz + 4, ox + 26, 32, oz + 8, Mat::LampWarm);
    spawn_icicles_row(state, ox, ox + 36, 33, oz - 2, 9, (ox + oz) as u64);
    state.static_lights.push(StaticLight {
        pos: v2w(ox + 18, 28, oz + 6),
        color: Vec3::new(1.0, 0.78, 0.44),
        intensity: 8.2,
        radius: 13.0,
        dir: Vec3::ZERO,
        cone_cos: -1.0,
        cast_shadow: false,
    });
}

fn build_playground(world: &mut VoxelWorld, ox: i32, oz: i32) {
    // Fixed clippy::erasing_op (`ox * 0 + oz + 12` -> `oz + 12`)
    world.fill_box(ox, 16, oz, ox + 12, 28, oz + 12, Mat::WoodOak);
    world.fill_box(ox, 29, oz, ox + 12, 30, oz + 12, Mat::PaintRed);
    world.fill_box(ox + 13, 25, oz + 4, ox + 22, 26, oz + 8, Mat::PaintYellow);
    world.fill_box(ox + 23, 20, oz + 4, ox + 30, 21, oz + 8, Mat::PaintYellow);
    world.fill_box(ox + 31, 16, oz + 4, ox + 38, 17, oz + 8, Mat::PaintYellow);
    // Swing frame + real vertical steel chains + wooden seats!
    world.fill_box(ox + 56, 16, oz, ox + 58, 32, oz + 2, Mat::MetalDark);
    world.fill_box(ox + 86, 16, oz, ox + 88, 32, oz + 2, Mat::MetalDark);
    world.fill_box(ox + 56, 32, oz, ox + 88, 34, oz + 2, Mat::PaintOrange);
    for &sx in &[ox + 64, ox + 76] {
        world.fill_box(sx, 20, oz + 1, sx, 31, oz + 1, Mat::CarChrome);
        world.fill_box(sx + 6, 20, oz + 1, sx + 6, 31, oz + 1, Mat::CarChrome);
        world.fill_box(sx - 1, 19, oz, sx + 7, 20, oz + 2, Mat::WoodOak);
    }
}

fn build_central_park(world: &mut VoxelWorld, state: &mut GameState, ox: i32, oz: i32, rng: &mut Rng) {
    let w = 48 * M;
    let d = 56 * M;
    world.fill_box(ox + w / 2 - 14, 15, oz, ox + w / 2 + 14, 15, oz + d, Mat::Sidewalk);
    world.fill_box(ox, 15, oz + d / 2 - 14, ox + w, 15, oz + d / 2 + 14, Mat::Sidewalk);

    // Big frozen oval skating pond with cold dark water underneath (smashable ice!)
    let cx = ox + w / 2;
    let cz = oz + d / 2;
    for dz in (-12 * M)..=(12 * M) {
        for dx in (-14 * M)..=(14 * M) {
            if ((dx as f32 / (14.0 * M as f32)).powi(2) + (dz as f32 / (12.0 * M as f32)).powi(2)) <= 1.0 {
                world.set_gen(cx + dx, 14, cz + dz, Mat::WaterDeep);
                world.set_gen(cx + dx, 15, cz + dz, Mat::Ice);
            }
        }
    }

    // Decorated New Year spruce
    let tx = ox + 10 * M;
    let tz = oz + 12 * M;
    build_pine(world, tx, 16, tz, 9, rng);
    world.fill_box(tx - 12, 34, tz + 10, tx - 10, 36, tz + 12, Mat::NeonAmber);
    world.fill_box(tx + 10, 42, tz + 8, tx + 12, 44, tz + 10, Mat::NeonCyan);

    // Cozy Gazebo + festive string lights!
    let gx = ox + 32 * M;
    let gz = oz + 38 * M;
    world.fill_box(gx, 16, gz, gx + 42, 18, gz + 42, Mat::WoodOak);
    for (px, pz) in [(gx, gz), (gx + 40, gz), (gx, gz + 40), (gx + 40, gz + 40)] {
        world.fill_box(px, 19, pz, px + 2, 42, pz + 2, Mat::WoodDark);
    }
    world.fill_box(gx - 4, 43, gz - 4, gx + 46, 44, gz + 46, Mat::RoofSlate);
    world.fill_box(gx, 45, gz, gx + 42, 47, gz + 42, Mat::RoofSnow);
    world.fill_box(gx + 19, 39, gz + 19, gx + 23, 41, gz + 23, Mat::LampWarm);
    state.static_lights.push(StaticLight {
        pos: v2w(gx + 21, 36, gz + 21),
        color: Vec3::new(1.0, 0.72, 0.36),
        intensity: 10.5,
        radius: 17.0,
        dir: Vec3::ZERO,
        cone_cos: -1.0,
        cast_shadow: false,
    });
    // Festive garlands between park lanterns around pond!
    let l1 = [cx - 18 * M, 55, cz - 14 * M];
    let l2 = [cx + 18 * M, 55, cz - 14 * M];
    let l3 = [cx + 18 * M, 55, cz + 14 * M];
    let l4 = [cx - 18 * M, 55, cz + 14 * M];
    for (a, b) in [(l1, l2), (l2, l3), (l3, l4), (l4, l1)] {
        draw_sag_wire(world, a, b, 5, Mat::Coal);
        for s in 1..6 {
            let t = s as f32 / 6.0;
            let fx = a[0] + ((b[0] - a[0]) as f32 * t).round() as i32;
            let fz = a[2] + ((b[2] - a[2]) as f32 * t).round() as i32;
            let fy = 55 - (4.0 * t * (1.0 - t) * 5.0).round() as i32 - 1;
            world.set_gen(fx, fy, fz, if s % 2 == 0 { Mat::NeonAmber } else { Mat::NeonCyan });
        }
    }

    // Snowman
    let sx = ox + 36 * M;
    let sz = oz + 12 * M;
    world.fill_box(sx - 5, 16, sz - 5, sx + 5, 24, sz + 5, Mat::Snow);
    world.fill_box(sx - 4, 25, sz - 4, sx + 4, 30, sz + 4, Mat::Snow);
    world.fill_box(sx - 3, 31, sz - 3, sx + 3, 35, sz + 3, Mat::Snow);
    world.fill_box(sx - 1, 32, sz - 6, sx + 1, 33, sz - 4, Mat::SnowmanCarrot);
    world.fill_box(sx - 3, 36, sz - 3, sx + 3, 39, sz + 3, Mat::MetalDark);

    for &(lx, lz) in &[
        (cx - 18 * M, cz - 14 * M),
        (cx + 18 * M, cz - 14 * M),
        (cx - 18 * M, cz + 14 * M),
        (cx + 18 * M, cz + 14 * M),
    ] {
        build_streetlamp(world, state, lx, 16, lz, 0);
    }
    build_bench_and_bin(world, cx - 8 * M, 16, cz - 15 * M);
    build_bench_and_bin(world, cx + 8 * M, 16, cz + 15 * M);
}

fn build_cottage(world: &mut VoxelWorld, state: &mut GameState, ox: i32, oz: i32) {
    let x0 = ox;
    let x1 = ox + 20 * M;
    let z0 = oz;
    let z1 = oz + 14 * M;
    world.fill_box(x0, 15, z0, x1, 19, z1, Mat::Concrete);
    for f in 0..2 {
        let fy = 20 + f * FLOOR_H;
        let cy = fy + FLOOR_H - 1;
        let wall = if f == 0 { Mat::BrickWarm } else { Mat::PlasterCream };
        world.fill_box(x0, fy - 1, z0, x1, fy - 1, z1, Mat::WoodFloor);
        world.fill_box(x0, cy - 1, z0, x1, cy, z1, Mat::Concrete);
        world.fill_box(x0, fy, z0, x1, cy - 2, z0 + 1, wall);
        world.fill_box(x0, fy, z1 - 1, x1, cy - 2, z1, wall);
        world.fill_box(x0, fy, z0, x0 + 1, cy - 2, z1, wall);
        world.fill_box(x1 - 1, fy, z0, x1, cy - 2, z1, wall);
        let mx = (x0 + x1) / 2;
        if f == 0 {
            // H1 + Medium #10 fix: door faces SOUTH toward the open street yard with 4 real steps!
            world.clear_box(mx - 4, fy, z1 - 1, mx + 4, fy + 16, z1);
            place_door_entity(state, [mx - 4, fy, z1], 9, 17, 0.0, Mat::DoorWood, true, false);
            build_exterior_steps_south(world, mx - 10, mx + 10, z1);
            // Interior cozy living room furniture + ceiling warm lamp
            world.fill_box(x0 + 18, fy - 1, z0 + 24, x0 + 62, fy - 1, z1 - 24, Mat::RugWarm);
            world.fill_box(x0 + 24, fy, z0 + 28, x0 + 48, fy + 5, z0 + 36, Mat::FabricRed);
            world.fill_box(x0 + 28, fy, z0 + 42, x0 + 44, fy + 3, z0 + 48, Mat::WoodOak);
            world.fill_box(mx - 1, cy - 3, (z0 + z1) / 2, mx + 1, cy - 2, (z0 + z1) / 2 + 2, Mat::LampWarm);
            state.static_lights.push(StaticLight {
                pos: v2w(mx, cy - 5, (z0 + z1) / 2 + 1),
                color: Vec3::new(1.0, 0.72, 0.36),
                intensity: 6.8,
                radius: 11.0,
                dir: Vec3::ZERO,
                cone_cos: -1.0,
                cast_shadow: false,
            });
            // Real wooden staircase rising to Floor 2 along East wall!
            world.clear_box(x1 - 22, cy - 1, z0 + 20, x1 - 4, cy, z0 + 68);
            for s in 0..24 {
                let sy = fy + s;
                let sz = z0 + 66 - s * 2;
                world.fill_box(x1 - 20, fy.max(sy - 1), sz - 1, x1 - 6, sy, sz, Mat::WoodOak);
            }
        } else {
            // Upstairs bedroom
            world.fill_box(x0 + 20, fy, z0 + 16, x0 + 38, fy + 3, z0 + 34, Mat::WoodDark);
            world.fill_box(x0 + 21, fy + 4, z0 + 17, x0 + 37, fy + 5, z0 + 33, Mat::FabricBlue);
            world.fill_box(x0 + 22, fy + 6, z0 + 17, x0 + 36, fy + 6, z0 + 21, Mat::CeramicWhite);
        }
        // Windows on both South & North facades
        cut_window(world, x0 + 16, fy + 7, z1 - 1, x0 + 36, fy + 17, z1, Mat::GlassWindow);
        cut_window(world, x1 - 36, fy + 7, z1 - 1, x1 - 16, fy + 17, z1, Mat::GlassWindow);
        cut_window(world, x0 + 16, fy + 7, z0, x0 + 36, fy + 17, z0 + 1, Mat::GlassWindow);
        cut_window(world, x1 - 36, fy + 7, z0, x1 - 16, fy + 17, z0 + 1, Mat::GlassWindow);
    }
    let top_y = 20 + 2 * FLOOR_H;
    for step in 0..=8 {
        let za = z0 - 2 + step * 6;
        let zb = z1 + 2 - step * 6;
        if za > zb {
            break;
        }
        world.fill_box(x0 - 2, top_y + step * 2, za, x1 + 2, top_y + step * 2 + 1, zb, Mat::RoofSlate);
        world.fill_box(x0 - 2, top_y + step * 2 + 2, za, x1 + 2, top_y + step * 2 + 2, za + 3, Mat::RoofSnow);
        world.fill_box(x0 - 2, top_y + step * 2 + 2, zb - 3, x1 + 2, top_y + step * 2 + 2, zb, Mat::RoofSnow);
        // Solid gable end triangles!
        world.fill_box(x0, top_y + step * 2, za + 2, x0 + 1, top_y + step * 2 + 1, (zb - 2).max(za + 2), Mat::PlasterCream);
        world.fill_box(x1 - 1, top_y + step * 2, za + 2, x1, top_y + step * 2 + 1, (zb - 2).max(za + 2), Mat::PlasterCream);
    }
    // Brick chimney + curling smoke origin handled dynamically if needed
    world.fill_box(x0 + 28, top_y + 10, z0 + 20, x0 + 36, top_y + 28, z0 + 28, Mat::BrickDark);
    let _ = GROUND_VOX_Y;
}
