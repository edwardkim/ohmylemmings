//! Shared replay input-log formatting and parsing used by desktop and web hosts.
use lemmings_core::{
    AssignmentSkill, InputCommand, InputSchedule, PointerAssignment, StartupCommand, TimedInput,
};
use std::{error::Error, fmt::Write as _};

/// Serialize ordered boundary inputs into the canonical line-oriented replay format.
pub fn format_inputs(inputs: &[TimedInput<StartupCommand>]) -> String {
    let mut text = String::new();
    for input in inputs {
        write!(text, "{} {} ", input.control_step, input.sequence).expect("String formatting");
        match input.command {
            InputCommand::Pause => text.push_str("Pause\n"),
            InputCommand::Resume => text.push_str("Resume\n"),
            InputCommand::Custom(command) => match command {
                StartupCommand::Nuke => text.push_str("Nuke\n"),
                StartupCommand::SetReleaseRate(rate) => {
                    writeln!(text, "SetReleaseRate {rate}").expect("String formatting")
                }
                StartupCommand::AssignDigger(id) => {
                    writeln!(text, "AssignDigger {id}").expect("String formatting")
                }
                StartupCommand::AssignBasher(id) => {
                    writeln!(text, "AssignBasher {id}").expect("String formatting")
                }
                StartupCommand::AssignMiner(id) => {
                    writeln!(text, "AssignMiner {id}").expect("String formatting")
                }
                StartupCommand::AssignBuilder(id) => {
                    writeln!(text, "AssignBuilder {id}").expect("String formatting")
                }
                StartupCommand::AssignBlocker(id) => {
                    writeln!(text, "AssignBlocker {id}").expect("String formatting")
                }
                StartupCommand::AssignBomber(id) => {
                    writeln!(text, "AssignBomber {id}").expect("String formatting")
                }
                StartupCommand::AssignClimber(id) => {
                    writeln!(text, "AssignClimber {id}").expect("String formatting")
                }
                StartupCommand::AssignFloater(id) => {
                    writeln!(text, "AssignFloater {id}").expect("String formatting")
                }
                StartupCommand::AssignPointer(r) => {
                    write!(text, "AssignPointer {:?} {} ", r.skill, r.primary)
                        .expect("String formatting");
                    if let Some(id) = r.secondary {
                        writeln!(text, "{id} {}", r.right_click).expect("String formatting");
                    } else {
                        writeln!(text, "- {}", r.right_click).expect("String formatting");
                    }
                }
            },
        }
    }
    text
}

/// Parse and validate an ordered replay log, optionally bounding by total steps.
pub fn parse_replay(
    text: &str,
    steps: Option<u64>,
) -> Result<Vec<TimedInput<StartupCommand>>, Box<dyn Error>> {
    let mut result = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let words: Vec<_> = line.split_whitespace().collect();
        if words.len() < 3 {
            return Err(
                "replay line: CONTROL_STEP SEQUENCE Pause|Resume|SetReleaseRate [RATE]".into(),
            );
        }
        let control_step = words[0].parse()?;
        let sequence = words[1].parse()?;
        let command = match words[2..] {
            ["Pause"] => InputCommand::Pause,
            ["Nuke"] => InputCommand::Custom(StartupCommand::Nuke),
            ["Resume"] => InputCommand::Resume,
            ["AssignDigger", id] => InputCommand::Custom(StartupCommand::AssignDigger(id.parse()?)),
            ["AssignBasher", id] => InputCommand::Custom(StartupCommand::AssignBasher(id.parse()?)),
            ["AssignMiner", id] => InputCommand::Custom(StartupCommand::AssignMiner(id.parse()?)),
            ["AssignBuilder", id] => {
                InputCommand::Custom(StartupCommand::AssignBuilder(id.parse()?))
            }
            ["AssignFloater", id] => {
                InputCommand::Custom(StartupCommand::AssignFloater(id.parse()?))
            }
            ["AssignClimber", id] => {
                InputCommand::Custom(StartupCommand::AssignClimber(id.parse()?))
            }
            ["AssignBomber", id] => InputCommand::Custom(StartupCommand::AssignBomber(id.parse()?)),
            ["AssignBlocker", id] => {
                InputCommand::Custom(StartupCommand::AssignBlocker(id.parse()?))
            }
            ["AssignPointer", skill, primary, secondary, right_click] => {
                let skill = match skill {
                    "Climber" => AssignmentSkill::Climber,
                    "Floater" => AssignmentSkill::Floater,
                    "Bomber" => AssignmentSkill::Bomber,
                    "Blocker" => AssignmentSkill::Blocker,
                    "Builder" => AssignmentSkill::Builder,
                    "Basher" => AssignmentSkill::Basher,
                    "Miner" => AssignmentSkill::Miner,
                    "Digger" => AssignmentSkill::Digger,
                    _ => return Err("unknown pointer skill".into()),
                };
                InputCommand::Custom(StartupCommand::AssignPointer(PointerAssignment {
                    skill,
                    primary: primary.parse()?,
                    secondary: if secondary == "-" {
                        None
                    } else {
                        Some(secondary.parse()?)
                    },
                    right_click: right_click.parse()?,
                }))
            }
            ["SetReleaseRate", rate] => {
                InputCommand::Custom(StartupCommand::SetReleaseRate(rate.parse()?))
            }
            _ => return Err("unknown replay command or argument".into()),
        };
        if steps.is_some_and(|end| control_step >= end) {
            return Err("replay input outside requested run".into());
        }
        result.push(TimedInput {
            control_step,
            sequence,
            command,
        });
    }
    InputSchedule::new(&result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_and_parse_round_trip_every_command_variant() {
        let inputs = vec![
            TimedInput {
                control_step: 0,
                sequence: 0,
                command: InputCommand::Pause,
            },
            TimedInput {
                control_step: 0,
                sequence: 1,
                command: InputCommand::Resume,
            },
            TimedInput {
                control_step: 1,
                sequence: 0,
                command: InputCommand::Custom(StartupCommand::SetReleaseRate(65)),
            },
            TimedInput {
                control_step: 2,
                sequence: 0,
                command: InputCommand::Custom(StartupCommand::AssignPointer(PointerAssignment {
                    skill: AssignmentSkill::Builder,
                    primary: 3,
                    secondary: Some(1),
                    right_click: true,
                })),
            },
            TimedInput {
                control_step: 3,
                sequence: 0,
                command: InputCommand::Custom(StartupCommand::Nuke),
            },
        ];
        let text = format_inputs(&inputs);
        assert_eq!(parse_replay(&text, Some(10)).unwrap(), inputs);
    }
}
