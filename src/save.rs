use crate::entities::{Door, FilterMode, GameState, NpcFigure, PartKind, PhysObject, TimeOfDay, ToolKind, Vehicle};
use crate::tracks::{TrackMap, TRACK_RES};
use crate::voxel::{Mat, VoxelWorld, WORLD_X, WORLD_Y, WORLD_Z};
use glam::{Quat, Vec3};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SAVES_DIR: &str = "saves";
const MAGIC: &[u8; 4] = b"WNT4";
const VERSION: u32 = 4;

const MAX_VEHICLES: usize = 512;
const MAX_DOORS: usize = 2048;
const MAX_NPCS: usize = 2048;
const MAX_OBJECTS: usize = 16384;
const MAX_DELTAS: usize = 4_000_000;
const MAX_TRACKS: usize = TRACK_RES * TRACK_RES;

#[derive(Clone, Debug)]
pub struct SaveEntry {
    pub path: PathBuf,
    pub name: String,
    pub saved_unix: u64,
    pub time_of_day: TimeOfDay,
    pub voxel_deltas: u32,
    pub object_count: u32,
    pub size_bytes: u64,
}

impl SaveEntry {
    pub fn date_label(&self) -> String {
        format_unix_ru(self.saved_unix)
    }
}

fn local_tz_offset_secs() -> i64 {
    static OFFSET: OnceLock<i64> = OnceLock::new();
    *OFFSET.get_or_init(|| {
        let out = std::process::Command::new("date").arg("+%z").output().ok();
        if let Some(o) = out {
            let s = String::from_utf8_lossy(&o.stdout);
            let t = s.trim();
            if t.len() == 5 && (t.starts_with('+') || t.starts_with('-')) {
                let sign = if t.starts_with('-') { -1i64 } else { 1i64 };
                if let (Ok(hh), Ok(mm)) = (t[1..3].parse::<i64>(), t[3..5].parse::<i64>()) {
                    return sign * (hh * 3600 + mm * 60);
                }
            }
        }
        0
    })
}

pub fn format_unix_ru(secs: u64) -> String {
    let s = (secs as i64 + local_tz_offset_secs()).max(0);
    let days = s / 86400;
    let tod = s % 86400;
    let hour = tod / 3600;
    let min = (tod % 3600) / 60;
    // Howard Hinnant civil-from-days
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let month = match m {
        1 => "янв", 2 => "фев", 3 => "мар", 4 => "апр", 5 => "мая", 6 => "июн",
        7 => "июл", 8 => "авг", 9 => "сен", 10 => "окт", 11 => "ноя", _ => "дек",
    };
    format!("{} {}, {:02}:{:02}", d, month, hour, min)
}

pub fn default_save_name_now() -> String {
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format!("Район · {}", format_unix_ru(ts))
}

/// Pack (x:12, z:12, y:9, mat:7) into 5 compact bytes!
#[inline]
fn pack_delta(x: i32, y: i32, z: i32, mat: u8) -> [u8; 5] {
    let ux = (x.clamp(0, 4095) as u64) & 0xFFF;
    let uz = (z.clamp(0, 4095) as u64) & 0xFFF;
    let uy = (y.clamp(0, 511) as u64) & 0x1FF;
    let um = (mat.min(127) as u64) & 0x7F;
    let v = ux | (uz << 12) | (uy << 24) | (um << 33);
    let b = v.to_le_bytes();
    [b[0], b[1], b[2], b[3], b[4]]
}

#[inline]
fn unpack_delta(b: &[u8]) -> ([i32; 3], u8) {
    let v = u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], 0, 0, 0]);
    let x = (v & 0xFFF) as i32;
    let z = ((v >> 12) & 0xFFF) as i32;
    let y = ((v >> 24) & 0x1FF) as i32;
    let m = ((v >> 33) & 0x7F) as u8;
    ([x, y, z], m)
}

struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) { self.0.push(v); }
    fn bool(&mut self, v: bool) { self.0.push(if v { 1 } else { 0 }); }
    fn u32(&mut self, v: u32) { self.0.extend_from_slice(&v.to_le_bytes()); }
    fn u64(&mut self, v: u64) { self.0.extend_from_slice(&v.to_le_bytes()); }
    fn f32(&mut self, v: f32) { self.0.extend_from_slice(&v.to_le_bytes()); }
    fn str_utf8(&mut self, s: &str) {
        let mut b = s.as_bytes();
        if b.len() > 256 {
            let mut cut = 256;
            while cut > 0 && !s.is_char_boundary(cut) {
                cut -= 1;
            }
            b = &b[..cut];
        }
        self.u32(b.len() as u32);
        self.0.extend_from_slice(b);
    }
    fn vec3(&mut self, v: Vec3) {
        self.f32(v.x);
        self.f32(v.y);
        self.f32(v.z);
    }
    fn quat(&mut self, q: Quat) {
        self.f32(q.x);
        self.f32(q.y);
        self.f32(q.z);
        self.f32(q.w);
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        if n > self.remaining() {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "truncated save"));
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u8(&mut self) -> io::Result<u8> { Ok(self.take(1)?[0]) }
    fn bool(&mut self) -> io::Result<bool> { Ok(self.u8()? != 0) }
    fn u32(&mut self) -> io::Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&mut self) -> io::Result<u64> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }
    fn f32(&mut self) -> io::Result<f32> {
        let b = self.take(4)?;
        let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if !v.is_finite() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "non-finite float in save"));
        }
        Ok(v)
    }
    fn str_utf8(&mut self) -> io::Result<String> {
        let len = self.u32()? as usize;
        if len > 256 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "bad string length"));
        }
        let b = self.take(len)?;
        Ok(String::from_utf8_lossy(b).into_owned())
    }
    fn vec3(&mut self) -> io::Result<Vec3> { Ok(Vec3::new(self.f32()?, self.f32()?, self.f32()?)) }
    fn quat(&mut self) -> io::Result<Quat> {
        let q = Quat::from_xyzw(self.f32()?, self.f32()?, self.f32()?, self.f32()?);
        if q.length_squared() < 1e-6 {
            Ok(Quat::IDENTITY)
        } else {
            Ok(q.normalize())
        }
    }
    fn checked_count(&mut self, max_allowed: usize, min_bytes_each: usize) -> io::Result<usize> {
        let n = self.u32()? as usize;
        if n > max_allowed {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "save count exceeds limit"));
        }
        if min_bytes_each > 0 && n > self.remaining() / min_bytes_each {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "save count exceeds remaining bytes"));
        }
        Ok(n)
    }
}

pub fn new_slot_path(label_ascii: &str) -> PathBuf {
    let _ = fs::create_dir_all(SAVES_DIR);
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    Path::new(SAVES_DIR).join(format!("{}_{}.bin", label_ascii, ts))
}

pub fn list_saves() -> Vec<SaveEntry> {
    let mut entries = Vec::new();
    let Ok(rd) = fs::read_dir(SAVES_DIR) else {
        return entries;
    };
    for item in rd.flatten() {
        let path = item.path();
        if path.extension().and_then(|e| e.to_str()) != Some("bin") {
            continue;
        }
        let Ok(meta) = item.metadata() else { continue };
        let Ok(mut f) = fs::File::open(&path) else { continue };
        // Read up to 512 bytes — fits magic(4) + ver(4) + len(4) + name(<=256) + meta(17) comfortably!
        let mut head = vec![0u8; 512.min(meta.len() as usize)];
        if f.read_exact(&mut head).is_err() {
            continue;
        }
        let mut r = Reader { data: &head, pos: 0 };
        if r.take(4).ok() != Some(MAGIC.as_slice()) {
            continue;
        }
        if r.u32().ok() != Some(VERSION) {
            continue;
        }
        let Ok(name) = r.str_utf8() else { continue };
        let Ok(saved_unix) = r.u64() else { continue };
        let Ok(tod) = r.u8() else { continue };
        let Ok(vox_deltas) = r.u32() else { continue };
        let Ok(obj_count) = r.u32() else { continue };
        entries.push(SaveEntry {
            path,
            name,
            saved_unix,
            time_of_day: TimeOfDay::from_u8(tod),
            voxel_deltas: vox_deltas,
            object_count: obj_count,
            size_bytes: meta.len(),
        });
    }
    entries.sort_by(|a, b| b.saved_unix.cmp(&a.saved_unix));
    entries
}

pub fn delete_save(path: &Path) -> io::Result<()> {
    fs::remove_file(path)
}

pub fn rename_save(path: &Path, new_name: &str) -> io::Result<()> {
    let mut buf = Vec::new();
    fs::File::open(path)?.read_to_end(&mut buf)?;
    let mut r = Reader { data: &buf, pos: 0 };
    if r.take(4)? != MAGIC {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad magic"));
    }
    if r.u32()? != VERSION {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad version"));
    }
    let _old = r.str_utf8()?;
    let rest_pos = r.pos;
    let mut w = Writer(Vec::with_capacity(buf.len() + 64));
    w.0.extend_from_slice(MAGIC);
    w.u32(VERSION);
    w.str_utf8(new_name.trim());
    w.0.extend_from_slice(&buf[rest_pos..]);
    atomic_write(path, &w.0)
}

fn atomic_write(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("bin.tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)
}

pub fn save_world(
    path: &Path,
    display_name: &str,
    world: &VoxelWorld,
    tracks: &TrackMap,
    state: &GameState,
) -> io::Result<usize> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let vox_deltas = world.compute_deltas();
    let now_unix = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);

    let mut w = Writer(Vec::with_capacity(64 * 1024));
    w.0.extend_from_slice(MAGIC);
    w.u32(VERSION);
    w.str_utf8(display_name);
    w.u64(now_unix);
    w.u8(state.time_of_day as u8);
    w.u32(vox_deltas.len() as u32);
    w.u32(state.objects.len() as u32);

    w.u8(state.filter_mode as u8);
    w.bool(state.auto_cycle_time);
    w.f32(state.time_cycle_t);
    w.u32(state.next_id);

    let p = &state.player;
    w.vec3(p.pos);
    w.vec3(p.vel);
    w.f32(p.yaw);
    w.f32(p.pitch);
    w.bool(p.on_ground);
    w.bool(p.crouching);
    w.bool(p.flashlight_on);
    w.u8(p.active_tool as u8);
    for owned in p.owned_tools {
        w.bool(owned);
    }
    w.bool(p.in_vehicle.is_some());
    w.u32(p.in_vehicle.unwrap_or(0));
    w.u32(p.ammo_pistol);
    w.u32(p.ammo_shotgun);
    w.u32(p.charges_left);

    w.u32(state.vehicles.len() as u32);
    for v in &state.vehicles {
        w.u32(v.id);
        w.vec3(v.pos);
        w.f32(v.yaw);
        w.f32(v.pitch);
        w.f32(v.roll);
        w.vec3(v.vel);
        w.f32(v.steer_angle);
        w.f32(v.speed);
        w.f32(v.wheel_spin);
        w.u8(v.color_mat as u8);
        w.bool(v.is_wagon);
        w.bool(v.headlights_on);
        w.f32(v.health);
        w.bool(v.wrecked);
    }

    w.u32(state.doors.len() as u32);
    for d in &state.doors {
        w.u32(d.id);
        w.vec3(d.hinge_pos);
        w.f32(d.width);
        w.f32(d.height);
        w.f32(d.base_yaw);
        w.f32(d.angle);
        w.f32(d.target_angle);
        w.bool(d.open);
        w.bool(d.broken);
        w.u8(d.mat as u8);
        w.bool(d.is_exterior);
    }

    w.u32(state.npcs.len() as u32);
    for n in &state.npcs {
        w.u32(n.id);
        w.vec3(n.pos);
        w.f32(n.yaw);
        w.u8(n.coat_mat as u8);
        w.u8(n.hat_mat as u8);
        w.u8(n.pants_mat as u8);
        w.bool(n.alive);
        w.f32(n.idle_phase);
    }

    w.u32(state.objects.len() as u32);
    for o in &state.objects {
        w.u32(o.id);
        w.u8(o.kind as u8);
        w.vec3(o.pos);
        w.vec3(o.vel);
        w.quat(o.rot);
        w.vec3(o.ang_vel);
        w.vec3(o.half_extents);
        w.u8(o.mat as u8);
        w.bool(o.sleeping);
        w.f32(o.fuse);
        w.bool(o.stained);
        w.u32(o.ammo);
        w.f32(o.hp);
        w.bool(o.stuck);
    }

    // Compact 5-byte packed voxel deltas (count is already in header!)
    for ([x, y, z], mat) in vox_deltas {
        let p = pack_delta(x, y, z, mat);
        w.0.extend_from_slice(&p);
    }

    // Compact TrackMap entries (delta-encoded indices with varint? Simple 8-byte sparse with RLE for same-pixel runs!)
    let mut track_entries = tracks.encode_sparse();
    track_entries.sort_unstable_by_key(|&(i, _)| i);
    w.u32(track_entries.len() as u32);
    let mut idx = 0usize;
    let mut prev_pos = 0u32;
    let mut raw_blocks: Vec<u8> = Vec::with_capacity(track_entries.len() * 6);
    while idx < track_entries.len() {
        let (p, px) = track_entries[idx];
        let mut run = 1u8;
        while idx + (run as usize) < track_entries.len()
            && (run as usize) < 255
            && track_entries[idx + run as usize].0 == p + run as u32
            && track_entries[idx + run as usize].1 == px
        {
            run += 1;
        }
        let delta = p - prev_pos;
        prev_pos = p + run as u32;
        raw_blocks.extend_from_slice(&delta.to_le_bytes());
        raw_blocks.push(run);
        raw_blocks.extend_from_slice(&px);
        idx += run as usize;
    }
    w.u32(raw_blocks.len() as u32);
    w.0.extend_from_slice(&raw_blocks);

    let len = w.0.len();
    atomic_write(path, &w.0)?;
    Ok(len)
}

pub fn load_world(path: &Path, world: &mut VoxelWorld, tracks: &mut TrackMap, state: &mut GameState) -> io::Result<String> {
    let mut buf = Vec::new();
    fs::File::open(path)?.read_to_end(&mut buf)?;
    load_world_bytes(&buf, world, tracks, state)
}

pub fn load_world_bytes(buf: &[u8], world: &mut VoxelWorld, tracks: &mut TrackMap, state: &mut GameState) -> io::Result<String> {
    let mut r = Reader { data: buf, pos: 0 };

    if r.take(4)? != MAGIC {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad save magic"));
    }
    if r.u32()? != VERSION {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "unsupported save version"));
    }
    let name = r.str_utf8()?;
    let _saved_unix = r.u64()?;
    let tod = TimeOfDay::from_u8(r.u8()?);
    let vd_len = r.u32()? as usize;
    let hdr_objs = r.u32()? as usize;

    let filter = FilterMode::from_u8(r.u8()?);
    let auto_cycle = r.bool()?;
    let time_cycle_t = r.f32()?.clamp(0.0, 1.0);
    let next_id = r.u32()?;

    let p_pos = r.vec3()?;
    let p_vel = r.vec3()?;
    let p_yaw = r.f32()?;
    let p_pitch = r.f32()?;
    let p_ground = r.bool()?;
    let p_crouch = r.bool()?;
    let p_flash = r.bool()?;
    let p_tool = ToolKind::from_u8(r.u8()?);
    let mut owned = [false; 5];
    for item in &mut owned {
        *item = r.bool()?;
    }
    let in_veh = r.bool()?;
    let veh_id = r.u32()?;
    let ammo_pistol = r.u32()?;
    let ammo_shotgun = r.u32()?;
    let charges_left = r.u32()?;

    let vc = r.checked_count(MAX_VEHICLES, 51)?;
    let mut vehicles = Vec::with_capacity(vc);
    for _ in 0..vc {
        vehicles.push(Vehicle {
            id: r.u32()?,
            pos: r.vec3()?,
            yaw: r.f32()?,
            pitch: r.f32()?,
            roll: r.f32()?,
            vel: r.vec3()?,
            steer_angle: r.f32()?,
            speed: r.f32()?,
            wheel_spin: r.f32()?,
            color_mat: Mat::from_u8(r.u8()?),
            is_wagon: r.bool()?,
            headlights_on: r.bool()?,
            braking: false,
            health: r.f32()?,
            wrecked: r.bool()?,
            prev_wheel_pos: [Vec3::ZERO; 4],
            wheels_init: false,
        });
    }

    let dc = r.checked_count(MAX_DOORS, 40)?;
    let mut doors = Vec::with_capacity(dc);
    for _ in 0..dc {
        doors.push(Door {
            id: r.u32()?,
            hinge_pos: r.vec3()?,
            width: r.f32()?,
            height: r.f32()?,
            base_yaw: r.f32()?,
            angle: r.f32()?,
            target_angle: r.f32()?,
            open: r.bool()?,
            broken: r.bool()?,
            mat: Mat::from_u8(r.u8()?),
            is_exterior: r.bool()?,
        });
    }

    let nc = r.checked_count(MAX_NPCS, 28)?;
    let mut npcs = Vec::with_capacity(nc);
    for _ in 0..nc {
        npcs.push(NpcFigure {
            id: r.u32()?,
            pos: r.vec3()?,
            yaw: r.f32()?,
            coat_mat: Mat::from_u8(r.u8()?),
            hat_mat: Mat::from_u8(r.u8()?),
            pants_mat: Mat::from_u8(r.u8()?),
            alive: r.bool()?,
            idle_phase: r.f32()?,
        });
    }

    let oc = r.checked_count(MAX_OBJECTS, 79)?;
    if hdr_objs > MAX_OBJECTS {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad header object count"));
    }
    let mut objects = Vec::with_capacity(oc);
    for _ in 0..oc {
        objects.push(PhysObject {
            id: r.u32()?,
            kind: PartKind::from_u8(r.u8()?),
            pos: r.vec3()?,
            vel: r.vec3()?,
            rot: r.quat()?,
            ang_vel: r.vec3()?,
            half_extents: r.vec3()?,
            mat: Mat::from_u8(r.u8()?),
            sleeping: r.bool()?,
            sleep_timer: 2.0,
            fuse: r.f32()?,
            stained: r.bool()?,
            ammo: r.u32()?,
            hp: r.f32()?,
            stuck: r.bool()?,
        });
    }

    if vd_len > MAX_DELTAS || vd_len > r.remaining() / 5 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid delta count"));
    }
    let mut vox_deltas = Vec::with_capacity(vd_len);
    for _ in 0..vd_len {
        let b = r.take(5)?;
        let ([x, y, z], m) = unpack_delta(b);
        if x < WORLD_X as i32 && y < WORLD_Y as i32 && z < WORLD_Z as i32 {
            vox_deltas.push(([x, y, z], m));
        }
    }

    let track_total = r.checked_count(MAX_TRACKS, 0)?;
    let raw_len = r.u32()? as usize;
    if raw_len > r.remaining() {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "truncated track block"));
    }
    let raw = r.take(raw_len)?;
    let mut track_entries = Vec::with_capacity(track_total.min(raw_len / 9 + 1));
    let mut off = 0usize;
    let mut cursor = 0u32;
    while off + 9 <= raw.len() {
        let delta = u32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
        let run = raw[off + 4];
        let px = [raw[off + 5], raw[off + 6], raw[off + 7], raw[off + 8]];
        off += 9;
        cursor = cursor.saturating_add(delta);
        for _ in 0..run {
            if (cursor as usize) < MAX_TRACKS && track_entries.len() < track_total {
                track_entries.push((cursor, px));
            }
            cursor = cursor.saturating_add(1);
        }
    }

    // Commit state cleanly only after full parse succeeds!
    state.time_of_day = tod;
    state.filter_mode = filter;
    state.auto_cycle_time = auto_cycle;
    state.time_cycle_t = time_cycle_t;
    state.next_id = next_id;
    state.player.pos = p_pos;
    state.player.vel = p_vel;
    state.player.yaw = p_yaw;
    state.player.pitch = p_pitch.clamp(-1.45, 1.45);
    state.player.on_ground = p_ground;
    state.player.crouching = p_crouch;
    state.player.flashlight_on = p_flash;
    state.player.active_tool = p_tool;
    state.player.owned_tools = owned;
    // C2 fix: validate in_vehicle exists and is not wrecked!
    state.player.in_vehicle = if in_veh && vehicles.iter().any(|v| v.id == veh_id && !v.wrecked) {
        Some(veh_id)
    } else {
        None
    };
    state.player.ammo_pistol = ammo_pistol;
    state.player.ammo_shotgun = ammo_shotgun;
    state.player.charges_left = charges_left;
    state.player.grabbed_obj = None;
    state.player.cam_y_smooth = state.player.pos.y + state.player.eye_height();

    state.vehicles = vehicles;
    state.doors = doors;
    state.npcs = npcs;
    state.objects = objects;
    world.apply_deltas(&vox_deltas);
    tracks.decode_sparse(&track_entries);
    state.projectiles.clear();
    state.flashes.clear();
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_unpack_delta_roundtrip() {
        for &(x, y, z, m) in &[(0, 0, 0, 0), (2431, 287, 2431, 81), (1234, 145, 987, 62)] {
            let p = pack_delta(x, y, z, m);
            let ([ux, uy, uz], um) = unpack_delta(&p);
            assert_eq!((ux, uy, uz, um), (x, y, z, m));
        }
    }

    #[test]
    fn corrupt_save_rejected_no_oom() {
        let mut world = VoxelWorld::new_empty();
        let mut tracks = TrackMap::new();
        let mut state = crate::init_world_for_test();
        let mut bad = Vec::new();
        bad.extend_from_slice(MAGIC);
        bad.extend_from_slice(&VERSION.to_le_bytes());
        bad.extend_from_slice(&0u32.to_le_bytes()); // name len
        bad.extend_from_slice(&0u64.to_le_bytes()); // unix
        bad.push(0); // tod
        bad.extend_from_slice(&u32::MAX.to_le_bytes()); // bogus deltas
        bad.extend_from_slice(&0u32.to_le_bytes()); // objs
        let res = load_world_bytes(&bad, &mut world, &mut tracks, &mut state);
        assert!(res.is_err());
    }
}
