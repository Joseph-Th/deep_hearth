//! Water jar controls in the exact-local storage menu.
use super::{Action, CraftRow, StorageAction};
use crate::icons::Icon;
use crate::scene::Scene;
use deep_hearth::content::{
    FORM_FIRED_CROCK, FORM_RAIN_BASIN_BODY, FORM_STONE_CROCK_BODY, FORM_TRAVEL_CROCK_BODY,
    MATERIAL_CLAY, MATERIAL_STONE,
};
use deep_hearth::core::quantity::Volume;
use deep_hearth::fluid::{
    FluidContents, FluidStoreId, FluidStoreRecord, FluidTransferError, IncomingWaterFeed,
    PlayerFluidRoute, PlayerFluidTransferRoute, RAIN_BASIN_BODY_MASS, STONE_WATER_BANK_BODY_MASS,
    STONE_WATER_JAR_BODY_MASS, TRAVEL_WATER_JAR_BODY_MASS, WATER_JAR_BODY_MASS, WaterJarAction,
    WaterJarError, player_fluid_transfer_routes, player_gravity_channel_feeds,
    player_incoming_water_feeds, player_water_collection_status, rain_collection_aperture_per_tick,
    validate_water_jar_action,
};
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::material::CommodityKey;
use deep_hearth::survival::validate_drink_store_to_full;

#[derive(Clone)]
pub(in crate::crafting) enum WaterAction {
    Jar(WaterJarAction),
    Pour {
        route: PlayerFluidRoute,
        volume: Option<Volume>,
        source_before: Option<FluidContents>,
        destination_before: Option<FluidContents>,
    },
    Drink(FluidStoreId),
    Watch(FluidStoreId),
}

// A watch is adapter attention, not a durable simulation job. Only Live may
// arm it, so choosing this row never silently advances the world.
impl CraftRow {
    pub(crate) fn water_watch_store(&self) -> Option<FluidStoreId> {
        match &self.action {
            Some(Action::Storage(StorageAction::Water(WaterAction::Watch(store)))) => Some(*store),
            _ => None,
        }
    }
}

impl WaterAction {
    pub(super) fn supports_exact_volume(&self) -> bool {
        matches!(self, Self::Pour { .. } | Self::Watch(_))
    }

    pub(super) fn execute_exact_volume(
        &self,
        scene: &mut Scene,
        volume: Volume,
    ) -> Result<String, String> {
        let Self::Pour {
            route,
            source_before,
            destination_before,
            ..
        } = self
        else {
            return Err("Select a pour".to_owned());
        };
        let state = &mut scene.state;
        let plan = route
            .validate(&scene.registries, state, Some(volume))
            .map_err(|error| error.to_string())?;
        if state
            .fluid()
            .get_store(route.source())
            .and_then(|s| s.contents())
            != *source_before
            || state
                .fluid()
                .get_store(route.destination())
                .and_then(|s| s.contents())
                != *destination_before
        {
            return Err("Water contents changed; inspect the current pour".to_owned());
        }
        let _ = plan.commit(state).map_err(|error| error.to_string())?;
        let verb = if route.route() == PlayerFluidTransferRoute::AdjacentTerraceScoop {
            "Scooped"
        } else {
            "Poured"
        };
        Ok(format!("{verb} {} mL", ml(volume)))
    }

    pub(super) fn needs_boundary(&self) -> bool {
        matches!(self, Self::Drink(_))
    }

    pub(super) fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let reg = &scene.registries;
        let state = &mut scene.state;
        match self {
            Self::Jar(request) => {
                let plan =
                    validate_water_jar_action(reg, state, *request).map_err(|e| e.to_string())?;
                let basin = matches!(
                    request,
                    WaterJarAction::CreateRainBasin | WaterJarAction::CreateRainBasinFrom(_)
                ) || state
                    .fluid()
                    .get_store(plan.store())
                    .is_some_and(FluidStoreRecord::is_rain_basin);
                let bank = matches!(
                    request,
                    WaterJarAction::CreateBank
                        | WaterJarAction::CreateBankFrom(_)
                        | WaterJarAction::Extend(_)
                        | WaterJarAction::ExtendFrom(_, _)
                ) || state
                    .fluid()
                    .get_store(plan.store())
                    .is_some_and(FluidStoreRecord::is_stone_water_bank);
                let id = plan.commit(state).map_err(|e| e.to_string())?;
                let verb = match request {
                    WaterJarAction::Create
                    | WaterJarAction::CreateFrom(_)
                    | WaterJarAction::CreateStone
                    | WaterJarAction::CreateStoneFrom(_)
                    | WaterJarAction::CreateTravel
                    | WaterJarAction::CreateTravelFrom(_)
                    | WaterJarAction::CreateRainBasin
                    | WaterJarAction::CreateRainBasinFrom(_)
                    | WaterJarAction::CreateBank
                    | WaterJarAction::CreateBankFrom(_) => "Created",
                    WaterJarAction::Extend(_) | WaterJarAction::ExtendFrom(_, _) => "Extended",
                    WaterJarAction::Reduce(_) | WaterJarAction::ReduceTo(_, _) => "Reduced",
                    WaterJarAction::Pickup(_) => "Took",
                    WaterJarAction::Drop => "Placed",
                    WaterJarAction::CollectRain(_) => "Enabled rain collection on",
                    WaterJarAction::StopRain(_) => "Stopped rain collection on",
                    WaterJarAction::Dismantle(_) | WaterJarAction::DismantleTo(_, _) => {
                        "Recovered body of"
                    }
                };
                let vessel = if basin {
                    "stone rain basin"
                } else if bank {
                    "stone water bank"
                } else {
                    "water jar"
                };
                Ok(format!("{verb} {vessel} #{}", id.value()))
            }
            Self::Pour { route, volume, .. } => {
                let volume = match volume {
                    Some(volume) => *volume,
                    None => route
                        .validate(reg, state, None)
                        .map_err(|error| error.to_string())?
                        .volume(),
                };
                self.execute_exact_volume(scene, volume)
            }
            Self::Watch(_) => Err("Arm a collection watch through live controls".to_owned()),
            Self::Drink(store) => {
                let Some(plan) =
                    validate_drink_store_to_full(reg, state, *store).map_err(|e| e.to_string())?
                else {
                    return Err("Hydration already full".to_owned());
                };
                let _ = plan.commit(state).map_err(|e| e.to_string())?;
                Ok("Started drinking from selected jar".to_owned())
            }
        }
    }
}

fn ml(volume: Volume) -> String {
    let ul = volume.microliters();
    if ul % 1000 == 0 {
        (ul / 1000).to_string()
    } else {
        format!("{}.{:03}", ul / 1000, ul % 1000)
    }
}

fn icon() -> Icon {
    Icon::Material(CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK))
}

fn is_local_basin(scene: &Scene, store: &FluidStoreRecord) -> bool {
    !store.is_water_jar()
        && player_water_collection_status(&scene.registries, &scene.state, store.id())
            .is_some_and(|status| status.natural_basin)
}

fn name(scene: &Scene, store: &FluidStoreRecord) -> String {
    let kind = if store.is_rain_basin() {
        "Stationary stone rain basin"
    } else if store.is_stone_water_bank() {
        "Stationary stone water bank"
    } else if scene.state.logistics().carried_water_jar() == Some(store.id()) {
        if store.is_travel_water_jar() {
            "Carried stone travel jar"
        } else if store.is_stone_water_jar() {
            "Carried stone jar"
        } else {
            "Carried jar"
        }
    } else if store.is_water_jar() {
        if store.is_travel_water_jar() {
            "Ground stone travel jar"
        } else if store.is_stone_water_jar() {
            "Ground stone jar"
        } else {
            "Ground jar"
        }
    } else if is_local_basin(scene, store) {
        "Spring basin"
    } else {
        "Local source"
    };
    format!("{kind} #{}", store.id().value())
}

fn handling_row(scene: &Scene, label: String, request: WaterJarAction) -> CraftRow {
    let plan = validate_water_jar_action(&scene.registries, &scene.state, request);
    let status = match &plan {
        Ok(_) => "ready".to_owned(),
        Err(WaterJarError::MissingBody { available }) => format!(
            "{} / {} fired crock body | I recipe book, K kiln",
            super::grams(*available),
            super::grams(WATER_JAR_BODY_MASS),
        ),
        Err(WaterJarError::MissingTravelBody { available }) => format!(
            "{} / {} travel crock body | I recipe book",
            super::grams(*available),
            super::grams(TRAVEL_WATER_JAR_BODY_MASS)
        ),
        Err(WaterJarError::MissingRainBasinBody { available }) => format!(
            "{} / {} rain basin body | I recipe book",
            super::grams(*available),
            super::grams(RAIN_BASIN_BODY_MASS)
        ),
        Err(WaterJarError::MissingStoneBody { available }) => format!(
            "{} / {} stone crock body | I recipe book",
            super::grams(*available),
            super::grams(STONE_WATER_JAR_BODY_MASS)
        ),
        Err(WaterJarError::MissingBankBodies { available }) => format!(
            "{} / {} g stone crock bodies | I recipe book",
            super::grams(*available),
            super::grams(STONE_WATER_BANK_BODY_MASS)
        ),
        Err(error) => error.to_string(),
    };
    CraftRow {
        label: format!("{label} | {status}"),
        icon: icon(),
        action: plan
            .ok()
            .map(|_| Action::Storage(StorageAction::Water(WaterAction::Jar(request)))),
    }
}

fn construction_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let state = &scene.state;
    let body = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
    rows.push(handling_row(
        scene,
        "Create 1 L ceramic jar".to_owned(),
        WaterJarAction::Create,
    ));
    rows.push(handling_row(
        scene,
        "Create 1 L stone jar".to_owned(),
        WaterJarAction::CreateStone,
    ));
    rows.push(handling_row(
        scene,
        "Create 500 mL stone travel jar".to_owned(),
        WaterJarAction::CreateTravel,
    ));
    rows.push(handling_row(
        scene,
        "Create stationary 10 L stone water bank".to_owned(),
        WaterJarAction::CreateBank,
    ));
    rows.push(handling_row(
        scene,
        "Create stationary 4 L wide-mouth stone rain basin".to_owned(),
        WaterJarAction::CreateRainBasin,
    ));
    let basin_body = CommodityKey::new(MATERIAL_STONE, FORM_RAIN_BASIN_BODY);
    let stone_body = CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY);
    let travel_body = CommodityKey::new(MATERIAL_STONE, FORM_TRAVEL_CROCK_BODY);
    let inventory = project_player_inventory(&scene.registries, state).ok();
    let containers = inventory.as_ref().map_or(&[][..], |p| p.local_containers());
    for container in containers {
        let source = container.stockpile();
        if state
            .inventory()
            .get_stockpile(source)
            .is_some_and(|record| !record.get_mass(basin_body).is_zero())
        {
            rows.push(handling_row(
                scene,
                format!(
                    "Create stationary 4 L stone rain basin from #{}",
                    source.value()
                ),
                WaterJarAction::CreateRainBasinFrom(source),
            ));
        }
        if state
            .inventory()
            .get_stockpile(source)
            .is_some_and(|record| record.get_mass(travel_body) >= TRAVEL_WATER_JAR_BODY_MASS)
        {
            rows.push(handling_row(
                scene,
                format!("Create 500 mL stone travel jar from #{}", source.value()),
                WaterJarAction::CreateTravelFrom(source),
            ));
        }
        if state
            .inventory()
            .get_stockpile(source)
            .is_some_and(|record| !record.get_mass(stone_body).is_zero())
        {
            rows.push(handling_row(
                scene,
                format!(
                    "Create stationary 10 L stone water bank from #{}",
                    source.value()
                ),
                WaterJarAction::CreateBankFrom(source),
            ));
        }
        if state
            .inventory()
            .get_stockpile(source)
            .is_some_and(|record| record.get_mass(stone_body) >= STONE_WATER_JAR_BODY_MASS)
        {
            rows.push(handling_row(
                scene,
                format!("Create 1 L stone jar from #{}", source.value()),
                WaterJarAction::CreateStoneFrom(source),
            ));
        }
        if state
            .inventory()
            .get_stockpile(source)
            .is_some_and(|record| record.get_mass(body) >= WATER_JAR_BODY_MASS)
        {
            rows.push(handling_row(
                scene,
                format!("Create 1 L ceramic jar from #{}", source.value()),
                WaterJarAction::CreateFrom(source),
            ));
        }
    }
}

pub(super) fn rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let state = &scene.state;
    let local = state.available_local_fluid_stores().collect::<Vec<_>>();
    let inventory = project_player_inventory(&scene.registries, state).ok();
    let containers = inventory.as_ref().map_or(&[][..], |p| p.local_containers());
    construction_rows(scene, rows);
    channel_feed_rows(scene, rows);
    lift_pump_rows(scene, rows);
    if !local
        .iter()
        .any(|s| s.is_water_jar() || is_local_basin(scene, s))
    {
        pour_rows(scene, rows);
        return;
    }
    for store in &local {
        let label = name(scene, store);
        rows.push(CraftRow {
            label: format!(
                "{label} | {} / {} mL",
                ml(store.stored_volume()),
                ml(store.capacity())
            ),
            icon: icon(),
            action: None,
        });
        if !store.is_water_jar() {
            if is_local_basin(scene, store) {
                incoming_feed_rows(scene, rows, store.id());
                collection_rows(scene, rows, store.id());
            }
            continue;
        }
        let id = store.id();
        resize_rows(scene, rows, store);
        incoming_feed_rows(scene, rows, id);
        if state.logistics().carried_water_jar() == Some(id) {
            rows.push(handling_row(
                scene,
                "Place carried jar".to_owned(),
                WaterJarAction::Drop,
            ));
        } else {
            collection_rows(scene, rows, id);
            let collecting = state.fluid().collects_rain(id);
            rows.push(handling_row(
                scene,
                format!(
                    "{} rain collection #{}",
                    if collecting { "Stop" } else { "Enable" },
                    id.value()
                ),
                if collecting {
                    WaterJarAction::StopRain(id)
                } else {
                    WaterJarAction::CollectRain(id)
                },
            ));
            rows.push(handling_row(
                scene,
                format!("Take jar #{}", id.value()),
                WaterJarAction::Pickup(id),
            ));
            rows.push(handling_row(
                scene,
                format!("Recover jar #{} body", id.value()),
                WaterJarAction::Dismantle(id),
            ));
            for container in containers {
                let target = container.stockpile();
                rows.push(handling_row(
                    scene,
                    format!("Recover jar #{} body to #{}", id.value(), target.value()),
                    WaterJarAction::DismantleTo(id, target),
                ));
            }
        }
        if !store.stored_volume().is_zero() {
            rows.push(CraftRow {
                label: format!("Drink from jar #{}", id.value()),
                icon: icon(),
                action: Some(Action::Storage(StorageAction::Water(WaterAction::Drink(
                    id,
                )))),
            });
        }
    }
    pour_rows(scene, rows);
}

fn resize_rows(scene: &Scene, rows: &mut Vec<CraftRow>, store: &FluidStoreRecord) {
    if !store.is_stone_water_jar()
        || scene.state.logistics().carried_water_jar() == Some(store.id())
    {
        return;
    }
    let id = store.id();
    rows.push(handling_row(
        scene,
        format!("Extend stone vessel #{} by 1 L", id.value()),
        WaterJarAction::Extend(id),
    ));
    if store.is_stone_water_bank() {
        rows.push(handling_row(
            scene,
            format!("Reduce stone bank #{} by 1 L; recover body", id.value()),
            WaterJarAction::Reduce(id),
        ));
    }
    if let Ok(inventory) = project_player_inventory(&scene.registries, &scene.state) {
        let key = CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY);
        for container in inventory.local_containers() {
            if store.is_stone_water_bank() {
                rows.push(handling_row(
                    scene,
                    format!(
                        "Reduce stone bank #{} by 1 L to #{}",
                        id.value(),
                        container.stockpile().value()
                    ),
                    WaterJarAction::ReduceTo(id, container.stockpile()),
                ));
            }
            let source = container.stockpile();
            if scene
                .state
                .inventory()
                .get_stockpile(source)
                .is_some_and(|pile| !pile.get_mass(key).is_zero())
            {
                rows.push(handling_row(
                    scene,
                    format!(
                        "Extend stone vessel #{} by 1 L from #{}",
                        id.value(),
                        source.value()
                    ),
                    WaterJarAction::ExtendFrom(id, source),
                ));
            }
        }
    }
}

fn collection_rows(scene: &Scene, rows: &mut Vec<CraftRow>, jar: FluidStoreId) {
    use deep_hearth::world::{Precipitation, assess_player_weather};

    let Some(status) = player_water_collection_status(&scene.registries, &scene.state, jar) else {
        return;
    };
    if status.natural_basin {
        use deep_hearth::fluid::SpringRecharge;
        rows.push(CraftRow {
            label: match status.natural_recharge {
                Some(SpringRecharge::OpenSky) => {
                    "Open sky: natural recharge varies; no guaranteed inflow"
                }
                Some(SpringRecharge::CoveredWithSnow) => "Covered spring: retained snow may thaw",
                _ => "Covered spring: weather recharge blocked",
            }
            .to_owned(),
            icon: icon(),
            action: None,
        });
        let readiness = if status.stored >= status.capacity {
            "already full"
        } else if status.can_watch() {
            "ready"
        } else {
            "open sky or connect supply"
        };
        rows.push(CraftRow {
            label: format!(
                "Watch spring #{} to fill (X target) | {readiness}",
                jar.value()
            ),
            icon: icon(),
            action: (readiness == "ready").then_some(Action::Storage(StorageAction::Water(
                WaterAction::Watch(jar),
            ))),
        });
        return;
    }
    if status.exposed_rain {
        let Some(record) = scene.state.fluid().get_store(jar) else {
            return;
        };
        let rain = rain_collection_aperture_per_tick(record, Precipitation::Rain);
        let downpour = rain_collection_aperture_per_tick(record, Precipitation::Downpour);
        rows.push(CraftRow {
            label: format!(
                "Rain #{}: up to {}/{} mL/h rain/downpour",
                jar.value(),
                ml(Volume::from_microliters(rain.microliters() * 1000)),
                ml(Volume::from_microliters(downpour.microliters() * 1000)),
            ),
            icon: icon(),
            action: None,
        });
        if let Some(weather) = assess_player_weather(&scene.registries, &scene.state) {
            rows.push(CraftRow {
                label: format!(
                    "{} now: up to {} mL/3.6s, not a forecast",
                    weather.precipitation().name(),
                    ml(rain_collection_aperture_per_tick(
                        record,
                        weather.precipitation()
                    )),
                ),
                icon: icon(),
                action: None,
            });
        }
    } else if scene.state.fluid().collects_rain(jar) {
        rows.push(CraftRow {
            label: format!("Rain #{}: paused under cover", jar.value()),
            icon: icon(),
            action: None,
        });
    }
    let readiness = if status.stored >= status.capacity {
        "already full"
    } else if status.can_watch() {
        "ready"
    } else {
        "needs rain or connected supply"
    };
    rows.push(CraftRow {
        label: format!(
            "Watch jar #{} to fill (X target) | {readiness}",
            jar.value()
        ),
        icon: icon(),
        action: (readiness == "ready").then_some(Action::Storage(StorageAction::Water(
            WaterAction::Watch(jar),
        ))),
    });
}

// Only passive water-owner projections supply the destination IDs.
fn receiver_kind(scene: &Scene, id: FluidStoreId) -> &'static str {
    if scene
        .state
        .fluid()
        .get_store(id)
        .is_some_and(FluidStoreRecord::is_water_jar)
    {
        "jar"
    } else {
        "spring"
    }
}

fn incoming_feed_rows(scene: &Scene, rows: &mut Vec<CraftRow>, jar: FluidStoreId) {
    for feed in player_incoming_water_feeds(&scene.registries, &scene.state, jar) {
        let label = match feed {
            IncomingWaterFeed::Gravity(flow) => format!(
                "{} #{} <- channel #{} | {} mL/3.6s possible",
                receiver_kind(scene, jar),
                jar.value(),
                flow.source.value(),
                ml(flow.volume)
            ),
            IncomingWaterFeed::Pump(flow) => format!(
                "{} #{} <- pump #{} from #{} | {} mL/3.6s possible",
                receiver_kind(scene, jar),
                jar.value(),
                flow.pump.value(),
                flow.source.value(),
                ml(flow.volume)
            ),
        };
        rows.push(CraftRow {
            label,
            icon: icon(),
            action: None,
        });
    }
}

fn lift_pump_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    for status in deep_hearth::fluid::player_water_lift_status(&scene.registries, &scene.state) {
        let label = status.flow.map_or_else(
            || format!("Water lift #{} | {}", status.pump.value(), status.readiness),
            |flow| {
                format!(
                    "Water lift #{}: #{} > {} #{} | {} mL/3.6s | {} from H{}",
                    status.pump.value(),
                    flow.source.value(),
                    receiver_kind(scene, flow.destination),
                    flow.destination.value(),
                    ml(flow.volume),
                    crate::crafting::power_joules(flow.spent),
                    flow.drive.value()
                )
            },
        );
        rows.push(CraftRow {
            label,
            icon: icon(),
            action: None,
        });
        rows.push(crate::crafting::power_menu::clutch_row(
            scene,
            status.pump,
            "water lift",
        ));
    }
}

fn channel_feed_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    for feed in player_gravity_channel_feeds(&scene.registries, &scene.state) {
        rows.push(CraftRow {
            label: format!(
                "Auto channel #{} > {} #{} | {} mL/3.6s possible | close gate in structures menu",
                feed.source.value(),
                receiver_kind(scene, feed.destination),
                feed.destination.value(),
                ml(feed.volume)
            ),
            icon: icon(),
            action: None,
        });
    }
}

fn pour_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let state = &scene.state;
    let Ok(routes) = player_fluid_transfer_routes(&scene.registries, state) else {
        return;
    };
    for route in routes {
        let Some(source) = state.fluid().get_store(route.source()) else {
            continue;
        };
        let Some(dest) = state.fluid().get_store(route.destination()) else {
            continue;
        };
        let scoop = route.route() == PlayerFluidTransferRoute::AdjacentTerraceScoop;
        let downhill = matches!(
            route.route(),
            PlayerFluidTransferRoute::OneVoxelDown
                | PlayerFluidTransferRoute::AdjacentTerraceDown
                | PlayerFluidTransferRoute::ChannelDown
        );
        if (!downhill && !scoop && !(source.is_water_jar() || dest.is_water_jar()))
            || dest.stored_volume() >= dest.capacity()
        {
            continue;
        }
        let plan = route.validate(&scene.registries, state, None);
        let mut status = plan.as_ref().map_or_else(
            |e| e.to_string(),
            |plan| format!("{} mL | ready", ml(plan.volume())),
        );
        if route.route() == PlayerFluidTransferRoute::SameVoxel
            && let Err(FluidTransferError::UnrepresentableEquilibriumTemperature {
                combined_volume,
                ..
            }) = &plan
        {
            let requested = combined_volume
                .checked_sub(dest.stored_volume())
                .expect("validated combined volume");
            match deep_hearth::fluid::suggest_exact_local_pour(&scene.registries, state, source.id(), dest.id(), requested) {
                Some(volume) => status = format!("Fill needs heat rounding | X: exact {} mL", ml(volume)),
                None => status = "Fill needs heat rounding | no exact alternative found; empty destination or reassess".to_owned(),
            }
        }
        let target = if scoop {
            let Some(p) = state.logistics().fluid_store_position(source.id()) else {
                continue;
            };
            format!(
                "from spring at ({},{},{}) to #{}",
                p.x(),
                p.y(),
                p.z(),
                dest.id().value()
            )
        } else if downhill {
            let Some(p) = state.logistics().fluid_store_position(dest.id()) else {
                continue;
            };
            format!(
                "{}down to #{} ({},{},{})",
                if route.route() == PlayerFluidTransferRoute::ChannelDown {
                    "via channel "
                } else {
                    ""
                },
                dest.id().value(),
                p.x(),
                p.y(),
                p.z()
            )
        } else {
            format!("> #{}", dest.id().value())
        };
        rows.push(CraftRow {
            label: if scoop {
                format!("Scoop {target} | {status}")
            } else {
                format!("Pour #{} {target} | {status}", source.id().value())
            },
            icon: icon(),
            action: Some(Action::Storage(StorageAction::Water(WaterAction::Pour {
                route,
                volume: plan.ok().map(|plan| plan.volume()),
                source_before: source.contents(),
                destination_before: dest.contents(),
            }))),
        });
    }
}
