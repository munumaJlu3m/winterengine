use glam::Vec3;
use std::collections::HashMap;

pub const VOX_SIZE: f32 = 0.125; // EXACTLY 8 voxels per meter!
pub const INV_VOX_SIZE: f32 = 8.0;

pub const CHUNK_SIZE: usize = 16; // 16 * 0.125m = 2.0m per chunk
pub const SECTOR_CHUNKS: usize = 8; // 8 * 2.0m = 16.0m per GPU draw sector

pub const CHUNKS_X: usize = 152; // 304.0m
pub const CHUNKS_Y: usize = 18;  // 36.0m (plenty for 10-story towers + roofs + snow hills!)
pub const CHUNKS_Z: usize = 152; // 304.0m

pub const SECTORS_X: usize = CHUNKS_X / SECTOR_CHUNKS; // 19
pub const SECTORS_Z: usize = CHUNKS_Z / SECTOR_CHUNKS; // 19

pub const WORLD_X: usize = CHUNKS_X * CHUNK_SIZE; // 2432
pub const WORLD_Y: usize = CHUNKS_Y * CHUNK_SIZE; // 288
pub const WORLD_Z: usize = CHUNKS_Z * CHUNK_SIZE; // 2432

pub const WORLD_METERS_X: f32 = WORLD_X as f32 * VOX_SIZE; // 304.0
#[allow(dead_code)]
pub const WORLD_METERS_Y: f32 = WORLD_Y as f32 * VOX_SIZE; // 36.0
pub const WORLD_METERS_Z: f32 = WORLD_Z as f32 * VOX_SIZE; // 304.0

// Solid soil: y = 0..=14; top ground/road/snow surface: y = 15 (top = 16 * 0.125 = 2.00m!)
pub const GROUND_VOX_Y: i32 = 16;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Mat {
    Air = 0,
    Snow = 1,
    PackedSnow = 2,
    Ice = 3,
    Asphalt = 4,
    RoadLine = 5,
    Concrete = 6,
    Sidewalk = 7,
    Curb = 8,
    BrickRed = 9,
    BrickWarm = 10,
    BrickDark = 11,
    PlasterCream = 12,
    PlasterBlue = 13,
    PlasterGreen = 14,
    StuccoGrey = 15,
    PanelSoviet = 16,
    WoodDark = 17,
    WoodOak = 18,
    WoodFloor = 19,
    WoodPine = 20,
    WoodCrate = 21,
    PlankFence = 22,
    MetalDark = 23,
    MetalLight = 24,
    MetalRust = 25,
    MetalGreen = 26,
    RoofSlate = 27,
    RoofSnow = 28,
    GlassWindow = 29,
    GlassShop = 30,
    DoorWood = 31,
    TreePine = 32,
    TreePineSnow = 33,
    TreeTrunk = 34,
    SoilFrozen = 35,
    FabricRed = 36,
    FabricBlue = 37,
    FabricBeige = 38,
    FabricGreen = 39,
    FabricCharcoal = 40,
    RugWarm = 41,
    RugBlue = 42,
    TileBath = 43,
    TileShop = 44,
    TileKitchen = 45,
    WallpaperWarm = 46,
    WallpaperMint = 47,
    WallpaperBlue = 48,
    CeramicWhite = 49,
    LampWarm = 50,
    LampCool = 51,
    NeonCyan = 52,
    NeonAmber = 53,
    TvGlow = 54,
    HeadlightGlow = 55,
    TaillightGlow = 56,
    PaintTeal = 57,
    PaintRed = 58,
    PaintYellow = 59,
    PaintOrange = 60,
    PaintWhite = 61,
    Scorch = 62,
    StainCrimson = 63,
    Coal = 64,
    TireRubber = 65,
    SkinTone = 66,
    CoatNavy = 67,
    CoatBurgundy = 68,
    CoatOlive = 69,
    CoatMustard = 70,
    CarChrome = 71,
    BooksColor = 72,
    ShopShelfA = 73,
    ShopShelfB = 74,
    ShopShelfC = 75,
    MailboxBlue = 76,
    SnowmanCarrot = 77,
    AsphaltWet = 78,
    PlasterOchre = 79,
    TileLobby = 80,
    WaterDeep = 81,
}

pub const MAT_COUNT: usize = 82;

impl Mat {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Mat::Air,
            1 => Mat::Snow,
            2 => Mat::PackedSnow,
            3 => Mat::Ice,
            4 => Mat::Asphalt,
            5 => Mat::RoadLine,
            6 => Mat::Concrete,
            7 => Mat::Sidewalk,
            8 => Mat::Curb,
            9 => Mat::BrickRed,
            10 => Mat::BrickWarm,
            11 => Mat::BrickDark,
            12 => Mat::PlasterCream,
            13 => Mat::PlasterBlue,
            14 => Mat::PlasterGreen,
            15 => Mat::StuccoGrey,
            16 => Mat::PanelSoviet,
            17 => Mat::WoodDark,
            18 => Mat::WoodOak,
            19 => Mat::WoodFloor,
            20 => Mat::WoodPine,
            21 => Mat::WoodCrate,
            22 => Mat::PlankFence,
            23 => Mat::MetalDark,
            24 => Mat::MetalLight,
            25 => Mat::MetalRust,
            26 => Mat::MetalGreen,
            27 => Mat::RoofSlate,
            28 => Mat::RoofSnow,
            29 => Mat::GlassWindow,
            30 => Mat::GlassShop,
            31 => Mat::DoorWood,
            32 => Mat::TreePine,
            33 => Mat::TreePineSnow,
            34 => Mat::TreeTrunk,
            35 => Mat::SoilFrozen,
            36 => Mat::FabricRed,
            37 => Mat::FabricBlue,
            38 => Mat::FabricBeige,
            39 => Mat::FabricGreen,
            40 => Mat::FabricCharcoal,
            41 => Mat::RugWarm,
            42 => Mat::RugBlue,
            43 => Mat::TileBath,
            44 => Mat::TileShop,
            45 => Mat::TileKitchen,
            46 => Mat::WallpaperWarm,
            47 => Mat::WallpaperMint,
            48 => Mat::WallpaperBlue,
            49 => Mat::CeramicWhite,
            50 => Mat::LampWarm,
            51 => Mat::LampCool,
            52 => Mat::NeonCyan,
            53 => Mat::NeonAmber,
            54 => Mat::TvGlow,
            55 => Mat::HeadlightGlow,
            56 => Mat::TaillightGlow,
            57 => Mat::PaintTeal,
            58 => Mat::PaintRed,
            59 => Mat::PaintYellow,
            60 => Mat::PaintOrange,
            61 => Mat::PaintWhite,
            62 => Mat::Scorch,
            63 => Mat::StainCrimson,
            64 => Mat::Coal,
            65 => Mat::TireRubber,
            66 => Mat::SkinTone,
            67 => Mat::CoatNavy,
            68 => Mat::CoatBurgundy,
            69 => Mat::CoatOlive,
            70 => Mat::CoatMustard,
            71 => Mat::CarChrome,
            72 => Mat::BooksColor,
            73 => Mat::ShopShelfA,
            74 => Mat::ShopShelfB,
            75 => Mat::ShopShelfC,
            76 => Mat::MailboxBlue,
            77 => Mat::SnowmanCarrot,
            78 => Mat::AsphaltWet,
            79 => Mat::PlasterOchre,
            80 => Mat::TileLobby,
            81 => Mat::WaterDeep,
            _ => Mat::Concrete,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MatProps {
    pub albedo: [f32; 3],
    pub roughness: f32,
    pub metallic: f32,
    pub emissive: f32,
    #[allow(dead_code)]
    pub variation: f32,
    pub transparent: bool,
    pub breakable: bool,
    pub hardness: u8, // 0=snow/glass, 1=wood/fabric, 2=brick/plaster, 3=concrete/metal, 255=indestructible
    pub receives_tracks: bool,
}

const fn mp(
    r: f32,
    g: f32,
    b: f32,
    roughness: f32,
    metallic: f32,
    emissive: f32,
    variation: f32,
    transparent: bool,
    breakable: bool,
    hardness: u8,
    receives_tracks: bool,
) -> MatProps {
    MatProps {
        albedo: [r, g, b],
        roughness,
        metallic,
        emissive,
        variation,
        transparent,
        breakable,
        hardness,
        receives_tracks,
    }
}

pub const MAT_TABLE: [MatProps; MAT_COUNT] = [
    mp(0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, true, false, 0, false),              // 0 Air
    mp(0.84, 0.89, 0.96, 0.88, 0.0, 0.0, 0.05, false, true, 0, true),          // 1 Snow
    mp(0.71, 0.78, 0.88, 0.65, 0.0, 0.0, 0.06, false, true, 0, true),          // 2 PackedSnow
    mp(0.58, 0.76, 0.90, 0.14, 0.08, 0.0, 0.05, false, true, 0, true),         // 3 Ice
    mp(0.35, 0.36, 0.39, 0.82, 0.0, 0.0, 0.07, false, false, 255, true),       // 4 Asphalt
    mp(0.80, 0.74, 0.45, 0.74, 0.0, 0.0, 0.06, false, false, 255, true),       // 5 RoadLine
    mp(0.50, 0.51, 0.53, 0.86, 0.0, 0.0, 0.08, false, true, 3, true),          // 6 Concrete
    mp(0.57, 0.59, 0.62, 0.82, 0.0, 0.0, 0.07, false, true, 3, true),          // 7 Sidewalk
    mp(0.42, 0.44, 0.47, 0.84, 0.0, 0.0, 0.06, false, true, 3, true),          // 8 Curb
    mp(0.54, 0.25, 0.20, 0.85, 0.0, 0.0, 0.13, false, true, 2, false),         // 9 BrickRed
    mp(0.62, 0.37, 0.25, 0.85, 0.0, 0.0, 0.12, false, true, 2, false),         // 10 BrickWarm
    mp(0.33, 0.20, 0.17, 0.88, 0.0, 0.0, 0.11, false, true, 2, false),         // 11 BrickDark
    mp(0.79, 0.74, 0.64, 0.88, 0.0, 0.0, 0.06, false, true, 2, false),         // 12 PlasterCream
    mp(0.53, 0.62, 0.70, 0.86, 0.0, 0.0, 0.06, false, true, 2, false),         // 13 PlasterBlue
    mp(0.47, 0.59, 0.52, 0.86, 0.0, 0.0, 0.06, false, true, 2, false),         // 14 PlasterGreen
    mp(0.59, 0.61, 0.62, 0.90, 0.0, 0.0, 0.08, false, true, 2, false),         // 15 StuccoGrey
    mp(0.65, 0.64, 0.61, 0.88, 0.0, 0.0, 0.09, false, true, 3, false),         // 16 PanelSoviet
    mp(0.24, 0.16, 0.11, 0.72, 0.0, 0.0, 0.10, false, true, 1, false),         // 17 WoodDark
    mp(0.48, 0.33, 0.19, 0.68, 0.0, 0.0, 0.11, false, true, 1, false),         // 18 WoodOak
    mp(0.56, 0.40, 0.25, 0.52, 0.0, 0.0, 0.11, false, true, 1, false),         // 19 WoodFloor
    mp(0.65, 0.50, 0.32, 0.64, 0.0, 0.0, 0.09, false, true, 1, false),         // 20 WoodPine
    mp(0.55, 0.40, 0.23, 0.82, 0.0, 0.0, 0.12, false, true, 1, false),         // 21 WoodCrate
    mp(0.40, 0.31, 0.22, 0.86, 0.0, 0.0, 0.13, false, true, 1, false),         // 22 PlankFence
    mp(0.19, 0.21, 0.24, 0.42, 0.78, 0.0, 0.06, false, true, 3, false),        // 23 MetalDark
    mp(0.66, 0.69, 0.73, 0.35, 0.82, 0.0, 0.05, false, true, 3, false),        // 24 MetalLight
    mp(0.41, 0.23, 0.16, 0.76, 0.45, 0.0, 0.14, false, true, 3, false),        // 25 MetalRust
    mp(0.20, 0.32, 0.25, 0.48, 0.60, 0.0, 0.08, false, true, 3, false),        // 26 MetalGreen
    mp(0.23, 0.26, 0.31, 0.72, 0.08, 0.0, 0.09, false, true, 2, false),        // 27 RoofSlate
    mp(0.86, 0.90, 0.97, 0.86, 0.0, 0.0, 0.04, false, true, 0, false),         // 28 RoofSnow
    mp(0.56, 0.74, 0.84, 0.06, 0.15, 0.0, 0.03, true, true, 0, false),         // 29 GlassWindow
    mp(0.60, 0.80, 0.88, 0.05, 0.18, 0.0, 0.02, true, true, 0, false),         // 30 GlassShop
    mp(0.36, 0.21, 0.13, 0.60, 0.0, 0.0, 0.08, false, true, 1, false),         // 31 DoorWood
    mp(0.13, 0.26, 0.17, 0.88, 0.0, 0.0, 0.14, false, true, 0, false),         // 32 TreePine
    mp(0.76, 0.83, 0.91, 0.86, 0.0, 0.0, 0.08, false, true, 0, false),         // 33 TreePineSnow
    mp(0.26, 0.18, 0.12, 0.92, 0.0, 0.0, 0.12, false, true, 1, false),         // 34 TreeTrunk
    mp(0.22, 0.19, 0.16, 0.95, 0.0, 0.0, 0.10, false, false, 255, true),       // 35 SoilFrozen
    mp(0.62, 0.20, 0.19, 0.92, 0.0, 0.0, 0.08, false, true, 1, false),         // 36 FabricRed
    mp(0.21, 0.34, 0.54, 0.92, 0.0, 0.0, 0.08, false, true, 1, false),         // 37 FabricBlue
    mp(0.72, 0.66, 0.56, 0.92, 0.0, 0.0, 0.08, false, true, 1, false),         // 38 FabricBeige
    mp(0.24, 0.42, 0.31, 0.92, 0.0, 0.0, 0.08, false, true, 1, false),         // 39 FabricGreen
    mp(0.18, 0.19, 0.22, 0.92, 0.0, 0.0, 0.07, false, true, 1, false),         // 40 FabricCharcoal
    mp(0.56, 0.23, 0.18, 0.95, 0.0, 0.0, 0.14, false, true, 1, false),         // 41 RugWarm
    mp(0.24, 0.36, 0.48, 0.95, 0.0, 0.0, 0.14, false, true, 1, false),         // 42 RugBlue
    mp(0.65, 0.78, 0.80, 0.28, 0.0, 0.0, 0.07, false, true, 2, false),         // 43 TileBath
    mp(0.68, 0.70, 0.69, 0.36, 0.0, 0.0, 0.09, false, true, 2, true),          // 44 TileShop
    mp(0.72, 0.68, 0.60, 0.42, 0.0, 0.0, 0.08, false, true, 2, false),         // 45 TileKitchen
    mp(0.79, 0.69, 0.55, 0.90, 0.0, 0.0, 0.05, false, true, 2, false),         // 46 WallpaperWarm
    mp(0.64, 0.74, 0.69, 0.90, 0.0, 0.0, 0.05, false, true, 2, false),         // 47 WallpaperMint
    mp(0.59, 0.67, 0.77, 0.90, 0.0, 0.0, 0.05, false, true, 2, false),         // 48 WallpaperBlue
    mp(0.86, 0.87, 0.85, 0.22, 0.0, 0.0, 0.03, false, true, 1, false),         // 49 CeramicWhite
    mp(1.00, 0.82, 0.48, 0.20, 0.0, 5.2, 0.02, false, true, 0, false),         // 50 LampWarm
    mp(0.84, 0.94, 1.00, 0.20, 0.0, 4.4, 0.02, false, true, 0, false),         // 51 LampCool
    mp(0.32, 0.92, 1.00, 0.18, 0.0, 4.8, 0.02, false, true, 0, false),         // 52 NeonCyan
    mp(1.00, 0.58, 0.22, 0.18, 0.0, 4.8, 0.02, false, true, 0, false),         // 53 NeonAmber
    mp(0.48, 0.74, 1.00, 0.12, 0.0, 3.0, 0.07, false, true, 0, false),         // 54 TvGlow
    mp(1.00, 0.95, 0.82, 0.10, 0.0, 6.5, 0.0, false, true, 0, false),          // 55 HeadlightGlow
    mp(1.00, 0.16, 0.10, 0.12, 0.0, 4.2, 0.0, false, true, 0, false),          // 56 TaillightGlow
    mp(0.20, 0.44, 0.51, 0.38, 0.28, 0.0, 0.04, false, true, 2, false),        // 57 PaintTeal
    mp(0.68, 0.14, 0.12, 0.42, 0.16, 0.0, 0.04, false, true, 2, false),        // 58 PaintRed (crisp bold red without purple sky wash!)
    mp(0.86, 0.68, 0.16, 0.44, 0.14, 0.0, 0.05, false, true, 2, false),        // 59 PaintYellow
    mp(0.80, 0.38, 0.14, 0.40, 0.20, 0.0, 0.05, false, true, 2, false),        // 60 PaintOrange
    mp(0.85, 0.86, 0.88, 0.38, 0.20, 0.0, 0.04, false, true, 2, true),         // 61 PaintWhite
    mp(0.19, 0.17, 0.17, 0.96, 0.0, 0.0, 0.08, false, true, 2, true),          // 62 Scorch (soft charcoal soot)
    mp(0.42, 0.06, 0.07, 0.32, 0.0, 0.0, 0.08, false, true, 1, false),         // 63 StainCrimson
    mp(0.11, 0.11, 0.12, 0.94, 0.0, 0.0, 0.06, false, true, 1, false),         // 64 Coal
    mp(0.10, 0.10, 0.11, 0.82, 0.0, 0.0, 0.05, false, true, 1, false),         // 65 TireRubber
    mp(0.79, 0.62, 0.50, 0.72, 0.0, 0.0, 0.04, false, true, 0, false),         // 66 SkinTone
    mp(0.16, 0.22, 0.34, 0.88, 0.0, 0.0, 0.06, false, true, 0, false),         // 67 CoatNavy
    mp(0.45, 0.15, 0.19, 0.88, 0.0, 0.0, 0.06, false, true, 0, false),         // 68 CoatBurgundy
    mp(0.27, 0.33, 0.20, 0.88, 0.0, 0.0, 0.06, false, true, 0, false),         // 69 CoatOlive
    mp(0.68, 0.51, 0.18, 0.88, 0.0, 0.0, 0.06, false, true, 0, false),         // 70 CoatMustard
    mp(0.78, 0.80, 0.83, 0.16, 0.95, 0.0, 0.03, false, true, 3, false),        // 71 CarChrome
    mp(0.55, 0.31, 0.26, 0.78, 0.0, 0.0, 0.28, false, true, 1, false),         // 72 BooksColor
    mp(0.75, 0.33, 0.24, 0.56, 0.0, 0.0, 0.20, false, true, 1, false),         // 73 ShopShelfA
    mp(0.28, 0.60, 0.44, 0.56, 0.0, 0.0, 0.20, false, true, 1, false),         // 74 ShopShelfB
    mp(0.82, 0.70, 0.28, 0.56, 0.0, 0.0, 0.20, false, true, 1, false),         // 75 ShopShelfC
    mp(0.24, 0.42, 0.64, 0.38, 0.52, 0.0, 0.05, false, true, 2, false),        // 76 MailboxBlue
    mp(0.88, 0.42, 0.12, 0.74, 0.0, 0.0, 0.05, false, true, 0, false),         // 77 SnowmanCarrot
    mp(0.27, 0.28, 0.32, 0.36, 0.05, 0.0, 0.05, false, false, 255, true),      // 78 AsphaltWet
    mp(0.76, 0.63, 0.44, 0.86, 0.0, 0.0, 0.07, false, true, 2, false),         // 79 PlasterOchre
    mp(0.58, 0.57, 0.54, 0.48, 0.0, 0.0, 0.08, false, true, 3, true),          // 80 TileLobby
    mp(0.05, 0.12, 0.19, 0.08, 0.18, 0.0, 0.04, false, false, 255, false),     // 81 WaterDeep
];

#[inline]
pub fn mat_props(id: u8) -> MatProps {
    let idx = id as usize;
    if idx < MAT_TABLE.len() { MAT_TABLE[idx] } else { MAT_TABLE[0] }
}

#[inline]
pub fn is_opaque(id: u8) -> bool {
    id != 0 && !mat_props(id).transparent
}

#[inline]
pub fn is_glass(id: u8) -> bool {
    id == Mat::GlassWindow as u8 || id == Mat::GlassShop as u8
}

#[inline]
pub fn chunk_idx(cx: usize, cy: usize, cz: usize) -> usize {
    (cy * CHUNKS_Z + cz) * CHUNKS_X + cx
}

#[inline]
pub fn sector_idx(sx: usize, sz: usize) -> usize {
    sz * SECTORS_X + sx
}

#[inline]
pub fn local_idx(lx: usize, ly: usize, lz: usize) -> usize {
    (ly * CHUNK_SIZE + lz) * CHUNK_SIZE + lx
}

#[derive(Clone)]
pub enum ChunkStorage {
    Air,
    Uniform(u8),
    Slab { bot: u8, top: u8 }, // ly = 0..14 -> bot, ly = 15 -> top (flat road/snow/sidewalk = 0 heap bytes!)
    Dense(Box<[u8; 4096]>),
}

impl ChunkStorage {
    #[inline]
    pub fn get(&self, lx: usize, ly: usize, lz: usize) -> u8 {
        match self {
            ChunkStorage::Air => 0,
            ChunkStorage::Uniform(m) => *m,
            ChunkStorage::Slab { bot, top } => if ly == 15 { *top } else { *bot },
            ChunkStorage::Dense(arr) => arr[local_idx(lx, ly, lz)],
        }
    }

    pub fn is_solid_full(&self) -> bool {
        match self {
            ChunkStorage::Air => false,
            ChunkStorage::Uniform(m) => is_opaque(*m),
            ChunkStorage::Slab { bot, top } => is_opaque(*bot) && is_opaque(*top),
            ChunkStorage::Dense(_) => false,
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, ChunkStorage::Air | ChunkStorage::Uniform(0))
    }

    /// Reclaim heap Box<[u8; 4096]> if all voxels are identical (or form a Slab).
    pub fn demote(&mut self) {
        let ChunkStorage::Dense(ref arr) = self else {
            return;
        };
        let bot = arr[0];
        let mut all_same = true;
        for &v in arr.iter().skip(1) {
            if v != bot {
                all_same = false;
                break;
            }
        }
        if all_same {
            *self = if bot == 0 { ChunkStorage::Air } else { ChunkStorage::Uniform(bot) };
            return;
        }
        let top = arr[15 * 256];
        let bot_ok = arr[0..15 * 256].iter().all(|&v| v == bot);
        let top_ok = arr[15 * 256..16 * 256].iter().all(|&v| v == top);
        if bot_ok && top_ok {
            *self = ChunkStorage::Slab { bot, top };
        }
    }

    fn promote(&mut self) -> &mut [u8; 4096] {
        if let ChunkStorage::Dense(ref mut arr) = self {
            return arr;
        }
        let mut arr = Box::new([0u8; 4096]);
        match *self {
            ChunkStorage::Air => {}
            ChunkStorage::Uniform(m) => arr.fill(m),
            ChunkStorage::Slab { bot, top } => {
                for ly in 0..15 {
                    arr[ly * 256..(ly + 1) * 256].fill(bot);
                }
                arr[15 * 256..16 * 256].fill(top);
            }
            ChunkStorage::Dense(_) => unreachable!(),
        }
        *self = ChunkStorage::Dense(arr);
        match self {
            ChunkStorage::Dense(ref mut a) => a,
            _ => unreachable!(),
        }
    }

    pub fn set(&mut self, lx: usize, ly: usize, lz: usize, m: u8) -> u8 {
        let old = self.get(lx, ly, lz);
        if old == m {
            return old;
        }
        match self {
            ChunkStorage::Air if m == 0 => return 0,
            ChunkStorage::Uniform(u) if *u == m => return old,
            _ => {}
        }
        self.promote()[local_idx(lx, ly, lz)] = m;
        old
    }
}

#[allow(dead_code)]
pub struct RayHit {
    pub voxel: [i32; 3],
    pub pos: Vec3,
    pub normal: Vec3,
    pub dist: f32,
    pub mat: u8,
}

pub struct VoxelWorld {
    pub chunks: Vec<ChunkStorage>,
    pub dirty_sectors: Vec<bool>,
    /// Runtime changes map: voxel coord -> (original_mat, current_mat) for O(deltas) instant save/load!
    pub deltas: HashMap<[i32; 3], (u8, u8)>,
    pub modified_count: usize,
}

impl VoxelWorld {
    pub fn new_empty() -> Self {
        Self {
            chunks: vec![ChunkStorage::Air; CHUNKS_X * CHUNKS_Y * CHUNKS_Z],
            dirty_sectors: vec![true; SECTORS_X * SECTORS_Z],
            deltas: HashMap::new(),
            modified_count: 0,
        }
    }

    pub fn mark_all_dirty(&mut self) {
        self.dirty_sectors.fill(true);
    }

    #[inline]
    pub fn in_bounds(&self, x: i32, y: i32, z: i32) -> bool {
        x >= 0 && y >= 0 && z >= 0 && x < WORLD_X as i32 && y < WORLD_Y as i32 && z < WORLD_Z as i32
    }

    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> u8 {
        if !self.in_bounds(x, y, z) {
            return 0;
        }
        let ux = x as usize;
        let uy = y as usize;
        let uz = z as usize;
        self.chunks[chunk_idx(ux >> 4, uy >> 4, uz >> 4)].get(ux & 15, uy & 15, uz & 15)
    }

    #[inline]
    pub fn get_chunk(&self, cx: usize, cy: usize, cz: usize) -> &ChunkStorage {
        &self.chunks[chunk_idx(cx, cy, cz)]
    }

    #[inline]
    pub fn get_world(&self, p: Vec3) -> u8 {
        self.get(
            (p.x * INV_VOX_SIZE).floor() as i32,
            (p.y * INV_VOX_SIZE).floor() as i32,
            (p.z * INV_VOX_SIZE).floor() as i32,
        )
    }

    #[inline]
    pub fn set_gen(&mut self, x: i32, y: i32, z: i32, m: Mat) {
        if !self.in_bounds(x, y, z) {
            return;
        }
        let ux = x as usize;
        let uy = y as usize;
        let uz = z as usize;
        self.chunks[chunk_idx(ux >> 4, uy >> 4, uz >> 4)].set(ux & 15, uy & 15, uz & 15, m as u8);
    }

    #[inline]
    pub fn set_slab_chunk(&mut self, cx: usize, cz: usize, bot: Mat, top: Mat) {
        if cx < CHUNKS_X && cz < CHUNKS_Z {
            self.chunks[chunk_idx(cx, 0, cz)] = ChunkStorage::Slab { bot: bot as u8, top: top as u8 };
        }
    }

    #[allow(dead_code)]
    #[inline]
    pub fn set_uniform_chunk(&mut self, cx: usize, cy: usize, cz: usize, m: Mat) {
        if cx < CHUNKS_X && cy < CHUNKS_Y && cz < CHUNKS_Z {
            self.chunks[chunk_idx(cx, cy, cz)] = if m == Mat::Air { ChunkStorage::Air } else { ChunkStorage::Uniform(m as u8) };
        }
    }

    pub fn set_runtime(&mut self, x: i32, y: i32, z: i32, m: u8) -> bool {
        if !self.in_bounds(x, y, z) {
            return false;
        }
        let ux = x as usize;
        let uy = y as usize;
        let uz = z as usize;
        let cidx = chunk_idx(ux >> 4, uy >> 4, uz >> 4);
        let old = self.chunks[cidx].set(ux & 15, uy & 15, uz & 15, m);
        if old == m {
            return false;
        }
        let key = [x, y, z];
        match self.deltas.get_mut(&key) {
            Some((orig, cur)) => {
                *cur = m;
                if *cur == *orig {
                    self.deltas.remove(&key);
                }
            }
            None => {
                self.deltas.insert(key, (old, m));
            }
        }
        self.modified_count = self.deltas.len();
        self.mark_voxel_dirty(ux, uz);
        true
    }

    fn mark_voxel_dirty(&mut self, ux: usize, uz: usize) {
        let sx = (ux >> 4) / SECTOR_CHUNKS;
        let sz = (uz >> 4) / SECTOR_CHUNKS;
        self.dirty_sectors[sector_idx(sx, sz)] = true;
        // Also rebuild neighboring sector if on boundary (for face culling & AO!)
        let sec_px = ux % (SECTOR_CHUNKS * CHUNK_SIZE);
        let sec_pz = uz % (SECTOR_CHUNKS * CHUNK_SIZE);
        if sec_px == 0 && sx > 0 {
            self.dirty_sectors[sector_idx(sx - 1, sz)] = true;
        }
        if sec_px == SECTOR_CHUNKS * CHUNK_SIZE - 1 && sx + 1 < SECTORS_X {
            self.dirty_sectors[sector_idx(sx + 1, sz)] = true;
        }
        if sec_pz == 0 && sz > 0 {
            self.dirty_sectors[sector_idx(sx, sz - 1)] = true;
        }
        if sec_pz == SECTOR_CHUNKS * CHUNK_SIZE - 1 && sz + 1 < SECTORS_Z {
            self.dirty_sectors[sector_idx(sx, sz + 1)] = true;
        }
    }

    pub fn restore_base(&mut self) {
        let entries: Vec<([i32; 3], u8)> = self.deltas.iter().map(|(&k, &(orig, _))| (k, orig)).collect();
        self.deltas.clear();
        let mut touched_chunks = Vec::new();
        for ([x, y, z], orig) in entries {
            if self.in_bounds(x, y, z) {
                let ux = x as usize;
                let uy = y as usize;
                let uz = z as usize;
                let cidx = chunk_idx(ux >> 4, uy >> 4, uz >> 4);
                self.chunks[cidx].set(ux & 15, uy & 15, uz & 15, orig);
                touched_chunks.push(cidx);
                self.mark_voxel_dirty(ux, uz);
            }
        }
        touched_chunks.sort_unstable();
        touched_chunks.dedup();
        for cidx in touched_chunks {
            self.chunks[cidx].demote();
        }
        self.modified_count = 0;
    }

    pub fn freeze_base_snapshot(&mut self) {
        self.deltas.clear();
        self.modified_count = 0;
    }

    pub fn fill_box(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, m: Mat) {
        let xa = x0.min(x1).max(0) as usize;
        let xb = x0.max(x1).min(WORLD_X as i32 - 1) as usize;
        let ya = y0.min(y1).max(0) as usize;
        let yb = y0.max(y1).min(WORLD_Y as i32 - 1) as usize;
        let za = z0.min(z1).max(0) as usize;
        let zb = z0.max(z1).min(WORLD_Z as i32 - 1) as usize;
        if xa > xb || ya > yb || za > zb {
            return;
        }
        let v = m as u8;
        let cxa = xa >> 4;
        let cxb = xb >> 4;
        let cya = ya >> 4;
        let cyb = yb >> 4;
        let cza = za >> 4;
        let czb = zb >> 4;

        for cy in cya..=cyb {
            let lya = if cy == cya { ya & 15 } else { 0 };
            let lyb = if cy == cyb { yb & 15 } else { 15 };
            for cz in cza..=czb {
                let lza = if cz == cza { za & 15 } else { 0 };
                let lzb = if cz == czb { zb & 15 } else { 15 };
                for cx in cxa..=cxb {
                    let lxa = if cx == cxa { xa & 15 } else { 0 };
                    let lxb = if cx == cxb { xb & 15 } else { 15 };
                    let ch = &mut self.chunks[chunk_idx(cx, cy, cz)];
                    if lxa == 0 && lxb == 15 && lya == 0 && lyb == 15 && lza == 0 && lzb == 15 {
                        *ch = if v == 0 { ChunkStorage::Air } else { ChunkStorage::Uniform(v) };
                    } else if matches!(ch, ChunkStorage::Air) && v == 0 {
                        continue;
                    } else if matches!(ch, ChunkStorage::Uniform(u) if *u == v) {
                        continue;
                    } else {
                        let arr = ch.promote();
                        for ly in lya..=lyb {
                            let yoff = ly * 256;
                            for lz in lza..=lzb {
                                let row = yoff + lz * 16;
                                arr[row + lxa..=row + lxb].fill(v);
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn clear_box(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) {
        self.fill_box(x0, y0, z0, x1, y1, z1, Mat::Air);
    }

    #[allow(dead_code)]
    pub fn hollow_box(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, m: Mat) {
        self.fill_box(x0, y0, z0, x1, y1, z1, m);
        if x1 - x0 >= 2 && y1 - y0 >= 2 && z1 - z0 >= 2 {
            self.clear_box(x0 + 1, y0 + 1, z0 + 1, x1 - 1, y1 - 1, z1 - 1);
        }
    }

    /// Exact 3D DDA raycast in world meters against sparse 8-vox/m grid.
    pub fn raycast(&self, origin: Vec3, dir: Vec3, max_dist: f32, skip_glass: bool) -> Option<RayHit> {
        let dir = dir.normalize_or_zero();
        if dir.length_squared() < 0.5 {
            return None;
        }
        let ro = origin * INV_VOX_SIZE;
        let max_t = max_dist * INV_VOX_SIZE;

        let mut x = ro.x.floor() as i32;
        let mut y = ro.y.floor() as i32;
        let mut z = ro.z.floor() as i32;

        let step_x = if dir.x > 0.0 { 1 } else if dir.x < 0.0 { -1 } else { 0 };
        let step_y = if dir.y > 0.0 { 1 } else if dir.y < 0.0 { -1 } else { 0 };
        let step_z = if dir.z > 0.0 { 1 } else if dir.z < 0.0 { -1 } else { 0 };

        let t_delta_x = if dir.x.abs() > 1e-6 { (1.0 / dir.x).abs() } else { f32::INFINITY };
        let t_delta_y = if dir.y.abs() > 1e-6 { (1.0 / dir.y).abs() } else { f32::INFINITY };
        let t_delta_z = if dir.z.abs() > 1e-6 { (1.0 / dir.z).abs() } else { f32::INFINITY };

        let mut t_max_x = if step_x > 0 { ((x + 1) as f32 - ro.x) * t_delta_x } else if step_x < 0 { (ro.x - x as f32) * t_delta_x } else { f32::INFINITY };
        let mut t_max_y = if step_y > 0 { ((y + 1) as f32 - ro.y) * t_delta_y } else if step_y < 0 { (ro.y - y as f32) * t_delta_y } else { f32::INFINITY };
        let mut t_max_z = if step_z > 0 { ((z + 1) as f32 - ro.z) * t_delta_z } else if step_z < 0 { (ro.z - z as f32) * t_delta_z } else { f32::INFINITY };

        let mut t = 0.0f32;
        let mut normal = Vec3::Y;

        let max_steps = ((max_dist * INV_VOX_SIZE * 2.0).ceil() as usize).clamp(64, 4096);
        for _ in 0..max_steps {
            if t > max_t {
                return None;
            }
            if self.in_bounds(x, y, z) {
                let m = self.get(x, y, z);
                if m != 0 && (!skip_glass || !is_glass(m)) {
                    let dist = t * VOX_SIZE;
                    return Some(RayHit { voxel: [x, y, z], pos: origin + dir * dist, normal, dist, mat: m });
                }
            }
            if t_max_x < t_max_y && t_max_x < t_max_z {
                t = t_max_x;
                t_max_x += t_delta_x;
                x += step_x;
                normal = Vec3::new(-step_x as f32, 0.0, 0.0);
            } else if t_max_y < t_max_z {
                t = t_max_y;
                t_max_y += t_delta_y;
                y += step_y;
                normal = Vec3::new(0.0, -step_y as f32, 0.0);
            } else {
                t = t_max_z;
                t_max_z += t_delta_z;
                z += step_z;
                normal = Vec3::new(0.0, 0.0, -step_z as f32);
            }
        }
        None
    }

    /// Destroy voxels in a spherical radius (world meters). Returns (world_pos, mat_id) for falling debris!
    pub fn carve_sphere(&mut self, center: Vec3, radius_m: f32, max_hardness: u8, scorch_rim: bool) -> Vec<(Vec3, u8)> {
        let mut removed = Vec::new();
        let c = center * INV_VOX_SIZE;
        let r = radius_m * INV_VOX_SIZE;
        let rim = if scorch_rim { r + 2.2 } else { r };
        let x0 = (c.x - rim).floor().max(1.0) as i32;
        let x1 = (c.x + rim).ceil().min(WORLD_X as f32 - 2.0) as i32;
        let y0 = (c.y - rim).floor().max(2.0) as i32;
        let y1 = (c.y + rim).ceil().min(WORLD_Y as f32 - 2.0) as i32;
        let z0 = (c.z - rim).floor().max(1.0) as i32;
        let z1 = (c.z + rim).ceil().min(WORLD_Z as f32 - 2.0) as i32;

        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let d = (Vec3::new(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5) - c).length();
                    if d > rim {
                        continue;
                    }
                    let m = self.get(x, y, z);
                    if m == 0 {
                        continue;
                    }
                    let props = mat_props(m);
                    if d <= r && props.breakable && props.hardness <= max_hardness {
                        if y <= 8 {
                            continue;
                        }
                        if self.set_runtime(x, y, z, 0) {
                            let wp = Vec3::new((x as f32 + 0.5) * VOX_SIZE, (y as f32 + 0.5) * VOX_SIZE, (z as f32 + 0.5) * VOX_SIZE);
                            removed.push((wp, m));
                        }
                    } else if scorch_rim
                        && d <= rim
                        && props.breakable
                        && props.hardness < 255
                        && props.emissive == 0.0
                        && !props.transparent
                        && y >= 15
                        && (self.get(x + 1, y, z) == 0
                            || self.get(x - 1, y, z) == 0
                            || self.get(x, y + 1, z) == 0
                            || self.get(x, y - 1, z) == 0
                            || self.get(x, y, z + 1) == 0
                            || self.get(x, y, z - 1) == 0)
                    {
                        self.set_runtime(x, y, z, Mat::Scorch as u8);
                    }
                }
            }
        }
        removed
    }

    pub fn stain_nearby(&mut self, center: Vec3, radius_m: f32, stain: Mat) {
        let c = center * INV_VOX_SIZE;
        let r = (radius_m * INV_VOX_SIZE).max(1.0);
        let x0 = (c.x - r).floor().max(1.0) as i32;
        let x1 = (c.x + r).ceil().min(WORLD_X as f32 - 2.0) as i32;
        let y0 = (c.y - r).floor().max(10.0) as i32;
        let y1 = (c.y + 1.5).ceil().min(WORLD_Y as f32 - 2.0) as i32;
        let z0 = (c.z - r).floor().max(1.0) as i32;
        let z1 = (c.z + r).ceil().min(WORLD_Z as f32 - 2.0) as i32;
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let d = (Vec3::new(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5) - c).length();
                    if d <= r {
                        let m = self.get(x, y, z);
                        let props = mat_props(m);
                        if m != 0
                            && !props.transparent
                            && props.emissive == 0.0
                            && props.breakable
                            && props.hardness < 255
                            && self.get(x, y + 1, z) == 0
                        {
                            if stain == Mat::Scorch
                                || m == Mat::Snow as u8
                                || m == Mat::PackedSnow as u8
                                || m == Mat::WoodFloor as u8
                                || m == Mat::TileBath as u8
                                || m == Mat::TileShop as u8
                                || m == Mat::TileLobby as u8
                                || m == Mat::Concrete as u8
                                || m == Mat::Sidewalk as u8
                            {
                                self.set_runtime(x, y, z, stain as u8);
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn ground_height_at(&self, wx: f32, wz: f32, max_y_m: f32) -> f32 {
        let x = (wx * INV_VOX_SIZE).floor() as i32;
        let z = (wz * INV_VOX_SIZE).floor() as i32;
        let start_y = ((max_y_m * INV_VOX_SIZE).floor() as i32).clamp(0, WORLD_Y as i32 - 1);
        for y in (0..=start_y).rev() {
            let m = self.get(x, y, z);
            if m != 0 && !is_glass(m) {
                return (y + 1) as f32 * VOX_SIZE;
            }
        }
        0.0
    }

    pub fn aabb_collides(&self, min: Vec3, max: Vec3) -> bool {
        let x0 = (min.x * INV_VOX_SIZE).floor() as i32;
        let y0 = (min.y * INV_VOX_SIZE).floor() as i32;
        let z0 = (min.z * INV_VOX_SIZE).floor() as i32;
        let x1 = ((max.x - 0.001) * INV_VOX_SIZE).floor() as i32;
        let y1 = ((max.y - 0.001) * INV_VOX_SIZE).floor() as i32;
        let z1 = ((max.z - 0.001) * INV_VOX_SIZE).floor() as i32;

        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    if !self.in_bounds(x, y, z) {
                        if x < 0 || z < 0 || x >= WORLD_X as i32 || z >= WORLD_Z as i32 || y < 0 {
                            return true;
                        }
                        continue;
                    }
                    if self.get(x, y, z) != 0 {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Encode compact runtime deltas: ([x, y, z], current_mat)
    pub fn compute_deltas(&self) -> Vec<([i32; 3], u8)> {
        self.deltas.iter().map(|(&k, &(_, cur))| (k, cur)).collect()
    }

    pub fn apply_deltas(&mut self, list: &[([i32; 3], u8)]) {
        self.restore_base();
        for &([x, y, z], mat) in list {
            self.set_runtime(x, y, z, mat);
        }
    }

    /// Quick vertical sky visibility check (returns 0.28..1.0) so interiors stay warm & sheltered!
    #[inline]
    pub fn vertical_sky_open(&self, x: i32, y: i32, z: i32) -> f32 {
        let mut cy = (y + 1).max(0) as usize >> 4;
        let cx = x.max(0) as usize >> 4;
        let cz = z.max(0) as usize >> 4;
        if cx >= CHUNKS_X || cz >= CHUNKS_Z {
            return 1.0;
        }
        // Check immediate voxel column above inside current chunk first
        let ux = x.max(0) as usize & 15;
        let uz = z.max(0) as usize & 15;
        let start_ly = ((y + 1).max(0) as usize) & 15;
        if cy < CHUNKS_Y {
            let ch = self.get_chunk(cx, cy, cz);
            if !ch.is_empty() {
                for ly in start_ly..16 {
                    if is_opaque(ch.get(ux, ly, uz)) {
                        return 0.26;
                    }
                }
            }
            cy += 1;
        }
        while cy < CHUNKS_Y {
            let ch = self.get_chunk(cx, cy, cz);
            match ch {
                ChunkStorage::Air => {}
                ChunkStorage::Uniform(m) => {
                    if is_opaque(*m) {
                        return 0.26;
                    }
                }
                _ => {
                    for ly in 0..16 {
                        if is_opaque(ch.get(ux, ly, uz)) {
                            return 0.26;
                        }
                    }
                }
            }
            cy += 1;
        }
        1.0
    }
}
