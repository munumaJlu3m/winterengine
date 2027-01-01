use crate::voxel::{WORLD_METERS_X, WORLD_METERS_Z};

pub const TRACK_RES: usize = 2048; // ~6.7 px/m across 304x304m city
pub const TRACK_TILE: usize = 128; // 128x128 px per tile
pub const TRACK_TILES: usize = TRACK_RES / TRACK_TILE; // 16x16 tiles = 256 tiles

pub struct TrackMap {
    pub data: Vec<u8>,
    pub dirty_tiles: [bool; TRACK_TILES * TRACK_TILES],
    pub touched_tiles: [bool; TRACK_TILES * TRACK_TILES],
    pub any_dirty: bool,
}

impl TrackMap {
    pub fn new() -> Self {
        Self {
            data: vec![0u8; TRACK_RES * TRACK_RES * 4],
            dirty_tiles: [false; TRACK_TILES * TRACK_TILES],
            touched_tiles: [false; TRACK_TILES * TRACK_TILES],
            any_dirty: false,
        }
    }

    pub fn clear(&mut self) {
        self.data.fill(0);
        self.dirty_tiles.fill(true);
        self.touched_tiles.fill(false);
        self.any_dirty = true;
    }

    #[inline]
    fn world_to_px(wx: f32, wz: f32) -> (f32, f32) {
        (
            (wx / WORLD_METERS_X) * TRACK_RES as f32,
            (wz / WORLD_METERS_Z) * TRACK_RES as f32,
        )
    }

    #[inline]
    fn mark_px(&mut self, px: usize, py: usize) {
        let tid = (py / TRACK_TILE) * TRACK_TILES + (px / TRACK_TILE);
        self.dirty_tiles[tid] = true;
        self.touched_tiles[tid] = true;
        self.any_dirty = true;
    }

    pub fn stamp_footprint(&mut self, wx: f32, wz: f32, yaw: f32, left: bool) {
        let side = if left { -1.0 } else { 1.0 };
        let cos_y = yaw.cos();
        let sin_y = yaw.sin();
        let fx = wx + cos_y * side * 0.12;
        let fz = wz + sin_y * side * 0.12;
        let (cx, cy) = Self::world_to_px(fx, fz);

        let fwd_x = sin_y;
        let fwd_z = -cos_y;
        let rgt_x = cos_y;
        let rgt_z = sin_y;

        let px_per_m = TRACK_RES as f32 / WORLD_METERS_X;
        let half_len = (0.145 * px_per_m).max(0.95);
        let half_wid = (0.068 * px_per_m).max(0.55);

        let min_x = (cx - 2.5).floor().max(0.0) as usize;
        let max_x = (cx + 2.5).ceil().min((TRACK_RES - 1) as f32) as usize;
        let min_y = (cy - 2.5).floor().max(0.0) as usize;
        let max_y = (cy + 2.5).ceil().min((TRACK_RES - 1) as f32) as usize;

        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let dx = px as f32 + 0.5 - cx;
                let dy = py as f32 + 0.5 - cy;
                let u = dx * fwd_x + dy * fwd_z;
                let v = dx * rgt_x + dy * rgt_z;
                let norm = (u / half_len).powi(2) + (v / half_wid).powi(2);
                if norm <= 1.25 {
                    let strength = ((1.25 - norm) / 1.25).powf(0.8).clamp(0.0, 1.0);
                    let idx = (py * TRACK_RES + px) * 4;
                    let depth = (strength * 145.0) as u8;
                    if depth > self.data[idx] {
                        self.data[idx] = depth;
                        self.mark_px(px, py);
                    }
                }
            }
        }
    }

    pub fn stamp_tire_segment(&mut self, x0: f32, z0: f32, x1: f32, z1: f32, width_m: f32, intensity: f32) {
        let (ax, ay) = Self::world_to_px(x0, z0);
        let (bx, by) = Self::world_to_px(x1, z1);
        let dx = bx - ax;
        let dy = by - ay;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.01 {
            return;
        }
        let px_per_m = TRACK_RES as f32 / WORLD_METERS_X;
        let nx = -dy / len;
        let ny = dx / len;
        let steps = (len * 2.0).ceil().max(1.0) as i32;
        let half_w = (width_m * 0.5 * px_per_m).max(0.75);
        let ri = (half_w + 1.0).ceil() as i32;
        let inten = intensity.clamp(0.15, 1.35);

        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let px_c = ax + dx * t;
            let py_c = ay + dy * t;
            let ix0 = (px_c.floor() as i32 - ri).max(0);
            let ix1 = (px_c.ceil() as i32 + ri).min(TRACK_RES as i32 - 1);
            let iy0 = (py_c.floor() as i32 - ri).max(0);
            let iy1 = (py_c.ceil() as i32 + ri).min(TRACK_RES as i32 - 1);
            for py in iy0..=iy1 {
                for px in ix0..=ix1 {
                    let rx = px as f32 + 0.5 - px_c;
                    let ry = py as f32 + 0.5 - py_c;
                    let across = (rx * nx + ry * ny).abs();
                    if across <= half_w + 0.65 {
                        let u = across / (half_w + 0.55);
                        let edge = (1.0 - u * u).max(0.0).powf(1.35);
                        let groove = 0.78 + 0.22 * (u * 5.2).cos().abs();
                        let micro = 0.88 + 0.12 * ((px * 53 + py * 97 + s * 7) & 15) as f32 / 15.0;
                        let val = edge * groove * micro * inten;

                        let idx = (py as usize * TRACK_RES + px as usize) * 4;
                        let snow_depth = (val * 130.0).clamp(0.0, 175.0) as u8;
                        let rubber = (val * 95.0).clamp(0.0, 145.0) as u8;
                        let mut changed = false;
                        if snow_depth > self.data[idx] {
                            self.data[idx] = snow_depth;
                            changed = true;
                        }
                        if rubber > self.data[idx + 1] {
                            self.data[idx + 1] = rubber;
                            changed = true;
                        }
                        if changed {
                            self.mark_px(px as usize, py as usize);
                        }
                    }
                }
            }
        }
    }

    pub fn stamp_scorch(&mut self, wx: f32, wz: f32, radius_m: f32) {
        let (cx, cy) = Self::world_to_px(wx, wz);
        let rad = radius_m * (TRACK_RES as f32 / WORLD_METERS_X);
        let ri = rad.ceil() as i32;
        let ix0 = (cx.floor() as i32 - ri).max(0);
        let ix1 = (cx.ceil() as i32 + ri).min(TRACK_RES as i32 - 1);
        let iy0 = (cy.floor() as i32 - ri).max(0);
        let iy1 = (cy.ceil() as i32 + ri).min(TRACK_RES as i32 - 1);
        for py in iy0..=iy1 {
            for px in ix0..=ix1 {
                let d = ((px as f32 + 0.5 - cx).powi(2) + (py as f32 + 0.5 - cy).powi(2)).sqrt();
                if d <= rad {
                    let f = (1.0 - d / rad).powf(0.95);
                    let jitter = ((((px * 73) ^ (py * 139)) & 31) as f32 / 31.0) * 0.28;
                    let strength = ((f + jitter * f).clamp(0.0, 1.0) * 235.0) as u8;
                    let idx = (py as usize * TRACK_RES + px as usize) * 4;
                    let nr = self.data[idx].max(strength / 3);
                    let nb = self.data[idx + 2].max(strength);
                    if nr != self.data[idx] || nb != self.data[idx + 2] {
                        self.data[idx] = nr;
                        self.data[idx + 2] = nb;
                        self.mark_px(px as usize, py as usize);
                    }
                }
            }
        }
    }

    pub fn stamp_stain(&mut self, wx: f32, wz: f32, radius_m: f32, intensity: f32) {
        let (cx, cy) = Self::world_to_px(wx, wz);
        let rad = radius_m * (TRACK_RES as f32 / WORLD_METERS_X);
        let ri = rad.ceil() as i32;
        let ix0 = (cx.floor() as i32 - ri).max(0);
        let ix1 = (cx.ceil() as i32 + ri).min(TRACK_RES as i32 - 1);
        let iy0 = (cy.floor() as i32 - ri).max(0);
        let iy1 = (cy.ceil() as i32 + ri).min(TRACK_RES as i32 - 1);
        for py in iy0..=iy1 {
            for px in ix0..=ix1 {
                let d = ((px as f32 + 0.5 - cx).powi(2) + (py as f32 + 0.5 - cy).powi(2)).sqrt();
                if d <= rad {
                    let f = (1.0 - d / rad).clamp(0.0, 1.0);
                    let noise = (((px * 193 + py * 317) & 15) as f32 / 15.0) * 0.35 + 0.65;
                    let v = (f * noise * intensity * 215.0).clamp(0.0, 235.0) as u8;
                    let idx = (py as usize * TRACK_RES + px as usize) * 4;
                    if v > self.data[idx + 3] {
                        self.data[idx + 3] = v;
                        self.mark_px(px as usize, py as usize);
                    }
                }
            }
        }
    }

    /// Scans ONLY touched 128x128 tiles instead of all 4.19M pixels!
    pub fn encode_sparse(&self) -> Vec<(u32, [u8; 4])> {
        let mut out = Vec::new();
        for ty in 0..TRACK_TILES {
            for tx in 0..TRACK_TILES {
                if !self.touched_tiles[ty * TRACK_TILES + tx] {
                    continue;
                }
                let py0 = ty * TRACK_TILE;
                let px0 = tx * TRACK_TILE;
                for py in py0..py0 + TRACK_TILE {
                    let row = py * TRACK_RES;
                    for px in px0..px0 + TRACK_TILE {
                        let i = row + px;
                        let o = i * 4;
                        let p = [self.data[o], self.data[o + 1], self.data[o + 2], self.data[o + 3]];
                        if p != [0, 0, 0, 0] {
                            out.push((i as u32, p));
                        }
                    }
                }
            }
        }
        out
    }

    pub fn decode_sparse(&mut self, entries: &[(u32, [u8; 4])]) {
        self.clear();
        let total = TRACK_RES * TRACK_RES;
        for &(i, px) in entries {
            let idx = i as usize;
            if idx < total {
                let o = idx * 4;
                self.data[o..o + 4].copy_from_slice(&px);
                let py = idx / TRACK_RES;
                let px_x = idx % TRACK_RES;
                self.touched_tiles[(py / TRACK_TILE) * TRACK_TILES + (px_x / TRACK_TILE)] = true;
            }
        }
        self.dirty_tiles.fill(true);
        self.any_dirty = true;
    }
}
