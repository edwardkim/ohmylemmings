//! Host-neutral gameplay input controller shared by Desktop (SDL) and Web (WASM).
use crate::{
    panel, pointer,
    render::{SelectedSkill, View},
    session::Session,
};
use lemmings_core::{InputCommand, StartupCommand};
use std::error::Error;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostKey {
    Skill(SelectedSkill),
    Left,
    Right,
    Home,
    End,
    Up,
    Down,
    Space,
    Nuke,
    Restart,
    Enter,
    Escape,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerKind {
    Down,
    Up,
    Move,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostAction {
    None,
    Continue,
    Restart,
    Exit,
}

/// Reset transient presentation input state (focus loss, result screen, level switch).
pub fn release(view: &mut View) {
    view.panel.release();
    view.panel.pointer = None;
    view.right_mouse = false;
    view.selection = Default::default();
}

/// Handle a logical gameplay key event. Only live, non-replay gameplay commands
/// enter `session`'s deterministic input log.
pub fn handle_key(
    session: &mut Session,
    view: &mut View,
    width: usize,
    replaying: bool,
    key: HostKey,
    repeat: bool,
) -> Result<HostAction, Box<dyn Error>> {
    match key {
        HostKey::Left => view.scroll(-16, width),
        HostKey::Right => view.scroll(16, width),
        HostKey::Home => view.scroll(i32::MIN, width),
        HostKey::End => view.scroll(i32::MAX, width),
        _ => {}
    }
    if key == HostKey::Escape {
        release(view);
        return Ok(HostAction::Exit);
    }
    if session.result().is_some() {
        release(view);
        return Ok(match (key, repeat) {
            (HostKey::Restart, false) => HostAction::Restart,
            (HostKey::Enter, false) => HostAction::Continue,
            _ => HostAction::None,
        });
    }
    match key {
        HostKey::Skill(skill) => panel::select_skill(session, view, skill, !repeat && !replaying),
        HostKey::Space if !repeat && !replaying => {
            session.queue(if session.desired_paused() {
                InputCommand::Resume
            } else {
                InputCommand::Pause
            })?;
        }
        HostKey::Nuke
            if !repeat
                && !replaying
                && !session.desired_paused()
                && !session.scheduler.nuke_state().is_nuked =>
        {
            session.queue(InputCommand::Custom(StartupCommand::Nuke))?;
        }
        HostKey::Up | HostKey::Down if !replaying => {
            let old = session.desired_rate();
            let initial = session.scheduler.config().initial_release_rate;
            let rate = if key == HostKey::Up {
                old.saturating_add(1).min(99)
            } else {
                old.saturating_sub(1).max(initial)
            };
            session.queue(InputCommand::Custom(StartupCommand::SetReleaseRate(rate)))?;
        }
        _ => {}
    }
    pointer::refresh(session, view);
    Ok(HostAction::None)
}

/// Handle a logical 320×200 pointer event (`button`: 0 = left, 2 = right;
/// `buttons`: bit 0 = left held, bit 1 = right held).
#[allow(clippy::too_many_arguments)]
pub fn handle_pointer(
    session: &mut Session,
    view: &mut View,
    width: usize,
    replaying: bool,
    kind: PointerKind,
    x: i32,
    y: i32,
    button: u8,
    buttons: u8,
    clicks: u8,
) -> Result<HostAction, Box<dyn Error>> {
    if session.result().is_some() {
        release(view);
        return Ok(
            if kind == PointerKind::Down && (0..320).contains(&x) && (0..200).contains(&y) {
                match button {
                    0 => HostAction::Continue,
                    2 => HostAction::Exit,
                    _ => HostAction::None,
                }
            } else {
                HostAction::None
            },
        );
    }
    match (kind, button) {
        (PointerKind::Down, 2) | (PointerKind::Up, 2) => {
            view.panel.pointer = Some((x, y));
            view.right_mouse = kind == PointerKind::Down;
        }
        (PointerKind::Up, 0) => view.panel.release(),
        (PointerKind::Move, _) => {
            view.panel.pointer = Some((x, y));
            view.right_mouse = buttons & 2 != 0;
            if buttons & 1 == 0 {
                view.panel.release();
            }
            if view.panel.dragging_map
                && let Some(camera) = panel::minimap_camera(x, y, width)
            {
                view.camera = camera;
            }
        }
        (PointerKind::Down, 0) if (0..320).contains(&x) && (160..200).contains(&y) => {
            view.panel.release();
            view.panel.pointer = Some((x, y));
            if let Some(camera) = panel::minimap_camera(x, y, width) {
                view.camera = camera;
                view.panel.dragging_map = true;
            } else if !replaying && let Some(hit) = panel::hit(x, y) {
                use panel::Button;
                match hit {
                    Button::Skill(skill) => panel::select_skill(session, view, skill, true),
                    Button::Slower | Button::Faster => {
                        view.panel.held_rate = Some(if hit == Button::Faster { 1 } else { -1 });
                        panel::advance_input(session, view, false)?;
                    }
                    Button::Pause => {
                        session.queue(if session.desired_paused() {
                            InputCommand::Resume
                        } else {
                            InputCommand::Pause
                        })?;
                    }
                    Button::Nuke
                        if clicks >= 2
                            && !session.desired_paused()
                            && !session.scheduler.nuke_state().is_nuked =>
                    {
                        session.queue(InputCommand::Custom(StartupCommand::Nuke))?;
                    }
                    _ => {}
                }
            }
        }
        (PointerKind::Down, 0) if !replaying && (0..320).contains(&x) && (0..160).contains(&y) => {
            view.panel.pointer = Some((x, y));
            pointer::refresh(session, view);
            if let Some(request) = view
                .selection
                .assignment(pointer::skill(view.selected_skill))
            {
                let command = if !request.right_click
                    && request.secondary.is_none_or(|id| id == request.primary)
                {
                    pointer::command(request.skill, request.primary)
                } else {
                    StartupCommand::AssignPointer(request)
                };
                session.queue(InputCommand::Custom(command))?;
            }
        }
        _ => {}
    }
    pointer::refresh(session, view);
    Ok(HostAction::None)
}
