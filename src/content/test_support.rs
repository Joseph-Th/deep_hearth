//! Test-only registry assembly isolated from unrelated built-in runtime content.

use super::{REGISTRY_SCHEMA_VERSION, build_core_definitions, labor, materials, structural};
use crate::capability::{CapabilityDefinition, CapabilityRegistry};
use crate::crafting::CraftingRegistry;
use crate::energy::{EnergyRegistry, EnergyStoreDefinition};
use crate::equipment::{EquipmentDefinition, EquipmentRegistry};
use crate::fluid::{FluidDefinition, FluidRegistry};
use crate::inventory::StorageRegistry;
use crate::labor::{LaborRegistry, SurfaceGatheringDefinition};
use crate::mining::MiningRegistry;
use crate::ore_processing::{
    ComminutionProcessDefinition, OreProcessingRegistry, ScreeningProcessDefinition,
};
use crate::production::{ProcessDefinition, ProductionRegistry};
use crate::registry::{Registries, RegistryDomains, RegistryPresentation};
use crate::shader::ShaderRegistry;
use crate::survival::SurvivalRegistry;
use crate::texture::TextureRegistry;
use crate::thermal::{
    CastingProcessDefinition, MeltingProcessDefinition, SensibleHeatingProcessDefinition,
    ThermalRegistry,
};
use crate::world::{
    BlockCollisionShape, BlockDefinition, BlockDefinitionId, BlockPhysicalDefinition,
    BlockStateDefinition, BlockStateId, WorldRegistry,
};

#[path = "test_support/standard_processes.rs"]
mod standard_processes;

pub(crate) use standard_processes::{
    STANDARD_TEST_HEATER, STANDARD_TEST_HEATING_ENERGY, STANDARD_TEST_SCREEN,
    STANDARD_TEST_SCREENING_ENERGY, make_test_registries_with_standard_screening,
    make_test_registries_with_standard_sensible_heating,
};

struct TestRegistryDomains {
    energy: EnergyRegistry,
    fluid: FluidRegistry,
    capabilities: CapabilityRegistry,
    crafting: CraftingRegistry,
    labor: LaborRegistry,
    equipment: EquipmentRegistry,
    storage: StorageRegistry,
    world: WorldRegistry,
    mining: MiningRegistry,
    ore_processing: OreProcessingRegistry,
    thermal: ThermalRegistry,
    production: ProductionRegistry,
    survival: SurvivalRegistry,
}

impl TestRegistryDomains {
    fn empty() -> Self {
        Self {
            energy: empty_energy_registry(),
            fluid: FluidRegistry::new(std::iter::empty()),
            capabilities: CapabilityRegistry::new(),
            crafting: CraftingRegistry::new(std::iter::empty(), std::iter::empty()),
            labor: labor::empty_labor_registry(),
            equipment: empty_equipment_registry(),
            storage: StorageRegistry::new(std::iter::empty()),
            world: air_only_world_registry(),
            mining: MiningRegistry::new(std::iter::empty()),
            ore_processing: OreProcessingRegistry::new(std::iter::empty()),
            thermal: empty_thermal_registry(),
            production: ProductionRegistry::new(),
            survival: super::survival::build_test_survival_registry(),
        }
    }

    fn build(self) -> Registries {
        self.build_with(Registries::new)
    }

    fn build_with(
        self,
        assemble: fn(
            crate::registry::RegistrySchemaVersion,
            crate::registry::CoreDefinitions,
            RegistryDomains,
        ) -> Registries,
    ) -> Registries {
        let Self {
            energy,
            fluid,
            capabilities,
            crafting,
            labor,
            equipment,
            storage,
            world,
            mining,
            ore_processing,
            thermal,
            production,
            survival,
        } = self;
        assemble(
            REGISTRY_SCHEMA_VERSION,
            build_core_definitions(),
            RegistryDomains {
                energy,
                fluid,
                capabilities,
                crafting,
                labor,
                equipment,
                storage,
                structural: structural::build_structural_registry(),
                world,
                materials: materials::build_material_registry(),
                mining,
                ore_processing,
                thermal,
                production,
                survival,
                presentation: RegistryPresentation {
                    textures: empty_texture_registry(),
                    shaders: empty_shader_registry(),
                },
            },
        )
    }
}

/// Assemble real alternative hand-gathering methods without changing built-in content.
pub(crate) fn make_test_registries_with_surface_gathering(
    definitions: impl IntoIterator<Item = SurfaceGatheringDefinition>,
) -> Registries {
    let mut domains = TestRegistryDomains::empty();
    domains.labor = LaborRegistry::new(definitions, [], [], []);
    domains.build()
}

pub(super) fn empty_energy_registry() -> EnergyRegistry {
    EnergyRegistry::new(std::iter::empty())
}

pub(super) fn empty_equipment_registry() -> EquipmentRegistry {
    EquipmentRegistry::new(std::iter::empty())
}

pub(super) fn empty_thermal_registry() -> ThermalRegistry {
    ThermalRegistry::new(std::iter::empty(), std::iter::empty(), std::iter::empty())
}

pub(super) fn empty_texture_registry() -> TextureRegistry {
    TextureRegistry::new(
        std::iter::empty(),
        std::iter::empty(),
        std::iter::empty(),
        std::iter::empty(),
        std::iter::empty(),
        std::iter::empty(),
    )
}

pub(super) fn empty_shader_registry() -> ShaderRegistry {
    ShaderRegistry::new(std::iter::empty())
}

pub(super) fn air_only_world_registry() -> WorldRegistry {
    WorldRegistry::new(
        [BlockDefinition::new(
            BlockDefinitionId::AIR,
            "air",
            BlockStateId::AIR,
            BlockPhysicalDefinition::new(
                None,
                crate::core::quantity::Mass::ZERO,
                BlockCollisionShape::Empty,
                false,
            ),
            None,
        )],
        [BlockStateDefinition::new(
            BlockStateId::AIR,
            BlockDefinitionId::AIR,
        )],
    )
}

fn build_capability_registry(
    definitions: impl IntoIterator<Item = CapabilityDefinition>,
) -> CapabilityRegistry {
    let mut registry = CapabilityRegistry::new();
    for definition in definitions {
        registry.register_capability(definition);
    }
    registry
}

fn build_production_registry(process: ProcessDefinition) -> ProductionRegistry {
    let mut registry = ProductionRegistry::new();
    registry.register_process(process);
    registry
}

fn test_domains_with_providers(
    capability_definitions: Vec<CapabilityDefinition>,
    equipment_definition: EquipmentDefinition,
    energy_definitions: Vec<EnergyStoreDefinition>,
    process: ProcessDefinition,
) -> TestRegistryDomains {
    let mut domains = TestRegistryDomains::empty();
    domains.capabilities = build_capability_registry(capability_definitions);
    domains.equipment = EquipmentRegistry::new([equipment_definition]);
    domains.energy = EnergyRegistry::new(energy_definitions);
    domains.production = build_production_registry(process);
    domains
}

pub(crate) fn make_test_registries_with_screening(
    capability_definitions: Vec<CapabilityDefinition>,
    equipment_definition: EquipmentDefinition,
    energy_definitions: Vec<EnergyStoreDefinition>,
    process: ProcessDefinition,
    screening_definition: ScreeningProcessDefinition,
) -> Registries {
    let mut domains = test_domains_with_providers(
        capability_definitions,
        equipment_definition,
        energy_definitions,
        process,
    );
    domains.ore_processing = OreProcessingRegistry::new_with_processes(
        std::iter::empty(),
        [screening_definition],
        std::iter::empty(),
    );
    domains.build()
}

pub(crate) fn make_test_registries_with_equipment(
    capability: CapabilityDefinition,
    equipment_definition: EquipmentDefinition,
) -> Registries {
    let mut domains = TestRegistryDomains::empty();
    domains.capabilities = build_capability_registry([capability]);
    domains.equipment = EquipmentRegistry::new([equipment_definition]);
    domains.build()
}

pub(crate) fn make_test_registries_with_energy_store(
    definition: EnergyStoreDefinition,
) -> Registries {
    make_test_registries_with_energy_stores(vec![definition])
}

pub(crate) fn make_test_registries_with_energy_store_and_survival(
    definition: EnergyStoreDefinition,
    survival: SurvivalRegistry,
) -> Registries {
    let mut domains = TestRegistryDomains::empty();
    domains.energy = EnergyRegistry::new([definition]);
    domains.survival = survival;
    domains.build()
}

fn make_test_registries_with_energy_stores(definitions: Vec<EnergyStoreDefinition>) -> Registries {
    let mut domains = TestRegistryDomains::empty();
    domains.energy = EnergyRegistry::new(definitions);
    domains.build()
}

pub(crate) fn make_test_registries_with_sensible_heating(
    capability_definitions: Vec<CapabilityDefinition>,
    equipment_definition: EquipmentDefinition,
    energy_definitions: Vec<EnergyStoreDefinition>,
    process: ProcessDefinition,
    thermal_definition: SensibleHeatingProcessDefinition,
) -> Registries {
    let mut domains = test_domains_with_providers(
        capability_definitions,
        equipment_definition,
        energy_definitions,
        process,
    );
    domains.thermal =
        ThermalRegistry::new([thermal_definition], std::iter::empty(), std::iter::empty());
    domains.build()
}

pub(crate) fn make_test_registries_with_melting(
    capability_definitions: Vec<CapabilityDefinition>,
    equipment_definitions: Vec<EquipmentDefinition>,
    energy_definitions: Vec<EnergyStoreDefinition>,
    process: ProcessDefinition,
    thermal_definition: MeltingProcessDefinition,
) -> Registries {
    let mut domains = TestRegistryDomains::empty();
    domains.capabilities = build_capability_registry(capability_definitions);
    domains.equipment = EquipmentRegistry::new(equipment_definitions);
    domains.energy = EnergyRegistry::new(energy_definitions);
    domains.production = build_production_registry(process);
    domains.thermal =
        ThermalRegistry::new(std::iter::empty(), [thermal_definition], std::iter::empty());
    domains.build()
}

pub(crate) fn make_test_registries_with_casting(
    capability_definitions: Vec<CapabilityDefinition>,
    equipment_definition: EquipmentDefinition,
    energy_definitions: Vec<EnergyStoreDefinition>,
    process: ProcessDefinition,
    thermal_definition: CastingProcessDefinition,
) -> Registries {
    let mut domains = test_domains_with_providers(
        capability_definitions,
        equipment_definition,
        energy_definitions,
        process,
    );
    domains.thermal =
        ThermalRegistry::new(std::iter::empty(), std::iter::empty(), [thermal_definition]);
    domains.build()
}

pub(crate) fn make_test_registries_with_fluids(definitions: Vec<FluidDefinition>) -> Registries {
    let mut domains = TestRegistryDomains::empty();
    domains.fluid = FluidRegistry::new(definitions);
    domains.build()
}

pub(crate) fn make_test_registries_with_comminution(
    capability_definitions: Vec<CapabilityDefinition>,
    equipment_definition: EquipmentDefinition,
    energy_definitions: Vec<EnergyStoreDefinition>,
    process: ProcessDefinition,
    comminution_definition: ComminutionProcessDefinition,
) -> Registries {
    let mut domains = test_domains_with_providers(
        capability_definitions,
        equipment_definition,
        energy_definitions,
        process,
    );
    domains.ore_processing = OreProcessingRegistry::new([comminution_definition]);
    domains.build()
}
