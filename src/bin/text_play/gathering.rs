//! Exact-local gathering commands and bounded repeat admission.

use std::fmt::Write as _;

use super::{
    Session, activity,
    command::{MAX_REPEAT_COUNT, parse_index, parse_repeat_count},
    quantity::parse_decimal_grams,
    stepping::{AdmissionWatch, BatchReceipt},
    storage, view,
};
use deep_hearth::core::quantity::Mass;
use deep_hearth::labor::PlayerWork;
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::simulation::{PlayerDirectControlInput, SecondaryControlIntent};
use deep_hearth::surface::{
    PlayerSurfaceGatheringOption, SurfaceGatheringError, assess_affordable_player_gathering_mass,
    player_surface_gathering_options,
};
use deep_hearth::{AppState, Registries};

pub(super) const GATHER_STORAGE_GUIDANCE: &str = "Use 'ground' to designate open ground storage if available, then refresh 'gather' for direct staging routes (gather N max to CONTAINER), or free space with 'stash'.";

/// A single read-only assessment shared by the gathering catalog and commands.
pub(super) struct DefaultGatheringBatch {
    pub(super) suggested: Mass,
    pub(super) affordable: Result<Mass, SurfaceGatheringError>,
}

impl DefaultGatheringBatch {
    pub(super) fn assess(
        registries: &Registries,
        state: &AppState,
        option: PlayerSurfaceGatheringOption,
    ) -> Self {
        Self::assess_limit(registries, state, option, option.suggested_mass_at(state))
    }

    fn assess_limit(
        registries: &Registries,
        state: &AppState,
        option: PlayerSurfaceGatheringOption,
        suggested: Mass,
    ) -> Self {
        let affordable = if suggested.is_zero() {
            Ok(suggested)
        } else {
            assess_affordable_player_gathering_mass(registries, state, option, suggested)
        };
        Self {
            suggested,
            affordable,
        }
    }

    /// Retain the suggestion on rejection so canonical admission reports the
    /// actual blocker rather than attempting to start a zero-mass job.
    pub(super) fn request_mass(&self) -> Mass {
        match &self.affordable {
            Ok(mass) if !mass.is_zero() => *mass,
            _ => self.suggested,
        }
    }
}

struct GatheringAdmission {
    output: String,
    interrupted: bool,
}

pub(super) enum GatherBatchProgress {
    Completed,
    Interrupted { completed: bool },
    Rejected,
}

#[derive(Clone, Copy)]
enum GatheringQuantity {
    Default,
    Maximum,
    Exact(Mass),
    Total(Mass),
}

impl GatheringQuantity {
    fn resolve(
        self,
        registries: &Registries,
        state: &AppState,
        option: PlayerSurfaceGatheringOption,
    ) -> Mass {
        match self {
            Self::Exact(mass) => mass,
            Self::Total(remaining) => DefaultGatheringBatch::assess_limit(
                registries,
                state,
                option,
                remaining.min(option.maximum_mass_at(state)),
            )
            .request_mass(),
            Self::Default => {
                DefaultGatheringBatch::assess(registries, state, option).request_mass()
            }
            Self::Maximum => DefaultGatheringBatch::assess_limit(
                registries,
                state,
                option,
                option.maximum_mass_at(state),
            )
            .request_mass(),
        }
    }

    fn remaining_total(self) -> Option<Mass> {
        match self {
            Self::Total(remaining) => Some(remaining),
            _ => None,
        }
    }

    fn credit(&mut self, mass: Mass, received: bool) -> bool {
        if !received {
            return false;
        }
        if let Self::Total(remaining) = self {
            *remaining = remaining.checked_sub(mass).expect("bounded target batch");
            return remaining.is_zero();
        }
        false
    }
}

/// Parsed player intent: bind the numbered row to its physical source and
/// authored technique before any adapter-owned time advance.
pub(super) struct GatheringOrder {
    option: PlayerSurfaceGatheringOption,
    requested_mass: GatheringQuantity,
    repetitions: Option<usize>,
}

impl GatheringOrder {
    pub(super) fn resolve(
        registries: &Registries,
        state: &AppState,
        args: &[&str],
    ) -> Result<Self, String> {
        let (args, destination) = if let [rest @ .., "to", target] = args {
            let inventory =
                project_player_inventory(registries, state).map_err(|error| error.to_string())?;
            (rest, Some(storage::destination(&inventory, target)?))
        } else {
            (args, None)
        };
        let (index, requested_mass, repetitions) = parse_gathering_intent(args)?;
        if repetitions.is_some() {
            if matches!(requested_mass, GatheringQuantity::Exact(mass) | GatheringQuantity::Total(mass) if mass.is_zero())
            {
                return Err("gather quantity must be positive".to_owned());
            }
            if state.player_work().active().is_some() {
                return Err("finish the current work before starting repeated gathering".to_owned());
            }
        }
        let options = player_surface_gathering_options(registries, state)
            .map_err(|error| error.to_string())?;
        let index = parse_index(index, options.len()).map_err(|error| {
            format!("{error}; inspect 'gather' for local choices and visible resources")
        })?;
        let option =
            destination.map_or(options[index - 1], |id| options[index - 1].to_stockpile(id));
        Ok(Self {
            option,
            requested_mass,
            repetitions,
        })
    }

    pub(super) fn refresh(
        &mut self,
        registries: &Registries,
        state: &AppState,
    ) -> Result<bool, String> {
        let Some(option) = self
            .option
            .refresh(registries, state)
            .map_err(|error| error.to_string())?
        else {
            return Ok(false);
        };
        self.option = option;
        Ok(true)
    }
}

fn parse_gathering_intent<'a>(
    args: &[&'a str],
) -> Result<(&'a str, GatheringQuantity, Option<usize>), String> {
    if let [index, "total", grams] = args {
        let total = parse_decimal_grams(grams, "gather total")?;
        return Ok((
            index,
            GatheringQuantity::Total(total),
            Some(MAX_REPEAT_COUNT),
        ));
    }
    let (index, grams, count) = match args {
        [index] => (*index, None, None),
        [index, grams] => (*index, Some(*grams), None),
        [index, "repeat", count] => (*index, None, Some(*count)),
        [index, grams, "repeat", count] => (*index, Some(*grams), Some(*count)),
        _ => return Err("use gather N [grams|max] [repeat COUNT] [to CONTAINER] or gather N total GRAMS [to CONTAINER]".to_owned()),
    };
    let repetitions = count.map(parse_repeat_count).transpose()?;
    let quantity = match grams {
        None => GatheringQuantity::Default,
        Some("max") => GatheringQuantity::Maximum,
        Some(grams) => GatheringQuantity::Exact(parse_decimal_grams(grams, "gather quantity")?),
    };
    Ok((index, quantity, repetitions))
}

fn append_storage_routes(
    registries: &Registries,
    state: &AppState,
    options: &[PlayerSurfaceGatheringOption],
    output: &mut String,
) -> Result<(), String> {
    let inventory =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    if options.is_empty() || inventory.local_containers().is_empty() {
        return Ok(());
    }
    output.push_str("Direct staging (gather N [grams|max] [repeat COUNT] to CONTAINER or gather N total GRAMS to CONTAINER):\n");
    for (i, option) in options.iter().enumerate() {
        for (j, container) in inventory.local_containers().iter().enumerate() {
            let route = option.to_stockpile(container.stockpile());
            let limit = route.maximum_mass_at(state);
            if limit.is_zero() {
                continue;
            }
            let assessment = DefaultGatheringBatch::assess_limit(registries, state, route, limit);
            let status = match assessment.affordable {
                Ok(mass) if mass.is_zero() => "no affordable positive batch".to_owned(),
                Ok(mass) => format!("up to {} g now", view::grams(mass)),
                Err(error) => error.to_string(),
            };
            let _ = writeln!(output, "  gather {} max to {} | {status}", i + 1, j + 1);
        }
    }
    Ok(())
}

impl Session {
    pub(super) fn gather(&mut self, args: &[&str]) -> Result<String, String> {
        if args.is_empty() {
            let options = player_surface_gathering_options(&self.registries, &self.state)
                .map_err(|error| error.to_string())?;
            let mut output = view::gather_options(&self.registries, &self.state, &options);
            append_storage_routes(&self.registries, &self.state, &options, &mut output)?;
            return Ok(output);
        }
        let order = GatheringOrder::resolve(&self.registries, &self.state, args)?;
        self.execute_gathering_order(order)
    }

    pub(super) fn execute_gathering_order(
        &mut self,
        order: GatheringOrder,
    ) -> Result<String, String> {
        let GatheringOrder {
            option,
            requested_mass,
            repetitions,
        } = order;
        if let Some(count) = repetitions {
            return self.gather_repeated(option, requested_mass, count);
        }
        let mass = requested_mass.resolve(&self.registries, &self.state, option);
        let limit = option.maximum_mass_at(&self.state);
        if limit.is_zero() {
            return Err(format!(
                "No destination space for gathering. {GATHER_STORAGE_GUIDANCE}"
            ));
        }
        if mass.is_zero() || mass > limit {
            return Err(format!(
                "requested {} g; gather quantity must be positive and at most {} g. Refresh 'gather' for the current row, then use 'gather N max' for the largest affordable batch",
                view::grams(mass),
                view::grams(limit)
            ));
        }
        let admission = self.start_gathering(option, mass)?;
        let mut output = admission.output;
        if let Some(destination) = option.selected_destination() {
            let _ = writeln!(
                output,
                "Selected gathering destination: stockpile #{}.",
                destination.value()
            );
        }
        if admission.interrupted {
            output.push_str("Gathering command stopped after an event or changed condition.\n");
        }
        output.push_str(&view::status(&self.registries, &self.state));
        Ok(output)
    }

    /// Automatic physical pickup precedes secondary use within one control
    /// frame. It can invalidate a previously listed gather option even though
    /// the intended rooted source has not changed. Reproject only the *same*
    /// source and method after that real pickup; never retarget by row number
    /// or weaken the surface owner's stale-revision admission.
    fn start_gathering(
        &mut self,
        original: PlayerSurfaceGatheringOption,
        mass: Mass,
    ) -> Result<GatheringAdmission, String> {
        let mut output = String::new();
        let mut option = original;
        for _ in 0..8 {
            let watch = AdmissionWatch::capture(self);
            let mut frame = String::new();
            let report = self.step(
                PlayerDirectControlInput::NEUTRAL
                    .with_secondary(SecondaryControlIntent::gather_surface_option(option, mass)),
                &mut frame,
            )?;
            let interrupted = report.interrupts_gathering_admission()
                || watch.changed(self, report.gathering_retry_pickup(), &mut frame)?;
            if interrupted || !report.stale_gathering_option {
                output.push_str(&frame);
                return Ok(GatheringAdmission {
                    output,
                    interrupted,
                });
            }
            // Preserve actual pickups and events, but not the provisional
            // stale-option rejection that the adapter is about to recover.
            for line in frame.lines().filter(|line| !line.starts_with("Use: ")) {
                let _ = writeln!(output, "{line}");
            }
            let refreshed = original
                .refresh(&self.registries, &self.state)
                .map_err(|error| error.to_string())?;
            match refreshed {
                Some(next) if mass <= next.maximum_mass_at(&self.state) => {
                    option = next;
                }
                _ => {
                    output.push_str("Gathering stopped: the original source or destination space changed after a nearby pickup.\n");
                    return Ok(GatheringAdmission {
                        output,
                        interrupted: false,
                    });
                }
            }
        }
        output.push_str(
            "Gathering stopped: nearby pickups kept changing the original source selection.\n",
        );
        Ok(GatheringAdmission {
            output,
            interrupted: false,
        })
    }

    /// Admit and watch one exact batch through the same physical work used by
    /// repeated gathering and explicit player-directed source shuttles.
    pub(super) fn complete_gathering_batch(
        &mut self,
        option: PlayerSurfaceGatheringOption,
        mass: Mass,
        output: &mut String,
    ) -> Result<GatherBatchProgress, String> {
        let admission = self.start_gathering(option, mass)?;
        output.push_str(&admission.output);
        if admission.interrupted {
            return Ok(GatherBatchProgress::Interrupted { completed: false });
        }
        if !matches!(
            self.state.player_work().active(),
            Some(PlayerWork::SurfaceGathering { .. })
        ) {
            return Ok(GatherBatchProgress::Rejected);
        }
        let wait = activity::remaining_work_control_ticks(&self.state)
            .ok_or("gathering started without a scheduled completion")?
            .min(activity::COMPLETION_WAIT_LIMIT);
        let (received, interrupted) =
            self.await_batch(BatchReceipt::Gathered(option.resource()), wait, output)?;
        if received && !interrupted {
            Ok(GatherBatchProgress::Completed)
        } else {
            Ok(GatherBatchProgress::Interrupted {
                completed: received,
            })
        }
    }

    /// Repeat exact-local hand gathering without skipping any authoritative work
    /// or retargeting an indexed choice when a source is exhausted. A visible
    /// interruption leaves the active job for the player to resume explicitly.
    fn gather_repeated(
        &mut self,
        original: PlayerSurfaceGatheringOption,
        mut requested_mass: GatheringQuantity,
        count: usize,
    ) -> Result<String, String> {
        let mut output = String::new();
        let mut completed = 0;
        let target = requested_mass.remaining_total();
        for _ in 0..count {
            let Some(option) = original
                .refresh(&self.registries, &self.state)
                .map_err(|error| error.to_string())?
            else {
                let _ = writeln!(
                    output,
                    "Gather repeat: source depleted after {completed} batches."
                );
                break;
            };
            let mass = requested_mass.resolve(&self.registries, &self.state, option);
            let limit = option.maximum_mass_at(&self.state);
            if limit.is_zero() {
                if completed == 0 {
                    return Err(format!(
                        "No destination space for gathering. {GATHER_STORAGE_GUIDANCE}"
                    ));
                }
                let _ = writeln!(
                    output,
                    "Gather repeat: no destination space after {completed} completed batches. {GATHER_STORAGE_GUIDANCE}"
                );
                break;
            }
            if mass.is_zero() || mass > limit {
                if completed == 0 {
                    return Err(format!(
                        "requested {} g; gather quantity must be positive and at most {} g. Refresh 'gather' for the current row, then use 'gather N max' for the largest affordable batch",
                        view::grams(mass),
                        view::grams(limit)
                    ));
                }
                let space = if original.selected_destination().is_some() {
                    "destination space"
                } else {
                    "carrying space"
                };
                let _ = writeln!(
                    output,
                    "Gather repeat: insufficient remaining source or {space} after {completed} batches. Refresh 'gather' and use 'gather N max' with the same destination, if available."
                );
                break;
            }
            match self.complete_gathering_batch(option, mass, &mut output)? {
                GatherBatchProgress::Completed => {
                    completed += 1;
                    if requested_mass.credit(mass, true) {
                        break;
                    }
                }
                GatherBatchProgress::Interrupted {
                    completed: received,
                } => {
                    completed += usize::from(received);
                    requested_mass.credit(mass, received);
                    let _ = writeln!(
                        output,
                        "Gather repeat: interrupted after {completed} completed batches."
                    );
                    break;
                }
                GatherBatchProgress::Rejected => {
                    let _ = writeln!(
                        output,
                        "Gather repeat: admission rejected after {completed} completed batches."
                    );
                    break;
                }
            }
        }
        let _ = writeln!(output, "Gather repeat: {completed} batches completed.");
        if let (Some(target), Some(remaining)) = (target, requested_mass.remaining_total()) {
            let collected = target
                .checked_sub(remaining)
                .expect("bounded target receipt");
            let _ = writeln!(
                output,
                "Gather total: {} of {} g collected ({} g remaining).",
                view::grams(collected),
                view::grams(target),
                view::grams(remaining)
            );
        }
        output.push_str(&view::look(&self.registries, &self.state, None));
        Ok(output)
    }
}
