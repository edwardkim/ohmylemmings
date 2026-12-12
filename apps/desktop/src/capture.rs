//! Diagnostic trace, frame capture, and summary output for headless/offline verification runs.

use crate::{
    assets::Assets, frame_clock, lifecycle::LevelRun, pacing::Pacing, pointer, render,
    replay_capture, session::Session,
};
use lemmings_core::{InputCommand, LevelId, MotionAction, StartupCommand};
use std::{
    error::Error,
    fs::{self, File, OpenOptions},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

pub struct Capture {
    pub root: PathBuf,
    full: BufWriter<File>,
    frames: Option<BufWriter<std::io::Stdout>>,
    probes: u64,
    trace: BufWriter<File>,
    digger_trace: BufWriter<File>,
    basher_trace: BufWriter<File>,
    miner_trace: BufWriter<File>,
    builder_trace: BufWriter<File>,
    blocker_trace: BufWriter<File>,
    bomber_trace: BufWriter<File>,
    climber_trace: BufWriter<File>,
    floater_trace: BufWriter<File>,
    nuke_trace: BufWriter<File>,
    exit_trace: BufWriter<File>,
    hazards_trace: BufWriter<File>,
    completion_trace: BufWriter<File>,
    pointer_trace: BufWriter<File>,
    previous_object_map: Vec<u8>,
    previous_terrain: Vec<u8>,
}

pub fn write_new(path: &Path, data: &[u8]) -> Result<(), Box<dyn Error>> {
    let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(data)?;
    Ok(())
}

fn open_trace(root: &Path, name: &str) -> Result<BufWriter<File>, Box<dyn Error>> {
    Ok(BufWriter::new(
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(name))?,
    ))
}

impl Capture {
    pub fn new(root: &Path, synthetic: bool, stream: bool) -> Result<Self, Box<dyn Error>> {
        if !synthetic {
            let parent = fs::canonicalize(root.parent().ok_or("capture parent required")?)?;
            let local =
                fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/local"))?;
            if !parent.starts_with(local) {
                return Err("original-derived captures must stay under assets/local".into());
            }
        }
        fs::create_dir(root)?;
        Ok(Self {
            root: root.to_path_buf(),
            full: open_trace(root, "full.jsonl")?,
            frames: stream.then(|| BufWriter::new(std::io::stdout())),
            probes: 0,
            trace: open_trace(root, "trace.jsonl")?,
            previous_terrain: Vec::new(),
            previous_object_map: Vec::new(),
            pointer_trace: open_trace(root, "pointer.jsonl")?,
            completion_trace: open_trace(root, "completion.jsonl")?,
            hazards_trace: open_trace(root, "hazards.jsonl")?,
            exit_trace: open_trace(root, "exit.jsonl")?,
            nuke_trace: open_trace(root, "nuke.jsonl")?,
            floater_trace: open_trace(root, "floater.jsonl")?,
            climber_trace: open_trace(root, "climber.jsonl")?,
            bomber_trace: open_trace(root, "bomber.jsonl")?,
            blocker_trace: open_trace(root, "blocker.jsonl")?,
            builder_trace: open_trace(root, "builder.jsonl")?,
            miner_trace: open_trace(root, "miner.jsonl")?,
            basher_trace: open_trace(root, "basher.jsonl")?,
            digger_trace: open_trace(root, "digger.jsonl")?,
        })
    }

    pub fn pointer(&mut self, s: &Session, v: &render::View) -> Result<(), Box<dyn Error>> {
        let opt = |id: Option<u32>| id.map_or_else(|| "null".into(), |id| id.to_string());
        let point = v
            .panel
            .pointer
            .map_or_else(|| "null".into(), |(x, y)| format!("[{x},{y}]"));
        writeln!(
            self.pointer_trace,
            "{{\"control_step\":{},\"point\":{point},\"right\":{},\"count\":{},\"primary\":{},\"secondary\":{},\"camera\":{},\"caption\":{:?}}}",
            s.scheduler.step_state().control_step,
            v.right_mouse,
            v.selection.hits.count,
            opt(v.selection.hits.primary),
            opt(v.selection.hits.secondary),
            v.camera,
            pointer::caption(s, v)
        )?;
        self.pointer_trace.flush()?;
        Ok(())
    }

    pub fn snapshot(&mut self, s: &Session) -> Result<(), Box<dyn Error>> {
        writeln!(self.full, "{}", lemmings_game::diagnostics::state(s))?;
        self.probes += 1;
        writeln!(self.trace, "{}", s.snapshot())?;
        writeln!(self.exit_trace, "{}", s.exit_snapshot())?;
        writeln!(self.hazards_trace, "{}", s.hazards_snapshot())?;
        writeln!(self.completion_trace, "{}", s.completion_snapshot())?;
        self.completion_trace.flush()?;
        writeln!(self.bomber_trace, "{}", s.bomber_snapshot())?;
        writeln!(self.climber_trace, "{}", s.climber_snapshot())?;
        writeln!(self.floater_trace, "{}", s.floater_snapshot())?;
        let n = s.scheduler.nuke_state();
        writeln!(
            self.nuke_trace,
            "{{\"is_nuked\":{},\"assigning\":{},\"next_index\":{},\"max_lemmings\":{}}}",
            n.is_nuked, n.assigning, n.next_index, n.max_lemmings
        )?;
        writeln!(self.miner_trace, "{{\"remaining\":{}}}", s.remaining_miners)?;
        self.trace.flush()?;
        writeln!(
            self.basher_trace,
            "{{\"remaining\":{}}}",
            s.remaining_bashers
        )?;
        let cleared: Vec<_> = self
            .previous_terrain
            .iter()
            .zip(s.terrain())
            .enumerate()
            .filter(|(_, (before, after))| **before == 1 && **after == 0)
            .map(|(i, _)| i.to_string())
            .collect();
        if self.previous_terrain.is_empty() {
            write_new(&self.root.join("terrain-initial.bin"), s.terrain())?;
        }
        let mut details = s.digger_snapshot();
        details.pop();
        writeln!(
            self.digger_trace,
            "{details},\"cleared\":[{}]}}",
            cleared.join(",")
        )?;
        let filled: Vec<_> = self
            .previous_terrain
            .iter()
            .zip(s.terrain())
            .enumerate()
            .filter(|(_, (before, after))| **before == 0 && **after == 1)
            .map(|(i, _)| i.to_string())
            .collect();
        let mut builder = s.builder_snapshot();
        builder.pop();
        writeln!(
            self.builder_trace,
            "{builder},\"filled\":[{}]}}",
            filled.join(",")
        )?;
        let changed = self
            .previous_object_map
            .iter()
            .zip(s.object_map_data())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, (_, b))| format!("[{i},{b}]"))
            .collect::<Vec<_>>()
            .join(",");
        let mut blocker = s.blocker_snapshot();
        blocker.pop();
        writeln!(self.blocker_trace, "{blocker},\"changed\":[{changed}]}}")?;
        self.previous_object_map.clear();
        self.previous_object_map
            .extend_from_slice(s.object_map_data());
        self.previous_terrain.clear();
        self.previous_terrain.extend_from_slice(s.terrain());
        Ok(())
    }

    pub fn frame(
        &mut self,
        step: u64,
        logical: &[u8],
        pixels: &[u8],
        size: (u32, u32),
    ) -> Result<(), Box<dyn Error>> {
        if let Some(stream) = &mut self.frames {
            replay_capture::verify_readback(size, pixels, logical)?;
            replay_capture::write_frame(stream, self.probes - 1, logical)?;
            return Ok(());
        }
        write_new(&self.root.join(format!("frame-{step:06}.rgb")), logical)?;
        let mut ppm = format!("P6\n{} {}\n255\n", size.0, size.1).into_bytes();
        ppm.extend_from_slice(pixels);
        write_new(&self.root.join(format!("frame-{step:06}.ppm")), &ppm)
    }

    pub fn finish(&mut self, s: &Session, summary: &str) -> Result<(), Box<dyn Error>> {
        self.full.flush()?;
        if let Some(stream) = &mut self.frames {
            replay_capture::write_frame(stream, u64::MAX, &[])?;
            stream.flush()?;
        }
        self.trace.flush()?;
        self.digger_trace.flush()?;
        self.basher_trace.flush()?;
        self.miner_trace.flush()?;
        self.builder_trace.flush()?;
        self.blocker_trace.flush()?;
        self.bomber_trace.flush()?;
        self.climber_trace.flush()?;
        self.floater_trace.flush()?;
        self.nuke_trace.flush()?;
        self.exit_trace.flush()?;
        self.hazards_trace.flush()?;
        self.completion_trace.flush()?;
        write_new(&self.root.join("object-map-final.bin"), s.object_map_data())?;
        write_new(&self.root.join("terrain-final.bin"), s.terrain())?;
        write_new(&self.root.join("brick-final.bin"), s.brick_mask())?;
        let inputs = lemmings_game::replay::format_inputs(&s.inputs);
        write_new(&self.root.join("inputs.txt"), inputs.as_bytes())?;
        write_new(&self.root.join("run.json"), summary.as_bytes())
    }
}

pub fn basher_capture(s: &Session) -> bool {
    matches!(s.scheduler.step_state().control_step, 220 | 260 | 300)
        && s.inputs.iter().any(|i| {
            matches!(
                i.command,
                InputCommand::Custom(
                    StartupCommand::AssignBasher(_)
                        | StartupCommand::AssignMiner(_)
                        | StartupCommand::AssignBuilder(_)
                        | StartupCommand::AssignBlocker(_)
                        | StartupCommand::AssignBomber(_)
                        | StartupCommand::AssignClimber(_)
                        | StartupCommand::AssignFloater(_)
                        | StartupCommand::Nuke
                )
            )
        })
}

pub fn bomber_capture(s: &Session) -> bool {
    s.inputs.iter().any(|i| {
        matches!(
            i.command,
            InputCommand::Custom(StartupCommand::AssignBomber(_) | StartupCommand::Nuke)
        )
    }) && s.actors.iter().any(|a| {
        let a = a.state();
        matches!(
            a.explosion_timer,
            1 | 16 | 17 | 32 | 33 | 48 | 49 | 64 | 65 | 78
        ) || (a.action == MotionAction::OhNo && a.frame == 15)
            || (a.action == MotionAction::Exploding && a.removed.is_none())
            || matches!(a.particle_timer, 1 | 52)
    })
}

pub fn climber_capture(s: &Session) -> bool {
    s.inputs.iter().any(|i| {
        matches!(
            i.command,
            InputCommand::Custom(StartupCommand::AssignClimber(_))
        )
    }) && s.actors.iter().any(|a| {
        let a = a.state();
        matches!(a.action, MotionAction::Climbing | MotionAction::Hoisting)
            && matches!(a.frame, 0 | 3 | 4 | 7)
    })
}

pub fn hazard_capture(s: &Session) -> bool {
    s.hazard_just_happened()
        || s.actors.iter().any(|a| {
            let a = a.state();
            a.removed.is_none()
                && matches!(a.action, MotionAction::Drowning | MotionAction::Vaporizing)
                && matches!(a.frame, 0 | 7 | 13 | 15)
        })
        || s.traps()
            .iter()
            .flatten()
            .any(|t| t.triggered() && (t.frame() == 1 || t.frame() == t.frame_count() - 1))
}

pub fn exit_capture(s: &Session) -> bool {
    s.rescue_just_happened()
        || s.actors
            .iter()
            .any(|a| a.state().action == MotionAction::Exiting && a.state().removed.is_none())
}

pub fn floater_capture(s: &Session) -> bool {
    s.inputs.iter().any(|i| {
        matches!(
            i.command,
            InputCommand::Custom(StartupCommand::AssignFloater(_))
        )
    }) && s.actors.iter().any(|a| {
        let a = a.state();
        a.action == MotionAction::Floating && matches!(a.float_index, 0 | 1 | 4 | 5 | 8 | 15)
    })
}

pub fn initialize_capture(
    c: &mut Capture,
    assets: &Assets,
    session: &Session,
    level: LevelId,
) -> Result<(), Box<dyn Error>> {
    c.snapshot(session)?;
    write_new(
        &c.root.join("asset-info.json"),
        lemmings_game::diagnostics::asset_info(assets).as_bytes(),
    )?;
    write_new(&c.root.join("bash-masks.bin"), &assets.bash_masks)?;
    write_new(&c.root.join("mine-masks.bin"), &assets.mine_masks)?;
    let objects = lemmings_game::diagnostics::materials(assets);
    write_new(&c.root.join("objects.bin"), &objects)?;
    write_new(
        &c.root.join("object-map-initial.bin"),
        session.object_map_data(),
    )?;
    write_new(&c.root.join("explosion-mask.bin"), &assets.explosion_mask)?;
    let trap_metadata: Vec<_> = assets
        .traps
        .iter()
        .flat_map(|trap| {
            trap.map_or([0, 0, 0], |t| {
                [t.frame_count(), t.frame(), u8::from(t.continuous())]
            })
        })
        .collect();
    write_new(&c.root.join("traps.bin"), &trap_metadata)?;
    let config = &assets.config;
    let entrances = assets
        .entrances
        .iter()
        .map(|p| format!("[{},{}]", p.x, p.y))
        .collect::<Vec<_>>()
        .join(",");
    let description = format!(
        "{{\"width\":{},\"height\":{},\"minutes\":{},\"total\":{},\"rate\":{},\"entrances\":[{entrances}],\"pause_glitch\":true,\"nuke_glitch\":true,\"faller_three\":true,\"diggers\":{},\"bashers\":{},\"miners\":{},\"builders\":{},\"blockers\":{},\"bombers\":{},\"climbers\":{},\"floaters\":{},\"level\":{}}}",
        assets.width,
        assets.height,
        config.time_limit_minutes,
        config.total_lemmings,
        config.initial_release_rate,
        assets.diggers,
        assets.bashers,
        assets.miners,
        assets.builders,
        assets.blockers,
        assets.bombers,
        assets.climbers,
        assets.floaters,
        level.number()
    );
    let description = format!(
        "{},\"difficulty\":{:?},\"required\":{}}}",
        description.trim_end_matches('}'),
        level.difficulty().name(),
        assets
            .required
            .map_or_else(|| "null".into(), |v| v.to_string())
    );
    write_new(&c.root.join("config.json"), description.as_bytes())?;
    Ok(())
}

pub fn run_summary(
    game: &LevelRun,
    rendered: u64,
    observed_events: u64,
    display: (&str, &str),
    mode: (bool, bool, Pacing),
) -> String {
    let (driver, renderer) = display;
    let (fast, synthetic, pacing) = mode;
    let state = game.session.scheduler.step_state();
    let runtime = sdl2::version::version();
    let presentation_base_fps = frame_clock::TARGET_FPS;
    format!(
        "{{\"control_step\":{},\"iteration\":{},\"frames\":{rendered},\"presentation_base_fps\":{presentation_base_fps},\"input_count\":{},\"events_seen\":{observed_events},\"camera\":{},\"video_driver\":{:?},\"renderer\":{:?},\"sdl_version\":\"{}.{}.{}\",\"timing\":\"{}\",\"synthetic\":{},\"pacing\":{:?},\"rate_numerator\":{},\"rate_denominator\":{}}}",
        state.control_step,
        state.iteration,
        game.session.inputs.len(),
        game.view.camera,
        driver,
        renderer,
        runtime.major,
        runtime.minor,
        runtime.patch,
        if fast { "fixed-step" } else { "realtime" },
        synthetic,
        pacing.label(),
        pacing.rate().0,
        pacing.rate().1
    )
}
