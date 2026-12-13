//! Material-backed portable water jars. Fluid owns liquid and vessel body;
//! logistics owns ground/carried custody. Inventory reserves full loaded weight.

use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::content::{FORM_FIRED_CROCK, FORM_STONE_CROCK_BODY, MATERIAL_CLAY, MATERIAL_STONE};
use crate::core::quantity::{Mass, Temperature, Volume};
use crate::core::state::AppState;
use crate::core::time::ControlTick;
use crate::inventory::{
    ConsumedMaterialTrace, ConsumptionSelectionError, MaterialIngressEntry, StockpileId,
    TemperatureLimitedSelectionError, ValidatedMaterialEgress, ValidatedMaterialIngress,
    ValidatedStockpileCapacityChange, apply_material_egress, apply_material_ingress,
    validate_material_egress_from_selection, validate_material_ingress,
    validate_stockpile_capacity_change, validate_temperature_limited_consumption_selection,
};
use crate::logistics::{player_stationary_placement_supported, validate_player_stockpile_access};
use crate::material::{CommodityKey, MAX_HAND_SAFE_MATERIAL_TEMPERATURE, MaterialInputSpec};
use crate::player::{PlayerActionGuard, PlayerActionValidationError, validate_player_action};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;

use super::{FluidStoreId, FluidStoreRecord};

/// A shallow, stationary 4 L rain basin with a distinct wide-mouth stone body.
pub const RAIN_BASIN_BODY_MASS: Mass = Mass::from_milligrams(4_800_000);
pub const RAIN_BASIN_CAPACITY: Volume = Volume::from_microliters(4_000_000);
pub(super) const RAIN_BASIN_BODY: CommodityKey =
    CommodityKey::new(MATERIAL_STONE, crate::content::FORM_RAIN_BASIN_BODY);

pub const TRAVEL_WATER_JAR_BODY_MASS: Mass = Mass::from_milligrams(1_200_000);
pub const TRAVEL_WATER_JAR_CAPACITY: Volume = Volume::from_microliters(500_000);
pub(crate) const TRAVEL_WATER_JAR_BODY: CommodityKey =
    CommodityKey::new(MATERIAL_STONE, crate::content::FORM_TRAVEL_CROCK_BODY);

pub const WATER_JAR_BODY_MASS: Mass = Mass::from_milligrams(1_600_000);
pub const WATER_JAR_CAPACITY: Volume = Volume::from_microliters(1_000_000);
/// Reserve room for a full jar, including its body, so filling can never overload the pack.
/// Water's authored density is 1000 kg/m³ (one milligram per microliter).
pub const WATER_JAR_RESERVED_MASS: Mass = Mass::from_milligrams(2_600_000);
pub(crate) const WATER_JAR_BODY: CommodityKey = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
pub(crate) const STONE_WATER_JAR_BODY: CommodityKey =
    CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY);
pub const STONE_WATER_JAR_BODY_MASS: Mass = crate::content::STONE_PROVISIONS_CROCK_BODY_MASS;

/// Up to ten fitted stone crock bodies, with one shared liquid custody and
/// one exposed collection inlet. A multi-body bank cannot be carried assembled.
pub const STONE_WATER_BANK_CAPACITY: Volume = Volume::from_microliters(10_000_000);
pub const STONE_WATER_BANK_BODY_MASS: Mass =
    Mass::from_milligrams(10 * STONE_WATER_JAR_BODY_MASS.milligrams());

pub(super) fn jar_body_mass(body: CommodityKey, capacity: Volume) -> Option<Mass> {
    match (body, capacity) {
        (WATER_JAR_BODY, WATER_JAR_CAPACITY) => Some(WATER_JAR_BODY_MASS),
        (TRAVEL_WATER_JAR_BODY, TRAVEL_WATER_JAR_CAPACITY) => Some(TRAVEL_WATER_JAR_BODY_MASS),
        (RAIN_BASIN_BODY, RAIN_BASIN_CAPACITY) => Some(RAIN_BASIN_BODY_MASS),
        (STONE_WATER_JAR_BODY, capacity)
            if capacity >= WATER_JAR_CAPACITY
                && capacity <= STONE_WATER_BANK_CAPACITY
                && capacity
                    .microliters()
                    .is_multiple_of(WATER_JAR_CAPACITY.microliters()) =>
        {
            Some(Mass::from_milligrams(
                STONE_WATER_JAR_BODY_MASS.milligrams()
                    * (capacity.microliters() / WATER_JAR_CAPACITY.microliters()),
            ))
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaterJarAction {
    Create,
    CreateFrom(StockpileId),
    CreateStone,
    CreateStoneFrom(StockpileId),
    CreateTravel,
    CreateTravelFrom(StockpileId),
    CreateRainBasin,
    CreateRainBasinFrom(StockpileId),
    CreateBank,
    CreateBankFrom(StockpileId),
    Extend(FluidStoreId),
    ExtendFrom(FluidStoreId, StockpileId),
    Reduce(FluidStoreId),
    ReduceTo(FluidStoreId, StockpileId),
    Pickup(FluidStoreId),
    Drop,
    Dismantle(FluidStoreId),
    DismantleTo(FluidStoreId, StockpileId),
    CollectRain(FluidStoreId),
    StopRain(FluidStoreId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaterJarError {
    PlayerNotAdmitted,
    PlayerDead,
    PlayerBusy,
    PreparedStrike,
    NeedFixedFooting,
    AlreadyCarrying,
    NoCarriedJar,
    StationaryBank,
    StationaryRainBasin,
    NotStoneVessel,
    BankAtLimit,
    NotStoneBank,
    BankReductionWouldOverflow,
    NotLocalJar,
    NotLocalStockpile,
    JarNotEmpty,
    RainCollectionUnchanged,
    RainCollectionUnavailable,
    MissingBody {
        available: Mass,
    },
    MissingTravelBody {
        available: Mass,
    },
    MissingRainBasinBody {
        available: Mass,
    },
    MissingStoneBody {
        available: Mass,
    },
    MissingBankBodies {
        available: Mass,
    },
    HotBody {
        temperature: Temperature,
        maximum: Temperature,
    },
    InventoryCapacity,
    RevisionExhausted,
    IdentityExhausted,
    StaleAction,
}

impl Display for WaterJarError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PlayerNotAdmitted => f.write_str("water jar actions require an admitted player"),
            Self::PlayerDead => f.write_str("dead player cannot handle water jars"),
            Self::PlayerBusy => f.write_str("finish active work before handling a water jar"),
            Self::PreparedStrike => {
                f.write_str("lower the prepared weapon before handling a water jar")
            }
            Self::NeedFixedFooting => {
                f.write_str("stand on fixed ground before placing or lifting a water jar")
            }
            Self::AlreadyCarrying => {
                f.write_str("one water jar can be carried at a time; drop the current jar first")
            }
            Self::NoCarriedJar => f.write_str("no water jar is carried"),
            Self::StationaryBank => f.write_str("the stone water bank is stationary; reduce it to a portable jar or empty and dismantle it"),
            Self::StationaryRainBasin => f.write_str("the rain basin is stationary; empty and dismantle it to relocate"),
            Self::NotStoneVessel => f.write_str("only a stationary stone water vessel can be extended"),
            Self::BankAtLimit => f.write_str("the stone water bank is already at its 10 L capacity limit"),
            Self::NotStoneBank => f.write_str("only a stationary stone water bank above 1 L can be reduced"),
            Self::BankReductionWouldOverflow => f.write_str("remove enough water to fit the bank after reducing its capacity by 1 L"),
            Self::NotLocalJar => {
                f.write_str("select a water jar on the ground at your current position")
            }
            Self::NotLocalStockpile => f.write_str("select the pack or an unmounted stockpile at your current position"),
            Self::RainCollectionUnchanged => f.write_str("jar already has the requested rain collection setting"),
            Self::RainCollectionUnavailable => f.write_str("rain collection requires a generated outdoor world"),
            Self::JarNotEmpty => f.write_str("empty the jar before dismantling it"),
            Self::MissingBody { available } => write!(
                f,
                "requires 1600 g cool fired ceramic crock body; {} mg available",
                available.milligrams()
            ),
            Self::MissingTravelBody { available } => write!(f, "requires 1200 g of carved stone travel crock body; {} mg available", available.milligrams()),
            Self::MissingRainBasinBody { available } => write!(f, "requires 4800 g carved stone rain basin body; {} mg available", available.milligrams()),
            Self::MissingStoneBody { available } => write!(f, "requires 2400 g of carved stone provisions crock body; {} mg available", available.milligrams()),
            Self::MissingBankBodies { available } => write!(f, "requires {} mg of carved stone provisions crock bodies; {} mg available", STONE_WATER_BANK_BODY_MASS.milligrams(), available.milligrams()),
            Self::HotBody {
                temperature,
                maximum,
            } => write!(
                f,
                "jar body at {} mK is too hot; cool it to the {} mK handling limit or lower",
                temperature.millikelvin(),
                maximum.millikelvin(),
            ),
            Self::InventoryCapacity => {
                f.write_str("not enough unreserved capacity for the jar or recovered body, or destination rejects the material")
            }
            Self::RevisionExhausted => {
                f.write_str("water jar action exceeds available owner revision space")
            }
            Self::IdentityExhausted => {
                f.write_str("water jar action exceeds available identity space")
            }
            Self::StaleAction => {
                f.write_str("water jar action became stale; inspect current custody and try again")
            }
        }
    }
}

impl Error for WaterJarError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Snapshot {
    tick: ControlTick,
    inventory: u64,
    logistics: u64,
    fluid: u64,
    world: u64,
    structures: u64,
    work: u64,
    combat: u64,
}

impl Snapshot {
    fn capture(state: &AppState) -> Self {
        Self {
            tick: state.control_tick(),
            inventory: state.inventory().revision(),
            logistics: state.logistics().revision(),
            fluid: state.fluid().revision(),
            world: state.world().revision(),
            structures: state.structures().revision(),
            work: state.player_work().revision(),
            combat: state.combat().revision(),
        }
    }
}

enum Plan {
    Create {
        record: FluidStoreRecord,
        egress: ValidatedMaterialEgress,
        next_id: u64,
    },
    Extend {
        capacity: Volume,
        egress: ValidatedMaterialEgress,
    },
    Reduce {
        capacity: Volume,
        retained: Vec<ConsumedMaterialTrace>,
        ingress: ValidatedMaterialIngress,
    },
    Pickup(ValidatedStockpileCapacityChange),
    Drop(ValidatedStockpileCapacityChange),
    Dismantle(ValidatedMaterialIngress),
    RainCollection(bool),
}

#[must_use]
pub struct ValidatedWaterJarAction {
    action: PlayerActionGuard,
    expected: Snapshot,
    store: FluidStoreId,
    position: VoxelCoord,
    plan: Plan,
}

impl ValidatedWaterJarAction {
    #[must_use]
    pub const fn store(&self) -> FluidStoreId {
        self.store
    }

    pub fn commit(self, state: &mut AppState) -> Result<FluidStoreId, WaterJarError> {
        if Snapshot::capture(state) != self.expected || self.action.precheck(state).is_err() {
            return Err(WaterJarError::StaleAction);
        }
        let logistics = self.expected.logistics;
        let next_logistics = logistics + 1;
        match self.plan {
            Plan::Create {
                record,
                egress,
                next_id,
            } => {
                egress.assert_matches_state(state.inventory());
                apply_material_egress(state.inventory_state_mut(), egress);
                state
                    .fluid_state_mut()
                    .insert_store(record, next_id, self.expected.fluid + 1);
                state.logistics_state_mut().apply_fluid_store_placement(
                    logistics,
                    next_logistics,
                    self.store,
                    self.position,
                );
            }
            Plan::Extend { capacity, egress } => {
                egress.assert_matches_state(state.inventory());
                let additions = egress.consumed_inputs().to_vec();
                apply_material_egress(state.inventory_state_mut(), egress);
                state.fluid_state_mut().apply_jar_extension(
                    self.store,
                    capacity,
                    additions,
                    self.expected.fluid + 1,
                );
            }
            Plan::Reduce {
                capacity,
                retained,
                ingress,
            } => {
                ingress.assert_matches_state(state.inventory());
                let _ = apply_material_ingress(state.inventory_state_mut(), ingress);
                state.fluid_state_mut().apply_jar_reduction(
                    self.store,
                    capacity,
                    retained,
                    self.expected.fluid + 1,
                );
            }
            Plan::Pickup(capacity) => {
                capacity
                    .precheck(state)
                    .map_err(|_| WaterJarError::StaleAction)?;
                capacity.apply(state);
                state.logistics_state_mut().apply_water_jar_pickup(
                    logistics,
                    next_logistics,
                    self.store,
                    self.position,
                );
            }
            Plan::Drop(capacity) => {
                capacity
                    .precheck(state)
                    .map_err(|_| WaterJarError::StaleAction)?;
                capacity.apply(state);
                state.logistics_state_mut().apply_water_jar_drop(
                    logistics,
                    next_logistics,
                    self.store,
                    self.position,
                );
            }
            Plan::RainCollection(enabled) => {
                let at = state.tick();
                state.fluid_state_mut().set_rain_collection(
                    self.store,
                    enabled,
                    at,
                    self.expected.fluid + 1,
                );
            }
            Plan::Dismantle(ingress) => {
                let _ = apply_material_ingress(state.inventory_state_mut(), ingress);
                state
                    .fluid_state_mut()
                    .remove_empty_jar(self.store, self.expected.fluid + 1);
                state.logistics_state_mut().apply_water_jar_removal(
                    logistics,
                    next_logistics,
                    self.store,
                    self.position,
                );
            }
        }
        Ok(self.store)
    }
}

fn local_jar(
    state: &AppState,
    store: FluidStoreId,
    position: VoxelCoord,
) -> Result<&FluidStoreRecord, WaterJarError> {
    state
        .fluid()
        .get_store(store)
        .filter(|record| {
            record.is_water_jar()
                && record.supported_by().is_none()
                && state.logistics().fluid_store_position(store) == Some(position)
        })
        .ok_or(WaterJarError::NotLocalJar)
}

fn validate_body_custody(state: &AppState, stockpile: StockpileId) -> Result<(), WaterJarError> {
    validate_player_stockpile_access(state, stockpile)
        .map_err(|_| WaterJarError::NotLocalStockpile)?;
    if !state
        .inventory()
        .get_stockpile(stockpile)
        .is_some_and(|record| record.supported_by().is_none())
    {
        return Err(WaterJarError::NotLocalStockpile);
    }
    Ok(())
}

fn body_egress(
    state: &AppState,
    source: StockpileId,
    body: CommodityKey,
    capacity: Volume,
) -> Result<ValidatedMaterialEgress, WaterJarError> {
    validate_body_custody(state, source)?;
    let selection = validate_temperature_limited_consumption_selection(
        state.inventory(),
        source,
        &[MaterialInputSpec::new(
            body,
            jar_body_mass(body, capacity).expect("authored vessel body"),
        )],
        MAX_HAND_SAFE_MATERIAL_TEMPERATURE,
    )
    .map_err(|error| match error {
        TemperatureLimitedSelectionError::TooHot {
            temperature,
            maximum,
            ..
        } => WaterJarError::HotBody {
            temperature,
            maximum,
        },
        TemperatureLimitedSelectionError::Selection(
            ConsumptionSelectionError::InsufficientMass { available, .. },
        ) => {
            if capacity == STONE_WATER_BANK_CAPACITY {
                WaterJarError::MissingBankBodies { available }
            } else if body == RAIN_BASIN_BODY {
                WaterJarError::MissingRainBasinBody { available }
            } else if body == TRAVEL_WATER_JAR_BODY {
                WaterJarError::MissingTravelBody { available }
            } else if body == STONE_WATER_JAR_BODY {
                WaterJarError::MissingStoneBody { available }
            } else {
                WaterJarError::MissingBody { available }
            }
        }
        _ => WaterJarError::InventoryCapacity,
    })?;
    validate_material_egress_from_selection(state.inventory(), selection)
        .map_err(|_| WaterJarError::RevisionExhausted)
}

fn extend_plan(
    state: &AppState,
    source: StockpileId,
    record: &FluidStoreRecord,
) -> Result<Plan, WaterJarError> {
    if !record.is_stone_water_jar() {
        return Err(WaterJarError::NotStoneVessel);
    }
    let capacity = record
        .capacity()
        .checked_add(WATER_JAR_CAPACITY)
        .filter(|capacity| *capacity <= STONE_WATER_BANK_CAPACITY)
        .ok_or(WaterJarError::BankAtLimit)?;
    let egress = body_egress(state, source, STONE_WATER_JAR_BODY, WATER_JAR_CAPACITY)?;
    Ok(Plan::Extend { capacity, egress })
}

/// Detach one body's worth of the latest assembled stock, preserving the
/// initial body's earlier creation bound and every recovered trace.
fn reduce_plan(
    registries: &Registries,
    state: &AppState,
    destination: StockpileId,
    record: &FluidStoreRecord,
) -> Result<Plan, WaterJarError> {
    if !record.is_stone_water_bank() {
        return Err(WaterJarError::NotStoneBank);
    }
    let capacity = record
        .capacity()
        .checked_sub(WATER_JAR_CAPACITY)
        .expect("bank exceeds one litre");
    if record.stored_volume() > capacity {
        return Err(WaterJarError::BankReductionWouldOverflow);
    }
    validate_body_custody(state, destination)?;
    let mut retained = record.jar_body().expect("validated bank").to_vec();
    let mut recovered = Vec::new();
    let mut remaining = STONE_WATER_JAR_BODY_MASS;
    while !remaining.is_zero() {
        let trace = retained.last_mut().expect("validated bank mass");
        let mass = trace.mass().min(remaining);
        let piece = if mass == trace.mass() {
            retained.pop().expect("last trace exists")
        } else {
            trace.split_off(mass).expect("positive partial trace")
        };
        recovered.push(piece);
        remaining = remaining.checked_sub(mass).expect("bounded reduction");
    }
    recovered.reverse();
    let ingress = validate_material_ingress(
        registries,
        state.inventory(),
        destination,
        recovered
            .iter()
            .map(MaterialIngressEntry::from_consumed_trace),
        state.tick(),
    )
    .map_err(|_| WaterJarError::InventoryCapacity)?;
    if !state.has_material_lot_id_headroom_from(ingress.next_lot_id(), 0) {
        return Err(WaterJarError::IdentityExhausted);
    }
    Ok(Plan::Reduce {
        capacity,
        retained,
        ingress,
    })
}

fn create_plan(
    state: &AppState,
    source: StockpileId,
    body: CommodityKey,
    capacity: Volume,
) -> Result<(FluidStoreId, Plan), WaterJarError> {
    let egress = body_egress(state, source, body, capacity)?;
    let id = FluidStoreId::new(state.fluid().next_store_id());
    let next_id = id
        .value()
        .checked_add(1)
        .ok_or(WaterJarError::IdentityExhausted)?;
    let record = FluidStoreRecord {
        id,
        capacity,
        contents: None,
        supported_by: None,
        created_at: state.tick(),
        jar_body: Some(egress.consumed_inputs().to_vec()),
    };
    Ok((
        id,
        Plan::Create {
            record,
            egress,
            next_id,
        },
    ))
}

fn dismantle_plan(
    registries: &Registries,
    state: &AppState,
    destination: StockpileId,
    record: &FluidStoreRecord,
) -> Result<Plan, WaterJarError> {
    if record.contents().is_some() {
        return Err(WaterJarError::JarNotEmpty);
    }
    validate_body_custody(state, destination)?;
    let ingress = validate_material_ingress(
        registries,
        state.inventory(),
        destination,
        record
            .jar_body()
            .expect("validated jar")
            .iter()
            .map(MaterialIngressEntry::from_consumed_trace),
        state.tick(),
    )
    .map_err(|_| WaterJarError::InventoryCapacity)?;
    if !state.has_material_lot_id_headroom_from(ingress.next_lot_id(), 0) {
        return Err(WaterJarError::IdentityExhausted);
    }
    Ok(Plan::Dismantle(ingress))
}

fn carry_plan(
    state: &AppState,
    pack: crate::inventory::StockpileId,
    store: FluidStoreId,
    pickup: bool,
) -> Result<Plan, WaterJarError> {
    let record = state
        .fluid()
        .get_store(store)
        .ok_or(WaterJarError::NotLocalJar)?;
    if record.is_rain_basin() {
        return Err(WaterJarError::StationaryRainBasin);
    }
    if record.is_stone_water_bank() {
        return Err(WaterJarError::StationaryBank);
    }
    let reserved = record
        .jar_reserved_mass()
        .ok_or(WaterJarError::NotLocalJar)?;
    let capacity = state
        .inventory()
        .get_stockpile(pack)
        .expect("admitted pack")
        .capacity();
    let next = if pickup {
        capacity.checked_sub(reserved)
    } else {
        capacity.checked_add(reserved)
    }
    .ok_or(WaterJarError::InventoryCapacity)?;
    let plan = validate_stockpile_capacity_change(state.inventory(), pack, next)
        .map_err(|_| WaterJarError::InventoryCapacity)?;
    Ok(if pickup {
        Plan::Pickup(plan)
    } else {
        Plan::Drop(plan)
    })
}

/// All jar body, volume and custody changes use revision-bound owner operations.
pub fn validate_water_jar_action(
    registries: &Registries,
    state: &AppState,
    request: WaterJarAction,
) -> Result<ValidatedWaterJarAction, WaterJarError> {
    let action = validate_player_action(state).map_err(|error| match error {
        PlayerActionValidationError::PlayerNotAdmitted => WaterJarError::PlayerNotAdmitted,
        PlayerActionValidationError::PlayerDead => WaterJarError::PlayerDead,
    })?;
    if state.player_work().active().is_some() || state.logistics().has_pending_direct_action() {
        return Err(WaterJarError::PlayerBusy);
    }
    if state.combat().has_prepared_strike() {
        return Err(WaterJarError::PreparedStrike);
    }
    if !player_stationary_placement_supported(registries, state) {
        return Err(WaterJarError::NeedFixedFooting);
    }
    if !state.can_spend_inventory_revisions(1)
        || !state.can_spend_logistics_revisions(1)
        || (matches!(
            request,
            WaterJarAction::Create
                | WaterJarAction::CreateFrom(_)
                | WaterJarAction::CreateStone
                | WaterJarAction::CreateStoneFrom(_)
                | WaterJarAction::CreateTravel
                | WaterJarAction::CreateTravelFrom(_)
                | WaterJarAction::CreateRainBasin
                | WaterJarAction::CreateRainBasinFrom(_)
                | WaterJarAction::CreateBank
                | WaterJarAction::CreateBankFrom(_)
                | WaterJarAction::Extend(_)
                | WaterJarAction::ExtendFrom(_, _)
                | WaterJarAction::Reduce(_)
                | WaterJarAction::ReduceTo(_, _)
                | WaterJarAction::Dismantle(_)
                | WaterJarAction::DismantleTo(_, _)
                | WaterJarAction::CollectRain(_)
                | WaterJarAction::StopRain(_)
        ) && state.fluid().revision().checked_add(1).is_none())
    {
        return Err(WaterJarError::RevisionExhausted);
    }
    let player = state.logistics().player().expect("admitted player");
    let pack = player.carried_stockpile();
    let position = player.position();
    let (store, plan) = match request {
        WaterJarAction::Create => create_plan(state, pack, WATER_JAR_BODY, WATER_JAR_CAPACITY)?,
        WaterJarAction::CreateFrom(source) => {
            create_plan(state, source, WATER_JAR_BODY, WATER_JAR_CAPACITY)?
        }
        WaterJarAction::CreateStone => {
            create_plan(state, pack, STONE_WATER_JAR_BODY, WATER_JAR_CAPACITY)?
        }
        WaterJarAction::CreateStoneFrom(source) => {
            create_plan(state, source, STONE_WATER_JAR_BODY, WATER_JAR_CAPACITY)?
        }
        WaterJarAction::CreateTravel => create_plan(
            state,
            pack,
            TRAVEL_WATER_JAR_BODY,
            TRAVEL_WATER_JAR_CAPACITY,
        )?,
        WaterJarAction::CreateTravelFrom(source) => create_plan(
            state,
            source,
            TRAVEL_WATER_JAR_BODY,
            TRAVEL_WATER_JAR_CAPACITY,
        )?,
        WaterJarAction::CreateRainBasin => {
            create_plan(state, pack, RAIN_BASIN_BODY, RAIN_BASIN_CAPACITY)?
        }
        WaterJarAction::CreateRainBasinFrom(source) => {
            create_plan(state, source, RAIN_BASIN_BODY, RAIN_BASIN_CAPACITY)?
        }
        WaterJarAction::CreateBank => {
            create_plan(state, pack, STONE_WATER_JAR_BODY, STONE_WATER_BANK_CAPACITY)?
        }
        WaterJarAction::CreateBankFrom(source) => create_plan(
            state,
            source,
            STONE_WATER_JAR_BODY,
            STONE_WATER_BANK_CAPACITY,
        )?,
        WaterJarAction::Extend(id) => (
            id,
            extend_plan(state, pack, local_jar(state, id, position)?)?,
        ),
        WaterJarAction::ExtendFrom(id, source) => (
            id,
            extend_plan(state, source, local_jar(state, id, position)?)?,
        ),
        WaterJarAction::Reduce(id) => (
            id,
            reduce_plan(registries, state, pack, local_jar(state, id, position)?)?,
        ),
        WaterJarAction::ReduceTo(id, destination) => (
            id,
            reduce_plan(
                registries,
                state,
                destination,
                local_jar(state, id, position)?,
            )?,
        ),
        WaterJarAction::Pickup(id) => {
            if state.logistics().carried_water_jar().is_some() {
                return Err(WaterJarError::AlreadyCarrying);
            }
            local_jar(state, id, position)?;
            (id, carry_plan(state, pack, id, true)?)
        }
        WaterJarAction::Drop => {
            let id = state
                .logistics()
                .carried_water_jar()
                .ok_or(WaterJarError::NoCarriedJar)?;
            (id, carry_plan(state, pack, id, false)?)
        }
        WaterJarAction::CollectRain(id) | WaterJarAction::StopRain(id) => {
            local_jar(state, id, position)?;
            let enabled = matches!(request, WaterJarAction::CollectRain(_));
            if enabled && state.world().generation_profile().is_none() {
                return Err(WaterJarError::RainCollectionUnavailable);
            }
            if enabled == state.fluid().collects_rain(id) {
                return Err(WaterJarError::RainCollectionUnchanged);
            }
            (id, Plan::RainCollection(enabled))
        }
        WaterJarAction::Dismantle(id) => (
            id,
            dismantle_plan(registries, state, pack, local_jar(state, id, position)?)?,
        ),
        WaterJarAction::DismantleTo(id, destination) => (
            id,
            dismantle_plan(
                registries,
                state,
                destination,
                local_jar(state, id, position)?,
            )?,
        ),
    };
    Ok(ValidatedWaterJarAction {
        action,
        expected: Snapshot::capture(state),
        store,
        position,
        plan,
    })
}

#[cfg(test)]
#[path = "water_jar_tests.rs"]
mod tests;
