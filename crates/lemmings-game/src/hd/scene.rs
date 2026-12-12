//! Shared HD draw list and revisioned texture cache. Hosts upload changed textures
//! and composite them; this module never performs I/O, advances time or writes a run.
mod hud;
mod objects;
mod terrain;

use super::{
    assets::{AssetFrame, AssetKey, AssetPack},
    font, snapshot, surface,
    ui::{self, Ink},
};
use crate::{Assets, LevelRun, panel};
use lemmings_core::{MotionAction, MotionDirection};
use lemmings_resources::{
    GroundObject, LemmingAnimationInfo, LemmingSprites, ObjectPlacement, SpriteDirection,
};
use std::{collections::HashMap, error::Error, rc::Rc};

const CHUNK: usize = 32;
#[derive(Debug)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub revision: u32,
}
impl Texture {
    fn new(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        Self {
            width,
            height,
            rgba,
            revision: 1,
        }
    }
    fn replace(&mut self, width: u32, height: u32, rgba: Vec<u8>) {
        if self.width != width || self.height != height || self.rgba != rgba {
            self.width = width;
            self.height = height;
            self.rgba = rgba;
            self.revision = self.revision.wrapping_add(1).max(1);
        }
    }
    fn replace_from_slice(&mut self, width: u32, height: u32, rgba: &[u8]) {
        if self.width != width || self.height != height || self.rgba.as_slice() != rgba {
            self.width = width;
            self.height = height;
            self.rgba.clear();
            self.rgba.extend_from_slice(rgba);
            self.revision = self.revision.wrapping_add(1).max(1);
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Draw {
    Fill {
        rect: [i32; 4],
        color: [u8; 4],
    },
    Blit {
        texture: usize,
        source: [u32; 4],
        dest: [i32; 4],
    },
    GameClip(bool),
}
impl Draw {
    /// Version1, fixed12 i32 records. This is a typed product wire contract,
    /// independent of Debug diagnostics and the legacy simulation snapshot.
    pub fn wire(&self) -> [i32; 12] {
        match *self {
            Self::Fill {
                rect: [x, y, w, h],
                color: [r, g, b, a],
            } => [
                0,
                x,
                y,
                w,
                h,
                r.into(),
                g.into(),
                b.into(),
                a.into(),
                0,
                0,
                0,
            ],
            Self::Blit {
                texture,
                source: [x, y, w, h],
                dest: [dx, dy, dw, dh],
            } => [
                1,
                texture as i32,
                x as i32,
                y as i32,
                w as i32,
                h as i32,
                dx,
                dy,
                dw,
                dh,
                0,
                0,
            ],
            Self::GameClip(enabled) => [2, i32::from(enabled), 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        }
    }
}
#[derive(PartialEq, Eq)]
enum ObjectCacheKey {
    Plain(usize),
    OnTerrain(usize, u64),
    NoOverwrite(usize, u64, Vec<usize>),
}
struct Object {
    placement: ObjectPlacement,
    meta: GroundObject,
    set: u8,
    frames: Rc<Vec<Vec<u8>>>,
    texture: usize,
    last: Option<ObjectCacheKey>,
}
pub struct Renderer {
    textures: Vec<Texture>,
    frames: Vec<AssetFrame>,
    frame_index: HashMap<AssetKey, usize>,
    base: usize,
    fallback_frames: Vec<AssetFrame>,
    fallback_index: HashMap<AssetKey, usize>,
    objects: Vec<Object>,
    occupied_scratch: Vec<u8>,
    chunk_scratch: Vec<u8>,
    static_ui_ready: bool,
    static_ui_base: usize,
    width: usize,
    height: usize,
    chunks_x: usize,
    chunks_y: usize,
    chunk_base: usize,
    dirty: Vec<bool>,
    old_mask: Vec<u8>,
    old_bricks: Vec<u8>,
    initial: Vec<[u8; 4]>,
    material: Option<u8>,
    surface: Option<(AssetFrame, u32, surface::Material)>,
    special: Option<u8>,
    mini: usize,
    terrain_rebuilds: u64,
    missing: Vec<(u8, u16)>,
    drawn_hd: Vec<(u8, u16)>,
    hd_portals: Vec<(u8, u8, u16)>,
    source_portals: Vec<(u8, u8, u16)>,
    hd_exit_effects: Vec<(u8, u8, u16)>,
    source_exit_effects: Vec<(u8, u8, u16)>,
    hd_hazards: Vec<(u8, u8, u16)>,
    source_hazards: Vec<(u8, u8, u16)>,
    hd_traps: Vec<(u8, u8, u16)>,
    source_traps: Vec<(u8, u8, u16)>,
    hd_decor: Vec<(u8, u8, u16)>,
    source_decor: Vec<(u8, u8, u16)>,
    epoch: u64,
    font: usize,
    skin: usize,
    reticle: usize,
}
impl Renderer {
    fn ensure_static_ui(&mut self) {
        if self.static_ui_ready
            && self.font == self.base
            && self.textures.len() >= self.static_ui_base
        {
            return;
        }
        self.textures.truncate(self.base);
        self.font = self.textures.len();
        for rgb in font::COLORS {
            let rgba = font::ALPHA
                .iter()
                .flat_map(|&a| [rgb[0], rgb[1], rgb[2], a])
                .collect();
            self.textures
                .push(Texture::new(font::WIDTH, font::HEIGHT, rgba));
        }
        self.skin = self.textures.len();
        self.textures
            .push(Texture::new(ui::SKIN_WIDTH, ui::SKIN_HEIGHT, ui::skin()));
        self.reticle = self.textures.len();
        for unavailable in [false, true] {
            self.textures.push(Texture::new(
                super::feedback::SIZE,
                super::feedback::SIZE,
                super::feedback::reticle(unavailable),
            ));
        }
        self.static_ui_base = self.textures.len();
        self.static_ui_ready = true;
    }
    fn hd_frame(&self, key: AssetKey) -> Option<&AssetFrame> {
        if self.frame_index.len() == self.frames.len() {
            self.frame_index.get(&key).map(|&i| &self.frames[i])
        } else {
            self.frames.iter().find(|f| f.key == key)
        }
    }
    pub fn fallback() -> Self {
        Self {
            textures: Vec::new(),
            frames: Vec::new(),
            frame_index: HashMap::new(),
            base: 0,
            reticle: 0,
            fallback_frames: Vec::new(),
            fallback_index: HashMap::new(),
            objects: Vec::new(),
            occupied_scratch: Vec::new(),
            chunk_scratch: Vec::new(),
            static_ui_ready: false,
            static_ui_base: 0,
            width: 0,
            height: 0,
            chunks_x: 0,
            chunks_y: 0,
            chunk_base: 0,
            dirty: Vec::new(),
            old_mask: Vec::new(),
            old_bricks: Vec::new(),
            initial: Vec::new(),
            material: None,
            surface: None,
            special: None,
            mini: 0,
            terrain_rebuilds: 0,
            missing: Vec::new(),
            drawn_hd: Vec::new(),
            hd_portals: Vec::new(),
            source_portals: Vec::new(),
            hd_exit_effects: Vec::new(),
            source_exit_effects: Vec::new(),
            hd_hazards: Vec::new(),
            source_hazards: Vec::new(),
            hd_traps: Vec::new(),
            source_traps: Vec::new(),
            hd_decor: Vec::new(),
            source_decor: Vec::new(),
            epoch: 0,
            font: 0,
            skin: 0,
        }
    }
    pub fn new(bytes: &[u8]) -> Result<Self, Box<dyn Error>> {
        let pack = AssetPack::parse(bytes)?;
        let mut result = Self::fallback();
        for atlas in pack.atlases() {
            let mut rgba = atlas.rgba().to_vec();
            let cutoff = atlas.alpha_cutoff();
            if cutoff > 0 {
                for p in rgba.chunks_exact_mut(4) {
                    if p[3] <= cutoff {
                        p[3] = 0;
                    }
                }
            }
            result
                .textures
                .push(Texture::new(atlas.width(), atlas.height(), rgba));
        }
        result.frames = pack.frames().to_vec();
        result.frame_index = result
            .frames
            .iter()
            .enumerate()
            .map(|(i, f)| (f.key, i))
            .collect();
        result.base = result.textures.len();
        result.ensure_static_ui();
        Ok(result)
    }
    pub fn textures(&self) -> &[Texture] {
        &self.textures
    }
    pub fn terrain_rebuilds(&self) -> u64 {
        self.terrain_rebuilds
    }
    pub fn missing(&self) -> &[(u8, u16)] {
        &self.missing
    }
    pub fn info(&self) -> String {
        let missing = self
            .missing
            .iter()
            .map(|(s, f)| format!("[{s},{f}]"))
            .collect::<Vec<_>>()
            .join(",");
        let drawn = self
            .drawn_hd
            .iter()
            .map(|(s, f)| format!("[{s},{f}]"))
            .collect::<Vec<_>>()
            .join(",");
        let portal_keys = |keys: &[(u8, u8, u16)]| {
            keys.iter()
                .map(|(set, id, frame)| format!("[{set},{id},{frame}]"))
                .collect::<Vec<_>>()
                .join(",")
        };
        let portals = portal_keys(&self.hd_portals);
        let originals = portal_keys(&self.source_portals);
        let effects = portal_keys(&self.hd_exit_effects);
        let original_effects = portal_keys(&self.source_exit_effects);
        let hazards = portal_keys(&self.hd_hazards);
        let original_hazards = portal_keys(&self.source_hazards);
        let traps = portal_keys(&self.hd_traps);
        let original_traps = portal_keys(&self.source_traps);
        let font_first = self.font;
        let decor = portal_keys(&self.hd_decor);
        let original_decor = portal_keys(&self.source_decor);
        format!(
            "{{\"version\":1,\"width\":1920,\"ui_font\":\"Noto Sans SemiBold\",\"ui_glyphs\":95,\"ui_font_first\":{font_first},\"ui_font_atlases\":3,\"height\":1080,\"actor_frames_available\":{},\"portal_frames_available\":{},\"trap_frames_available\":{},\"hazard_frames_available\":{},\"exit_effect_frames_available\":{},\"terrain_rebuilds\":{},\"source_terrain\":{},\"special_panorama\":{},\"terrain_material\":{},\"one_way_objects\":{},\"missing_actor_frames\":[{missing}],\"hd_actor_frames\":[{drawn}],\"hd_portal_frames\":[{portals}],\"original_portal_frames\":[{originals}],\"hd_exit_effect_frames\":[{effects}],\"original_exit_effect_frames\":[{original_effects}],\"hd_hazard_frames\":[{hazards}],\"original_hazard_frames\":[{original_hazards}],\"hd_trap_frames\":[{traps}],\"original_trap_frames\":[{original_traps}],\"hd_decor_frames\":[{decor}],\"original_decor_frames\":[{original_decor}]}}",
            self.frames
                .iter()
                .filter(|f| matches!(f.key, AssetKey::Actor { .. }))
                .count(),
            self.frames
                .iter()
                .filter(|f| matches!(f.key, AssetKey::Object { id: 0 | 1, .. }))
                .count(),
            self.frames.iter().filter(|f| matches!(f.key, AssetKey::Object { set, id, .. } if super::assets::trap_frame_count(set, id).is_some())).count(),
            self.frames.iter().filter(|f| matches!(f.key, AssetKey::Object { set, id, .. } if super::assets::hazard_frame_count(set, id).is_some())).count(),
            self.frames.iter().filter(|f| matches!(f.key, AssetKey::Object { set, id, .. } if super::assets::exit_effect_frame_count(set, id).is_some())).count(),
            self.terrain_rebuilds,
            self.material.is_none() && self.special.is_none(),
            self.special.map_or_else(|| "null".into(), |set| set.to_string()),
            self.material
                .map_or_else(|| "null".into(), |set| set.to_string()),
            self.objects
                .iter()
                .filter(|o| matches!(o.meta.trigger_effect, 7 | 8))
                .count()
        )
    }
    fn select_material(&mut self, set: u8, special: bool) {
        self.material = (!special
            && AssetKey::material(set).is_some_and(|key| self.hd_frame(key).is_some()))
        .then_some(set);
    }
    fn select_special(&mut self, set: Option<u8>) {
        self.special = set.filter(|&set| self.hd_frame(AssetKey::Special { set }).is_some());
    }
    pub fn reset(&mut self, assets: &Assets) -> Result<(), Box<dyn Error>> {
        if assets.width == 0 || assets.width > 4096 || assets.height != 160 {
            return Err("unsupported HD world dimensions".into());
        }
        // Validate and decode all fallible inputs before mutating `self` so an
        // error leaves the previous renderer state intact.
        let initial = assets.hd_terrain()?;
        let sprites = LemmingSprites::parse(&assets.sprites)?;
        let need_static_ui = !(self.static_ui_ready
            && self.font == self.base
            && self.textures.len() >= self.static_ui_base);
        let level_base = if need_static_ui {
            self.base + font::COLORS.len() + 1 + 2
        } else {
            self.static_ui_base
        };
        let mut new_textures = Vec::new();
        let fallback_tex = level_base + new_textures.len();
        let mut fallback_frames = Vec::new();
        let mut fallback_index = HashMap::new();
        let mut atlas = vec![0u8; 1024 * 352 * 4];
        let mut tile = 0;
        for slot in 0..28 {
            let info = LemmingAnimationInfo::for_slot(slot).ok_or("animation slot")?;
            let animation =
                sprites.for_sprite(info.kind, info.direction.unwrap_or(SpriteDirection::Right));
            for frame in 0..u16::from(info.frame_count) {
                let image = animation.frame(frame as usize)?;
                let (x, y) = ((tile % 32) * 32, (tile / 32) * 32);
                for py in 0..info.height as usize {
                    for px in 0..info.width as usize {
                        let p = image.pixel(px, py).ok_or("sprite pixel")?;
                        if p.opaque {
                            let at = ((y + py) * 1024 + x + px) * 4;
                            atlas[at..at + 3].copy_from_slice(&assets.palette[p.color as usize]);
                            atlas[at + 3] = 255;
                        }
                    }
                }
                let key = AssetKey::Actor {
                    slot: slot as u8,
                    frame,
                };
                fallback_index.insert(key, fallback_frames.len());
                fallback_frames.push(AssetFrame {
                    key,
                    atlas: fallback_tex as u16,
                    rect: [x as u32, y as u32, info.width.into(), info.height.into()],
                    display: [u16::from(info.width) * 6, u16::from(info.height) * 6],
                    anchor: [i16::from(info.foot_x) * 6, i16::from(info.foot_y) * 6],
                });
                tile += 1;
            }
        }
        new_textures.push(Texture::new(1024, 352, atlas));
        let mut objects = Vec::new();
        let mut decoded_objects: HashMap<u8, Rc<Vec<Vec<u8>>>> = HashMap::new();
        let mut material_set = (0u8, false);
        let mut special_set = None;
        if let Some((set, level, ground, images)) = assets.hd_art()? {
            material_set = (set, level.header().special_graphic_set().is_some());
            special_set = level.header().special_graphic_set();
            // HD keys select object art, including arrows clipped to current
            // terrain. Original trigger masks never select terrain color.
            for placement in level.objects() {
                let meta = ground
                    .object(placement.id as usize)
                    .ok_or("object metadata")?;
                let frames = if let Some(cached) = decoded_objects.get(&placement.id) {
                    Rc::clone(cached)
                } else {
                    let animation = images
                        .object(placement.id as usize)?
                        .ok_or("object frames")?;
                    let mut frames = Vec::with_capacity(usize::from(meta.frame_count));
                    for frame in 0..meta.frame_count {
                        let image = animation.frame(frame as usize)?;
                        let mut rgba = vec![0; meta.width as usize * meta.height as usize * 4];
                        for y in 0..meta.height as usize {
                            for x in 0..meta.width as usize {
                                let p = image.pixel(x, y).ok_or("object pixel")?;
                                if p.opaque {
                                    let at = (y * meta.width as usize + x) * 4;
                                    rgba[at..at + 3]
                                        .copy_from_slice(&assets.palette[p.color as usize]);
                                    rgba[at + 3] = 255;
                                }
                            }
                        }
                        frames.push(rgba);
                    }
                    let rc = Rc::new(frames);
                    decoded_objects.insert(placement.id, Rc::clone(&rc));
                    rc
                };
                let texture = level_base + new_textures.len();
                new_textures.push(Texture::new(1, 1, vec![0; 4]));
                objects.push(Object {
                    placement,
                    meta,
                    set,
                    frames,
                    texture,
                    last: None,
                });
            }
        }
        let chunks_x = assets.width.div_ceil(CHUNK);
        let chunks_y = assets.height.div_ceil(CHUNK);
        let chunk_base = level_base + new_textures.len();
        let dirty = vec![true; chunks_x * chunks_y];
        for _ in 0..dirty.len() {
            let mut texture = Texture::new(1, 1, vec![0; 4]);
            texture.revision = 0;
            new_textures.push(texture);
        }
        let mini = level_base + new_textures.len();
        new_textures.push(Texture::new(248, 88, vec![0; 248 * 88 * 4]));
        // Commit all prepared state atomically.
        self.ensure_static_ui();
        debug_assert_eq!(self.static_ui_base, level_base);
        self.textures.truncate(level_base);
        self.textures.extend(new_textures);
        self.fallback_frames = fallback_frames;
        self.fallback_index = fallback_index;
        self.objects = objects;
        self.hd_portals.clear();
        self.source_portals.clear();
        self.hd_exit_effects.clear();
        self.source_exit_effects.clear();
        self.hd_hazards.clear();
        self.source_hazards.clear();
        self.hd_traps.clear();
        self.source_traps.clear();
        self.hd_decor.clear();
        self.source_decor.clear();
        self.missing.clear();
        self.drawn_hd.clear();
        self.width = assets.width;
        self.height = assets.height;
        self.initial = initial;
        self.select_material(material_set.0, material_set.1);
        self.select_special(special_set);
        self.chunks_x = chunks_x;
        self.chunks_y = chunks_y;
        self.chunk_base = chunk_base;
        self.dirty = dirty;
        self.old_mask = vec![255; self.width * self.height];
        self.old_bricks = self.old_mask.clone();
        self.mini = mini;
        self.epoch = self.epoch.wrapping_add(1);
        Ok(())
    }
    fn fill(out: &mut Vec<Draw>, rect: [i32; 4], color: [u8; 4]) {
        out.push(Draw::Fill { rect, color });
    }
    fn text(&self, out: &mut Vec<Draw>, x: i32, y: i32, value: &str, size: i32, ink: Ink) {
        font::draw(out, self.font + ink as usize, x, y, value, size);
    }
    fn centered(&self, out: &mut Vec<Draw>, [x, w, y]: [i32; 3], value: &str, size: i32, ink: Ink) {
        self.text(
            out,
            x + (w - font::width(value, size)) / 2,
            y,
            value,
            size,
            ink,
        );
    }
    fn blit(out: &mut Vec<Draw>, f: &AssetFrame, x: i32, y: i32) {
        out.push(Draw::Blit {
            texture: f.atlas as usize,
            source: f.rect,
            dest: [
                x - f.anchor[0] as i32,
                y - f.anchor[1] as i32,
                f.display[0] as i32,
                f.display[1] as i32,
            ],
        });
    }
    pub fn frame(&mut self, run: &LevelRun) -> Result<Vec<Draw>, Box<dyn Error>> {
        let s = snapshot(run)?;
        if (self.width, self.height) != (s.terrain.width, s.terrain.height) {
            return Err("reset HD scene after replacement".into());
        }
        let mut out = Vec::new();
        Self::fill(&mut out, [0, 0, 1920, 1080], [14, 25, 34, 255]);
        out.push(Draw::GameClip(true));
        self.terrain(
            s.terrain.visible,
            s.terrain.bricks,
            s.terrain.steel,
            s.camera,
            &mut out,
        )?;
        self.objects(run, s.camera, &mut out)?;
        self.missing.clear();
        self.drawn_hd.clear();
        let target = run
            .view
            .selection
            .assignment(crate::pointer::skill(s.hud.selected))
            .and_then(|request| {
                s.actors
                    .iter()
                    .find(|a| a.state.id == request.primary)
                    .and_then(|a| request.target(a.state))
            });
        let marker = target.or(s.hud.hits.primary);
        let particles = run
            .assets
            .particles
            .as_deref()
            .map(lemmings_resources::ExplosionParticles::parse)
            .transpose()?;
        for actor in &s.actors {
            let a = actor.state;
            if a.removed.is_some() {
                if a.particle_timer > 0
                    && let Some(particles) = particles
                {
                    for i in 0..80 {
                        if let Some((dx, dy)) = particles.offset(a.particle_frame as usize, i) {
                            let px = (a.x + dx as i32 - s.camera) * 6;
                            let py = (a.y + dy as i32) * 6;
                            if px + 3 > 0 && px < 1920 && py + 3 > 0 && py < 960 {
                                Self::fill(&mut out, [px, py, 3, 3], [242, 188, 77, 255]);
                            }
                        }
                    }
                }
                continue;
            }
            if !(-4096..=6016).contains(&actor.foot.0) || !(-4096..=5056).contains(&actor.foot.1) {
                continue;
            }
            let slot =
                actor_slot(a.action, a.direction).ok_or("missing original animation metadata")?;
            let key = AssetKey::Actor {
                slot,
                frame: a.frame.into(),
            };
            let frame = if let Some(&frame) = self.hd_frame(key) {
                self.drawn_hd.push((slot, a.frame.into()));
                frame
            } else {
                if !self.missing.contains(&(slot, a.frame.into())) {
                    self.missing.push((slot, a.frame.into()));
                }
                *self
                    .fallback_index
                    .get(&key)
                    .map(|&i| &self.fallback_frames[i])
                    .ok_or("actor frame out of range")?
            };
            Self::blit(&mut out, &frame, actor.foot.0 as i32, actor.foot.1 as i32);
            if let Some(Draw::Blit { dest, .. }) = out.last_mut() {
                super::feedback::impact_pose(dest, a.action, a.frame.into());
            }
            let impact = match a.action {
                MotionAction::Digging if a.frame % 8 < 4 => {
                    Some((a.frame % 8, [211, 172, 112, 255]))
                }
                MotionAction::Splatting if a.frame < 6 => Some((a.frame, [244, 214, 147, 255])),
                _ => None,
            };
            if let Some((phase, color)) = impact {
                for side in [-1, 1] {
                    for i in 0..3 {
                        let p = i32::from(phase);
                        Self::fill(
                            &mut out,
                            [
                                actor.foot.0 as i32 + side * (12 + i * 8 + p * 7),
                                actor.foot.1 as i32 - 3 - i * 5 - p * 3 + p * p,
                                4,
                                4,
                            ],
                            color,
                        );
                    }
                }
            }
            if let Some(digit) = a.countdown_digit() {
                self.text(
                    &mut out,
                    actor.foot.0 as i32,
                    actor.foot.1 as i32 - frame.anchor[1] as i32 - 32,
                    &digit.to_string(),
                    24,
                    Ink::Accent,
                );
            }
            if marker == Some(a.id) {
                let unavailable =
                    target.is_none() || panel::remaining(&run.session, s.hud.selected) == 0;
                out.push(Draw::Blit {
                    texture: self.reticle + usize::from(unavailable),
                    source: [0, 0, super::feedback::SIZE, super::feedback::SIZE],
                    dest: [actor.foot.0 as i32 - 42, actor.foot.1 as i32 - 72, 84, 84],
                });
            }
        }
        out.push(Draw::GameClip(false));
        self.draw_hud(run, &s, &mut out);
        Ok(out)
    }
}

fn actor_slot(action: MotionAction, direction: MotionDirection) -> Option<u8> {
    let (kind, d) = crate::render::actor_sprite(action, direction);
    (0..28).find_map(|slot| {
        let info = LemmingAnimationInfo::for_slot(slot)?;
        (info.kind == kind && (info.direction.is_none() || info.direction == Some(d)))
            .then_some(slot as u8)
    })
}

#[cfg(test)]
mod tests {
    fn ui_text(renderer: &Renderer, draws: &[Draw]) -> String {
        draws
            .iter()
            .filter_map(|draw| match draw {
                Draw::Blit {
                    texture, source, ..
                } if (renderer.font..renderer.font + 3).contains(texture) => {
                    char::from_u32(32 + source[0] / 64 + source[1] / 64 * 16)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn hd_ui_uses_cached_smooth_glyphs_and_keeps_live_state_and_masks_read_only() {
        let mut run =
            LevelRun::new(Assets::synthetic_builder(), 1, Some(2), Pacing::Reference).unwrap();
        let mut renderer = Renderer::fallback();
        renderer.reset(&run.assets).unwrap();
        for t in &renderer.textures[renderer.font..renderer.font + 3] {
            assert!(t.rgba.chunks_exact(4).any(|p| p[3] > 0 && p[3] < 255));
        }
        let revisions: Vec<_> = renderer.textures[renderer.font..renderer.font + 3]
            .iter()
            .map(|t| t.revision)
            .collect();
        let terrain = run.session.terrain().to_vec();
        let objects = run.session.object_map_data().to_vec();
        for skill in panel::SKILLS {
            run.view.selected_skill = skill;
            let before = crate::diagnostics::state(&run.session);
            let audio = run.sound.diagnostic_json();
            let draws = renderer.frame(&run).unwrap();
            let text = ui_text(&renderer, &draws);
            assert!(text.contains(skill_name(skill).0));
            assert!(text.contains("Released0/"));
            assert!(!text.contains("HDPREVIEW"));
            assert_eq!(before, crate::diagnostics::state(&run.session));
            assert_eq!(audio, run.sound.diagnostic_json());
            assert_eq!(terrain, run.session.terrain());
            assert_eq!(objects, run.session.object_map_data());
            assert_eq!(
                revisions,
                renderer.textures[renderer.font..renderer.font + 3]
                    .iter()
                    .map(|t| t.revision)
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn result_text_respects_retry_terminal_and_failed_load_instead_of_promising_an_unavailable_next()
     {
        for (kind, next, error, replaying, expected, forbidden) in [
            (
                "win",
                Some(2),
                false,
                false,
                "Enterorclicktocontinuetothenextlevel",
                "Alllevelscomplete",
            ),
            (
                "win",
                None,
                false,
                false,
                "PressRtoplaythislevelagain",
                "Enterorclick",
            ),
            (
                "loss",
                Some(2),
                false,
                false,
                "Enterorclicktoretrythislevel",
                "nextlevel",
            ),
            (
                "win",
                Some(2),
                true,
                false,
                "Couldnotloadthelevel",
                "nextlevel",
            ),
            (
                "win",
                Some(2),
                false,
                true,
                "Replaycomplete",
                "Enterorclick",
            ),
        ] {
            let mut run = LevelRun::new(
                Assets::synthetic_completion(kind),
                1,
                next,
                Pacing::Reference,
            )
            .unwrap();
            for _ in 0..800 {
                if run.session.result().is_some() {
                    break;
                }
                run.tick().unwrap();
            }
            assert!(run.session.result().is_some());
            run.view.result_error = error;
            run.view.replaying = replaying;
            let before = crate::diagnostics::state(&run.session);
            let audio = run.sound.diagnostic_json();
            let mut renderer = Renderer::fallback();
            renderer.reset(&run.assets).unwrap();
            let draws = renderer.frame(&run).unwrap();
            let text = ui_text(&renderer, &draws);
            assert!(text.contains(expected), "{text}");
            assert!(!text.contains(forbidden), "{text}");
            assert!(text.contains("Timeleft"));
            assert!(text.contains("Rescued"));
            assert_eq!(before, crate::diagnostics::state(&run.session));
            assert_eq!(audio, run.sound.diagnostic_json());
        }
    }
    use super::{hud::skill_name, *};
    use crate::{assets::object_frame, pacing::Pacing};
    use lemmings_resources::ObjectFlags;

    #[test]
    fn all_portal_frames_follow_disk_phase_without_changing_state_or_sound() {
        let mut renderer = Renderer::fallback();
        for set in 0..5 {
            for id in 0..2 {
                for frame in 0..super::super::assets::object_frame_count(set, id).unwrap() {
                    let atlas = renderer.textures.len() as u16;
                    renderer.textures.push(Texture::new(
                        1,
                        1,
                        vec![set * 40, id * 60, frame as u8 * 20, 255],
                    ));
                    renderer.frames.push(AssetFrame {
                        key: AssetKey::Object { set, id, frame },
                        atlas,
                        rect: [0, 0, 1, 1],
                        display: [12, 6],
                        anchor: [0, 0],
                    });
                }
            }
        }
        renderer.base = renderer.textures.len();
        let mut seen = std::collections::BTreeSet::new();
        for set in 0..5 {
            let mut run = run();
            renderer.reset(&run.assets).unwrap();
            for id in 0..2 {
                object(&mut renderer, id, false);
                let o = renderer.objects.last_mut().unwrap();
                o.set = set;
                o.placement.flags.no_overwrite = false;
                o.meta.first_frame = if id == 1 { 1 } else { 0 };
                o.meta.frame_count = if id == 1 { 10 } else { 1 };
                o.frames = Rc::new(vec![
                    vec![255, 0, 0, 255, 0, 255, 0, 255];
                    o.meta.frame_count as usize
                ]);
            }
            for _ in 0..60 {
                let state = crate::diagnostics::state(&run.session);
                let sound = run.sound.diagnostic_json();
                renderer.frame(&run).unwrap();
                assert!(renderer.source_portals.is_empty());
                assert_eq!(renderer.hd_portals.len(), 2);
                for &(theme, id, frame) in &renderer.hd_portals {
                    let expected = object_frame(
                        id == 1,
                        false,
                        usize::from(id == 1),
                        if id == 1 { 10 } else { 1 },
                        run.session.scheduler.step_state().iteration,
                    );
                    assert_eq!(frame as usize, expected);
                    seen.insert((theme, id, frame));
                    let o = renderer
                        .objects
                        .iter()
                        .find(|o| o.placement.id == id)
                        .unwrap();
                    assert_eq!(
                        &renderer.textures[o.texture].rgba[..4],
                        &[theme * 40, id * 60, frame as u8 * 20, 255]
                    );
                }
                assert_eq!(state, crate::diagnostics::state(&run.session));
                assert_eq!(sound, run.sound.diagnostic_json());
                run.tick().unwrap();
            }
        }
        assert_eq!(seen.len(), 55);
        assert!(renderer.info().contains("\"portal_frames_available\":55"));
        let run = run();
        let mut legacy = Renderer::fallback();
        legacy.reset(&run.assets).unwrap();
        object(&mut legacy, 1, false);
        legacy.objects[0].set = 4;
        legacy.frame(&run).unwrap();
        assert_eq!(legacy.source_portals, vec![(4, 1, 0)]);
        assert!(legacy.hd_portals.is_empty());
    }

    #[test]
    fn exit_flames_follow_six_frame_loop_without_mutating_state_or_audio() {
        let mut renderer = Renderer::fallback();
        for set in 0..5 {
            for id in 0..16 {
                if let Some(count) = super::super::assets::exit_effect_frame_count(set, id) {
                    for frame in 0..count {
                        let atlas = renderer.textures.len() as u16;
                        renderer.textures.push(Texture::new(
                            1,
                            1,
                            vec![set * 40, id * 20, frame as u8 * 18, 255],
                        ));
                        renderer.frames.push(AssetFrame {
                            key: AssetKey::Object { set, id, frame },
                            atlas,
                            rect: [0, 0, 1, 1],
                            display: [12, 6],
                            anchor: [0, 0],
                        });
                    }
                }
            }
        }
        renderer.base = renderer.textures.len();
        let mut seen = std::collections::BTreeSet::new();
        for set in 0..5 {
            let mut run = run();
            renderer.reset(&run.assets).unwrap();
            {
                let id = match set {
                    0 => 7,
                    4 => 8,
                    _ => 6,
                };
                object(&mut renderer, id, false);
                let o = renderer.objects.last_mut().unwrap();
                o.set = set;
                o.placement.flags.no_overwrite = false;
                o.meta.animation_flags = 2;
                o.meta.frame_count = 6;
                o.frames = Rc::new(vec![vec![255, 0, 0, 255, 0, 255, 0, 255]; 6]);
            }
            for _ in 0..12 {
                let state = crate::diagnostics::state(&run.session);
                let sound = run.sound.diagnostic_json();
                renderer.frame(&run).unwrap();
                assert!(renderer.source_exit_effects.is_empty());
                assert_eq!(renderer.hd_exit_effects.len(), 1);
                for &(theme, id, frame) in &renderer.hd_exit_effects {
                    assert_eq!(
                        u64::from(frame),
                        (run.session.scheduler.step_state().iteration + 2) % 6
                    );
                    let o = renderer
                        .objects
                        .iter()
                        .find(|o| o.placement.id == id)
                        .unwrap();
                    assert_eq!(
                        &renderer.textures[o.texture].rgba[..4],
                        &[theme * 40, id * 20, frame as u8 * 18, 255]
                    );
                    seen.insert((theme, id, frame));
                }
                assert_eq!(state, crate::diagnostics::state(&run.session));
                assert_eq!(sound, run.sound.diagnostic_json());
                run.tick().unwrap();
            }
        }
        assert_eq!(seen.len(), 30);
        assert!(
            renderer
                .info()
                .contains("\"exit_effect_frames_available\":30")
        );
        let run = run();
        let mut legacy = Renderer::fallback();
        legacy.reset(&run.assets).unwrap();
        object(&mut legacy, 8, false);
        legacy.frame(&run).unwrap();
        assert_eq!(legacy.source_exit_effects, vec![(4, 8, 0)]);
        assert!(legacy.hd_exit_effects.is_empty());
    }

    #[test]
    fn hazards_follow_all_84_disk_frames_without_mutating_state_or_audio() {
        let mut renderer = Renderer::fallback();
        for set in 0..5 {
            for id in 0..16 {
                if let Some(count) = super::super::assets::hazard_frame_count(set, id) {
                    for frame in 0..count {
                        let atlas = renderer.textures.len() as u16;
                        renderer.textures.push(Texture::new(
                            1,
                            1,
                            vec![set * 40, id * 20, frame as u8 * 13, 255],
                        ));
                        renderer.frames.push(AssetFrame {
                            key: AssetKey::Object { set, id, frame },
                            atlas,
                            rect: [0, 0, 1, 1],
                            display: [12, 6],
                            anchor: [0, 0],
                        });
                    }
                }
            }
        }
        renderer.base = renderer.textures.len();
        let mut seen = std::collections::BTreeSet::new();
        for (set, id, count) in [
            (0, 5, 8),
            (1, 5, 8),
            (1, 7, 8),
            (1, 8, 10),
            (1, 10, 10),
            (2, 5, 8),
            (2, 9, 16),
            (3, 5, 8),
            (4, 6, 8),
        ] {
            let mut run = run();
            renderer.reset(&run.assets).unwrap();
            {
                object(&mut renderer, id, false);
                let o = renderer.objects.last_mut().unwrap();
                o.set = set;
                o.placement.flags.no_overwrite = false;
                o.meta.animation_flags = 2;
                o.meta.frame_count = count;
                o.meta.trigger_effect = if id == 5 || set == 4 { 5 } else { 6 };
                o.frames = Rc::new(vec![vec![255, 0, 0, 255, 0, 255, 0, 255]; count as usize]);
            }
            for _ in 0..count * 2 {
                let state = crate::diagnostics::state(&run.session);
                let sound = run.sound.diagnostic_json();
                renderer.frame(&run).unwrap();
                assert!(renderer.source_hazards.is_empty());
                assert_eq!(renderer.hd_hazards.len(), 1);
                for &(theme, id, frame) in &renderer.hd_hazards {
                    assert_eq!(
                        u64::from(frame),
                        (run.session.scheduler.step_state().iteration + 2) % u64::from(count)
                    );
                    let o = renderer
                        .objects
                        .iter()
                        .find(|o| o.placement.id == id)
                        .unwrap();
                    assert_eq!(
                        &renderer.textures[o.texture].rgba[..4],
                        &[theme * 40, id * 20, frame as u8 * 13, 255]
                    );
                    seen.insert((theme, id, frame));
                }
                assert_eq!(state, crate::diagnostics::state(&run.session));
                assert_eq!(sound, run.sound.diagnostic_json());
                run.tick().unwrap();
            }
        }
        assert_eq!(seen.len(), 84);
        assert!(renderer.info().contains("\"hazard_frames_available\":84"));
        let run = run();
        let mut legacy = Renderer::fallback();
        legacy.reset(&run.assets).unwrap();
        object(&mut legacy, 6, false);
        legacy.frame(&run).unwrap();
        assert_eq!(legacy.source_hazards, vec![(4, 6, 0)]);
        assert!(legacy.hd_hazards.is_empty());
    }

    #[test]
    fn flags_and_arrows_follow_all_212_disk_frames_without_mutating_masks_state_or_audio() {
        let mut renderer = Renderer::fallback();
        for set in 0..5 {
            for id in 0..16 {
                if let Some(count) = super::super::assets::decor_frame_count(set, id) {
                    for frame in 0..count {
                        let atlas = renderer.textures.len() as u16;
                        renderer.textures.push(Texture::new(
                            1,
                            1,
                            vec![set * 40, id * 20, frame as u8 * 13, 255],
                        ));
                        renderer.frames.push(AssetFrame {
                            key: AssetKey::Object { set, id, frame },
                            atlas,
                            rect: [0, 0, 1, 1],
                            display: [12, 6],
                            anchor: [0, 0],
                        });
                    }
                }
            }
        }
        renderer.base = renderer.textures.len();
        let mut seen = std::collections::BTreeSet::new();
        for (set, id, count) in [
            (0, 2, 14),
            (0, 9, 14),
            (1, 2, 14),
            (1, 9, 14),
            (2, 2, 14),
            (2, 7, 14),
            (3, 2, 14),
            (3, 7, 14),
            (4, 2, 14),
            (4, 3, 14),
            (0, 3, 7),
            (0, 4, 7),
            (1, 3, 8),
            (1, 4, 8),
            (2, 3, 7),
            (2, 4, 7),
            (3, 3, 7),
            (3, 4, 7),
            (4, 4, 7),
            (4, 5, 7),
        ] {
            let mut run = run();
            renderer.reset(&run.assets).unwrap();
            {
                object(&mut renderer, id, false);
                let o = renderer.objects.last_mut().unwrap();
                o.set = set;
                o.placement.flags.no_overwrite = false;
                o.meta.animation_flags = 2;
                o.meta.frame_count = count;
                o.meta.trigger_effect = if count == 14 {
                    0
                } else if id == 3 || set == 4 && id == 4 {
                    7
                } else {
                    8
                };
                o.frames = Rc::new(vec![vec![255, 0, 0, 255, 0, 255, 0, 255]; count as usize]);
            }
            let terrain = run.session.terrain().to_vec();
            let bricks = run.session.brick_mask().to_vec();
            let objects = run.session.object_map_data().to_vec();
            let one_way = (
                run.assets.one_way_left.clone(),
                run.assets.one_way_right.clone(),
            );
            for _ in 0..count * 2 {
                let state = crate::diagnostics::state(&run.session);
                let sound = run.sound.diagnostic_json();
                renderer.frame(&run).unwrap();
                assert!(renderer.source_decor.is_empty());
                assert_eq!(renderer.hd_decor.len(), 1);
                for &(theme, id, frame) in &renderer.hd_decor {
                    assert_eq!(
                        u64::from(frame),
                        (run.session.scheduler.step_state().iteration + 2) % u64::from(count)
                    );
                    let o = renderer
                        .objects
                        .iter()
                        .find(|o| o.placement.id == id)
                        .unwrap();
                    assert_eq!(
                        &renderer.textures[o.texture].rgba[..4],
                        &[theme * 40, id * 20, frame as u8 * 13, 255]
                    );
                    seen.insert((theme, id, frame));
                }
                assert_eq!(state, crate::diagnostics::state(&run.session));
                assert_eq!(sound, run.sound.diagnostic_json());
                assert_eq!(run.session.terrain(), terrain);
                assert_eq!(run.session.brick_mask(), bricks);
                assert_eq!(run.session.object_map_data(), objects);
                assert_eq!(
                    (&run.assets.one_way_left, &run.assets.one_way_right),
                    (&one_way.0, &one_way.1)
                );
                run.tick().unwrap();
            }
        }
        assert_eq!(seen.len(), 212);
    }

    #[test]
    fn trap_art_tracks_live_trigger_frames_reuse_and_pause_without_mutating_game() {
        let mut renderer = Renderer::fallback();
        for set in 0..5 {
            for id in 0..16 {
                if let Some(count) = super::super::assets::trap_frame_count(set, id) {
                    for frame in 0..count {
                        let atlas = renderer.textures.len() as u16;
                        renderer.textures.push(Texture::new(
                            1,
                            1,
                            vec![set * 40, id * 20, frame as u8 * 6, 255],
                        ));
                        renderer.frames.push(AssetFrame {
                            key: AssetKey::Object { set, id, frame },
                            atlas,
                            rect: [0, 0, 1, 1],
                            display: [12, 6],
                            anchor: [0, 0],
                        });
                    }
                }
            }
        }
        renderer.base = renderer.textures.len();
        let mut seen = std::collections::BTreeSet::new();
        for (set, id, count) in [
            (0, 6, 15),
            (0, 8, 17),
            (0, 10, 12),
            (2, 8, 15),
            (3, 8, 37),
            (3, 9, 7),
            (3, 10, 7),
            (4, 7, 25),
            (4, 9, 8),
            (4, 10, 16),
        ] {
            let mut assets = Assets::synthetic_hazards(0, false);
            assets.traps[0] = Some(lemmings_core::TrapState::new(count, 0).unwrap());
            let mut run = LevelRun::new(assets, 1, None, Pacing::Dos).unwrap();
            renderer.reset(&run.assets).unwrap();
            let target = object(&mut renderer, id, false);
            let o = renderer.objects.last_mut().unwrap();
            o.set = set;
            o.placement.flags.no_overwrite = false;
            o.meta.trigger_effect = 4;
            o.meta.frame_count = count;
            o.meta.animation_flags = 1;
            o.frames = Rc::new(vec![vec![255, 0, 0, 255, 0, 255, 0, 255]; count as usize]);
            let mut paused = false;
            let mut started = false;
            let mut reused = false;
            let mut cycles = 0;
            let mut was_triggered = false;
            for _ in 0..300 {
                let trap = run.session.traps()[0].unwrap();
                if trap.triggered() && !was_triggered {
                    if started {
                        reused = true;
                    }
                    started = true;
                }
                if !trap.triggered() && was_triggered {
                    cycles += 1;
                }
                was_triggered = trap.triggered();
                let state = crate::diagnostics::state(&run.session);
                let sound = run.sound.diagnostic_json();
                renderer.frame(&run).unwrap();
                assert!(renderer.source_traps.is_empty());
                assert_eq!(renderer.hd_traps, vec![(set, id, u16::from(trap.frame()))]);
                assert_eq!(
                    &renderer.textures[target].rgba[..4],
                    &[set * 40, id * 20, trap.frame() * 6, 255]
                );
                assert_eq!(state, crate::diagnostics::state(&run.session));
                assert_eq!(sound, run.sound.diagnostic_json());
                seen.insert((set, id, trap.frame()));
                if trap.triggered() && !paused {
                    run.session
                        .queue(lemmings_core::InputCommand::Pause)
                        .unwrap();
                    run.tick().unwrap();
                    let frozen = run.session.traps()[0];
                    for _ in 0..3 {
                        run.tick().unwrap();
                        renderer.frame(&run).unwrap();
                        assert_eq!(run.session.traps()[0], frozen);
                    }
                    run.session
                        .queue(lemmings_core::InputCommand::Resume)
                        .unwrap();
                    run.tick().unwrap();
                    paused = true;
                }
                run.tick().unwrap();
            }
            assert!(started && reused && cycles > 0 && paused, "{set}/{id}");
        }
        assert_eq!(seen.len(), 159);
        assert!(renderer.info().contains("\"trap_frames_available\":159"));
    }

    fn run() -> LevelRun {
        let mut assets = Assets::synthetic_builder();
        assets.terrain.fill(0);
        assets.terrain[10 * assets.width + 10] = 1;
        LevelRun::new(assets, 1, None, Pacing::Reference).unwrap()
    }
    fn object(renderer: &mut Renderer, id: u8, on_terrain: bool) -> usize {
        let texture = renderer.textures.len();
        renderer.textures.push(Texture::new(1, 1, vec![0; 4]));
        renderer.objects.push(Object {
            placement: ObjectPlacement {
                slot: id as usize,
                x: 10,
                y: 10,
                id,
                flags: ObjectFlags {
                    upside_down: false,
                    no_overwrite: true,
                    only_on_terrain: on_terrain,
                },
            },
            meta: GroundObject {
                slot: id as usize,
                width: 2,
                height: 1,
                frame_count: 1,
                ..Default::default()
            },
            set: 4,
            frames: Rc::new(vec![vec![255, 0, 0, 255, 0, 255, 0, 255]]),
            texture,
            last: None,
        });
        texture
    }
    #[test]
    fn logical_terrain_and_prior_objects_clip_hd_pixels_in_original_draw_order() {
        let run = run();
        let mut r = Renderer::fallback();
        r.reset(&run.assets).unwrap();
        let first = object(&mut r, 2, false);
        let second = object(&mut r, 3, false);
        r.objects(&run, 0, &mut Vec::new()).unwrap();
        assert_eq!(r.textures[first].rgba[3], 0);
        assert_eq!(&r.textures[first].rgba[24..28], &[0, 255, 0, 255]);
        assert!(r.textures[second].rgba.iter().all(|&v| v == 0));
        let rev = r.textures[first].revision;
        r.objects(&run, 0, &mut Vec::new()).unwrap();
        assert_eq!(r.textures[first].revision, rev);
        r.objects.clear();
        let on_terrain = object(&mut r, 2, true);
        r.objects(&run, 0, &mut Vec::new()).unwrap();
        assert_eq!(&r.textures[on_terrain].rgba[..4], &[255, 0, 0, 255]);
        assert_eq!(r.textures[on_terrain].rgba[27], 0);
    }
    #[test]
    fn a_single_visible_mask_edit_rebuilds_one_chunk_and_keeps_other_textures() {
        let run = run();
        let mut r = Renderer::fallback();
        r.reset(&run.assets).unwrap();
        r.frame(&run).unwrap();
        let before = r.terrain_rebuilds();
        let other = r.textures[r.chunk_base + 1].rgba.clone();
        let mut mask = run.session.render_terrain().to_vec();
        mask[10 * run.assets.width + 10] = 0;
        r.terrain(
            &mask,
            run.session.render_bricks(),
            &run.assets.steel,
            0,
            &mut Vec::new(),
        )
        .unwrap();
        assert_eq!(r.terrain_rebuilds(), before + 1);
        assert_eq!(r.textures[r.chunk_base + 1].rgba, other);
        assert!(r.textures[r.chunk_base].rgba.iter().all(|&v| v == 0));
    }

    #[test]
    fn steel_and_stairs_keep_texture_phase_across_chunks_scroll_and_holes() {
        let mut assets = Assets::synthetic_builder();
        assets.terrain.fill(1);
        assets.steel.fill(1);
        let run = LevelRun::new(assets, 1, None, Pacing::Reference).unwrap();
        let state = crate::diagnostics::state(&run.session);
        let sound = run.sound.diagnostic_json();
        for stairs in [false, true] {
            let mut r = Renderer::fallback();
            r.reset(&run.assets).unwrap();
            let bricks = vec![u8::from(stairs); run.assets.terrain.len()];
            r.terrain(
                run.session.render_terrain(),
                &bricks,
                &run.assets.steel,
                0,
                &mut Vec::new(),
            )
            .unwrap();
            let first = r.textures[r.chunk_base + 1].rgba.clone();
            let second = r.textures[r.chunk_base + 2].rgba.clone();
            assert_ne!(
                first, second,
                "chunk-local patterns must not repeat their seed"
            );
            r.terrain(
                run.session.render_terrain(),
                &bricks,
                &run.assets.steel,
                64,
                &mut Vec::new(),
            )
            .unwrap();
            assert_eq!(first, r.textures[r.chunk_base + 1].rgba);
            assert_eq!(second, r.textures[r.chunk_base + 2].rgba);
            let rebuilds = r.terrain_rebuilds();
            r.terrain(
                run.session.render_terrain(),
                &bricks,
                &run.assets.steel,
                0,
                &mut Vec::new(),
            )
            .unwrap();
            assert_eq!(rebuilds, r.terrain_rebuilds());
            let mut mask = run.session.render_terrain().to_vec();
            mask[32 * run.assets.width + 64] = 0;
            r.terrain(&mask, &bricks, &run.assets.steel, 64, &mut Vec::new())
                .unwrap();
            let id = r.chunk_base + r.chunks_x + 2;
            assert_eq!(&r.textures[id].rgba[..4], &[0; 4]);
            assert!(r.terrain(&mask, &bricks, &[], 0, &mut Vec::new()).is_err());
            assert_eq!(state, crate::diagnostics::state(&run.session));
            assert_eq!(sound, run.sound.diagnostic_json());
        }
    }
    #[test]
    fn draw_wire_has_fixed_records_and_keeps_clip_and_alpha_explicit() {
        assert_eq!(
            Draw::GameClip(true).wire(),
            [2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            Draw::Fill {
                rect: [-6, 2, 8, 9],
                color: [10, 20, 30, 128]
            }
            .wire(),
            [0, -6, 2, 8, 9, 10, 20, 30, 128, 0, 0, 0]
        );
        assert_eq!(
            Draw::Blit {
                texture: 7,
                source: [1, 2, 3, 4],
                dest: [-5, 6, 7, 8]
            }
            .wire(),
            [1, 7, 1, 2, 3, 4, -5, 6, 7, 8, 0, 0]
        );
    }

    #[test]
    fn all_materials_keep_masks_bricks_steel_one_way_and_terrain_edits() {
        let mut run = run();
        let at = 10 * run.assets.width + 10;
        run.assets.one_way_left[at] = 1;
        let mut r = Renderer::fallback();
        for set in 0..5 {
            r.textures
                .push(Texture::new(1, 1, vec![set * 40, 20, 30, 255]));
            r.frames.push(AssetFrame {
                key: AssetKey::material(set).unwrap(),
                atlas: set.into(),
                rect: [0, 0, 1, 1],
                display: [256, 256],
                anchor: [0, 0],
            });
        }
        r.base = r.textures.len();
        r.reset(&run.assets).unwrap();
        assert_eq!(r.material, Some(0));
        let state = crate::diagnostics::state(&run.session);
        let sound = run.sound.diagnostic_json();
        let pixel = (60 * 192 + 60) * 4;
        for set in 0..5 {
            r.select_material(set, false);
            r.dirty.fill(true);
            r.frame(&run).unwrap();
            assert_eq!(
                &r.textures[r.chunk_base].rgba[pixel..pixel + 4],
                &[set * 40, 20, 30, 255]
            );
            assert_eq!(r.textures[r.chunk_base].rgba[3], 0);
            assert_eq!(state, crate::diagnostics::state(&run.session));
            assert_eq!(sound, run.sound.diagnostic_json());
            let mut removed = run.session.render_terrain().to_vec();
            removed[at] = 0;
            let rebuilds = r.terrain_rebuilds();
            r.terrain(
                &removed,
                run.session.render_bricks(),
                &run.assets.steel,
                0,
                &mut Vec::new(),
            )
            .unwrap();
            assert_eq!(r.terrain_rebuilds(), rebuilds + 1);
            assert!(r.textures[r.chunk_base].rgba.iter().all(|&v| v == 0));
        }
        r.select_material(4, true);
        assert_eq!(r.material, None);
        r.select_material(5, false);
        assert_eq!(r.material, None);
        r.select_material(4, false);
        r.frames.pop();
        r.select_material(4, false);
        assert_eq!(r.material, None);
        r.select_material(3, false);
        let mut steel = run.assets.steel.clone();
        steel[at] = 1;
        let mut bricks = run.session.render_bricks().to_vec();
        r.dirty.fill(true);
        r.terrain(
            run.session.render_terrain(),
            &bricks,
            &steel,
            0,
            &mut Vec::new(),
        )
        .unwrap();
        assert_eq!(
            &r.textures[r.chunk_base].rgba[pixel..pixel + 4],
            &surface::steel_pixel((at % run.assets.width) * 6, (at / run.assets.width) * 6, 3)
        );
        bricks[at] = 1;
        r.terrain(
            run.session.render_terrain(),
            &bricks,
            &steel,
            0,
            &mut Vec::new(),
        )
        .unwrap();
        assert_eq!(
            &r.textures[r.chunk_base].rgba[pixel..pixel + 4],
            &surface::masonry_pixel((at % run.assets.width) * 6, (at / run.assets.width) * 6)
        );
    }

    #[test]
    fn material_sampling_keeps_world_alignment_across_chunks_and_scroll() {
        let mut assets = Assets::synthetic_builder();
        assets.terrain.fill(1);
        let run = LevelRun::new(assets, 1, None, Pacing::Reference).unwrap();
        let mut r = Renderer::fallback();
        r.textures
            .push(Texture::new(2, 1, vec![10, 20, 30, 255, 40, 50, 60, 255]));
        r.frames.push(AssetFrame {
            key: AssetKey::Rock,
            atlas: 0,
            rect: [0, 0, 2, 1],
            display: [256, 256],
            anchor: [0, 0],
        });
        r.base = 1;
        r.reset(&run.assets).unwrap();
        r.frame(&run).unwrap();
        assert_eq!(
            &r.textures[r.chunk_base].rgba[(18 * 192 + 191) * 4..(18 * 192 + 192) * 4],
            &[40, 50, 60, 255]
        );
        assert_eq!(
            &r.textures[r.chunk_base + 1].rgba[18 * 192 * 4..18 * 192 * 4 + 4],
            &[40, 50, 60, 255]
        );
        let texture = r.textures[r.chunk_base + 1].rgba.clone();
        let rebuilds = r.terrain_rebuilds();
        r.terrain(
            run.session.render_terrain(),
            run.session.render_bricks(),
            &run.assets.steel,
            32,
            &mut Vec::new(),
        )
        .unwrap();
        assert_eq!(texture, r.textures[r.chunk_base + 1].rgba);
        assert_eq!(r.terrain_rebuilds(), rebuilds + r.chunks_y as u64);
    }
    #[test]
    fn a_cut_at_a_chunk_boundary_relights_the_neighbor_without_mutating_the_run() {
        let mut assets = Assets::synthetic_builder();
        assets.terrain.fill(1);
        let run = LevelRun::new(assets, 1, None, Pacing::Reference).unwrap();
        let mut renderer = Renderer::fallback();
        renderer
            .textures
            .push(Texture::new(1, 1, vec![128, 128, 128, 255]));
        renderer.frames.push(AssetFrame {
            key: AssetKey::Rock,
            atlas: 0,
            rect: [0, 0, 1, 1],
            display: [768, 768],
            anchor: [0, 0],
        });
        renderer.base = 1;
        renderer.reset(&run.assets).unwrap();
        renderer.frame(&run).unwrap();
        let state = crate::diagnostics::state(&run.session);
        let untouched = renderer.textures[renderer.chunk_base + 2].rgba.clone();
        let at = (123 * 192 + 191) * 4;
        assert_eq!(renderer.textures[renderer.chunk_base].rgba[at], 128);
        let before = renderer.terrain_rebuilds();
        let mut mask = run.session.render_terrain().to_vec();
        mask[20 * run.assets.width + 32] = 0;
        renderer
            .terrain(
                &mask,
                run.session.render_bricks(),
                &run.assets.steel,
                0,
                &mut Vec::new(),
            )
            .unwrap();
        assert_eq!(renderer.terrain_rebuilds(), before + 2);
        assert!(renderer.textures[renderer.chunk_base].rgba[at] < 128);
        assert_eq!(renderer.textures[renderer.chunk_base + 2].rgba, untouched);
        assert_eq!(state, crate::diagnostics::state(&run.session));
        assert_eq!(
            renderer.textures[renderer.chunk_base + 1].rgba[(123 * 192) * 4 + 3],
            0
        );
    }
    #[test]
    fn special_panorama_is_world_aligned_masked_and_resets_to_original() {
        let mut assets = Assets::synthetic_builder();
        assets.width = 1600;
        assets.terrain = vec![1; 1600 * 160];
        assets.steel = vec![0; 1600 * 160];
        assets.one_way_left = vec![0; 1600 * 160];
        assets.one_way_right = vec![0; 1600 * 160];
        let run = LevelRun::new(assets, 1, None, Pacing::Reference).unwrap();
        let mut r = Renderer::fallback();
        for set in 0..4 {
            r.textures.push(Texture::new(
                2,
                1,
                vec![20 + set, 30, 40, 255, 80 + set, 90, 100, 255],
            ));
            r.frames.push(AssetFrame {
                key: AssetKey::Special { set },
                atlas: set.into(),
                rect: [0, 0, 2, 1],
                display: [960, 160],
                anchor: [0, 0],
            });
        }
        r.base = 4;
        r.reset(&run.assets).unwrap();
        let state = crate::diagnostics::state(&run.session);
        let sound = run.sound.diagnostic_json();
        let sample = |r: &Renderer, x: usize| {
            let id = x / 32;
            let at = (x % 32) * 6 * 4;
            r.textures[r.chunk_base + id].rgba[at..at + 4].to_vec()
        };
        for set in 0..4 {
            r.select_special(Some(set));
            r.dirty.fill(true);
            for camera in [288, 768, 960] {
                r.terrain(
                    run.session.render_terrain(),
                    run.session.render_bricks(),
                    &run.assets.steel,
                    camera,
                    &mut Vec::new(),
                )
                .unwrap();
            }
            assert_eq!(sample(&r, 304), vec![20 + set, 30, 40, 255]);
            assert_eq!(sample(&r, 783), vec![50 + set, 60, 70, 255]);
            assert_eq!(sample(&r, 784), vec![50 + set, 60, 70, 255]);
            assert_eq!(sample(&r, 1263), vec![80 + set, 90, 100, 255]);
            assert_ne!(sample(&r, 1264), vec![80 + set, 90, 100, 255]);
            let mut mask = run.session.render_terrain().to_vec();
            mask[304] = 0;
            r.terrain(
                &mask,
                run.session.render_bricks(),
                &run.assets.steel,
                288,
                &mut Vec::new(),
            )
            .unwrap();
            assert_eq!(sample(&r, 304), vec![0; 4]);
            assert_eq!(state, crate::diagnostics::state(&run.session));
            assert_eq!(sound, run.sound.diagnostic_json());
        }
        r.select_special(Some(4));
        assert_eq!(r.special, None);
        r.select_special(Some(2));
        r.reset(&run.assets).unwrap();
        assert_eq!(r.special, None);
        let mut fallback = Renderer::fallback();
        fallback.select_special(Some(0));
        assert_eq!(fallback.special, None);
    }
}
