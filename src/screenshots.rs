use crate::entities::{FilterMode, GameState, PartKind, PhysObject, TimeOfDay, ToolKind};
use crate::physics::{detonate_explosion, shatter_npc, step_simulation, InputState};
use crate::renderer::Renderer;
use crate::save::{list_saves, load_world, save_world};
use crate::settings::GraphicsSettings;
use crate::tracks::TrackMap;
use crate::ui::{ScreenMode, UiContext, UiFrame};
use crate::voxel::{Mat, VoxelWorld};
use glam::{Quat, Vec3};
use std::path::Path;
use std::time::Instant;

/// Captures 16 real GPU screenshots showcasing ALL audit fixes & new sandbox features!
pub fn capture_showcase_suite(
    world: &mut VoxelWorld,
    tracks: &mut TrackMap,
    state: &mut GameState,
    settings: &mut GraphicsSettings,
    renderer: &mut Renderer,
) {
    let dir = Path::new("screenshots");
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::create_dir_all("saves");
    if let Ok(rd) = std::fs::read_dir("saves") {
        for e in rd.flatten() {
            let _ = std::fs::remove_file(e.path());
        }
    }

    let snap = |name: &str,
                eye: Vec3,
                look: Vec3,
                vm: bool,
                mode: ScreenMode,
                hover: (f32, f32),
                w: &mut VoxelWorld,
                t: &mut TrackMap,
                s: &mut GameState,
                cfg: &GraphicsSettings,
                r: &mut Renderer| {
        let saves = list_saves();
        let ctx = UiContext {
            settings: cfg,
            saves: &saves,
            save_scroll: 0,
            renaming: None,
            in_vehicle: s.player.in_vehicle.is_some(),
            photo_mode: s.photo_mode,
            slow_mo: s.slow_mo,
            auto_cycle: s.auto_cycle_time,
            fps: 60.0,
            save_flash: 0.0,
            save_ok: true,
        };
        let mut ui = UiFrame::new(r.width, r.height, 1.0, hover.0, hover.1);
        ui.build(&r.font, mode, &ctx);
        let t0 = Instant::now();
        let path = dir.join(name);
        r.render_to_png(w, t, s, cfg, eye, look, vm, &ui.verts, &path);
        println!("[capture] {} ({:.1} ms)", path.display(), t0.elapsed().as_secs_f32() * 1000.0);
    };

    // Pre-step particles so snowfall, breath steam & exhaust appear naturally!
    let idle = InputState::default();
    for _ in 0..45 {
        step_simulation(world, tracks, state, &idle, 1.0 / 30.0);
    }

    // Save clean Slot 1 (WNT4 compact format!)
    let slot1 = Path::new("saves/evening_avenue.bin");
    let b1 = save_world(slot1, "Вечерний проспект", world, tracks, state).expect("save slot 1");
    println!("[save-check] Slot 1 WNT4: {} bytes", b1);

    let menu_eye = Vec3::new(142.0, 14.5, 174.0);
    let menu_look = Vec3::new(146.0, 10.5, 92.0);

    // 1. Main Menu
    settings.time_of_day = TimeOfDay::Dusk;
    settings.filter_mode = FilterMode::Cinematic;
    state.time_of_day = settings.time_of_day;
    state.filter_mode = settings.filter_mode;
    snap("01_menu_main.png", menu_eye, menu_look, false, ScreenMode::MainMenu, (180.0, 318.0), world, tracks, state, settings, renderer);

    // 2. Play Submenu
    snap("02_menu_play.png", menu_eye, menu_look, false, ScreenMode::PlayMenu, (180.0, 310.0), world, tracks, state, settings, renderer);

    // 3. Pause Menu (with new Controls button!)
    snap("04_pause_menu.png", menu_eye, menu_look, false, ScreenMode::Paused, (640.0, 260.0), world, tracks, state, settings, renderer);

    // 4. Settings Menu (with Snow, Auto-Cycle, VSync, FPS toggles!)
    snap("05_pause_settings.png", menu_eye, menu_look, false, ScreenMode::Settings { from_pause: true }, (960.0, 232.0), world, tracks, state, settings, renderer);

    // 5. Hero Street View — Clean HUD + Separate Viewmodel Pass Pistol + Falling Snow + Powerlines!
    state.player.active_tool = ToolKind::Pistol;
    state.player.pos = Vec3::new(150.0, 2.0, 168.0);
    state.player.cam_y_smooth = 3.62;
    snap(
        "06_street_pistol_viewmodel.png",
        Vec3::new(150.0, 3.62, 168.0),
        Vec3::new(136.0, 8.2, 92.0),
        true,
        ScreenMode::Playing,
        (0.0, 0.0),
        world, tracks, state, settings, renderer,
    );

    // 6. Aerial Day Overview — Complete Curbs, Clean Intersections, Mountain Ring, 1x1m Snow Hills!
    settings.time_of_day = TimeOfDay::Day;
    settings.filter_mode = FilterMode::Crisp;
    state.time_of_day = settings.time_of_day;
    state.filter_mode = settings.filter_mode;
    snap(
        "07_overview_day.png",
        Vec3::new(260.0, 72.0, 250.0),
        Vec3::new(146.0, 8.0, 118.0),
        false,
        ScreenMode::Playing,
        (0.0, 0.0),
        world, tracks, state, settings, renderer,
    );

    // 7. Entrance Exterior + Icicles + Supermarket/Apartment Steps!
    settings.time_of_day = TimeOfDay::Dusk;
    settings.filter_mode = FilterMode::Cinematic;
    state.time_of_day = settings.time_of_day;
    state.filter_mode = settings.filter_mode;
    snap(
        "08_podiezd_exterior.png",
        Vec3::new(113.8, 3.85, 100.8),
        Vec3::new(111.25, 4.1, 93.6),
        false,
        ScreenMode::Playing,
        (0.0, 0.0),
        world, tracks, state, settings, renderer,
    );

    // 8. Fixed Подъезд Interior Lobby & Solid Supported Staircase + Unblocked Mailboxes & Elevator Doors!
    snap(
        "09_podiezd_interior.png",
        Vec3::new(111.25, 4.05, 93.3),
        Vec3::new(111.0, 4.25, 86.0),
        false,
        ScreenMode::Playing,
        (0.0, 0.0),
        world, tracks, state, settings, renderer,
    );

    // 9. Balanced Furnished Apartment Interior (no blown-out whitewash!) + Fixed Shotgun Left Arm!
    state.player.active_tool = ToolKind::Shotgun;
    state.player.pos = Vec3::new(177.2, 2.5, 87.2);
    state.player.cam_y_smooth = 4.12;
    snap(
        "10_apartment_shotgun.png",
        Vec3::new(177.2, 4.12, 87.2),
        Vec3::new(173.4, 3.55, 92.6),
        true,
        ScreenMode::Playing,
        (0.0, 0.0),
        world, tracks, state, settings, renderer,
    );

    // 10. Supermarket Steps, Double Doors, Fuel Barrels & Garages!
    snap(
        "15_supermarket_and_steps.png",
        Vec3::new(124.5, 4.0, 141.0),
        Vec3::new(115.0, 3.6, 128.0),
        false,
        ScreenMode::Playing,
        (0.0, 0.0),
        world, tracks, state, settings, renderer,
    );

    // 11. Teardown-style Bullet Holes, Chain-Reaction Barrel Explosion, Debris & Broken Door!
    let shot_targets = [
        Vec3::new(47.2, 3.4, 99.9),
        Vec3::new(48.0, 3.7, 99.9),
        Vec3::new(48.8, 3.2, 99.9),
        Vec3::new(49.5, 3.8, 99.9),
    ];
    for tgt in shot_targets {
        let removed = world.carve_sphere(tgt, 0.28, 2, false);
        for (idx, (wp, mat_id)) in removed.into_iter().enumerate() {
            if idx % 2 == 0 {
                let id = state.alloc_id();
                let mut o = PhysObject::new(id, PartKind::Debris, wp, Vec3::splat(0.0625), Mat::from_u8(mat_id));
                o.vel = Vec3::new((idx as f32 % 5.0 - 2.0) * 0.7, 1.4, 2.2 + (idx as f32 % 3.0) * 0.5);
                o.ang_vel = Vec3::new(6.0, -5.0, 4.0);
                state.objects.push(o);
            }
        }
    }
    if let Some(ni) = state.npcs.iter().position(|n| n.alive && n.pos.x < 60.0) {
        shatter_npc(world, tracks, state, ni, Vec3::new(4.2, 2.4, 3.8));
    }
    let drop_id = state.alloc_id();
    let mut dp = PhysObject::new(drop_id, PartKind::DroppedPistol, Vec3::new(47.5, 2.12, 102.6), Vec3::new(0.06, 0.08, 0.16), Mat::MetalDark);
    dp.rot = Quat::from_rotation_z(1.45) * Quat::from_rotation_y(0.6);
    dp.sleeping = true;
    dp.sleep_timer = 5.0;
    dp.ammo = 42;
    state.objects.push(dp);
    detonate_explosion(world, tracks, state, Vec3::new(45.5, 3.2, 100.2), 1.35);
    for _ in 0..42 {
        step_simulation(world, tracks, state, &idle, 1.0 / 30.0);
    }

    let slot2 = Path::new("saves/dom12_aftermath.bin");
    let bytes = save_world(slot2, "У дома 12 · После взрыва", world, tracks, state).expect("save slot 2");
    let before_deltas = world.modified_count;
    let before_objs = state.objects.len();
    world.restore_base();
    tracks.clear();
    state.objects.clear();
    load_world(slot2, world, tracks, state).expect("load slot 2");
    println!(
        "[persistence-check] WNT4 saved {} bytes | deltas {} == {} | objects {} == {}",
        bytes, before_deltas, world.modified_count, before_objs, state.objects.len()
    );

    // Save Selector showing rename/delete icons + crisp Russian titles!
    snap("03_menu_saves.png", menu_eye, menu_look, false, ScreenMode::SaveSelect { from_pause: false }, (640.0, 224.0), world, tracks, state, settings, renderer);

    snap(
        "11_bullets_and_destruction.png",
        Vec3::new(50.8, 3.85, 106.4),
        Vec3::new(46.8, 3.1, 99.8),
        false,
        ScreenMode::Playing,
        (0.0, 0.0),
        world, tracks, state, settings, renderer,
    );

    // 12. Tire Tracks, Crosswalk Wear & Footprints
    let car_id = state.vehicles[0].id;
    state.player.in_vehicle = Some(car_id);
    for step in 0..56 {
        let input = InputState {
            forward: step < 48,
            right: step > 18 && step < 32,
            left: step >= 32 && step < 46,
            jump: step > 25 && step < 33,
            sprint: step > 6 && step < 20,
            ..Default::default()
        };
        step_simulation(world, tracks, state, &input, 1.0 / 30.0);
    }
    state.player.in_vehicle = None;
    for i in 0..16 {
        let z = 148.0 - i as f32 * 0.6;
        let x = 142.0 + (i as f32 * 0.25).sin() * 0.35;
        tracks.stamp_footprint(x, z, 0.1, i % 2 == 0);
    }
    snap(
        "12_tire_tracks.png",
        Vec3::new(131.0, 6.2, 161.0),
        Vec3::new(146.5, 2.0, 152.0),
        false,
        ScreenMode::Playing,
        (0.0, 0.0),
        world, tracks, state, settings, renderer,
    );

    // 13. Night + Raw NO FILTER (Aurora Borealis, crisp spherical stars, Café 24 neon, true dual headlights!)
    settings.time_of_day = TimeOfDay::Night;
    settings.filter_mode = FilterMode::Raw;
    state.time_of_day = settings.time_of_day;
    state.filter_mode = settings.filter_mode;
    snap(
        "13_night_nofilter.png",
        Vec3::new(160.0, 5.2, 164.0),
        Vec3::new(182.0, 10.5, 110.0),
        false,
        ScreenMode::Playing,
        (0.0, 0.0),
        world, tracks, state, settings, renderer,
    );

    // 14. Valley Border Hills + Fixed Inward-Facing Barrier + Mountain Horizon!
    settings.time_of_day = TimeOfDay::Dusk;
    settings.filter_mode = FilterMode::Cinematic;
    state.time_of_day = settings.time_of_day;
    state.filter_mode = settings.filter_mode;
    snap(
        "14_valley_border_hills.png",
        Vec3::new(248.0, 7.2, 152.0),
        Vec3::new(294.0, 6.5, 152.0),
        false,
        ScreenMode::Playing,
        (0.0, 0.0),
        world, tracks, state, settings, renderer,
    );

    // 16. Sandbox Spawner Menu cleanly framing the frozen pond, garlands, snowman & gazebo!
    snap(
        "16_sandbox_and_park.png",
        Vec3::new(112.0, 6.2, 174.0),
        Vec3::new(126.0, 3.0, 206.0),
        false,
        ScreenMode::Sandbox,
        (640.0, 260.0),
        world, tracks, state, settings, renderer,
    );

    // 17. Rotated South-Facing Cottage with porch steps, closed gables & chimney smoke!
    snap(
        "17_cottage_exterior.png",
        Vec3::new(249.5, 5.2, 232.0),
        Vec3::new(250.0, 5.8, 212.0),
        false,
        ScreenMode::Playing,
        (0.0, 0.0),
        world, tracks, state, settings, renderer,
    );
}
