mod entities;
mod math;
mod mesh_dynamic;
mod mesher;
mod physics;
mod renderer;
mod save;
mod screenshots;
mod settings;
mod tracks;
mod ui;
mod voxel;
mod world_gen;

use entities::{FilterMode, GameState, NpcFigure, PartKind, PhysObject, Player, TimeOfDay, ToolKind, Vehicle};
use glam::Vec3;
use math::camera_forward;
use physics::{step_simulation, InputState};
use renderer::Renderer;
use save::{default_save_name_now, delete_save, list_saves, load_world, new_slot_path, rename_save, save_world, SaveEntry};
use screenshots::capture_showcase_suite;
use settings::GraphicsSettings;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tracks::TrackMap;
use ui::{ScreenMode, SliderId, SpawnKind, UiAction, UiContext, UiFrame};
use voxel::{Mat, VoxelWorld};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{DeviceEvent, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, NamedKey, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};
use world_gen::generate_winter_town;

const FIXED_DT: f32 = 1.0 / 60.0;

fn empty_state() -> GameState {
    GameState {
        player: Player::new(Vec3::new(150.0, 2.0, 168.0), -0.32),
        vehicles: Vec::new(),
        doors: Vec::new(),
        npcs: Vec::new(),
        objects: Vec::new(),
        projectiles: Vec::new(),
        static_lights: Vec::new(),
        flashes: Vec::new(),
        particles: Vec::new(),
        time_of_day: TimeOfDay::Dusk,
        filter_mode: FilterMode::Cinematic,
        auto_cycle_time: false,
        time_cycle_t: 0.62,
        snow_intensity: 0.75,
        slow_mo: false,
        photo_mode: false,
        photo_pos: Vec3::new(150.0, 4.0, 168.0),
        photo_yaw: -0.32,
        photo_pitch: 0.0,
        time: 0.0,
        next_id: 1,
        toast: String::new(),
        toast_timer: 0.0,
        screen_shake: 0.0,
    }
}

#[cfg(test)]
pub fn init_world_for_test() -> GameState {
    empty_state()
}

fn init_world() -> (VoxelWorld, TrackMap, GameState) {
    let mut world = VoxelWorld::new_empty();
    let tracks = TrackMap::new();
    let mut state = empty_state();
    generate_winter_town(&mut world, &mut state);
    (world, tracks, state)
}

fn menu_camera(time: f32) -> (Vec3, Vec3) {
    let sway = (time * 0.14).sin();
    let eye = Vec3::new(142.0 + sway * 12.0, 14.5 + (time * 0.09).cos() * 1.4, 174.0 + (time * 0.11).cos() * 5.0);
    let look = Vec3::new(146.0 + sway * 3.0, 10.5, 92.0);
    (eye, (look - eye).normalize())
}

struct App {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    world: VoxelWorld,
    tracks: TrackMap,
    state: GameState,
    settings: GraphicsSettings,
    settings_dirty: bool,
    mode: ScreenMode,
    saves: Vec<SaveEntry>,
    save_scroll: usize,
    renaming: Option<(PathBuf, String)>,
    current_save_path: Option<PathBuf>,
    current_save_name: String,
    input: InputState,
    mouse_locked: bool,
    skip_next_cursor_delta: bool,
    mouse_x: f32,
    mouse_y: f32,
    got_raw_motion: bool,
    mouse_down_ui: bool,
    active_slider: Option<SliderId>,
    last_ui: Option<UiFrame>,
    save_flash: f32,
    save_ok: bool,
    sim_accum: f32,
    last_frame: Instant,
    fps_smooth: f32,
    dpi_scale: f32,
}

impl App {
    fn new(start_in_game: bool) -> Self {
        let settings = GraphicsSettings::load();
        let (world, tracks, mut state) = init_world();
        state.time_of_day = settings.time_of_day;
        state.filter_mode = settings.filter_mode;
        state.auto_cycle_time = settings.auto_cycle;
        state.time_cycle_t = settings.time_of_day.default_cycle_t();
        state.snow_intensity = if settings.snow_enabled { 0.85 } else { 0.0 };
        let saves = list_saves();
        Self {
            window: None,
            renderer: None,
            world,
            tracks,
            state,
            settings,
            settings_dirty: false,
            mode: if start_in_game { ScreenMode::Playing } else { ScreenMode::MainMenu },
            saves,
            save_scroll: 0,
            renaming: None,
            current_save_path: None,
            current_save_name: default_save_name_now(),
            input: InputState::default(),
            mouse_locked: false,
            skip_next_cursor_delta: false,
            mouse_x: 0.0,
            mouse_y: 0.0,
            got_raw_motion: false,
            mouse_down_ui: false,
            active_slider: None,
            last_ui: None,
            save_flash: 0.0,
            save_ok: true,
            sim_accum: 0.0,
            last_frame: Instant::now(),
            fps_smooth: 60.0,
            dpi_scale: 1.0,
        }
    }

    fn flush_settings(&mut self) {
        if self.settings_dirty {
            self.settings.save();
            self.settings_dirty = false;
        }
    }

    fn set_mouse_lock(&mut self, lock: bool) {
        if let Some(ref w) = self.window {
            if lock {
                if w.set_cursor_grab(CursorGrabMode::Locked).is_err() {
                    let _ = w.set_cursor_grab(CursorGrabMode::Confined);
                }
                let sz = w.inner_size();
                let cx = sz.width as f64 * 0.5;
                let cy = sz.height as f64 * 0.5;
                let _ = w.set_cursor_position(PhysicalPosition::new(cx, cy));
                self.mouse_x = cx as f32;
                self.mouse_y = cy as f32;
                self.got_raw_motion = false;
                self.skip_next_cursor_delta = true;
                w.set_cursor_visible(false);
            } else {
                let _ = w.set_cursor_grab(CursorGrabMode::None);
                w.set_cursor_visible(true);
            }
            self.mouse_locked = lock;
        }
    }

    fn apply_mouse_look(&mut self, dx: f32, dy: f32) {
        let sens = 0.0022 * self.settings.mouse_sens;
        if self.state.photo_mode {
            self.state.photo_yaw += dx * sens;
            self.state.photo_pitch = (self.state.photo_pitch - dy * sens).clamp(-1.45, 1.45);
            return;
        }
        self.state.player.yaw += dx * sens;
        self.state.player.pitch = (self.state.player.pitch - dy * sens).clamp(-1.45, 1.45);
        self.state.player.sway_x = (self.state.player.sway_x - dx * 0.00028 * self.settings.mouse_sens).clamp(-0.045, 0.045);
        self.state.player.sway_y = (self.state.player.sway_y + dy * 0.00024 * self.settings.mouse_sens).clamp(-0.038, 0.038);
    }

    fn do_save(&mut self) {
        let path = self.current_save_path.clone().unwrap_or_else(|| {
            let p = new_slot_path("save");
            self.current_save_path = Some(p.clone());
            p
        });
        if self.current_save_name.is_empty() {
            self.current_save_name = default_save_name_now();
        }
        match save_world(&path, &self.current_save_name, &self.world, &self.tracks, &self.state) {
            Ok(_) => {
                self.save_ok = true;
                self.save_flash = 1.6;
                self.saves = list_saves();
            }
            Err(_) => {
                self.save_ok = false;
                self.save_flash = 2.2;
            }
        }
    }

    fn spawn_sandbox_entity(&mut self, kind: SpawnKind) {
        let eye = self.state.player.eye_pos();
        let fwd = camera_forward(self.state.player.yaw, self.state.player.pitch * 0.25);
        let base = self.world.raycast(eye, fwd, 5.0, false).map_or(eye + fwd * 3.6, |h| h.pos - fwd * 1.2);
        let gy = self.world.ground_height_at(base.x, base.z, base.y + 1.0);
        let pos = Vec3::new(base.x, gy, base.z);
        let id = self.state.alloc_id();
        match kind {
            SpawnKind::Car => {
                let colors = [Mat::PaintTeal, Mat::PaintRed, Mat::PaintYellow, Mat::PaintOrange, Mat::PaintWhite, Mat::MetalGreen];
                let mat = colors[self.state.vehicles.len() % colors.len()];
                self.state.vehicles.push(Vehicle::new(id, pos, self.state.player.yaw, mat, self.state.vehicles.len() % 2 == 1, true));
            }
            SpawnKind::FuelBarrel => {
                let mut o = PhysObject::new(id, PartKind::FuelBarrel, pos + Vec3::Y * 0.48, Vec3::new(0.29, 0.45, 0.29), Mat::PaintRed);
                o.vel = Vec3::Y * 0.4;
                self.state.objects.push(o);
            }
            SpawnKind::Crate => {
                let mut o = PhysObject::new(id, PartKind::Crate, pos + Vec3::Y * 0.34, Vec3::splat(0.30), Mat::WoodCrate);
                o.vel = Vec3::Y * 0.4;
                self.state.objects.push(o);
            }
            SpawnKind::AmmoBox => {
                self.state.objects.push(PhysObject::new(id, PartKind::AmmoBox, pos + Vec3::Y * 0.20, Vec3::new(0.24, 0.16, 0.18), Mat::MetalGreen));
            }
            SpawnKind::Dummy => {
                self.state.npcs.push(NpcFigure {
                    id,
                    pos,
                    yaw: self.state.player.yaw + std::f32::consts::PI,
                    coat_mat: Mat::CoatBurgundy,
                    hat_mat: Mat::FabricBeige,
                    pants_mat: Mat::FabricCharcoal,
                    alive: true,
                    idle_phase: self.state.time,
                });
            }
        }
    }

    fn toggle_photo_mode(&mut self) {
        self.state.photo_mode = !self.state.photo_mode;
        if self.state.photo_mode {
            let (eye, _, _) = Renderer::active_camera(&self.world, &self.state);
            self.state.photo_pos = eye;
            self.state.photo_yaw = self.state.player.yaw;
            self.state.photo_pitch = self.state.player.pitch;
        }
    }

    fn step_photo_camera(&mut self, dt: f32) {
        let fwd = camera_forward(self.state.photo_yaw, self.state.photo_pitch);
        let rgt = Vec3::new(self.state.photo_yaw.cos(), 0.0, self.state.photo_yaw.sin());
        let mut wish = Vec3::ZERO;
        if self.input.forward { wish += fwd; }
        if self.input.backward { wish -= fwd; }
        if self.input.right { wish += rgt; }
        if self.input.left { wish -= rgt; }
        if self.input.jump { wish += Vec3::Y; }
        if self.input.crouch { wish -= Vec3::Y; }
        let spd = if self.input.sprint { 22.0 } else { 8.5 };
        if wish.length_squared() > 0.01 {
            self.state.photo_pos += wish.normalize() * spd * dt;
        }
    }

    fn apply_action(&mut self, action: UiAction, event_loop: &ActiveEventLoop) {
        match action {
            UiAction::OpenPlayMenu => {
                self.saves = list_saves();
                self.mode = ScreenMode::PlayMenu;
            }
            UiAction::OpenSaveSelect { from_pause } => {
                self.saves = list_saves();
                self.save_scroll = 0;
                self.renaming = None;
                self.mode = ScreenMode::SaveSelect { from_pause };
            }
            UiAction::StartNewGame => {
                let (world, tracks, mut state) = init_world();
                state.time_of_day = self.settings.time_of_day;
                state.filter_mode = self.settings.filter_mode;
                state.auto_cycle_time = self.settings.auto_cycle;
                state.time_cycle_t = self.settings.time_of_day.default_cycle_t();
                state.snow_intensity = if self.settings.snow_enabled { 0.85 } else { 0.0 };
                self.world = world;
                self.tracks = tracks;
                self.state = state;
                self.current_save_path = None;
                self.current_save_name = default_save_name_now();
                self.mode = ScreenMode::Playing;
                self.set_mouse_lock(true);
            }
            UiAction::LoadSave(path) => {
                if self.renaming.is_some() {
                    return;
                }
                if let Ok(name) = load_world(&path, &mut self.world, &mut self.tracks, &mut self.state) {
                    self.current_save_path = Some(path);
                    self.current_save_name = name;
                    // H16 fix: DO NOT overwrite state.time_of_day / state.filter_mode with settings.*!
                    self.state.photo_mode = false;
                    self.mode = ScreenMode::Playing;
                    self.set_mouse_lock(true);
                }
            }
            UiAction::DeleteSave(path) => {
                let _ = delete_save(&path);
                if self.current_save_path.as_ref() == Some(&path) {
                    self.current_save_path = None;
                }
                self.renaming = None;
                self.saves = list_saves();
            }
            UiAction::BeginRenameSave(path, cur_name) => {
                self.renaming = Some((path, cur_name));
            }
            UiAction::ScrollSaves(delta) => {
                let max_s = self.saves.len().saturating_sub(4);
                self.save_scroll = (self.save_scroll as i32 + delta).clamp(0, max_s as i32) as usize;
            }
            UiAction::SaveCurrentGame => self.do_save(),
            UiAction::ResumeGame => {
                self.flush_settings();
                self.mode = ScreenMode::Playing;
                self.set_mouse_lock(true);
            }
            UiAction::OpenSettings { from_pause } => {
                self.mode = ScreenMode::Settings { from_pause };
            }
            UiAction::OpenControls { from_pause } => {
                self.mode = ScreenMode::Controls { from_pause };
            }
            UiAction::GoMainMenu => {
                self.flush_settings();
                self.saves = list_saves();
                self.state.photo_mode = false;
                self.mode = ScreenMode::MainMenu;
                self.set_mouse_lock(false);
            }
            UiAction::Back => {
                self.flush_settings();
                self.renaming = None;
                self.mode = match self.mode {
                    ScreenMode::PlayMenu => ScreenMode::MainMenu,
                    ScreenMode::SaveSelect { from_pause: true } => ScreenMode::Paused,
                    ScreenMode::SaveSelect { from_pause: false } => ScreenMode::PlayMenu,
                    ScreenMode::Settings { from_pause: true } => ScreenMode::Paused,
                    ScreenMode::Settings { from_pause: false } => ScreenMode::MainMenu,
                    ScreenMode::Controls { from_pause: true } => ScreenMode::Paused,
                    ScreenMode::Controls { from_pause: false } => ScreenMode::MainMenu,
                    other => other,
                };
            }
            UiAction::Quit => {
                self.flush_settings();
                event_loop.exit();
            }
            UiAction::SetTimeOfDay(t) => {
                self.settings.time_of_day = t;
                self.settings.auto_cycle = false;
                self.state.time_of_day = t;
                self.state.auto_cycle_time = false;
                self.state.time_cycle_t = t.default_cycle_t();
                self.settings.save();
            }
            UiAction::SetFilter(f) => {
                self.settings.filter_mode = f;
                self.state.filter_mode = f;
                self.settings.save();
            }
            UiAction::SetShadowQuality(q) => {
                self.settings.shadow_quality = q.min(3);
                self.settings.save();
            }
            UiAction::ToggleSnow => {
                self.settings.snow_enabled = !self.settings.snow_enabled;
                self.state.snow_intensity = if self.settings.snow_enabled { 0.85 } else { 0.0 };
                self.settings.save();
            }
            UiAction::ToggleAutoCycle => {
                self.settings.auto_cycle = !self.settings.auto_cycle;
                self.state.auto_cycle_time = self.settings.auto_cycle;
                self.settings.save();
            }
            UiAction::ToggleVsync => {
                self.settings.vsync = !self.settings.vsync;
                self.settings.save();
            }
            UiAction::ToggleFps => {
                self.settings.show_fps = !self.settings.show_fps;
                self.settings.save();
            }
            UiAction::ToggleSlowMo => self.state.slow_mo = !self.state.slow_mo,
            UiAction::TogglePhotoMode => {
                self.toggle_photo_mode();
                self.mode = ScreenMode::Playing;
                self.set_mouse_lock(true);
            }
            UiAction::SpawnEntity(sk) => {
                self.spawn_sandbox_entity(sk);
                self.mode = ScreenMode::Playing;
                self.set_mouse_lock(true);
            }
            UiAction::ResetSettings => {
                self.settings = GraphicsSettings::default();
                self.state.time_of_day = self.settings.time_of_day;
                self.state.filter_mode = self.settings.filter_mode;
                self.state.auto_cycle_time = self.settings.auto_cycle;
                self.state.snow_intensity = 0.85;
                self.settings.save();
            }
            UiAction::SetSlider(id, val) => {
                self.apply_slider(id, val);
                self.active_slider = Some(id);
            }
        }
    }

    fn apply_slider(&mut self, id: SliderId, val: f32) {
        match id {
            SliderId::DrawDistance => self.settings.draw_distance = val.clamp(60.0, 360.0),
            SliderId::Bloom => self.settings.bloom_strength = val.clamp(0.0, 1.0),
            SliderId::Exposure => self.settings.exposure = val.clamp(0.5, 2.0),
            SliderId::Contrast => self.settings.contrast = val.clamp(0.7, 1.5),
            SliderId::Saturation => self.settings.saturation = val.clamp(0.0, 1.6),
            SliderId::FogDensity => self.settings.fog_density = val.clamp(0.0, 0.025),
            SliderId::Vignette => self.settings.vignette = val.clamp(0.0, 0.6),
            SliderId::Fov => self.settings.fov_deg = val.clamp(55.0, 105.0),
            SliderId::MouseSens => self.settings.mouse_sens = val.clamp(0.2, 3.0),
        }
        // Medium #15 fix: debounce disk writes until mouse release / leaving menu!
        self.settings_dirty = true;
    }

    fn take_screenshot(&mut self) {
        if let Some(ref mut r) = self.renderer {
            let (eye, fwd, inc_vm) = if matches!(
                self.mode,
                ScreenMode::MainMenu | ScreenMode::PlayMenu | ScreenMode::SaveSelect { from_pause: false } | ScreenMode::Settings { from_pause: false } | ScreenMode::Controls { from_pause: false }
            ) {
                let (e, f) = menu_camera(self.state.time);
                (e, f, false)
            } else {
                Renderer::active_camera(&self.world, &self.state)
            };
            let ctx = UiContext {
                settings: &self.settings,
                saves: &self.saves,
                save_scroll: self.save_scroll,
                renaming: self.renaming.as_ref().map(|(p, s)| (p, s.as_str())),
                in_vehicle: self.state.player.in_vehicle.is_some(),
                photo_mode: self.state.photo_mode,
                slow_mo: self.state.slow_mo,
                auto_cycle: self.state.auto_cycle_time,
                fps: self.fps_smooth,
                save_flash: self.save_flash,
                save_ok: self.save_ok,
            };
            let mut ui = UiFrame::new(r.width, r.height, self.dpi_scale, self.mouse_x, self.mouse_y);
            ui.build(&r.font, self.mode, &ctx);
            let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
            let path = std::path::Path::new("screenshots").join(format!("live_{}.png", ts));
            r.render_to_png(&mut self.world, &mut self.tracks, &self.state, &self.settings, eye, eye + fwd * 10.0, inc_vm, &ui.verts, &path);
        }
    }

    fn handle_key(&mut self, code: KeyCode, logical: &winit::keyboard::Key, pressed: bool, repeat: bool) {
        // Inline save rename text input!
        if pressed && self.renaming.is_some() {
            match logical {
                winit::keyboard::Key::Named(NamedKey::Escape) => {
                    self.renaming = None;
                }
                winit::keyboard::Key::Named(NamedKey::Enter) => {
                    if let Some((path, new_name)) = self.renaming.take() {
                        if !new_name.trim().is_empty() {
                            let _ = rename_save(&path, &new_name);
                            if self.current_save_path.as_ref() == Some(&path) {
                                self.current_save_name = new_name.trim().to_string();
                            }
                            self.saves = list_saves();
                        }
                    }
                }
                winit::keyboard::Key::Named(NamedKey::Backspace) => {
                    if let Some((_, ref mut s)) = self.renaming {
                        s.pop();
                    }
                }
                winit::keyboard::Key::Character(txt) => {
                    if let Some((_, ref mut s)) = self.renaming {
                        if s.len() + txt.len() <= 80 {
                            s.push_str(txt);
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        // F12 screenshot works in ALL modes!
        if pressed && !repeat && code == KeyCode::F12 {
            self.take_screenshot();
            return;
        }

        if pressed && !repeat && code == KeyCode::Escape {
            // Medium #24 fix: always release active slider state on Esc!
            self.mouse_down_ui = false;
            self.active_slider = None;
            self.flush_settings();
            match self.mode {
                ScreenMode::Playing => {
                    if self.state.photo_mode {
                        self.state.photo_mode = false;
                    } else {
                        self.mode = ScreenMode::Paused;
                        self.set_mouse_lock(false);
                        self.input = InputState::default();
                    }
                }
                ScreenMode::Paused | ScreenMode::Sandbox => {
                    self.mode = ScreenMode::Playing;
                    self.set_mouse_lock(true);
                }
                ScreenMode::PlayMenu => self.mode = ScreenMode::MainMenu,
                ScreenMode::SaveSelect { from_pause: true }
                | ScreenMode::Settings { from_pause: true }
                | ScreenMode::Controls { from_pause: true } => self.mode = ScreenMode::Paused,
                ScreenMode::SaveSelect { from_pause: false } => self.mode = ScreenMode::PlayMenu,
                ScreenMode::Settings { from_pause: false }
                | ScreenMode::Controls { from_pause: false } => self.mode = ScreenMode::MainMenu,
                ScreenMode::MainMenu => {}
            }
            return;
        }

        if pressed && !repeat && code == KeyCode::Tab && matches!(self.mode, ScreenMode::Playing | ScreenMode::Sandbox) {
            if self.mode == ScreenMode::Playing {
                self.mode = ScreenMode::Sandbox;
                self.set_mouse_lock(false);
                self.input = InputState::default();
            } else {
                self.mode = ScreenMode::Playing;
                self.set_mouse_lock(true);
            }
            return;
        }

        if pressed && !repeat && code == KeyCode::F1 && matches!(self.mode, ScreenMode::Playing | ScreenMode::Paused) {
            self.mode = ScreenMode::Controls { from_pause: true };
            self.set_mouse_lock(false);
            self.input = InputState::default();
            return;
        }

        if self.mode != ScreenMode::Playing {
            return;
        }

        match code {
            KeyCode::KeyW => self.input.forward = pressed,
            KeyCode::KeyS => self.input.backward = pressed,
            KeyCode::KeyA => self.input.left = pressed,
            KeyCode::KeyD => self.input.right = pressed,
            KeyCode::Space => self.input.jump = pressed,
            KeyCode::ShiftLeft | KeyCode::ShiftRight => self.input.sprint = pressed,
            KeyCode::ControlLeft | KeyCode::KeyC => self.input.crouch = pressed,
            KeyCode::ArrowLeft => self.input.turn_left = pressed,
            KeyCode::ArrowRight => self.input.turn_right = pressed,
            _ => {}
        }

        if !pressed || repeat {
            return;
        }
        match code {
            KeyCode::F10 => self.toggle_photo_mode(),
            KeyCode::KeyE => self.input.interact_pressed = true,
            KeyCode::KeyG => self.input.drop_pressed = true,
            KeyCode::KeyR => self.input.detonate_pressed = true,
            KeyCode::KeyF => {
                if let Some(vid) = self.state.player.in_vehicle {
                    if let Some(v) = self.state.vehicles.iter_mut().find(|v| v.id == vid) {
                        if !v.wrecked {
                            v.headlights_on = !v.headlights_on;
                        }
                    }
                } else {
                    self.state.player.flashlight_on = !self.state.player.flashlight_on;
                }
            }
            KeyCode::Digit1 => self.select_tool(0),
            KeyCode::Digit2 => self.select_tool(1),
            KeyCode::Digit3 => self.select_tool(2),
            KeyCode::Digit4 => self.select_tool(3),
            KeyCode::Digit5 => self.select_tool(4),
            KeyCode::KeyQ => self.cycle_tool(1),
            KeyCode::KeyT => {
                let next = self.state.time_of_day.next();
                self.state.time_of_day = next;
                self.state.auto_cycle_time = false;
                self.state.time_cycle_t = next.default_cycle_t();
                self.settings.time_of_day = next;
                self.settings.auto_cycle = false;
                self.settings.save();
            }
            KeyCode::KeyV => {
                let next = self.state.filter_mode.next();
                self.state.filter_mode = next;
                self.settings.filter_mode = next;
                self.settings.save();
            }
            KeyCode::F5 => self.do_save(),
            KeyCode::F9 => {
                if let Some(path) = self.current_save_path.clone().or_else(|| self.saves.first().map(|s| s.path.clone())) {
                    if let Ok(name) = load_world(&path, &mut self.world, &mut self.tracks, &mut self.state) {
                        self.current_save_path = Some(path);
                        self.current_save_name = name;
                    }
                }
            }
            _ => {}
        }
    }

    fn select_tool(&mut self, idx: usize) {
        if self.state.player.owned_tools[idx] {
            self.state.player.active_tool = ToolKind::from_u8(idx as u8);
            self.state.player.weapon_kick = 0.28;
        }
    }

    fn cycle_tool(&mut self, dir: i32) {
        let mut idx = self.state.player.active_tool as i32;
        for _ in 0..5 {
            idx = (idx + dir).rem_euclid(5);
            if self.state.player.owned_tools[idx as usize] {
                self.select_tool(idx as usize);
                break;
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("WINTER")
            .with_inner_size(LogicalSize::new(1280.0, 720.0));
        let win = Arc::new(event_loop.create_window(attrs).expect("create window"));
        self.dpi_scale = win.scale_factor() as f32;
        let size = win.inner_size();
        let rend = Renderer::new(Some(win.clone()), size.width.max(1), size.height.max(1), self.settings.vsync);
        self.window = Some(win);
        self.renderer = Some(rend);
        if self.mode == ScreenMode::Playing {
            self.set_mouse_lock(true);
        }
        self.last_frame = Instant::now();
    }

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _id: winit::event::DeviceId, event: DeviceEvent) {
        if self.mode != ScreenMode::Playing || !self.mouse_locked {
            return;
        }
        if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event {
            if dx.abs() > 0.01 || dy.abs() > 0.01 {
                self.got_raw_motion = true;
                self.apply_mouse_look(dx as f32, dy as f32);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.flush_settings();
                event_loop.exit();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.dpi_scale = scale_factor as f32;
            }
            // H19 fix: losing focus releases cursor, clears input & pauses game!
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.input = InputState::default();
                    self.mouse_down_ui = false;
                    self.active_slider = None;
                    if self.mode == ScreenMode::Playing {
                        self.set_mouse_lock(false);
                        self.mode = ScreenMode::Paused;
                    }
                }
            }
            WindowEvent::Resized(sz) => {
                if let Some(ref mut r) = self.renderer {
                    r.resize(sz.width, sz.height);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let nx = position.x as f32;
                let ny = position.y as f32;
                if self.mode == ScreenMode::Playing && self.mouse_locked && !self.got_raw_motion {
                    if self.skip_next_cursor_delta {
                        self.skip_next_cursor_delta = false;
                        self.mouse_x = nx;
                        self.mouse_y = ny;
                        return;
                    }
                    let dx = nx - self.mouse_x;
                    let dy = ny - self.mouse_y;
                    if dx.abs() > 0.01 || dy.abs() > 0.01 {
                        self.apply_mouse_look(dx, dy);
                    }
                    if let Some(ref w) = self.window {
                        let sz = w.inner_size();
                        let cx = sz.width as f64 * 0.5;
                        let cy = sz.height as f64 * 0.5;
                        if (nx - cx as f32).abs() > 80.0 || (ny - cy as f32).abs() > 80.0 {
                            let _ = w.set_cursor_position(PhysicalPosition::new(cx, cy));
                            self.mouse_x = cx as f32;
                            self.mouse_y = cy as f32;
                            self.skip_next_cursor_delta = true;
                            return;
                        }
                    }
                }
                self.mouse_x = nx;
                self.mouse_y = ny;
                if self.mouse_down_ui {
                    if let (Some(sl), Some(ref ui)) = (self.active_slider, &self.last_ui) {
                        if let Some(val) = ui.hit_slider(self.mouse_x, self.mouse_y, sl) {
                            self.apply_slider(sl, val);
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.handle_key(code, &event.logical_key, event.state == ElementState::Pressed, event.repeat);
                }
            }
            WindowEvent::MouseInput { button, state, .. } => {
                let pressed = state == ElementState::Pressed;
                if self.mode != ScreenMode::Playing {
                    if button == MouseButton::Left {
                        self.mouse_down_ui = pressed;
                        if pressed {
                            let hit = self.last_ui.as_ref().and_then(|u| u.hit_test(self.mouse_x, self.mouse_y));
                            if let Some(action) = hit {
                                self.apply_action(action, event_loop);
                            }
                        } else {
                            self.active_slider = None;
                            self.flush_settings();
                        }
                    }
                    return;
                }

                if button == MouseButton::Left {
                    if pressed && !self.mouse_locked {
                        self.set_mouse_lock(true);
                        return;
                    }
                    self.input.fire_held = pressed;
                    if pressed {
                        self.input.fire_pressed = true;
                    }
                } else if button == MouseButton::Right && pressed {
                    self.input.kick_pressed = true;
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 18.0,
                };
                if y.abs() < 0.05 {
                    return;
                }
                if let ScreenMode::SaveSelect { .. } = self.mode {
                    let max_s = self.saves.len().saturating_sub(4);
                    let dir = if y > 0.0 { -1 } else { 1 };
                    self.save_scroll = (self.save_scroll as i32 + dir).clamp(0, max_s as i32) as usize;
                    return;
                }
                if self.mode == ScreenMode::Playing {
                    self.cycle_tool(if y > 0.0 { -1 } else { 1 });
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f32().clamp(0.001, 0.05);
                self.last_frame = now;
                let inst_fps = 1.0 / dt.max(0.0005);
                self.fps_smooth = self.fps_smooth * 0.9 + inst_fps * 0.1;
                if self.save_flash > 0.0 {
                    self.save_flash = (self.save_flash - dt).max(0.0);
                }

                let is_menu_cam = matches!(
                    self.mode,
                    ScreenMode::MainMenu | ScreenMode::PlayMenu | ScreenMode::SaveSelect { from_pause: false } | ScreenMode::Settings { from_pause: false } | ScreenMode::Controls { from_pause: false }
                );
                if self.mode == ScreenMode::Playing {
                    if self.state.photo_mode {
                        self.step_photo_camera(dt);
                    } else {
                        // Medium #17 fix: fixed timestep accumulator (max 5 substeps!)
                        self.sim_accum = (self.sim_accum + dt).min(FIXED_DT * 5.0);
                        while self.sim_accum >= FIXED_DT {
                            step_simulation(&mut self.world, &mut self.tracks, &mut self.state, &self.input, FIXED_DT);
                            self.input.fire_pressed = false;
                            self.input.kick_pressed = false;
                            self.input.interact_pressed = false;
                            self.input.drop_pressed = false;
                            self.input.detonate_pressed = false;
                            self.sim_accum -= FIXED_DT;
                        }
                    }
                } else if is_menu_cam {
                    self.state.time += dt;
                }
                // Medium #18: Paused / Sandbox / pause-modals completely FREEZE state.time!

                if let Some(ref mut r) = self.renderer {
                    let (eye, fwd, inc_vm) = if is_menu_cam {
                        let (e, f) = menu_camera(self.state.time);
                        (e, f, false)
                    } else {
                        Renderer::active_camera(&self.world, &self.state)
                    };

                    let ctx = UiContext {
                        settings: &self.settings,
                        saves: &self.saves,
                        save_scroll: self.save_scroll,
                        renaming: self.renaming.as_ref().map(|(p, s)| (p, s.as_str())),
                        in_vehicle: self.state.player.in_vehicle.is_some(),
                        photo_mode: self.state.photo_mode,
                        slow_mo: self.state.slow_mo,
                        auto_cycle: self.state.auto_cycle_time,
                        fps: self.fps_smooth,
                        save_flash: self.save_flash,
                        save_ok: self.save_ok,
                    };
                    let mut ui = UiFrame::new(r.width, r.height, self.dpi_scale, self.mouse_x, self.mouse_y);
                    ui.build(&r.font, self.mode, &ctx);

                    match r.render_frame(&mut self.world, &mut self.tracks, &self.state, &self.settings, eye, fwd, inc_vm, &ui.verts) {
                        Ok(()) => {}
                        Err(wgpu::SurfaceError::Lost) => r.resize(r.width, r.height),
                        Err(wgpu::SurfaceError::OutOfMemory) => event_loop.exit(),
                        Err(_) => {}
                    }
                    self.last_ui = Some(ui);
                }

                // Low fix: throttle CPU in menus/pause (WaitUntil ~30 FPS instead of 100% spin!)
                if self.mode == ScreenMode::Playing {
                    event_loop.set_control_flow(ControlFlow::Poll);
                    if let Some(ref w) = self.window {
                        w.request_redraw();
                    }
                } else {
                    event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(33)));
                    if let Some(ref w) = self.window {
                        w.request_redraw();
                    }
                }
            }
            _ => {}
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--capture-screenshots") {
        println!("[winterengine] Running headless GPU screenshot capture suite (17 shots, 8 vox/m, 304x304m)...");
        let (mut world, mut tracks, mut state) = init_world();
        let mut settings = GraphicsSettings::default();
        let mut renderer = Renderer::new(None, 1280, 720, true);
        capture_showcase_suite(&mut world, &mut tracks, &mut state, &mut settings, &mut renderer);
        println!("[winterengine] Screenshot suite complete.");
        return;
    }

    let start_in_game = args.iter().any(|a| a == "--play");
    let event_loop = EventLoop::new().expect("create event loop");
    event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(33)));
    let mut app = App::new(start_in_game);
    event_loop.run_app(&mut app).expect("run app");
}
