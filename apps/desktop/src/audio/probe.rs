//! CLI audio device probe harnesses exercising the production `AudioService`.

use super::{AudioService, MAX_QUEUED_FRAMES};
use crate::{
    Options,
    local_music::{MusicMode, mix_frame},
};
use lemmings_game::LevelRun;
use std::{error::Error, path::PathBuf, time::Duration};

/// Original-free device probe uses the production service, not a parallel sink.
pub fn probe() -> Result<String, Box<dyn Error>> {
    let options = Options::parse(
        ["--synthetic", "--volume", "100"]
            .map(str::to_string)
            .into_iter(),
    )?
    .unwrap();
    let sdl = sdl2::init()?;
    let audio = sdl.audio()?;
    let driver = audio.current_audio_driver();
    let mut service = AudioService::new(&sdl, &options);
    if service.failed {
        return Err("audio device unavailable".into());
    }
    let mut game = LevelRun::new(
        lemmings_game::Assets::synthetic_builder(),
        1,
        None,
        lemmings_game::pacing::Pacing::Reference,
    )?;
    service.service(&mut game, true);
    for _ in 0..55 {
        game.tick()?;
    }
    service.queue.as_ref().unwrap().clear();
    service.service(&mut game, true);
    let queue = service.queue.as_ref().unwrap();
    let before = queue.size();
    assert!(before > 0 && before as usize / 2 <= MAX_QUEUED_FRAMES && service.nonzero > 0);
    let mut after = before;
    for _ in 0..25 {
        std::thread::sleep(Duration::from_millis(10));
        after = queue.size();
        if after < before {
            break;
        }
    }
    assert!(after < before, "device did not consume queued PCM");
    service.enabled = false;
    service.service(&mut game, true);
    assert_eq!(service.queue.as_ref().unwrap().size(), 0);
    service.enabled = true;
    service.service(&mut game, true);
    service.service(&mut game, false);
    assert_eq!(service.queue.as_ref().unwrap().size(), 0);
    game.sound.fresh_generation_after(0)?;
    service.service(&mut game, true);
    assert!(service.queue.as_ref().unwrap().size() as usize / 2 <= MAX_QUEUED_FRAMES);
    service.silence();
    Ok(format!(
        "{{\"status\":\"PASS\",\"driver\":{driver:?},\"queued_bytes\":{before},\"consumed_bytes\":{},\"cleared_bytes\":0,\"queue_limit_frames\":{MAX_QUEUED_FRAMES},\"nonzero_frames\":{},\"submitted_frames\":{},\"mute_hide_generation\":true}}",
        before - after,
        service.nonzero,
        service.submitted
    ))
}

/// Exercise the production stereo mixer/device queue using our composed fixture.
pub fn local_probe(fixture: Option<PathBuf>) -> Result<String, Box<dyn Error>> {
    let sdl = sdl2::init()?;
    let options = Options::parse(
        ["--synthetic", "--volume", "100"]
            .into_iter()
            .map(str::to_owned),
    )?
    .unwrap();
    let mut game = LevelRun::new(
        lemmings_game::Assets::synthetic_builder(),
        1,
        None,
        lemmings_game::pacing::Pacing::Reference,
    )?;
    let mut service = AudioService::new(&sdl, &options);
    let path = fixture.unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/local-tone.mp3")
    });
    service.select_music(path, &sdl, &options);
    if service
        .queue
        .as_ref()
        .is_none_or(|q| q.spec().channels != 2)
    {
        return Err("stereo device unavailable".into());
    }
    for _ in 0..55 {
        game.tick()?;
    }
    let mut peak = 0i16;
    let mut stereo = false;
    let mut consumed = false;
    for _ in 0..80 {
        service.service(&mut game, true);
        if service.music_error.is_some() {
            return Err(service.music_error.clone().unwrap().into());
        }
        if let Some(music) = &mut service.music {
            for _ in 0..64 {
                let v = mix_frame(0, music.next(), 100.);
                peak = peak.max(v[0].saturating_abs());
                stereo |= v[0] != v[1];
            }
        }
        let before = service.queue.as_ref().unwrap().size();
        std::thread::sleep(Duration::from_millis(5));
        consumed |= service.queue.as_ref().unwrap().size() < before;
    }
    let selected = service.music_path.clone();
    let mode = service.music_mode;
    service.pause_for_dialog();
    if service.queue.as_ref().unwrap().status() != sdl2::audio::AudioStatus::Paused
        || service.queue.as_ref().unwrap().size() != 0
        || service.music_path != selected
        || service.music_mode != mode
        || service.music.is_none()
    {
        return Err("dialog pause changed music selection or failed to silence device".into());
    }
    service.service(&mut game, true);
    if service.queue.as_ref().unwrap().status() != sdl2::audio::AudioStatus::Playing {
        return Err("dialog return did not resume audio".into());
    }
    service.service(&mut game, false);
    if peak == 0 || !stereo || !consumed || service.queue.as_ref().unwrap().size() != 0 {
        return Err("local MP3 stereo/queue lifecycle failed".into());
    }
    service.service(&mut game, true);
    service.music_mode = MusicMode::Off;
    service.clear_queue();
    service.service(&mut game, true);
    service.music_mode = MusicMode::Original;
    service.service(&mut game, true);
    Ok(format!(
        "{{\"status\":\"PASS\",\"stereo\":true,\"peak\":{peak},\"device_consumed\":true,\"hide_clears_queue\":true,\"modes\":true,\"dialog_pause_preserves_selection\":true}}"
    ))
}
