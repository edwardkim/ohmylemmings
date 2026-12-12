//! HD level object compositing (`only_on_terrain`, `no_overwrite`, `upside_down`, caching).

use super::{Draw, ObjectCacheKey, Renderer};
use crate::{
    LevelRun,
    assets::object_frame,
    hd::{
        assets::{
            AssetKey, decor_frame_count, exit_effect_frame_count, hazard_frame_count,
            trap_frame_count,
        },
        surface,
    },
};
use std::{error::Error, rc::Rc};

impl Renderer {
    pub(super) fn objects(
        &mut self,
        run: &LevelRun,
        camera: i32,
        out: &mut Vec<Draw>,
    ) -> Result<(), Box<dyn Error>> {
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
        let mask = run.session.render_terrain();
        let has_no_overwrite = self
            .objects
            .iter()
            .any(|o| !o.placement.flags.only_on_terrain && o.placement.flags.no_overwrite);
        if has_no_overwrite {
            self.occupied_scratch.clear();
            self.occupied_scratch.extend_from_slice(mask);
        }
        let mut compact = 0;
        let mut selected = Vec::with_capacity(self.objects.len());
        for o in &self.objects {
            let trap = compact;
            if o.placement.id != 1 {
                compact += 1;
            }
            let frame = if o.placement.id != 1 && o.meta.trigger_effect == 4 && trap < 16 {
                run.session.traps()[trap].map(|t| t.frame() as usize)
            } else {
                None
            }
            .unwrap_or_else(|| {
                object_frame(
                    o.placement.id == 1,
                    o.meta.animation_loops(),
                    o.meta.first_frame as usize,
                    o.meta.frame_count as usize,
                    run.session.scheduler.step_state().iteration,
                )
            });
            selected.push(frame);
        }
        let view_left = camera * 6;
        let view_right = (camera + 320) * 6;
        let mut drawn_boxes: Vec<(i32, i32, i32, i32, usize)> = Vec::new();
        for on_terrain in [true, false] {
            for (index, &frame) in selected.iter().enumerate() {
                let (p, meta, set, texture) = {
                    let o = &self.objects[index];
                    (o.placement, o.meta, o.set, o.texture)
                };
                if p.flags.only_on_terrain != on_terrain {
                    continue;
                }
                let hd = self
                    .hd_frame(AssetKey::Object {
                        set,
                        id: p.id,
                        frame: frame as u16,
                    })
                    .copied();
                if p.id <= 1 {
                    let key = (set, p.id, frame as u16);
                    if hd.is_some() {
                        self.hd_portals.push(key);
                    } else {
                        self.source_portals.push(key);
                    }
                }
                if exit_effect_frame_count(set, p.id).is_some() {
                    let key = (set, p.id, frame as u16);
                    if hd.is_some() {
                        self.hd_exit_effects.push(key);
                    } else {
                        self.source_exit_effects.push(key);
                    }
                }
                if hazard_frame_count(set, p.id).is_some() {
                    let key = (set, p.id, frame as u16);
                    if hd.is_some() {
                        self.hd_hazards.push(key);
                    } else {
                        self.source_hazards.push(key);
                    }
                }
                if trap_frame_count(set, p.id).is_some() {
                    let key = (set, p.id, frame as u16);
                    if hd.is_some() {
                        self.hd_traps.push(key);
                    } else {
                        self.source_traps.push(key);
                    }
                }
                if decor_frame_count(set, p.id).is_some() {
                    let key = (set, p.id, frame as u16);
                    if hd.is_some() {
                        self.hd_decor.push(key);
                    } else {
                        self.source_decor.push(key);
                    }
                }
                let (w, h, ax, ay) = hd.map_or(
                    (meta.width as usize * 6, meta.height as usize * 6, 0, 0),
                    |f| {
                        (
                            f.display[0] as usize,
                            f.display[1] as usize,
                            i32::from(f.anchor[0]),
                            i32::from(f.anchor[1]),
                        )
                    },
                );
                let origin_x = p.x * 6 - ax;
                let origin_y = if p.flags.upside_down {
                    i32::from(p.y) * 6 + i32::from(meta.height) * 6 - h as i32 + ay
                } else {
                    i32::from(p.y) * 6 - ay
                };
                let visible = origin_x + w as i32 > view_left && origin_x < view_right;
                let frames = Rc::clone(&self.objects[index].frames);
                let original = frames.get(frame).ok_or("object frame out of range")?;
                if visible {
                    let cache_key = if p.flags.only_on_terrain {
                        ObjectCacheKey::OnTerrain(frame, self.epoch)
                    } else if p.flags.no_overwrite {
                        let (l0, t0, r0, b0) = (
                            origin_x.div_euclid(6),
                            origin_y.div_euclid(6),
                            (origin_x + w as i32).div_euclid(6) + 1,
                            (origin_y + h as i32).div_euclid(6) + 1,
                        );
                        let deps = drawn_boxes
                            .iter()
                            .filter(|&&(l, t, r, b, _)| l < r0 && r > l0 && t < b0 && b > t0)
                            .map(|&(_, _, _, _, f)| f)
                            .collect();
                        ObjectCacheKey::NoOverwrite(frame, self.epoch, deps)
                    } else {
                        ObjectCacheKey::Plain(frame)
                    };
                    // Flags operate on the original logical drawing provenance. Atlas
                    // color/alpha never becomes physical terrain or a trigger.
                    if self.objects[index].last.as_ref() != Some(&cache_key) {
                        let mut rgba = vec![0; w * h * 4];
                        let occupied = &self.occupied_scratch;
                        for y in 0..h {
                            for x in 0..w {
                                let world_x = (origin_x + x as i32).div_euclid(6);
                                let world_y = (origin_y + y as i32).div_euclid(6);
                                if world_x < 0
                                    || world_y < 0
                                    || world_x >= self.width as i32
                                    || world_y >= self.height as i32
                                {
                                    continue;
                                }
                                let at = world_y as usize * self.width + world_x as usize;
                                if if p.flags.only_on_terrain {
                                    mask[at] == 0
                                } else {
                                    p.flags.no_overwrite && occupied[at] != 0
                                } {
                                    continue;
                                }
                                let sy = if p.flags.upside_down { h - 1 - y } else { y };
                                let color = if let Some(f) = hd {
                                    let t = &self.textures[f.atlas as usize];
                                    let color = surface::sample_rgba(t, f.rect, x, sy, [w, h]);
                                    if set == 4 && matches!(meta.trigger_effect, 7 | 8) {
                                        surface::ruby_arrow(t, f.rect, x, sy, [w, h], color)
                                    } else {
                                        color
                                    }
                                } else {
                                    let at = (sy / 6 * meta.width as usize + x / 6) * 4;
                                    original[at..at + 4].try_into().unwrap()
                                };
                                rgba[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&color);
                            }
                        }
                        self.textures[texture].replace(w as u32, h as u32, rgba);
                        self.objects[index].last = Some(cache_key);
                    }
                    out.push(Draw::Blit {
                        texture,
                        source: [0, 0, w as u32, h as u32],
                        dest: [origin_x - view_left, origin_y, w as i32, h as i32],
                    });
                }
                if has_no_overwrite {
                    let occupied = &mut self.occupied_scratch;
                    for y in 0..meta.height as usize {
                        for x in 0..meta.width as usize {
                            let wx = p.x + x as i32;
                            let wy = p.y as usize + y;
                            if wx < 0 || wx >= self.width as i32 || wy >= self.height {
                                continue;
                            }
                            let sy = if p.flags.upside_down {
                                meta.height as usize - 1 - y
                            } else {
                                y
                            };
                            if original[(sy * meta.width as usize + x) * 4 + 3] == 0 {
                                continue;
                            }
                            let at = wy * self.width + wx as usize;
                            if (p.flags.only_on_terrain && mask[at] == 0)
                                || (!p.flags.only_on_terrain
                                    && p.flags.no_overwrite
                                    && occupied[at] != 0)
                            {
                                continue;
                            }
                            occupied[at] = 1;
                        }
                    }
                    drawn_boxes.push((
                        p.x,
                        i32::from(p.y),
                        p.x + i32::from(meta.width),
                        i32::from(p.y) + i32::from(meta.height),
                        frame,
                    ));
                }
            }
        }
        Ok(())
    }
}
