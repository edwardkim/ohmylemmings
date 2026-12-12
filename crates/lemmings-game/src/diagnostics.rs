//! Host-neutral version-1 snapshots and immutable asset metadata. No I/O.
use crate::{Assets, session::Session};
use std::fmt::Write as _;

/// RFC 8259 JSON string literal escaping (unlike Rust `{:?}`, never emits
/// `\u{...}` with braces or `\0`).
pub fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                write!(out, "\\u{:04x}", c as u32).expect("String formatting");
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn state(s: &Session) -> String {
    let actors = json_string(&format!(
        "{:?}",
        s.actors.iter().map(|a| a.state()).collect::<Vec<_>>()
    ));
    let inputs = json_string(&format!("{:?}", s.inputs));
    let n = s.scheduler.nuke_state();
    let nuke = format!(
        "{{\"is_nuked\":{},\"assigning\":{},\"next_index\":{},\"max_lemmings\":{}}}",
        n.is_nuked, n.assigning, n.next_index, n.max_lemmings
    );
    format!(
        "{{\"version\":1,\"nuke\":{nuke},\"session\":{},\"digger\":{},\"builder\":{},\"blocker\":{},\"bomber\":{},\"climber\":{},\"floater\":{},\"exit\":{},\"hazards\":{},\"completion\":{},\"remaining_bashers\":{},\"remaining_miners\":{},\"actor_details\":{actors},\"inputs\":{inputs}}}",
        s.snapshot(),
        s.digger_snapshot(),
        s.builder_snapshot(),
        s.blocker_snapshot(),
        s.bomber_snapshot(),
        s.climber_snapshot(),
        s.floater_snapshot(),
        s.exit_snapshot(),
        s.hazards_snapshot(),
        s.completion_snapshot(),
        s.remaining_bashers,
        s.remaining_miners,
    )
}

pub fn asset_info(a: &Assets) -> String {
    let entrances: Vec<_> = a.entrances.iter().map(|p| [p.x, p.y]).collect();
    let required = a
        .required
        .map_or_else(|| "null".to_owned(), |n| n.to_string());
    let skills = [
        a.climbers, a.floaters, a.bombers, a.blockers, a.builders, a.bashers, a.miners, a.diggers,
    ];
    format!(
        "{{\"width\":{},\"height\":{},\"minutes\":{},\"total\":{},\"rate\":{},\"required\":{required},\"skills\":{skills:?},\"entrances\":{entrances:?},\"screen_x\":{},\"palette\":{:?},\"music_special\":{},\"title\":{}}}",
        a.width,
        a.height,
        a.config.time_limit_minutes,
        a.config.total_lemmings,
        a.config.initial_release_rate,
        a.screen_x,
        a.palette,
        a.music_special,
        json_string(&a.title),
    )
}

pub fn materials(a: &Assets) -> Vec<u8> {
    a.steel
        .iter()
        .zip(&a.one_way_left)
        .zip(&a.one_way_right)
        .map(|((&s, &l), &r)| {
            if s != 0 {
                lemmings_core::OBJECT_STEEL
            } else if l != 0 {
                lemmings_core::OBJECT_ONE_WAY_LEFT
            } else if r != 0 {
                lemmings_core::OBJECT_ONE_WAY_RIGHT
            } else {
                0
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_string_escapes_control_and_special_characters_per_rfc8259() {
        assert_eq!(json_string("IT'S HERO TIME!"), "\"IT'S HERO TIME!\"");
        assert_eq!(
            json_string("a\"b\\c\n\r\t\x00\x1f가"),
            "\"a\\\"b\\\\c\\n\\r\\t\\u0000\\u001f가\""
        );
    }
}
