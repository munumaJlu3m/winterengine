use crate::voxel::Mat;
use glam::{Quat, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ToolKind {
    Hands = 0,
    Hammer = 1,
    Pistol = 2,
    Shotgun = 3,
    Charge = 4,
}

#[allow(dead_code)]
impl ToolKind {
    pub fn name(self) -> &'static str {
        match self {
            ToolKind::Hands => "HANDS",
            ToolKind::Hammer => "SLEDGEHAMMER",
            ToolKind::Pistol => "PISTOL",
            ToolKind::Shotgun => "SHOTGUN",
            ToolKind::Charge => "C4 CHARGE",
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => ToolKind::Hands,
            1 => ToolKind::Hammer,
            2 => ToolKind::Pistol,
            3 => ToolKind::Shotgun,
            4 => ToolKind::Charge,
            _ => ToolKind::Hands,
        }
    }

    pub fn is_droppable(self) -> bool {
        matches!(self, ToolKind::Hammer | ToolKind::Pistol | ToolKind::Shotgun | ToolKind::Charge)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TimeOfDay {
    Dusk = 0,
    Day = 1,
    Night = 2,
}

impl TimeOfDay {
    pub fn next(self) -> Self {
        match self {
            TimeOfDay::Dusk => TimeOfDay::Day,
            TimeOfDay::Day => TimeOfDay::Night,
            TimeOfDay::Night => TimeOfDay::Dusk,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TimeOfDay::Dusk => "СУМЕРКИ",
            TimeOfDay::Day => "ДЕНЬ",
            TimeOfDay::Night => "НОЧЬ",
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => TimeOfDay::Day,
            2 => TimeOfDay::Night,
            _ => TimeOfDay::Dusk,
        }
    }

    pub fn default_cycle_t(self) -> f32 {
        match self {
            TimeOfDay::Day => 0.30,
            TimeOfDay::Dusk => 0.62,
            TimeOfDay::Night => 0.90,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FilterMode {
    Cinematic = 0,
    Crisp = 1,
    ColdFilm = 2,
    Raw = 3,
}

impl FilterMode {
    pub fn next(self) -> Self {
        match self {
            FilterMode::Cinematic => FilterMode::Crisp,
            FilterMode::Crisp => FilterMode::ColdFilm,
            FilterMode::ColdFilm => FilterMode::Raw,
            FilterMode::Raw => FilterMode::Cinematic,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FilterMode::Cinematic => "КИНО",
            FilterMode::Crisp => "ЧЁТКИЙ",
            FilterMode::ColdFilm => "ПЛЁНКА",
            FilterMode::Raw => "БЕЗ ФИЛЬТРА",
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => FilterMode::Crisp,
            2 => FilterMode::ColdFilm,
            3 => FilterMode::Raw,
            _ => FilterMode::Cinematic,
        }
    }
}

#[derive(Clone, Debug)]
pub struct StaticLight {
    pub pos: Vec3,
    pub color: Vec3,
    pub intensity: f32,
    pub radius: f32,
    pub dir: Vec3,     // zero vector = point light; normalized = spotlight
    pub cone_cos: f32, // cosine of outer cone half-angle
    #[allow(dead_code)]
    pub cast_shadow: bool,
}

#[derive(Clone, Debug)]
pub struct Vehicle {
    pub id: u32,
    pub pos: Vec3, // bottom-center of chassis on ground reference
    pub yaw: f32,  // 0 faces -Z
    pub pitch: f32,
    pub roll: f32,
    pub vel: Vec3,
    pub steer_angle: f32,
    pub speed: f32,
    pub wheel_spin: f32,
    pub color_mat: Mat,
    pub is_wagon: bool,
    pub headlights_on: bool,
    pub braking: bool,
    pub health: f32,
    pub wrecked: bool,
    pub prev_wheel_pos: [Vec3; 4],
    pub wheels_init: bool,
}

impl Vehicle {
    pub fn new(id: u32, pos: Vec3, yaw: f32, color_mat: Mat, is_wagon: bool, headlights_on: bool) -> Self {
        Self {
            id,
            pos,
            yaw,
            pitch: 0.0,
            roll: 0.0,
            vel: Vec3::ZERO,
            steer_angle: 0.0,
            speed: 0.0,
            wheel_spin: 0.0,
            color_mat,
            is_wagon,
            headlights_on,
            braking: false,
            health: 100.0,
            wrecked: false,
            prev_wheel_pos: [pos; 4],
            wheels_init: false,
        }
    }

    pub fn forward(&self) -> Vec3 {
        Vec3::new(self.yaw.sin(), 0.0, -self.yaw.cos())
    }

    pub fn right(&self) -> Vec3 {
        Vec3::new(self.yaw.cos(), 0.0, self.yaw.sin())
    }

    pub fn wheel_world_positions(&self) -> [Vec3; 4] {
        let f = self.forward();
        let r = self.right();
        let front_z = 1.28;
        let rear_z = -1.28;
        let half_w = 0.78;
        [
            self.pos + f * front_z - r * half_w,
            self.pos + f * front_z + r * half_w,
            self.pos + f * rear_z - r * half_w,
            self.pos + f * rear_z + r * half_w,
        ]
    }

    pub fn rotation(&self) -> Quat {
        Quat::from_rotation_y(-self.yaw) * Quat::from_rotation_x(self.pitch) * Quat::from_rotation_z(self.roll)
    }
}

#[derive(Clone, Debug)]
pub struct Door {
    pub id: u32,
    pub hinge_pos: Vec3, // bottom-hinge world pos
    pub width: f32,      // meters
    pub height: f32,     // meters
    pub base_yaw: f32,   // closed direction along door leaf
    pub angle: f32,      // current swing angle radians
    pub target_angle: f32,
    pub open: bool,
    pub broken: bool,
    pub mat: Mat,
    pub is_exterior: bool,
}

impl Door {
    pub fn center(&self) -> Vec3 {
        let dir_yaw = self.base_yaw + self.angle;
        let leaf_dir = Vec3::new(dir_yaw.cos(), 0.0, dir_yaw.sin());
        self.hinge_pos + leaf_dir * (self.width * 0.5) + Vec3::Y * (self.height * 0.5)
    }

    pub fn leaf_dir(&self) -> Vec3 {
        let dir_yaw = self.base_yaw + self.angle;
        Vec3::new(dir_yaw.cos(), 0.0, dir_yaw.sin())
    }
}

#[derive(Clone, Debug)]
pub struct NpcFigure {
    pub id: u32,
    pub pos: Vec3, // feet pos
    pub yaw: f32,
    pub coat_mat: Mat,
    pub hat_mat: Mat,
    pub pants_mat: Mat,
    pub alive: bool,
    pub idle_phase: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PartKind {
    Debris = 0,
    Torso = 1,
    Head = 2,
    Limb = 3,
    Crate = 4,
    DroppedHammer = 5,
    DroppedPistol = 6,
    DroppedShotgun = 7,
    DroppedCharge = 8,
    ActiveCharge = 9,
    FuelBarrel = 10,
    AmmoBox = 11,
    Icicle = 12,
    BrokenDoor = 13,
}

impl PartKind {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => PartKind::Torso,
            2 => PartKind::Head,
            3 => PartKind::Limb,
            4 => PartKind::Crate,
            5 => PartKind::DroppedHammer,
            6 => PartKind::DroppedPistol,
            7 => PartKind::DroppedShotgun,
            8 => PartKind::DroppedCharge,
            9 => PartKind::ActiveCharge,
            10 => PartKind::FuelBarrel,
            11 => PartKind::AmmoBox,
            12 => PartKind::Icicle,
            13 => PartKind::BrokenDoor,
            _ => PartKind::Debris,
        }
    }

    pub fn to_tool(self) -> Option<ToolKind> {
        match self {
            PartKind::DroppedHammer => Some(ToolKind::Hammer),
            PartKind::DroppedPistol => Some(ToolKind::Pistol),
            PartKind::DroppedShotgun => Some(ToolKind::Shotgun),
            PartKind::DroppedCharge => Some(ToolKind::Charge),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PhysObject {
    pub id: u32,
    pub kind: PartKind,
    pub pos: Vec3,
    pub vel: Vec3,
    pub rot: Quat,
    pub ang_vel: Vec3,
    pub half_extents: Vec3,
    pub mat: Mat,
    pub sleeping: bool,
    pub sleep_timer: f32,
    pub fuse: f32,     // only for ActiveCharge
    pub stained: bool, // leaves crimson stain when bouncing
    pub ammo: u32,     // fixes C5 infinite ammo drop+pickup exploit!
    pub hp: f32,       // for FuelBarrel / crates
    pub stuck: bool,   // sticky C4 attached to surface
}

impl PhysObject {
    pub fn new(id: u32, kind: PartKind, pos: Vec3, half_extents: Vec3, mat: Mat) -> Self {
        Self {
            id,
            kind,
            pos,
            vel: Vec3::ZERO,
            rot: Quat::IDENTITY,
            ang_vel: Vec3::ZERO,
            half_extents,
            mat,
            sleeping: false,
            sleep_timer: 0.0,
            fuse: 0.0,
            stained: false,
            ammo: 0,
            hp: match kind {
                PartKind::FuelBarrel => 18.0,
                PartKind::Icicle => 1.0,
                _ => 100.0,
            },
            stuck: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Projectile {
    pub pos: Vec3,
    pub vel: Vec3,
    pub life: f32,
    pub damage: f32,
    pub radius_vox: f32,
}

#[derive(Clone, Debug)]
pub struct FlashLight {
    pub pos: Vec3,
    pub color: Vec3,
    pub intensity: f32,
    pub radius: f32,
    pub life: f32,
    pub max_life: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleKind {
    Snow,
    Breath,
    Exhaust,
    Smoke,
    Fire,
    Spark,
}

#[derive(Clone, Debug)]
pub struct Particle {
    pub pos: Vec3,
    pub vel: Vec3,
    pub size: f32,
    pub color: [f32; 4],
    pub emissive: f32,
    pub life: f32,
    pub max_life: f32,
    pub kind: ParticleKind,
}

#[derive(Clone, Debug)]
pub struct Player {
    pub pos: Vec3, // feet world position
    pub vel: Vec3,
    pub yaw: f32, // 0 faces -Z
    pub pitch: f32,
    pub on_ground: bool,
    pub crouching: bool,
    pub flashlight_on: bool,
    pub active_tool: ToolKind,
    pub owned_tools: [bool; 5],
    pub in_vehicle: Option<u32>,
    pub step_accum: f32,
    pub left_foot: bool,
    pub weapon_kick: f32,
    pub fire_cooldown: f32,
    pub kick_cooldown: f32,
    pub bob_phase: f32,
    pub ammo_pistol: u32,
    pub ammo_shotgun: u32,
    pub charges_left: u32,
    pub grabbed_obj: Option<u32>,
    pub cam_y_smooth: f32,
    pub cam_roll: f32,
    pub land_dip: f32,
    pub sway_x: f32,
    pub sway_y: f32,
    pub kick_anim: f32,
    pub prev_vy: f32,
    pub breath_timer: f32,
}

impl Player {
    pub fn new(pos: Vec3, yaw: f32) -> Self {
        Self {
            pos,
            vel: Vec3::ZERO,
            yaw,
            pitch: 0.0,
            on_ground: true,
            crouching: false,
            flashlight_on: false,
            active_tool: ToolKind::Pistol,
            owned_tools: [true, true, true, true, true],
            in_vehicle: None,
            step_accum: 0.0,
            left_foot: false,
            weapon_kick: 0.0,
            fire_cooldown: 0.0,
            kick_cooldown: 0.0,
            bob_phase: 0.0,
            ammo_pistol: 99,
            ammo_shotgun: 48,
            charges_left: 16,
            grabbed_obj: None,
            cam_y_smooth: pos.y + 1.62,
            cam_roll: 0.0,
            land_dip: 0.0,
            sway_x: 0.0,
            sway_y: 0.0,
            kick_anim: 0.0,
            prev_vy: 0.0,
            breath_timer: 1.5,
        }
    }

    pub fn eye_height(&self) -> f32 {
        if self.crouching { 1.04 } else { 1.62 }
    }

    pub fn eye_pos(&self) -> Vec3 {
        Vec3::new(self.pos.x, self.cam_y_smooth - self.land_dip, self.pos.z)
    }
}

pub struct GameState {
    pub player: Player,
    pub vehicles: Vec<Vehicle>,
    pub doors: Vec<Door>,
    pub npcs: Vec<NpcFigure>,
    pub objects: Vec<PhysObject>,
    pub projectiles: Vec<Projectile>,
    pub static_lights: Vec<StaticLight>,
    pub flashes: Vec<FlashLight>,
    pub particles: Vec<Particle>,
    pub time_of_day: TimeOfDay,
    pub filter_mode: FilterMode,
    pub auto_cycle_time: bool,
    pub time_cycle_t: f32, // 0..1 continuous day-dusk-night cycle
    pub snow_intensity: f32,
    pub slow_mo: bool,
    pub photo_mode: bool,
    pub photo_pos: Vec3,
    pub photo_yaw: f32,
    pub photo_pitch: f32,
    pub time: f32,
    pub next_id: u32,
    #[allow(dead_code)]
    pub toast: String,
    pub toast_timer: f32,
    pub screen_shake: f32,
}

#[allow(dead_code)]
impl GameState {
    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = msg.into();
        self.toast_timer = 0.0;
    }

    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        id
    }
}
