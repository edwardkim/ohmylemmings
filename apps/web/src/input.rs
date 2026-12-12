//! Browser events translated to the shared host-neutral gameplay input controller.
use lemmings_game::{
    LevelRun,
    input::{self, HostAction, HostKey, PointerKind},
    render::SelectedSkill,
};

pub fn release(run: &mut LevelRun) {
    input::release(&mut run.view);
}

fn action_name(action: HostAction) -> String {
    match action {
        HostAction::None => "none",
        HostAction::Continue => "continue",
        HostAction::Restart => "restart",
        HostAction::Exit => "exit",
    }
    .into()
}

pub fn key(run: &mut LevelRun, code: &str, repeat: bool) -> Result<String, String> {
    let mapped = match code {
        "KeyB" => Some(HostKey::Skill(SelectedSkill::Basher)),
        "KeyD" => Some(HostKey::Skill(SelectedSkill::Digger)),
        "KeyM" => Some(HostKey::Skill(SelectedSkill::Miner)),
        "KeyU" => Some(HostKey::Skill(SelectedSkill::Builder)),
        "KeyF" => Some(HostKey::Skill(SelectedSkill::Floater)),
        "KeyC" => Some(HostKey::Skill(SelectedSkill::Climber)),
        "KeyE" => Some(HostKey::Skill(SelectedSkill::Bomber)),
        "KeyK" => Some(HostKey::Skill(SelectedSkill::Blocker)),
        "ArrowLeft" => Some(HostKey::Left),
        "ArrowRight" => Some(HostKey::Right),
        "Home" => Some(HostKey::Home),
        "End" => Some(HostKey::End),
        "ArrowUp" => Some(HostKey::Up),
        "ArrowDown" => Some(HostKey::Down),
        "Space" => Some(HostKey::Space),
        "KeyN" => Some(HostKey::Nuke),
        "KeyR" => Some(HostKey::Restart),
        "Enter" => Some(HostKey::Enter),
        "Escape" => Some(HostKey::Escape),
        _ => None,
    };
    let Some(host_key) = mapped else {
        if run.session.result().is_some() {
            release(run);
        } else {
            lemmings_game::pointer::refresh(&run.session, &mut run.view);
        }
        return Ok("none".into());
    };
    let action = input::handle_key(
        &mut run.session,
        &mut run.view,
        run.assets.width,
        false,
        host_key,
        repeat,
    )
    .map_err(|e| e.to_string())?;
    Ok(action_name(action))
}

fn integer(value: f64, low: f64, high: f64) -> bool {
    value.is_finite() && value.fract() == 0.0 && (low..=high).contains(&value)
}

// All numeric values are checked before any cast or input/view mutation.
#[allow(clippy::too_many_arguments)]
pub fn event(
    run: &mut LevelRun,
    kind: &str,
    x: f64,
    y: f64,
    button: f64,
    buttons: f64,
    clicks: f64,
) -> Result<String, String> {
    let kind = match kind {
        "down" => PointerKind::Down,
        "up" => PointerKind::Up,
        "move" => PointerKind::Move,
        _ => return Err("invalid pointer event".into()),
    };
    if !integer(x, i32::MIN as f64, i32::MAX as f64)
        || !integer(y, i32::MIN as f64, i32::MAX as f64)
        || !integer(button, 0.0, 2.0)
        || !integer(buttons, 0.0, 31.0)
        || !integer(clicks, 0.0, 255.0)
    {
        return Err("invalid pointer event".into());
    }
    let action = input::handle_pointer(
        &mut run.session,
        &mut run.view,
        run.assets.width,
        false,
        kind,
        x as i32,
        y as i32,
        button as u8,
        buttons as u8,
        clicks as u8,
    )
    .map_err(|e| e.to_string())?;
    Ok(action_name(action))
}

/// HD coordinates may be fractional CSS-design pixels; all other event fields
/// share the legacy bounds. Validate the complete event before touching the view.
#[allow(clippy::too_many_arguments)]
pub fn hd_event(
    run: &mut LevelRun,
    kind: &str,
    x: f64,
    y: f64,
    button: f64,
    buttons: f64,
    clicks: f64,
) -> Result<String, String> {
    if !matches!(kind, "down" | "up" | "move")
        || !x.is_finite()
        || !y.is_finite()
        || !integer(button, 0., 2.)
        || !integer(buttons, 0., 31.)
        || !integer(clicks, 0., 255.)
    {
        return Err("invalid HD pointer event".into());
    }
    let Some((x, y)) =
        lemmings_game::hd::input::route(run, kind, x, y, button as u8, buttons as u8)
    else {
        return Ok("restart-level".into());
    };
    event(run, kind, x.into(), y.into(), button, buttons, clicks)
}
