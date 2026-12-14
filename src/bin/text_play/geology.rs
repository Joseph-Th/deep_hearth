//! Acquired geological knowledge, field survey, and evidence-bound extraction.

use std::fmt::Write as _;

use super::{Session, activity, equipment, quantity, stepping, view};
use deep_hearth::geology::{
    FieldProspectingRequest, GeologicalEvidenceConsistency, GeologicalKnowledgeAssessment,
    PlayerProspectingInstrumentOption, assess_geological_knowledge, build_geological_knowledge_map,
    player_prospecting_options, validate_start_field_prospecting,
};
use deep_hearth::labor::ProspectingMethodId;
use deep_hearth::logistics::{
    PlayerInventoryProjection, project_player_inventory, validate_pickup_equipment,
};
use deep_hearth::material::MaterialId;
use deep_hearth::mining::{
    MiningMethodId, MiningTargetRequest, MiningTargetResolutionError, PlayerMiningChoice,
    player_mining_choices, player_mining_choices_to, resolve_mining_target, validate_start_mining,
};
use deep_hearth::spatial::{VoxelBounds, VoxelCoord};
use deep_hearth::{AppState, Registries};

fn region(state: &AppState, width: usize) -> Result<VoxelBounds, String> {
    let player = state
        .logistics()
        .player()
        .ok_or("no admitted player".to_owned())?;
    region_at(player.position(), width)
}

fn region_at(here: VoxelCoord, width: usize) -> Result<VoxelBounds, String> {
    if !(1..=4).contains(&width) {
        return Err("survey width must be 1-4 voxels".to_owned());
    }
    let width = i64::try_from(width).map_err(|_| "survey width overflow")?;
    let end = VoxelCoord::new(
        here.x()
            .checked_add(width)
            .ok_or("survey coordinate overflow")?,
        here.y()
            .checked_add(1)
            .ok_or("survey coordinate overflow")?,
        here.z()
            .checked_add(width)
            .ok_or("survey coordinate overflow")?,
    );
    VoxelBounds::new(here, end).map_err(|error| error.to_string())
}

fn material_name(registries: &Registries, id: MaterialId) -> &str {
    registries
        .materials()
        .get_material(id)
        .map_or("unidentified material", |definition| definition.name())
}

/// Consume the longest exact authored name (or one numeric ID), leaving the
/// action-specific operands untouched. In particular, "iron sulfide (FeS)"
/// must not be reinterpreted as elemental iron followed by invalid operands.
fn parse_material<'a>(
    registries: &Registries,
    args: &'a [&'a str],
) -> Result<(MaterialId, &'a [&'a str]), String> {
    let Some((&first, rest)) = args.split_first() else {
        return Err("expected a geological material name or ID".to_owned());
    };
    if let Ok(value) = first.parse::<u32>()
        && value != 0
    {
        let id = MaterialId::new(value);
        if registries.materials().get_material(id).is_some() {
            return Ok((id, rest));
        }
    }
    registries
        .materials()
        .definitions()
        .filter_map(|definition| {
            let words = definition.name().split_ascii_whitespace();
            let count = words.clone().count();
            (args.len() >= count
                && words
                    .zip(args)
                    .all(|(word, arg)| word.eq_ignore_ascii_case(arg)))
            .then_some((count, definition.id()))
        })
        .max_by_key(|(count, _)| *count)
        .map(|(count, id)| (id, &args[count..]))
        .ok_or_else(|| {
            format!("unknown geological material '{first}'; use an authored material name or ID")
        })
}

fn carried_equipment(
    registries: &Registries,
    state: &AppState,
    index: usize,
) -> Result<deep_hearth::equipment::EquipmentId, String> {
    project_player_inventory(registries, state)
        .map_err(|error| error.to_string())?
        .equipment()
        .get(index.checked_sub(1).ok_or("equipment indices begin at 1")?)
        .map(|item| item.equipment())
        .ok_or("no carried equipment at that index".to_owned())
}

pub fn catalog(registries: &Registries, state: &AppState, width: usize) -> Result<String, String> {
    let region = region(state, width)?;
    let methods =
        player_prospecting_options(registries, state, region).map_err(|error| error.to_string())?;
    let mut output = format!(
        "Field surveys for current {} x {} voxel region (prospect MATERIAL METHOD [width] [with TOOL | at STATION]):\n",
        width, width,
    );
    // Equipment is read from one inventory projection for the entire catalogue.
    // Multiple survey methods must not rebuild identical carried-stack views.
    let mut carried = None;
    let mut stationary = None;
    for option in methods {
        let _ = write!(
            output,
            "  {}. {:?} | {} | {} | +/- {} ppm",
            option.method().value(),
            option.evidence(),
            match option.spatial_resolution() {
                deep_hearth::labor::ProspectingSpatialResolution::PerVoxel => "per voxel",
                deep_hearth::labor::ProspectingSpatialResolution::AggregateRegion => "aggregate",
            },
            view::runway_label(Some(option.duration().value())),
            option.abundance_uncertainty_ppm(),
        );
        append_survey_precision(&mut output, &option);
        if option.requires_equipment() {
            let accepted = option
                .accepted_instrument_definitions()
                .iter()
                .filter_map(|id| registries.equipment().get_equipment(*id))
                .map(|definition| definition.name())
                .collect::<Vec<_>>()
                .join(" / ");
            let _ = write!(output, " | requires {accepted}");
            if option.instruments().is_empty() {
                append_missing_survey_instrument(&mut output, registries, &option);
            } else {
                if carried.is_none() {
                    carried = Some(
                        project_player_inventory(registries, state)
                            .map_err(|error| error.to_string())?,
                    );
                }
                let inventory = carried
                    .as_ref()
                    .expect("carried inventory was just projected");
                for instrument in option.instruments() {
                    append_survey_instrument(
                        &mut output,
                        registries,
                        state,
                        inventory,
                        &mut stationary,
                        *instrument,
                    );
                }
            }
        } else {
            output.push_str(" | by hand");
        }
        output.push('\n');
    }
    output.push_str("Smaller uncertainty and resolution values give finer evidence. Hardness and surveyed mass require a positive finding; aggregate multi-voxel evidence may need a separate exact-local survey before mining. Inspect 'gear' for construction requirements or service.\n");
    Ok(output)
}

fn append_survey_precision(
    output: &mut String,
    option: &deep_hearth::geology::PlayerProspectingOption,
) {
    let maximum = option.maximum_region_voxels();
    let unit = if maximum == 1 { "voxel" } else { "voxels" };
    let _ = write!(output, " | up to {maximum} {unit}");
    if let Some(hardness) = option.excavation_hardness_resolution() {
        let _ = write!(output, " | hardness resolution {} Pa", hardness.pascals());
    }
    if let Some(mass) = option.resource_mass_resolution() {
        let _ = write!(
            output,
            " | surveyed mass resolution {} g",
            view::grams(mass)
        );
    }
}

fn append_missing_survey_instrument(
    output: &mut String,
    registries: &Registries,
    option: &deep_hearth::geology::PlayerProspectingOption,
) {
    output.push_str(" (none usable here)");
    let choices = super::infrastructure::equipment_acquisition_choices(
        registries,
        option.accepted_instrument_definitions(),
    );
    if !choices.is_empty() {
        let _ = write!(output, " | construction: {choices}");
    }
}

fn append_survey_instrument(
    output: &mut String,
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    stationary: &mut Option<Vec<deep_hearth::equipment::EquipmentId>>,
    instrument: PlayerProspectingInstrumentOption,
) {
    let condition = instrument.condition().parts_per_million() / 10_000;
    let after = instrument.condition_after().parts_per_million() / 10_000;
    if let Some(index) = inventory
        .equipment()
        .iter()
        .position(|item| item.equipment() == instrument.equipment())
    {
        let _ = write!(
            output,
            " | with {} (condition {condition}% -> {after}%)",
            index + 1
        );
    } else if let Some(index) = stationary
        .get_or_insert_with(|| equipment::local_stationary(state))
        .iter()
        .position(|id| *id == instrument.equipment())
    {
        let _ = write!(
            output,
            " | at {} (condition {condition}% -> {after}%)",
            index + 1
        );
        match validate_pickup_equipment(registries, state, instrument.equipment()) {
            Ok(_) => {
                let _ = write!(
                    output,
                    " | take {} (then use carried tool index; condition {condition}% -> {after}%)",
                    index + 1
                );
            }
            Err(error) => {
                let _ = write!(
                    output,
                    " | local gear {} (pickup blocked: {error})",
                    index + 1
                );
            }
        }
    }
}

pub fn start(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    resolve_survey_order(registries, state, args)?.start(registries, state)
}

pub(super) struct SurveyOrder {
    request: FieldProspectingRequest,
    width: usize,
}

const SURVEY_USAGE: &str = "usage: prospect MATERIAL METHOD [width] [with TOOL | at STATION]";

pub(super) fn resolve_survey_order(
    registries: &Registries,
    state: &AppState,
    args: &[&str],
) -> Result<SurveyOrder, String> {
    if args.len() < 2 {
        return Err(SURVEY_USAGE.to_owned());
    }
    let (material, remaining) = parse_material(registries, args)?;
    let Some((&method, remaining)) = remaining.split_first() else {
        return Err(SURVEY_USAGE.to_owned());
    };
    let method = method
        .parse::<u32>()
        .map_err(|_| "prospecting method must be a positive ID")?;
    if method == 0 {
        return Err("prospecting method IDs begin at 1".to_owned());
    }
    let mut width = 1;
    let mut instrument = None;
    let mut remaining = remaining;
    if let Some(first) = remaining.first()
        && !matches!(*first, "with" | "at")
    {
        width = first
            .parse()
            .map_err(|_| "survey width must be an integer")?;
        remaining = &remaining[1..];
    }
    if !remaining.is_empty() {
        let [selector, text] = remaining else {
            return Err(SURVEY_USAGE.to_owned());
        };
        let index = text
            .parse::<usize>()
            .map_err(|_| "instrument must be a numbered carried tool or local station")?;
        instrument = Some(match *selector {
            "with" => carried_equipment(registries, state, index)?,
            "at" => *equipment::local_stationary(state)
                .get(index.checked_sub(1).ok_or("equipment indices begin at 1")?)
                .ok_or("no stationary equipment at that local index")?,
            _ => return Err(SURVEY_USAGE.to_owned()),
        });
    }
    let region = region(state, width)?;
    let method = ProspectingMethodId::new(method);
    let request = instrument.map_or_else(
        || FieldProspectingRequest::new(method, region, material),
        |id| FieldProspectingRequest::new_with_equipment(method, region, material, id),
    );
    Ok(SurveyOrder { request, width })
}

impl SurveyOrder {
    pub(super) fn start(
        self,
        registries: &Registries,
        state: &mut AppState,
    ) -> Result<String, String> {
        let Self { request, width } = self;
        let method = request.method();
        let material = request.material();
        let validated = validate_start_field_prospecting(registries, state, request)
            .map_err(super::errors::work_start_error)?;
        let duration = validated.work().completes_at().value() - state.tick().value();
        let evidence = registries
            .labor()
            .get_prospecting(method)
            .ok_or("unknown prospecting method")?
            .evidence();
        validated.commit(state).map_err(|error| error.to_string())?;
        Ok(format!(
            "Started {evidence:?} of {} across {} x {} voxels; scheduled for {}. Use 'wait work', then 'knowledge'.\n",
            material_name(registries, material),
            width,
            width,
            view::runway_label(Some(duration)),
        ))
    }
}

pub(super) fn knowledge_command(
    registries: &Registries,
    state: &AppState,
    args: &[&str],
) -> Result<String, String> {
    fn number(value: Option<&&str>) -> Result<usize, String> {
        value.map_or(Ok(1), |value| {
            value
                .parse::<usize>()
                .map_err(|_| "knowledge width or page must be a number".to_owned())
        })
    }
    match args {
        ["sites"] | ["sites", _] => knowledge_sites(registries, state, number(args.get(1))?),
        ["at", x, y, z] | ["at", x, y, z, _] => knowledge_at(
            registries,
            state,
            super::command::parse_voxel(x, y, z)?,
            number(args.get(4))?,
        ),
        [] | [_] => knowledge(registries, state, number(args.first())?),
        _ => Err(
            "usage: knowledge [width] | knowledge sites [PAGE] | knowledge at X Y Z [width]"
                .to_owned(),
        ),
    }
}

fn knowledge(registries: &Registries, state: &AppState, width: usize) -> Result<String, String> {
    let bounds = region(state, width)?;
    let output = format!(
        "Acquired geological evidence in current {} x {} region:\n",
        width, width
    );
    Ok(knowledge_region(
        registries,
        state,
        bounds,
        output,
        width > 1,
    ))
}

fn knowledge_at(
    registries: &Registries,
    state: &AppState,
    at: VoxelCoord,
    width: usize,
) -> Result<String, String> {
    let bounds = region_at(at, width)?;
    let output = format!(
        "Recorded geological evidence at ({},{},{}) in {} x {} region (no remote survey or mining):\n",
        at.x(),
        at.y(),
        at.z(),
        width,
        width
    );
    Ok(knowledge_region(registries, state, bounds, output, true))
}

fn knowledge_region(
    registries: &Registries,
    state: &AppState,
    region: VoxelBounds,
    mut output: String,
    show_samples: bool,
) -> String {
    let map = build_geological_knowledge_map(state.geological_knowledge(), region);
    if map.assessments().is_empty() {
        output.push_str("  (none acquired; survey by prospecting)\n");
    }
    for assessment in map.assessments() {
        output.push_str("  ");
        append_knowledge_summary(&mut output, registries, assessment);
        output.push('\n');
        if show_samples || assessment.observations().len() > 1 {
            append_observation_details(
                &mut output,
                state,
                assessment.material(),
                assessment.observations(),
            );
        }
    }
    output.push_str("Estimates are historical acquired measurements, not exact live reserves. Use 'knowledge sites' for previously surveyed locations.\n");
    output
}

fn append_knowledge_summary(
    output: &mut String,
    registries: &Registries,
    assessment: &GeologicalKnowledgeAssessment,
) {
    let _ = write!(
        output,
        "{} | {} observations | ",
        material_name(registries, assessment.material()),
        assessment.observations().len(),
    );
    match assessment.consistency() {
        GeologicalEvidenceConsistency::NoEvidence => output.push_str("no evidence"),
        GeologicalEvidenceConsistency::SpatiallyIncomparable => {
            output.push_str("different survey footprints; no single shared locality")
        }
        GeologicalEvidenceConsistency::Conflicting { .. } => {
            output.push_str("conflicting measurements; inspect recorded samples")
        }
        GeologicalEvidenceConsistency::Compatible {
            lower_ppm,
            upper_ppm,
        } => {
            let _ = write!(output, "abundance {lower_ppm}..{upper_ppm} ppm");
        }
    }
    if let Some(hardness) = assessment.excavation_hardness() {
        let _ = write!(
            output,
            " | hardness {}..{} MPa",
            hardness.lower().pascals() / 1_000_000,
            hardness.upper().pascals() / 1_000_000
        );
    }
    if let Some(scale) = assessment.resource_mass() {
        let _ = write!(
            output,
            " | surveyed mass {}..{} g",
            view::grams(scale.lower()),
            view::grams(scale.upper())
        );
    }
}

/// The journal reads only durable acquired observations. Group repeated surveys
/// by their original footprints, never by live deposits or nearby world state.
fn knowledge_sites(
    registries: &Registries,
    state: &AppState,
    page: usize,
) -> Result<String, String> {
    const PAGE_SIZE: usize = 20;
    let knowledge = state.geological_knowledge();
    let sites: std::collections::BTreeSet<_> = knowledge
        .observations()
        .flat_map(|sample| {
            let bounds = sample.region();
            sample
                .findings()
                .iter()
                .map(move |finding| (bounds.min(), bounds.max_exclusive(), finding.material()))
        })
        .collect();
    let pages = sites.len().div_ceil(PAGE_SIZE).max(1);
    if !(1..=pages).contains(&page) {
        return Err(format!("knowledge sites page must be 1-{pages}"));
    }
    let mut output = format!(
        "Geological field journal: {} surveyed footprint/material entries | page {page}/{pages}\n",
        sites.len()
    );
    for (start, end, material) in sites
        .into_iter()
        .skip((page - 1) * PAGE_SIZE)
        .take(PAGE_SIZE)
    {
        let bounds = VoxelBounds::new(start, end).expect("acquired observation bounds");
        let assessment = assess_geological_knowledge(knowledge, bounds, material);
        let (x, y, z) = (start.x(), start.y(), start.z());
        let _ = write!(output, "  ({x},{y},{z})");
        if end.x() != x + 1 || end.y() != y + 1 || end.z() != z + 1 {
            let _ = write!(
                output,
                " to ({},{},{}) exclusive (regional footprint)",
                end.x(),
                end.y(),
                end.z()
            );
        }
        output.push_str(" | ");
        append_knowledge_summary(&mut output, registries, &assessment);
        let _ = writeln!(output, " | approach with 'trek toward {x} {y} {z}'");
    }
    if pages > 1 {
        output.push_str("Use 'knowledge sites PAGE' for other pages.\n");
    }
    output.push_str("Historical evidence only; no live reserves, remote access or route guarantee. Reassess at the site before extracting. Use 'knowledge at X Y Z [width]' to inspect recorded samples.\n");
    Ok(output)
}

fn append_observation_details(
    output: &mut String,
    state: &AppState,
    material: MaterialId,
    ids: &[deep_hearth::geology::GeologicalObservationId],
) {
    // Assessments already supply matching observation IDs in ascending order.
    // Resolve only those records instead of rescanning every historical survey
    // for each material represented in the current local knowledge view.
    for &id in ids {
        let observation = state
            .geological_knowledge()
            .get_observation(id)
            .expect("knowledge assessment references a current acquired observation");
        let finding = observation
            .finding(material)
            .expect("knowledge assessment references a finding for its material");
        let bounds = observation.region();
        let start = bounds.min();
        let end = bounds.max_exclusive();
        let footprint =
            if end.x() == start.x() + 1 && end.y() == start.y() + 1 && end.z() == start.z() + 1 {
                format!("voxel ({},{},{})", start.x(), start.y(), start.z())
            } else {
                format!(
                    "region ({},{},{}) to ({},{},{}) exclusive",
                    start.x(),
                    start.y(),
                    start.z(),
                    end.x(),
                    end.y(),
                    end.z(),
                )
            };
        let _ = write!(
            output,
            "    Sample #{}: {footprint} | {:?} | {}..{} ppm",
            observation.id().value(),
            observation.evidence(),
            finding.lower_ppm(),
            finding.upper_ppm(),
        );
        if let Some(hardness) = observation.excavation_hardness() {
            let _ = write!(
                output,
                " | hardness {}..{} MPa",
                hardness.lower().pascals() / 1_000_000,
                hardness.upper().pascals() / 1_000_000,
            );
        }
        if let Some(resource) = observation.resource_mass() {
            let _ = write!(
                output,
                " | sampled mass {}..{} g",
                super::view::grams(resource.lower()),
                super::view::grams(resource.upper()),
            );
        }
        let _ = writeln!(
            output,
            " | observed at tick {}",
            observation.observed_at().value()
        );
    }
}
fn target_blocker(
    registries: &Registries,
    state: &AppState,
    region: VoxelBounds,
    material: MaterialId,
    error: MiningTargetResolutionError,
) -> String {
    let name = material_name(registries, material);
    match error {
        MiningTargetResolutionError::NoEvidence { .. } => {
            let mut report = format!(
                "No acquired evidence for {name} here. Inspect 'surveys' and prospect a visible clue. A survey may yield no target."
            );
            append_refinement_guidance(&mut report, registries, state, region, material);
            report
        }
        MiningTargetResolutionError::SpatiallyIncomparableEvidence { .. } => format!(
            "Acquired {name} evidence covers disjoint localities. Inspect 'knowledge' and survey the intended site."
        ),
        MiningTargetResolutionError::ConflictingEvidence {
            highest_lower_ppm,
            lowest_upper_ppm,
            ..
        } => format!(
            "Acquired {name} measurements conflict ({highest_lower_ppm} and {lowest_upper_ppm} ppm). Inspect 'knowledge' for the recorded samples."
        ),
        MiningTargetResolutionError::EvidenceRulesOutMaterial { .. } => {
            format!("Acquired evidence rules out {name} here. Look for another visible clue.")
        }
        MiningTargetResolutionError::EvidenceInsufficientToResolveTarget { .. } => {
            let mut report = format!(
                "Acquired evidence for {name} does not yet resolve a unique extraction target. Inspect 'knowledge' and 'surveys'; mining needs a positive lower abundance bound localized to one voxel. Try a width-1 survey with smaller abundance uncertainty; this may still yield no target."
            );
            append_refinement_guidance(&mut report, registries, state, region, material);
            report
        }
    }
}

/// Guide the player from a local clue to acquisition or use of existing evidence.
pub(super) fn append_local_survey_guidance(
    output: &mut String,
    registries: &Registries,
    state: &AppState,
    material: MaterialId,
) {
    if let Ok(region) = region(state, 1) {
        let map = build_geological_knowledge_map(state.geological_knowledge(), region);
        if map
            .assessments()
            .iter()
            .any(|assessment| assessment.material() == material)
        {
            output.push_str(" Acquired evidence here: inspect 'knowledge' and 'mine'.");
        } else {
            output.push_str(" A survey may yield no mining target.");
            append_refinement_guidance(output, registries, state, region, material);
        }
    }
}

/// Nominal exact-local alternatives from the same public survey projection as
/// the surveys catalog. Never sample the deposit to choose a recommendation.
fn append_refinement_guidance(
    output: &mut String,
    registries: &Registries,
    state: &AppState,
    region: VoxelBounds,
    material: MaterialId,
) {
    let Ok(options) = player_prospecting_options(registries, state, region) else {
        return;
    };
    let precision = |option: &&deep_hearth::geology::PlayerProspectingOption| {
        (
            option.abundance_uncertainty_ppm(),
            option.duration().value(),
        )
    };
    let name = material_name(registries, material);
    if let Some(hand) = options
        .iter()
        .filter(|option| !option.requires_equipment())
        .min_by_key(precision)
    {
        let _ = write!(
            output,
            " Finest nominal hand survey: 'begin prospect {name} {}' (+/- {} ppm, {}).",
            hand.method().value(),
            hand.abundance_uncertainty_ppm(),
            view::runway_label(Some(hand.duration().value())),
        );
    }
    let Some(instrumented) = options
        .iter()
        .filter(|option| option.requires_equipment() && !option.instruments().is_empty())
        .min_by_key(precision)
    else {
        return;
    };
    let _ = write!(
        output,
        " Finest nominal survey with usable equipment: method {} (+/- {} ppm, {}); see 'surveys' for its current tool or station index.",
        instrumented.method().value(),
        instrumented.abundance_uncertainty_ppm(),
        view::runway_label(Some(instrumented.duration().value())),
    );
}

/// Nominal tool pickup and construction routes, not a prediction of extraction admission.
fn append_mining_tool_acquisition(output: &mut String, registries: &Registries, state: &AppState) {
    for (index, id) in equipment::local_stationary(state).into_iter().enumerate() {
        let Some(record) = state.equipment().get_equipment(id) else {
            continue;
        };
        let Some(definition) = registries.equipment().get_equipment(record.definition()) else {
            continue;
        };
        if !registries
            .mining()
            .definitions()
            .any(|method| method.supports_nominal_portable_provider(definition))
        {
            continue;
        }
        let pickup = validate_pickup_equipment(registries, state, id);
        let status =
            pickup.map_or_else(|error| format!("blocked: {error}"), |_| "ready".to_owned());
        let _ = writeln!(
            output,
            "    Local nominal mining tool: {} | take {}: {status} (mining admission still depends on the site and tool)",
            definition.name(),
            index + 1
        );
    }
    for method in registries.mining().definitions() {
        let providers = registries
            .equipment()
            .definitions()
            .filter(|definition| method.supports_nominal_portable_provider(definition))
            .map(|definition| definition.id())
            .collect::<Vec<_>>();
        let choices = super::infrastructure::equipment_acquisition_choices(registries, &providers);
        if !choices.is_empty() {
            let _ = writeln!(
                output,
                "    {} construction choices: {choices} (actual admission depends on the site and tool)",
                method.name()
            );
        }
    }
}

fn append_mining_choices(
    output: &mut String,
    inventory: &PlayerInventoryProjection,
    material: MaterialId,
    name: &str,
    choices: Vec<PlayerMiningChoice>,
    suffix: &str,
) {
    for choice in choices {
        let index = inventory
            .equipment()
            .iter()
            .position(|item| item.equipment() == choice.tool)
            .expect("carried mining tool");
        let status = choice
            .admission
            .map_or_else(super::errors::work_start_error, |_| {
                choice.duration.map_or_else(
                    || "ready | duration not projected without sampled hardness".to_owned(),
                    |span| {
                        format!(
                            "ready | scheduled work {}",
                            view::runway_label(Some(span.value()))
                        )
                    },
                )
            });
        let _ = writeln!(
            output,
            "  mine {} {} with {} using {}{suffix} | {name} | {status}",
            material.value(),
            view::grams(choice.mass),
            index + 1,
            choice.method.value()
        );
    }
}

/// Exact-local, read-only extraction commands from historical acquired evidence.
pub fn mining_catalog(registries: &Registries, state: &AppState) -> Result<String, String> {
    let region = region(state, 1)?;
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let map = build_geological_knowledge_map(state.geological_knowledge(), region);
    let mut output = String::from(
        "Local mining (mine MATERIAL GRAMS with TOOL [using METHOD] [to CONTAINER]):\n",
    );
    if map.assessments().is_empty() {
        output.push_str(
            "  No acquired evidence here; inspect 'surveys' and prospect a visible clue first.\n",
        );
    }
    for assessment in map.assessments() {
        let material = assessment.material();
        let name = material_name(registries, material);
        let target = match resolve_mining_target(state, MiningTargetRequest::new(region, material))
        {
            Ok(target) => target,
            Err(error) => {
                let _ = writeln!(
                    output,
                    "  {name}: {}",
                    target_blocker(registries, state, region, material, error)
                );
                continue;
            }
        };
        let choices = player_mining_choices(registries, state, target);
        if choices.is_empty() {
            let _ = writeln!(
                output,
                "  {name}: no usable carried mining tool; inspect 'gear' to assemble, service or take a suitable tool."
            );
            append_mining_tool_acquisition(&mut output, registries, state);
        }
        append_mining_choices(&mut output, &inventory, material, name, choices, "");
        for (i, pile) in inventory.local_containers().iter().enumerate() {
            let choices = player_mining_choices_to(registries, state, target, pile.stockpile());
            append_mining_choices(
                &mut output,
                &inventory,
                material,
                name,
                choices,
                &format!(" to {}", i + 1),
            );
        }
    }
    output.push_str("Requested mass is bounded by the tool and selected destination; actual extraction may be smaller. No live deposit reserve is shown.\n");
    if !map
        .assessments()
        .iter()
        .any(|assessment| assessment.material() == deep_hearth::content::MATERIAL_COPPER)
    {
        view::copper_sight_report(registries, state, Some(region.min()), &mut output);
    }
    let mut terrain = String::new();
    view::mineral_sight_report(registries, state, Some(region.min()), &mut terrain);
    if !terrain.is_empty() {
        output.push_str("Visible solid mineral faces use pointed block excavation, not surveyed deposit mining. Approach a face, inspect it with 'look at X Y Z', then 'break at X Y Z' with suitable equipped gear.\n");
        output.push_str(&terrain);
    }
    Ok(output)
}

/// An aligned or repeated order retains the original opaque geological authorization and
/// physical tool identity. Each batch still performs ordinary fresh admission.
pub(super) struct MiningOrder {
    target: deep_hearth::mining::MiningTargetResolution,
    destination: deep_hearth::inventory::StockpileId,
    tool: deep_hearth::equipment::EquipmentId,
    method: MiningMethodId,
    mass: deep_hearth::core::quantity::Mass,
    equipment_index: usize,
    repetitions: Option<usize>,
}

pub(super) fn resolve_mining_order(
    registries: &Registries,
    state: &AppState,
    args: &[&str],
) -> Result<MiningOrder, String> {
    let (args, repetitions) = match args {
        [order @ .., "repeat", count] => (order, Some(super::command::parse_repeat_count(count)?)),
        _ => (args, None),
    };
    let (material, operands) = parse_material(registries, args)?;
    let [grams, "with", equipment, ..] = operands else {
        return Err(
            "usage: mine MATERIAL GRAMS with TOOL [using METHOD] [to CONTAINER]".to_owned(),
        );
    };
    let (method_arg, destination_arg) = match &operands[3..] {
        [] => (None, "pack"),
        ["using", method] => (Some(*method), "pack"),
        ["to", destination] => (None, *destination),
        ["using", method, "to", destination] => (Some(*method), *destination),
        _ => {
            return Err(
                "usage: mine MATERIAL GRAMS with TOOL [using METHOD] [to CONTAINER]".to_owned(),
            );
        }
    };
    let mass = quantity::parse_decimal_grams(grams, "mining mass")?;
    if mass.is_zero() {
        return Err("mining mass must be positive".to_owned());
    }
    let equipment_index = equipment
        .parse::<usize>()
        .map_err(|_| "mining tool must be a numbered carried equipment item")?;
    let tool = carried_equipment(registries, state, equipment_index)?;
    let method = if let Some(method) = method_arg {
        let id = method
            .parse::<u32>()
            .map_err(|_| "mining method must be a positive ID")?;
        if id == 0 {
            return Err("mining method IDs begin at 1".to_owned());
        }
        MiningMethodId::new(id)
    } else {
        deep_hearth::content::MINING_METHOD_HAND_PICK
    };
    let region = region(state, 1)?;
    let target = resolve_mining_target(state, MiningTargetRequest::new(region, material))
        .map_err(|error| target_blocker(registries, state, region, material, error))?;
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let destination = super::storage::destination(&inventory, destination_arg)?;
    Ok(MiningOrder {
        target,
        destination,
        tool,
        method,
        mass,
        equipment_index,
        repetitions,
    })
}

impl MiningOrder {
    pub(super) fn haul_ore_hint(&self) -> deep_hearth::material::CommodityKey {
        deep_hearth::material::CommodityKey::new(
            self.target.material(),
            deep_hearth::content::FORM_ORE,
        )
    }

    pub(super) fn validate_haul_source(
        &self,
        pack: deep_hearth::inventory::StockpileId,
    ) -> Result<(), String> {
        if self.destination != pack || self.repetitions.is_some() {
            return Err("mining haul requires a single mining batch into the pack".to_owned());
        }
        Ok(())
    }

    pub(super) fn haul_batch_mass(
        &self,
        limit: deep_hearth::core::quantity::Mass,
    ) -> deep_hearth::core::quantity::Mass {
        self.mass.min(limit)
    }

    pub(super) fn start_haul_batch(
        &self,
        session: &mut Session,
        limit: deep_hearth::core::quantity::Mass,
        output: &mut String,
    ) -> Result<
        (
            deep_hearth::material::CommodityKey,
            deep_hearth::core::quantity::Mass,
        ),
        String,
    > {
        let mass = self.haul_batch_mass(limit);
        let (job, started) = self.start_mass(&session.registries, &mut session.state, mass)?;
        output.push_str(&started);
        let wait = activity::remaining_work_control_ticks(&session.state)
            .ok_or("mining started without a scheduled completion")?
            .min(activity::COMPLETION_WAIT_LIMIT);
        let (receipt, interrupted) =
            session.await_batch_receipt(stepping::BatchReceipt::Mined(job), wait, output)?;
        if interrupted || receipt.is_none() {
            return Err(
                "mining interrupted; inspect active work and pack before continuing".to_owned(),
            );
        }
        receipt
            .and_then(|receipt| receipt.mined)
            .ok_or("missing mining output receipt".to_owned())
    }

    fn start(
        &self,
        registries: &Registries,
        state: &mut AppState,
    ) -> Result<(deep_hearth::mining::MiningJobId, String), String> {
        self.start_mass(registries, state, self.mass)
    }

    fn start_mass(
        &self,
        registries: &Registries,
        state: &mut AppState,
        mass: deep_hearth::core::quantity::Mass,
    ) -> Result<(deep_hearth::mining::MiningJobId, String), String> {
        let work = validate_start_mining(
            registries,
            state,
            self.method,
            self.target,
            self.destination,
            self.tool,
            mass,
        )
        .map_err(super::errors::work_start_error)?;
        let job = work.commit(state).map_err(|error| error.to_string())?;
        let duration = state.mining().get_job(job).and_then(|record| {
            record
                .completes_at()
                .checked_duration_since(record.started_at())
        });
        Ok((
            job,
            format!(
                "Started {} g {} extraction (job {}) with carried tool {}; scheduled work {}.\n",
                view::grams(mass),
                material_name(registries, self.target.material()),
                job.value(),
                self.equipment_index,
                view::runway_label(duration.map(|span| span.value())),
            ),
        ))
    }
}

impl Session {
    pub(super) fn execute_mining_order(&mut self, order: MiningOrder) -> Result<String, String> {
        let Some(count) = order.repetitions else {
            let (_, mut report) = order.start(&self.registries, &mut self.state)?;
            report.push_str("Use 'wait finish'.\n");
            report.push_str(&view::status(&self.registries, &self.state));
            return Ok(report);
        };
        let mut output = String::new();
        let mut completed = 0;
        for _ in 0..count {
            let (job, started) = match order.start(&self.registries, &mut self.state) {
                Ok(started) => started,
                Err(error) if completed == 0 => return Err(error),
                Err(error) => {
                    let _ = writeln!(output, "Mining repeat stopped: {error}");
                    break;
                }
            };
            output.push_str(&started);
            let wait = activity::remaining_work_control_ticks(&self.state)
                .ok_or("mining started without a scheduled completion")?
                .min(activity::COMPLETION_WAIT_LIMIT);
            let (received, interrupted) =
                self.await_batch(stepping::BatchReceipt::Mined(job), wait, &mut output)?;
            completed += usize::from(received);
            if !received || interrupted {
                output.push_str("Mining repeat interrupted by work or a condition change.\n");
                break;
            }
        }
        let _ = writeln!(output, "Mining repeat: {completed} batches completed.");
        output.push_str(&view::look(&self.registries, &self.state, None));
        Ok(output)
    }
}
