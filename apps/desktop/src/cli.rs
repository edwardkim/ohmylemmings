//! Command-line option parsing, validation, and asset loading for the desktop host.

use crate::{
    assets::{self, Assets},
    lifecycle::ResultAction,
    pacing::Pacing,
};
use lemmings_core::{Difficulty, LevelId};
use std::{collections::VecDeque, error::Error, path::PathBuf};

pub const USAGE: &str = "Usage: lemmings-desktop [--hd | --original] [--hd-pack FILE_OR_DIRECTORY] [--fullscreen] [--assets DIR [--difficulty fun|tricky|taxing|mayhem] --level NUMBER | --synthetic | --synthetic-basher | --synthetic-builder | --synthetic-blocker | --synthetic-bomber | --synthetic-climber | --synthetic-floater | --synthetic-nuke | --synthetic-exit | --synthetic-exit-drop | --synthetic-water | --synthetic-fire | --synthetic-trap | --synthetic-trap-slow | --synthetic-trap-continuous | --synthetic-water-drop | --synthetic-fire-drop | --synthetic-water-late | --synthetic-fire-late | --synthetic-outcome win|loss|clock|particles|zero|mixed] [--performance NEW_JSON --performance-seconds 60] [--steps N] [--fast] [--render-every N] [--pacing dos|reference] [--capture NEW_DIR] [--replay FILE | --demo-input] [--capture-stream --elapsed-replay FILE] [--result-actions restart,continue]\nF3: FPS on/off; F2: copy performance feedback; F8: original/HD; F11: fullscreen; --hd starts HD; --original starts original presentation. S: sound on/off; PageUp/PageDown: volume; F4/Ctrl+O/Cmd+O: choose MP3; drop MP3 or --bgm FILE: local music; F6: original/local/off; F7: retry; F5: clear local music; [ ]: music volume; , .: effects volume; --mute/--volume 0..100; --fast disables devices. F/C/E/K/U/M/B/D: select Floater/Climber/Bomber/Blocker/Builder/Miner/Basher/Digger; left click: assign selected skill; N: nuke; Space: pause/resume; Up/Down: release rate; Left/Right/Home/End: camera; Esc: quit. On results: Enter/left click: retry or next; R: restart; Esc/right click: quit.\nReplay: CONTROL_STEP SEQUENCE Pause|Resume|Nuke|SetReleaseRate RATE|AssignDigger ACTOR_ID|AssignBasher ACTOR_ID|AssignMiner ACTOR_ID|AssignBuilder ACTOR_ID|AssignBlocker ACTOR_ID|AssignBomber ACTOR_ID|AssignClimber ACTOR_ID|AssignFloater ACTOR_ID.";

pub struct Options {
    pub hd: bool,
    pub fullscreen: bool,
    pub hd_pack: Option<PathBuf>,
    pub performance: Option<PathBuf>,
    pub performance_seconds: f64,
    pub assets: PathBuf,
    pub mute: bool,
    pub volume: u8,
    pub bgm: Option<PathBuf>,
    pub synthetic: bool,
    pub basher_scene: bool,
    pub builder_scene: bool,
    pub blocker_scene: bool,
    pub climber_scene: bool,
    pub floater_scene: bool,
    pub exit_scene: Option<bool>,
    pub hazard_scene: Option<(u8, bool)>,
    pub outcome_scene: Option<String>,
    pub result_actions: VecDeque<ResultAction>,
    pub level: u8,
    pub difficulty: Difficulty,
    pub steps: Option<u64>,
    pub fast: bool,
    pub render_every: u64,
    pub capture: Option<PathBuf>,
    pub capture_stream: bool,
    pub elapsed_replay: Option<PathBuf>,
    pub replay: Option<PathBuf>,
    pub demo_input: bool,
    pub pacing: Option<Pacing>,
}

impl Options {
    pub fn parse(args: impl Iterator<Item = String>) -> Result<Option<Self>, Box<dyn Error>> {
        let mut args = args.peekable();
        let mut o = Self {
            hd: false,
            fullscreen: false,
            hd_pack: None,
            performance: None,
            performance_seconds: 60.0,
            assets: if cfg!(windows) {
                assets::bundled_directory(&std::env::current_exe()?)
            } else if cfg!(target_os = "macos") {
                assets::macos_bundle_directory(&std::env::current_exe()?)
                    .unwrap_or_else(|| "assets/local/dos-original".into())
            } else {
                assets::linux_directory(&std::env::current_exe()?)
            },
            mute: false,
            volume: 40,
            bgm: None,
            synthetic: false,
            basher_scene: false,
            builder_scene: false,
            blocker_scene: false,
            climber_scene: false,
            floater_scene: false,
            exit_scene: None,
            hazard_scene: None,
            outcome_scene: None,
            result_actions: VecDeque::new(),
            level: 1,
            difficulty: Difficulty::Fun,
            steps: None,
            fast: false,
            render_every: 1,
            capture: None,
            capture_stream: false,
            elapsed_replay: None,
            replay: None,
            demo_input: false,
            pacing: None,
        };
        let mut specified_assets = false;
        let mut original = false;
        while let Some(flag) = args.next() {
            match flag.as_str() {
                "--hd" => o.hd = true,
                "--original" => original = true,
                "--fullscreen" => o.fullscreen = true,
                "--hd-pack" => {
                    o.hd_pack = Some(args.next().ok_or("--hd-pack needs a path")?.into())
                }
                "--help" | "-h" => return Ok(None),
                "--result-actions" => {
                    let value = args
                        .next()
                        .ok_or("--result-actions needs restart,continue actions")?;
                    for word in value.split(',') {
                        o.result_actions.push_back(match word {
                            "restart" => ResultAction::Restart,
                            "continue" => ResultAction::Continue,
                            _ => return Err("result actions: restart or continue".into()),
                        });
                    }
                    if o.result_actions.len() > 32 {
                        return Err("at most 32 result actions".into());
                    }
                }
                "--synthetic" => o.synthetic = true,
                "--synthetic-outcome" => {
                    let kind = args
                        .next()
                        .ok_or("--synthetic-outcome needs win|loss|clock|particles|zero|mixed")?;
                    if !matches!(
                        kind.as_str(),
                        "win" | "loss" | "clock" | "particles" | "zero" | "mixed"
                    ) {
                        return Err("unknown outcome scenario".into());
                    }
                    o.synthetic = true;
                    o.outcome_scene = Some(kind);
                }
                "--synthetic-water-late"
                | "--synthetic-fire-late"
                | "--synthetic-water"
                | "--synthetic-fire"
                | "--synthetic-trap"
                | "--synthetic-trap-slow"
                | "--synthetic-trap-continuous"
                | "--synthetic-water-drop"
                | "--synthetic-fire-drop" => {
                    o.synthetic = true;
                    let kind = if flag.contains("water") {
                        if flag.ends_with("-late") { 143 } else { 133 }
                    } else if flag.contains("fire") {
                        if flag.ends_with("-late") { 144 } else { 134 }
                    } else if flag.ends_with("-slow") {
                        1
                    } else if flag.ends_with("-continuous") {
                        2
                    } else {
                        0
                    };
                    o.hazard_scene = Some((kind, flag.ends_with("-drop")));
                }
                "--synthetic-exit" | "--synthetic-exit-drop" => {
                    o.synthetic = true;
                    o.exit_scene = Some(flag == "--synthetic-exit-drop");
                }
                "--synthetic-basher" => {
                    o.synthetic = true;
                    o.basher_scene = true;
                }
                "--synthetic-builder" => {
                    o.synthetic = true;
                    o.builder_scene = true;
                }
                "--synthetic-floater" => {
                    o.synthetic = true;
                    o.floater_scene = true;
                }
                "--synthetic-climber" => {
                    o.synthetic = true;
                    o.climber_scene = true;
                }
                "--synthetic-nuke" | "--synthetic-bomber" | "--synthetic-blocker" => {
                    o.synthetic = true;
                    o.blocker_scene = true;
                }
                "--difficulty" => {
                    o.difficulty = args.next().ok_or("--difficulty requires a name")?.parse()?;
                }
                "--level" => {
                    o.level = args
                        .next()
                        .ok_or("--level requires number 1..30")?
                        .parse()?
                }
                "--performance" => {
                    o.performance = Some(
                        args.next()
                            .ok_or("--performance requires a new JSON file")?
                            .into(),
                    )
                }
                "--performance-seconds" => {
                    o.performance_seconds = args
                        .next()
                        .ok_or("--performance-seconds requires duration")?
                        .parse()?
                }
                "--bgm" => o.bgm = Some(args.next().ok_or("--bgm requires an MP3 path")?.into()),
                "--mute" => o.mute = true,
                "--volume" => {
                    o.volume = args.next().ok_or("--volume requires 0..100")?.parse()?;
                    if o.volume > 100 {
                        return Err("--volume requires 0..100".into());
                    }
                }
                "--fast" => o.fast = true,
                "--capture-stream" => o.capture_stream = true,
                "--elapsed-replay" => {
                    o.elapsed_replay = Some(
                        args.next()
                            .ok_or("--elapsed-replay requires a file")?
                            .into(),
                    )
                }
                "--demo-input" => o.demo_input = true,
                "--pacing" => {
                    o.pacing = Some(match args.next().as_deref() {
                        Some("dos") => Pacing::Dos,
                        Some("reference") => Pacing::Reference,
                        _ => return Err("--pacing requires dos or reference".into()),
                    });
                }
                "--assets" => {
                    o.assets = args.next().ok_or("--assets requires a directory")?.into();
                    specified_assets = true;
                }
                "--steps" => {
                    o.steps = Some(args.next().ok_or("--steps requires an integer")?.parse()?)
                }
                "--render-every" => {
                    o.render_every = args
                        .next()
                        .ok_or("--render-every requires an integer")?
                        .parse()?
                }
                "--capture" => {
                    o.capture = Some(
                        args.next()
                            .ok_or("--capture requires a new directory")?
                            .into(),
                    )
                }
                "--replay" => {
                    o.replay = Some(args.next().ok_or("--replay requires a file")?.into())
                }
                _ => return Err(format!("unknown option {flag}\n{USAGE}").into()),
            }
        }
        if original && (o.hd || o.hd_pack.is_some()) {
            return Err("choose --original or --hd/--hd-pack".into());
        }
        if !original
            && !o.synthetic
            && o.performance.is_none()
            && let Some(directory) = assets::packaged_hd_directory(&std::env::current_exe()?)?
        {
            o.hd = true;
            if o.hd_pack.is_none() {
                o.hd_pack = Some(directory);
            }
        }
        if o.performance.is_some()
            && (o.hd
                || o.hd_pack.is_some()
                || o.fast
                || o.mute
                || o.capture.is_some()
                || o.steps.is_some()
                || !o.performance_seconds.is_finite()
                || !(0.1..=600.0).contains(&o.performance_seconds))
        {
            return Err("performance requires visible/audio-on real-time execution, no capture/steps, 0.1..600 seconds".into());
        }
        if o.hd && o.capture_stream {
            return Err(
                "HD preview supports --capture; --capture-stream is the original RGB contract"
                    .into(),
            );
        }
        if o.synthetic && specified_assets {
            return Err("choose --assets or --synthetic".into());
        }
        if !(1..=30).contains(&o.level)
            || (o.synthetic && (o.level != 1 || o.difficulty != Difficulty::Fun))
        {
            return Err("--level: 1..30; difficulty selection requires original assets".into());
        }
        if !o.result_actions.is_empty() && o.steps.is_none() {
            return Err("--result-actions requires bounded --steps per attempt".into());
        }
        if o.fast && o.steps.is_none() {
            return Err("--fast requires bounded --steps".into());
        }
        if o.steps.is_some_and(|n| n == 0 || n > 100000)
            || o.render_every == 0
            || o.render_every > 10000
        {
            return Err("steps: 1..100000; render-every: 1..10000".into());
        }
        if o.demo_input && !o.fast {
            return Err("--demo-input requires --fast".into());
        }
        if o.demo_input && o.replay.is_some() {
            return Err("choose --replay or --demo-input".into());
        }
        if (o.capture_stream || o.elapsed_replay.is_some()) && (!o.fast || o.capture.is_none()) {
            return Err(
                "capture stream/elapsed replay require --fast, --steps and --capture".into(),
            );
        }
        if (o.capture_stream || o.elapsed_replay.is_some())
            && (!o.result_actions.is_empty() || o.demo_input)
        {
            return Err(
                "capture stream/elapsed replay cannot combine with result-actions/demo-input"
                    .into(),
            );
        }
        Ok(Some(o))
    }
}

pub fn load_assets(
    options: &Options,
    level: LevelId,
) -> Result<(Assets, Option<LevelId>), Box<dyn Error>> {
    let assets = if let Some(kind) = &options.outcome_scene {
        Assets::synthetic_completion(if kind == "win" && level.number() == 2 {
            "loss"
        } else {
            kind
        })
    } else if let Some((kind, drop)) = options.hazard_scene {
        Assets::synthetic_hazards(kind, drop)
    } else if let Some(drop) = options.exit_scene {
        Assets::synthetic_exit(drop)
    } else if options.floater_scene {
        Assets::synthetic_floater()
    } else if options.climber_scene {
        Assets::synthetic_climber()
    } else if options.blocker_scene || options.builder_scene {
        Assets::synthetic_builder()
    } else if options.basher_scene {
        Assets::synthetic_basher()
    } else if options.synthetic {
        Assets::synthetic()
    } else if level.difficulty() == Difficulty::Fun {
        if level.number() == 1 {
            assets::load(&options.assets)?
        } else {
            assets::load_level(&options.assets, level.number())?
        }
    } else {
        assets::load_id(&options.assets, level)?
    };
    let next = if options.synthetic {
        level
            .next()
            .filter(|_| options.outcome_scene.as_deref() == Some("win") && level.number() == 1)
    } else {
        level.next()
    };
    Ok((assets, next))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_original_mode_and_hd_options_cannot_conflict() {
        let options = Options::parse(["--original"].into_iter().map(str::to_owned))
            .unwrap()
            .unwrap();
        assert!(!options.hd);
        assert!(options.hd_pack.is_none());
        for arguments in [
            vec!["--original", "--hd"],
            vec!["--original", "--hd-pack", "pack"],
        ] {
            assert!(Options::parse(arguments.into_iter().map(str::to_owned)).is_err());
        }
    }

    #[test]
    fn cli_retains_fun_default_and_validates_rank_and_level_boundaries() {
        for rank in ["fun", "tricky", "taxing", "mayhem"] {
            for number in ["1", "30"] {
                let o = Options::parse(
                    ["--level", number, "--difficulty", rank]
                        .into_iter()
                        .map(str::to_owned),
                )
                .unwrap()
                .unwrap();
                assert_eq!(o.difficulty.name(), rank);
                assert_eq!(o.level.to_string(), number);
            }
        }
        assert_eq!(
            Options::parse(["--level", "2"].into_iter().map(str::to_owned))
                .unwrap()
                .unwrap()
                .difficulty,
            Difficulty::Fun
        );
        for args in [
            vec!["--difficulty"],
            vec!["--difficulty", "easy"],
            vec!["--difficulty", "tricky", "--level", "0"],
            vec!["--difficulty", "mayhem", "--level", "31"],
            vec!["--difficulty", "taxing", "--synthetic"],
        ] {
            assert!(Options::parse(args.into_iter().map(str::to_owned)).is_err());
        }
    }

    #[test]
    fn streamed_capture_and_virtual_elapsed_require_bounded_offline_capture() {
        for args in [
            vec!["--capture-stream"],
            vec!["--elapsed-replay", "time.txt"],
            vec!["--capture-stream", "--fast", "--steps", "10"],
            vec![
                "--capture-stream",
                "--fast",
                "--steps",
                "10",
                "--capture",
                "new",
                "--result-actions",
                "restart",
            ],
        ] {
            assert!(Options::parse(args.into_iter().map(str::to_owned)).is_err());
        }
        let args = [
            "--capture-stream",
            "--fast",
            "--steps",
            "10",
            "--capture",
            "new",
            "--elapsed-replay",
            "time.txt",
        ];
        let o = Options::parse(args.into_iter().map(str::to_owned))
            .unwrap()
            .unwrap();
        assert!(o.capture_stream && o.elapsed_replay.is_some());
    }

    #[test]
    fn invalid_cli_combinations_and_missing_values_are_rejected() {
        for args in [
            vec!["--unknown"],
            vec!["--result-actions"],
            vec!["--result-actions", "restart"],
            vec!["--steps", "10", "--result-actions", "invalid"],
            vec!["--fast"],
            vec!["--steps", "0"],
            vec!["--render-every", "0"],
            vec!["--capture"],
            vec!["--pacing"],
            vec!["--pacing", "unknown"],
            vec!["--replay", "a", "--demo-input"],
            vec!["--assets", "a", "--synthetic"],
        ] {
            assert!(Options::parse(args.into_iter().map(str::to_owned)).is_err());
        }
        assert!(
            Options::parse(["--help".into()].into_iter())
                .unwrap()
                .is_none()
        );
    }
}
