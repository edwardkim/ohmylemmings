#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app_icon;
mod assets;
mod audio;
mod capture;
mod cli;
mod frame_clock;
mod frame_feedback;
mod hd;
mod input;
mod lifecycle;
mod local_music;
mod music_dialog;
mod pacing;
mod panel;
mod performance;
mod pointer;
mod render;
mod replay_capture;
mod session;
mod video_renderer;
use capture::{
    Capture, basher_capture, bomber_capture, climber_capture, exit_capture, floater_capture,
    hazard_capture, initialize_capture, run_summary,
};
use cli::{Options, USAGE, load_assets};
use lemmings_core::{LevelId, StartupCommand};
use lifecycle::{LevelRun, ResultAction};
use pacing::Pacing;
use render::{HEIGHT, WIDTH};
use sdl2::{
    event::Event,
    keyboard::{Keycode, Mod},
    pixels::PixelFormatEnum,
};
use session::Session;
use std::{
    error::Error,
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};

fn key_event(keycode: Keycode) -> Event {
    Event::KeyDown {
        timestamp: 0,
        window_id: 0,
        keycode: Some(keycode),
        scancode: None,
        keymod: Mod::NOMOD,
        repeat: false,
    }
}

fn apply_replay_boundary(
    session: &mut Session,
    replay: &mut std::iter::Peekable<std::vec::IntoIter<lemmings_core::TimedInput<StartupCommand>>>,
) {
    if session.result().is_some() {
        return;
    }
    let step = session.scheduler.step_state().control_step;
    while replay
        .peek()
        .is_some_and(|input| input.control_step == step)
    {
        session.inputs.push(replay.next().unwrap());
    }
}
fn run(mut options: Options) -> Result<(), Box<dyn Error>> {
    let level = LevelId::new(options.difficulty, options.level)?;
    let (assets, next) = load_assets(&options, level)?;
    let replay = if let Some(path) = &options.replay {
        input::parse_replay(&fs::read_to_string(path)?, options.steps)?
    } else {
        Vec::new()
    };
    let mut replay = replay.into_iter().peekable();
    let elapsed = options
        .elapsed_replay
        .as_ref()
        .map(|p| replay_capture::elapsed(&fs::read_to_string(p)?))
        .transpose()?;
    let mut elapsed_chunks = elapsed.map(|v| v.into_iter());
    let pacing = options.pacing.unwrap_or(if options.synthetic {
        Pacing::Reference
    } else {
        Pacing::Dos
    });
    let mut game = LevelRun::new_for_level(assets, level, next, pacing)?;
    game.view.replaying = options.replay.is_some();
    let mut capture = options
        .capture
        .as_ref()
        .map(|p| Capture::new(p, options.synthetic, options.capture_stream))
        .transpose()?;
    if let Some(c) = &mut capture {
        initialize_capture(c, &game.assets, &game.session, level)?;
        c.pointer(&game.session, &game.view)?;
    }
    let sdl = sdl2::init()?;
    let video = sdl.video()?;
    let mut audio = audio::AudioService::new(&sdl, &options);
    let mut audio_visible = true;
    sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "0");
    let mut window = video
        .window(
            &format!("Oh My Lemmings - {}", game.assets.title),
            WIDTH as u32 * 3,
            HEIGHT as u32 * 3,
        )
        .position_centered()
        .resizable()
        .build()?;
    app_icon::apply(&mut window)?;
    let mut canvas = video_renderer::create(window, video.current_video_driver())?;
    if options.fullscreen {
        canvas
            .window_mut()
            .set_fullscreen(sdl2::video::FullscreenType::Desktop)?;
    }
    canvas.set_logical_size(WIDTH as u32, HEIGHT as u32)?;
    canvas.set_integer_scale(true)?;
    let creator = canvas.texture_creator();
    let mut texture =
        creator.create_texture_streaming(PixelFormatEnum::RGB24, WIDTH as u32, HEIGHT as u32)?;
    let mut feedback = frame_feedback::Hud::default();
    let feedback_allowed = !options.fast && options.performance.is_none() && capture.is_none();
    let mut feedback_texture =
        creator.create_texture_streaming(PixelFormatEnum::RGBA32, 160, 28)?;
    feedback_texture.set_blend_mode(sdl2::render::BlendMode::Blend);
    let hd_path = options.hd_pack.clone().unwrap_or_else(|| {
        let bundled = assets::presentation_root(&std::env::current_exe().unwrap_or_default());
        if bundled.join("HD-PRESENTATION").exists() {
            return bundled.join("hd-assets");
        }
        let directory = PathBuf::from("assets/local/hd-runtime/atlas");
        if directory.join("catalog.hdi").is_file() {
            directory
        } else {
            "assets/local/hd-runtime/assets.hdp".into()
        }
    });
    let mut hd_host = if options.hd || options.hd_pack.is_some() {
        Some(hd::Host::new(
            &creator,
            &hd::read_pack(&hd_path, &game.assets)?,
        )?)
    } else {
        None
    };
    let mut hd_active = options.hd;
    eprintln!(
        "LEMMINGS_PRESENTATION mode={} assets={}",
        if hd_active { "hd" } else { "original" },
        hd_path.display()
    );
    if hd_active {
        eprintln!(
            "LEMMINGS_HD {}",
            hd_host.as_ref().ok_or("missing HD host")?.renderer.info()
        );
        canvas.set_integer_scale(false)?;
        canvas.set_logical_size(1920, 1080)?;
    }
    let default_cursor = sdl2::mouse::Cursor::from_system(sdl2::mouse::SystemCursor::Arrow).ok();
    let play_cursor = sdl2::mouse::Cursor::from_system(sdl2::mouse::SystemCursor::Crosshair).ok();
    let selected_cursor = sdl2::mouse::Cursor::from_system(sdl2::mouse::SystemCursor::Hand).ok();
    let events = sdl.event()?;
    let mut pump = sdl.event_pump()?;
    let mut upload_samples = Vec::new();
    if options.performance.is_some() {
        let frame = game.view.frame(&game.assets, &game.session)?;
        for _ in 0..33 {
            let now = Instant::now();
            for _ in 0..32 {
                texture.update(None, &frame, WIDTH * 3)?;
                canvas.clear();
                canvas.copy(&texture, None, None)?;
            }
            upload_samples.push(now.elapsed().as_nanos());
        }
    }
    let mut performance = options
        .performance
        .as_ref()
        .map(|p| performance::Recorder::new(p, options.performance_seconds, pacing))
        .transpose()?;
    if let Some(p) = &mut performance {
        p.upload_samples = upload_samples;
    }
    let mut previous = Instant::now();
    let mut frame_clock = frame_clock::FrameClock::new(previous, options.render_every);
    let mut rendered = 0u64;
    let mut observed_events = 0u64;
    let mut initial = true;
    let mut presentation_dirty = false;
    let mut last_captured = None;
    let mut demo_at = None;
    let mut pending_due = 0u64;
    let mut attempt = 0u32;
    let mut result_rendered = false;
    let mut last_title = String::new();
    let mut last_cursor = 0u8;
    let mut transitions = options
        .capture
        .as_ref()
        .map(|p| {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(p.join("transitions.jsonl"))
        })
        .transpose()?;
    'running: loop {
        let step = game.session.scheduler.step_state().control_step;
        if options.demo_input && demo_at != Some(step) {
            let key = match step {
                16 | 34 => Some(Keycode::Space),
                54 => Some(Keycode::Up),
                55 => Some(Keycode::Right),
                56 => Some(Keycode::Left),
                100 => Some(Keycode::Escape),
                _ => None,
            };
            if let Some(key) = key {
                events.push_event(key_event(key))?;
            }
            demo_at = Some(step);
        }
        if result_rendered && let Some(action) = options.result_actions.front() {
            events.push_event(key_event(match action {
                ResultAction::Restart => Keycode::R,
                ResultAction::Continue => Keycode::Return,
            }))?;
        }
        let mut action = None;
        let mut dialog_opened = false;
        for event in pump.poll_iter() {
            observed_events += 1;
            // The modal dialog may have queued Escape/click/repeated keys.
            // Retain close/visibility events, discard stale game commands.
            if dialog_opened && !matches!(event, Event::Quit { .. } | Event::Window { .. }) {
                continue;
            }
            if let Event::Window { win_event, .. } = &event {
                use sdl2::event::WindowEvent;
                match win_event {
                    WindowEvent::Hidden | WindowEvent::Minimized => {
                        feedback.set_active(false);
                        audio_visible = false;
                        frame_clock.set_visible(false, Instant::now());
                    }
                    WindowEvent::Shown | WindowEvent::Restored => {
                        feedback.set_active(false);
                        audio_visible = true;
                        frame_clock.set_visible(true, Instant::now());
                    }
                    _ => {}
                }
            }
            if !options.fast && music_dialog::requested(&event) {
                feedback.set_active(false);
                game.view.panel.release();
                game.view.panel.pointer = None;
                game.view.right_mouse = false;
                game.view.selection = Default::default();
                audio.pause_for_dialog();
                match music_dialog::pick(canvas.window_mut(), audio.selected_music()) {
                    Ok(Some(path)) => audio.select_music(path, &sdl, &options),
                    Ok(None) => {} // Cancel preserves the current track/mode/volume.
                    Err(error) => {
                        eprintln!("MP3 chooser unavailable: {error}; drop a file or use --bgm");
                    }
                }
                previous = Instant::now();
                frame_clock.reset(previous);
                presentation_dirty = true;
                dialog_opened = true;
                continue;
            }
            if let Event::KeyDown {
                keycode: Some(key @ (Keycode::F2 | Keycode::F3)),
                keymod,
                repeat: false,
                ..
            } = &event
                && !keymod.intersects(
                    sdl2::keyboard::Mod::LCTRLMOD
                        | sdl2::keyboard::Mod::RCTRLMOD
                        | sdl2::keyboard::Mod::LALTMOD
                        | sdl2::keyboard::Mod::RALTMOD
                        | sdl2::keyboard::Mod::LGUIMOD
                        | sdl2::keyboard::Mod::RGUIMOD
                        | sdl2::keyboard::Mod::LSHIFTMOD
                        | sdl2::keyboard::Mod::RSHIFTMOD,
                )
            {
                if feedback_allowed {
                    if *key == Keycode::F3 {
                        feedback.toggle();
                    } else if feedback.enabled {
                        let level = if options.synthetic {
                            format!("practice {}", game.assets.title)
                        } else {
                            format!("{} {}", game.level.difficulty().name(), game.level.number())
                        };
                        let report = feedback.feedback(
                            &level,
                            hd_active,
                            canvas.output_size()?,
                            &format!(
                                "SDL {} / {}",
                                video.current_video_driver(),
                                canvas.info().name
                            ),
                        );
                        feedback.copied(video.clipboard().set_clipboard_text(&report).is_ok());
                    }
                    presentation_dirty = true;
                }
                continue;
            }
            if matches!(
                event,
                Event::KeyDown {
                    keycode: Some(Keycode::F8),
                    repeat: false,
                    ..
                }
            ) {
                if options.capture_stream || options.performance.is_some() {
                    continue;
                }
                if hd_host.is_none() {
                    match hd::read_pack(&hd_path, &game.assets)
                        .map_err(|e| e.to_string())
                        .and_then(|b| hd::Host::new(&creator, &b).map_err(|e| e.to_string()))
                    {
                        Ok(host) => hd_host = Some(host),
                        Err(error) => {
                            eprintln!(
                                "HD assets unavailable: {error}; prepare a pack with tools/hd_assets.py build and --hd-pack PATH"
                            );
                            continue;
                        }
                    }
                }
                hd_active = !hd_active;
                feedback.reset();
                game.view.panel.release();
                game.view.panel.pointer = None;
                game.view.right_mouse = false;
                game.view.selection = Default::default();
                canvas.set_integer_scale(!hd_active)?;
                let (w, h) = if hd_active {
                    (1920, 1080)
                } else {
                    (WIDTH as u32, HEIGHT as u32)
                };
                canvas.set_logical_size(w, h)?;
                presentation_dirty = true;
                continue;
            }
            if matches!(
                event,
                Event::KeyDown {
                    keycode: Some(Keycode::F11),
                    repeat: false,
                    ..
                }
            ) {
                let fullscreen = canvas.window().fullscreen_state();
                canvas.window_mut().set_fullscreen(
                    if fullscreen == sdl2::video::FullscreenType::Off {
                        sdl2::video::FullscreenType::Desktop
                    } else {
                        sdl2::video::FullscreenType::Off
                    },
                )?;
                feedback.reset();
                presentation_dirty = true;
                continue;
            }
            let event = if hd_active {
                match hd::event(event, &mut game) {
                    hd::Routed::Event(event) => event,
                    hd::Routed::Restart => {
                        action = Some(ResultAction::Restart);
                        continue;
                    }
                }
            } else {
                event
            };
            if audio.input(&event, &sdl, &options) {
                continue;
            }
            if game.session.result().is_some() {
                if let Some(request) = input::result_action(&event) {
                    action.get_or_insert(request);
                    continue;
                }
                if action.is_some()
                    && !matches!(
                        event,
                        Event::Quit { .. }
                            | Event::Window { .. }
                            | Event::KeyDown {
                                keycode: Some(Keycode::Escape),
                                ..
                            }
                    )
                {
                    continue;
                }
            }
            if !input::handle(
                event,
                &mut game.session,
                &mut game.view,
                game.assets.width,
                options.replay.is_some(),
            )? {
                break 'running;
            }
        }
        if let Some(action) = action {
            let scripted = !options.result_actions.is_empty();
            let replacement = if action == ResultAction::Restart && game.session.result().is_none()
            {
                game.restart(pacing, |level| load_assets(&options, level))
                    .map(Some)
            } else {
                game.prepare(action, pacing, |level| load_assets(&options, level))
            };
            match replacement {
                Ok(Some(next)) => {
                    let theme_changed = hd_host.is_some()
                        && hd_path.is_dir()
                        && lemmings_game::hd::catalog::level_scope(&game.assets)?
                            != lemmings_game::hd::catalog::level_scope(&next.assets)?;
                    let next_hd_host = if theme_changed && hd_active {
                        match hd::read_pack(&hd_path, &next.assets)
                            .and_then(|bytes| hd::Host::new(&creator, &bytes))
                        {
                            Ok(host) => Some(host),
                            Err(error) => {
                                if scripted {
                                    return Err(error);
                                }
                                eprintln!("HD theme unavailable; keeping current level: {error}");
                                continue 'running;
                            }
                        }
                    } else {
                        None
                    };
                    if let Some(c) = &mut capture {
                        c.finish(
                            &game.session,
                            &run_summary(
                                &game,
                                rendered,
                                observed_events,
                                (video.current_video_driver(), canvas.info().name),
                                (options.fast, options.synthetic, pacing),
                            ),
                        )?;
                    }
                    if let Some(log) = &mut transitions {
                        writeln!(
                            log,
                            "{{\"attempt\":{attempt},\"level\":{},\"step\":{},\"action\":\"{action:?}\",\"target\":{},\"difficulty\":{:?},\"target_difficulty\":{:?}}}",
                            game.level.number(),
                            game.session.scheduler.step_state().control_step,
                            next.level.number(),
                            game.level.difficulty().name(),
                            next.level.difficulty().name()
                        )?;
                    }
                    attempt += 1;
                    capture = options
                        .capture
                        .as_ref()
                        .map(|root| {
                            Capture::new(
                                &root.join(format!("attempt-{attempt:04}")),
                                options.synthetic,
                                options.capture_stream,
                            )
                        })
                        .transpose()?;
                    if let Some(host) = next_hd_host {
                        hd_host = Some(host);
                    } else if theme_changed {
                        // Original mode must not depend on optional HD files.
                        hd_host = None;
                    }
                    game = next;
                    if let Some(host) = &mut hd_host {
                        host.invalidate();
                    }
                    if let Some(c) = &mut capture {
                        initialize_capture(c, &game.assets, &game.session, game.level)?;
                        c.pointer(&game.session, &game.view)?;
                    }
                    replay = Vec::new().into_iter().peekable();
                    options.replay = None;
                    options.demo_input = false;
                    if scripted {
                        options.result_actions.pop_front();
                    }
                    canvas
                        .window_mut()
                        .set_title(&format!("Oh My Lemmings - {}", game.assets.title))?;
                    pending_due = 0;
                    rendered = 0;
                    observed_events = 0;
                    initial = true;
                    last_captured = None;
                    result_rendered = false;
                    demo_at = None;
                    // Inputs already queued for the old result must not assign a skill in the new game.
                    for event in pump.poll_iter() {
                        if matches!(
                            event,
                            Event::Quit { .. }
                                | Event::Window {
                                    win_event: sdl2::event::WindowEvent::Close,
                                    ..
                                }
                        ) {
                            break 'running;
                        }
                    }
                    previous = Instant::now();
                    frame_clock.reset(previous);
                    feedback.reset();
                }
                Ok(None) if scripted => {
                    return Err("requested result transition is unavailable".into());
                }
                Ok(None) => {}
                Err(error) if scripted => return Err(error),
                Err(error) => {
                    eprintln!("Cannot load level: {error}");
                    game.view.result_error = true;
                    result_rendered = false;
                }
            }
        }
        let now = Instant::now();
        let elapsed = now.duration_since(previous);
        previous = now;
        let due = if initial
            || game.session.result().is_some()
            || (!audio_visible && !options.fast && elapsed_chunks.is_none())
        {
            0
        } else if let Some(chunks) = &mut elapsed_chunks {
            game.session.due(Duration::from_micros(
                chunks
                    .next()
                    .ok_or("elapsed replay exhausted before final boundary")?,
            ))?
        } else if options.fast {
            1
        } else {
            game.session.due(elapsed)?
        };
        pending_due = pending_due
            .checked_add(due)
            .ok_or("pending tick overflow")?;
        let remaining = options.steps.map_or(u64::MAX, |end| {
            end.saturating_sub(game.session.scheduler.step_state().control_step)
        });
        let tick_budget = if !options.fast && elapsed_chunks.is_none() {
            64
        } else {
            u64::MAX
        };
        let mut advanced = false;
        for _ in 0..pending_due.min(remaining).min(tick_budget) {
            if game.session.result().is_some() {
                break;
            }
            let tick_begin = performance.as_ref().map(|_| Instant::now());
            apply_replay_boundary(&mut game.session, &mut replay);
            panel::advance_input(&mut game.session, &mut game.view, options.replay.is_some())?;
            pointer::refresh(&game.session, &mut game.view);
            game.tick()?;
            pointer::refresh(&game.session, &mut game.view);
            if let (Some(p), Some(begin)) = (&mut performance, tick_begin) {
                p.tick(
                    begin,
                    game.session.scheduler.step_state().control_step,
                    game.session
                        .actors
                        .iter()
                        .filter(|a| a.state().removed.is_none())
                        .count(),
                );
            }
            pending_due -= 1;
            advanced = true;
            if let Some(c) = &mut capture {
                c.snapshot(&game.session)?;
                c.pointer(&game.session, &game.view)?;
                if game.session.result().is_some()
                    || matches!(
                        game.session.scheduler.step_state().control_step,
                        16 | 17 | 34 | 35 | 54 | 60 | 100 | 170 | 340
                    )
                    || game
                        .session
                        .events
                        .iter()
                        .any(|event| event.starts_with("Input:"))
                    || basher_capture(&game.session)
                    || bomber_capture(&game.session)
                    || climber_capture(&game.session)
                    || floater_capture(&game.session)
                    || exit_capture(&game.session)
                    || hazard_capture(&game.session)
                {
                    break;
                }
            }
        }
        let audio_begin = performance.as_ref().map(|_| Instant::now());
        feedback.set_active(
            audio_visible
                && !game.session.scheduler.step_state().paused
                && game.session.result().is_none(),
        );
        let audio_state = performance.as_ref().and_then(|_| audio.performance_state());
        audio.service(&mut game, audio_visible);
        if let (Some(p), Some(begin)) = (&mut performance, audio_begin) {
            p.audio(audio_state, begin.elapsed().as_nanos());
        }
        let step = game.session.scheduler.step_state().control_step;
        let finished = performance.as_ref().is_some_and(|p| p.done())
            || options.steps.is_some_and(|end| {
                if game.session.result().is_some() {
                    options.result_actions.is_empty()
                } else {
                    step >= end
                }
            });
        let (cursor_kind, cursor) = if game.session.result().is_some()
            || !game
                .view
                .panel
                .pointer
                .is_some_and(|(x, y)| (0..320).contains(&x) && (0..160).contains(&y))
        {
            (1u8, &default_cursor)
        } else if game.view.selection.hits.primary.is_some() {
            (2u8, &selected_cursor)
        } else {
            (3u8, &play_cursor)
        };
        if cursor_kind != last_cursor
            && let Some(cursor) = cursor
        {
            cursor.set();
            last_cursor = cursor_kind;
        }
        let take_capture = capture.is_some()
            && last_captured != Some(step)
            && (game.view.panel.capture_pending
                || game.session.result().is_some()
                || matches!(step, 0 | 16 | 17 | 34 | 35 | 54 | 60 | 100 | 170 | 340)
                || basher_capture(&game.session)
                || bomber_capture(&game.session)
                || climber_capture(&game.session)
                || floater_capture(&game.session)
                || exit_capture(&game.session)
                || hazard_capture(&game.session)
                || game.session.actors.iter().any(|a| {
                    a.state().action == lemmings_core::MotionAction::Building
                        && matches!(a.state().frame, 0 | 9)
                })
                || finished
                || game.session.actors.iter().any(|a| {
                    a.state().action == lemmings_core::MotionAction::Digging
                        && matches!(a.state().frame, 0 | 8)
                })
                || game
                    .session
                    .events
                    .iter()
                    .any(|event| event.starts_with("Input:")));
        let render = initial
            || presentation_dirty
            || (game.session.result().is_some() && !result_rendered)
            || take_capture
            || finished
            || if options.fast {
                advanced && step % options.render_every == 0
            } else {
                frame_clock.due(Instant::now())
            };
        if render {
            if !options.fast {
                let title = format!(
                    "Oh My Lemmings - {} · F3 FPS · {}",
                    game.assets.title,
                    audio.label()
                );
                if last_title != title {
                    canvas.window_mut().set_title(&title)?;
                    last_title = title;
                }
            }
            let budget = if options.fast {
                None
            } else {
                frame_clock.begin(Instant::now())
            };
            let frame_begin = performance.as_ref().map(|_| Instant::now());
            let need_classic = !hd_active || take_capture || options.capture_stream;
            let frame = if need_classic {
                Some(game.view.frame(&game.assets, &game.session)?)
            } else {
                None
            };
            let cpu_ns = frame_begin.map_or(0, |t| t.elapsed().as_nanos());
            let upload_begin = performance.as_ref().map(|_| Instant::now());
            if !hd_active && let Some(frame) = &frame {
                texture.update(None, frame, WIDTH * 3)?;
            }
            canvas.set_draw_color(sdl2::pixels::Color::RGB(0, 0, 0));
            canvas.clear();
            if hd_active {
                hd_host
                    .as_mut()
                    .ok_or("missing HD host")?
                    .draw(&mut canvas, &game)?;
            } else {
                canvas.copy(&texture, None, None)?;
            }
            if take_capture || options.capture_stream {
                // Read the full output, including the letterbox after a WM
                // resize. SDL's implicit read rectangle follows the viewport.
                let size = canvas.output_size()?;
                canvas.set_logical_size(0, 0)?;
                let pixels = canvas.read_pixels(None, PixelFormatEnum::RGB24);
                let (w, h) = if hd_active {
                    (1920, 1080)
                } else {
                    (WIDTH as u32, HEIGHT as u32)
                };
                canvas.set_logical_size(w, h)?;
                capture.as_mut().unwrap().frame(
                    step,
                    frame.as_deref().expect("classic frame for capture"),
                    &pixels?,
                    size,
                )?;
                last_captured = Some(step);
                game.view.panel.capture_pending = false;
            }
            let upload_ns = upload_begin.map_or(0, |t| t.elapsed().as_nanos());
            let present_begin = performance.as_ref().map(|_| Instant::now());
            feedback.draw(&mut canvas, &mut feedback_texture, hd_active)?;
            canvas.present();
            if feedback.enabled {
                feedback.frame(Instant::now());
            }
            let present_ns = present_begin.map_or(0, |t| t.elapsed().as_nanos());
            let skipped = if budget.is_some() {
                frame_clock.finish(Instant::now())
            } else {
                0
            };
            if let (Some(p), Some(begin)) = (&mut performance, frame_begin) {
                p.frame(begin, cpu_ns, upload_ns, present_ns, budget, skipped);
            }
            presentation_dirty = false;
            result_rendered = game.session.result().is_some();
            rendered += 1;
        }
        initial = false;
        if finished {
            break;
        }
        if !options.fast {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    if options.capture_stream && game.session.result().is_some() {
        let before = lemmings_game::diagnostics::state(&game.session);
        for probe in game.session.scheduler.step_state().control_step + 1..=options.steps.unwrap() {
            game.session.tick()?;
            if lemmings_game::diagnostics::state(&game.session) != before {
                return Err("finished session changed during frozen probe".into());
            }
            if let Some(c) = &mut capture {
                c.snapshot(&game.session)?;
                if probe % options.render_every == 0 || probe == options.steps.unwrap() {
                    let frame = game.view.frame(&game.assets, &game.session)?;
                    if !hd_active {
                        texture.update(None, &frame, WIDTH * 3)?;
                    }
                    canvas.clear();
                    if hd_active {
                        hd_host
                            .as_mut()
                            .ok_or("missing HD host")?
                            .draw(&mut canvas, &game)?;
                    } else {
                        canvas.copy(&texture, None, None)?;
                    }
                    let size = canvas.output_size()?;
                    canvas.set_logical_size(0, 0)?;
                    let pixels = canvas.read_pixels(None, PixelFormatEnum::RGB24)?;
                    let (w, h) = if hd_active {
                        (1920, 1080)
                    } else {
                        (WIDTH as u32, HEIGHT as u32)
                    };
                    canvas.set_logical_size(w, h)?;
                    c.frame(probe, &frame, &pixels, size)?;
                    canvas.present();
                    rendered += 1;
                }
            }
        }
    }
    if !options.result_actions.is_empty() {
        return Err("run ended before all result actions were applied".into());
    }
    if performance.is_none() && replay.peek().is_some() && game.session.result().is_none() {
        return Err("run ended before all replay commands were applied".into());
    }
    let summary = run_summary(
        &game,
        rendered,
        observed_events,
        (video.current_video_driver(), canvas.info().name),
        (options.fast, options.synthetic, pacing),
    );
    if let Some(c) = &mut capture {
        c.finish(&game.session, &summary)?;
    }
    if let Some(p) = &performance {
        p.finish(&game, video.current_video_driver(), canvas.info().name)?;
    }
    eprintln!(
        "LEMMINGS_AUDIO submitted={} nonzero={} active={} original={}",
        audio.submitted,
        audio.nonzero,
        audio.performance_state().is_some(),
        !options.synthetic
    );
    println!("{summary}");
    Ok(())
}
fn entry() -> Result<(), Box<dyn Error>> {
    if std::env::args().nth(1).as_deref() == Some("--local-music-probe") {
        if std::env::args().count() > 3 {
            return Err("local music probe accepts one fixture path".into());
        }
        println!(
            "{}",
            audio::local_probe(std::env::args().nth(2).map(PathBuf::from))?
        );
        return Ok(());
    }
    if std::env::args().skip(1).eq(["--audio-probe"]) {
        println!("{}", audio::probe()?);
        return Ok(());
    }
    match Options::parse(std::env::args().skip(1))? {
        Some(options) => run(options),
        None => {
            println!("{USAGE}");
            Ok(())
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let result = entry();
    #[cfg(any(windows, target_os = "macos"))]
    if let Err(error) = &result {
        #[cfg(windows)]
        let directory = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("OhMyLemmings");
        #[cfg(target_os = "macos")]
        let directory = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Library/Logs/OhMyLemmings");
        let log = directory.join("last-error.log");
        let hint = if cfg!(target_os = "macos") {
            "Extract the complete ZIP and keep OhMyLemmings.app intact."
        } else {
            "Extract the complete ZIP, including the data folder and SDL2.dll."
        };
        let message = format!(
            "Could not start Oh My Lemmings.\n\n{error}\n\n{hint}\nLog: {}",
            log.display()
        );
        let _ = fs::create_dir_all(&directory);
        let _ = fs::write(&log, &message);
        // Dummy video is an explicitly headless host, so never open a modal UI.
        if std::env::var("SDL_VIDEODRIVER").as_deref() != Ok("dummy") {
            let _ = sdl2::messagebox::show_simple_message_box(
                sdl2::messagebox::MessageBoxFlag::ERROR,
                "Oh My Lemmings",
                &message,
                None,
            );
        }
    }
    result
}
#[cfg(test)]
mod tests {
    #[test]
    fn completed_session_does_not_consume_next_replay_boundary() {
        use lemmings_core::{InputCommand, StartupCommand, TimedInput};
        let a = crate::assets::Assets::synthetic_completion("zero");
        let mut s =
            super::Session::new(a.config, a.entrances, a.width, a.height, a.terrain).unwrap();
        s.configure_completion(a.required.unwrap()).unwrap();
        s.tick().unwrap();
        assert!(s.result().is_some());
        let mut replay = vec![TimedInput {
            control_step: 1,
            sequence: 0,
            command: InputCommand::Custom(StartupCommand::Nuke),
        }]
        .into_iter()
        .peekable();
        super::apply_replay_boundary(&mut s, &mut replay);
        assert!(s.inputs.is_empty());
        assert!(replay.peek().is_some());
    }
}

#[cfg(test)]
mod playthrough_tests;
