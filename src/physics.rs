use crate::entities::{FlashLight, GameState, PartKind, Particle, ParticleKind, PhysObject, Projectile, ToolKind};
use crate::math::{camera_forward, exp_smooth, forward_from_yaw, look_basis, right_from_yaw, Rng};
use crate::tracks::TrackMap;
use crate::voxel::{is_glass, mat_props, Mat, VoxelWorld, WORLD_METERS_X, WORLD_METERS_Z};
use glam::{Quat, Vec3};
use std::collections::HashMap;

pub struct InputState {
    pub forward: bool,
    pub backward: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub sprint: bool,
    pub crouch: bool,
    pub fire_pressed: bool,
    pub fire_held: bool,
    pub kick_pressed: bool,
    pub interact_pressed: bool,
    pub drop_pressed: bool,
    pub detonate_pressed: bool,
    pub turn_left: bool,
    pub turn_right: bool,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            forward: false,
            backward: false,
            left: false,
            right: false,
            jump: false,
            sprint: false,
            crouch: false,
            fire_pressed: false,
            fire_held: false,
            kick_pressed: false,
            interact_pressed: false,
            drop_pressed: false,
            detonate_pressed: false,
            turn_left: false,
            turn_right: false,
        }
    }
}

pub fn step_simulation(
    world: &mut VoxelWorld,
    tracks: &mut TrackMap,
    state: &mut GameState,
    input: &InputState,
    dt: f32,
) {
    let raw_dt = dt.clamp(0.0005, 0.05);
    let dt = if state.slow_mo { raw_dt * 0.32 } else { raw_dt };
    state.time += dt;

    if state.auto_cycle_time {
        state.time_cycle_t = (state.time_cycle_t + raw_dt * 0.0085) % 1.0;
    }

    if state.toast_timer > 0.0 {
        state.toast_timer = (state.toast_timer - raw_dt).max(0.0);
    }
    state.screen_shake = (state.screen_shake - raw_dt * 2.8).max(0.0);
    state.player.weapon_kick = (state.player.weapon_kick - raw_dt * 4.8).max(0.0);
    state.player.kick_anim = (state.player.kick_anim - raw_dt * 3.6).max(0.0);
    state.player.fire_cooldown = (state.player.fire_cooldown - raw_dt).max(0.0);
    state.player.kick_cooldown = (state.player.kick_cooldown - raw_dt).max(0.0);
    let sway_damp = 1.0 - exp_smooth(11.0, raw_dt);
    state.player.sway_x *= sway_damp;
    state.player.sway_y *= sway_damp;
    state.player.land_dip *= 1.0 - exp_smooth(12.0, raw_dt);

    // Optional arrow key camera turn fallback
    if input.turn_left {
        state.player.yaw -= 2.1 * raw_dt;
    }
    if input.turn_right {
        state.player.yaw += 2.1 * raw_dt;
    }

    // Update doors smoothly
    let door_t = exp_smooth(7.5, dt);
    for d in &mut state.doors {
        if !d.broken {
            let diff = d.target_angle - d.angle;
            d.angle += diff * door_t;
        }
    }

    // Remote C4 detonation (`R`)
    if input.detonate_pressed {
        detonate_active_charges(world, tracks, state);
    }

    // C2 safety fallback: if in_vehicle points to a missing or wrecked vehicle, eject cleanly!
    if let Some(veh_id) = state.player.in_vehicle {
        if !state.vehicles.iter().any(|v| v.id == veh_id && !v.wrecked) {
            state.player.in_vehicle = None;
        }
    }

    // Player or Vehicle control
    if let Some(veh_id) = state.player.in_vehicle {
        step_driven_vehicle(world, tracks, state, input, veh_id, dt);
        if input.interact_pressed {
            try_exit_vehicle(world, state, veh_id);
        }
    } else {
        step_player_on_foot(world, tracks, state, input, dt);
        if input.interact_pressed {
            try_interact(world, state);
        }
        if input.drop_pressed {
            drop_active_weapon(world, state);
        }
        if input.kick_pressed && state.player.kick_cooldown <= 0.0 {
            state.player.kick_cooldown = 0.42;
            perform_kick(world, tracks, state);
        }
        if input.fire_pressed || (input.fire_held && state.player.active_tool == ToolKind::Hammer) {
            use_active_tool(world, tracks, state);
        }
    }

    // Coast idle vehicles & check car↔car / car↔entity / wreck smoke
    let driven_id = state.player.in_vehicle;
    let veh_count = state.vehicles.len();
    for vi in 0..veh_count {
        let vid = state.vehicles[vi].id;
        if Some(vid) != driven_id {
            step_idle_vehicle(world, tracks, state, vi, dt);
        }
    }
    resolve_vehicle_to_vehicle(world, tracks, state);

    // Projectiles (voxel-first LOS check!)
    step_projectiles(world, tracks, state, dt);

    // Dynamic physics objects (with ceiling/wall/obj↔obj collisions!)
    step_phys_objects(world, tracks, state, dt);

    // Temporary flash lights
    state.flashes.retain_mut(|f| {
        f.life -= raw_dt;
        f.life > 0.0
    });

    // Grabbed object follow
    if let Some(gid) = state.player.grabbed_obj {
        let eye = state.player.eye_pos();
        let fwd = camera_forward(state.player.yaw, state.player.pitch);
        let max_hold = world.raycast(eye, fwd, 2.0, true).map_or(1.85, |h| (h.dist - 0.35).max(0.55));
        let target = eye + fwd * max_hold;
        if let Some(obj) = state.objects.iter_mut().find(|o| o.id == gid) {
            let delta = target - obj.pos;
            obj.vel = delta * 11.0;
            obj.sleeping = false;
            obj.sleep_timer = 0.0;
            obj.stuck = false;
        } else {
            state.player.grabbed_obj = None;
        }
    }

    // Atmosphere particles (snowfall, breath steam, exhaust, wreck smoke/fire, cottage chimney)
    step_particles(state, raw_dt);
}

fn try_exit_vehicle(world: &VoxelWorld, state: &mut GameState, veh_id: u32) {
    let Some(v) = state.vehicles.iter().find(|v| v.id == veh_id) else {
        state.player.in_vehicle = None;
        return;
    };
    let candidates = [
        v.pos - v.right() * 1.85 + Vec3::Y * 0.25,
        v.pos + v.right() * 1.85 + Vec3::Y * 0.25,
        v.pos - v.forward() * 2.95 + Vec3::Y * 0.25,
        v.pos + Vec3::Y * 1.85,
    ];
    let mut chosen = candidates[3];
    for c in candidates {
        if !world.aabb_collides(c - Vec3::new(0.28, 0.0, 0.28), c + Vec3::new(0.28, 1.68, 0.28)) {
            chosen = c;
            break;
        }
    }
    let gy = world.ground_height_at(chosen.x, chosen.z, chosen.y + 0.5);
    chosen.y = chosen.y.max(gy);
    state.player.pos = chosen;
    state.player.vel = Vec3::ZERO;
    state.player.in_vehicle = None;
    state.player.cam_y_smooth = chosen.y + state.player.eye_height();
}

fn step_player_on_foot(
    world: &VoxelWorld,
    tracks: &mut TrackMap,
    state: &mut GameState,
    input: &InputState,
    dt: f32,
) {
    state.player.crouching = input.crouch;
    let fwd = forward_from_yaw(state.player.yaw);
    let rgt = right_from_yaw(state.player.yaw);
    let mut wish = Vec3::ZERO;
    if input.forward { wish += fwd; }
    if input.backward { wish -= fwd; }
    if input.right { wish += rgt; }
    if input.left { wish -= rgt; }
    if wish.length_squared() > 0.01 {
        wish = wish.normalize();
    }

    let speed = if state.player.crouching {
        2.5
    } else if input.sprint {
        7.0
    } else {
        4.3
    };

    let accel = if state.player.on_ground { 14.0 } else { 4.8 };
    let lerp = exp_smooth(accel, dt);
    state.player.vel.x += (wish.x * speed - state.player.vel.x) * lerp;
    state.player.vel.z += (wish.z * speed - state.player.vel.z) * lerp;

    if state.player.on_ground && input.jump {
        state.player.vel.y = 5.6;
        state.player.on_ground = false;
    }
    state.player.vel.y -= 16.5 * dt;

    let half_w = 0.27;
    let height = if state.player.crouching { 1.15 } else { 1.72 };
    let mut pos = state.player.pos;
    let was_on_ground = state.player.on_ground;
    let vy_before = state.player.vel.y;
    let mut stepped_this_tick = 0.0f32;

    // H9 fix: gradual auto-step (0.14m then 0.28m, capped per tick so X+Z corners never pop 0.68m!)
    let dx = state.player.vel.x * dt;
    if dx.abs() > 1e-6 {
        let try_x = Vec3::new(pos.x + dx, pos.y, pos.z);
        if !player_collides(world, state, try_x, half_w, height) {
            pos.x += dx;
        } else if state.player.on_ground && stepped_this_tick < 0.28 {
            let mut stepped = false;
            for step_h in [0.14f32, 0.28] {
                if stepped_this_tick + step_h > 0.30 {
                    continue;
                }
                let step_x = Vec3::new(pos.x + dx, pos.y + step_h, pos.z);
                if !player_collides(world, state, step_x, half_w, height) {
                    pos = step_x;
                    stepped_this_tick += step_h;
                    stepped = true;
                    break;
                }
            }
            if !stepped {
                state.player.vel.x = 0.0;
            }
        } else {
            state.player.vel.x = 0.0;
        }
    }

    let dz = state.player.vel.z * dt;
    if dz.abs() > 1e-6 {
        let try_z = Vec3::new(pos.x, pos.y, pos.z + dz);
        if !player_collides(world, state, try_z, half_w, height) {
            pos.z += dz;
        } else if state.player.on_ground && stepped_this_tick < 0.28 {
            let mut stepped = false;
            for step_h in [0.14f32, 0.28] {
                if stepped_this_tick + step_h > 0.30 {
                    continue;
                }
                let step_z = Vec3::new(pos.x, pos.y + step_h, pos.z + dz);
                if !player_collides(world, state, step_z, half_w, height) {
                    pos = step_z;
                    stepped = true;
                    break;
                }
            }
            if !stepped {
                state.player.vel.z = 0.0;
            }
        } else {
            state.player.vel.z = 0.0;
        }
    }

    // Vertical move (exact landing without snapping down a full voxel!)
    let dy = state.player.vel.y * dt;
    let try_y = Vec3::new(pos.x, pos.y + dy, pos.z);
    if !player_collides(world, state, try_y, half_w, height) {
        pos.y += dy;
        state.player.on_ground = false;
    } else {
        if state.player.vel.y < 0.0 {
            if !was_on_ground && vy_before < -3.0 {
                state.player.land_dip = ((-vy_before - 2.5) * 0.032).clamp(0.0, 0.22);
            }
            state.player.on_ground = true;
            // Binary-refine contact y cleanly without popping downward!
            let gy = world.ground_height_at(pos.x, pos.z, pos.y + 0.08);
            if (pos.y - gy).abs() < 0.14 && !player_collides(world, state, Vec3::new(pos.x, gy, pos.z), half_w, height) {
                pos.y = gy;
            }
        }
        state.player.vel.y = 0.0;
    }
    state.player.prev_vy = vy_before;

    let strafe = if input.right { -1.0 } else if input.left { 1.0 } else { 0.0 };
    let target_roll = strafe * 0.024 * (if input.sprint { 1.3 } else { 1.0 });
    state.player.cam_roll += (target_roll - state.player.cam_roll) * exp_smooth(9.0, dt);

    pos.x = pos.x.clamp(22.0, WORLD_METERS_X - 22.0);
    pos.z = pos.z.clamp(22.0, WORLD_METERS_Z - 22.0);

    let horiz_moved = ((pos.x - state.player.pos.x).powi(2) + (pos.z - state.player.pos.z).powi(2)).sqrt();
    if state.player.on_ground && horiz_moved > 0.001 {
        state.player.step_accum += horiz_moved;
        state.player.bob_phase += horiz_moved * 2.2;
        if state.player.step_accum >= 0.62 {
            state.player.step_accum = 0.0;
            // Only stamp onto outdoor 2D ground TrackMap when at street elevation (1.85..2.18m)
            if pos.y >= 1.85 && pos.y < 2.18 {
                let under = world.get_world(pos - Vec3::Y * 0.12);
                if under != 0 && mat_props(under).receives_tracks {
                    tracks.stamp_footprint(pos.x, pos.z, state.player.yaw, state.player.left_foot);
                }
            }
            state.player.left_foot = !state.player.left_foot;
        }
    }

    let bob_y = if state.player.on_ground && wish.length_squared() > 0.05 {
        (state.player.bob_phase * 2.0).sin()
            * if input.sprint { 0.052 } else if state.player.crouching { 0.02 } else { 0.032 }
    } else {
        0.0
    };
    let target_eye_y = pos.y + state.player.eye_height() + bob_y;
    state.player.cam_y_smooth += (target_eye_y - state.player.cam_y_smooth) * exp_smooth(13.5, dt);

    state.player.pos = pos;
}

fn player_collides(world: &VoxelWorld, state: &GameState, feet: Vec3, half_w: f32, height: f32) -> bool {
    let min = Vec3::new(feet.x - half_w, feet.y + 0.03, feet.z - half_w);
    let max = Vec3::new(feet.x + half_w, feet.y + height, feet.z + half_w);
    if world.aabb_collides(min, max) {
        return true;
    }
    for d in &state.doors {
        if d.broken || d.angle.abs() > 0.55 {
            continue;
        }
        let c = d.center();
        if (feet.y - (c.y - d.height * 0.5)).abs() < d.height {
            let rel = Vec3::new(feet.x - c.x, 0.0, feet.z - c.z);
            let dir = d.leaf_dir();
            let perp = Vec3::new(-dir.z, 0.0, dir.x);
            if rel.dot(dir).abs() < d.width * 0.5 + half_w * 0.7 && rel.dot(perp).abs() < 0.16 + half_w {
                return true;
            }
        }
    }
    false
}

/// Checks 6 rotated chassis points (front/rear/side corners + centers) returning (any_blocked, max_hardness_hit, hit_pos).
fn check_vehicle_world_collision(world: &VoxelWorld, pos: Vec3, fwd: Vec3, rgt: Vec3) -> (bool, u8, Vec3) {
    let samples = [
        pos + fwd * 1.98,
        pos + fwd * 1.98 - rgt * 0.78,
        pos + fwd * 1.98 + rgt * 0.78,
        pos - fwd * 1.98,
        pos - fwd * 1.98 - rgt * 0.78,
        pos - fwd * 1.98 + rgt * 0.78,
        pos - rgt * 0.88,
        pos + rgt * 0.88,
    ];
    let mut blocked = false;
    let mut max_h = 0u8;
    let mut hit_pt = pos;
    for sp in samples {
        for yo in [0.42f32, 0.82, 1.18] {
            let wp = sp + Vec3::Y * yo;
            let m = world.get_world(wp);
            if m != 0 {
                let p = mat_props(m);
                blocked = true;
                if p.hardness >= max_h {
                    max_h = p.hardness;
                    hit_pt = wp;
                }
            }
        }
    }
    (blocked, max_h, hit_pt)
}

fn step_driven_vehicle(
    world: &mut VoxelWorld,
    tracks: &mut TrackMap,
    state: &mut GameState,
    input: &InputState,
    veh_id: u32,
    dt: f32,
) {
    let Some(vi) = state.vehicles.iter().position(|v| v.id == veh_id) else {
        return;
    };

    let throttle = (if input.forward { 1.0 } else { 0.0 }) - (if input.backward { 1.0 } else { 0.0 });
    let steer_in = (if input.right { 1.0 } else { 0.0 }) - (if input.left { 1.0 } else { 0.0 });
    let handbrake = input.jump;
    let boost = if input.sprint { 1.45 } else { 1.0 };

    let mut v = state.vehicles[vi].clone();
    let speed_factor = (1.0 - (v.speed.abs() / 32.0).clamp(0.0, 0.52)).max(0.45);
    let max_steer = 0.58 * speed_factor;
    v.steer_angle += (steer_in * max_steer - v.steer_angle) * exp_smooth(7.2, dt);
    v.braking = throttle < 0.0 && v.speed > 0.6 || handbrake;

    let fwd = v.forward();
    let rgt = v.right();
    let mut fwd_speed = v.vel.dot(fwd);
    let mut lat_speed = v.vel.dot(rgt);

    let under = world.get_world(v.pos - Vec3::Y * 0.1);
    let on_snow = under == Mat::Snow as u8 || under == Mat::PackedSnow as u8 || under == Mat::Ice as u8;
    let grip_mul = if under == Mat::Ice as u8 { 0.34 } else if on_snow { 0.62 } else { 1.0 };

    let abs_spd = fwd_speed.abs();
    let gear_torque = (1.18 - (abs_spd / 26.0) * 0.62).clamp(0.32, 1.18);
    let accel = if throttle >= 0.0 {
        11.2 * boost * gear_torque * (0.72 + 0.28 * grip_mul)
    } else if fwd_speed > 0.5 {
        17.5 * grip_mul
    } else {
        7.5
    };
    fwd_speed += throttle * accel * dt;
    let drag = if throttle.abs() < 0.05 { 0.95 } else { 0.22 } + 0.015 * abs_spd;
    fwd_speed *= 1.0 - exp_smooth(if handbrake { 2.4 * grip_mul + 0.6 } else { drag }, dt);
    fwd_speed = fwd_speed.clamp(-8.5, 24.5 * boost);

    let turn_strength = (fwd_speed.abs() / 3.8).clamp(0.0, 1.0) * fwd_speed.signum();
    let yaw_rate = v.steer_angle * (if handbrake { 3.15 } else { 2.15 }) * turn_strength;
    v.yaw += yaw_rate * dt;

    let lat_grip = if handbrake { 1.25 * grip_mul } else { 6.8 * grip_mul };
    lat_speed *= 1.0 - exp_smooth(lat_grip, dt);

    let new_fwd = v.forward();
    let new_rgt = v.right();
    let prev_fwd = v.speed;
    v.vel = new_fwd * fwd_speed + new_rgt * lat_speed;
    v.speed = fwd_speed;
    let long_accel = ((fwd_speed - prev_fwd) / dt.max(0.001)).clamp(-14.0, 14.0);
    v.wheel_spin += (fwd_speed / 0.34) * dt;

    let old_pos = v.pos;
    let try_pos = v.pos + v.vel * dt;

    // H6 fix: rotated multi-point check; NEVER pass through concrete/brick behind snow/glass!
    let (blocked, max_h, hit_pt) = check_vehicle_world_collision(world, try_pos, new_fwd, new_rgt);
    if blocked {
        if max_h <= 1 && fwd_speed.abs() > 1.8 {
            let removed = world.carve_sphere(hit_pt, 0.58, 1, false);
            if !removed.is_empty() {
                spawn_debris_batch(state, &removed, v.vel * 0.8 + Vec3::Y * 2.5, 10);
                wake_objects_near(state, hit_pt, 1.6);
                state.screen_shake = state.screen_shake.max(0.24);
                v.vel *= 0.72;
                v.pos = try_pos;
            } else {
                v.vel *= -0.25;
                v.speed *= -0.25;
                v.pos = old_pos;
            }
        } else {
            let dmg = (fwd_speed.abs() - 6.0).max(0.0) * 1.4;
            if dmg > 0.0 {
                v.health = (v.health - dmg).max(0.0);
            }
            v.vel *= -0.28;
            v.speed *= -0.28;
            v.pos = old_pos;
            if fwd_speed.abs() > 2.0 {
                state.screen_shake = state.screen_shake.max(0.35);
            }
        }
    } else {
        v.pos = try_pos;
    }

    // Clamp to snowy valley basin walls
    v.pos.x = v.pos.x.clamp(23.0, WORLD_METERS_X - 23.0);
    v.pos.z = v.pos.z.clamp(23.0, WORLD_METERS_Z - 23.0);

    // H11 fix: real weight-transfer squat (+accel lifts nose) & cornering body roll (non-canceling!)
    let wheels = v.wheel_world_positions();
    let fl = world.ground_height_at(wheels[0].x, wheels[0].z, v.pos.y + 0.9);
    let fr = world.ground_height_at(wheels[1].x, wheels[1].z, v.pos.y + 0.9);
    let rl = world.ground_height_at(wheels[2].x, wheels[2].z, v.pos.y + 0.9);
    let rr = world.ground_height_at(wheels[3].x, wheels[3].z, v.pos.y + 0.9);
    let avg_y = (fl + fr + rl + rr) * 0.25;
    v.pos.y += (avg_y - v.pos.y) * exp_smooth(14.0, dt);
    let target_pitch = ((fl + fr - rl - rr) * 0.5 / 2.56).clamp(-0.22, 0.22) + long_accel * 0.0048;
    let target_roll = ((fr + rr - fl - rl) * 0.5 / 1.56).clamp(-0.22, 0.22)
        + (yaw_rate * fwd_speed * 0.011 - lat_speed * 0.006).clamp(-0.10, 0.10);
    v.pitch += (target_pitch - v.pitch) * exp_smooth(9.0, dt);
    v.roll += (target_roll - v.roll) * exp_smooth(9.0, dt);

    let slip_intensity = (0.52 + lat_speed.abs() * 0.16 + if handbrake { 0.45 } else { 0.0 }).clamp(0.45, 1.25);
    if v.wheels_init {
        for i in 0..4 {
            let p0 = v.prev_wheel_pos[i];
            let p1 = wheels[i];
            if (p1 - p0).length() > 0.025 && p1.y < 2.25 {
                tracks.stamp_tire_segment(p0.x, p0.z, p1.x, p1.z, 0.21, slip_intensity);
            }
        }
    }
    v.prev_wheel_pos = wheels;
    v.wheels_init = true;

    let vpos = v.pos;
    let vvel = v.vel;
    let vfwd = v.forward();
    let wrecked_now = v.health <= 0.0 && !v.wrecked;
    state.vehicles[vi] = v;

    collide_vehicle_entities(world, tracks, state, vpos, vvel, vfwd);
    if wrecked_now {
        wreck_vehicle(world, tracks, state, vi);
    }

    if let Some(v) = state.vehicles.get(vi) {
        if !v.wrecked {
            state.player.pos = v.pos;
            state.player.yaw = v.yaw;
        }
    }
}

fn step_idle_vehicle(
    world: &mut VoxelWorld,
    tracks: &mut TrackMap,
    state: &mut GameState,
    vi: usize,
    dt: f32,
) {
    let mut v = state.vehicles[vi].clone();
    if v.vel.length_squared() > 0.01 {
        v.vel *= 1.0 - exp_smooth(3.5, dt);
        let try_pos = v.pos + v.vel * dt;
        let (blocked, _, _) = check_vehicle_world_collision(world, try_pos, v.forward(), v.right());
        if !blocked {
            v.pos = try_pos;
        } else {
            v.vel *= -0.2;
        }
        v.pos.x = v.pos.x.clamp(23.0, WORLD_METERS_X - 23.0);
        v.pos.z = v.pos.z.clamp(23.0, WORLD_METERS_Z - 23.0);
        v.wheel_spin += (v.vel.dot(v.forward()) / 0.34) * dt;
        let wheels = v.wheel_world_positions();
        if v.wheels_init {
            for i in 0..4 {
                if wheels[i].y < 2.25 {
                    tracks.stamp_tire_segment(v.prev_wheel_pos[i].x, v.prev_wheel_pos[i].z, wheels[i].x, wheels[i].z, 0.22, 0.85);
                }
            }
        }
        v.prev_wheel_pos = wheels;
    } else if !v.wheels_init {
        v.prev_wheel_pos = v.wheel_world_positions();
        v.wheels_init = true;
    }

    let wheels = v.wheel_world_positions();
    let fl = world.ground_height_at(wheels[0].x, wheels[0].z, v.pos.y + 0.8);
    let fr = world.ground_height_at(wheels[1].x, wheels[1].z, v.pos.y + 0.8);
    let rl = world.ground_height_at(wheels[2].x, wheels[2].z, v.pos.y + 0.8);
    let rr = world.ground_height_at(wheels[3].x, wheels[3].z, v.pos.y + 0.8);
    let avg_y = (fl + fr + rl + rr) * 0.25;
    v.pos.y += (avg_y - v.pos.y) * exp_smooth(12.0, dt);
    v.pitch += (((fl + fr - rl - rr) * 0.5 / 2.56).clamp(-0.22, 0.22) - v.pitch) * exp_smooth(9.0, dt);
    v.roll += (((fr + rr - fl - rl) * 0.5 / 1.56).clamp(-0.22, 0.22) - v.roll) * exp_smooth(9.0, dt);
    v.speed = v.vel.dot(v.forward());

    let vpos = v.pos;
    let vvel = v.vel;
    let vfwd = v.forward();
    state.vehicles[vi] = v;
    if vvel.length_squared() > 1.4 {
        collide_vehicle_entities(world, tracks, state, vpos, vvel, vfwd);
    }
}

fn resolve_vehicle_to_vehicle(world: &mut VoxelWorld, tracks: &mut TrackMap, state: &mut GameState) {
    let n = state.vehicles.len();
    let mut to_wreck = Vec::new();
    for i in 0..n {
        for j in (i + 1)..n {
            let dvec = state.vehicles[j].pos - state.vehicles[i].pos;
            if dvec.y.abs() > 1.5 {
                continue;
            }
            let horiz = Vec3::new(dvec.x, 0.0, dvec.z);
            let dist = horiz.length();
            let min_dist = 2.65;
            if dist < min_dist && dist > 0.001 {
                let nrm = horiz / dist;
                let pen = (min_dist - dist) * 0.5;
                state.vehicles[i].pos -= nrm * pen;
                state.vehicles[j].pos += nrm * pen;
                let rel_v = state.vehicles[j].vel - state.vehicles[i].vel;
                let vn = rel_v.dot(nrm);
                if vn < 0.0 {
                    let j_imp = -0.65 * vn;
                    state.vehicles[i].vel -= nrm * j_imp;
                    state.vehicles[j].vel += nrm * j_imp;
                    let crash = (-vn - 5.0).max(0.0) * 1.8;
                    if crash > 0.0 {
                        state.vehicles[i].health = (state.vehicles[i].health - crash).max(0.0);
                        state.vehicles[j].health = (state.vehicles[j].health - crash).max(0.0);
                        state.screen_shake = state.screen_shake.max(0.28);
                        if state.vehicles[i].health <= 0.0 && !state.vehicles[i].wrecked {
                            to_wreck.push(i);
                        }
                        if state.vehicles[j].health <= 0.0 && !state.vehicles[j].wrecked {
                            to_wreck.push(j);
                        }
                    }
                }
            }
        }
    }
    to_wreck.sort_unstable();
    to_wreck.dedup();
    for vi in to_wreck {
        wreck_vehicle(world, tracks, state, vi);
    }
}

fn wreck_vehicle(world: &mut VoxelWorld, tracks: &mut TrackMap, state: &mut GameState, vi: usize) {
    if vi >= state.vehicles.len() || state.vehicles[vi].wrecked {
        return;
    }
    let pos = state.vehicles[vi].pos;
    let id = state.vehicles[vi].id;
    state.vehicles[vi].wrecked = true;
    state.vehicles[vi].headlights_on = false;
    state.vehicles[vi].color_mat = Mat::Coal;
    state.vehicles[vi].vel += Vec3::Y * 3.5;
    if state.player.in_vehicle == Some(id) {
        try_exit_vehicle(world, state, id);
    }
    detonate_explosion(world, tracks, state, pos + Vec3::Y * 0.9, 2.35);
}

fn collide_vehicle_entities(
    world: &mut VoxelWorld,
    tracks: &mut TrackMap,
    state: &mut GameState,
    vpos: Vec3,
    vvel: Vec3,
    _vfwd: Vec3,
) {
    let speed = vvel.length();
    if speed < 1.2 {
        return;
    }
    let hit_npcs: Vec<usize> = state
        .npcs
        .iter()
        .enumerate()
        .filter(|(_, n)| n.alive && (n.pos - vpos).length() < 1.95 && (n.pos.y - vpos.y).abs() < 1.2)
        .map(|(i, _)| i)
        .collect();
    for ni in hit_npcs {
        let imp = vvel * 1.15 + Vec3::Y * (2.5 + speed * 0.28);
        shatter_npc(world, tracks, state, ni, imp);
        state.screen_shake = state.screen_shake.max(0.2);
    }

    // Ramming doors tears them off hinges!
    let mut break_doors = Vec::new();
    for (di, d) in state.doors.iter().enumerate() {
        if !d.broken && (d.center() - (vpos + Vec3::Y * 0.8)).length() < 1.85 && speed > 3.2 {
            break_doors.push(di);
        }
    }
    for di in break_doors {
        break_door(state, di, vvel * 1.1 + Vec3::Y * 2.5);
    }

    let mut boom_barrels = Vec::new();
    for obj in &mut state.objects {
        if (obj.pos - vpos).length() < 2.05 && (obj.pos.y - vpos.y).abs() < 1.3 {
            if obj.kind == PartKind::FuelBarrel && speed > 6.5 {
                boom_barrels.push(obj.id);
            } else if matches!(obj.kind, PartKind::Crate | PartKind::FuelBarrel | PartKind::AmmoBox) {
                obj.vel = vvel * 1.1 + Vec3::Y * (1.8 + speed * 0.25);
                obj.ang_vel = Vec3::new(3.0, 2.0, -2.5);
                obj.sleeping = false;
                obj.sleep_timer = 0.0;
                obj.stuck = false;
            }
        }
    }
    for bid in boom_barrels {
        explode_barrel(world, tracks, state, bid);
    }
}

fn break_door(state: &mut GameState, di: usize, impulse: Vec3) {
    if di >= state.doors.len() || state.doors[di].broken {
        return;
    }
    let d = state.doors[di].clone();
    state.doors[di].broken = true;
    let id = state.alloc_id();
    let mut panel = PhysObject::new(
        id,
        PartKind::BrokenDoor,
        d.center(),
        Vec3::new(d.width * 0.5, d.height * 0.5, 0.08),
        d.mat,
    );
    panel.vel = impulse;
    panel.rot = Quat::from_rotation_y(-(d.base_yaw + d.angle));
    panel.ang_vel = Vec3::new(1.8, 3.2, -1.5);
    state.objects.push(panel);
    trim_debris(state);
}

fn explode_barrel(world: &mut VoxelWorld, tracks: &mut TrackMap, state: &mut GameState, barrel_id: u32) {
    let Some(bi) = state.objects.iter().position(|o| o.id == barrel_id && o.kind == PartKind::FuelBarrel) else {
        return;
    };
    let pos = state.objects[bi].pos;
    state.objects.remove(bi);
    detonate_explosion(world, tracks, state, pos, 2.15);
}

fn detonate_active_charges(world: &mut VoxelWorld, tracks: &mut TrackMap, state: &mut GameState) {
    let mut positions = Vec::new();
    for o in &mut state.objects {
        if o.kind == PartKind::ActiveCharge {
            positions.push(o.pos);
            o.fuse = -99.0;
        }
    }
    state.objects.retain(|o| o.fuse > -50.0);
    for p in positions {
        detonate_explosion(world, tracks, state, p, 2.0);
    }
}

fn has_los(world: &VoxelWorld, from: Vec3, to: Vec3) -> bool {
    let diff = to - from;
    let d = diff.length();
    if d < 0.05 {
        return true;
    }
    world.raycast(from, diff / d, d - 0.12, true).is_none()
}

fn try_interact(world: &mut VoxelWorld, state: &mut GameState) {
    if state.player.grabbed_obj.is_some() {
        state.player.grabbed_obj = None;
        return;
    }

    let eye = state.player.eye_pos();
    let fwd = camera_forward(state.player.yaw, state.player.pitch);

    // 1. Enter closest non-wrecked vehicle with LOS
    let mut best_veh: Option<(u32, f32)> = None;
    for v in &state.vehicles {
        if v.wrecked {
            continue;
        }
        let vc = v.pos + Vec3::Y * 0.9;
        let d = (vc - eye).length();
        if d < 3.4 && has_los(world, eye, vc) {
            if best_veh.map_or(true, |(_, bd)| d < bd) {
                best_veh = Some((v.id, d));
            }
        }
    }
    if let Some((vid, _)) = best_veh {
        state.player.in_vehicle = Some(vid);
        state.player.grabbed_obj = None; // H5 fix!
        return;
    }

    // 2. Pick up nearby dropped weapon / AmmoBox (C5 fix: uses obj.ammo!), or grab crate/barrel
    let mut best_obj: Option<(usize, f32)> = None;
    for (i, o) in state.objects.iter().enumerate() {
        if o.kind == PartKind::ActiveCharge || o.kind == PartKind::Icicle {
            continue;
        }
        let d = (o.pos - eye).length();
        if d < 3.0 {
            let align = (o.pos - eye).normalize_or_zero().dot(fwd);
            if (align > 0.70 || d < 1.5) && has_los(world, eye, o.pos) {
                if best_obj.map_or(true, |(_, bd)| d < bd) {
                    best_obj = Some((i, d));
                }
            }
        }
    }
    if let Some((oi, _)) = best_obj {
        let kind = state.objects[oi].kind;
        if kind == PartKind::AmmoBox {
            state.objects.remove(oi);
            state.player.ammo_pistol = state.player.ammo_pistol.saturating_add(24);
            state.player.ammo_shotgun = state.player.ammo_shotgun.saturating_add(10);
            state.player.charges_left = state.player.charges_left.saturating_add(3);
            return;
        }
        if let Some(tool) = kind.to_tool() {
            let ammo = state.objects[oi].ammo;
            state.objects.remove(oi);
            state.player.owned_tools[tool as usize] = true;
            state.player.active_tool = tool;
            match tool {
                ToolKind::Pistol => state.player.ammo_pistol = state.player.ammo_pistol.saturating_add(ammo),
                ToolKind::Shotgun => state.player.ammo_shotgun = state.player.ammo_shotgun.saturating_add(ammo),
                ToolKind::Charge => state.player.charges_left = state.player.charges_left.saturating_add(ammo.max(1)),
                _ => {}
            }
            return;
        }
        state.player.grabbed_obj = Some(state.objects[oi].id);
        return;
    }

    // 3. Toggle nearest non-broken door with LOS
    let mut best_door: Option<(usize, f32)> = None;
    for (di, d) in state.doors.iter().enumerate() {
        if d.broken {
            continue;
        }
        let dc = d.center();
        let dist = (dc - eye).length();
        if dist < 2.9 && has_los(world, eye, dc) {
            if best_door.map_or(true, |(_, bd)| dist < bd) {
                best_door = Some((di, dist));
            }
        }
    }
    if let Some((di, _)) = best_door {
        let d = &mut state.doors[di];
        d.open = !d.open;
        let swing = if (d.base_yaw - std::f32::consts::PI).abs() < 0.1 { -1.55 } else { 1.55 };
        d.target_angle = if d.open { swing } else { 0.0 };
    }
}

fn drop_active_weapon(world: &VoxelWorld, state: &mut GameState) {
    let tool = state.player.active_tool;
    if !tool.is_droppable() {
        return;
    }
    if tool == ToolKind::Charge && state.player.charges_left == 0 {
        return;
    }
    let eye = state.player.eye_pos();
    let fwd = camera_forward(state.player.yaw, state.player.pitch);
    // Low fix: prevent spawning dropped weapon inside a wall!
    let dist = world.raycast(eye, fwd, 0.85, false).map_or(0.72, |h| (h.dist - 0.22).max(0.18));
    let kind = match tool {
        ToolKind::Hammer => PartKind::DroppedHammer,
        ToolKind::Pistol => PartKind::DroppedPistol,
        ToolKind::Shotgun => PartKind::DroppedShotgun,
        ToolKind::Charge => PartKind::DroppedCharge,
        _ => return,
    };
    let (half, mat) = match tool {
        ToolKind::Hammer => (Vec3::new(0.14, 0.08, 0.34), Mat::WoodOak),
        ToolKind::Pistol => (Vec3::new(0.06, 0.08, 0.16), Mat::MetalDark),
        ToolKind::Shotgun => (Vec3::new(0.08, 0.08, 0.42), Mat::MetalDark),
        ToolKind::Charge => (Vec3::new(0.12, 0.08, 0.12), Mat::PaintRed),
        _ => (Vec3::splat(0.12), Mat::MetalDark),
    };
    // C5 fix: move exact ammo into dropped PhysObject!
    let carried_ammo = match tool {
        ToolKind::Pistol => std::mem::take(&mut state.player.ammo_pistol),
        ToolKind::Shotgun => std::mem::take(&mut state.player.ammo_shotgun),
        ToolKind::Charge => {
            state.player.charges_left = state.player.charges_left.saturating_sub(1);
            1
        }
        _ => 0,
    };
    let id = state.alloc_id();
    let mut o = PhysObject::new(id, kind, eye + fwd * dist - Vec3::Y * 0.12, half, mat);
    o.vel = fwd * 3.8 + Vec3::Y * 1.2;
    o.rot = Quat::from_rotation_y(-state.player.yaw);
    o.ang_vel = Vec3::new(2.2, 1.4, 0.8);
    o.ammo = carried_ammo;
    state.objects.push(o);
    if tool != ToolKind::Charge || state.player.charges_left == 0 {
        state.player.owned_tools[tool as usize] = false;
        state.player.active_tool = ToolKind::Hands;
    }
}

pub fn perform_kick(world: &mut VoxelWorld, tracks: &mut TrackMap, state: &mut GameState) {
    let eye = state.player.eye_pos();
    let fwd = camera_forward(state.player.yaw, state.player.pitch);
    state.player.weapon_kick = 0.45;
    state.player.kick_anim = 1.0;
    state.screen_shake = state.screen_shake.max(0.14);

    // Kick NPC figure (with LOS!)
    for i in 0..state.npcs.len() {
        if !state.npcs[i].alive {
            continue;
        }
        let target = state.npcs[i].pos + Vec3::Y * 0.9;
        let to = target - eye;
        if to.length() < 2.6 && to.normalize_or_zero().dot(fwd) > 0.52 && has_los(world, eye, target) {
            shatter_npc(world, tracks, state, i, fwd * 8.5 + Vec3::Y * 3.2);
            return;
        }
    }

    // Kick door (ignores broken doors; kicking an open or swinging door tears it off hinges!)
    let mut door_action = None;
    for (di, d) in state.doors.iter().enumerate() {
        if d.broken {
            continue;
        }
        let dc = d.center();
        if (dc - eye).length() < 2.5 && has_los(world, eye, dc) {
            door_action = Some((di, d.open));
            break;
        }
    }
    if let Some((di, was_open)) = door_action {
        if was_open {
            break_door(state, di, fwd * 7.5 + Vec3::Y * 2.2);
        } else {
            let d = &mut state.doors[di];
            d.open = true;
            let swing = if (d.base_yaw - std::f32::consts::PI).abs() < 0.1 { -1.65 } else { 1.65 };
            d.target_angle = swing;
            d.angle = (d.angle + swing * 0.55).clamp(-1.75, 1.75);
        }
        return;
    }

    // Kick physics objects (with LOS!)
    for o in &mut state.objects {
        let to = o.pos - eye;
        if to.length() < 2.6 && to.normalize_or_zero().dot(fwd) > 0.45 && has_los(world, eye, o.pos) {
            o.vel += fwd * 9.5 + Vec3::Y * 2.8;
            o.ang_vel += Vec3::new(5.0, 3.0, -4.0);
            o.sleeping = false;
            o.sleep_timer = 0.0;
            o.stuck = false;
        }
    }

    if let Some(hit) = world.raycast(eye, fwd, 2.2, false) {
        if is_glass(hit.mat) || hit.mat == Mat::Ice as u8 {
            let removed = world.carve_sphere(hit.pos, 0.5, 0, false);
            spawn_debris_batch(state, &removed, fwd * 4.0 + Vec3::Y * 1.2, 10);
            wake_objects_near(state, hit.pos, 1.5);
        }
    }
}

fn use_active_tool(world: &mut VoxelWorld, tracks: &mut TrackMap, state: &mut GameState) {
    if state.player.fire_cooldown > 0.0 {
        return;
    }
    let eye = state.player.eye_pos();
    let fwd = camera_forward(state.player.yaw, state.player.pitch);

    match state.player.active_tool {
        ToolKind::Hands => {
            state.player.fire_cooldown = 0.30;
            perform_kick(world, tracks, state);
        }
        ToolKind::Hammer => {
            state.player.fire_cooldown = 0.38;
            state.player.weapon_kick = 0.85;
            for i in 0..state.npcs.len() {
                if state.npcs[i].alive {
                    let target = state.npcs[i].pos + Vec3::Y * 0.9;
                    let to = target - eye;
                    if to.length() < 2.8 && to.normalize_or_zero().dot(fwd) > 0.6 && has_los(world, eye, target) {
                        shatter_npc(world, tracks, state, i, fwd * 9.0 + Vec3::Y * 3.5);
                        state.screen_shake = state.screen_shake.max(0.24);
                        return;
                    }
                }
            }
            // Smash doors with hammer
            for di in 0..state.doors.len() {
                if !state.doors[di].broken {
                    let dc = state.doors[di].center();
                    if (dc - eye).length() < 2.6 && (dc - eye).normalize_or_zero().dot(fwd) > 0.6 && has_los(world, eye, dc) {
                        break_door(state, di, fwd * 7.0 + Vec3::Y * 2.0);
                        state.screen_shake = state.screen_shake.max(0.22);
                        return;
                    }
                }
            }
            // Smash barrels/icicles
            let mut hit_barrel = None;
            for o in &mut state.objects {
                let d = (o.pos - eye).length();
                if d < 2.8 && (o.pos - eye).normalize_or_zero().dot(fwd) > 0.62 && has_los(world, eye, o.pos) {
                    if o.kind == PartKind::FuelBarrel {
                        o.hp -= 12.0;
                        if o.hp <= 0.0 {
                            hit_barrel = Some(o.id);
                        }
                    } else if o.kind == PartKind::Icicle {
                        o.stuck = false;
                        o.sleeping = false;
                        o.vel = fwd * 3.0;
                    }
                }
            }
            if let Some(bid) = hit_barrel {
                explode_barrel(world, tracks, state, bid);
                return;
            }
            if let Some(hit) = world.raycast(eye, fwd, 3.2, false) {
                let removed = world.carve_sphere(hit.pos, 0.52, 2, false);
                if !removed.is_empty() {
                    spawn_debris_batch(state, &removed, hit.normal * 2.5 + Vec3::Y * 1.8, 12);
                    wake_objects_near(state, hit.pos, 1.5);
                    state.screen_shake = state.screen_shake.max(0.18);
                }
            }
        }
        ToolKind::Pistol => {
            if state.player.ammo_pistol == 0 {
                return;
            }
            state.player.ammo_pistol -= 1;
            state.player.fire_cooldown = 0.16;
            state.player.weapon_kick = 0.62;
            state.screen_shake = state.screen_shake.max(0.08);
            fire_proj(state, eye, fwd, 1.5, 0.24);
            state.flashes.push(FlashLight {
                pos: eye + fwd * 0.7,
                color: Vec3::new(1.0, 0.78, 0.42),
                intensity: 12.0,
                radius: 8.5,
                life: 0.08,
                max_life: 0.08,
            });
            spawn_muzzle_smoke(state, eye + fwd * 0.55);
        }
        ToolKind::Shotgun => {
            if state.player.ammo_shotgun == 0 {
                return;
            }
            state.player.ammo_shotgun -= 1;
            state.player.fire_cooldown = 0.50;
            state.player.weapon_kick = 1.0;
            state.screen_shake = state.screen_shake.max(0.28);
            // H8 fix: camera-basis `(right, up)` spread!
            let (f, r, u) = look_basis(fwd);
            let mut rng = Rng::new((state.time * 10000.0) as u64 + 7);
            for _ in 0..8 {
                let sx = rng.range(-0.072, 0.072);
                let sy = rng.range(-0.058, 0.058);
                let dir = (f + r * sx + u * sy).normalize();
                fire_proj(state, eye, dir, 1.6, 0.26);
            }
            state.flashes.push(FlashLight {
                pos: eye + fwd * 0.8,
                color: Vec3::new(1.0, 0.74, 0.32),
                intensity: 20.0,
                radius: 12.0,
                life: 0.12,
                max_life: 0.12,
            });
            spawn_muzzle_smoke(state, eye + fwd * 0.65);
        }
        ToolKind::Charge => {
            if state.player.charges_left == 0 {
                return;
            }
            state.player.charges_left -= 1;
            state.player.fire_cooldown = 0.55;
            state.player.weapon_kick = 0.45;
            let dist = world.raycast(eye, fwd, 0.75, false).map_or(0.62, |h| (h.dist - 0.16).max(0.15));
            let id = state.alloc_id();
            let mut o = PhysObject::new(id, PartKind::ActiveCharge, eye + fwd * dist, Vec3::new(0.12, 0.08, 0.12), Mat::PaintRed);
            o.vel = fwd * 11.5 + Vec3::Y * 3.0;
            o.ang_vel = Vec3::new(4.0, 6.0, 3.0);
            o.fuse = 2.6;
            state.objects.push(o);
        }
    }
}

fn spawn_muzzle_smoke(state: &mut GameState, pos: Vec3) {
    if state.particles.len() > 750 {
        return;
    }
    state.particles.push(Particle {
        pos,
        vel: Vec3::new(0.0, 0.6, 0.0),
        size: 0.12,
        color: [0.85, 0.87, 0.90, 0.34],
        emissive: 0.0,
        life: 0.28,
        max_life: 0.28,
        kind: ParticleKind::Smoke,
    });
}

fn fire_proj(state: &mut GameState, eye: Vec3, dir: Vec3, damage: f32, radius_m: f32) {
    // H7 fix: spawn strictly at eye so thin glass/walls in front are never skipped!
    state.projectiles.push(Projectile {
        pos: eye + dir * 0.06,
        vel: dir * 72.0,
        life: 1.2,
        damage,
        radius_vox: radius_m,
    });
}

fn ray_door_hit(state: &GameState, origin: Vec3, dir: Vec3, max_d: f32) -> Option<(usize, f32)> {
    let mut best: Option<(usize, f32)> = None;
    for (di, d) in state.doors.iter().enumerate() {
        if d.broken {
            continue;
        }
        let leaf = d.leaf_dir();
        let norm = Vec3::new(-leaf.z, 0.0, leaf.x);
        let denom = dir.dot(norm);
        if denom.abs() < 1e-4 {
            continue;
        }
        let t = (d.hinge_pos - origin).dot(norm) / denom;
        if t < 0.0 || t > max_d {
            continue;
        }
        let p = origin + dir * t;
        let along = (p - d.hinge_pos).dot(leaf);
        let hy = p.y - d.hinge_pos.y;
        if along >= 0.0 && along <= d.width && hy >= 0.0 && hy <= d.height {
            if best.map_or(true, |(_, bt)| t < bt) {
                best = Some((di, t));
            }
        }
    }
    best
}

fn step_projectiles(world: &mut VoxelWorld, tracks: &mut TrackMap, state: &mut GameState, dt: f32) {
    let projs = std::mem::take(&mut state.projectiles);
    let mut keep = Vec::new();
    for mut p in projs {
        p.life -= dt;
        if p.life <= 0.0 {
            continue;
        }
        let step_dist = p.vel.length() * dt;
        let dir = p.vel.normalize_or_zero();

        // H7 fix: find closest hit across voxels, doors, NPCs, vehicles, and physics objects!
        let vox_hit = world.raycast(p.pos, dir, step_dist, false);
        let mut best_t = vox_hit.as_ref().map_or(step_dist + 0.01, |h| h.dist);

        #[derive(Clone, Copy)]
        enum HitKind {
            Voxel,
            Door(usize),
            Npc(usize),
            Vehicle(usize),
            Obj(usize),
        }
        let mut chosen = if vox_hit.is_some() { Some(HitKind::Voxel) } else { None };

        if let Some((di, dt_hit)) = ray_door_hit(state, p.pos, dir, best_t) {
            best_t = dt_hit;
            chosen = Some(HitKind::Door(di));
        }
        for (i, n) in state.npcs.iter().enumerate() {
            if !n.alive {
                continue;
            }
            let c = n.pos + Vec3::Y * 0.9;
            let to = c - p.pos;
            let proj = to.dot(dir);
            if proj >= 0.0 && proj < best_t {
                let perp = (to - dir * proj).length();
                if perp < 0.45 && (c.y - (p.pos.y + dir.y * proj)).abs() < 0.95 {
                    best_t = proj;
                    chosen = Some(HitKind::Npc(i));
                }
            }
        }
        for (vi, v) in state.vehicles.iter().enumerate() {
            let c = v.pos + Vec3::Y * 0.85;
            let to = c - p.pos;
            let proj = to.dot(dir);
            if proj >= 0.0 && proj < best_t {
                let perp = (to - dir * proj).length();
                if perp < 1.35 {
                    best_t = proj;
                    chosen = Some(HitKind::Vehicle(vi));
                }
            }
        }
        for (oi, o) in state.objects.iter().enumerate() {
            if o.kind == PartKind::Debris {
                continue;
            }
            let to = o.pos - p.pos;
            let proj = to.dot(dir);
            if proj >= 0.0 && proj < best_t {
                let perp = (to - dir * proj).length();
                if perp < o.half_extents.length() + 0.08 {
                    best_t = proj;
                    chosen = Some(HitKind::Obj(oi));
                }
            }
        }

        match chosen {
            Some(HitKind::Voxel) => {
                if let Some(hit) = vox_hit {
                    let hardness = if is_glass(hit.mat) || hit.mat == Mat::Ice as u8 { 0 } else { 2 };
                    let rad = if is_glass(hit.mat) || hit.mat == Mat::Ice as u8 { p.radius_vox * 1.45 } else { p.radius_vox };
                    let removed = world.carve_sphere(hit.pos, rad, hardness, false);
                    spawn_debris_batch(state, &removed, hit.normal * 3.6 + Vec3::Y * 1.6, 20);
                    wake_objects_near(state, hit.pos, rad + 1.1);
                    if hit.pos.y >= 1.85 && hit.pos.y < 2.18 {
                        tracks.stamp_scorch(hit.pos.x, hit.pos.z, 0.24);
                    }
                    spawn_spark(state, hit.pos + hit.normal * 0.05, hit.normal);
                }
            }
            Some(HitKind::Door(di)) => {
                break_door(state, di, dir * 5.5 + Vec3::Y * 1.6);
            }
            Some(HitKind::Npc(ni)) => {
                shatter_npc(world, tracks, state, ni, dir * (7.5 + p.damage * 4.5) + Vec3::Y * 2.5);
            }
            Some(HitKind::Vehicle(vi)) => {
                let hit_pos = p.pos + dir * best_t;
                spawn_spark(state, hit_pos, -dir);
                state.vehicles[vi].health = (state.vehicles[vi].health - 12.0 * p.damage).max(0.0);
                if state.vehicles[vi].health <= 0.0 && !state.vehicles[vi].wrecked {
                    wreck_vehicle(world, tracks, state, vi);
                }
            }
            Some(HitKind::Obj(oi)) => {
                let o_kind = state.objects[oi].kind;
                let o_id = state.objects[oi].id;
                state.objects[oi].vel += dir * (6.0 * p.damage) + Vec3::Y * 1.5;
                state.objects[oi].ang_vel += Vec3::new(3.0, -4.0, 2.0);
                state.objects[oi].sleeping = false;
                state.objects[oi].sleep_timer = 0.0;
                if o_kind == PartKind::Icicle {
                    state.objects[oi].stuck = false;
                    state.objects[oi].vel = Vec3::new(dir.x * 1.5, -1.5, dir.z * 1.5);
                } else if o_kind == PartKind::FuelBarrel {
                    state.objects[oi].hp -= 10.0 * p.damage;
                    if state.objects[oi].hp <= 0.0 {
                        explode_barrel(world, tracks, state, o_id);
                    }
                }
            }
            None => {
                p.pos += dir * step_dist;
                keep.push(p);
            }
        }
    }
    state.projectiles = keep;
}

fn spawn_spark(state: &mut GameState, pos: Vec3, norm: Vec3) {
    if state.particles.len() > 780 {
        return;
    }
    let mut rng = Rng::new((state.time * 5000.0 + pos.x * 37.0) as u64);
    for _ in 0..3 {
        state.particles.push(Particle {
            pos,
            vel: norm * rng.range(1.5, 4.0) + Vec3::new(rng.range(-2.0, 2.0), rng.range(0.5, 3.0), rng.range(-2.0, 2.0)),
            size: 0.045,
            color: [1.0, 0.80, 0.35, 1.0],
            emissive: 6.5,
            life: 0.22,
            max_life: 0.22,
            kind: ParticleKind::Spark,
        });
    }
}

pub fn shatter_npc(
    world: &mut VoxelWorld,
    tracks: &mut TrackMap,
    state: &mut GameState,
    npc_idx: usize,
    impulse: Vec3,
) {
    if npc_idx >= state.npcs.len() || !state.npcs[npc_idx].alive {
        return;
    }
    state.npcs[npc_idx].alive = false;
    let npc = state.npcs[npc_idx].clone();
    let mut rng = Rng::new(npc.id as u64 * 997 + (state.time * 1000.0) as u64);
    let rot_y = Quat::from_rotation_y(-npc.yaw);

    if npc.pos.y >= 1.85 && npc.pos.y < 2.18 {
        tracks.stamp_stain(npc.pos.x, npc.pos.z, 0.95, 0.95);
    } else {
        world.stain_nearby(npc.pos + Vec3::Y * 0.1, 0.85, Mat::StainCrimson);
    }

    // Medium #11 fix: rotate local offsets by npc.yaw AND include hat, scarf, and boots!
    let parts = [
        (PartKind::Head, Vec3::new(0.0, 1.59, 0.0), Vec3::splat(0.15), Mat::SkinTone),
        (PartKind::Debris, Vec3::new(0.0, 1.74, 0.0), Vec3::new(0.16, 0.07, 0.16), npc.hat_mat),
        (PartKind::Debris, Vec3::new(0.0, 1.40, 0.0), Vec3::new(0.17, 0.06, 0.14), npc.hat_mat),
        (PartKind::Torso, Vec3::new(0.0, 1.04, 0.0), Vec3::new(0.24, 0.34, 0.16), npc.coat_mat),
        (PartKind::Limb, Vec3::new(-0.30, 1.02, 0.0), Vec3::new(0.08, 0.28, 0.08), npc.coat_mat),
        (PartKind::Limb, Vec3::new(0.30, 1.02, 0.0), Vec3::new(0.08, 0.28, 0.08), npc.coat_mat),
        (PartKind::Limb, Vec3::new(-0.12, 0.46, 0.0), Vec3::new(0.09, 0.29, 0.09), npc.pants_mat),
        (PartKind::Limb, Vec3::new(0.12, 0.46, 0.0), Vec3::new(0.09, 0.29, 0.09), npc.pants_mat),
        (PartKind::Debris, Vec3::new(-0.12, 0.09, -0.04), Vec3::new(0.09, 0.09, 0.13), Mat::MetalDark),
        (PartKind::Debris, Vec3::new(0.12, 0.09, -0.04), Vec3::new(0.09, 0.09, 0.13), Mat::MetalDark),
    ];

    for (kind, off, half, mat) in parts {
        let id = state.alloc_id();
        let scatter = Vec3::new(rng.range(-2.6, 2.6), rng.range(0.6, 3.4), rng.range(-2.6, 2.6));
        let mut o = PhysObject::new(id, kind, npc.pos + rot_y * off, half, mat);
        o.vel = impulse * rng.range(0.55, 1.15) + scatter;
        o.rot = rot_y;
        o.ang_vel = Vec3::new(rng.range(-7.0, 7.0), rng.range(-7.0, 7.0), rng.range(-7.0, 7.0));
        o.stained = true;
        state.objects.push(o);
    }

    for _ in 0..8 {
        let id = state.alloc_id();
        let mut o = PhysObject::new(
            id,
            PartKind::Debris,
            npc.pos + Vec3::Y * rng.range(0.5, 1.4),
            Vec3::splat(rng.range(0.07, 0.11)),
            if rng.chance(0.65) { Mat::StainCrimson } else { npc.coat_mat },
        );
        o.vel = impulse * rng.range(0.3, 0.9) + Vec3::new(rng.range(-3.2, 3.2), rng.range(0.8, 3.8), rng.range(-3.2, 3.2));
        o.ang_vel = Vec3::new(rng.range(-9.0, 9.0), rng.range(-9.0, 9.0), rng.range(-9.0, 9.0));
        o.stained = true;
        state.objects.push(o);
    }
    trim_debris(state);
}

pub fn detonate_explosion(
    world: &mut VoxelWorld,
    tracks: &mut TrackMap,
    state: &mut GameState,
    center: Vec3,
    radius_m: f32,
) {
    let removed = world.carve_sphere(center, radius_m, 3, true);
    world.stain_nearby(center, radius_m * 1.45, Mat::Scorch);
    // Medium #7 fix: only paint outdoor ground TrackMap when explosion actually touches street elevation!
    if center.y - radius_m <= 2.25 && center.y >= 1.5 {
        tracks.stamp_scorch(center.x, center.z, radius_m * 1.75);
    }
    wake_objects_near(state, center, radius_m + 2.5);
    spawn_debris_batch(state, &removed, Vec3::Y * 5.0, 26);

    // Fireball + rising smoke plumes
    let mut rng = Rng::new((state.time * 7777.0 + center.x * 13.0) as u64);
    for _ in 0..18 {
        if state.particles.len() > 800 {
            break;
        }
        let is_fire = rng.chance(0.45);
        state.particles.push(Particle {
            pos: center + Vec3::new(rng.range(-0.6, 0.6), rng.range(0.0, 0.5), rng.range(-0.6, 0.6)),
            vel: Vec3::new(rng.range(-3.5, 3.5), rng.range(1.8, 5.5), rng.range(-3.5, 3.5)),
            size: if is_fire { rng.range(0.30, 0.55) } else { rng.range(0.38, 0.72) },
            color: if is_fire { [1.0, rng.range(0.4, 0.75), 0.14, 0.92] } else { [0.16, 0.16, 0.18, 0.68] },
            emissive: if is_fire { 5.5 } else { 0.0 },
            life: if is_fire { rng.range(0.35, 0.65) } else { rng.range(1.1, 2.2) },
            max_life: if is_fire { 0.65 } else { 2.2 },
            kind: if is_fire { ParticleKind::Fire } else { ParticleKind::Smoke },
        });
    }

    // Blast doors open/off hinges with LOS!
    let mut break_doors = Vec::new();
    for (di, d) in state.doors.iter().enumerate() {
        if !d.broken && (d.center() - center).length() < radius_m * 2.5 {
            break_doors.push((di, (d.center() - center).normalize_or_zero() * 9.0 + Vec3::Y * 3.5));
        }
    }
    for (di, imp) in break_doors {
        break_door(state, di, imp);
    }

    // Push & shatter nearby NPCs (attenuated behind walls!)
    let hit_npcs: Vec<(usize, Vec3)> = state
        .npcs
        .iter()
        .enumerate()
        .filter(|(_, n)| n.alive && (n.pos - center).length() < radius_m * 3.0)
        .filter_map(|(i, n)| {
            let clear = has_los(world, center, n.pos + Vec3::Y * 0.9);
            let d = (n.pos - center).length();
            if !clear && d > radius_m * 1.4 {
                return None;
            }
            let dir = (n.pos + Vec3::Y - center).normalize_or_zero();
            let fall = (1.0 - d / (radius_m * 3.0)).clamp(0.2, 1.0);
            Some((i, dir * 13.0 * fall + Vec3::Y * 6.0 * fall))
        })
        .collect();
    for (ni, imp) in hit_npcs {
        shatter_npc(world, tracks, state, ni, imp);
    }

    // Blast physics objects + trigger chain-reaction fuel barrels!
    let mut chain_barrels = Vec::new();
    for o in &mut state.objects {
        let d = (o.pos - center).length();
        if d < radius_m * 3.2 {
            let dir = (o.pos - center).normalize_or_zero();
            let fall = (1.0 - d / (radius_m * 3.2)).clamp(0.15, 1.0);
            o.vel += dir * (13.0 * fall) + Vec3::Y * (5.5 * fall);
            o.ang_vel += Vec3::new(6.0, -5.0, 4.0) * fall;
            o.sleeping = false;
            o.sleep_timer = 0.0;
            o.stuck = false;
            if o.kind == PartKind::FuelBarrel && d < radius_m * 2.4 {
                chain_barrels.push(o.id);
            }
        }
    }

    // Damage & push vehicles!
    let mut wreck_list = Vec::new();
    for (vi, v) in state.vehicles.iter_mut().enumerate() {
        let d = (v.pos - center).length();
        if d < radius_m * 3.2 {
            let dir = ((v.pos - center) * Vec3::new(1.0, 0.0, 1.0)).normalize_or_zero();
            let fall = 1.0 - d / (radius_m * 3.2);
            v.vel += dir * (8.0 * fall);
            v.health = (v.health - 65.0 * fall).max(0.0);
            if v.health <= 0.0 && !v.wrecked {
                wreck_list.push(vi);
            }
        }
    }

    state.flashes.push(FlashLight {
        pos: center + Vec3::Y * 0.4,
        color: Vec3::new(1.0, 0.62, 0.22),
        intensity: 34.0,
        radius: 20.0,
        life: 0.42,
        max_life: 0.42,
    });
    state.screen_shake = state.screen_shake.max(0.65);

    // Trigger chain reactions cleanly (fuse them briefly so it cascades visually!)
    for bid in chain_barrels {
        if let Some(b) = state.objects.iter_mut().find(|o| o.id == bid) {
            b.hp = 0.0;
            b.fuse = 0.22;
        }
    }
    for vi in wreck_list {
        wreck_vehicle(world, tracks, state, vi);
    }
}

fn wake_objects_near(state: &mut GameState, center: Vec3, radius: f32) {
    let r2 = radius * radius;
    for o in &mut state.objects {
        if o.sleeping && !o.stuck && (o.pos - center).length_squared() <= r2 {
            o.sleeping = false;
            o.sleep_timer = 0.0;
        }
    }
}

fn spawn_debris_batch(state: &mut GameState, removed: &[(Vec3, u8)], base_vel: Vec3, max_spawn: usize) {
    if removed.is_empty() {
        return;
    }
    let step = (removed.len() / max_spawn.max(1)).max(1);
    let mut rng = Rng::new(removed.len() as u64 * 131 + (state.time * 999.0) as u64);
    for (i, &(wp, mat_id)) in removed.iter().enumerate() {
        if i % step != 0 {
            continue;
        }
        let id = state.alloc_id();
        let mut o = PhysObject::new(id, PartKind::Debris, wp, Vec3::splat(0.0625), Mat::from_u8(mat_id));
        o.vel = base_vel * rng.range(0.35, 1.05) + Vec3::new(rng.range(-4.0, 4.0), rng.range(1.0, 4.8), rng.range(-4.0, 4.0));
        o.ang_vel = Vec3::new(rng.range(-9.0, 9.0), rng.range(-9.0, 9.0), rng.range(-9.0, 9.0));
        state.objects.push(o);
    }
    trim_debris(state);
}

fn trim_debris(state: &mut GameState) {
    const MAX_DEBRIS: usize = 700;
    let debris_count = state.objects.iter().filter(|o| o.kind == PartKind::Debris).count();
    if debris_count > MAX_DEBRIS {
        let mut to_remove = debris_count - MAX_DEBRIS;
        state.objects.retain(|o| {
            if to_remove > 0 && o.kind == PartKind::Debris {
                to_remove -= 1;
                false
            } else {
                true
            }
        });
    }
}

fn step_phys_objects(world: &mut VoxelWorld, tracks: &mut TrackMap, state: &mut GameState, dt: f32) {
    let mut explosions = Vec::new();
    let mut shattered_icicles = Vec::new();
    let damp_h = 1.0 - exp_smooth(12.0, dt);

    let count = state.objects.len();
    for i in 0..count {
        let obj = &mut state.objects[i];
        if obj.kind == PartKind::ActiveCharge {
            obj.fuse -= dt;
            if obj.fuse <= 0.0 {
                explosions.push(obj.pos);
                obj.fuse = -99.0;
                continue;
            }
        }
        if obj.kind == PartKind::FuelBarrel && obj.hp <= 0.0 && obj.fuse > 0.0 {
            obj.fuse -= dt;
            if obj.fuse <= 0.0 {
                explosions.push(obj.pos);
                obj.fuse = -99.0;
                continue;
            }
        }
        if obj.sleeping || obj.stuck {
            continue;
        }
        obj.vel.y -= 15.5 * dt;
        let next = obj.pos + obj.vel * dt;
        let rx = obj.half_extents.x.max(0.06);
        let ry = obj.half_extents.y.max(0.06);
        let rz = obj.half_extents.z.max(0.06);

        // H10 fix: Ceiling check when moving UP!
        if obj.vel.y > 0.0 && world.get_world(Vec3::new(obj.pos.x, next.y + ry, obj.pos.z)) != 0 {
            obj.vel.y *= -0.25;
            if obj.kind == PartKind::ActiveCharge {
                obj.stuck = true;
                obj.vel = Vec3::ZERO;
                obj.ang_vel = Vec3::ZERO;
                continue;
            }
        } else if obj.vel.y < 0.0 && world.get_world(Vec3::new(next.x, next.y - ry, next.z)) != 0 {
            // H10 fix: sample ground at obj.pos.y + 0.05 so objects NEVER teleport onto tables/ceilings above!
            let gy = world.ground_height_at(next.x, next.z, obj.pos.y + 0.05);
            obj.pos.y = gy + ry;
            let impact_v = obj.vel.y.abs();
            if obj.kind == PartKind::Icicle && impact_v > 2.5 {
                shattered_icicles.push((i, obj.pos));
                obj.fuse = -99.0;
                continue;
            }
            if obj.kind == PartKind::ActiveCharge {
                obj.stuck = true;
                obj.vel = Vec3::ZERO;
                obj.ang_vel = Vec3::ZERO;
                continue;
            }
            if obj.stained && impact_v > 2.2 {
                if obj.pos.y >= 1.85 && obj.pos.y < 2.25 {
                    tracks.stamp_stain(obj.pos.x, obj.pos.z, 0.42, 0.65);
                } else {
                    world.stain_nearby(obj.pos - Vec3::Y * ry, 0.35, Mat::StainCrimson);
                }
            }
            obj.vel.y = -obj.vel.y * 0.28;
            obj.vel.x *= damp_h.max(0.55);
            obj.vel.z *= damp_h.max(0.55);
            obj.ang_vel *= 0.65;
            if impact_v < 0.85 {
                obj.vel.y = 0.0;
            }
        } else {
            obj.pos.y = next.y;
        }

        // H10 fix: Wall check accounts for half_extents!
        let sign_x = if obj.vel.x >= 0.0 { 1.0 } else { -1.0 };
        if world.get_world(Vec3::new(next.x + sign_x * rx, obj.pos.y, obj.pos.z)) == 0 {
            obj.pos.x = next.x;
        } else {
            if obj.kind == PartKind::ActiveCharge {
                obj.stuck = true;
                obj.vel = Vec3::ZERO;
                obj.ang_vel = Vec3::ZERO;
                continue;
            }
            obj.vel.x *= -0.35;
        }
        let sign_z = if obj.vel.z >= 0.0 { 1.0 } else { -1.0 };
        if world.get_world(Vec3::new(obj.pos.x, obj.pos.y, next.z + sign_z * rz)) == 0 {
            obj.pos.z = next.z;
        } else {
            if obj.kind == PartKind::ActiveCharge {
                obj.stuck = true;
                obj.vel = Vec3::ZERO;
                obj.ang_vel = Vec3::ZERO;
                continue;
            }
            obj.vel.z *= -0.35;
        }

        let ang_len = obj.ang_vel.length();
        if ang_len > 0.01 {
            let axis = obj.ang_vel / ang_len;
            obj.rot = (Quat::from_axis_angle(axis, ang_len * dt) * obj.rot).normalize();
        }

        obj.pos.x = obj.pos.x.clamp(22.0, WORLD_METERS_X - 22.0);
        obj.pos.z = obj.pos.z.clamp(22.0, WORLD_METERS_Z - 22.0);

        if obj.vel.length() < 0.16 && obj.ang_vel.length() < 0.25 && obj.kind != PartKind::ActiveCharge {
            obj.sleep_timer += dt;
            if obj.sleep_timer > 0.8 {
                obj.vel = Vec3::ZERO;
                obj.ang_vel = Vec3::ZERO;
                obj.sleeping = true;
            }
        } else {
            obj.sleep_timer = 0.0;
        }
    }

    // Spatial-hash 2D grid for lightweight obj↔obj collisions on non-debris solid objects!
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (i, o) in state.objects.iter().enumerate() {
        if matches!(o.kind, PartKind::Crate | PartKind::FuelBarrel | PartKind::AmmoBox | PartKind::BrokenDoor | PartKind::Torso) {
            let cx = (o.pos.x / 1.5).floor() as i32;
            let cz = (o.pos.z / 1.5).floor() as i32;
            grid.entry((cx, cz)).or_default().push(i);
        }
    }
    for indices in grid.values() {
        for a in 0..indices.len() {
            for b in (a + 1)..indices.len() {
                let i = indices[a];
                let j = indices[b];
                if state.objects[i].sleeping && state.objects[j].sleeping {
                    continue;
                }
                let diff = state.objects[j].pos - state.objects[i].pos;
                let min_r = (state.objects[i].half_extents.x + state.objects[j].half_extents.x).min(0.72);
                if diff.y.abs() < (state.objects[i].half_extents.y + state.objects[j].half_extents.y) * 0.9 {
                    let h = Vec3::new(diff.x, 0.0, diff.z);
                    let d = h.length();
                    if d < min_r && d > 0.001 {
                        let nrm = h / d;
                        let push = (min_r - d) * 0.45;
                        state.objects[i].pos -= nrm * push;
                        state.objects[j].pos += nrm * push;
                        let rel = state.objects[j].vel - state.objects[i].vel;
                        let vn = rel.dot(nrm);
                        if vn < 0.0 {
                            state.objects[i].vel += nrm * (vn * 0.35);
                            state.objects[j].vel -= nrm * (vn * 0.35);
                        }
                    }
                }
            }
        }
    }

    state.objects.retain(|o| o.fuse > -50.0);

    for (_, ipos) in shattered_icicles {
        let mut fake = Vec::with_capacity(4);
        for k in 0..4 {
            fake.push((ipos + Vec3::new((k as f32 - 1.5) * 0.06, 0.04, 0.0), Mat::Ice as u8));
        }
        spawn_debris_batch(state, &fake, Vec3::Y * 1.4, 4);
    }

    for pos in explosions {
        detonate_explosion(world, tracks, state, pos, 2.0);
    }
}

fn step_particles(state: &mut GameState, dt: f32) {
    let mut rng = Rng::new((state.time * 12345.0) as u64 + state.particles.len() as u64);
    let cam = state.player.eye_pos();

    // Gentle living winter snowfall around the player!
    if state.snow_intensity > 0.05 {
        let target = (160.0 * state.snow_intensity) as usize;
        let cur_snow = state.particles.iter().filter(|p| p.kind == ParticleKind::Snow).count();
        let spawn = target.saturating_sub(cur_snow).min(10);
        for _ in 0..spawn {
            state.particles.push(Particle {
                pos: cam + Vec3::new(rng.range(-20.0, 20.0), rng.range(1.5, 14.0), rng.range(-20.0, 20.0)),
                vel: Vec3::new(rng.range(-0.9, -0.3), rng.range(-1.8, -1.0), rng.range(0.15, 0.65)),
                size: rng.range(0.028, 0.052),
                color: [0.92, 0.96, 1.0, 0.72],
                emissive: 0.0,
                life: rng.range(4.0, 7.5),
                max_life: 7.5,
                kind: ParticleKind::Snow,
            });
        }
    }

    // Player breath vapor puff every ~2.6s!
    state.player.breath_timer -= dt;
    if state.player.breath_timer <= 0.0 && state.player.in_vehicle.is_none() && state.particles.len() < 780 {
        state.player.breath_timer = rng.range(2.2, 3.2);
        let fwd = camera_forward(state.player.yaw, state.player.pitch);
        state.particles.push(Particle {
            pos: cam + fwd * 0.35 - Vec3::Y * 0.14,
            vel: fwd * 0.45 + Vec3::Y * 0.35,
            size: 0.09,
            color: [0.88, 0.92, 0.98, 0.25],
            emissive: 0.0,
            life: 1.05,
            max_life: 1.05,
            kind: ParticleKind::Breath,
        });
    }

    // Vehicle exhaust (headlights on = idling engine) & wrecked car smoke/fire!
    for v in &state.vehicles {
        if state.particles.len() > 780 {
            break;
        }
        if (v.pos - cam).length_squared() > 95.0 * 95.0 {
            continue;
        }
        if v.wrecked && rng.chance(dt * 8.0) {
            let fire = rng.chance(0.32);
            state.particles.push(Particle {
                pos: v.pos + v.forward() * 1.1 + Vec3::Y * 1.05,
                vel: Vec3::new(rng.range(-0.3, 0.3), rng.range(1.2, 2.2), rng.range(-0.3, 0.3)),
                size: if fire { rng.range(0.18, 0.30) } else { rng.range(0.28, 0.50) },
                color: if fire { [1.0, 0.48, 0.12, 0.85] } else { [0.14, 0.14, 0.16, 0.58] },
                emissive: if fire { 4.2 } else { 0.0 },
                life: if fire { 0.45 } else { 2.0 },
                max_life: if fire { 0.45 } else { 2.0 },
                kind: if fire { ParticleKind::Fire } else { ParticleKind::Smoke },
            });
        } else if (v.headlights_on || v.speed.abs() > 0.3) && rng.chance(dt * 5.0) {
            let ex = v.pos - v.forward() * 2.15 + v.right() * 0.56 + Vec3::Y * 0.28;
            state.particles.push(Particle {
                pos: ex,
                vel: -v.forward() * 0.65 + Vec3::Y * 0.55,
                size: 0.11,
                color: [0.85, 0.88, 0.94, 0.28],
                emissive: 0.0,
                life: 1.2,
                max_life: 1.2,
                kind: ParticleKind::Exhaust,
            });
        }
    }

    // Cottage chimney curling smoke (x=244.0m, y=13.5m, z=209.0m)
    let chimney = Vec3::new(244.0, 13.7, 209.0);
    if (chimney - cam).length_squared() < 160.0 * 160.0 && rng.chance(dt * 3.5) && state.particles.len() < 780 {
        state.particles.push(Particle {
            pos: chimney,
            vel: Vec3::new(-0.35, 1.05, 0.22),
            size: 0.26,
            color: [0.84, 0.87, 0.92, 0.30],
            emissive: 0.0,
            life: 4.5,
            max_life: 4.5,
            kind: ParticleKind::Smoke,
        });
    }

    // Update all live particles
    for p in &mut state.particles {
        p.life -= dt;
        p.pos += p.vel * dt;
        match p.kind {
            ParticleKind::Snow => {
                p.pos.x += (state.time * 1.1 + p.max_life * 5.0).sin() * 0.28 * dt;
                if p.pos.y < 2.02 {
                    p.life = 0.0;
                }
            }
            ParticleKind::Breath | ParticleKind::Exhaust | ParticleKind::Smoke => {
                p.size += dt * 0.14;
                p.vel.x *= 1.0 - exp_smooth(1.0, dt);
                p.vel.z *= 1.0 - exp_smooth(1.0, dt);
            }
            ParticleKind::Fire => {
                p.size += dt * 0.20;
            }
            ParticleKind::Spark => {
                p.vel.y -= 14.0 * dt;
            }
        }
    }
    state.particles.retain(|p| p.life > 0.0);
}
