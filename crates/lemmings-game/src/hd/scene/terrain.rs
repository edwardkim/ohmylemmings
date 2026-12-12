//! Dirty-chunked HD terrain surface baking and minimap rasterization.

use super::{CHUNK, Draw, Renderer};
use crate::hd::{assets::AssetKey, surface};
use std::error::Error;

impl Renderer {
    pub(super) fn terrain(
        &mut self,
        mask: &[u8],
        bricks: &[u8],
        steel: &[u8],
        camera: i32,
        out: &mut Vec<Draw>,
    ) -> Result<(), Box<dyn Error>> {
        if mask.len() != self.old_mask.len()
            || bricks.len() != mask.len()
            || steel.len() != mask.len()
        {
            return Err("HD mask length".into());
        }
        let changed = mask != self.old_mask.as_slice() || bricks != self.old_bricks.as_slice();
        if changed {
            if !self.dirty.iter().all(|&d| d) {
                for i in 0..mask.len() {
                    if mask[i] != self.old_mask[i] || bricks[i] != self.old_bricks[i] {
                        // A cut changes edge lighting up to two cells away, including
                        // the adjacent cached chunk at a boundary.
                        let (x, y) = (i % self.width, i / self.width);
                        for cy in y.saturating_sub(2) / CHUNK..=(y + 2).min(self.height - 1) / CHUNK
                        {
                            for cx in
                                x.saturating_sub(2) / CHUNK..=(x + 2).min(self.width - 1) / CHUNK
                            {
                                self.dirty[cy * self.chunks_x + cx] = true;
                            }
                        }
                    }
                }
            }
            self.old_mask.copy_from_slice(mask);
            self.old_bricks.copy_from_slice(bricks);
            self.epoch = self.epoch.wrapping_add(1);
        }
        let material = self
            .material
            .and_then(AssetKey::material)
            .and_then(|key| self.hd_frame(key))
            .copied();
        let special = self
            .special
            .and_then(|set| self.hd_frame(AssetKey::Special { set }))
            .copied();
        if let Some(frame) = material {
            let texture = &self.textures[frame.atlas as usize];
            if self.surface.as_ref().is_none_or(|(cached, revision, _)| {
                *cached != frame || *revision != texture.revision
            }) {
                self.surface = Some((
                    frame,
                    texture.revision,
                    surface::Material::new(texture, frame),
                ));
            }
        } else {
            self.surface = None;
        }
        for cy in 0..self.chunks_y {
            for cx in 0..self.chunks_x {
                let x = cx * CHUNK;
                let y = cy * CHUNK;
                let w = CHUNK.min(self.width - x);
                let h = CHUNK.min(self.height - y);
                if x as i32 + w as i32 <= camera || x as i32 >= camera + 320 {
                    continue;
                }
                let id = cy * self.chunks_x + cx;
                let texture = self.chunk_base + id;
                if self.dirty[id] {
                    self.chunk_scratch.clear();
                    self.chunk_scratch.resize(w * h * 36 * 4, 0);
                    let rgba = &mut self.chunk_scratch;
                    for py in 0..h * 6 {
                        for px in 0..w * 6 {
                            let wx = x + px / 6;
                            let wy = y + py / 6;
                            let i = wy * self.width + wx;
                            if mask[i] == 0 {
                                continue;
                            }
                            let color = if bricks[i] != 0 {
                                surface::shade(
                                    surface::masonry_pixel(x * 6 + px, y * 6 + py),
                                    mask,
                                    self.width,
                                    x * 6 + px,
                                    y * 6 + py,
                                )
                            } else if steel[i] != 0 {
                                surface::shade(
                                    surface::shade(
                                        surface::steel_pixel(
                                            x * 6 + px,
                                            y * 6 + py,
                                            self.material.unwrap_or(0),
                                        ),
                                        steel,
                                        self.width,
                                        x * 6 + px,
                                        y * 6 + py,
                                    ),
                                    mask,
                                    self.width,
                                    x * 6 + px,
                                    y * 6 + py,
                                )
                            } else if let Some(r) = special.filter(|_| (304..1264).contains(&wx)) {
                                // VGASPEC is 960x160 at x=304 (terrain.rs). Sample in
                                // world HD coordinates so scrolling/chunk edits never rephase it.
                                let source = &self.textures[r.atlas as usize];
                                let mut color = surface::sample_rgba(
                                    source,
                                    r.rect,
                                    x * 6 + px - 304 * 6,
                                    y * 6 + py,
                                    [960 * 6, 160 * 6],
                                );
                                color[3] = 255;
                                color
                            } else if let Some((_, _, surface)) = &self.surface {
                                surface::contour(
                                    surface::shade(
                                        surface.pixel(x * 6 + px, y * 6 + py),
                                        mask,
                                        self.width,
                                        x * 6 + px,
                                        y * 6 + py,
                                    ),
                                    mask,
                                    self.width,
                                    x * 6 + px,
                                    y * 6 + py,
                                    self.material.unwrap_or(0),
                                )
                            } else {
                                let mut c = self.initial[i];
                                c[3] = 255;
                                c
                            };
                            let at = (py * w * 6 + px) * 4;
                            rgba[at..at + 4].copy_from_slice(&color);
                        }
                    }
                    self.textures[texture].replace_from_slice(
                        (w * 6) as u32,
                        (h * 6) as u32,
                        &self.chunk_scratch,
                    );
                    self.dirty[id] = false;
                    self.terrain_rebuilds += 1;
                }
                out.push(Draw::Blit {
                    texture,
                    source: [0, 0, (w * 6) as u32, (h * 6) as u32],
                    dest: [
                        (x as i32 - camera) * 6,
                        y as i32 * 6,
                        (w * 6) as i32,
                        (h * 6) as i32,
                    ],
                });
            }
        }
        if changed {
            let mut rgba = vec![0; 248 * 88 * 4];
            for y in 0..88 {
                for x in 0..248 {
                    let wx = x * self.width / 248;
                    let wy = y * self.height / 88;
                    let solid = mask[wy * self.width + wx] != 0;
                    let at = (y * 248 + x) * 4;
                    rgba[at..at + 4].copy_from_slice(if solid {
                        &[146, 183, 134, 255]
                    } else {
                        &[15, 28, 33, 255]
                    });
                }
            }
            self.textures[self.mini].replace(248, 88, rgba);
        }
        Ok(())
    }
}
