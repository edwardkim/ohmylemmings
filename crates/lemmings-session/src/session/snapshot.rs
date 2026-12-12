//! Diagnostic JSON snapshot serializers for `Session`.
use super::Session;
use lemmings_core::*;
use std::fmt::Write as _;

fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, &v| {
        (h ^ u64::from(v)).wrapping_mul(0x100000001b3)
    })
}

impl Session {
    pub fn completion_snapshot(&self) -> String {
        let Some(rules) = self.completion else {
            return "null".into();
        };
        let denominator = self.scheduler.nuke_state().max_lemmings;
        let saved = self.saved();
        let done = percentage(saved as u32, denominator);
        let phase = self
            .result
            .map_or("Playing", |r| if r.success { "Won" } else { "Lost" });
        let reason = self
            .result
            .map_or_else(|| "null".into(), |r| format!("\"{:?}\"", r.reason));
        format!(
            "{{\"phase\":\"{phase}\",\"reason\":{reason},\"original_total\":{},\"lemming_count\":{denominator},\"required\":{},\"rescued\":{saved},\"target_percent\":{},\"rescued_percent\":{done}}}",
            rules.total(),
            rules.required(),
            rules.target_percent()
        )
    }

    pub fn digger_snapshot(&self) -> String {
        let hash = fnv1a64(self.terrain.as_bytes());
        let mut out = format!(
            "{{\"remaining\":{},\"new_diggers\":[",
            self.remaining_diggers
        );
        let mut first = true;
        for a in &self.actors {
            if a.state().new_digger {
                if !first {
                    out.push(',');
                }
                first = false;
                write!(out, "{}", a.state().id).expect("String formatting");
            }
        }
        write!(out, "],\"terrain_fnv1a64\":\"{hash:016x}\"}}").expect("String formatting");
        out
    }

    pub fn hazards_snapshot(&self) -> String {
        let mut out = String::from("{\"traps\":[");
        let mut first = true;
        for (i, t) in self.traps.iter().enumerate() {
            if let Some(t) = t {
                if !first {
                    out.push(',');
                }
                first = false;
                write!(out, "[{i},{},{}]", t.frame(), t.triggered()).expect("String formatting");
            }
        }
        let count = |reason| {
            self.actors
                .iter()
                .filter(|a| a.state().removed == Some(reason))
                .count()
        };
        write!(
            out,
            "],\"drowned\":{},\"vaporized\":{},\"trapped\":{}}}",
            count(RemovalReason::Drowned),
            count(RemovalReason::Vaporized),
            count(RemovalReason::Trapped)
        )
        .expect("String formatting");
        out
    }

    pub fn exit_snapshot(&self) -> String {
        let mut out = format!("{{\"saved\":{},\"exiting\":[", self.saved());
        let mut first = true;
        for a in &self.actors {
            let s = a.state();
            if s.action == MotionAction::Exiting && s.removed.is_none() {
                if !first {
                    out.push(',');
                }
                first = false;
                write!(out, "{}", s.id).expect("String formatting");
            }
        }
        out.push_str("]}");
        out
    }

    pub fn blocker_snapshot(&self) -> String {
        let mut out = format!("{{\"remaining\":{},\"fields\":[", self.remaining_blockers);
        let mut first = true;
        for a in &self.actors {
            if let Some(saved) = a.state().blocker_saved {
                if !first {
                    out.push(',');
                }
                first = false;
                write!(out, "[{}, {:?}]", a.state().id, saved).expect("String formatting");
            }
        }
        out.push_str("],\"objects\":[");
        for (i, a) in self.actors.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let s = a.state();
            write!(out, "[{},{},{}]", s.id, s.object_below, s.object_in_front)
                .expect("String formatting");
        }
        let hash = fnv1a64(self.object_map_data());
        write!(out, "],\"object_map_fnv1a64\":\"{hash:016x}\"}}").expect("String formatting");
        out
    }

    pub fn floater_snapshot(&self) -> String {
        let mut out = format!("{{\"remaining\":{},\"actors\":[", self.remaining_floaters);
        for (i, a) in self.actors.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let s = a.state();
            write!(out, "[{},{},{}]", s.id, s.is_floater, s.float_index)
                .expect("String formatting");
        }
        out.push_str("]}");
        out
    }

    pub fn climber_snapshot(&self) -> String {
        let mut out = format!("{{\"remaining\":{},\"actors\":[", self.remaining_climbers);
        for (i, a) in self.actors.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let s = a.state();
            write!(out, "[{},{},{}]", s.id, s.is_climber, s.walking_once)
                .expect("String formatting");
        }
        out.push_str("]}");
        out
    }

    pub fn bomber_snapshot(&self) -> String {
        let mut out = format!("{{\"remaining\":{},\"actors\":[", self.remaining_bombers);
        for (i, a) in self.actors.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let s = a.state();
            write!(
                out,
                "[{},{},{},{}]",
                s.id, s.explosion_timer, s.particle_timer, s.particle_frame
            )
            .expect("String formatting");
        }
        out.push_str("]}");
        out
    }

    pub fn builder_snapshot(&self) -> String {
        let mut out = format!("{{\"remaining\":{},\"bricks\":[", self.remaining_builders);
        let mut first = true;
        for a in &self.actors {
            let s = a.state();
            if s.action == MotionAction::Building {
                if !first {
                    out.push(',');
                }
                first = false;
                write!(out, "[{},{}]", s.id, s.bricks_left).expect("String formatting");
            }
        }
        out.push_str("]}");
        out
    }

    pub fn snapshot(&self) -> String {
        let s = self.scheduler.state();
        let step = self.scheduler.step_state();
        let removed = self
            .actors
            .iter()
            .filter(|a| a.state().removed.is_some())
            .count();
        let mut out = format!(
            "{{\"control_step\":{},\"iteration\":{},\"paused\":{},\"seconds_remaining\":{},\"clock_frame\":{},\"glitch_pause_iterations\":{},\"release_rate\":{},\"spawn_countdown\":{},\"entrances_open\":{},\"released\":{},\"alive\":{},\"removed\":{},\"actors\":[",
            step.control_step,
            step.iteration,
            step.paused,
            s.seconds_remaining,
            s.clock_frame,
            s.glitch_pause_iterations,
            s.release_rate,
            s.spawn_countdown,
            s.entrances_open,
            s.released,
            self.actors.len() - removed,
            removed
        );
        for (i, actor) in self.actors.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let a = actor.state();
            let removal = a
                .removed
                .map_or_else(|| "null".to_owned(), |r| format!("\"{r:?}\""));
            write!(
                out,
                "{{\"id\":{},\"born_iteration\":{},\"x\":{},\"y\":{},\"direction\":{},\"action\":\"{:?}\",\"frame\":{},\"end_of_animation\":{},\"fallen\":{},\"removed\":{removal}}}",
                a.id,
                a.born_iteration,
                a.x,
                a.y,
                a.direction.delta(),
                a.action,
                a.frame,
                a.end_of_animation,
                a.fallen
            )
            .expect("String formatting");
        }
        out.push_str("],\"events\":[");
        for (i, event) in self.events.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write!(out, "\"{event}\"").expect("String formatting");
        }
        out.push_str("]}");
        out
    }
}
