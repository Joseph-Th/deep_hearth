//! Bounded repeated terrain cuts. Each batch separately authorizes current
//! tool condition, physical reserves, target mass, and output custody.

use std::fmt::Write as _;

use super::{BatchReceipt, Session, view};
use deep_hearth::core::quantity::Mass;
use deep_hearth::inventory::StockpileId;
use deep_hearth::labor::BlockExcavationWork;
use deep_hearth::material::{CommodityKey, MaterialComposition};
use deep_hearth::simulation::{
    validate_pointed_terrain_excavation, validate_pointed_terrain_excavation_limited,
    validate_pointed_terrain_excavation_to,
};
use deep_hearth::spatial::{ViewDirection, VoxelCoord};
use deep_hearth::world::{ValidatedPlayerBlockExcavationStart, aim_player_at_voxel};

fn excavation_plan(
    session: &Session,
    aim: ViewDirection,
    destination: Option<StockpileId>,
    limit: Option<Mass>,
) -> Result<ValidatedPlayerBlockExcavationStart, String> {
    if session.state.logistics().has_pending_direct_action() {
        return Err("finish the queued interaction before repeating excavation".to_owned());
    }
    let registries = &session.registries;
    let state = &session.state;
    match (limit, destination) {
        (Some(mass), _) => {
            validate_pointed_terrain_excavation_limited(registries, state, aim, destination, mass)
        }
        (None, Some(id)) => validate_pointed_terrain_excavation_to(registries, state, aim, id),
        (None, None) => validate_pointed_terrain_excavation(registries, state, aim),
    }
    .map_err(|error| error.to_string())?
    .ok_or(
        "repeat break requires a terrain target; use ordinary break for trees and structures"
            .to_owned(),
    )
}

fn same_target(original: BlockExcavationWork, next: BlockExcavationWork) -> bool {
    original.target() == next.target()
        && original.state() == next.state()
        && original.equipment() == next.equipment()
}

struct CutSeries {
    aim: ViewDirection,
    destination: Option<StockpileId>,
    count: u64,
    limit: Option<Mass>,
}

#[derive(Default)]
struct CutProgress {
    mass: Mass,
    completed: u64,
    cleared: bool,
    stopped: bool,
}

impl CutSeries {
    fn next(
        &self,
        session: &Session,
        collected: Mass,
    ) -> Result<ValidatedPlayerBlockExcavationStart, String> {
        excavation_plan(
            session,
            self.aim,
            self.destination,
            self.limit.map(|limit| {
                limit
                    .checked_sub(collected)
                    .expect("bounded excavation mass")
            }),
        )
    }

    fn run(
        &self,
        session: &mut Session,
        mut next: ValidatedPlayerBlockExcavationStart,
        output: &mut String,
    ) -> Result<CutProgress, String> {
        let original = next.work();
        let mut progress = CutProgress::default();
        for index in 0..self.count {
            let work = next.work();
            let _ = writeln!(
                output,
                "Excavation started: {} g.",
                view::grams(work.excavated_mass())
            );
            let started = next
                .commit(&mut session.state)
                .map_err(|error| error.to_string())?;
            let wait = work
                .duration_control_ticks()
                .expect("authorized duration")
                .min(crate::text_play::activity::COMPLETION_WAIT_LIMIT);
            let (received, interrupted) =
                session.await_batch(BatchReceipt::Excavated(started.target()), wait, output)?;
            if received {
                progress.completed += 1;
                progress.mass = progress
                    .mass
                    .checked_add(work.excavated_mass())
                    .expect("one original block bounds extracted mass");
                progress.cleared = work.excavated_mass() == work.source_mass_before();
            }
            if !received || interrupted {
                output.push_str("Excavation repeat interrupted by work or a condition change.\n");
                progress.stopped = true;
                break;
            }
            if progress.cleared {
                output.push_str("Excavation repeat: the original block has been cleared.\n");
                break;
            }
            if self.limit == Some(progress.mass) || index + 1 == self.count {
                break;
            }
            next = match self.next(session, progress.mass) {
                Ok(plan) if same_target(original, plan.work()) => plan,
                Ok(_) => {
                    output.push_str("Excavation repeat: original target or held tool changed.\n");
                    progress.stopped = true;
                    break;
                }
                Err(error) => {
                    let _ = writeln!(output, "Excavation repeat stopped: {error}");
                    progress.stopped = true;
                    break;
                }
            };
        }
        let _ = writeln!(
            output,
            "Excavation repeat: {} batches completed.",
            progress.completed
        );
        Ok(progress)
    }
}

impl Session {
    pub(in crate::text_play) fn repeat_excavation(
        &mut self,
        aim: ViewDirection,
        count: u64,
        destination: Option<StockpileId>,
        limit: Option<Mass>,
    ) -> Result<String, String> {
        let series = CutSeries {
            aim,
            destination,
            count,
            limit,
        };
        let first = series.next(self, Mass::ZERO)?;
        let mut output = String::new();
        let progress = series.run(self, first, &mut output)?;
        if let Some(limit) = limit {
            let _ = writeln!(
                output,
                "Excavation: {} of {} g settled.",
                view::grams(progress.mass),
                view::grams(limit)
            );
            if progress.mass < limit && !progress.stopped && !progress.cleared {
                output.push_str("Excavation stopped at its batch limit.\n");
            }
        }
        output.push_str(&view::look(&self.registries, &self.state, Some(aim)));
        Ok(output)
    }
}

/// Retain the one pointed solid block and held tool across explicit pack
/// shuttles. Every return rechecks the actual ray and the canonical work plan.
pub(in crate::text_play) struct QuarryOrder {
    original: BlockExcavationWork,
    commodity: CommodityKey,
    composition: MaterialComposition,
}

impl QuarryOrder {
    pub(in crate::text_play) fn resolve(
        session: &Session,
        target: VoxelCoord,
        pack: StockpileId,
        limit: Mass,
    ) -> Result<Self, String> {
        let aim = aim_player_at_voxel(&session.registries, &session.state, target)
            .map_err(|e| e.to_string())?;
        let work = excavation_plan(session, aim, Some(pack), Some(limit))?.work();
        if work.target() != target {
            return Err(
                "the selected quarry cell is not the first reachable terrain target".to_owned(),
            );
        }
        let definition = session
            .registries
            .world()
            .block_for_state(work.state())
            .and_then(|block| block.excavation())
            .expect("authorized excavation definition");
        Ok(Self {
            original: work,
            commodity: definition.fragmented_commodity(),
            composition: definition.composition(),
        })
    }

    pub(in crate::text_play) fn commodity(&self) -> CommodityKey {
        self.commodity
    }

    pub(in crate::text_play) fn composition(&self) -> &MaterialComposition {
        &self.composition
    }

    pub(in crate::text_play) fn source_mass(&self) -> Mass {
        self.original.source_mass_before()
    }

    pub(in crate::text_play) fn load(
        &self,
        session: &mut Session,
        pack: StockpileId,
        limit: Mass,
        count: u64,
        out: &mut String,
    ) -> Result<(Mass, bool), String> {
        let aim = aim_player_at_voxel(&session.registries, &session.state, self.original.target())
            .map_err(|e| e.to_string())?;
        let series = CutSeries {
            aim,
            destination: Some(pack),
            count,
            limit: Some(limit),
        };
        let first = series.next(session, Mass::ZERO)?;
        if !same_target(self.original, first.work()) {
            return Err("original quarry target or held tool changed".to_owned());
        }
        let progress = series.run(session, first, out)?;
        if progress.stopped {
            return Err(
                "quarrying interrupted; inspect active work and pack before continuing".to_owned(),
            );
        }
        if progress.mass.is_zero() {
            return Err("quarrying settled no positive load".to_owned());
        }
        if progress.mass < limit {
            let _ = writeln!(
                out,
                "Quarry load ended at {} of {} g (block cleared or batch bound).",
                view::grams(progress.mass),
                view::grams(limit)
            );
        }
        Ok((progress.mass, progress.cleared))
    }
}
