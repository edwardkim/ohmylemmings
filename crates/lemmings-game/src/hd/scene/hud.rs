//! HD bottom HUD bar, control cards, minimap frame, and pause/result overlays.

use super::{Draw, Renderer};
use crate::{
    LevelRun,
    hd::{
        Control,
        assets::AssetKey,
        control_regions, font,
        snapshot::Snapshot,
        ui::{self, Ink},
    },
    panel,
    render::SelectedSkill,
};

impl Renderer {
    pub(super) fn draw_hud(&self, run: &LevelRun, s: &Snapshot<'_>, out: &mut Vec<Draw>) {
        Self::fill(out, [0, 960, 1920, 120], ui::BACKGROUND);
        Self::fill(out, [0, 960, 1920, 2], [79, 110, 89, 255]);
        let title = font::fit(
            &format!(
                "{} {:02}  -  {}",
                s.level.difficulty().name(),
                s.level.number(),
                s.title
            ),
            20,
            368,
        );
        self.text(out, 16, 968, &title, 20, Ink::Main);
        self.text(
            out,
            16,
            995,
            &format!(
                "Alive {}   Saved {}%{}",
                s.hud.alive,
                s.hud.rescued_percent,
                s.hud
                    .target_percent
                    .map_or_else(String::new, |t| format!(" / {t}%"))
            ),
            17,
            Ink::Subtle,
        );
        self.text(
            out,
            16,
            1020,
            &format!(
                "Time {}:{:02}",
                s.hud.seconds_remaining / 60,
                s.hud.seconds_remaining % 60
            ),
            24,
            Ink::Main,
        );
        self.text(
            out,
            16,
            1052,
            &format!("Released {} / {}", s.hud.released, s.hud.population),
            15,
            Ink::Subtle,
        );
        let selected = skill_name(s.hud.selected).0;
        self.text(out, 212, 1022, selected, 20, Ink::Accent);
        self.text(
            out,
            212,
            1052,
            if panel::remaining(&run.session, s.hud.selected) == 0 {
                "No skills left - choose another"
            } else {
                "Select skill, click a lemming"
            },
            12,
            Ink::Subtle,
        );
        for region in control_regions() {
            let c = region.control;
            if c == Control::Minimap {
                continue;
            }
            let x = region.rect.x as i32;
            let w = region.rect.width as i32;
            let active = matches!(c, Control::Skill(skill) if skill == s.hud.selected && panel::remaining(&run.session, skill) > 0)
                || c == Control::Pause && s.hud.paused
                || c == Control::Nuke && s.hud.nuked;
            ui::card(out, self.skin, u32::from(active), [x + 3, 965, w - 6, 110]);
            let (name, key, value, available) = match c {
                Control::Slower => (
                    "Rate -",
                    "Down",
                    s.hud.release_rate.to_string(),
                    s.hud.release_rate > s.hud.minimum_release_rate,
                ),
                Control::Faster => (
                    "Rate +",
                    "Up",
                    s.hud.release_rate.to_string(),
                    s.hud.release_rate < 99,
                ),
                Control::Skill(skill) => {
                    let (name, key) = skill_name(skill);
                    let count =
                        s.hud.skills[panel::SKILLS.iter().position(|&v| v == skill).unwrap()];
                    (
                        name,
                        key,
                        if count == 0 {
                            "EMPTY".into()
                        } else {
                            count.to_string()
                        },
                        count > 0,
                    )
                }
                Control::Pause => (
                    "Pause",
                    "Space",
                    if s.hud.paused { "Paused" } else { "Pause" }.into(),
                    true,
                ),
                Control::Nuke => (
                    "Nuke",
                    "N",
                    if s.hud.nuked { "Active" } else { "2 clicks" }.into(),
                    !s.hud.nuked,
                ),
                Control::Restart => (
                    "Retry",
                    if s.hud.result.is_some() { "R" } else { "" },
                    "Restart".into(),
                    true,
                ),
                Control::Minimap => unreachable!(),
            };
            let ink = if available { Ink::Main } else { Ink::Subtle };
            self.text(
                out,
                x + w - 9 - font::width(key, 11),
                968,
                key,
                11,
                Ink::Subtle,
            );
            if let Some(f) = self.hd_frame(AssetKey::Icon(c)) {
                out.push(Draw::Blit {
                    texture: f.atlas as usize,
                    source: f.rect,
                    dest: [x + (w - 52) / 2, 978, 52, 52],
                });
            } else {
                self.centered(out, [x, w, 987], name, 16, ink);
            }
            self.centered(
                out,
                [x, w, 1032],
                name,
                14,
                if active { Ink::Accent } else { ink },
            );
            self.centered(
                out,
                [x, w, 1050],
                &value,
                if matches!(c, Control::Skill(_) | Control::Slower | Control::Faster) {
                    22
                } else {
                    14
                },
                ink,
            );
        }
        ui::card(out, self.skin, 0, [1660, 972, 256, 96]);
        self.centered(out, [1664, 248, 960], "Map", 12, Ink::Subtle);
        out.push(Draw::Blit {
            texture: self.mini,
            source: [0, 0, 248, 88],
            dest: [1664, 976, 248, 88],
        });
        let mw = (320 * 248 / self.width as i32).clamp(4, 248);
        let marker = (1664 + s.camera * 248 / self.width as i32).clamp(1664, 1664 + 248 - mw);
        for rect in [
            [marker, 976, mw, 2],
            [marker, 1062, mw, 2],
            [marker, 976, 2, 88],
            [marker + mw - 2, 976, 2, 88],
        ] {
            Self::fill(out, rect, [227, 242, 182, 255]);
        }
        self.centered(
            out,
            [1664, 248, 1067],
            "Drag to look around",
            11,
            Ink::Subtle,
        );
        if let Some(result) = s.hud.result {
            Self::fill(out, [0, 0, 1920, 960], [5, 12, 16, 150]);
            ui::card(out, self.skin, 2, [340, 210, 1240, 550]);
            let color = if result.success {
                [159, 211, 111, 255]
            } else {
                [234, 168, 122, 255]
            };
            Self::fill(out, [380, 250, 5, 440], color);
            self.text(
                out,
                420,
                250,
                if result.success {
                    "Level complete!"
                } else {
                    "Try again"
                },
                48,
                Ink::Main,
            );
            self.text(
                out,
                420,
                320,
                &font::fit(s.title, 24, 1080),
                24,
                Ink::Subtle,
            );
            self.text(
                out,
                420,
                402,
                &format!(
                    "Saved {}%   /   Target {}%",
                    result.rescued_percent,
                    s.hud.target_percent.unwrap_or(0)
                ),
                32,
                Ink::Main,
            );
            self.text(
                out,
                420,
                360,
                match result.reason {
                    lemmings_core::EndReason::TimeExpired => "Time is up",
                    lemmings_core::EndReason::PopulationExhausted => "All lemmings accounted for",
                },
                18,
                Ink::Subtle,
            );
            self.text(
                out,
                420,
                450,
                &format!(
                    "Rescued {} / {}    Time left {}:{:02}",
                    result.rescued,
                    result.lemming_count,
                    s.hud.seconds_remaining / 60,
                    s.hud.seconds_remaining % 60
                ),
                20,
                Ink::Subtle,
            );
            let action = if s.hud.result_error {
                "Could not load the level. Press R to try again."
            } else if s.hud.replaying {
                "Replay complete"
            } else if result.success && s.hud.can_continue {
                "Enter or click to continue to the next level"
            } else if result.success {
                "All levels complete! Press R to play this level again"
            } else {
                "Enter or click to retry this level"
            };
            self.text(out, 420, 500, action, 24, Ink::Accent);
            if !s.hud.replaying {
                self.text(out, 420, 570, "R  Restart this level", 20, Ink::Subtle);
            }
            self.text(out, 420, 610, "Esc  Exit", 20, Ink::Subtle);
        } else if s.hud.paused {
            ui::card(out, self.skin, 2, [24, 24, 350, 98]);
            self.text(out, 46, 36, "Paused", 32, Ink::Main);
            self.text(out, 46, 81, "Space or Pause to resume", 17, Ink::Subtle);
        }
    }
}

pub(super) fn skill_name(skill: SelectedSkill) -> (&'static str, &'static str) {
    use SelectedSkill::*;
    match skill {
        Climber => ("Climber", "C"),
        Floater => ("Floater", "F"),
        Bomber => ("Bomber", "E"),
        Blocker => ("Blocker", "K"),
        Builder => ("Builder", "U"),
        Basher => ("Basher", "B"),
        Miner => ("Miner", "M"),
        Digger => ("Digger", "D"),
    }
}
