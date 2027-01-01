use crate::entities::{FilterMode, TimeOfDay};
use crate::save::SaveEntry;
use crate::settings::GraphicsSettings;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::path::PathBuf;

pub const ATLAS_W: usize = 1024;
pub const ATLAS_H: usize = 1024;

const FONT_REG_BYTES: &[u8] = include_bytes!("../assets/font_regular.ttf");
const FONT_BOLD_BYTES: &[u8] = include_bytes!("../assets/font_bold.ttf");

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct UiVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub extra: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenMode {
    MainMenu,
    PlayMenu,
    SaveSelect { from_pause: bool },
    Settings { from_pause: bool },
    Controls { from_pause: bool },
    Sandbox,
    Paused,
    Playing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnKind {
    Car,
    FuelBarrel,
    Crate,
    AmmoBox,
    Dummy,
}

#[derive(Clone, Debug)]
pub enum UiAction {
    OpenPlayMenu,
    OpenSaveSelect { from_pause: bool },
    StartNewGame,
    LoadSave(PathBuf),
    DeleteSave(PathBuf),
    BeginRenameSave(PathBuf, String),
    ScrollSaves(i32),
    SaveCurrentGame,
    ResumeGame,
    OpenSettings { from_pause: bool },
    OpenControls { from_pause: bool },
    GoMainMenu,
    Back,
    Quit,
    SetTimeOfDay(TimeOfDay),
    SetFilter(FilterMode),
    SetShadowQuality(u8),
    ToggleSnow,
    ToggleAutoCycle,
    ToggleVsync,
    ToggleFps,
    ToggleSlowMo,
    TogglePhotoMode,
    SpawnEntity(SpawnKind),
    ResetSettings,
    SetSlider(SliderId, f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderId {
    DrawDistance,
    Bloom,
    Exposure,
    Contrast,
    Saturation,
    FogDensity,
    Vignette,
    Fov,
    MouseSens,
}

struct GlyphInfo {
    uv0: [f32; 2],
    uv1: [f32; 2],
    w: f32,
    h: f32,
    off_x: f32,
    off_y: f32,
    advance: f32,
}

pub struct FontAtlas {
    pub pixels: Vec<u8>,
    regular: HashMap<char, GlyphInfo>,
    bold: HashMap<char, GlyphInfo>,
}

impl FontAtlas {
    pub fn load_embedded() -> Self {
        let mut pixels = vec![0u8; ATLAS_W * ATLAS_H];
        let mut pen_x = 2usize;
        let mut pen_y = 2usize;
        let mut row_h = 0usize;

        let mut regular = HashMap::new();
        let mut bold = HashMap::new();

        if let Ok(fr) = FontRef::try_from_slice(FONT_REG_BYTES) {
            bake_face(&fr, 28.0, &mut pixels, &mut pen_x, &mut pen_y, &mut row_h, &mut regular);
        }
        if let Ok(fb) = FontRef::try_from_slice(FONT_BOLD_BYTES) {
            bake_face(&fb, 38.0, &mut pixels, &mut pen_x, &mut pen_y, &mut row_h, &mut bold);
        }

        Self { pixels, regular, bold }
    }

    pub fn measure(&self, text: &str, size_px: f32, is_bold: bool) -> f32 {
        let map = if is_bold { &self.bold } else { &self.regular };
        let base = if is_bold { 38.0 } else { 28.0 };
        let s = size_px / base;
        text.chars().map(|ch| map.get(&ch).map_or(size_px * 0.45, |g| g.advance * s)).sum()
    }
}

fn bake_face(
    font: &FontRef<'_>,
    px: f32,
    pixels: &mut [u8],
    pen_x: &mut usize,
    pen_y: &mut usize,
    row_h: &mut usize,
    out: &mut HashMap<char, GlyphInfo>,
) {
    let scale = PxScale::from(px);
    let scaled = font.as_scaled(scale);
    let ascent = scaled.ascent();

    let mut chars: Vec<char> = (32u8..=126).map(|c| c as char).collect();
    for cp in 0x0400u32..=0x045Fu32 {
        if let Some(ch) = char::from_u32(cp) {
            chars.push(ch);
        }
    }
    for ch in ['—', '–', '•', '°', '№', '«', '»', '·', '…', '×', '↑', '↓', '✎'] {
        chars.push(ch);
    }

    for ch in chars {
        let gid = scaled.glyph_id(ch);
        let advance = scaled.h_advance(gid);
        if let Some(outlined) = font.outline_glyph(gid.with_scale(scale)) {
            let bb = outlined.px_bounds();
            let gw = (bb.width().ceil() as usize).max(1);
            let gh = (bb.height().ceil() as usize).max(1);
            if *pen_x + gw + 3 >= ATLAS_W {
                *pen_x = 2;
                *pen_y += *row_h + 4;
                *row_h = 0;
            }
            if *pen_y + gh + 3 >= ATLAS_H {
                break;
            }
            outlined.draw(|lx, ly, cov| {
                let tx = *pen_x + lx as usize;
                let ty = *pen_y + ly as usize;
                if tx < ATLAS_W && ty < ATLAS_H {
                    pixels[ty * ATLAS_W + tx] = (cov * 255.0).clamp(0.0, 255.0) as u8;
                }
            });
            out.insert(
                ch,
                GlyphInfo {
                    uv0: [*pen_x as f32 / ATLAS_W as f32, *pen_y as f32 / ATLAS_H as f32],
                    uv1: [(*pen_x + gw) as f32 / ATLAS_W as f32, (*pen_y + gh) as f32 / ATLAS_H as f32],
                    w: gw as f32,
                    h: gh as f32,
                    off_x: bb.min.x,
                    off_y: bb.min.y + ascent,
                    advance,
                },
            );
            *pen_x += gw + 4;
            *row_h = (*row_h).max(gh);
        } else {
            out.insert(ch, GlyphInfo { uv0: [-1.0, -1.0], uv1: [-1.0, -1.0], w: 0.0, h: 0.0, off_x: 0.0, off_y: 0.0, advance });
        }
    }
}

pub struct UiHitRegion {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: UiAction,
    pub slider_range: Option<(SliderId, f32, f32)>,
}

pub struct UiContext<'a> {
    pub settings: &'a GraphicsSettings,
    pub saves: &'a [SaveEntry],
    pub save_scroll: usize,
    pub renaming: Option<(&'a PathBuf, &'a str)>,
    pub in_vehicle: bool,
    pub photo_mode: bool,
    pub slow_mo: bool,
    pub auto_cycle: bool,
    pub fps: f32,
    pub save_flash: f32,
    pub save_ok: bool,
}

pub struct UiFrame {
    pub verts: Vec<UiVertex>,
    pub regions: Vec<UiHitRegion>,
    width: f32,  // logical virtual coordinates
    height: f32,
    scale: f32,  // physical_px = virtual * scale
    mouse_x: f32,
    mouse_y: f32,
}

impl UiFrame {
    pub fn new(phys_w: u32, phys_h: u32, dpi_scale: f32, mouse_phys_x: f32, mouse_phys_y: f32) -> Self {
        let pw = phys_w.max(1) as f32;
        let ph = phys_h.max(1) as f32;
        // Responsive scaling: respects HiDPI and prevents clipping on small windows!
        let fit = (ph / 720.0).min(pw / 1280.0).clamp(0.55, 2.2);
        let scale = fit.max(dpi_scale * 0.55).min((ph / 690.0).max(0.55));
        Self {
            verts: Vec::with_capacity(14336),
            regions: Vec::with_capacity(64),
            width: pw / scale,
            height: ph / scale,
            scale,
            mouse_x: mouse_phys_x / scale,
            mouse_y: mouse_phys_y / scale,
        }
    }

    fn ndc(&self, x: f32, y: f32) -> [f32; 2] {
        [(x / self.width) * 2.0 - 1.0, 1.0 - (y / self.height) * 2.0]
    }

    fn hovered(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        self.mouse_x >= x && self.mouse_x <= x + w && self.mouse_y >= y && self.mouse_y <= y + h
    }

    fn grad_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let a = self.ndc(x, y);
        let b = self.ndc(x + w, y);
        let c = self.ndc(x + w, y + h);
        let d = self.ndc(x, y + h);
        let uv = [-1.0, -1.0];
        self.verts.extend_from_slice(&[
            UiVertex { pos: a, uv, color, extra: [0.0, 1.0, 0.0, 0.0] },
            UiVertex { pos: b, uv, color, extra: [1.0, 1.0, 0.0, 0.0] },
            UiVertex { pos: c, uv, color, extra: [1.0, 1.0, 0.0, 0.0] },
            UiVertex { pos: a, uv, color, extra: [0.0, 1.0, 0.0, 0.0] },
            UiVertex { pos: c, uv, color, extra: [1.0, 1.0, 0.0, 0.0] },
            UiVertex { pos: d, uv, color, extra: [0.0, 1.0, 0.0, 0.0] },
        ]);
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let a = self.ndc(x, y);
        let b = self.ndc(x + w, y);
        let c = self.ndc(x + w, y + h);
        let d = self.ndc(x, y + h);
        let uv = [-1.0, -1.0];
        let ex = [0.0; 4];
        self.verts.extend_from_slice(&[
            UiVertex { pos: a, uv, color, extra: ex },
            UiVertex { pos: b, uv, color, extra: ex },
            UiVertex { pos: c, uv, color, extra: ex },
            UiVertex { pos: a, uv, color, extra: ex },
            UiVertex { pos: c, uv, color, extra: ex },
            UiVertex { pos: d, uv, color, extra: ex },
        ]);
    }

    /// Medium #16 fix: scale-independent normalized SDF encoding (`uv = -10 + lp/hw`)!
    fn round_box(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, border: f32, color: [f32; 4]) {
        let pad = if border < 0.0 { -border } else { 2.0 };
        let hw = (w * 0.5).max(1.0);
        let hh = (h * 0.5).max(1.0);
        let x0 = x - pad;
        let y0 = y - pad;
        let x1 = x + w + pad;
        let y1 = y + h + pad;
        let nx = (hw + pad) / hw;
        let ny = (hh + pad) / hh;
        let l0x = -10.0 - nx;
        let l1x = -10.0 + nx;
        let l0y = -10.0 - ny;
        let l1y = -10.0 + ny;
        let extra = [hw * self.scale, hh * self.scale, (radius * self.scale).max(0.5), border * self.scale];
        let a = self.ndc(x0, y0);
        let b = self.ndc(x1, y0);
        let c = self.ndc(x1, y1);
        let d = self.ndc(x0, y1);
        self.verts.extend_from_slice(&[
            UiVertex { pos: a, uv: [l0x, l0y], color, extra },
            UiVertex { pos: b, uv: [l1x, l0y], color, extra },
            UiVertex { pos: c, uv: [l1x, l1y], color, extra },
            UiVertex { pos: a, uv: [l0x, l0y], color, extra },
            UiVertex { pos: c, uv: [l1x, l1y], color, extra },
            UiVertex { pos: d, uv: [l0x, l1y], color, extra },
        ]);
    }

    fn panel(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        self.round_box(x, y + 6.0, w, h, r, -22.0, [0.0, 0.0, 0.0, 0.42]);
        self.round_box(x, y, w, h, r, 0.0, [0.048, 0.068, 0.102, 0.86]);
        self.round_box(x, y, w, h, r, 1.0, [0.85, 0.92, 1.0, 0.13]);
    }

    fn text(&mut self, font: &FontAtlas, x: f32, y: f32, s: &str, size_px: f32, is_bold: bool, color: [f32; 4]) {
        let map = if is_bold { &font.bold } else { &font.regular };
        let base = if is_bold { 38.0 } else { 28.0 };
        let scale = size_px / base;
        let mut cx = x;
        for ch in s.chars() {
            if let Some(g) = map.get(&ch) {
                if g.w > 0.0 && g.uv0[0] >= 0.0 {
                    let gx = cx + g.off_x * scale;
                    let gy = y + g.off_y * scale;
                    let gw = g.w * scale;
                    let gh = g.h * scale;
                    let a = self.ndc(gx, gy);
                    let b = self.ndc(gx + gw, gy);
                    let c = self.ndc(gx + gw, gy + gh);
                    let d = self.ndc(gx, gy + gh);
                    let ex = [0.0; 4];
                    self.verts.extend_from_slice(&[
                        UiVertex { pos: a, uv: [g.uv0[0], g.uv0[1]], color, extra: ex },
                        UiVertex { pos: b, uv: [g.uv1[0], g.uv0[1]], color, extra: ex },
                        UiVertex { pos: c, uv: [g.uv1[0], g.uv1[1]], color, extra: ex },
                        UiVertex { pos: a, uv: [g.uv0[0], g.uv0[1]], color, extra: ex },
                        UiVertex { pos: c, uv: [g.uv1[0], g.uv1[1]], color, extra: ex },
                        UiVertex { pos: d, uv: [g.uv0[0], g.uv1[1]], color, extra: ex },
                    ]);
                }
                cx += g.advance * scale;
            } else {
                cx += size_px * 0.45;
            }
        }
    }

    fn text_centered(&mut self, font: &FontAtlas, x: f32, y: f32, w: f32, h: f32, s: &str, size_px: f32, is_bold: bool, color: [f32; 4]) {
        let tw = font.measure(s, size_px, is_bold);
        let ty = y + (h - size_px * 1.15) * 0.5 + 1.0;
        self.text(font, x + (w - tw) * 0.5, ty, s, size_px, is_bold, color);
    }

    fn button(&mut self, font: &FontAtlas, x: f32, y: f32, w: f32, h: f32, label: &str, primary: bool, centered: bool, action: UiAction) {
        let hov = self.hovered(x, y, w, h);
        if primary {
            let fill = if hov { [0.98, 0.99, 1.0, 0.98] } else { [0.91, 0.94, 0.98, 0.94] };
            self.round_box(x, y + 3.0, w, h, 10.0, -12.0, [0.0, 0.0, 0.0, 0.28]);
            self.round_box(x, y, w, h, 10.0, 0.0, fill);
            let tc = [0.06, 0.09, 0.14, 1.0];
            if centered {
                self.text_centered(font, x, y, w, h, label, 16.0, true, tc);
            } else {
                let ty = y + (h - 16.0 * 1.15) * 0.5 + 1.0;
                self.text(font, x + 22.0, ty, label, 16.0, true, tc);
            }
        } else {
            let fill = if hov { [0.92, 0.96, 1.0, 0.16] } else { [0.06, 0.09, 0.14, 0.56] };
            let br = if hov { [0.92, 0.96, 1.0, 0.34] } else { [0.92, 0.96, 1.0, 0.12] };
            self.round_box(x, y, w, h, 10.0, 0.0, fill);
            self.round_box(x, y, w, h, 10.0, 1.0, br);
            let tc = if hov { [1.0, 1.0, 1.0, 1.0] } else { [0.89, 0.92, 0.96, 0.92] };
            if centered {
                self.text_centered(font, x, y, w, h, label, 15.5, false, tc);
            } else {
                let ty = y + (h - 15.5 * 1.15) * 0.5 + 1.0;
                self.text(font, x + 22.0, ty, label, 15.5, false, tc);
            }
        }
        self.regions.push(UiHitRegion { x, y, w, h, action, slider_range: None });
    }

    fn pill(&mut self, font: &FontAtlas, x: f32, y: f32, w: f32, h: f32, label: &str, selected: bool, action: UiAction) {
        let hov = self.hovered(x, y, w, h);
        let fill = if selected {
            [0.92, 0.95, 0.99, 0.95]
        } else if hov {
            [0.92, 0.96, 1.0, 0.14]
        } else {
            [0.05, 0.08, 0.13, 0.65]
        };
        self.round_box(x, y, w, h, 8.0, 0.0, fill);
        if !selected {
            self.round_box(x, y, w, h, 8.0, 1.0, [0.9, 0.95, 1.0, if hov { 0.30 } else { 0.11 }]);
        }
        let tc = if selected { [0.06, 0.09, 0.14, 1.0] } else { [0.82, 0.87, 0.93, 0.92] };
        self.text_centered(font, x, y, w, h, label, 12.2, selected, tc);
        self.regions.push(UiHitRegion { x, y, w, h, action, slider_range: None });
    }

    fn slider(
        &mut self,
        font: &FontAtlas,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        value_text: &str,
        val: f32,
        min: f32,
        max: f32,
        id: SliderId,
    ) {
        self.text(font, x, y, label, 13.0, false, [0.85, 0.90, 0.95, 0.90]);
        let vw = font.measure(value_text, 12.5, true);
        self.text(font, x + w - vw, y, value_text, 12.5, true, [0.96, 0.98, 1.0, 0.96]);

        let bar_y = y + 21.0;
        let bar_h = 6.0;
        let t = ((val - min) / (max - min).max(1e-5)).clamp(0.0, 1.0);
        self.round_box(x, bar_y, w, bar_h, 3.0, 0.0, [1.0, 1.0, 1.0, 0.11]);
        if t > 0.01 {
            self.round_box(x, bar_y, (w * t).max(6.0), bar_h, 3.0, 0.0, [0.94, 0.72, 0.42, 0.96]);
        }
        let kx = x + w * t - 7.0;
        self.round_box(kx, bar_y - 4.0, 14.0, 14.0, 7.0, -4.0, [0.0, 0.0, 0.0, 0.35]);
        self.round_box(kx, bar_y - 4.0, 14.0, 14.0, 7.0, 0.0, [0.98, 0.99, 1.0, 1.0]);
        self.regions.push(UiHitRegion {
            x,
            y: bar_y - 8.0,
            w,
            h: bar_h + 16.0,
            action: UiAction::SetSlider(id, val),
            slider_range: Some((id, min, max)),
        });
    }

    pub fn build(&mut self, font: &FontAtlas, mode: ScreenMode, ctx: &UiContext<'_>) {
        let w = self.width;
        let h = self.height;
        let settings = ctx.settings;

        match mode {
            ScreenMode::Playing => {
                // Ultra-clean immersive gameplay HUD: ONLY tiny 3px reticle dot on foot (hidden in Photo Mode & Vehicle!)
                if !ctx.in_vehicle && !ctx.photo_mode {
                    let cx = w * 0.5;
                    let cy = h * 0.5;
                    self.round_box(cx - 2.5, cy - 2.5, 5.0, 5.0, 2.5, 0.0, [0.0, 0.0, 0.0, 0.42]);
                    self.round_box(cx - 1.5, cy - 1.5, 3.0, 3.0, 1.5, 0.0, [0.98, 0.99, 1.0, 0.90]);
                }
                if settings.show_fps && !ctx.photo_mode {
                    let txt = format!("{:.0}", ctx.fps.max(1.0));
                    self.text(font, w - 48.0, 16.0, &txt, 14.0, true, [0.96, 0.98, 1.0, 0.65]);
                }
            }

            ScreenMode::MainMenu => {
                self.grad_rect(0.0, 0.0, 680.0, h, [0.025, 0.04, 0.075, 0.80]);
                let mx = 74.0;
                self.text(font, mx, 186.0, "WINTER", 58.0, true, [0.97, 0.98, 1.0, 0.98]);
                self.round_box(mx + 2.0, 256.0, 44.0, 3.0, 1.5, 0.0, [0.94, 0.72, 0.42, 0.95]);
                self.button(font, mx, 294.0, 276.0, 48.0, "ИГРАТЬ", true, false, UiAction::OpenPlayMenu);
                self.button(font, mx, 354.0, 276.0, 48.0, "НАСТРОЙКИ", false, false, UiAction::OpenSettings { from_pause: false });
                self.button(font, mx, 414.0, 276.0, 48.0, "ВЫХОД", false, false, UiAction::Quit);
            }

            ScreenMode::PlayMenu => {
                self.grad_rect(0.0, 0.0, 680.0, h, [0.025, 0.04, 0.075, 0.84]);
                let mx = 74.0;
                self.text(font, mx, 198.0, "ИГРАТЬ", 38.0, true, [0.97, 0.98, 1.0, 0.98]);
                self.round_box(mx + 2.0, 248.0, 40.0, 3.0, 1.5, 0.0, [0.94, 0.72, 0.42, 0.95]);
                self.button(font, mx, 286.0, 276.0, 48.0, "ПРОДОЛЖИТЬ", true, false, UiAction::OpenSaveSelect { from_pause: false });
                self.button(font, mx, 346.0, 276.0, 48.0, "НОВАЯ ИГРА", false, false, UiAction::StartNewGame);
                self.button(font, mx, 422.0, 276.0, 44.0, "НАЗАД", false, false, UiAction::Back);
            }

            ScreenMode::SaveSelect { from_pause } => {
                self.rect(0.0, 0.0, w, h, [0.02, 0.03, 0.06, 0.56]);
                let pw = 700.0;
                let ph = 540.0;
                let px = (w - pw) * 0.5;
                let py = (h - ph) * 0.5;
                self.panel(px, py, pw, ph, 16.0);

                self.text(font, px + 34.0, py + 26.0, "Сохранения", 26.0, true, [0.97, 0.98, 1.0, 0.98]);
                if ctx.saves.len() > 4 {
                    self.pill(font, px + pw - 118.0, py + 28.0, 36.0, 30.0, "↑", false, UiAction::ScrollSaves(-1));
                    self.pill(font, px + pw - 74.0, py + 28.0, 36.0, 30.0, "↓", false, UiAction::ScrollSaves(1));
                }
                self.rect(px + 34.0, py + 68.0, pw - 68.0, 1.0, [1.0, 1.0, 1.0, 0.09]);

                if ctx.saves.is_empty() {
                    self.text_centered(font, px, py + 190.0, pw, 60.0, "Сохранённых игр пока нет", 18.0, false, [0.76, 0.82, 0.90, 0.78]);
                } else {
                    let max_scroll = ctx.saves.len().saturating_sub(4);
                    let start = ctx.save_scroll.min(max_scroll);
                    for (i, entry) in ctx.saves.iter().skip(start).take(4).enumerate() {
                        let cy = py + 88.0 + i as f32 * 88.0;
                        let cx = px + 34.0;
                        let cw = pw - 166.0; // leave room for ИМЯ & × buttons!
                        let ch = 74.0;
                        let is_renaming = ctx.renaming.map_or(false, |(rp, _)| *rp == entry.path);
                        let hov = self.hovered(cx, cy, cw, ch);
                        self.round_box(cx, cy, cw, ch, 12.0, 0.0, if is_renaming { [0.16, 0.24, 0.36, 0.85] } else if hov { [0.95, 0.97, 1.0, 0.14] } else { [0.03, 0.05, 0.08, 0.58] });
                        self.round_box(cx, cy, cw, ch, 12.0, 1.0, if hov || is_renaming { [0.94, 0.72, 0.42, 0.78] } else { [1.0, 1.0, 1.0, 0.08] });
                        if hov || is_renaming {
                            self.round_box(cx + 8.0, cy + 16.0, 3.5, ch - 32.0, 2.0, 0.0, [0.94, 0.72, 0.42, 0.98]);
                        }
                        let tx = cx + if hov || is_renaming { 24.0 } else { 20.0 };
                        let title = if is_renaming {
                            format!("{}|", ctx.renaming.unwrap().1)
                        } else {
                            entry.name.clone()
                        };
                        self.text(font, tx, cy + 13.0, &title, 16.8, true, [0.97, 0.98, 1.0, 0.98]);
                        let meta = format!(
                            "{}  ·  Дельт: {}  ·  Объектов: {}  ·  {} КБ",
                            entry.time_of_day.label(),
                            entry.voxel_deltas,
                            entry.object_count,
                            (entry.size_bytes / 1024).max(1)
                        );
                        self.text(font, tx, cy + 43.0, &meta, 12.2, false, [0.72, 0.79, 0.88, 0.84]);
                        let dl = entry.date_label();
                        let dw = font.measure(&dl, 12.0, false);
                        self.text(font, cx + cw - dw - 14.0, cy + 17.0, &dl, 12.0, false, [0.76, 0.82, 0.90, 0.72]);

                        self.regions.push(UiHitRegion {
                            x: cx, y: cy, w: cw, h: ch,
                            action: UiAction::LoadSave(entry.path.clone()),
                            slider_range: None,
                        });
                        // Rename & Delete crisp buttons
                        self.pill(font, cx + cw + 8.0, cy + 17.0, 50.0, 40.0, "ИМЯ", is_renaming, UiAction::BeginRenameSave(entry.path.clone(), entry.name.clone()));
                        self.pill(font, cx + cw + 62.0, cy + 17.0, 36.0, 40.0, "×", false, UiAction::DeleteSave(entry.path.clone()));
                    }
                }

                let back_action = if from_pause { UiAction::Back } else { UiAction::OpenPlayMenu };
                self.button(font, px + 34.0, py + ph - 66.0, 180.0, 42.0, "НАЗАД", false, true, back_action);
                if ctx.renaming.is_some() {
                    self.text(font, px + 234.0, py + ph - 52.0, "Enter — сохранить имя, Esc — отмена", 12.5, false, [0.94, 0.72, 0.42, 0.90]);
                }
            }

            ScreenMode::Paused => {
                self.rect(0.0, 0.0, w, h, [0.02, 0.03, 0.06, 0.56]);
                let pw = 360.0;
                let ph = 516.0;
                let px = (w - pw) * 0.5;
                let py = (h - ph) * 0.5;
                self.panel(px, py, pw, ph, 16.0);

                self.text_centered(font, px, py + 22.0, pw, 40.0, "ПАУЗА", 24.0, true, [0.97, 0.98, 1.0, 0.98]);
                let bx = px + 32.0;
                let bw = pw - 64.0;
                let bh = 42.0;
                self.button(font, bx, py + 76.0, bw, bh, "ПРОДОЛЖИТЬ", true, true, UiAction::ResumeGame);
                let save_lbl = if ctx.save_flash > 0.0 {
                    if ctx.save_ok { "СОХРАНЕНО" } else { "ОШИБКА СОХР." }
                } else {
                    "СОХРАНИТЬ ИГРУ"
                };
                self.button(font, bx, py + 128.0, bw, bh, save_lbl, ctx.save_flash > 0.0 && ctx.save_ok, true, UiAction::SaveCurrentGame);
                self.button(font, bx, py + 180.0, bw, bh, "ЗАГРУЗИТЬ", false, true, UiAction::OpenSaveSelect { from_pause: true });
                self.button(font, bx, py + 232.0, bw, bh, "НАСТРОЙКИ", false, true, UiAction::OpenSettings { from_pause: true });
                self.button(font, bx, py + 284.0, bw, bh, "УПРАВЛЕНИЕ", false, true, UiAction::OpenControls { from_pause: true });
                self.button(font, bx, py + 362.0, bw, bh, "ГЛАВНОЕ МЕНЮ", false, true, UiAction::GoMainMenu);
                self.button(font, bx, py + 414.0, bw, bh, "ВЫХОД", false, true, UiAction::Quit);
            }

            ScreenMode::Controls { from_pause: _ } => {
                self.rect(0.0, 0.0, w, h, [0.02, 0.03, 0.06, 0.62]);
                let pw = 560.0;
                let ph = 520.0;
                let px = (w - pw) * 0.5;
                let py = (h - ph) * 0.5;
                self.panel(px, py, pw, ph, 16.0);
                self.text(font, px + 32.0, py + 24.0, "Управление", 24.0, true, [0.97, 0.98, 1.0, 0.98]);
                self.rect(px + 32.0, py + 60.0, pw - 64.0, 1.0, [1.0, 1.0, 1.0, 0.09]);
                let rows = [
                    ("WASD / Shift / Space / C", "Движение / Бег / Прыжок / Присесть"),
                    ("E / G", "Вход, дверь, подбор / Выбросить оружие"),
                    ("Колёсико / Q / 1–5", "Смена инструмента"),
                    ("ЛКМ / ПКМ / R", "Атака, C4 / Пинок / Подрыв C4"),
                    ("F / T / V", "Фонарь, фары / Время / Фильтр"),
                    ("Tab / F10", "Меню песочницы / Фото-режим"),
                    ("F5 / F9 / F12", "Сохранить / Загрузить / Скриншот"),
                    ("Esc / F1", "Пауза / Эта справка"),
                ];
                for (i, (k, d)) in rows.iter().enumerate() {
                    let ry = py + 82.0 + i as f32 * 44.0;
                    self.text(font, px + 32.0, ry, k, 13.8, true, [0.94, 0.72, 0.42, 0.96]);
                    self.text(font, px + 230.0, ry, d, 13.5, false, [0.88, 0.92, 0.97, 0.92]);
                }
                self.button(font, px + pw - 212.0, py + ph - 62.0, 180.0, 42.0, "НАЗАД", true, true, UiAction::Back);
            }

            ScreenMode::Sandbox => {
                self.rect(0.0, 0.0, w, h, [0.02, 0.03, 0.06, 0.42]);
                let pw = 420.0;
                let ph = 430.0;
                let px = (w - pw) * 0.5;
                let py = (h - ph) * 0.5;
                self.panel(px, py, pw, ph, 16.0);
                self.text(font, px + 28.0, py + 22.0, "Песочница", 23.0, true, [0.97, 0.98, 1.0, 0.98]);
                self.rect(px + 28.0, py + 56.0, pw - 56.0, 1.0, [1.0, 1.0, 1.0, 0.09]);

                let x = px + 28.0;
                let cw = pw - 56.0;
                let hw = (cw - 10.0) * 0.5;
                self.text(font, x, py + 70.0, "Спавн перед игроком", 13.0, false, [0.80, 0.86, 0.92, 0.90]);
                self.button(font, x, py + 94.0, hw, 38.0, "МАШИНА", false, true, UiAction::SpawnEntity(SpawnKind::Car));
                self.button(font, x + hw + 10.0, py + 94.0, hw, 38.0, "БОЧКА ГСМ", false, true, UiAction::SpawnEntity(SpawnKind::FuelBarrel));
                self.button(font, x, py + 140.0, hw, 38.0, "ЯЩИК", false, true, UiAction::SpawnEntity(SpawnKind::Crate));
                self.button(font, x + hw + 10.0, py + 140.0, hw, 38.0, "ПАТРОНЫ", false, true, UiAction::SpawnEntity(SpawnKind::AmmoBox));
                self.button(font, x, py + 186.0, cw, 38.0, "МАНЕКЕН", false, true, UiAction::SpawnEntity(SpawnKind::Dummy));

                self.text(font, x, py + 242.0, "Режимы", 13.0, false, [0.80, 0.86, 0.92, 0.90]);
                self.pill(font, x, py + 266.0, hw, 34.0, if ctx.slow_mo { "СЛОУ-МО: ВКЛ" } else { "СЛОУ-МО: ВЫКЛ" }, ctx.slow_mo, UiAction::ToggleSlowMo);
                self.pill(font, x + hw + 10.0, py + 266.0, hw, 34.0, if ctx.auto_cycle { "ЦИКЛ ДНЯ: ВКЛ" } else { "ЦИКЛ ДНЯ: ВЫКЛ" }, ctx.auto_cycle, UiAction::ToggleAutoCycle);
                self.pill(font, x, py + 308.0, hw, 34.0, if settings.snow_enabled { "СНЕГ: ВКЛ" } else { "СНЕГ: ВЫКЛ" }, settings.snow_enabled, UiAction::ToggleSnow);
                self.pill(font, x + hw + 10.0, py + 308.0, hw, 34.0, if ctx.photo_mode { "ФОТО: ВКЛ" } else { "ФОТО-РЕЖИМ" }, ctx.photo_mode, UiAction::TogglePhotoMode);

                self.button(font, x, py + ph - 60.0, cw, 40.0, "ЗАКРЫТЬ (Tab)", true, true, UiAction::ResumeGame);
            }

            ScreenMode::Settings { from_pause: _ } => {
                let pw = 564.0;
                let ph = 656.0;
                let px = w - pw - 36.0;
                let py = (h - ph) * 0.5;
                self.panel(px, py, pw, ph, 16.0);

                let x = px + 28.0;
                let cw = pw - 56.0;
                self.text(font, x, py + 20.0, "Настройки", 24.0, true, [0.97, 0.98, 1.0, 0.98]);
                self.rect(x, py + 54.0, cw, 1.0, [1.0, 1.0, 1.0, 0.09]);

                self.text(font, x, py + 66.0, "Время суток", 13.0, false, [0.80, 0.86, 0.92, 0.90]);
                let tods = [TimeOfDay::Dusk, TimeOfDay::Day, TimeOfDay::Night];
                let tw3 = (cw - 14.0) / 3.0;
                for (i, t) in tods.iter().enumerate() {
                    self.pill(font, x + i as f32 * (tw3 + 7.0), py + 86.0, tw3, 28.0, t.label(), settings.time_of_day == *t && !settings.auto_cycle, UiAction::SetTimeOfDay(*t));
                }

                self.text(font, x, py + 124.0, "Фильтр изображения", 13.0, false, [0.80, 0.86, 0.92, 0.90]);
                let flts = [FilterMode::Cinematic, FilterMode::Crisp, FilterMode::ColdFilm, FilterMode::Raw];
                let tw4 = (cw - 18.0) / 4.0;
                for (i, f) in flts.iter().enumerate() {
                    self.pill(font, x + i as f32 * (tw4 + 6.0), py + 144.0, tw4, 28.0, f.label(), settings.filter_mode == *f, UiAction::SetFilter(*f));
                }

                self.text(font, x, py + 182.0, "Качество теней", 13.0, false, [0.80, 0.86, 0.92, 0.90]);
                let sh_labels = ["ВЫКЛ", "СРЕДН.", "ВЫСОК.", "УЛЬТРА"];
                for i in 0..4u8 {
                    self.pill(font, x + i as f32 * (tw4 + 6.0), py + 202.0, tw4, 28.0, sh_labels[i as usize], settings.shadow_quality == i, UiAction::SetShadowQuality(i));
                }

                let col_w = (cw - 24.0) * 0.5;
                let rx = x + col_w + 24.0;
                let sy0 = py + 248.0;
                let step_y = 54.0;

                self.slider(font, x, sy0, col_w, "Дальность", &format!("{:.0} м", settings.draw_distance), settings.draw_distance, 60.0, 360.0, SliderId::DrawDistance);
                self.slider(font, rx, sy0, col_w, "Bloom", &format!("{:.0}%", settings.bloom_strength * 100.0), settings.bloom_strength, 0.0, 1.0, SliderId::Bloom);

                self.slider(font, x, sy0 + step_y, col_w, "Экспозиция", &format!("{:.2}", settings.exposure), settings.exposure, 0.5, 2.0, SliderId::Exposure);
                self.slider(font, rx, sy0 + step_y, col_w, "Контраст", &format!("{:.2}", settings.contrast), settings.contrast, 0.7, 1.5, SliderId::Contrast);

                self.slider(font, x, sy0 + step_y * 2.0, col_w, "Насыщенность", &format!("{:.0}%", settings.saturation * 100.0), settings.saturation, 0.0, 1.6, SliderId::Saturation);
                self.slider(font, rx, sy0 + step_y * 2.0, col_w, "Туман", &format!("{:.0}%", (settings.fog_density / 0.025) * 100.0), settings.fog_density, 0.0, 0.025, SliderId::FogDensity);

                self.slider(font, x, sy0 + step_y * 3.0, col_w, "Виньетка", &format!("{:.0}%", settings.vignette * 100.0), settings.vignette, 0.0, 0.6, SliderId::Vignette);
                self.slider(font, rx, sy0 + step_y * 3.0, col_w, "Угол обзора", &format!("{:.0}°", settings.fov_deg), settings.fov_deg, 55.0, 105.0, SliderId::Fov);

                self.slider(font, x, sy0 + step_y * 4.0, cw, "Чувствительность мыши", &format!("{:.2}", settings.mouse_sens), settings.mouse_sens, 0.2, 3.0, SliderId::MouseSens);

                // Toggle strip: Snow, Auto Cycle, VSync, FPS
                let ty_t = sy0 + step_y * 5.0 + 6.0;
                self.pill(font, x, ty_t, tw4, 28.0, if settings.snow_enabled { "СНЕГ: ВКЛ" } else { "СНЕГ: ВЫКЛ" }, settings.snow_enabled, UiAction::ToggleSnow);
                self.pill(font, x + (tw4 + 6.0), ty_t, tw4, 28.0, if settings.auto_cycle { "ЦИКЛ: ВКЛ" } else { "ЦИКЛ: ВЫКЛ" }, settings.auto_cycle, UiAction::ToggleAutoCycle);
                self.pill(font, x + (tw4 + 6.0) * 2.0, ty_t, tw4, 28.0, if settings.vsync { "VSync: ВКЛ" } else { "VSync: ВЫКЛ" }, settings.vsync, UiAction::ToggleVsync);
                self.pill(font, x + (tw4 + 6.0) * 3.0, ty_t, tw4, 28.0, if settings.show_fps { "FPS: ВКЛ" } else { "FPS: ВЫКЛ" }, settings.show_fps, UiAction::ToggleFps);

                self.button(font, x, py + ph - 58.0, 200.0, 40.0, "СБРОСИТЬ", false, true, UiAction::ResetSettings);
                self.button(font, x + cw - 200.0, py + ph - 58.0, 200.0, 40.0, "НАЗАД", true, true, UiAction::Back);
            }
        }
    }

    pub fn hit_test(&self, mx_phys: f32, my_phys: f32) -> Option<UiAction> {
        let mx = mx_phys / self.scale;
        let my = my_phys / self.scale;
        for r in self.regions.iter().rev() {
            if mx >= r.x && mx <= r.x + r.w && my >= r.y && my <= r.y + r.h {
                if let Some((id, min, max)) = r.slider_range {
                    let t = ((mx - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
                    return Some(UiAction::SetSlider(id, min + (max - min) * t));
                }
                return Some(r.action.clone());
            }
        }
        None
    }

    pub fn hit_slider(&self, mx_phys: f32, _my_phys: f32, active: SliderId) -> Option<f32> {
        let mx = mx_phys / self.scale;
        for r in &self.regions {
            if let Some((id, min, max)) = r.slider_range {
                if id == active {
                    let t = ((mx - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
                    return Some(min + (max - min) * t);
                }
            }
        }
        None
    }
}
